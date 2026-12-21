//! Scope: Frames as bytes: VXLAN around Ethernet, ARP, IPv4 and UDP; not what the protocols
//! on top say (`bootp`, `tftp`, `protocol`).
//!
//! Only what Netinstall needs: no IP options, no fragments (a fragment is no datagram here),
//! UDP without checksum (0, allowed in IPv4; RouterOS' VXLAN sends none either, `checksum=no`).
use std::net::Ipv4Addr;

pub type Mac = [u8; 6];
pub const BROADCAST: Mac = [0xff; 6];

/// The VXLAN header: flags with the VNI valid (`I`), the VNI in bytes 4 to 6.
const VXLAN_HEADER: usize = 8;
const ETHERNET_HEADER: usize = 14;
const ETHERTYPE_IPV4: u16 = 0x0800;
const ETHERTYPE_ARP: u16 = 0x0806;
const IPV4_HEADER: usize = 20;
const UDP_HEADER: usize = 8;
/// The shortest Ethernet frame without its checksum; a shorter one is padded.
const SHORTEST_FRAME: usize = 60;

/// The Ethernet frame of a VXLAN datagram and its VNI.
pub fn decapsulate(datagram: &[u8]) -> Option<(u32, &[u8])> {
    if datagram.len() < VXLAN_HEADER + ETHERNET_HEADER || datagram[0] & 0x08 == 0 {
        return None;
    }
    let vni = u32::from_be_bytes([0, datagram[4], datagram[5], datagram[6]]);
    Some((vni, &datagram[VXLAN_HEADER..]))
}

/// `frame` in a VXLAN datagram of `vni`.
pub fn encapsulate(vni: u32, frame: &[u8]) -> Vec<u8> {
    let vni = vni.to_be_bytes();
    let mut datagram = Vec::with_capacity(VXLAN_HEADER + frame.len());
    datagram.extend_from_slice(&[0x08, 0, 0, 0, vni[1], vni[2], vni[3], 0]);
    datagram.extend_from_slice(frame);
    datagram
}

/// An ARP request or reply for IPv4 over Ethernet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arp {
    pub request: bool,
    pub sender_mac: Mac,
    pub sender_ip: Ipv4Addr,
    pub target_mac: Mac,
    pub target_ip: Ipv4Addr,
}

/// A UDP datagram in IPv4 in Ethernet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Udp<'a> {
    pub source_mac: Mac,
    pub destination_mac: Mac,
    pub source: (Ipv4Addr, u16),
    pub destination: (Ipv4Addr, u16),
    pub payload: &'a [u8],
}

/// What an Ethernet frame carries, as far as Netinstall cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame<'a> {
    Arp(Arp),
    Udp(Udp<'a>),
    /// anything else: IPv6, LLDP, a fragment, another protocol in IPv4
    Other {
        source: Mac,
        ethertype: u16,
    },
}

impl Frame<'_> {
    pub fn source(&self) -> Mac {
        match self {
            Frame::Arp(arp) => arp.sender_mac,
            Frame::Udp(udp) => udp.source_mac,
            Frame::Other { source, .. } => *source,
        }
    }
}

fn mac_at(bytes: &[u8], at: usize) -> Mac {
    bytes[at..at + 6].try_into().expect("six bytes")
}

fn ip_at(bytes: &[u8], at: usize) -> Ipv4Addr {
    Ipv4Addr::new(bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3])
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

/// Reads an Ethernet frame; `None` when it is too short for its header.
pub fn parse(frame: &[u8]) -> Option<Frame<'_>> {
    if frame.len() < ETHERNET_HEADER {
        return None;
    }
    let destination_mac = mac_at(frame, 0);
    let source_mac = mac_at(frame, 6);
    let ethertype = u16_at(frame, 12);
    let other = Frame::Other {
        source: source_mac,
        ethertype,
    };
    let body = &frame[ETHERNET_HEADER..];
    match ethertype {
        ETHERTYPE_ARP if body.len() >= 28 && u16_at(body, 2) == ETHERTYPE_IPV4 => {
            Some(Frame::Arp(Arp {
                request: u16_at(body, 6) == 1,
                sender_mac: mac_at(body, 8),
                sender_ip: ip_at(body, 14),
                target_mac: mac_at(body, 18),
                target_ip: ip_at(body, 24),
            }))
        }
        ETHERTYPE_IPV4 if body.len() >= IPV4_HEADER => {
            let header = usize::from(body[0] & 0x0f) * 4;
            let total = usize::from(u16_at(body, 2)).min(body.len());
            let fragment = u16_at(body, 6) & 0x3fff != 0;
            if body[0] >> 4 != 4 || body[9] != 17 || fragment || total < header + UDP_HEADER {
                return Some(other);
            }
            let udp = &body[header..total];
            let length = usize::from(u16_at(udp, 4)).clamp(UDP_HEADER, udp.len());
            Some(Frame::Udp(Udp {
                source_mac,
                destination_mac,
                source: (ip_at(body, 12), u16_at(udp, 0)),
                destination: (ip_at(body, 16), u16_at(udp, 2)),
                payload: &udp[UDP_HEADER..length],
            }))
        }
        _ => Some(other),
    }
}

