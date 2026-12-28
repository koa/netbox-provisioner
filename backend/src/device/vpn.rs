//! Scope: What VPNs and BGP sessions the routers run, as they report them (C22's inventory,
//! `docs/vpn.md`); not what NetBox has of them, nor changing them.
//!
//! `Query.topology.vpnInventory`: every RouterOS device of a site, or of every site, read at
//! once (tables up to [`VPN_AGE`] old), each with its tunnels (WireGuard with its peers, GRE,
//! GRE6, IPIP, EoIP, the OpenVPN client and the server's bindings, IPsec peers) and BGP
//! sessions. A table a device hasn't counts as empty (`collect_if_present`). No secret leaves
//! here: keys, passphrases and passwords are read with their tables but never shown.
//!
//! Beside each tunnel what NetBox has of it: the tunnel whose termination is the device's
//! interface of the same name (`netbox_ends`), and whether its encapsulation fits the kind
//! (`fits`); a termination at the device without such a tunnel on it is `netbox_only`.
use crate::{
    Error,
    device::access::collect_if_present,
    error_info::ErrorInfo,
    facts::Freshness,
    graphql::scalars::{ScalarDuration, ScalarU64},
    topology::{
        access::{DeviceTarget, device::DeviceAccess},
        findings::{DeviceRef, device_ref},
        natural::{naturalize, naturalize_interface},
    },
};
use async_graphql::{Enum, SimpleObject, futures_util::future::join_all};
use mikrotik_model::{
    ascii::AsciiString,
    command::Reads,
    model::{
        InterfaceEoipState, InterfaceGre6SeenState, InterfaceGreState, InterfaceIpipState,
        InterfaceOvpnClientState, InterfaceOvpnServerState, InterfaceWireguardSeenPeersState,
        InterfaceWireguardSeenState, IpIpsecSeenPeerState, IpIpsecSeenPolicyState,
        RoutingBgpSessionState,
    },
};
use std::time::Duration;

pub mod outside;
#[cfg(test)]
mod test;

/// How old the tables may be.
pub const VPN_AGE: Duration = Duration::from_secs(30);

/// A WireGuard peer counts as up while its last handshake is younger: WireGuard handshakes
/// anew every 2 min while the tunnel carries anything, and with `persistent-keepalive` it
/// always does.
pub const HANDSHAKE_UP: Duration = Duration::from_secs(180);

/// The routers read, with what each runs.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct VpnOverview {
    /// every RouterOS device read, by NetBox's order of its name
    pub devices: Box<[DeviceVpn]>,
}

/// One router's VPNs, or why they couldn't be read.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct DeviceVpn {
    pub device: DeviceRef,
    pub inventory: Option<VpnInventory>,
    pub error: Option<ErrorInfo>,
}

/// What a device runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, SimpleObject)]
pub struct VpnInventory {
    /// by kind, then by name
    pub tunnels: Box<[TunnelSeen]>,
    /// by name
    pub bgp_sessions: Box<[BgpSessionSeen]>,
    /// the tunnels NetBox ends at an interface of the device that has no tunnel of that name,
    /// by interface
    pub netbox_only: Box<[TunnelInNetbox]>,
}

/// What NetBox has of a tunnel at one of the device's interfaces.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelInNetbox {
    /// the tunnel's NetBox id
    pub id: u32,
    pub name: Box<str>,
    /// `wireguard`, `gre`, `ipsec-tunnel`, …
    pub encapsulation: Box<str>,
    pub status: Box<str>,
    /// this end's role: `peer`, `hub`, `spoke`
    pub role: Box<str>,
    /// the interface in NetBox, the tunnel's name on the device
    pub interface: Box<str>,
    /// the other end: device and interface, or the tunnel's description where it is outside
    /// NetBox (one termination only)
    pub other_end: Option<Box<str>>,
    /// what the other end needs of this one, where it is outside NetBox and the provisioner
    /// generates this end (WireGuard)
    pub outside_peer: Option<outside::OutsidePeer>,
}

