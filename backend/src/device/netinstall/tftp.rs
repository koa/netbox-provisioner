//! Scope: Sending the boot kernel over TFTP, one transfer; not the frames around it (`server`).
//!
//! RouterBOOT reads `/image` with the option `blksize`, asking 1452 first; over VXLAN such a
//! block is 1550 bytes outside and was fragmented, the transfer hung 30 s until RouterBOOT asked
//! again with 512 (lab, 2026-12-20). So the server offers at most [`MAX_BLOCK`]. It answers from
//! port 69 itself, as `netinstall-cli` did, and sends block after block, each once the one
//! before is acknowledged (RFC 1350, 2348), again after [`RESEND_AFTER`] without one.
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

/// The largest block: 1500 bytes outside less VXLAN (50), IPv4 (20), UDP (8) and TFTP (4),
/// rounded down.
pub const MAX_BLOCK: u16 = 1400;
const DEFAULT_BLOCK: u16 = 512;
pub const RESEND_AFTER: Duration = Duration::from_secs(1);
/// Resent this often without an answer, the transfer is given up (RouterBOOT asks anew).
pub const GIVE_UP_AFTER: u32 = 8;

const RRQ: u16 = 1;
const DATA: u16 = 3;
const ACK: u16 = 4;
const ERROR: u16 = 5;
const OACK: u16 = 6;

/// A packet from the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromClient {
    Read { file: String, blksize: Option<u16> },
    Ack(u16),
    Error(String),
}

pub fn parse(payload: &[u8]) -> Option<FromClient> {
    let opcode = u16::from_be_bytes([*payload.first()?, *payload.get(1)?]);
    let rest = &payload[2..];
    match opcode {
        RRQ => {
            let mut fields = rest.split(|byte| *byte == 0).map(String::from_utf8_lossy);
            let file = fields.next()?.to_string();
            let _mode = fields.next()?;
            let mut blksize = None;
            while let (Some(name), Some(value)) = (fields.next(), fields.next()) {
                if name.eq_ignore_ascii_case("blksize") {
                    blksize = value.parse().ok();
                }
            }
            Some(FromClient::Read { file, blksize })
        }
        ACK => Some(FromClient::Ack(u16::from_be_bytes([
            *rest.first()?,
            *rest.get(1)?,
        ]))),
        ERROR => Some(FromClient::Error(
            String::from_utf8_lossy(rest.get(2..).unwrap_or_default())
                .trim_end_matches('\0')
                .to_string(),
        )),
        _ => None,
    }
}

/// The error packet refusing a file.
pub fn not_found(file: &str) -> Vec<u8> {
    let mut packet = vec![0, 5, 0, 1];
    packet.extend_from_slice(format!("no file {file}").as_bytes());
    packet.push(0);
    packet
}

/// One transfer of `image` to one client port.
#[derive(Debug)]
pub struct Transfer {
    pub port: u16,
    image: Arc<[u8]>,
    pub blksize: u16,
    /// the block sent last; 0 while the option acknowledgement waits for its ack
    block: u16,
    /// blocks acknowledged, counted without wrapping
    acknowledged: u64,
    sent_at: Instant,
    tries: u32,
    pub resent: u32,
    pub started: Instant,
    last: Vec<u8>,
    pub done: bool,
}

/// What a transfer does after a packet or a tick.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// send this
    Send(Vec<u8>),
    Nothing,
    /// the last block is acknowledged
    Done,
    /// no answer to the last packet after [`GIVE_UP_AFTER`] tries
    GaveUp,
}

impl Transfer {
    /// A transfer to client `port` asking with `blksize`; its first packet.
    pub fn start(
        port: u16,
        image: Arc<[u8]>,
        blksize: Option<u16>,
        now: Instant,
    ) -> (Self, Vec<u8>) {
        let mut transfer = Transfer {
            port,
            image,
            blksize: blksize.map_or(DEFAULT_BLOCK, |asked| asked.clamp(8, MAX_BLOCK)),
            block: 0,
            acknowledged: 0,
            sent_at: now,
            tries: 1,
            resent: 0,
            started: now,
            last: Vec::new(),
            done: false,
        };
        let first = match blksize {
            Some(_) => {
                let mut oack = OACK.to_be_bytes().to_vec();
                oack.extend_from_slice(b"blksize\0");
                oack.extend_from_slice(transfer.blksize.to_string().as_bytes());
                oack.push(0);
                oack
            }
            None => transfer.block_packet(1),
        };
        transfer.last = first.clone();
        (transfer, first)
    }

