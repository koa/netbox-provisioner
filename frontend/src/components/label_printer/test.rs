//! Scope: Tests of the label layout for the printers' status; nothing else.

use super::layout::{DEFAULT_DPI, Geometry, LayoutError, TapeStatus, text_layout};

fn status(model: &str, width: f64) -> TapeStatus {
    TapeStatus {
        connected: true,
        supply_width: Some(width),
        printer_model: Some(model.into()),
        ..TapeStatus::default()
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn an_m211_with_a_tape_the_head_covers() {
    let tape = TapeStatus {
        print_zone_width: Some(0.5),
        dots_per_inch: Some(203.0),
        ..status("M211", 0.5)
    };
    let geometry = Geometry::from_status(&tape).unwrap();
    assert!(close(geometry.band_inch, 0.5));
    assert!(close(geometry.x_offset_inch, 0.0));
    assert!(close(geometry.feed_inch, 0.87), "the M211 feeds 22 mm");
    assert!(close(geometry.feed_mm(), 0.87 * 25.4));
    assert!(close(geometry.dpi, 203.0));
    assert!(close(geometry.height_dots(), 102.0), "0.5 inch at 203 dpi");
}

#[test]
fn an_m211_tape_wider_than_its_head_is_offset() {
    let tape = TapeStatus {
        print_zone_width: Some(0.63),
        ..status("M211", 0.75)
    };
    let geometry = Geometry::from_status(&tape).unwrap();
    assert!(close(geometry.band_inch, 0.63), "the zone's width");
    assert!(
        close(geometry.x_offset_inch, 0.63 - 0.75),
        "the tape left of the head"
    );
}

#[test]
fn without_a_zone_the_band_is_what_the_head_covers() {
    let m211 = Geometry::from_status(&status("M211", 0.75)).unwrap();
    assert!(close(m211.band_inch, 0.63));
    assert!(close(m211.x_offset_inch, 0.0));
    let m511 = Geometry::from_status(&status("M511", 1.5)).unwrap();
    assert!(close(m511.band_inch, 1.44));
    assert!(close(m511.feed_inch, 0.125), "only the M211 feeds more");
}

#[test]
fn another_model_takes_the_tape_as_it_is() {
    let geometry = Geometry::from_status(&status("M610", 1.0)).unwrap();
    assert!(close(geometry.band_inch, 1.0));
    assert!(close(geometry.feed_inch, 0.125));
    assert!(close(geometry.dpi, DEFAULT_DPI), "no resolution reported");
}

#[test]
fn no_layout_without_a_usable_printer_status() {
    let mut tape = status("M211", 0.5);
    tape.connected = false;
    assert_eq!(Geometry::from_status(&tape), Err(LayoutError::Disconnected));
    let mut tape = status("M211", 0.5);
    tape.supply_width = None;
    assert_eq!(Geometry::from_status(&tape), Err(LayoutError::NoSupply));
    let mut tape = status("M211", 0.5);
    tape.media_is_die_cut = true;
    assert_eq!(
        Geometry::from_status(&tape),
        Err(LayoutError::UnsupportedTape)
    );
    // not connected is told before a missing tape: the tape is only known when connected
    assert_eq!(
        Geometry::from_status(&TapeStatus::default()),
        Err(LayoutError::Disconnected)
    );
}

#[test]
fn a_label_is_as_long_as_its_text_is_wide() {
    let geometry = Geometry::from_status(&TapeStatus {
        print_zone_width: Some(0.5),
        dots_per_inch: Some(200.0),
        ..status("M211", 0.5)
    })
    .unwrap();
    // 100 dots high, 400 dots wide: four times the band's 0.5 inch
    assert!(close(geometry.length_mm(400.0, 100.0), 4.0 * 0.5 * 25.4));
}

#[test]
fn a_device_label_takes_the_largest_text_once() {
    let (ratio, copies) = text_layout(None, 0.5);
    assert!(close(ratio, 0.8));
    assert_eq!(copies, 1);
}

#[test]
fn a_thin_cable_gets_its_text_more_than_once() {
    // 10 mm on a half inch band: one line, as big as 0.7 of the cable
    let (ratio, copies) = text_layout(Some(10.0), 0.5);
    assert!(close(ratio, 0.7 * 10.0 / 25.4 / 0.5));
    assert_eq!(copies, 1);
    // 4 mm: the text is small enough for two copies across the band
    let (ratio, copies) = text_layout(Some(4.0), 0.5);
    assert!(ratio < 0.25);
    assert_eq!(copies, 2);
    // a thick cable never goes over the largest text
    let (ratio, _) = text_layout(Some(100.0), 0.5);
    assert!(close(ratio, 0.8));
}

#[test]
fn a_device_label_offers_what_is_known_of_the_device() {
    use super::texts::device_texts;
    let only_name = device_texts("1og-sw2", &None, None);
    assert_eq!(only_name.len(), 1);
    assert_eq!(&*only_name[0].text, "1og-sw2");
    let all = device_texts(
        "1og-sw2",
        &Some("Keller, Technikraum".into()),
        Some("172.17.1.21"),
    );
    let texts: Vec<&str> = all.iter().map(|choice| &*choice.text).collect();
    assert_eq!(
        texts,
        [
            "1og-sw2",
            "1og-sw2 – Keller, Technikraum",
            "1og-sw2 – 172.17.1.21"
        ]
    );
}
