//! Scope: The texts of a location's page (`pages::location`).

pub const KIND: &str = "Standort";
pub const SITE: &str = "Site";
pub const PATH: &str = "Pfad";
pub const IN_NETBOX: &str = "In NetBox";
pub const LOADING: &str = "Wird aus NetBox gelesen";
pub const NOT_FOUND: &str = "Standort nicht in NetBox";
pub const TAB_DEVICES: &str = "Geräte";
/// the residents with a device at the location
pub const RESIDENTS: &str = "Anwohner";
/// the card of the devices without RouterOS at the location
pub const OTHER_DEVICES: &str = "Weitere Geräte";
pub const OTHER_DEVICES_INTRO: &str = "Geräte ohne RouterOS an diesem Standort und darunter, aus NetBox; der Provisioner konfiguriert sie nicht.";
