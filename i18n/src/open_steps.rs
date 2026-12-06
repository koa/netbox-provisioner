//! Scope: The texts of the device page's card „Was fehlt noch“; nothing else.
pub const TITLE: &str = "Was fehlt noch";
/// every stage done, the card shrinks to this
pub const COMPLETE: &str = "Gerät vollständig: NetBox ohne Fehler und Warnungen, erreichbar, \
    angewendet, live in Ordnung.";

// the stages, in their order
pub const NETBOX: &str = "In NetBox";
pub const REACHABLE: &str = "Erreichbar";
pub const APPLIED: &str = "Angewendet";
pub const LIVE: &str = "Live geprüft";

// a stage's state
pub const NETBOX_DONE: &str = "keine Fehler und Warnungen";
pub fn netbox_open(count: usize) -> String {
    match count {
        1 => "1 Stelle offen".to_string(),
        n => format!("{n} Stellen offen"),
    }
}
pub const REACHABLE_DONE: &str = "das Gerät antwortet";
pub const UNREACHABLE: &str = "das Gerät antwortet nicht: zuerst einrichten oder den Zugang \
    anpassen";
pub const APPLIED_DONE: &str = "das Gerät entspricht NetBox";
pub const APPLY_PENDING: &str = "Änderungen stehen aus";
pub const APPLY_UNKNOWN: &str = "erst, wenn das Gerät antwortet";
pub const APPLY_FAILED: &str = "die Konfiguration liess sich nicht erzeugen";
pub const LIVE_DONE: &str = "in Ordnung";
pub const LIVE_PENDING: &str = "wird gelesen …";
pub const LIVE_UNCHECKED: &str = "nicht geprüft, das Gerät antwortet nicht";
pub fn live_open(count: usize) -> String {
    match count {
        1 => "1 Interface mit Befund".to_string(),
        n => format!("{n} Interfaces mit Befund"),
    }
}
/// neighbor findings on no interface
pub fn live_other(count: usize) -> String {
    match count {
        1 => "1 Befund ohne Interface".to_string(),
        n => format!("{n} Befunde ohne Interface"),
    }
}

// what a step is about
pub const WHOLE_DEVICE: &str = "Gerät";
pub const NO_INTERFACE: &str = "ohne Interface";
/// a live row without a suggestion of its own
pub const SEE_INTERFACES: &str = "Einzelheiten in der Karte „Interfaces“.";

// the buttons leading on
pub const TO_SETUP: &str = "Zur Ersteinrichtung";
pub const TO_CHANGES: &str = "Zu den Änderungen";