/// The kind of a tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Enum)]
pub enum TunnelKind {
    Wireguard,
    Gre,
    #[graphql(name = "GRE6")]
    Gre6,
    Ipip,
    Eoip,
    /// `/interface/ovpn-client`
    OpenvpnClient,
    /// a client's interface on the server by name (`/interface/ovpn-server`)
    OpenvpnServer,
    /// an IPsec peer of its own, not the one a tunnel's `ipsec-secret` makes
    Ipsec,
}

/// Whether a tunnel carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum TunnelState {
    /// running; WireGuard: a peer's handshake younger than [`HANDSHAKE_UP`]; IPsec: a
    /// policy's phase 2 established
    Up,
    Down,
    Disabled,
}

/// One tunnel of a device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelSeen {
    pub kind: TunnelKind,
    /// the interface; an IPsec peer's name
    pub name: Box<str>,
    pub comment: Option<Box<str>>,
    pub state: TunnelState,
    /// this end: the local address, WireGuard's listen port
    pub local: Option<Box<str>>,
    /// the other end: the remote address, the server an OpenVPN client connects to, the user
    /// of a server's binding
    pub remote: Option<Box<str>>,
    /// IPsec under it (GRE's `ipsec-secret`)
    pub ipsec: bool,
    /// a WireGuard interface's peers
    pub peers: Box<[WireguardPeerSeen]>,
    /// NetBox's tunnel at the interface of this name, none where NetBox has none
    pub netbox: Option<TunnelInNetbox>,
    /// NetBox's encapsulation doesn't fit the kind (`wireguard` at a GRE tunnel)
    pub kind_differs: bool,
}

/// A peer of a WireGuard interface.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WireguardPeerSeen {
    pub name: Option<Box<str>>,
    pub comment: Option<Box<str>>,
    pub disabled: bool,
    /// what it is set to reach (a name or an address, and the port); none: it waits for the
    /// other end
    pub endpoint: Option<Box<str>>,
    /// where the other end was last seen
    pub current_endpoint: Option<Box<str>>,
    pub last_handshake: Option<ScalarDuration>,
    pub allowed_address: Option<Box<str>>,
    pub persistent_keepalive: Option<ScalarDuration>,
    /// its last handshake is younger than [`HANDSHAKE_UP`]
    pub up: bool,
}

/// A BGP session of a device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct BgpSessionSeen {
    pub name: Box<str>,
    pub remote_address: Option<Box<str>>,
    /// a 4-byte AS goes past GraphQL's `Int`
    pub remote_as: Option<ScalarU64>,
    pub local_as: Option<ScalarU64>,
    pub established: bool,
    pub uptime: Option<Box<str>>,
    /// the prefixes it took
    pub prefix_count: Option<u32>,
}

/// The tables the inventory is made of, as a device answered them.
#[derive(Default)]
pub struct VpnTables {
    pub wireguard: Box<[InterfaceWireguardSeenState]>,
    pub wireguard_peers: Box<[InterfaceWireguardSeenPeersState]>,
    pub gre: Box<[InterfaceGreState]>,
    pub gre6: Box<[InterfaceGre6SeenState]>,
    pub ipip: Box<[InterfaceIpipState]>,
    pub eoip: Box<[InterfaceEoipState]>,
    pub ovpn_clients: Box<[InterfaceOvpnClientState]>,
    pub ovpn_bindings: Box<[InterfaceOvpnServerState]>,
    pub ipsec_peers: Box<[IpIpsecSeenPeerState]>,
    pub ipsec_policies: Box<[IpIpsecSeenPolicyState]>,
    pub bgp_sessions: Box<[RoutingBgpSessionState]>,
}

impl VpnTables {
    async fn read(api: &impl Reads) -> Result<VpnTables, Error> {
        Ok(VpnTables {
            wireguard: collect_if_present(api).await?,
            wireguard_peers: collect_if_present(api).await?,
            gre: collect_if_present(api).await?,
            gre6: collect_if_present(api).await?,
            ipip: collect_if_present(api).await?,
            eoip: collect_if_present(api).await?,
            ovpn_clients: collect_if_present(api).await?,
            ovpn_bindings: collect_if_present(api).await?,
            ipsec_peers: collect_if_present(api).await?,
            ipsec_policies: collect_if_present(api).await?,
            bgp_sessions: collect_if_present(api).await?,
        })
    }
}

