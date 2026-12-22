//! Scope: WireGuard of the tunnels NetBox has (C22, `docs/vpn.md`): an interface per tunnel
//! end at the device and a peer for the other end, their keys derived from `wireguard_secret`;
//! not the inventory of what the devices run (`device::vpn`) nor the tunnel's addresses and
//! OSPF, which are the interface's like any other's (`l2::L2Setup::tunnels`).
//!
//! A tunnel is generated when NetBox has it with the encapsulation `wireguard`, not `planned`
//! (`disabled` makes the interface disabled), and its end at an interface of the device: the
//! interface keeps the name of NetBox' interface and listens at the tunnel's `tunnel_id`. Its
//! peer is the other termination: its public key, every address allowed (`0.0.0.0/0`, `::/0`:
//! one interface per pair of ends, the routing decides: the tunnel carries IPv4 and IPv6
//! whatever it runs over), where it is reached ([`endpoint`]: over IPv6 where both ends have an
//! IPv6 `outside_ip`, else over IPv4, at its `outside_ip` or the custom field `endpoint`, a DDNS
//! name RouterOS resolves anew once the address behind it stops answering, else the one global
//! IPv6 at its device's `lo`, `tunnel::loopback`) and, at the end
//! that connects out, a keepalive holding
//! the NAT open: the weaker hub by the devices' `vpn_hub` (none below any), with equal ones
//! the termination NetBox names `spoke`. A
//! tunnel with one termination (the other end outside NetBox, Z60) keeps the peers the device
//! has on it: the outside end's key is nowhere in NetBox.
//!
//! The private key of an end is `HMAC-SHA256(secret, "wireguard <tunnel> <interface>")`
//! (NetBox ids), clamped as X25519 takes it, the public key follows: both ends compute every
//! key themselves, none is stored. Entries the provisioner wrote carry the comment
//! `netbox-provisioner: tunnel <id>` and go with the tunnel; every other WireGuard interface of
//! the device stays as it is, with its peers.
use super::{SetupError, WireguardDataCurrent, WireguardDataTarget};
use crate::topology::{InterfaceId, TunnelId, access::device::DeviceAccess};
use curve25519_dalek::MontgomeryPoint;
use hmac::{Hmac, KeyInit, Mac};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use mikrotik_model::{
    ascii::AsciiString,
    model::{InterfaceWireguardByName, InterfaceWireguardCfg, InterfaceWireguardPeersCfg},
};
use sha2::Sha256;
use std::{collections::HashSet, net::IpAddr, time::Duration};

#[cfg(test)]
mod test;

/// What the comment of an entry the provisioner wrote begins with.
const COMMENT_PREFIX: &str = "netbox-provisioner: tunnel ";
/// The keepalive of a spoke: within the 30 s a NAT keeps a UDP mapping at least.
pub const KEEPALIVE: Duration = Duration::from_secs(25);
/// RouterOS' MTU of a WireGuard interface: 1500 less 80 bytes of WireGuard over IPv6.
const DEFAULT_MTU: u16 = 1420;

/// A WireGuard tunnel's end at a device, as NetBox has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireguardEnd {
    pub tunnel: TunnelId,
    /// NetBox's `tunnel_id`: the port both ends listen at
    pub port: Option<u32>,
    pub disabled: bool,
    pub interface: InterfaceId,
    pub name: AsciiString,
    pub mtu: Option<u16>,
    /// `hub`, `spoke` or `peer`
    pub role: Box<str>,
    /// the device's custom field `vpn_hub`
    pub hub: Option<u32>,
    /// the other termination; none for a tunnel to outside NetBox
    pub other: Option<OtherEnd>,
}

/// The other termination of a [`WireguardEnd`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherEnd {
    pub interface: InterfaceId,
    /// where it is reached ([`endpoint`]); none if it only connects
    pub endpoint: Option<Box<str>>,
    /// its device's custom field `vpn_hub`
    pub hub: Option<u32>,
}

impl WireguardEnd {
    /// Whether this end connects out and holds the NAT open: the other is the stronger hub
    /// (`vpn_hub`, none below any), or both are equal and NetBox names this end `spoke`.
    pub fn connects_out(&self) -> bool {
        connects_out(
            self.hub,
            &self.role,
            self.other.as_ref().map(|other| other.hub),
        )
    }
}

