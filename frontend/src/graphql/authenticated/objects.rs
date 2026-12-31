//! Scope: The queries of the VLANs, WLANs, their groups and the connections; nothing else.
//!
//! `TopologyHolder.vlanGroups`, `wlanGroups`, `connections` (`backend::topology::objects`):
//! from NetBox alone, each view asks the list and shows its object.
use super::types::{DeviceRef, InterfaceRef};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct VlanGroups {
    pub topology: VlanGroupsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct VlanGroupsTopology {
    pub netbox_url: String,
    pub vlan_groups: Vec<VlanGroupObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanGroupObject {
    pub id: i32,
    pub name: String,
    pub vlans: Vec<VlanObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanObject {
    pub id: i32,
    pub name: String,
    pub vid: i32,
    pub group: ObjectRef,
    pub vni: Option<i32>,
    pub ports: Vec<VlanPort>,
    pub prefixes: Vec<String>,
    pub gateways: Vec<DeviceRef>,
    pub wlans: Vec<ObjectRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanPort {
    pub interface: InterfaceRef,
    pub tagged: bool,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ObjectRef {
    pub id: i32,
    pub name: String,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct WlanGroups {
    pub topology: WlanGroupsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct WlanGroupsTopology {
    pub netbox_url: String,
    pub wlan_groups: Vec<WlanGroupObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WlanGroupObject {
    pub id: i32,
    pub name: String,
    pub controller: Option<DeviceRef>,
    pub aps: Vec<DeviceRef>,
    pub management_vlan: Option<ObjectRef>,
    pub wlans: Vec<WlanObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WlanObject {
    pub id: i32,
    pub ssid: String,
    pub enabled: bool,
    pub vlan: Option<ObjectRef>,
    pub group: ObjectRef,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct Connections {
    pub topology: ConnectionsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct ConnectionsTopology {
    pub netbox_url: String,
    pub connections: Vec<ConnectionObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ConnectionObject {
    pub kind: ConnectionKind,
    pub id: i32,
    pub name: Option<String>,
    pub a: InterfaceRef,
    pub b: Option<InterfaceRef>,
    pub detail: Option<String>,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    Cable,
    Link,
    Tunnel,
    #[cynic(fallback)]
    Other,
}
