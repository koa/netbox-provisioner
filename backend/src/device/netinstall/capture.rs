//! Scope: The frames of a Netinstall, kept for a download as pcap with the secrets taken out;
//! not judging them.
//!
//! What can't be tried in the lab goes wrong in production first, so each job keeps every
//! frame of its tunnel, both ways, as Wireshark reads them (pcap, Ethernet). Left out: the
//! license key in `DSCV` and `OFFR` (overwritten with `x`) on whatever port (the device sends
//! each `DSCV` to port 5000 and once more to a random one), the data of the files sent (the
//! start script holds the device's password; the packages are only big), of TFTP blocks only
//! their header is kept. A frame is cut to [`SNAP`] bytes; after [`MAX_FRAMES`] the rest are
//! only counted.
use super::{protocol, wire};
use crate::lock::LockAnyway;
use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

const SNAP: usize = 256;
const MAX_FRAMES: usize = 40_000;
/// How many jobs' captures are kept.
const KEEP: usize = 5;

#[derive(Debug, Default)]
pub struct Capture {
    frames: Vec<(SystemTime, Vec<u8>, u32)>,
    pub dropped: u64,
}

impl Capture {
    /// Keeps `frame`, without its secrets.
    pub fn record(&mut self, frame: &[u8]) {
        if self.frames.len() >= MAX_FRAMES {
            self.dropped += 1;
            return;
        }
        let kept = redacted(frame);
        let original = u32::try_from(frame.len()).unwrap_or(u32::MAX);
        self.frames.push((SystemTime::now(), kept, original));
    }

    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// The frames as a pcap file.
    pub fn pcap(&self) -> Vec<u8> {
        let mut file = Vec::new();
        file.extend_from_slice(&0xa1b2_c3d4u32.to_le_bytes());
        file.extend_from_slice(&2u16.to_le_bytes());
        file.extend_from_slice(&4u16.to_le_bytes());
        file.extend_from_slice(&0i32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&u32::try_from(SNAP).unwrap_or(u32::MAX).to_le_bytes());
        // Ethernet
        file.extend_from_slice(&1u32.to_le_bytes());
        for (at, frame, original) in &self.frames {
            let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
            file.extend_from_slice(&u32::try_from(since.as_secs()).unwrap_or(0).to_le_bytes());
            file.extend_from_slice(&since.subsec_micros().to_le_bytes());
            file.extend_from_slice(&u32::try_from(frame.len()).unwrap_or(0).to_le_bytes());
            file.extend_from_slice(&original.to_le_bytes());
            file.extend_from_slice(frame);
        }
        file
    }
}

/// `frame` as kept: cut to [`SNAP`], without key and file data.
fn redacted(frame: &[u8]) -> Vec<u8> {
    let mut kept = frame[..frame.len().min(SNAP)].to_vec();
    let Some(wire::Frame::Udp(udp)) = wire::parse(frame) else {
        return kept;
    };
    // where the UDP payload starts: after Ethernet, IPv4 with its options and UDP
    let payload_at = 14 + usize::from(frame[14] & 0x0f) * 4 + 8;
    let ports = [udp.source.1, udp.destination.1];
    if ports.contains(&69) {
        // a TFTP data block: its opcode and number only
        if udp.payload.starts_with(&[0, 3]) {
            kept.truncate((payload_at + 4).min(kept.len()));
        }
        return kept;
    }
    if ports.contains(&67) || ports.contains(&68) {
        return kept;
    }
    let Some(packet) = protocol::parse(udp.payload) else {
        return kept;
    };
    let body_at = payload_at + 20;
    match protocol::command(packet.payload) {
        "DSCV" => blank_line(&mut kept, body_at, 2),
        "OFFR" => blank_line(&mut kept, body_at, 1),
        "YACK" | "STRT" | "RETR" | "WTRM" | "TERM" | "FILE" | "PING" | "PONG" => {}
        // file data
        _ if ports.contains(&protocol::PORT) => kept.truncate(body_at.min(kept.len())),
        // another protocol (MNDP)
        _ => {}
    }
    kept
}

