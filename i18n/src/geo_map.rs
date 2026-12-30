//! Scope: The words of the map of the sites (`components::geo_map`); nothing else.

/// a site's or a link's overall state
pub const UP: &str = "in Ordnung";
pub const DEGRADED: &str = "eingeschränkt";
pub const DOWN: &str = "gestört";
pub const UNKNOWN: &str = "unbekannt";
/// the legend after the colours
pub const LINES: &str = "– Linien: Kabel durchgezogen, Funk gestrichelt, Tunnel strichpunktiert. Ein Klick auf eine Site öffnet ihren Netzplan.";
/// the sites NetBox has no latitude and longitude of
pub const UNPLACED: &str = "Ohne Koordinaten in NetBox (nicht auf der Karte):";
/// the backgrounds to choose from
pub const BACKGROUND_MAP: &str = "Landeskarte";
pub const BACKGROUND_AERIAL: &str = "Luftbild";
/// the page's head
pub const INTRO: &str = "Jede Site als Punkt an ihrem Ort in NetBox, in der Farbe ihres Gesamtzustands, und die Verbindungen zwischen den Sites.";
