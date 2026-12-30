//! Scope: The texts of the network map; nothing else.
pub const TITLE: &str = "Netzplan";
pub const INTRO: &str = "Die Geräte der Site und ihre Kabel, Funkstrecken und Tunnel aus NetBox, ihr Zustand aus der OSPF-Datenbank je eines Routers jedes OSPF-Netzes; Geräte ohne OSPF werden nicht dargestellt. Liest nur, alle paar Sekunden neu.";
pub const INTRO_ALL: &str = "Alle Geräte über alle Sites, ihre Kabel, Funkstrecken und Tunnel aus NetBox, ihr Zustand aus der OSPF-Datenbank je eines Routers jedes OSPF-Netzes (ein Standort hinter einem Tunnel ist eines für sich); Geräte ohne OSPF werden nicht dargestellt. Liest nur, alle paar Sekunden neu.";
pub const NO_ROUTER: &str =
    "Die Site hat keinen OSPF-Router, von dem sich die OSPF-Datenbank lesen liesse.";
pub const NO_ROUTER_ALL: &str =
    "Kein Gerät hat einen OSPF-Router, von dem sich die OSPF-Datenbank lesen liesse.";
pub fn read_from(devices: &[&str], age: u32) -> String {
    format!("Gelesen von {}, vor {age} s", devices.join(", "))
}
pub fn unreadable(error: &str) -> String {
    format!("Kein Router antwortet: {error}")
}
pub fn outside(count: u32) -> String {
    match count {
        1 => "ausserhalb (1 Router)".into(),
        _ => format!("ausserhalb ({count} Router)"),
    }
}
pub const NODE_REACHED: &str = "in OSPF";
pub const NODE_ISOLATED: &str =
    "abgeschnitten: noch in der OSPF-Datenbank, aber keine Strecke oben";
pub const NODE_MISSING: &str = "fehlt in OSPF";
pub const NODE_NOT_OSPF: &str = "kein OSPF-Router: trägt die Strecke zwischen zwei Nachbarn";
pub const EDGE_UP: &str = "oben (OSPFv2 und v3)";
pub const EDGE_V3_DOWN: &str = "OSPFv2 oben, OSPFv3 nicht (IPv6 aus?)";
pub const EDGE_DOWN: &str = "unten";
pub const EDGE_NOT_OSPF: &str = "ohne OSPF: OSPF sagt nichts darüber";
pub const RADIO: &str = "Funkstrecke";
/// a tunnel of NetBox's `encapsulation` (`gre`, `wireguard`)
pub fn tunnel(encapsulation: &str) -> String {
    match encapsulation {
        "gre" => "GRE-Tunnel".into(),
        "wireguard" => "WireGuard-Tunnel".into(),
        other => format!("Tunnel {other}"),
    }
}
pub const TUNNEL_UP: &str =
    "trägt: beide Enden geben in OSPF weiter, was sie über BGP vom anderen Standort lernen";
pub const TUNNEL_DOWN: &str =
    "trägt nicht: ein Ende gibt in OSPF nichts vom anderen Standort weiter";
pub const TUNNEL_UNKNOWN: &str =
    "Zustand aus OSPF nicht erkennbar (ohne BGP-Gruppen oder ohne Prefixe der Sites)";
