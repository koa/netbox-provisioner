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
/// a cable's or link's ends read live (`device::link_check`)
pub const CHECK_LINK: &str = "Strecke prüfen";
pub const LOADING: &str = "Wird aus NetBox gelesen";
pub const NOT_FOUND: &str = "Nicht in NetBox";
pub const SEARCH: &str = "Name, VID, SSID, Gerät";
pub const NONE: &str = "Nichts passt zum Filter.";
/// the search of the connections' list
pub const SEARCH_CONNECTIONS: &str = "Gerät, Port, Name, Kabeltyp";
pub const ONLY_PROBLEMS: &str = "nur mit Problemen";
/// a cell without a value
pub const NONE_SHORT: &str = "–";
/// a connection's state in the LSDB (the network map's words)
pub const COL_STATE: &str = "Zustand";
pub const STATE_READING: &str = "Zustand wird gelesen";
pub const STATE_UP: &str = "Ok";
pub const STATE_DOWN: &str = "unterbrochen";
pub const STATE_V3_DOWN: &str = "nur IPv4";
pub const STATE_NOT_OSPF: &str = "ohne OSPF";
pub const TAB_OVERVIEW: &str = "Übersicht";
pub const TAB_PORTS: &str = "Ports";
pub const TAB_VLANS: &str = "VLANs";
pub const TAB_WLANS: &str = "WLANs";
pub const TAB_APS: &str = "Access Points";
pub const TAB_CLIENTS: &str = "Clients";
/// a WLAN without VLAN: its clients reach nothing, the provisioner finds none
pub const NO_VLAN_NO_CLIENTS: &str = "Ohne VLAN in NetBox: keine Clients zu lesen.";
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
pub const PORT: &str = "Port";
pub const TAB_CONNECTION: &str = "Verbindung";
pub const LABEL: &str = "Label";
pub const PORT_KIND: &str = "Art";
pub const UNTAGGED_VLAN: &str = "VLAN untagged";
pub const TAGGED_VLANS: &str = "VLANs tagged";
pub const ADDRESSES: &str = "Adressen";
pub const MTU: &str = "MTU";
pub const POE: &str = "PoE";
pub const BRIDGE: &str = "Bridge";
pub const BRIDGE_PORTS: &str = "Ports der Bridge";
pub const TAGS: &str = "Tags";
pub const NOTHING_CONNECTED: &str =
    "Kein Kabel und keine Funkstrecke zu einem anderen Gerät in NetBox.";
pub const ACTIONS: &str = "Aktionen";
pub const ACTIONS_AT_PORTS: &str =
    "Helfer und Live-Prüfung stehen in der Zeile des Ports unter „Ports“.";
pub const TO_PORTS: &str = "Zu den Ports";
/// the head of a port: its device and name
pub fn port_title(device: &str, port: &str) -> String {
    format!("{device} {port}")
}
pub const KIND_ETHERNET: &str = "Ethernet";
pub const KIND_WIRELESS: &str = "Funk";
pub const KIND_LOOPBACK: &str = "Loopback";
pub const KIND_BRIDGE: &str = "Bridge";
pub const KIND_VIRTUAL: &str = "virtuell (VLAN, Tunnel, VXLAN)";
pub const POE_PSE: &str = "speist (PSE)";
pub const POE_PD: &str = "wird gespeist (PD)";
pub const UNKNOWN_VALUE: &str = "unbekannt";
