//! Scope: The texts of the site page's table of devices and of the sites' table; nothing else.

/// the columns
pub const NAME: &str = "Name";
pub const ADDRESS: &str = "Adresse";
pub const REACHED: &str = "Erreichbar";
pub const BOARD: &str = "Board";
pub const SERIAL: &str = "Seriennummer";
pub const FINDINGS: &str = "Befunde";
pub const DEVICES: &str = "Geräte";
pub const SITE: &str = "Site";
/// the table's title
pub const TITLE: &str = "Geräte";
pub const SITES_TITLE: &str = "Sites";

/// it answered the ping, in `time`
pub fn reached(time: &str) -> String {
    format!("ja · {time}")
}
pub const NOT_REACHED: &str = "nein";
/// the provisioner couldn't ping it (no ICMP where it runs): the error in the tooltip
pub const NOT_PINGED: &str = "nicht gepingt";
