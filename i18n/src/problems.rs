//! Scope: The texts of the open problems: the tab, the table and the alert on a device; not
//! the words of each finding (`findings`, `condition`).

pub const TAB: &str = "Probleme";
pub const TITLE: &str = "Probleme";
/// what the site's view shows
pub const SITE_INTRO: &str = "Alle offenen Probleme der Site und ihrer Geräte, das Dringendste \
    zuerst. Jedes führt zum Gerät und zur View, die den Grund zeigt. Was die Router melden (Signal, \
    PoE, Neustarts), stammt aus dem letzten Lesen; „Neu lesen“ liest die Router der Site jetzt. \
    Hinweise aus NetBox stehen unter „NetBox“.";
/// the button reading the site's routers anew (`networkCondition(siteId)`)
pub const READ_AGAIN: &str = "Neu lesen";
/// while the site's routers are read
pub const READING: &str = "Liest die Router …";
/// what the network's view shows
pub const NETWORK_INTRO: &str = "Alle offenen Probleme aller Sites und Geräte, das Dringendste \
    zuerst, aus dem letzten Lesen; darunter „Zustand“, was die Router beim letzten Lesen meldeten. \
    Hinweise aus NetBox stehen bei jeder Site unter „NetBox“.";
/// what a location's view shows
pub const LOCATION_INTRO: &str = "Die offenen Probleme der Geräte an diesem Standort und an denen \
    darin, das Dringendste zuerst.";
pub const NONE: &str = "Keine offenen Probleme.";
pub const LOADING: &str = "Probleme werden gelesen";
pub const COL_STATE: &str = "Zustand";
pub const COL_OBJECT: &str = "Objekt";
/// where its device is: site › location
pub const COL_PLACE: &str = "Ort";
/// the place of a problem of the network
pub const NO_PLACE: &str = "–";
pub const COL_REASON: &str = "Grund";
pub const COL_AS_OF: &str = "Stand";
/// a finding in NetBox, not a reading
pub const FROM_NETBOX: &str = "NetBox";
pub const NETWORK: &str = "Netz";
pub const UNKNOWN: &str = "unbekannt";

/// The device wasn't reached when read last; `reached_seconds` since it was, none if never.
pub fn not_reached(reached_seconds: Option<u64>) -> String {
    match reached_seconds {
        Some(seconds) => format!(
            "nicht erreicht, zuletzt erreicht {}",
            crate::auto_rollout::ago(seconds as i64)
        ),
        None => "nicht erreicht, bisher nie".into(),
    }
}

/// The alert above a device's overview: its problems, how many.
pub fn device_alert(count: usize) -> String {
    match count {
        1 => "1 offenes Problem".into(),
        n => format!("{n} offene Probleme"),
    }
}

/// How old the reading is, from seconds.
pub fn as_of(seconds: u64) -> String {
    crate::auto_rollout::ago(seconds as i64)
}
