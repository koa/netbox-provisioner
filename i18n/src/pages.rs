//! Scope: The texts of the sites and devices pages; not those of a card with a module of its own.
pub const NOT_FOUND: &str = "Seite nicht gefunden";
/// `/device/<id>` (a label's QR code) for a device NetBox doesn't have or without a site
pub const DEVICE_NOT_FOUND: &str = "Gerät nicht gefunden";

/// a ping's round trip
pub fn ping(nanos: u64) -> String {
    format!("{:.2} ms", nanos as f32 / 1_000_000.0)
}