/// Whether the end of a device with `hub` (`vpn_hub`) and NetBox's `role` connects out: the
/// other end (`other_hub`, none outside NetBox) is the stronger hub, or both are equal, or the
/// other is outside NetBox, and NetBox names this end `spoke`.
pub fn connects_out(hub: Option<u32>, role: &str, other_hub: Option<Option<u32>>) -> bool {
    let Some(other_hub) = other_hub else {
        return role == "spoke";
    };
    match hub.cmp(&other_hub) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => role == "spoke",
    }
}

/// The WireGuard tunnels NetBox ends at `device`.
pub fn ends_at(device: &DeviceAccess) -> Vec<WireguardEnd> {
    let topology = device.topology();
    let mut ends = Vec::new();
    for (id, tunnel) in topology.tunnels() {
        if &*tunnel.encapsulation != "wireguard" || &*tunnel.status == "planned" {
            continue;
        }
        for (index, end) in tunnel.ends.iter().enumerate() {
            let Some(interface) = end
                .interface
                .and_then(|interface| topology.get_interface_by_id(interface))
                .filter(|interface| {
                    interface
                        .device()
                        .is_some_and(|owner| owner.id() == device.id())
                })
                .filter(super::tunnel::fits)
            else {
                continue;
            };
            let outside = |end: &crate::topology::TunnelEnd| super::tunnel::explicit(topology, end);
            let other = tunnel
                .ends
                .iter()
                .enumerate()
                .find(|(other, _)| *other != index)
                .and_then(|(_, other)| {
                    let interface = other.interface?;
                    Some(OtherEnd {
                        interface,
                        hub: topology
                            .get_interface_by_id(interface)
                            .and_then(|at| at.device())
                            .and_then(|device| device.vpn_hub()),
                        // the other's loopback only where it has nothing else: a tunnel that
                        // runs over IPv4 or a name keeps doing so
                        endpoint: endpoint(outside(end), outside(other), other.endpoint.as_deref())
                            .or_else(|| {
                                super::tunnel::loopback(topology, other)
                                    .map(|address| address.to_string().into())
                            }),
                    })
                });
            ends.push(WireguardEnd {
                tunnel: *id,
                port: tunnel.tunnel_id,
                disabled: &*tunnel.status == "disabled",
                interface: interface.id(),
                name: AsciiString::from(interface.name()),
                mtu: interface.mtu(),
                role: end.role.clone(),
                hub: device.vpn_hub(),
                other,
            });
        }
    }
    ends.sort_by_key(|end| (end.tunnel, end.interface));
    ends
}

/// Where an end reaches the other: over IPv6 where both have an IPv6 `outside_ip` (`own`,
/// `other`), else at the other's IPv4 `outside_ip` or its `endpoint` (a name, for IPv4), else
/// at its IPv6 all the same; none if the other has neither (it only connects).
pub fn endpoint(
    own: Option<IpAddr>,
    other: Option<IpAddr>,
    name: Option<&str>,
) -> Option<Box<str>> {
    match (own, other) {
        (Some(IpAddr::V6(_)), Some(IpAddr::V6(other))) => Some(other.to_string().into()),
        (_, Some(IpAddr::V4(other))) => Some(other.to_string().into()),
        (_, other) => name
            .map(Into::into)
            .or_else(|| other.map(|other| other.to_string().into())),
    }
}

/// The private key of the end at `interface` of `tunnel`, clamped.
pub fn private_key(secret: &str, tunnel: TunnelId, interface: InterfaceId) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("wireguard {} {}", tunnel.0, interface.0).as_bytes());
    let mut key: [u8; 32] = mac.finalize().into_bytes().into();
    key[0] &= 248;
    key[31] &= 127;
    key[31] |= 64;
    key
}

/// The public key of `private`.
pub fn public_key(private: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(*private).to_bytes()
}

/// A key as RouterOS writes it: base64 with padding.
pub fn encoded(key: &[u8; 32]) -> AsciiString {
    use base64::{Engine, engine::general_purpose::STANDARD};
    AsciiString::from(STANDARD.encode(key).as_str())
}