/// Overwrites line `index` (0 the command) of the text starting at `at` with `x`.
fn blank_line(kept: &mut [u8], at: usize, index: usize) {
    let Some(text) = kept.get_mut(at..) else {
        return;
    };
    let mut line = 0;
    for byte in text.iter_mut() {
        if *byte == b'\n' {
            line += 1;
        } else if line == index && *byte != 0 {
            *byte = b'x';
        }
    }
}

/// A capture shared by its job and who downloads it.
pub type Shared = Arc<Mutex<Capture>>;

/// The captures of the last [`KEEP`] Netinstall jobs, by job.
static CAPTURES: LazyLock<Mutex<VecDeque<(u32, Shared)>>> = LazyLock::new(Default::default);

/// A new capture for `job`.
pub fn open(job: u32) -> Arc<Mutex<Capture>> {
    let capture = Arc::new(Mutex::new(Capture::default()));
    let mut captures = CAPTURES.lock_anyway();
    captures.push_back((job, capture.clone()));
    while captures.len() > KEEP {
        captures.pop_front();
    }
    capture
}

/// The capture of `job`, while kept.
pub fn of(job: u32) -> Option<Arc<Mutex<Capture>>> {
    CAPTURES
        .lock_anyway()
        .iter()
        .find(|(id, _)| *id == job)
        .map(|(_, capture)| capture.clone())
}

#[cfg(test)]
mod test {
    use super::*;
    use std::net::Ipv4Addr;

    fn netinstall_frame(payload: &[u8]) -> Vec<u8> {
        frame_at(protocol::PORT, payload)
    }

    fn frame_at(port: u16, payload: &[u8]) -> Vec<u8> {
        let packet = protocol::packet([1; 6], [0; 6], 1, 0, payload);
        wire::udp_frame(&wire::Udp {
            source_mac: [1; 6],
            destination_mac: wire::BROADCAST,
            source: (Ipv4Addr::UNSPECIFIED, port),
            destination: (Ipv4Addr::BROADCAST, port),
            payload: &packet,
        })
    }

    /// As a hAP lite sends it, besides the one to port 5000 (production, 7.24.8).
    #[test]
    fn the_key_stays_out_on_another_port_too() {
        let dscv = frame_at(59813, b"DSCV\nID\nSECRETKEY\nRB941-2nD\nsmips\n");
        let text = String::from_utf8_lossy(&redacted(&dscv)).into_owned();
        assert!(!text.contains("SECRETKEY"), "{text}");
        assert!(text.contains("RB941-2nD"));
    }

    #[test]
    fn the_key_and_the_files_stay_out() {
        let dscv = netinstall_frame(b"DSCV\nID\nSECRETKEY\nboard\nmips\n");
        let kept = redacted(&dscv);
        assert_eq!(kept.len(), dscv.len());
        let text = String::from_utf8_lossy(&kept);
        assert!(!text.contains("SECRETKEY"), "{text}");
        assert!(text.contains("xxxxxxxxx\nboard"));
        let data = netinstall_frame(b"/user set admin password=secret");
        let kept = redacted(&data);
        assert!(!String::from_utf8_lossy(&kept).contains("secret"));
        assert_eq!(kept.len(), 14 + 20 + 8 + 20);
    }

    #[test]
    fn the_pcap_has_a_record_per_frame() {
        let mut capture = Capture::default();
        capture.record(&netinstall_frame(b"RETR"));
        capture.record(&netinstall_frame(b"RETR"));
        let pcap = capture.pcap();
        assert_eq!(&pcap[..4], &[0xd4, 0xc3, 0xb2, 0xa1]);
        assert_eq!(pcap.len(), 24 + 2 * (16 + 66));
    }
}
