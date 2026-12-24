//! Scope: The query for a device's interfaces by task; not the live checks (`interface_live`).
//!
//! A device's interfaces sorted by task (`DeviceAccess.interfaceView`,
//! `components::device::interfaces`), the findings of `super::findings` grouped onto the rows.
use super::{
    findings::Finding,
    types::{AddressRef, DeviceRef, InterfaceRef, VlanRef},
};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct DeviceInterfacesVariables {
    pub device: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "DeviceInterfacesVariables")]
pub struct DeviceInterfaces {
    pub topology: InterfacesTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(
    graphql_type = "TopologyHolder",
    variables = "DeviceInterfacesVariables"
)]
pub struct InterfacesTopology {
    pub netbox_url: String,
    #[arguments(id: $device)]
    pub device_by_id: Option<InterfacesDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct InterfacesDevice {
    pub interface_view: InterfaceView,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct InterfaceView {
    pub rows: Vec<InterfaceRow>,
    pub device_findings: Vec<Finding>,
    pub other_findings: Vec<Finding>,
    pub loopback_actions: Vec<RowAction>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct InterfaceRow {
    pub task: InterfaceTask,
    pub interface: InterfaceRef,
    pub label: Option<String>,
    pub ports: Vec<InterfaceRef>,
    pub port_rows: Vec<PortRow>,
    pub addresses: Vec<AddressRef>,
    pub ospf: bool,
    pub dhcp: bool,
    pub dhcp_client: bool,
    pub nat: bool,
    pub internet: bool,
    pub mtu: Option<i32>,
    pub untagged_vlan: Option<VlanRef>,
    pub tagged_vlans: Vec<VlanRef>,
    pub far_ends: Vec<InterfaceRef>,
    pub radio_path: Option<RadioPath>,
    pub gateways: Vec<DeviceRef>,
    pub free: bool,
    pub link_check: bool,
    pub findings: Vec<Finding>,
    pub actions: Vec<RowAction>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PortRow {
    pub interface: InterfaceRef,
    pub label: Option<String>,
    pub far_ends: Vec<InterfaceRef>,
    pub actions: Vec<RowAction>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct RadioPath {
    pub router_port: Option<InterfaceRef>,
    pub bridge_port: Option<InterfaceRef>,
    pub radio: Option<InterfaceRef>,
    pub ssid: Option<String>,
    pub peer_radio: Option<InterfaceRef>,
    pub peer_bridge_port: Option<InterfaceRef>,
    pub peer_router_port: Option<InterfaceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct RowAction {
    pub kind: ActionKind,
    pub helper: ActionHelper,
    pub interface: Option<i32>,
    pub peer: Option<InterfaceRef>,
    pub vlan: Option<i32>,
    pub seen: Option<SeenDevice>,
    pub address: Option<String>,
    pub lease: Option<LeaseSeen>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct SeenDevice {
    pub identity: String,
    pub board: String,
    pub interface_name: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LeaseSeen {
    pub mac: String,
    pub name: Option<String>,
}

/// What a row is for (`InterfaceTask`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceTask {
    Loopback,
    Uplink,
    Direct,
    RadioLink,
    Customer,
    Unknown,
    #[cynic(fallback)]
    Other,
}

/// How an action is offered (`ActionKind`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Suggestion,
    Remove,
    AssignRole,
    Edit,
    #[cynic(fallback)]
    Other,
}

/// The helper an action opens (`ActionHelper`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionHelper {
    Loopback,
    BoardProfile,
    Connection,
    Disconnect,
    CustomerNet,
    RadioBridge,
    RadioDisconnect,
    CustomerDisconnect,
    PortVlan,
    CableTakeover,
    Poe,
    PoeRemove,
    Flags,
    BridgeLeave,
    NewDevice,
    AddressTakeover,
    LeaseTakeover,
    TunnelEndpoint,
    GreTunnel,
    GreTunnelRemove,
    TunnelInterface,
    #[cynic(fallback)]
    Other,
}

/// What the device still lacks in NetBox (`DeviceAccess.openSteps`, the card „Was fehlt noch“),
/// with the names of the view's rows for the live checks, which name only the interface.
#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "DeviceInterfacesVariables")]
pub struct DeviceOpenSteps {
    pub topology: OpenStepsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(
    graphql_type = "TopologyHolder",
    variables = "DeviceInterfacesVariables"
)]
pub struct OpenStepsTopology {
    pub netbox_url: String,
    #[arguments(id: $device)]
    pub device_by_id: Option<OpenStepsDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct OpenStepsDevice {
    pub open_steps: Vec<OpenStep>,
    pub interface_view: RowNames,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct OpenStep {
    pub task: Option<InterfaceTask>,
    pub interface: Option<InterfaceRef>,
    pub findings: Vec<Finding>,
    pub action: Option<RowAction>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "InterfaceView")]
pub struct RowNames {
    pub rows: Vec<RowName>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "InterfaceRow")]
pub struct RowName {
    pub interface: InterfaceRef,
}
