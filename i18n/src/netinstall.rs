//! Scope: The texts of „Netinstall“ at a port (`components::device::netinstall`); nothing else.
pub const ACTION: &str = "Netinstall …";
pub fn title(port: &str) -> String {
    format!("Netinstall an {port}")
}
pub fn intro(device: &str, port: &str) -> String {
    format!(
        "Installiert das Gerät am Kabel von {port} neu über das Netzwerk, wie netinstall-cli: \
         {device} legt den Port mit einem VXLAN zum Provisioner in eine eigene Bridge, der \
         Provisioner beantwortet BOOTP und TFTP und überträgt RouterOS. Was auf dem Gerät ist, \
         geht dabei verloren. Danach räumt der Job {device} wieder auf."
    )
}
pub const FAR_END: &str = "Am Kabel";
pub const NOTHING_IN_NETBOX: &str = "nichts in NetBox";
pub const CHANNEL: &str = "Kanal";
pub const STORE: &str = "Offline-Vorrat";
pub const STORE_OFF: &str =
    "keiner (netinstall.store_dir nicht gesetzt): ohne Internet geht kein Netinstall";
pub const STORE_EMPTY: &str = "noch leer: ohne Internet geht kein Netinstall";
pub fn store_held(version: &str, files: i32, bytes: u64, checked: Option<&str>) -> String {
    let megabytes = bytes / 1_000_000;
    let checked = checked.map_or_else(String::new, |at| format!(", geprüft um {at}"));
    format!("long-term {version}, {files} Dateien, {megabytes} MB{checked}")
}
pub fn store_downloading(version: &str) -> String {
    format!("; lädt {version}")
}
pub fn store_error(error: &str) -> String {
    format!("; zuletzt fehlgeschlagen: {error}")
}
pub const PACKAGES: &str = "Pakete";
pub const PACKAGES_AUTOMATIC: &str = "routeros und das Funk-Paket des Boards";
pub const PACKAGES_ROUTEROS: &str = "nur routeros";
pub const CONFIG: &str = "Konfiguration danach";
pub const CONFIG_EMPTY: &str = "leer (nur per MAC erreichbar)";
pub const CONFIG_NETBOX: &str = "Ersteinrichtung aus NetBox (Passwort, Adresse am Kabel, API)";
pub const CONFIG_NO_NETBOX: &str = "Ersteinrichtung aus NetBox geht hier nicht: NetBox hat am Kabel kein RouterOS-Gerät mit IPv4-Adresse";
pub const REBOOT: &str = "Neustart";
pub const REBOOT_POWER: &str = "PoE am Port aus und ein";
pub const REBOOT_MANUAL: &str = "von Hand (Strom oder Reset-Knopf)";
pub const ETHERBOOT_HINT: &str = "Das Gerät muss per Netzwerk starten: mit preboot-etherboot \
     (RouterBOARD-Einstellung) bei jedem Start, sonst beim Einschalten den Reset-Knopf halten, \
     bis es per Netzwerk startet.";
pub const START: &str = "Netinstall starten";
pub const CLOSE: &str = "Schliessen";
pub const CAPTURE: &str = "Mitschnitt herunterladen (pcap)";
pub const NO_CAPTURE: &str = "Kein Mitschnitt: der Provisioner hat keinen (mehr) für diesen Job, nach einem Neustart sind sie weg.";
pub fn capture_file(job: i32) -> String {
    format!("netinstall-{job}.pcap")
}
