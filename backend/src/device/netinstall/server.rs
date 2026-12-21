//! Scope: The server side of a whole Netinstall on Ethernet frames: ARP, BOOTP, TFTP and the
//! Netinstall protocol for one device; not the tunnel the frames come through (`run`).
//!
//! Frames in, frames out, notes for the job: no socket, no clock of its own, so the tests drive
//! it with a device made up after the captures (`test`). The device is the first whose BOOTP
//! request names an architecture there is a kernel for; others are noted and left alone. Once
//! it got `TERM`, nothing is answered anymore: it asks per BOOTP again at the next boot
//! (`preboot-etherboot`) and would install in a loop.
use super::{
    bootp,
    image::{BootArch, BootImages},
    protocol::{self, Exchange, Progress},
    tftp::{self, Step, Transfer},
    wire::{self, BROADCAST, Frame, Mac, Udp},
};
use std::{collections::HashSet, net::Ipv4Addr, time::Duration};
use tokio::time::Instant;

/// The server's address in the tunnel's own network, as `netinstall-cli`'s was.
pub const SERVER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 88, 2);
/// The device's.
pub const DEVICE_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 88, 3);
/// The server's MAC: locally administered, unicast.
pub const SERVER_MAC: Mac = [0x02, 0x4e, 0x49, 0x4e, 0x53, 0x54];

/// How many sources of frames are noted, at most.
const HEARD_AT_MOST: usize = 16;

/// Where the whole install stands, for the job's state and its diagnosis.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// no BOOTP request answered yet
    WaitingForBoot,
    /// the boot kernel goes over TFTP
    Booting,
    /// the kernel was sent: it starts and asks for a Netinstall server
    Starting,
    /// the device asked (`DSCV`), the packages aren't there yet
    WaitingForPackages,
    /// files going
    Installing,
    /// `TERM` sent
    Done,
}

/// What happened, for the job's events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// the first frame from `source`: the tunnel carries frames from the port
    Heard { source: Mac, kind: String },
    /// a BOOTP request; answered unless the architecture has no kernel or it's another device
    Booting {
        mac: Mac,
        vendor_class: Option<String>,
        arch: Option<BootArch>,
        answered: bool,
    },
    /// the kernel over TFTP
    Image {
        state: TransferState,
        bytes: u64,
        size: u64,
        block_size: Option<u16>,
        resent: u32,
    },
    Discovered {
        mac: Mac,
        discovery: protocol::Discovery,
    },
    /// the installing kernel is another architecture than the boot kernel's
    WrongArch { installer: String, booted: BootArch },
    File {
        name: String,
        state: TransferState,
        sent: u64,
        size: u64,
    },
    /// `TERM` sent
    Finished,
    /// something the server doesn't know what to do with
    Unexpected(String),
}

/// How far a transfer is.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TransferState {
    Started,
    /// a quarter more
    Running,
    Done,
    /// the device stopped answering
    GaveUp,
    /// a file that isn't there was asked for
    Refused,
}

pub struct Engine {
    images: BootImages,
    /// the files to install, `autorun.scr` last, once downloaded
    files: Option<Vec<protocol::File>>,
    device: Option<(Mac, BootArch)>,
    tftp: Option<Transfer>,
    tftp_quarter: u64,
    exchange: Option<Exchange>,
    file_quarter: u64,
    pub stage: Stage,
    heard: HashSet<Mac>,
    /// the BOOTP requests noted: by MAC and whether answered, again after a TFTP gave up
    bootp_noted: HashSet<(Mac, bool)>,
    waiting_noted: bool,
    notes: Vec<Note>,
    /// when the device sent last
    pub device_seen: Option<Instant>,
    /// frames from the device after its install, unanswered
    pub ignored_after: u32,
}