pub fn router_missing(device: &str) -> String {
    format!("{device} fehlt in der OSPF-Datenbank")
}
pub const NO_SEGMENT: &str = "kein Nachbar im Netz des Ports";
pub fn not_on_segment(device: &str) -> String {
    format!("{device} ist nicht im Netz des Ports")
}
pub const LEGEND: &str = "Legende";
pub const ROLLOUT_PENDING: &str = "Rollout: kommt noch dran";
pub const ROLLOUT_WAITING: &str = "Rollout: wartet auf einen anderen Job des Geräts";
pub const ROLLOUT_UPDATING: &str = "Rollout: wird aktualisiert";
pub const ROLLOUT_DONE: &str = "Rollout: aktualisiert";
pub const ROLLOUT_FAILED: &str = "Rollout: fehlgeschlagen";
pub const ROLLOUT_CANCELLED: &str = "Rollout: abgebrochen";
pub const ROLLOUT_SKIPPED: &str = "Rollout: übersprungen";
pub const ROLLOUT_OFFLINE: &str = "Rollout: offline, ein Gerät auf dem Weg startet neu";
/// Not judged, only shown (`docs/network-map.md`, step 3): memory and disk as MiB,
/// for readability, nothing more.
pub fn resources(
    uptime_seconds: u64,
    cpu_load: i32,
    free_memory: u64,
    total_memory: u64,
    free_hdd_space: u64,
    version: &str,
) -> String {
    let mib = |bytes: u64| bytes / (1024 * 1024);
    let uptime = uptime(uptime_seconds);
    format!(
        "{version}, seit {uptime}, CPU {cpu_load} %, RAM {} von {} MiB frei, Disk {} MiB frei",
        mib(free_memory),
        mib(total_memory),
        mib(free_hdd_space)
    )
}
/// The time since a boot, as minutes, hours or days.
pub fn uptime(seconds: u64) -> String {
    let minutes = seconds / 60;
    let hours = minutes / 60;
    match hours {
        0 => format!("{minutes} min"),
        1..24 => format!("{hours} h {} min", minutes % 60),
        _ => format!("{} T {} h", hours / 24, hours % 24),
    }
}
pub fn health_row(name: &str, value: &str, unit: Option<&str>) -> String {
    match unit {
        Some(unit) => format!("{name}: {value} {unit}"),
        None => format!("{name}: {value}"),
    }
}
/// What a group of PoE out ports draws at one voltage, against the board's limit.
pub fn poe_load(
    first: &str,
    last: &str,
    high_voltage: bool,
    current: f64,
    limit: Option<f64>,
) -> String {
    let ports = if first == last {
        first.to_owned()
    } else {
        format!("{first}–{last}")
    };
    let voltage = if high_voltage {
        "über 30 V"
    } else {
        "unter 30 V"
    };
    match limit {
        Some(limit) if current > limit => {
            format!("PoE {ports} {voltage}: {current:.2} A von {limit:.1} A, über der Grenze")
        }
        Some(limit) => format!("PoE {ports} {voltage}: {current:.2} A von {limit:.1} A"),
        None => format!("PoE {ports} {voltage}: {current:.2} A, das Board speist so nicht"),
    }
}
pub const LOADING: &str = "Lädt …";
pub const EDGE_POE: &str = "PoE";
pub const EDGE_POE_PROBLEM: &str = "PoE: Soll und Ist stimmen nicht";
pub const POE_NO_POE_OUT: &str = "speist laut NetBox, der Port hat kein PoE-Out";
pub const POE_NO_LOAD: &str = "speist laut NetBox, am anderen Ende bezieht nichts Strom";
pub const POE_PD_MISSING: &str = "speist, die Gegenseite ist in NetBox nicht als gespeist erfasst";
pub const POE_FEEDS_INSTEAD: &str = "in NetBox gespeist, speist aber selbst";
pub const POE_UNDOCUMENTED: &str = "speist, ohne PoE-Modus in NetBox";
/// Not judged beyond `problem` (`docs/network-map.md`, step 4): `status` as
/// `poe-out-status`, `power` as `poe-out-power` in watts.
pub fn poe_edge(
    pse: &str,
    pd: &str,
    status: Option<&str>,
    power: Option<f64>,
    problem: Option<&str>,
) -> String {
    let power = power.map(|w| format!(", {w} W")).unwrap_or_default();
    let status = status.map(|s| format!(" ({s})")).unwrap_or_default();
    let problem = problem.map(|p| format!("\n{p}")).unwrap_or_default();
    format!("{pse} → {pd}: PoE{power}{status}{problem}")
}
pub const DRAG_HINT: &str = "Knoten lassen sich verschieben; die eigene Anordnung bleibt in diesem Browser, bis sie veröffentlicht oder zurückgesetzt wird.";
pub const RESET: &str = "Eigene Anordnung zurücksetzen";
pub const PUBLISH: &str = "Anordnung veröffentlichen";
pub const PUBLISHING: &str = "Veröffentlicht …";
pub fn published(count: u32) -> String {
    format!("{count} Position(en) veröffentlicht.")
}
pub fn publish_failed(error: &str) -> String {
    format!("Veröffentlichen fehlgeschlagen: {error}")
}
/// the published layout removed from NetBox (`clearLayout`)
pub const CLEAR_PUBLISHED: &str = "Veröffentlichte Anordnung entfernen";
pub const CLEARING: &str = "Entfernt die veröffentlichte Anordnung …";
pub fn cleared(count: u32) -> String {
    format!("{count} veröffentlichte Position(en) entfernt.")
}
pub fn clear_failed(error: &str) -> String {
    format!("Entfernen fehlgeschlagen: {error}")
}
/// the last write of the published layout taken back (`undoLayout`)
pub const UNDO_PUBLISHED: &str = "Letzte Veröffentlichung rückgängig machen";
pub const UNDOING: &str = "Macht die letzte Veröffentlichung rückgängig …";
pub fn undone(count: u32) -> String {
    if count == 0 {
        "Im Änderungsprotokoll von NetBox steht keine Veröffentlichung.".to_string()
    } else {
        format!("{count} Position(en) auf den Stand davor zurückgesetzt.")
    }
}
pub fn undo_failed(error: &str) -> String {
    format!("Rückgängig machen fehlgeschlagen: {error}")
}
/// the drawer of a node clicked on the map
pub const OPEN_DEVICE: &str = "Geräteseite öffnen";
pub const CLOSE_NODE: &str = "Schliessen";
/// the ⋮ of the map's head
pub const MAP_TOOLS: &str = "Werkzeuge des Netzplans";
pub const EXPORT_SVG: &str = "Als SVG exportieren";
pub const EXPORT_PNG: &str = "Als PNG exportieren";
