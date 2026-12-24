//! Scope: The texts of applying several devices together; nothing else.
pub const OPEN: &str = "Gemeinsam mit anderen Geräten anwenden …";
pub const TITLE: &str = "Gemeinsam anwenden";
pub const EXPLANATION: &str = "Alle ausgewählten Geräte und dieses bekommen ihre Änderungen \
    mit einem gemeinsamen Fallback: er wird erst weggenommen, wenn alle wieder erreichbar \
    sind, sonst laden alle die Konfiguration von vorher. Für die beiden Enden einer \
    Funkstrecke oder eines Tunnels (WireGuard, GRE), die nur zusammen wieder eine Verbindung \
    haben.";
pub const NO_CANDIDATES: &str = "Keine anderen RouterOS-Geräte an diesem Standort oder am \
    anderen Ende einer Funkstrecke oder eines Tunnels.";
/// a partner at the other end of a wireless link
pub const PARTNER_RADIO: &str = "Funkstrecke";
/// a partner at the other end of a WireGuard or GRE tunnel
pub const PARTNER_TUNNEL: &str = "VPN-Tunnel";
/// the page's own device in the list, with its changes in the batch
pub const THIS_DEVICE: &str = "Dieses Gerät";
pub const IN_LINE: &str = "Keine Änderungen";
pub const NO_ACCESS: &str = "Keine Adresse oder Zugangsdaten";
pub const NOT_READY: &str = "Erst wenn alle ausgewählten Geräte erreichbar sind und ihre \
    Änderungen geladen sind.";
pub fn unreachable(problem: &str) -> String {
    format!("Nicht erreichbar: {problem}")
}
/// `count` devices, this one included
pub fn apply(count: usize) -> String {
    // only this device yet: the button waits for another one
    if count < 2 {
        return "Gemeinsam anwenden".into();
    }
    format!("{count} Geräte gemeinsam anwenden")
}