fn comment(tunnel: TunnelId) -> AsciiString {
    AsciiString::from(format!("{COMMENT_PREFIX}{}", tunnel.0).as_str())
}

fn is_own(comment: Option<&AsciiString>) -> bool {
    comment.is_some_and(|comment| comment.0.starts_with(COMMENT_PREFIX.as_bytes()))
}

/// The WireGuard interfaces on the device the provisioner wrote, also those of a tunnel NetBox
/// has no more: their addresses are its own, not hand-made, and go with them.
pub(super) fn own_interfaces(current: &WireguardDataCurrent) -> impl Iterator<Item = &AsciiString> {
    current
        .wireguard
        .iter()
        .filter(|interface| is_own(interface.0.comment.as_ref()))
        .map(|interface| &interface.0.name)
}

impl WireguardDataTarget {
    pub(in crate::device::ros) fn new(_model: &[u8]) -> Self {
        Self {
            wireguard: Default::default(),
            peers: Default::default(),
        }
    }

    /// The interfaces and peers of `ends` with their keys from `secret`, beside the device's
    /// other WireGuard interfaces (`current`), which stay with their peers; those the
    /// provisioner wrote for a tunnel NetBox has no more go.
    pub(super) fn generate_from(
        &mut self,
        current: &WireguardDataCurrent,
        ends: &[WireguardEnd],
        secret: &str,
    ) -> Result<(), SetupError> {
        let netbox = ends.iter().map(|end| &end.name).collect::<HashSet<_>>();
        let outside = ends
            .iter()
            .filter(|end| end.other.is_none())
            .map(|end| &end.name)
            .collect::<HashSet<_>>();
        let kept = current
            .wireguard
            .iter()
            .filter(|interface| {
                !netbox.contains(&interface.0.name) && !is_own(interface.0.comment.as_ref())
            })
            .map(|interface| &interface.0.name)
            .collect::<HashSet<_>>();
        for interface in current
            .wireguard
            .iter()
            .filter(|interface| kept.contains(&interface.0.name))
        {
            self.wireguard
                .insert(interface.0.name.clone(), interface.clone());
        }
        for peer in current.peers.iter().filter(|peer| {
            kept.contains(&peer.data.interface) || outside.contains(&peer.data.interface)
        }) {
            self.peers.insert(
                (peer.data.interface.clone(), peer.data.public_key.clone()),
                peer.data.clone(),
            );
        }
        for end in ends {
            let port = end
                .port
                .and_then(|port| u16::try_from(port).ok())
                .filter(|port| *port > 0)
                .ok_or_else(|| SetupError::WireguardWithoutPort {
                    interface: end.name.to_string().into(),
                })?;
            let private = private_key(secret, end.tunnel, end.interface);
            self.wireguard.insert(
                end.name.clone(),
                InterfaceWireguardByName(InterfaceWireguardCfg {
                    comment: Some(comment(end.tunnel)),
                    disabled: end.disabled,
                    listen_port: port,
                    mtu: end.mtu.unwrap_or(DEFAULT_MTU),
                    name: end.name.clone(),
                    private_key: encoded(&private),
                }),
            );
            let Some(other) = &end.other else {
                continue;
            };
            let other_public = encoded(&public_key(&private_key(
                secret,
                end.tunnel,
                other.interface,
            )));
            self.peers.insert(
                (end.name.clone(), other_public.clone()),
                InterfaceWireguardPeersCfg {
                    allowed_address: [IpNet::V4(Ipv4Net::default()), IpNet::V6(Ipv6Net::default())]
                        .into(),
                    comment: Some(comment(end.tunnel)),
                    disabled: false,
                    endpoint_address: other.endpoint.as_deref().map(AsciiString::from),
                    // RouterOS reports 0 for a peer without endpoint (CHR 7.24.6)
                    endpoint_port: Some(other.endpoint.as_ref().map_or(0, |_| port)),
                    interface: end.name.clone(),
                    persistent_keepalive: end.connects_out().then_some(KEEPALIVE),
                    preshared_key: None,
                    public_key: other_public,
                },
            );
        }
        Ok(())
    }
}
