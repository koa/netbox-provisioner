//! Scope: The input naming a helper and its start; nothing else.
//!
//! The input naming a helper and its start (`Helper`, `@oneOf`): what its plan, its preview and
//! the findings after it are computed for. `components::netbox_helper::choice::helper`
//! builds it from the card's choice.
use crate::graphql::schema::schema;

#[derive(cynic::InputObject, Debug, Clone)]
pub enum Helper {
    Loopback(i32),
    Connection(ConnectionInput),
    Disconnect(DisconnectInput),
    Flags(FlagsInput),
    CustomerNet(CustomerNetInput),
    Poe(PoeInput),
    PoeRemove(PoeRemoveInput),
    RadioBridge(RadioBridgeInput),
    RadioDisconnect(RadioDisconnectInput),
    CustomerDisconnect(CustomerDisconnectInput),
    PortVlan(PortVlanInput),
    CableTakeover(CableTakeoverInput),
    BridgeLeave(BridgeLeaveInput),
    NewDevice(NewDeviceInput),
    AddressTakeover(AddressTakeoverInput),
    LeaseTakeover(LeaseTakeoverInput),
    Rename(RenameInput),
    BoardProfile(BoardProfileInput),
    TunnelEndpoint(i32),
    GreTunnel(GreTunnelInput),
    GreTunnelRemove(GreTunnelRemoveInput),
    WireguardTunnel(WireguardTunnelInput),
    TunnelInterface(TunnelInterfaceInput),
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct WireguardTunnelInput {
    pub device: i32,
    pub peer: i32,
    pub bgp_groups: Vec<String>,
    pub mtu: Option<i32>,
    pub port: Option<i32>,
    pub endpoint: Option<String>,
    pub device_waits: Option<bool>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct GreTunnelInput {
    pub device: i32,
    pub peer: i32,
    pub ipsec_profile: Option<i32>,
    pub bgp_groups: Vec<String>,
    pub mtu: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct GreTunnelRemoveInput {
    pub device: i32,
    pub interface: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct TunnelInterfaceInput {
    pub device: i32,
    pub interface: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct BoardProfileInput {
    pub device: i32,
    pub poe_groups: Option<Vec<PoeGroupInput>>,
    pub antenna_gain: Option<i32>,
    pub runs_wireless: Option<bool>,
    pub chip_features: Option<Vec<String>>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct PoeGroupInput {
    pub ports: String,
    pub low: i32,
    pub high: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct RenameInput {
    pub renames: Vec<RenameEntry>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct RenameEntry {
    pub device: i32,
    pub name: String,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct ConnectionInput {
    pub interface: i32,
    pub peer: i32,
    pub mtu: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct DisconnectInput {
    pub device: i32,
    pub interface: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct FlagsInput {
    pub device: i32,
    pub changes: Vec<TagChange>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct TagChange {
    pub interface: i32,
    pub tag: InterfaceTag,
    pub set: bool,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct CustomerNetInput {
    pub device: i32,
    pub target: CustomerNetTarget,
    pub parent: Option<i32>,
    pub length: Option<i32>,
    pub parent_v6: Option<i32>,
    pub dhcp: bool,
    pub dhcp_range: Option<DhcpRangeInput>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct DhcpRangeInput {
    pub first: Option<i32>,
    pub last: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub enum CustomerNetTarget {
    Interface(i32),
    Vlan(i32),
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct PoeInput {
    pub device: i32,
    pub pse: i32,
    pub pd: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct PoeRemoveInput {
    pub device: i32,
    pub port: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct RadioBridgeInput {
    pub ap: i32,
    pub station: i32,
    pub ap_router_port: Option<i32>,
    pub station_router_port: Option<i32>,
    pub ap_address: Option<String>,
    pub station_address: Option<String>,
    pub ssid: Option<String>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct RadioDisconnectInput {
    pub device: i32,
    pub radio: i32,
    pub wireless_link: bool,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct CustomerDisconnectInput {
    pub device: i32,
    pub interface: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct PortVlanInput {
    pub device: i32,
    pub port: i32,
    pub vlan: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct CableTakeoverInput {
    pub port: i32,
    pub peer: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct BridgeLeaveInput {
    pub device: i32,
    pub port: i32,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct NewDeviceInput {
    pub port: i32,
    pub name: String,
    pub device_type: i32,
    pub role: i32,
    pub far_port: String,
    pub wlan_group: Option<i32>,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct AddressTakeoverInput {
    pub device: i32,
    pub interface: i32,
    pub address: String,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct LeaseTakeoverInput {
    pub device: i32,
    pub address: String,
    pub mac: String,
    pub name: String,
    pub device_type: i32,
    pub role: i32,
}

/// A tag the provisioner acts on (`InterfaceTag`); one a newer backend has keeps its name.
#[derive(cynic::Enum, Clone, Debug, PartialEq, Eq)]
pub enum InterfaceTag {
    Ospf,
    Dhcp,
    DhcpClient,
    Nat,
    Internet,
    #[cynic(fallback)]
    Other(String),
}

impl InterfaceTag {
    /// The tag as NetBox names it.
    pub fn slug(&self) -> &str {
        match self {
            InterfaceTag::Ospf => "ospf",
            InterfaceTag::Dhcp => "dhcp",
            InterfaceTag::DhcpClient => "dhcp-client",
            InterfaceTag::Nat => "nat",
            InterfaceTag::Internet => "internet",
            InterfaceTag::Other(other) => other,
        }
    }
}
