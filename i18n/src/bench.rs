//! Scope: The texts of the card „Werkbank“ on the device page (`components::device::bench`);
//! nothing else.
pub const TITLE: &str = "Werkbank";
pub const INTRO: &str = "Ein Gerät, das NetBox schon an seinem Ort hat (etwa ein Ende einer \
     Funkbrücke), an einem freien Port eines anderen RouterOS-Geräts einrichten, bevor es \
     dorthin geht: Ersteinrichtung, Netinstall an diesem Port und Anwenden gehen dann über die \
     Werkbank, mit einem eigenen Netz 169.254.x.0/30.";
pub const BENCH: &str = "Werkbank-Gerät";
pub const PORT: &str = "Port";
pub const CHOOSE_BENCH: &str = "Gerät wählen";
pub const CHOOSE_PORT: &str = "Port wählen";
pub const ASSIGN: &str = "Auf die Werkbank";
pub const RELEASE: &str = "Von der Werkbank nehmen";
pub const NO_CANDIDATES: &str = "Kein RouterOS-Gerät mit einem freien Port ausserhalb einer Bridge";
pub fn port_label(name: &str, poe: bool, taken_by: Option<&str>) -> String {
    let poe = if poe { " (PoE)" } else { "" };
    match taken_by {
        Some(device) => format!("{name}{poe}, belegt von {device}"),
        None => format!("{name}{poe}"),
    }
}
pub fn on_bench(bench: &str, port: &str, address: &str) -> String {
    format!("Hängt an der Werkbank {bench}, Port {port}, mit {address}.")
}
/// The steps on the bench, one per line.
pub fn steps(bench: &str, port: &str) -> [String; 4] {
    [
        format!("{bench} anwenden: der Port bekommt die Adresse der Werkbank."),
        format!(
            "Einrichten: Netinstall an {port} auf der Seite von {bench} (Konfiguration danach: \
             Ersteinrichtung aus NetBox; ohne PoE von Hand neu starten, mit gedrücktem \
             Reset-Knopf), oder im Werkszustand hier die Ersteinrichtung."
        ),
        "Dieses Gerät anwenden, bei einer Funkbrücke beide Enden gemeinsam.".into(),
        "Am Ort: von der Werkbank nehmen; die nächste Anwendung beider nimmt die Adressen weg."
            .into(),
    ]
}
