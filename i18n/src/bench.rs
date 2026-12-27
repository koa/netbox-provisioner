//! Scope: The texts of the page „Werkbank“ (`pages::bench`, `components::bench`); nothing else.
pub const INTRO: &str = "Geräte für den Einsatz im Feld vorbereiten: an einen Anschluss der \
     Werkbank stecken, wählen, was daraus werden soll, vorbereiten. Ein Gerät, das antwortet, \
     wird auf Werkseinstellungen zurückgesetzt, sonst per Netinstall neu installiert; dann \
     bekommt es seine Konfiguration aus NetBox.";
pub const NO_PORTS: &str = "Kein Anschluss: in NetBox an einem freien Ethernet-Port eines \
     RouterOS-Geräts oder an der Dose (Front-Port) davor das Tag „bench“ setzen und das Gerät \
     einmal anwenden.";
/// a port of the bench, reached by a socket where the switch doesn't stand on the bench
pub fn port_title(port: &str, bench: &str, socket: Option<(&str, &str)>) -> String {
    match socket {
        Some((socket, panel)) => format!("Dose {socket} ({panel}), über {port} an {bench}"),
        None => format!("{port} an {bench}"),
    }
}
pub const PLUGGED: &str = "Angeschlossen";
pub const NOTHING_SEEN: &str = "kein Gerät zu sehen";
pub fn seen(board: &str, version: &str, mac: &str, identity: &str) -> String {
    format!("{board}, RouterOS {version}, {mac} („{identity}“)")
}
pub const SEEN_UNREAD: &str = "wird gelesen …";
pub const POE: &str = "PoE";
pub const POE_YES: &str = "ja: Netinstall schaltet das Gerät aus und ein";
pub const POE_NO: &str = "nein: für Netinstall von Hand neu starten";
pub const SITE: &str = "Site";
pub const CHOOSE_SITE: &str = "Site wählen";
pub const TARGET: &str = "Wird zu";
pub const CHOOSE_TARGET: &str = "Gerät wählen";
pub fn target(name: &str, device_type: &str) -> String {
    format!("{name} ({device_type})")
}
pub const START: &str = "Vorbereiten";
pub const NOT_ALLOWED: &str = "Schreiben auf Geräte ist gesperrt (allow_apply)";
pub fn in_operation(device: &str) -> String {
    format!(
        "{device} ist in Betrieb und erreichbar: vorbereitet wird ein Ersatzgerät. Das Gerät im \
         Feld bleibt unberührt, ist aber für den Provisioner nicht erreichbar, solange das \
         Ersatzgerät an der Werkbank hängt."
    )
}
pub fn board_differs(seen: &str, netbox: &str) -> String {
    format!("Angeschlossen ist ein {seen}, NetBox hat für das Gerät {netbox}.")
}
pub const NOT_ROUTEROS: &str = "Das Gerät läuft in NetBox nicht mit RouterOS.";
/// the steps, with a factory reset or with Netinstall
pub const STEPS_RESET: &[&str] = &[
    "Anschliessen",
    "Zurücksetzen",
    "Konfiguration laden",
    "Fertig",
];
pub const STEPS_NETINSTALL: &[&str] = &[
    "Anschliessen",
    "Netinstall",
    "Konfiguration laden",
    "Fertig",
];
pub const MANUAL_BOOT: &str = "Der Anschluss hat kein PoE: das Gerät jetzt mit gedrücktem \
     Reset-Knopf einschalten und halten, bis es per Netzwerk startet (die LED hört auf zu \
     blinken), dann loslassen.";
pub const RESET_FAILED: &str =
    "Zurücksetzen ging nicht (das Gerät kennt keines der Passwörter): weiter mit Netinstall.";
pub fn done(device: &str) -> String {
    format!("{device} ist vorbereitet: abstecken und am Ort einstecken.")
}
pub const LABEL_LATER: &str = "Etikette drucken: kommt später.";
pub const AGAIN: &str = "Nächstes Gerät";
pub const RETRY_APPLY: &str = "Konfiguration nochmals laden";
pub const RETRY_NETINSTALL: &str = "Mit Netinstall neu installieren";
pub fn hangs_here(device: &str) -> String {
    format!("Hier hängt {device}, aus einer früheren Vorbereitung.")
}
pub const APPLY: &str = "Konfiguration laden";
pub const RELEASE: &str = "Von der Werkbank nehmen";