/// Every RouterOS device of `devices`, read at once.
pub async fn read_all(devices: Vec<DeviceAccess>) -> VpnOverview {
    let mut devices = devices
        .into_iter()
        .filter(DeviceAccess::has_routeros)
        .collect::<Vec<_>>();
    devices.sort_by_cached_key(|device| naturalize(device.name()));
    VpnOverview {
        devices: join_all(devices.iter().map(read_device))
            .await
            .into_iter()
            .collect(),
    }
}

async fn read_device(device: &DeviceAccess) -> DeviceVpn {
    let read = async {
        let Some(accessible) = device.connect(DeviceTarget::default()).await? else {
            return Err(Error::MissingCredentials);
        };
        let tables = VpnTables::read(&accessible.reader().at(Freshness::MaxAge(VPN_AGE))).await?;
        Ok(of_device(
            device,
            &tables,
            crate::config::CONFIG.wireguard_secret.as_deref(),
        ))
    };
    let (inventory, error) = match read.await {
        Ok(inventory) => (Some(inventory), None),
        Err(error) => (None, Some(ErrorInfo::from(&error))),
    };
    DeviceVpn {
        device: device_ref(device),
        inventory,
        error,
    }
}

/// What `device` runs, as its `tables` say, beside what NetBox has of it; `secret`:
/// `wireguard_secret`, for the keys of the ends the provisioner generates.
pub fn of_device(device: &DeviceAccess, tables: &VpnTables, secret: Option<&str>) -> VpnInventory {
    compare(inventory(tables), &netbox_ends(device, secret))
}

fn text(value: &AsciiString) -> Box<str> {
    value.to_string().into()
}

/// A value that says something: not empty, not RouterOS' "any" address.
fn given(value: &Option<AsciiString>) -> Option<Box<str>> {
    value
        .as_ref()
        .map(text)
        .filter(|value| !value.is_empty() && !matches!(&**value, "0.0.0.0" | "::"))
}

fn state(disabled: Option<bool>, up: bool) -> TunnelState {
    if disabled == Some(true) {
        TunnelState::Disabled
    } else if up {
        TunnelState::Up
    } else {
        TunnelState::Down
    }
}

