//! Scope: The texts of printing labels on the Brady printer; nothing else.
pub const CONNECT: &str = "Etikettendrucker verbinden";
pub const DISCONNECT: &str = "Etikettendrucker trennen";
pub const NOT_CONNECTED: &str = "Kein Etikettendrucker verbunden";
pub const DISMISS: &str = "Schliessen";
pub const PRINT: &str = "Etikett drucken";
pub const TEXT: &str = "Text";
pub const PREVIEW: &str = "Vorschau";
pub const VARIANT_NAME: &str = "Name";
pub const VARIANT_PLACE: &str = "Name und Ort";
pub const VARIANT_IPV4: &str = "Name und IPv4";
pub const VARIANT_IPV6: &str = "Name und IPv6";
pub const VARIANT_QR: &str = "QR-Code";
pub const NO_PRINTER: &str = "Der Etikettendrucker ist nicht verbunden.";
pub const NO_SUPPLY: &str =
    "Der Drucker meldet kein Band. Ein Band einlegen und einen Moment warten.";
pub const DIE_CUT: &str = "Das Band besteht aus Stanzetiketten, nur Endlosband wird unterstützt.";
pub const FONT_MISSING: &str =
    "Die Schrift des Etiketts ist nicht geladen, die Vorschau nimmt eine andere.";
pub fn battery(percent: f64) -> String {
    format!("Akku {percent:.0}%")
}
/// The line of the status bar for a connected printer: the parts it knows.
pub fn status(parts: &[String]) -> String {
    parts.join(" | ")
}
pub fn preview_caption(length_mm: f64, feed_mm: f64) -> String {
    format!("Etikett ca. {length_mm:.0} mm (+{feed_mm:.0} mm Vorschub)")
}
pub fn printer_error(what: &str) -> String {
    format!("Etikettendrucker: {what}")
}
pub fn browser_error(what: &str) -> String {
    format!("Der Browser meldet: {what}")
}
