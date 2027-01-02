//! Scope: The texts of the page „Zustand“; nothing else.
use crate::network_map::uptime;

pub const TITLE: &str = "Zustand";
/// the head of the network's start page: the network, its problems and „Zustand“ below
pub const NETWORK_TITLE: &str = "Netz";
pub const NETWORK_FACTS: &str =
    "Die Probleme aller Sites und Geräte; „Neu lesen“ liest alle Router.";
pub const INTRO: &str = "Was im Netz zu kontrollieren oder zu warten ist, das Dringendste zuerst: Router, die der Provisioner nicht erreicht, Strecken unten, Uplinks mit Verlust, WLAN-Clients mit schwachem Signal, Neustarts der letzten 24 h, PoE-Ports im Widerspruch zu NetBox oder ohne Last. Liest beim Öffnen und mit „Neu lesen“ die OSPF-Datenbank, jeden Router mit seinen WLAN-Clients und den Ping zum Gateway des Uplinks; was der Netzplan vor höchstens 30 s gelesen hat, nimmt die Seite von dort. Health wird gezeigt, nicht beurteilt; Alarme gehören in Prometheus.";
pub const RELOAD: &str = "Neu lesen";
/// the head's label without findings, and with
pub const NOTHING_LABEL: &str = "Nichts zu tun";
pub fn findings(count: usize) -> String {
    match count {
        1 => "1 Befund".into(),
        n => format!("{n} Befunde"),
    }
}
/// the routers' columns
pub const COL_ROUTER: &str = "Router";
pub const COL_VERSION: &str = "RouterOS";
pub const COL_UPTIME: &str = "Läuft seit";
pub const COL_CPU: &str = "CPU";
pub const COL_MEMORY: &str = "RAM frei";
pub const COL_DISK: &str = "Disk frei";
pub const COL_HEALTH: &str = "Health";
pub fn percent(value: i32) -> String {
    format!("{value} %")
}
pub fn mib(bytes: u64) -> String {
    format!("{} MiB", bytes / (1024 * 1024))
}
/// free of all
pub fn of_mib(free: u64, total: u64) -> String {
    format!("{} / {} MiB", free / (1024 * 1024), total / (1024 * 1024))
}
pub const LOADING: &str = "Liest die Router";
pub const NOTHING: &str = "Nichts zu tun: alle Router erreichbar, alle Strecken oben.";
pub const DEVICES: &str = "Router";
pub const UNREACHABLE: &str = "nicht erreichbar";
pub const NO_DEFAULT_ROUTE: &str = "Uplink ohne aktive Default-Route";
pub const UNKNOWN: &str = "unbekannter Befund (Frontend zu alt?)";
pub fn lsdb_error(error: &str) -> String {
    format!("Keine OSPF-Datenbank lesbar, die Strecken sind unbekannt: {error}")
}
/// `radio`: a wireless link, else a cable
pub fn link_down(radio: bool, a: &str, b: &str) -> String {
    let what = if radio { "Funkstrecke" } else { "Kabel" };
    format!("{what} unten: {a} – {b}")
}
pub fn link_ipv6_down(a: &str, b: &str) -> String {
    format!("nur OSPFv2 oben, OSPFv3 nicht (IPv6 aus?): {a} – {b}")
}
/// `bad`: below the error threshold, else below the warning's; `client` its hostname or MAC,
/// `at` the CAP it is on or the device's interface.
pub fn weak_signal(bad: bool, client: &str, ssid: &str, at: &str, signal: i32) -> String {
    let level = match bad {
        true => "schlechtes",
        false => "schwaches",
    };
    format!("WLAN-Client {client} ({ssid}, an {at}): {level} Signal, {signal} dBm")
}
pub fn uplink_loss(loss: f64, gateway: &str, rtt_ms: Option<f64>) -> String {
    let percent = (loss * 100.0).round();
    match rtt_ms {
        Some(rtt) => format!("Uplink: {percent} % Verlust zum Gateway {gateway}, {rtt:.1} ms"),
        None => format!("Uplink: Gateway {gateway} antwortet nicht"),
    }
}
pub fn rebooted(uptime_seconds: u64) -> String {
    format!("vor {} neu gestartet", uptime(uptime_seconds))
}
/// a PoE port contradicting NetBox, `problem` as the network map words it
pub fn poe_mismatch(port: &str, problem: &str) -> String {
    format!("PoE an {port}: {problem}")
}
pub fn poe_no_load(port: &str) -> String {
    format!("PoE an {port}: nichts zieht Strom")
}