/// The inventory of `tables`: the pure part, testable with rows built by hand.
pub fn inventory(tables: &VpnTables) -> VpnInventory {
    // the phase 2 of IPsec, by the peer's name: a tunnel's `ipsec-secret` makes a peer named
    // after the tunnel
    let established = |peer: &str| {
        tables.ipsec_policies.iter().any(|policy| {
            policy.peer.as_ref().is_some_and(|p| p.to_string() == peer)
                && policy
                    .ph_2_state
                    .as_ref()
                    .is_some_and(|s| s.to_string() == "established")
        })
    };
    // the provisioner's IPsec of a GRE tunnel (`device::ros::ipsec`): its peer carries the
    // comment of the tunnel's GRE6 interface and belongs to that one, no tunnel of its own
    let own_ipsec = |comment: &Option<AsciiString>| {
        let comment = given(comment).filter(|c| c.starts_with("netbox-provisioner: tunnel "))?;
        tables
            .ipsec_peers
            .iter()
            .find(|peer| given(&peer.comment).as_deref() == Some(&*comment))
            .map(|peer| text(&peer.name))
    };
    let mut tunnels = Vec::new();
    for interface in &tables.wireguard {
        let name = text(&interface.name);
        let peers = tables
            .wireguard_peers
            .iter()
            .filter(|peer| text(&peer.interface) == name)
            .map(peer_seen)
            .collect::<Box<[_]>>();
        tunnels.push(TunnelSeen {
            kind: TunnelKind::Wireguard,
            state: state(
                interface.disabled,
                peers.iter().any(|peer| peer.up && !peer.disabled),
            ),
            name,
            comment: given(&interface.comment),
            local: interface
                .listen_port
                .map(|port| format!("Port {port}").into()),
            remote: None,
            ipsec: false,
            peers,
            netbox: None,
            kind_differs: false,
        });
    }
    macro_rules! point_to_point {
        ($rows:expr, $kind:expr) => {
            for row in $rows.iter() {
                let name = text(&row.name);
                // IPsec by `ipsec-secret` (a peer named after the interface), or the
                // provisioner's own of the tunnel
                let peer = own_ipsec(&row.comment)
                    .or_else(|| given(&row.ipsec_secret).map(|_| name.clone()));
                let ipsec = peer.is_some();
                let up = row.running == Some(true) && peer.is_none_or(|peer| established(&peer));
                tunnels.push(TunnelSeen {
                    kind: $kind,
                    state: state(row.disabled, up),
                    comment: given(&row.comment),
                    local: given(&row.local_address),
                    remote: given(&row.remote_address),
                    ipsec,
                    peers: Box::default(),
                    netbox: None,
                    kind_differs: false,
                    name,
                });
            }
        };
    }
    point_to_point!(tables.gre, TunnelKind::Gre);
    point_to_point!(tables.gre6, TunnelKind::Gre6);
    point_to_point!(tables.ipip, TunnelKind::Ipip);
    point_to_point!(tables.eoip, TunnelKind::Eoip);
    for client in &tables.ovpn_clients {
        tunnels.push(TunnelSeen {
            kind: TunnelKind::OpenvpnClient,
            name: text(&client.name),
            comment: given(&client.comment),
            state: state(client.disabled, client.running == Some(true)),
            local: None,
            remote: given(&client.connect_to).map(|to| match client.port {
                Some(port) => format!("{to}:{port}").into(),
                None => to,
            }),
            ipsec: false,
            peers: Box::default(),
            netbox: None,
            kind_differs: false,
        });
    }
    for binding in &tables.ovpn_bindings {
        tunnels.push(TunnelSeen {
            kind: TunnelKind::OpenvpnServer,
            name: text(&binding.name),
            comment: given(&binding.comment),
            state: state(binding.disabled, binding.running == Some(true)),
            local: None,
            remote: given(&binding.user),
            ipsec: false,
            peers: Box::default(),
            netbox: None,
            kind_differs: false,
        });
    }
    let of_gre6 = tables
        .gre6
        .iter()
        .filter_map(|row| own_ipsec(&row.comment))
        .collect::<std::collections::HashSet<_>>();
    for peer in tables
        .ipsec_peers
        .iter()
        .filter(|peer| peer.dynamic != Some(true) && !of_gre6.contains(&text(&peer.name)))
    {
        let name = text(&peer.name);
        tunnels.push(TunnelSeen {
            kind: TunnelKind::Ipsec,
            state: state(peer.disabled, established(&name)),
            comment: given(&peer.comment),
            local: given(&peer.local_address),
            remote: given(&peer.address),
            ipsec: true,
            peers: Box::default(),
            netbox: None,
            kind_differs: false,
            name,
        });
    }
    tunnels.sort_by_cached_key(|tunnel| (tunnel.kind, naturalize_interface(&tunnel.name)));
    let mut bgp_sessions = tables
        .bgp_sessions
        .iter()
        .map(|session| BgpSessionSeen {
            name: text(&session.name),
            remote_address: given(&session.remote_address),
            remote_as: session.remote_as.map(|number| u64::from(number).into()),
            local_as: session.local_as.map(|number| u64::from(number).into()),
            established: session.established == Some(true),
            uptime: given(&session.uptime),
            prefix_count: session.prefix_count,
        })
        .collect::<Vec<_>>();
    bgp_sessions.sort_by_cached_key(|session| naturalize(&session.name));
    VpnInventory {
        tunnels: tunnels.into(),
        bgp_sessions: bgp_sessions.into(),
        netbox_only: Box::default(),
    }
}

