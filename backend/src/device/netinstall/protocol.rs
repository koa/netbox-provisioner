//! Scope: MikroTik's Netinstall protocol on UDP port 5000, the server's side for one device;
//! not the frames around it (`server`).
//!
//! As `netinstall-cli` 7.24.8 spoke it (two captures, `docs/netinstall.md`): both sides send to
//! `255.255.255.255:5000`, each packet with a header of 20 bytes:
//! - bytes 0 to 5 the device's MAC where the device sends, else zero; 6 to 11 the device's MAC
//!   where the server sends, else zero; 12 and 13 zero;
//! - 14 and 15 the payload's length, 16 and 17 the sender's sequence number, 18 and 19 an
//!   acknowledgement (all little endian): the device names the server's last sequence number,
//!   the server the device's less one.
//!
//! The device leads, the server answers each packet with one: `DSCV` (what it is) with
//! `OFFR`, `YACK` and `STRT` with an empty packet, then each `RETR` with the next piece: per
//! file `FILE\n<name>\n<size>\n\0`, its data in blocks of 1024 bytes, an empty packet as its
//! end; after the last (`autorun.scr`) another empty packet ends the list. `WTRM` gets
//! `TERM\n\0`, and the device reboots. A packet the device sends again (the same sequence
//! number and acknowledgement: the answer got lost) gets the same answer again. The server's
//! numbers start at 1.
use super::wire::Mac;

pub const PORT: u16 = 5000;
const HEADER: usize = 20;
pub const BLOCK: usize = 1024;

/// What the device says about itself in `DSCV`, without its license key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub software_id: String,
    /// kept only to give it back in `OFFR`; never logged or shown
    key: Vec<u8>,
    pub board: String,
    /// of the installing kernel: `mips`, `arm`, …
    pub arch: String,
    pub kernel: String,
    /// as reported, in bytes
    pub storage: Option<u64>,
    /// the fields `0.0` and `no`, whose meaning isn't known, for the log
    pub unknown: Vec<String>,
}

/// A file to install, by name.
#[derive(Debug, Clone)]
pub struct File {
    pub name: String,
    pub data: std::sync::Arc<[u8]>,
}

/// A packet on port 5000.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet<'a> {
    /// bytes 0 to 5: the device's MAC where it sends
    pub from_device: Mac,
    /// bytes 6 to 11: the device's MAC where the server sends
    pub to_device: Mac,
    pub sequence: u16,
    pub acknowledged: u16,
    pub payload: &'a [u8],
}

pub fn parse(datagram: &[u8]) -> Option<Packet<'_>> {
    if datagram.len() < HEADER {
        return None;
    }
    let length = usize::from(u16::from_le_bytes([datagram[14], datagram[15]]));
    Some(Packet {
        from_device: datagram[0..6].try_into().ok()?,
        to_device: datagram[6..12].try_into().ok()?,
        sequence: u16::from_le_bytes([datagram[16], datagram[17]]),
        acknowledged: u16::from_le_bytes([datagram[18], datagram[19]]),
        payload: &datagram[HEADER..(HEADER + length).min(datagram.len())],
    })
}

pub fn packet(
    from_device: Mac,
    to_device: Mac,
    sequence: u16,
    acknowledged: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER + payload.len());
    packet.extend_from_slice(&from_device);
    packet.extend_from_slice(&to_device);
    packet.extend_from_slice(&[0, 0]);
    packet.extend_from_slice(
        &u16::try_from(payload.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    packet.extend_from_slice(&sequence.to_le_bytes());
    packet.extend_from_slice(&acknowledged.to_le_bytes());
    packet.extend_from_slice(payload);
    packet
}

/// The command word of a payload: up to its first line end, `DSCV`, `RETR`.
pub fn command(payload: &[u8]) -> &str {
    let end = payload
        .iter()
        .position(|byte| *byte == b'\n' || *byte == 0)
        .unwrap_or(payload.len());
    std::str::from_utf8(&payload[..end]).unwrap_or("?")
}

pub fn parse_discovery(payload: &[u8]) -> Option<Discovery> {
    let mut lines = payload.split(|byte| *byte == b'\n');
    if lines.next()? != b"DSCV" {
        return None;
    }
    let mut text = || {
        lines
            .next()
            .map(|line| String::from_utf8_lossy(line).to_string())
    };
    let software_id = text()?;
    let key = text()?.into_bytes();
    let board = text()?;
    let arch = text()?;
    let first_unknown = text().unwrap_or_default();
    let kernel = text().unwrap_or_default();
    let second_unknown = text().unwrap_or_default();
    let storage = text().and_then(|size| size.trim().parse().ok());
    Some(Discovery {
        software_id,
        key,
        board,
        arch,
        kernel,
        storage,
        unknown: vec![first_unknown, second_unknown],
    })
}

/// Where the server is in the exchange with one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Discovered,
    Offered,
    Acknowledged,
    /// sending file `file` (index into the files, the last being `autorun.scr`); `block` 0 is
    /// its header, then its blocks, then the empty end
    Sending {
        file: usize,
        block: usize,
    },
    /// every file and the end of the list sent
    Sent,
    Terminated,
}

