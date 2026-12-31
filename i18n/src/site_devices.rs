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
/// the row of the devices without a NetBox location
pub const NO_LOCATION: &str = "Ohne Standort";
/// a site or location without a device the provisioner configures (RouterOS)
pub const NO_DEVICES: &str = "Keine RouterOS-Geräte hier.";
pub const SITES_TITLE: &str = "Sites";

/// it answered the ping, in `time`
pub fn reached(time: &str) -> String {
    format!("ja · {time}")
}
pub const NOT_REACHED: &str = "nein";
/// the provisioner couldn't ping it (no ICMP where it runs): the error in the tooltip
pub const NOT_PINGED: &str = "nicht gepingt";

/// the figures in the head of a site's page
pub const FIGURE_REACHED: &str = "Im OSPF erreicht";
pub const FIGURE_DIFFERS: &str = "Weichen ab";
pub const FIGURE_FINDINGS: &str = "Fehler und Warnungen";
/// `reached` of the `of` devices the map has
pub fn reached_of(reached: usize, of: usize) -> String {
    format!("{reached} von {of}")
}
/// `differ` of the `read` devices whose diff is stored; none read yet
pub fn differ_of(differ: usize, read: usize) -> String {
    match read {
        0 => "noch nicht gelesen".to_string(),
        read => format!("{differ} von {read} gelesenen"),
    }
}
