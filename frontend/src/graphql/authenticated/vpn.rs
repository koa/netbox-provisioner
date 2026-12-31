//! Scope: The query of the page „VPNs“; nothing else.
//!
//! What VPNs and BGP sessions every site's routers run, as they report them (`vpnInventory`,
//! C22, `docs/vpn.md`).
use super::types::{DeviceRef, ErrorInfo, WideInt};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct VpnsVariables {
    pub device: Option<i32>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "VpnsVariables")]
pub struct Vpns {
    pub topology: VpnTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "VpnsVariables")]
pub struct VpnTopology {
    #[arguments(deviceId: $device)]
    pub vpn_inventory: VpnOverview,
    /// NetBox' web UI, ending in `/`
    pub netbox_url: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VpnOverview {
    pub devices: Vec<DeviceVpn>,
}

impl VpnOverview {
    /// How many routers have a tunnel or a BGP session.
    pub fn with_vpn(&self) -> usize {
        self.devices
            .iter()
            .filter(|device| device.has_any())
            .count()
    }
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DeviceVpn {
    pub device: DeviceRef,
    pub inventory: Option<VpnInventory>,
    pub error: Option<ErrorInfo>,
}

impl DeviceVpn {
    /// Whether it has a tunnel or a BGP session.
    pub fn has_any(&self) -> bool {
        self.inventory.as_ref().is_some_and(|inventory| {
            !inventory.tunnels.is_empty()
                || !inventory.bgp_sessions.is_empty()
                || !inventory.netbox_only.is_empty()
        })
    }
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VpnInventory {
    pub tunnels: Vec<TunnelSeen>,
    pub bgp_sessions: Vec<BgpSessionSeen>,
    pub netbox_only: Vec<TunnelInNetbox>,
}

/// What NetBox has of a tunnel at the device.
#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelInNetbox {
    pub id: i32,
    pub name: String,
    pub encapsulation: String,
    pub status: String,
    pub role: String,
    pub interface: String,
    pub other_end: Option<String>,
    pub outside_peer: Option<OutsidePeer>,
}

/// What the other end of a tunnel to outside NetBox needs of this one.
#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct OutsidePeer {
    /// a `wg-quick` config; none without `wireguard_secret`
    pub config: Option<String>,
    pub local_as: Option<WideInt>,
    pub remote_as: Option<WideInt>,
    pub neighbors: Vec<String>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelSeen {
    pub kind: TunnelKind,
    pub name: String,
    pub comment: Option<String>,
    pub state: TunnelState,
    pub local: Option<String>,
    pub remote: Option<String>,
    pub ipsec: bool,
    pub peers: Vec<WireguardPeerSeen>,
    pub netbox: Option<TunnelInNetbox>,
    pub kind_differs: bool,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelKind {
    Wireguard,
    Gre,
    Gre6,
    Ipip,
    Eoip,
    OpenvpnClient,
    OpenvpnServer,
    Ipsec,
    #[cynic(fallback)]
    Other,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelState {
    Up,
    Down,
    Disabled,
    #[cynic(fallback)]
    Other,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WireguardPeerSeen {
    pub name: Option<String>,
    pub comment: Option<String>,
    pub disabled: bool,
    pub endpoint: Option<String>,
    pub current_endpoint: Option<String>,
    /// nanoseconds
    pub last_handshake: Option<u64>,
    pub allowed_address: Option<String>,
    /// nanoseconds
    pub persistent_keepalive: Option<u64>,
    pub up: bool,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BgpSessionSeen {
    pub name: String,
    pub remote_address: Option<String>,
    pub remote_as: Option<WideInt>,
    pub local_as: Option<WideInt>,
    pub established: bool,
    pub uptime: Option<String>,
    pub prefix_count: Option<i32>,
}