/// The Ethernet frame of `udp`.
pub fn udp_frame(udp: &Udp) -> Vec<u8> {
    let udp_length = UDP_HEADER + udp.payload.len();
    let total = IPV4_HEADER + udp_length;
    let mut frame = Vec::with_capacity(ETHERNET_HEADER + total);
    frame.extend_from_slice(&udp.destination_mac);
    frame.extend_from_slice(&udp.source_mac);
    frame.extend_from_slice(&ETHERTYPE_IPV4.to_be_bytes());
    let mut ip = [0u8; IPV4_HEADER];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&u16::try_from(total).unwrap_or(u16::MAX).to_be_bytes());
    // don't fragment: the frame is small enough for the VXLAN
    ip[6] = 0x40;
    ip[8] = 64;
    ip[9] = 17;
    ip[12..16].copy_from_slice(&udp.source.0.octets());
    ip[16..20].copy_from_slice(&udp.destination.0.octets());
    let checksum = ipv4_checksum(&ip);
    ip[10..12].copy_from_slice(&checksum.to_be_bytes());
    frame.extend_from_slice(&ip);
    frame.extend_from_slice(&udp.source.1.to_be_bytes());
    frame.extend_from_slice(&udp.destination.1.to_be_bytes());
    frame.extend_from_slice(&u16::try_from(udp_length).unwrap_or(u16::MAX).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(udp.payload);
    padded(frame)
}

/// The Ethernet frame of `arp`, to the broadcast for a request, else to its target.
pub fn arp_frame(arp: &Arp) -> Vec<u8> {
    let mut frame = Vec::with_capacity(SHORTEST_FRAME);
    frame.extend_from_slice(if arp.request {
        &BROADCAST
    } else {
        &arp.target_mac
    });
    frame.extend_from_slice(&arp.sender_mac);
    frame.extend_from_slice(&ETHERTYPE_ARP.to_be_bytes());
    frame.extend_from_slice(&[0, 1, 8, 0, 6, 4, 0, if arp.request { 1 } else { 2 }]);
    frame.extend_from_slice(&arp.sender_mac);
    frame.extend_from_slice(&arp.sender_ip.octets());
    frame.extend_from_slice(&arp.target_mac);
    frame.extend_from_slice(&arp.target_ip.octets());
    padded(frame)
}

fn padded(mut frame: Vec<u8>) -> Vec<u8> {
    if frame.len() < SHORTEST_FRAME {
        frame.resize(SHORTEST_FRAME, 0);
    }
    frame
}

fn ipv4_checksum(header: &[u8]) -> u16 {
    let sum = header
        .chunks(2)
        .map(|pair| u32::from(u16::from_be_bytes([pair[0], pair[1]])))
        .sum::<u32>();
    let folded = (sum & 0xffff) + (sum >> 16);
    !u16::try_from((folded & 0xffff) + (folded >> 16)).unwrap_or(u16::MAX)
}

/// How a MAC is written in events: `E4:8D:8C:96:CB:48`, as RouterOS writes it.
pub fn mac_text(mac: &Mac) -> String {
    mac.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_udp_frame_reads_back() {
        let udp = Udp {
            source_mac: [2, 0, 0, 0, 0, 1],
            destination_mac: BROADCAST,
            source: (Ipv4Addr::new(192, 168, 88, 1), 67),
            destination: (Ipv4Addr::BROADCAST, 68),
            payload: b"hello",
        };
        let frame = udp_frame(&udp);
        assert_eq!(frame.len(), 60);
        assert_eq!(parse(&frame), Some(Frame::Udp(udp)));
        // the header's checksum sums to all ones
        assert_eq!(ipv4_checksum(&frame[14..34]), 0);
    }

    #[test]
    fn vxlan_keeps_the_vni() {
        let frame = arp_frame(&Arp {
            request: true,
            sender_mac: [2, 0, 0, 0, 0, 1],
            sender_ip: Ipv4Addr::new(192, 168, 88, 1),
            target_mac: [0; 6],
            target_ip: Ipv4Addr::new(192, 168, 88, 2),
        });
        let datagram = encapsulate(16_777_001, &frame);
        assert_eq!(decapsulate(&datagram), Some((16_777_001, &frame[..])));
        assert!(matches!(parse(&frame), Some(Frame::Arp(arp)) if arp.request));
    }
}
