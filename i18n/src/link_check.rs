//! Scope: The texts of „Strecke prüfen“ (`components::device::link_check`); nothing else.
pub const CHECK: &str = "Strecke prüfen";
pub fn title(port: &str) -> String {
    format!("Strecke prüfen: {port}")
}
pub const CHECKING: &str = "Prüft die Strecke: liest ihre Enden und pingt die Geräte daran …";
pub const AGAIN: &str = "Erneut prüfen";
pub const CLOSE: &str = "Schliessen";

pub const ENDS: &str = "Enden";
pub const PORT: &str = "Port";
pub const LINK: &str = "Link";
pub const RATE: &str = "Geschwindigkeit";
pub const SIGNAL: &str = "Signal";
pub const UP: &str = "verbunden";
pub const DOWN: &str = "kein Link";
pub const UNREAD: &str = "nicht gelesen";
pub const NONE: &str = "–";
/// a link's rate, from bits per second
pub fn rate(bits_per_second: u64) -> String {
    match bits_per_second {
        b if b >= 1_000_000_000 && b % 1_000_000_000 == 0 => {
            format!("{} Gbit/s", b / 1_000_000_000)
        }
        b if b >= 1_000_000 => format!("{} Mbit/s", b / 1_000_000),
        b => format!("{b} bit/s"),
    }
}
/// a radio's signal and how far above the noise
pub fn signal(dbm: i32, snr: Option<i32>) -> String {
    match snr {
        Some(snr) => format!("{dbm} dBm ({snr} dB über dem Rauschen)"),
        None => format!("{dbm} dBm"),
    }
}

pub const PINGS: &str = "Pings vom Gerät";
pub const TO: &str = "Zu";
pub const LOSS: &str = "Verlust";
pub const ROUND_TRIP: &str = "Laufzeit";
pub const FULL_SIZE: &str = "Volle Grösse";
pub const NO_PINGS: &str = "Kein anderes Gerät der Strecke hat eine Adresse zum Pingen.";
/// lost of sent, as a share
pub fn loss(sent: u32, received: u32) -> String {
    if sent == 0 {
        return "nicht gesendet".into();
    }
    let lost = sent.saturating_sub(received);
    format!("{} % ({lost} von {sent})", lost * 100 / sent)
}
/// the average and longest round trip, milliseconds
pub fn round_trip(average: f64, longest: Option<f64>) -> String {
    match longest {
        Some(longest) => format!("{average:.1} ms (höchstens {longest:.1} ms)"),
        None => format!("{average:.1} ms"),
    }
}
/// the pings of the link's MTU that must not be fragmented
pub fn full_size(size: u32, sent: u32, received: u32, too_large: bool) -> String {
    if too_large {
        format!("{size} Byte: zu gross für den Weg hinaus (MTU kleiner)")
    } else if sent == 0 {
        format!("{size} Byte: nicht gesendet")
    } else if received == sent {
        format!("{size} Byte ohne Fragmentierung: {received} von {sent} beantwortet")
    } else {
        format!(
            "{size} Byte ohne Fragmentierung: nur {received} von {sent} beantwortet, die MTU \
             reicht vielleicht nicht bis zum Ziel"
        )
    }
}
