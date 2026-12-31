//! Scope: The texts of the jump search in the masthead (`components::frame::jump`).

pub const PLACEHOLDER: &str = "Springen zu … (Name, Adresse, MAC, VID, SSID)";
pub const NONE: &str = "Nichts gefunden";
pub const LOADING: &str = "Verzeichnis wird gelesen";
pub const KIND_DEVICE: &str = "Gerät";
pub const KIND_PORT: &str = "Port";
pub const KIND_SITE: &str = "Site";
pub const KIND_LOCATION: &str = "Standort";
pub const KIND_VLAN_GROUP: &str = "VLAN-Gruppe in NetBox";
pub const KIND_VLAN: &str = "VLAN in NetBox";
pub const KIND_WLAN_GROUP: &str = "WLAN-Gruppe in NetBox";
pub const KIND_WLAN: &str = "WLAN in NetBox";
pub const KIND_PREFIX: &str = "Prefix in NetBox";
/// a hit found by another word than its name: what it matched
pub fn matched(kind: &str, term: &str) -> String {
    format!("{kind} · {term}")
}
