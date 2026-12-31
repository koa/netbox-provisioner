//! Scope: The texts of the VLANs, WLANs, their groups and the connections as objects
//! (`pages::objects`).

pub const VLANS: &str = "VLANs";
pub const WLANS: &str = "WLANs";
pub const CONNECTIONS: &str = "Verbindungen";
pub const VLAN: &str = "VLAN";
pub const VLAN_GROUP: &str = "VLAN-Gruppe";
pub const WLAN: &str = "WLAN";
pub const WLAN_GROUP: &str = "WLAN-Gruppe";
pub const CONNECTION: &str = "Verbindung";
pub const IN_NETBOX: &str = "In NetBox";
pub const LOADING: &str = "Wird aus NetBox gelesen";
pub const NOT_FOUND: &str = "Nicht in NetBox";
pub const SEARCH: &str = "Name, VID, SSID, Gerät";
pub const NONE: &str = "Nichts passt zum Filter.";
pub const TAB_OVERVIEW: &str = "Übersicht";
pub const TAB_PORTS: &str = "Ports";
pub const TAB_VLANS: &str = "VLANs";
pub const TAB_WLANS: &str = "WLANs";
pub const TAB_APS: &str = "Access Points";
pub const VID: &str = "VID";
pub const VNI: &str = "VXLAN-VNI";
pub const GROUP: &str = "Gruppe";
pub const NETWORKS: &str = "Netze";
pub const GATEWAYS: &str = "Gateway";
pub const NO_GATEWAY: &str = "keines in NetBox";
pub const ON_VLAN: &str = "VLAN";
pub const SSID: &str = "SSID";
pub const STATE: &str = "Zustand";
pub const ENABLED: &str = "eingeschaltet";
pub const DISABLED: &str = "ausgeschaltet";
pub const CONTROLLER: &str = "Controller";
pub const ACCESS_POINT: &str = "Access Point";
pub const ROLE: &str = "Rolle";
pub const MANAGEMENT_VLAN: &str = "Management-VLAN";
pub const COL_DEVICE: &str = "Gerät";
pub const COL_PORT: &str = "Port";
pub const COL_MODE: &str = "Modus";
pub const UNTAGGED: &str = "untagged";
pub const TAGGED: &str = "tagged";
pub const COL_KIND: &str = "Art";
pub const COL_A: &str = "Ende A";
pub const COL_B: &str = "Ende B";
pub const COL_DETAIL: &str = "Details";
pub const KIND_ALL: &str = "alle";
pub const KIND_CABLE: &str = "Kabel";
pub const KIND_LINK: &str = "Funkstrecke";
pub const KIND_TUNNEL: &str = "Tunnel";
pub const OUTSIDE: &str = "ausserhalb von NetBox";
pub const END_A: &str = "Ende A";
pub const END_B: &str = "Ende B";
pub const DETAIL: &str = "Details";
pub const NONE_HERE: &str = "keine";
/// how many the filter leaves
pub fn hits(shown: usize, total: usize) -> String {
    format!("{shown} von {total}")
}
/// a VLAN as a list names it
pub fn vlan(vid: i32, name: &str) -> String {
    format!("{vid} {name}")
}
