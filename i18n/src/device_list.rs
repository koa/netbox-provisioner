//! Scope: The texts of the list of every device (`pages::device_list`).

pub const TITLE: &str = "Geräte";
pub const INTRO: &str = "Alle Geräte aller Sites, nach Site und Standort, in NetBox' Reihenfolge; \
    der Zustand ist der letzte gelesene.";
pub const SEARCH: &str = "Name, Seriennummer, RouterOS";
pub const STATE: &str = "Zustand";
pub const STATE_ALL: &str = "alle";
pub const STATE_REACHED: &str = "erreicht";
pub const STATE_UNREACHED: &str = "nicht erreicht";
pub const STATE_UNREAD: &str = "nie gelesen";
pub const ONLY_PROBLEMS: &str = "nur mit Problemen";
pub const COL_NAME: &str = "Name";
pub const COL_STATE: &str = "Zustand";
pub const COL_ROUTEROS: &str = "RouterOS";
pub const COL_BOARD: &str = "Board";
pub const COL_FINDINGS: &str = "Befunde";
pub const NONE: &str = "Kein Gerät passt zum Filter.";
pub const NO_LOCATION: &str = "Ohne Standort";
pub const LOADING: &str = "Geräte werden gelesen";
/// how many devices the filter leaves
pub fn hits(shown: usize, total: usize) -> String {
    format!("{shown} von {total}")
}
/// the chip of a filter, with what removes it
pub fn chip_remove(filter: &str) -> String {
    format!("Filter „{filter}“ entfernen")
}