/// What the server answered and what it means for the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// a file begins: its name and size
    FileStarted {
        name: String,
        size: usize,
    },
    /// `sent` bytes of the file going now
    File {
        name: String,
        sent: usize,
        size: usize,
    },
    FileDone {
        name: String,
    },
    /// `TERM` sent: the device reboots into what it got
    Terminated,
    /// a packet the device sent again
    Repeated(String),
    /// a command where another was expected
    Unexpected(String),
}

/// The exchange with one device.
#[derive(Debug)]
pub struct Exchange {
    pub device: Mac,
    discovery: Discovery,
    files: Vec<File>,
    pub stage: Stage,
    sequence: u16,
    /// the device's packet answered last and the answer
    answered: Option<((u16, u16), Vec<u8>)>,
}

impl Exchange {
    /// The exchange with `device`, which sent `discovery`; `files` in order, `autorun.scr`
    /// last.
    pub fn new(device: Mac, discovery: Discovery, files: Vec<File>) -> Self {
        Exchange {
            device,
            discovery,
            files,
            stage: Stage::Discovered,
            sequence: 0,
            answered: None,
        }
    }

    pub fn discovery(&self) -> &Discovery {
        &self.discovery
    }

    /// The answer to `packet` from the device, and what it means.
    pub fn answer(&mut self, packet: &Packet) -> (Option<Vec<u8>>, Option<Progress>) {
        let key = (packet.sequence, packet.acknowledged);
        if let Some((answered, answer)) = &self.answered
            && *answered == key
        {
            return (
                Some(answer.clone()),
                Some(Progress::Repeated(command(packet.payload).into())),
            );
        }
        let word = command(packet.payload);
        let (payload, progress) = match (word, self.stage) {
            ("DSCV", Stage::Discovered | Stage::Offered) => {
                self.stage = Stage::Offered;
                let mut offer = b"OFFR\n".to_vec();
                offer.extend_from_slice(&self.discovery.key);
                offer.extend_from_slice(b"\n\nremoveBranding\n\0");
                (offer, None)
            }
            ("YACK", Stage::Offered) => {
                self.stage = Stage::Acknowledged;
                (Vec::new(), None)
            }
            ("STRT", Stage::Acknowledged) => {
                self.stage = Stage::Sending { file: 0, block: 0 };
                (Vec::new(), None)
            }
            ("RETR", Stage::Sending { .. } | Stage::Sent) => self.next_piece(),
            ("WTRM", _) => {
                self.stage = Stage::Terminated;
                (b"TERM\n\0".to_vec(), Some(Progress::Terminated))
            }
            (other, _) => return (None, Some(Progress::Unexpected(other.into()))),
        };
        self.sequence = self.sequence.wrapping_add(1);
        let answer = packet_to(
            self.device,
            self.sequence,
            packet.sequence.wrapping_sub(1),
            &payload,
        );
        self.answered = Some((key, answer.clone()));
        (Some(answer), progress)
    }

    /// The next piece of the files after a `RETR`.
    fn next_piece(&mut self) -> (Vec<u8>, Option<Progress>) {
        let Stage::Sending { file, block } = self.stage else {
            // after the list's end: nothing more
            return (Vec::new(), None);
        };
        let Some(current) = self.files.get(file) else {
            self.stage = Stage::Sent;
            return (Vec::new(), None);
        };
        let size = current.data.len();
        let blocks = size.div_ceil(BLOCK);
        let name = current.name.clone();
        if block == 0 {
            self.stage = Stage::Sending { file, block: 1 };
            let header = format!("FILE\n{name}\n{size}\n\0").into_bytes();
            return (header, Some(Progress::FileStarted { name, size }));
        }
        if block <= blocks {
            let start = (block - 1) * BLOCK;
            let end = (start + BLOCK).min(size);
            self.stage = Stage::Sending {
                file,
                block: block + 1,
            };
            let data = current.data[start..end].to_vec();
            return (
                data,
                Some(Progress::File {
                    name,
                    sent: end,
                    size,
                }),
            );
        }
        // the empty end of the file; after the last one the next `RETR` gets the list's end
        self.stage = Stage::Sending {
            file: file + 1,
            block: 0,
        };
        (Vec::new(), Some(Progress::FileDone { name }))
    }
}

