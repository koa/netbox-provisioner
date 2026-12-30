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
    use super::texts::{DeviceLabel, device_texts};
    let only_name = device_texts(&DeviceLabel {
        name: "1og-sw2",
        ..DeviceLabel::default()
    });
    assert_eq!(only_name.len(), 1);
    assert_eq!(only_name[0].text(), "1og-sw2");
    assert_eq!(only_name[0].qr, None);
    let all = device_texts(&DeviceLabel {
        name: "1og-sw2",
        place: Some("Keller, Technikraum"),
        ipv4: Some("172.17.1.21"),
        ipv6: Some("2a02:16a:fe00:1b2::21"),
        url: Some("https://provisioner.example/device/42"),
    });
    let lines: Vec<Vec<&str>> = all
        .iter()
        .map(|choice| choice.lines.iter().map(|line| line.as_str()).collect())
        .collect();
    // never more than two lines: name and IPv4 above the IPv6
    assert_eq!(
        lines,
        [
            vec!["1og-sw2"],
            vec!["1og-sw2", "Keller, Technikraum"],
            vec!["1og-sw2 – 172.17.1.21", "2a02:16a:fe00:1b2::21"],
            vec!["1og-sw2"],
        ]
    );
    // one address known: on the name's line or below it
    let only_v4 = device_texts(&DeviceLabel {
        name: "1og-sw2",
        ipv4: Some("172.17.1.21"),
        ..DeviceLabel::default()
    });
    assert_eq!(only_v4[1].text(), "1og-sw2 – 172.17.1.21");
    let only_v6 = device_texts(&DeviceLabel {
        name: "1og-sw2",
        ipv6: Some("2a02:16a:fe00:1b2::21"),
        ..DeviceLabel::default()
    });
    assert_eq!(only_v6[1].text(), "1og-sw2 / 2a02:16a:fe00:1b2::21");
    let qr: Vec<Option<&str>> = all.iter().map(|choice| choice.qr.as_deref()).collect();
    assert_eq!(
        qr,
        [
            None,
            None,
            None,
            Some("https://provisioner.example/device/42")
        ]
    );
}

#[test]
fn the_qr_code_leads_to_the_device_by_its_id() {
    use super::texts::device_url;
    use crate::routes::AppRoute;
    use yew_nested_router::target::Target;
    let url = device_url("https://provisioner.example", 42);
    assert_eq!(url, "https://provisioner.example/device/42");
    let path = url.trim_start_matches("https://provisioner.example/");
    assert_eq!(
        AppRoute::parse_path(&path.split('/').collect::<Vec<_>>(), &[]),
        Some(AppRoute::device(42u32))
    );
}

#[test]
fn lines_share_the_height_of_one_largest_line() {
    use super::layout::{LINE_GAP_RATIO, MAX_TEXT_RATIO, lines_layout};
    let (one, centres) = lines_layout(1);
    assert!(close(one, MAX_TEXT_RATIO));
    assert_eq!(centres.len(), 1);
    assert!(close(centres[0], 0.5));
    let (two, centres) = lines_layout(2);
    assert!(close(2.0 * two + LINE_GAP_RATIO * two, MAX_TEXT_RATIO));
    // centred on the band, the first on top
    assert!(close(centres[0] + centres[1], 1.0));
    assert!(centres[0] < centres[1]);
    // the outer edges of the lines are those of one largest line
    assert!(close(centres[0] - two / 2.0, 0.5 - MAX_TEXT_RATIO / 2.0));
}

#[test]
fn a_qr_code_takes_whole_dots_per_module() {
    use super::layout::qr_module_dots;
    // a 12 mm band at 203 dpi, a code of version 3
    assert_eq!(qr_module_dots(96.0, 29), 3);
    assert_eq!(qr_module_dots(57.0, 29), 1);
    // never less than one dot
    assert_eq!(qr_module_dots(10.0, 29), 1);
}