/// Whether NetBox's `encapsulation` fits a tunnel of `kind`.
pub fn fits(kind: TunnelKind, encapsulation: &str) -> bool {
    match kind {
        TunnelKind::Wireguard => encapsulation == "wireguard",
        // EoIP is GRE underneath; NetBox has no choice of its own for it
        TunnelKind::Gre | TunnelKind::Gre6 | TunnelKind::Eoip => encapsulation == "gre",
        TunnelKind::Ipip => encapsulation == "ip-ip",
        TunnelKind::OpenvpnClient | TunnelKind::OpenvpnServer => encapsulation == "openvpn",
        TunnelKind::Ipsec => encapsulation.starts_with("ipsec-"),
    }
}

/// `inventory` with NetBox's tunnels at the device (`netbox`, [`netbox_ends`]) beside its own:
/// matched by the interface's name; one NetBox has and the device hasn't is `netbox_only`.
pub fn compare(mut inventory: VpnInventory, netbox: &[TunnelInNetbox]) -> VpnInventory {
    let mut tunnels = inventory.tunnels.into_vec();
    let mut netbox_only = Vec::new();
    for end in netbox {
        match tunnels
            .iter_mut()
            .find(|tunnel| tunnel.netbox.is_none() && *tunnel.name == *end.interface)
        {
            Some(tunnel) => {
                tunnel.kind_differs = !fits(tunnel.kind, &end.encapsulation);
                tunnel.netbox = Some(end.clone());
            }
            None => netbox_only.push(end.clone()),
        }
    }
    netbox_only.sort_by_cached_key(|end| naturalize_interface(&end.interface));
    inventory.tunnels = tunnels.into();
    inventory.netbox_only = netbox_only.into();
    inventory
}

/// NetBox's tunnels ending at an interface of `device`, with their other end.
pub fn netbox_ends(device: &DeviceAccess, secret: Option<&str>) -> Vec<TunnelInNetbox> {
    let topology = device.topology();
    let interface_name = |id| topology.get_interface_by_id(id);
    let mut ends = Vec::new();
    for (id, tunnel) in topology.tunnels() {
        for (index, end) in tunnel.ends.iter().enumerate() {
            let Some(interface) = end.interface.and_then(interface_name) else {
                continue;
            };
            if interface
                .device()
                .is_none_or(|owner| owner.id() != device.id())
            {
                continue;
            }
            let other_ends = tunnel
                .ends
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(
                    |(_, other)| match other.interface.and_then(interface_name) {
                        Some(at) => format!(
                            "{} {}",
                            at.device()
                                .map(|device| device.name().to_string())
                                .unwrap_or_default(),
                            at.name()
                        ),
                        None => other.role.to_string(),
                    },
                )
                .collect::<Vec<_>>();
            let other_end = if other_ends.is_empty() {
                Some(tunnel.description.clone()).filter(|description| !description.is_empty())
            } else {
                Some(other_ends.join(", ").into())
            };
            ends.push(TunnelInNetbox {
                id: id.0,
                name: tunnel.name.clone(),
                encapsulation: tunnel.encapsulation.clone(),
                status: tunnel.status.clone(),
                role: end.role.clone(),
                interface: interface.name().into(),
                other_end,
                outside_peer: outside::outside_peer(device, *id, tunnel, end, secret),
            });
        }
    }
    ends
}

fn peer_seen(peer: &InterfaceWireguardSeenPeersState) -> WireguardPeerSeen {
    let endpoint = given(&peer.endpoint_address).map(|address| match peer.endpoint_port {
        Some(port) if port != 0 => format!("{address}:{port}").into(),
        _ => address,
    });
    let current_endpoint =
        given(&peer.current_endpoint_address).map(|address| match peer.current_endpoint_port {
            Some(port) if port != 0 => format!("{address}:{port}").into(),
            _ => address,
        });
    WireguardPeerSeen {
        name: given(&peer.name),
        comment: given(&peer.comment),
        disabled: peer.disabled == Some(true),
        endpoint,
        current_endpoint,
        last_handshake: peer.last_handshake.map(ScalarDuration::from),
        allowed_address: given(&peer.allowed_address),
        persistent_keepalive: peer
            .persistent_keepalive
            .filter(|keepalive| !keepalive.is_zero())
            .map(ScalarDuration::from),
        up: peer
            .last_handshake
            .is_some_and(|handshake| handshake < HANDSHAKE_UP),
    }
}