/// A packet of the server to `device`.
fn packet_to(device: Mac, sequence: u16, acknowledged: u16, payload: &[u8]) -> Vec<u8> {
    packet([0; 6], device, sequence, acknowledged, payload)
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use std::sync::Arc;

    pub(crate) const DEVICE: Mac = [0xe4, 0x8d, 0x8c, 0x96, 0xcb, 0x48];

    pub(crate) fn discovery_payload() -> Vec<u8> {
        b"DSCV\nSOFTWAREID\nKEYKEYKEY\nSXT G-5HPacD\nmips\n0.0\n7.24.8\nno\n62914560\n\0".to_vec()
    }

    #[test]
    fn the_discovery_is_read_and_the_key_given_back() {
        let discovery = parse_discovery(&discovery_payload()).unwrap();
        assert_eq!(discovery.board, "SXT G-5HPacD");
        assert_eq!(discovery.arch, "mips");
        assert_eq!(discovery.kernel, "7.24.8");
        assert_eq!(discovery.storage, Some(62914560));
        let mut exchange = Exchange::new(DEVICE, discovery, Vec::new());
        let dscv = packet(DEVICE, [0; 6], 1, 0, &discovery_payload());
        let (answer, _) = exchange.answer(&parse(&dscv).unwrap());
        let answer = answer.unwrap();
        let offer = parse(&answer).unwrap();
        assert_eq!(offer.to_device, DEVICE);
        assert_eq!((offer.sequence, offer.acknowledged), (1, 0));
        assert_eq!(offer.payload, b"OFFR\nKEYKEYKEY\n\nremoveBranding\n\0");
    }

    /// The whole exchange of the capture: numbers, pieces and their order.
    #[test]
    fn the_files_go_as_in_the_capture() {
        let discovery = parse_discovery(&discovery_payload()).unwrap();
        let files = vec![
            File {
                name: "routeros-7.24.8-mipsbe.npk".into(),
                data: Arc::from(vec![7u8; 2048 + 700]),
            },
            File {
                name: "autorun.scr".into(),
                data: Arc::from(&b""[..]),
            },
        ];
        let mut exchange = Exchange::new(DEVICE, discovery, files);
        let mut server_last = 0;
        let mut send = |exchange: &mut Exchange, sequence: u16, payload: &[u8]| {
            let datagram = packet(DEVICE, [0; 6], sequence, server_last, payload);
            let (answer, progress) = exchange.answer(&parse(&datagram).unwrap());
            let answer = answer.unwrap();
            let parsed = parse(&answer).unwrap();
            assert_eq!(parsed.acknowledged, sequence.wrapping_sub(1));
            server_last = parsed.sequence;
            (parsed.payload.to_vec(), progress)
        };
        assert!(
            send(&mut exchange, 1, &discovery_payload())
                .0
                .starts_with(b"OFFR")
        );
        assert_eq!(send(&mut exchange, 1, b"YACK\n").0, b"");
        assert_eq!(send(&mut exchange, 2, b"STRT").0, b"");
        let mut pieces = Vec::new();
        for sequence in 3..12 {
            pieces.push(send(&mut exchange, sequence, b"RETR").0);
        }
        let lengths = pieces.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(pieces[0], b"FILE\nrouteros-7.24.8-mipsbe.npk\n2748\n\0");
        // header, 1024, 1024, 700, end of file, autorun's header, its end, end of list, and
        // nothing more after it
        assert_eq!(&lengths[1..], &[1024, 1024, 700, 0, 20, 0, 0, 0]);
        assert_eq!(pieces[5], b"FILE\nautorun.scr\n0\n\0");
        let (term, progress) = send(&mut exchange, 12, b"WTRM");
        assert_eq!(term, b"TERM\n\0");
        assert_eq!(progress, Some(Progress::Terminated));
        assert_eq!(server_last, 13);
    }

    #[test]
    fn a_repeated_packet_gets_the_same_answer() {
        let discovery = parse_discovery(&discovery_payload()).unwrap();
        let mut exchange = Exchange::new(DEVICE, discovery, Vec::new());
        let dscv = packet(DEVICE, [0; 6], 1, 0, &discovery_payload());
        let (first, _) = exchange.answer(&parse(&dscv).unwrap());
        let (again, progress) = exchange.answer(&parse(&dscv).unwrap());
        assert_eq!(first, again);
        assert_eq!(progress, Some(Progress::Repeated("DSCV".into())));
    }
}