    pub fn size(&self) -> usize {
        self.image.len()
    }

    /// How much the client has acknowledged.
    pub fn bytes_done(&self) -> u64 {
        (self.acknowledged * u64::from(self.blksize)).min(self.image.len() as u64)
    }

    fn block_packet(&mut self, block: u16) -> Vec<u8> {
        self.block = block;
        let size = usize::from(self.blksize);
        let index = usize::try_from(self.acknowledged).unwrap_or(usize::MAX);
        let start = index.saturating_mul(size).min(self.image.len());
        let end = (start + size).min(self.image.len());
        let mut packet = DATA.to_be_bytes().to_vec();
        packet.extend_from_slice(&block.to_be_bytes());
        packet.extend_from_slice(&self.image[start..end]);
        packet
    }

    /// Whether the block sent last is the last one (shorter than a block, maybe empty).
    fn last_block_sent(&self) -> bool {
        self.block != 0 && self.last.len() < 4 + usize::from(self.blksize)
    }

    /// The client acknowledged `block`.
    pub fn ack(&mut self, block: u16, now: Instant) -> Step {
        if self.done || block != self.block {
            // an old ack: the packet it answers was resent, its answer comes too
            return Step::Nothing;
        }
        if block != 0 {
            self.acknowledged += 1;
        }
        if self.last_block_sent() {
            self.done = true;
            return Step::Done;
        }
        let packet = self.block_packet(block.wrapping_add(1));
        self.last = packet.clone();
        self.sent_at = now;
        self.tries = 1;
        Step::Send(packet)
    }

    /// Resends the last packet when it went unanswered for [`RESEND_AFTER`].
    pub fn tick(&mut self, now: Instant) -> Step {
        if self.done || now.duration_since(self.sent_at) < RESEND_AFTER {
            return Step::Nothing;
        }
        if self.tries >= GIVE_UP_AFTER {
            self.done = true;
            return Step::GaveUp;
        }
        self.tries += 1;
        self.resent += 1;
        self.sent_at = now;
        Step::Send(self.last.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn rrq(blksize: Option<u16>) -> Vec<u8> {
        let mut packet = vec![0, 1];
        packet.extend_from_slice(b"/image\0octet\0");
        if let Some(size) = blksize {
            packet.extend_from_slice(format!("blksize\0{size}\0").as_bytes());
        }
        packet
    }

    #[test]
    fn a_read_request_is_parsed() {
        assert_eq!(
            parse(&rrq(Some(1452))),
            Some(FromClient::Read {
                file: "/image".into(),
                blksize: Some(1452)
            })
        );
        assert_eq!(parse(&[0, 4, 0, 7]), Some(FromClient::Ack(7)));
    }

    #[test]
    fn the_image_goes_in_blocks_of_at_most_1400() {
        let image: Arc<[u8]> = (0..3000u32).map(|i| i as u8).collect::<Vec<_>>().into();
        let now = Instant::now();
        let (mut transfer, oack) = Transfer::start(27015, image.clone(), Some(1452), now);
        assert_eq!(oack, b"\0\x06blksize\x001400\0");
        let mut received = Vec::new();
        let mut step = transfer.ack(0, now);
        let mut block = 1;
        while let Step::Send(packet) = step {
            assert_eq!(&packet[2..4], &u16::to_be_bytes(block));
            received.extend_from_slice(&packet[4..]);
            step = transfer.ack(block, now);
            block += 1;
        }
        assert_eq!(step, Step::Done);
        assert_eq!(&received[..], &image[..]);
        assert_eq!(transfer.bytes_done(), 3000);
    }

    #[test]
    fn an_unanswered_block_is_resent_then_given_up() {
        let image: Arc<[u8]> = vec![1; 100].into();
        let start = Instant::now();
        let (mut transfer, first) = Transfer::start(1, image, None, start);
        assert_eq!(first.len(), 104);
        let mut at = start;
        for _ in 1..GIVE_UP_AFTER {
            at += RESEND_AFTER;
            assert_eq!(transfer.tick(at), Step::Send(first.clone()));
        }
        at += RESEND_AFTER;
        assert_eq!(transfer.tick(at), Step::GaveUp);
    }
}