impl Engine {
    pub fn new(images: BootImages) -> Self {
        Engine {
            images,
            files: None,
            device: None,
            tftp: None,
            tftp_quarter: 0,
            exchange: None,
            file_quarter: 0,
            stage: Stage::WaitingForBoot,
            heard: HashSet::new(),
            bootp_noted: HashSet::new(),
            waiting_noted: false,
            notes: Vec::new(),
            device_seen: None,
            ignored_after: 0,
        }
    }

    /// The architecture of the device booting, once its BOOTP request was answered.
    pub fn arch(&self) -> Option<BootArch> {
        self.device.map(|(_, arch)| arch)
    }

    pub fn device(&self) -> Option<Mac> {
        self.device.map(|(mac, _)| mac)
    }

    /// The files to install are there, `autorun.scr` last.
    pub fn set_files(&mut self, files: Vec<protocol::File>) {
        self.files = Some(files);
    }

    pub fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// The answers to `frame`.
    pub fn frame(&mut self, frame: &[u8], now: Instant) -> Vec<Vec<u8>> {
        let Some(parsed) = wire::parse(frame) else {
            return Vec::new();
        };
        let source = parsed.source();
        if source == SERVER_MAC {
            return Vec::new();
        }
        if self.heard.len() < HEARD_AT_MOST && self.heard.insert(source) {
            self.notes.push(Note::Heard {
                source,
                kind: kind(&parsed),
            });
        }
        if self.device() == Some(source) {
            self.device_seen = Some(now);
            // after `TERM` only a lost answer is sent again (a repeated `WTRM`); the device's
            // next boot asks per BOOTP again, which must go unanswered
            let repeat = matches!(&parsed, Frame::Udp(udp) if udp.destination.1 == protocol::PORT);
            if self.stage == Stage::Done && !repeat {
                self.ignored_after += 1;
                return Vec::new();
            }
        }
        match parsed {
            Frame::Arp(arp) if arp.request && arp.target_ip == SERVER_IP => {
                vec![wire::arp_frame(&wire::Arp {
                    request: false,
                    sender_mac: SERVER_MAC,
                    sender_ip: SERVER_IP,
                    target_mac: arp.sender_mac,
                    target_ip: arp.sender_ip,
                })]
            }
            Frame::Udp(udp) => match udp.destination.1 {
                67 => self.bootp(&udp, now),
                69 => self.tftp(&udp, now),
                protocol::PORT => self.netinstall(&udp),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Resends what went unanswered.
    pub fn tick(&mut self, now: Instant) -> Vec<Vec<u8>> {
        let Some((mac, _)) = self.device else {
            return Vec::new();
        };
        let Some(transfer) = &mut self.tftp else {
            return Vec::new();
        };
        let port = transfer.port;
        match transfer.tick(now) {
            Step::Send(packet) => vec![tftp_frame(mac, port, &packet)],
            Step::GaveUp => {
                let note = image_note(transfer, TransferState::GaveUp);
                self.notes.push(note);
                self.tftp = None;
                // RouterBOOT asks anew: noted again
                self.bootp_noted.clear();
                Vec::new()
            }
            Step::Nothing | Step::Done => Vec::new(),
        }
    }

    fn bootp(&mut self, udp: &Udp, now: Instant) -> Vec<Vec<u8>> {
        let Some(request) = bootp::parse_request(udp.payload) else {
            return Vec::new();
        };
        let arch = request
            .vendor_class
            .as_deref()
            .and_then(BootArch::of_vendor_class);
        let answered = match self.device {
            Some((mac, _)) => mac == request.client && self.stage < Stage::Done,
            None => arch.is_some_and(|arch| self.images.image(arch).is_some()),
        };
        // a device asks every few seconds: noted once
        if self.bootp_noted.insert((request.client, answered)) {
            self.notes.push(Note::Booting {
                mac: request.client,
                vendor_class: request.vendor_class.clone(),
                arch,
                answered,
            });
        }
        if !answered {
            return Vec::new();
        }
        if let Some(arch) = arch {
            self.device = Some((request.client, arch));
        }
        self.device_seen = Some(now);
        if self.stage < Stage::Booting {
            self.stage = Stage::Booting;
        }
        let reply = bootp::reply(&request, DEVICE_IP, SERVER_IP);
        vec![wire::udp_frame(&Udp {
            source_mac: SERVER_MAC,
            destination_mac: BROADCAST,
            source: (SERVER_IP, 67),
            destination: (Ipv4Addr::BROADCAST, 68),
            payload: &reply,
        })]
    }

    fn tftp(&mut self, udp: &Udp, now: Instant) -> Vec<Vec<u8>> {
        let Some((mac, arch)) = self.device else {
            return Vec::new();
        };
        if udp.source_mac != mac {
            return Vec::new();
        }
        let port = udp.source.1;
        match tftp::parse(udp.payload) {
            Some(tftp::FromClient::Read { file, blksize }) => {
                let image = self.images.image(arch);
                let Some(image) = image.filter(|_| file.trim_start_matches('/') == "image") else {
                    self.notes.push(Note::Image {
                        state: TransferState::Refused,
                        bytes: 0,
                        size: 0,
                        block_size: blksize,
                        resent: 0,
                    });
                    self.notes.push(Note::Unexpected(format!("TFTP {file}")));
                    return vec![tftp_frame(mac, port, &tftp::not_found(&file))];
                };
                let (transfer, first) = Transfer::start(port, image, blksize, now);
                self.notes.push(Note::Image {
                    state: TransferState::Started,
                    bytes: 0,
                    size: transfer.size() as u64,
                    block_size: blksize.map(|_| transfer.blksize),
                    resent: 0,
                });
                self.tftp = Some(transfer);
                self.tftp_quarter = 0;
                self.stage = Stage::Booting;
                vec![tftp_frame(mac, port, &first)]
            }
            Some(tftp::FromClient::Ack(block)) => {
                let Some(transfer) = self.tftp.as_mut().filter(|t| t.port == port) else {
                    return Vec::new();
                };
                let step = transfer.ack(block, now);
                let quarter = transfer.bytes_done() * 4 / (transfer.size().max(1) as u64);
                if quarter > self.tftp_quarter && quarter < 4 {
                    self.tftp_quarter = quarter;
                    let note = image_note(transfer, TransferState::Running);
                    self.notes.push(note);
                }
                match step {
                    Step::Send(packet) => vec![tftp_frame(mac, port, &packet)],
                    Step::Done => {
                        let note = image_note(transfer, TransferState::Done);
                        self.notes.push(note);
                        self.stage = Stage::Starting;
                        Vec::new()
                    }
                    Step::Nothing | Step::GaveUp => Vec::new(),
                }
            }
            Some(tftp::FromClient::Error(message)) => {
                self.notes.push(Note::Unexpected(format!(
                    "TFTP error from the device: {message}"
                )));
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    fn netinstall(&mut self, udp: &Udp) -> Vec<Vec<u8>> {
        let Some(packet) = protocol::parse(udp.payload) else {
            return Vec::new();
        };
        let device = packet.from_device;
        // the server's own packets (another server on the port) and other devices
        if device == [0; 6] || self.device().is_some_and(|mac| mac != device) {
            return Vec::new();
        }
        if self.exchange.is_none() {
            let Some(discovery) = protocol::parse_discovery(packet.payload) else {
                self.notes.push(Note::Unexpected(format!(
                    "{} before DSCV",
                    protocol::command(packet.payload)
                )));
                return Vec::new();
            };
            if let Some((_, booted)) = self.device
                && !booted.matches_installer(&discovery.arch)
            {
                if !self.waiting_noted {
                    self.waiting_noted = true;
                    self.notes.push(Note::WrongArch {
                        installer: discovery.arch.clone(),
                        booted,
                    });
                }
                return Vec::new();
            }
            let Some(files) = self.files.clone() else {
                if self.stage != Stage::WaitingForPackages {
                    self.stage = Stage::WaitingForPackages;
                    self.notes.push(Note::Discovered {
                        mac: device,
                        discovery,
                    });
                }
                return Vec::new();
            };
            if self.stage != Stage::WaitingForPackages {
                self.notes.push(Note::Discovered {
                    mac: device,
                    discovery: discovery.clone(),
                });
            }
            self.stage = Stage::Installing;
            self.exchange = Some(Exchange::new(device, discovery, files));
        }
        let Some(exchange) = &mut self.exchange else {
            return Vec::new();
        };
        let (answer, progress) = exchange.answer(&packet);
        match progress {
            Some(Progress::FileStarted { name, size }) => {
                self.file_quarter = 0;
                self.notes.push(Note::File {
                    name,
                    state: TransferState::Started,
                    sent: 0,
                    size: size as u64,
                });
            }
            Some(Progress::File { name, sent, size }) => {
                let quarter = (sent * 4 / size.max(1)) as u64;
                if quarter > self.file_quarter && quarter < 4 {
                    self.file_quarter = quarter;
                    self.notes.push(Note::File {
                        name,
                        state: TransferState::Running,
                        sent: sent as u64,
                        size: size as u64,
                    });
                }
            }
            Some(Progress::FileDone { name }) => {
                let size = self
                    .files
                    .iter()
                    .flatten()
                    .find(|file| file.name == name)
                    .map_or(0, |file| file.data.len() as u64);
                self.notes.push(Note::File {
                    name,
                    state: TransferState::Done,
                    sent: size,
                    size,
                });
            }
            Some(Progress::Terminated) => {
                self.stage = Stage::Done;
                self.notes.push(Note::Finished);
            }
            Some(Progress::Unexpected(word)) => {
                self.notes
                    .push(Note::Unexpected(format!("{word} in {:?}", exchange.stage)));
            }
            Some(Progress::Repeated(_)) | None => {}
        }
        answer
            .map(|answer| {
                wire::udp_frame(&Udp {
                    source_mac: SERVER_MAC,
                    destination_mac: BROADCAST,
                    source: (SERVER_IP, protocol::PORT),
                    destination: (Ipv4Addr::BROADCAST, protocol::PORT),
                    payload: &answer,
                })
            })
            .into_iter()
            .collect()
    }

    /// The names of the files given to install.
    pub fn file_names(&self) -> Vec<String> {
        self.files
            .iter()
            .flatten()
            .map(|file| file.name.clone())
            .collect()
    }

    /// How long the device has been silent.
    pub fn silent_for(&self, now: Instant) -> Option<Duration> {
        self.device_seen.map(|seen| now.duration_since(seen))
    }
}

fn image_note(transfer: &Transfer, state: TransferState) -> Note {
    Note::Image {
        state,
        bytes: transfer.bytes_done(),
        size: transfer.size() as u64,
        block_size: Some(transfer.blksize),
        resent: transfer.resent,
    }
}

fn tftp_frame(mac: Mac, port: u16, packet: &[u8]) -> Vec<u8> {
    wire::udp_frame(&Udp {
        source_mac: SERVER_MAC,
        destination_mac: mac,
        source: (SERVER_IP, 69),
        destination: (DEVICE_IP, port),
        payload: packet,
    })
}

/// What a frame is, for [`Note::Heard`]: `ARP`, `BOOTP`, `UDP 5678`, `EtherType 0x86dd`.
fn kind(frame: &Frame) -> String {
    match frame {
        Frame::Arp(_) => "ARP".into(),
        Frame::Udp(udp) => match udp.destination.1 {
            67 => "BOOTP".into(),
            69 => "TFTP".into(),
            protocol::PORT => "Netinstall".into(),
            port => format!("UDP {port}"),
        },
        Frame::Other { ethertype, .. } => format!("EtherType 0x{ethertype:04x}"),
    }
}
