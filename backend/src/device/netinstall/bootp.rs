//! Scope: BOOTP requests of RouterBOOT and their replies; not where they go (`server`).
//!
//! RouterBOOT asks with a plain BOOTP request (no DHCP message type) from `0.0.0.0:68` to the
//! broadcast, its architecture in the vendor class (option 60, `Mips_boot`). `netinstall-cli`
//! answered with a BOOTP reply to the broadcast: the device's address (`yiaddr`), its own as
//! next server (`siaddr`), the boot file `/image` and no option but the end. A request with a
//! DHCP message type gets an offer or ack in the same form, with the options DHCP needs.
use super::wire::Mac;
use std::net::Ipv4Addr;

const COOKIE: [u8; 4] = [99, 130, 83, 99];
/// The fixed part up to the options' cookie.
const FIXED: usize = 236;
/// A reply is at least this long, as `netinstall-cli`'s (300 bytes, the BOOTP minimum).
const SHORTEST_REPLY: usize = 300;
pub const BOOT_FILE: &str = "/image";

/// A BOOTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub transaction: u32,
    pub client: Mac,
    /// option 60, as sent (RouterBOOT: `Mips_boot`)
    pub vendor_class: Option<String>,
    /// option 53 where it is DHCP: 1 discover, 3 request
    pub dhcp_type: Option<u8>,
}

/// Reads a BOOTP request; `None` for anything else.
pub fn parse_request(payload: &[u8]) -> Option<Request> {
    if payload.len() < FIXED || payload[0] != 1 || payload[1] != 1 || payload[2] != 6 {
        return None;
    }
    let mut request = Request {
        transaction: u32::from_be_bytes(payload[4..8].try_into().ok()?),
        client: payload[28..34].try_into().ok()?,
        vendor_class: None,
        dhcp_type: None,
    };
    if payload.get(FIXED..FIXED + 4) != Some(&COOKIE[..]) {
        return Some(request);
    }
    let mut at = FIXED + 4;
    while let Some(&code) = payload.get(at) {
        match code {
            0 => at += 1,
            255 => break,
            _ => {
                let length = usize::from(*payload.get(at + 1)?);
                let value = payload.get(at + 2..at + 2 + length)?;
                match code {
                    60 => {
                        request.vendor_class = Some(
                            String::from_utf8_lossy(value)
                                .trim_end_matches('\0')
                                .to_string(),
                        )
                    }
                    53 => request.dhcp_type = value.first().copied(),
                    _ => {}
                }
                at += 2 + length;
            }
        }
    }
    Some(request)
}

/// The reply to `request`: `client` gets `client_ip`, `server` is the next server.
pub fn reply(request: &Request, client_ip: Ipv4Addr, server: Ipv4Addr) -> Vec<u8> {
    let mut reply = vec![0u8; FIXED];
    reply[0] = 2;
    reply[1] = 1;
    reply[2] = 6;
    reply[4..8].copy_from_slice(&request.transaction.to_be_bytes());
    reply[16..20].copy_from_slice(&client_ip.octets());
    reply[20..24].copy_from_slice(&server.octets());
    reply[28..34].copy_from_slice(&request.client);
    reply[108..108 + BOOT_FILE.len()].copy_from_slice(BOOT_FILE.as_bytes());
    reply.extend_from_slice(&COOKIE);
    if let Some(kind) = request.dhcp_type {
        // offer to a discover, ack to a request
        let answer = if kind == 1 { 2 } else { 5 };
        reply.extend_from_slice(&[53, 1, answer]);
        reply.extend_from_slice(&[54, 4]);
        reply.extend_from_slice(&server.octets());
        reply.extend_from_slice(&[1, 4, 255, 255, 255, 0]);
        reply.extend_from_slice(&[51, 4]);
        reply.extend_from_slice(&3600u32.to_be_bytes());
    }
    reply.push(255);
    if reply.len() < SHORTEST_REPLY {
        reply.resize(SHORTEST_REPLY, 0);
    }
    reply
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;

    /// A request as RouterBOOT sent it (lab-ap1, 2026-12-20).
    pub(crate) fn routerboot_request(client: Mac, vendor_class: &str) -> Vec<u8> {
        let mut request = vec![0u8; FIXED];
        request[0] = 1;
        request[1] = 1;
        request[2] = 6;
        request[4..8].copy_from_slice(&0x05cb_dc9fu32.to_be_bytes());
        request[9] = 1;
        request[28..34].copy_from_slice(&client);
        request.extend_from_slice(&COOKIE);
        request.push(60);
        request.push(u8::try_from(vendor_class.len()).unwrap());
        request.extend_from_slice(vendor_class.as_bytes());
        request.push(255);
        request.resize(300, 0);
        request
    }

    #[test]
    fn the_reply_names_the_image() {
        let client = [0xe4, 0x8d, 0x8c, 0x96, 0xcb, 0x48];
        let request = parse_request(&routerboot_request(client, "Mips_boot")).unwrap();
        assert_eq!(request.vendor_class.as_deref(), Some("Mips_boot"));
        assert_eq!(request.dhcp_type, None);
        let reply = reply(
            &request,
            Ipv4Addr::new(192, 168, 88, 3),
            Ipv4Addr::new(192, 168, 88, 2),
        );
        assert_eq!(reply.len(), 300);
        assert_eq!(&reply[4..8], &0x05cb_dc9fu32.to_be_bytes());
        assert_eq!(&reply[16..20], &[192, 168, 88, 3]);
        assert_eq!(&reply[20..24], &[192, 168, 88, 2]);
        assert_eq!(&reply[108..114], b"/image");
        // only the end after the cookie, as netinstall-cli
        assert_eq!(reply[240], 255);
    }
}
