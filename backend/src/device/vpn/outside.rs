//! Scope: what the operator of an end outside NetBox enters there for a WireGuard tunnel the
//! provisioner generates (C22, `docs/vpn.md`); not the tunnel on the device
//! (`device::ros::wireguard`) nor the inventory (`device::vpn`).
//!
//! A tunnel with one termination (Z60) has its other end outside NetBox: the provisioner
//! generates this end, but keeps the peers set by hand on it, and the other end is configured
//! by whoever runs it. What it needs of this end is shown as a `wg-quick` config: under
//! `[Interface]` its own addresses in the tunnel (the other host of this end's `/31` or `/30`
//! and `/127`, as BGP takes it) and the port both ends listen at (`tunnel_id`); under `[Peer]`
//! this end's public key (none without `wireguard_secret`), where it is reached (its
//! `outside_ip` or `endpoint`, IPv4 first: whether the other end has IPv6 is unknown), what it
//! allows from it (this end's addresses in the tunnel and the prefixes this end sends over
//! BGP) and, where this end doesn't connect out, a keepalive holding a NAT on the other side
//! open. With BGP groups the ASNs of both ends beside it.
use crate::graphql::scalars::ScalarU64;
use crate::{
    device::ros::{
        bgp,
        wireguard::{self, KEEPALIVE},
    },
    topology::{TunnelData, TunnelEnd, TunnelId, access::device::DeviceAccess},
};
use async_graphql::SimpleObject;
use ipnet::IpNet;

#[cfg(test)]
mod test;

/// What the other end of a tunnel to outside NetBox needs of this one.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct OutsidePeer {
    /// a `wg-quick` config for the other end, without its private key; none without
    /// `wireguard_secret`, which this end's public key follows from
    pub config: Option<Box<str>>,
    /// this end's ASN, where the tunnel carries BGP groups (up to 2³²: not a GraphQL `Int`)
    pub local_as: Option<ScalarU64>,
    /// the other end's ASN (`bgp_remote_asn`)
    pub remote_as: Option<ScalarU64>,
    /// this end's addresses in the tunnel, the other end's BGP neighbors
    pub neighbors: Box<[Box<str>]>,
}

/// What the other end needs of the end `end` at `device`, for a WireGuard tunnel with this one
/// termination only, not `planned`; none for any other. `secret`: `wireguard_secret`, which this end's key
/// follows from.
pub fn outside_peer(
    device: &DeviceAccess,
    id: TunnelId,
    tunnel: &TunnelData,
    end: &TunnelEnd,
    secret: Option<&str>,
) -> Option<OutsidePeer> {
    // only where this end is generated: a planned tunnel has neither it nor its BGP yet
    if &*tunnel.encapsulation != "wireguard"
        || tunnel.ends.len() != 1
        || &*tunnel.status == "planned"
    {
        return None;
    }
    let topology = device.topology();
    let interface = topology.get_interface_by_id(end.interface?)?;
    let own = interface
        .ips()
        .iter()
        .filter_map(|address| address.net())
        .filter(|net| !matches!(net, IpNet::V6(net) if net.addr().is_unicast_link_local()))
        .collect::<Vec<_>>();
    let theirs = own
        .iter()
        .filter_map(|net| {
            let host = bgp::other_host(*net)?;
            Some(format!("{host}/{}", net.prefix_len()))
        })
        .collect::<Vec<_>>();
    let host = |net: &IpNet| match net {
        IpNet::V4(net) => format!("{}/32", net.addr()),
        IpNet::V6(net) => format!("{}/128", net.addr()),
    };
    let plan = bgp::plan(device).ok().flatten();
    let sessions = plan
        .iter()
        .flat_map(|plan| &plan.sessions)
        .filter(|session| session.tunnel == id)
        .collect::<Vec<_>>();
    let mut allowed = own.iter().map(host).collect::<Vec<_>>();
    for session in &sessions {
        allowed.extend(session.sent().iter().map(ToString::to_string));
    }
    let port = tunnel.tunnel_id;
    let reached = wireguard::endpoint(
        None,
        end.outside_ip
            .and_then(|address| topology.ip_address(address))
            .map(|address| address.ip.addr()),
        end.endpoint.as_deref(),
    );
    // this end connects out only as a spoke (`WireguardEnd::connects_out`)
    let keepalive = &*end.role != "spoke" && reached.is_some();
    let config = secret.map(|secret| {
        let public = wireguard::encoded(&wireguard::public_key(&wireguard::private_key(
            secret,
            id,
            interface.id(),
        )));
        let mut lines = vec!["[Interface]".to_string()];
        if !theirs.is_empty() {
            lines.push(format!("Address = {}", theirs.join(", ")));
        }
        if let Some(port) = port {
            lines.push(format!("ListenPort = {port}"));
        }
        lines.push(String::new());
        lines.push("[Peer]".into());
        lines.push(format!("PublicKey = {public}"));
        if let Some(reached) = &reached {
            match port {
                Some(port) if reached.contains(':') => {
                    lines.push(format!("Endpoint = [{reached}]:{port}"))
                }
                Some(port) => lines.push(format!("Endpoint = {reached}:{port}")),
                None => lines.push(format!("Endpoint = {reached}")),
            }
        }
        lines.push(format!("AllowedIPs = {}", allowed.join(", ")));
        if keepalive {
            lines.push(format!("PersistentKeepalive = {}", KEEPALIVE.as_secs()));
        }
        lines.join("\n").into()
    });
    Some(OutsidePeer {
        config,
        local_as: (!sessions.is_empty())
            .then(|| plan.as_ref().map(|plan| u64::from(plan.asn).into()))
            .flatten(),
        remote_as: sessions
            .first()
            .map(|session| u64::from(session.remote_as).into()),
        neighbors: sessions
            .iter()
            .map(|session| session.local.to_string().into())
            .collect(),
    })
}
