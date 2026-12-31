//! Scope: Tests of `capture`; nothing else.
use super::*;

const SPEEDS_1G: [&str; 6] = [
    "10M-baseT-half",
    "10M-baseT-full",
    "100M-baseT-half",
    "100M-baseT-full",
    "1G-baseT-half",
    "1G-baseT-full",
];

fn port(name: &str, l2mtu: u16, switch: Option<&str>) -> ReadPort {
    ReadPort {
        default_name: name.into(),
        l2mtu: Some(l2mtu),
        advertise: SPEEDS_1G.map(String::from).to_vec(),
        poe_out: None,
        switch: switch.map(String::from),
    }
}

fn switch(name: &str, kind: &str) -> ReadSwitch {
    ReadSwitch {
        name: name.into(),
        kind: kind.into(),
    }
}

/// 1og-tv, a hEX (RB750Gr2) on 6.42.6, as it printed.
#[test]
fn the_rb750gr2_of_1og_tv() {
    let ports: Vec<_> = (1..=5)
        .map(|n| port(&format!("ether{n}"), 1598, Some("switch1")))
        .collect();
    let captured = capture(
        &ports,
        &[switch("switch1", "QCA-8337")],
        &ReadRadios::default(),
    )
    .expect("captured");
    assert!(captured.unresolved.is_empty());
    assert_eq!(
        captured.profile.ethernet,
        [EthernetRun {
            name: "ether".into(),
            count: 5,
            l2mtu: 1598,
            advertise: SPEEDS_1G.map(String::from).to_vec(),
            poe_out: None,
        }]
    );
    assert_eq!(
        captured.profile.chips,
        [ChipRun {
            family: "qca8337".into(),
            ports: "all".into(),
            features: vec![]
        }]
    );
}

/// A profile built from a known board's ports is the one the table gives.
#[test]
fn the_profile_of_a_table_board_gives_its_ports_back() {
    use crate::device::ros::hw_facts::{SwitchChips, build_ethernet_ports};
    let ports: Vec<_> = build_ethernet_ports(b"RB750GL")
        .iter()
        .map(|port| ReadPort {
            default_name: port.default_name.to_string(),
            l2mtu: port.data.l_2_mtu,
            advertise: port
                .data
                .advertise
                .iter()
                .map(|speed| {
                    use mikrotik_model::value::RosValue;
                    String::from_utf8_lossy(&speed.encode_ros()).into_owned()
                })
                .collect(),
            poe_out: None,
            switch: Some("switch1".into()),
        })
        .collect();
    let captured = capture(
        &ports,
        &[switch("switch1", "Atheros-8327")],
        &ReadRadios::default(),
    )
    .expect("captured");
    assert_eq!(
        captured.profile.ethernet_ports(),
        build_ethernet_ports(b"RB750GL")
    );
    // `all` and `ether1-5` are the same on a board of five ports
    let (got, table) = (captured.profile.switch_chips(), SwitchChips::of(b"RB750GL"));
    for number in 1..=5 {
        let port = crate::topology::PhysicalPortId::Ethernet(number);
        assert_eq!(got.chip_of(port), table.chip_of(port), "ether{number}");
    }
}

#[test]
fn runs_split_where_the_ports_differ() {
    let mut ports: Vec<_> = (1..=5)
        .map(|n| port(&format!("ether{n}"), 1598, Some("switch1")))
        .collect();
    for port in &mut ports[1..] {
        port.poe_out = Some(PoeKind::PowerCycle);
    }
    ports.push(port("sfp1", 1600, None));
    let captured = capture(
        &ports,
        &[switch("switch1", "Atheros-8327")],
        &ReadRadios::default(),
    )
    .expect("captured");
    let runs: Vec<_> = captured
        .profile
        .ethernet
        .iter()
        .map(|run| (run.name.as_str(), run.count, run.poe_out.as_deref()))
        .collect();
    assert_eq!(
        runs,
        [
            ("ether", 1, None),
            ("ether", 4, Some("power-cycle")),
            ("sfp", 1, None)
        ]
    );
    // the chip has five of the six ports
    assert_eq!(captured.profile.chips[0].ports, "ether1-5");
}

#[test]
fn a_chip_the_provisioner_does_not_know_is_left_to_the_operator() {
    let ports: Vec<_> = (1..=2)
        .map(|n| port(&format!("ether{n}"), 1598, Some("switch1")))
        .collect();
    let captured = capture(
        &ports,
        &[switch("switch1", "XY-9999")],
        &ReadRadios::default(),
    )
    .expect("captured");
    // it is in the profile as a chip that offloads nothing yet, and the note says so
    assert_eq!(captured.profile.chips.len(), 1);
    assert_eq!(captured.profile.chips[0].family, "other");
    assert!(captured.profile.chips[0].features.is_empty());
    assert_eq!(captured.unresolved.len(), 1);
    assert!(captured.unresolved[0].contains("XY-9999"));
}

#[test]
fn what_is_missing_or_not_describable_is_refused() {
    assert_eq!(
        capture(&[], &[], &ReadRadios::default()),
        Err(CaptureError::NoPorts)
    );
    let mut no_mtu = port("ether1", 1598, None);
    no_mtu.l2mtu = None;
    assert!(matches!(
        capture(&[no_mtu], &[], &ReadRadios::default()),
        Err(CaptureError::Incomplete(_))
    ));
    assert!(matches!(
        capture(
            &[port("qsfp28-1-1", 1584, None)],
            &[],
            &ReadRadios::default()
        ),
        Err(CaptureError::NotDescribable(_))
    ));
    // the numbering must be the one a profile generates
    assert!(matches!(
        capture(&[port("ether2", 1598, None)], &[], &ReadRadios::default()),
        Err(CaptureError::NotDescribable(_))
    ));
}

#[test]
fn chips_are_told_by_the_type_the_device_reports() {
    for (kind, family) in [
        ("QCA-8337", Some("qca8337")),
        ("Atheros-8327", Some("qca8337")),
        ("Atheros-8227", Some("atheros8227")),
        ("MT7621", Some("mediatek")),
        ("Marvell-98DX226S", Some("prestera")),
        ("Marvell-98PX1012", Some("ipq-ppe")),
        ("QCA-8513L", Some("crs1xx")),
        ("Marvell-88E6393X", Some("marvell88e6")),
        ("Nothing", None),
    ] {
        assert_eq!(super::family(kind), family, "{kind}");
    }
}

/// A CRS354's QSFP+ cages are numbered through, four lanes to a cage.
/// lte-16, a D53G-5HacD2HnD: RouterOS printed its ports out of their order.
#[test]
fn ports_printed_out_of_order_are_taken_by_their_numbers() {
    let ports: Vec<_> = [1, 2, 5, 3, 4]
        .map(|n| port(&format!("ether{n}"), 1598, Some("switch1")))
        .to_vec();
    let captured = capture(
        &ports,
        &[switch("switch1", "MT7621")],
        &ReadRadios::default(),
    )
    .expect("captured");
    assert_eq!(captured.profile.ethernet.len(), 1);
    assert_eq!(captured.profile.ethernet[0].count, 5);
    let names: Vec<String> = captured
        .profile
        .ethernet_ports()
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    assert_eq!(names, ["ether1", "ether2", "ether3", "ether4", "ether5"]);
}

#[test]
fn qsfp_plus_lanes_are_a_run() {
    let mut ports: Vec<_> = (1..=2)
        .map(|n| port(&format!("ether{n}"), 1584, None))
        .collect();
    for cage in 1..=2 {
        for lane in 1..=4 {
            ports.push(port(&format!("qsfpplus{cage}-{lane}"), 1584, None));
        }
    }
    let captured = capture(&ports, &[], &ReadRadios::default()).expect("captured");
    let runs: Vec<_> = captured
        .profile
        .ethernet
        .iter()
        .map(|run| (run.name.as_str(), run.count))
        .collect();
    assert_eq!(runs, [("ether", 2), ("qsfp-plus", 8)]);
}

fn radios(packages: &[&str], wireless: &[(&str, u16)], wifi: usize, w60g: usize) -> ReadRadios {
    ReadRadios {
        packages: packages.iter().map(|p| p.to_string()).collect(),
        wireless: wireless
            .iter()
            .map(|(name, mtu)| ReadWireless {
                default_name: (*name).into(),
                l2mtu: Some(*mtu),
                antenna_gain: Some(0),
            })
            .collect(),
        wifi,
        w60g,
    }
}

fn four_ports() -> Vec<ReadPort> {
    (1..=4)
        .map(|n| port(&format!("ether{n}"), 1598, Some("switch1")))
        .collect()
}

/// A hAP lite: one 2.4 GHz radio of the old stack, in the `wireless` package.
#[test]
fn a_board_with_a_wireless_radio_has_its_package_and_radio() {
    let read = radios(&["routeros", "wireless"], &[("wlan1", 1600)], 0, 0);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert_eq!(captured.profile.radio_package.as_deref(), Some("wireless"));
    assert_eq!(
        captured.profile.radios,
        [RadioRun {
            stack: "wireless".into(),
            count: 1,
            l2mtu: Some(1600),
            antenna_gain: None
        }]
    );
    assert!(captured.unresolved.is_empty());
    // what the profile builds is what the device has
    assert_eq!(captured.profile.wireless_ports().len(), 1);
}

/// A wAP ax: two radios of `/interface/wifi`, whose package is the profile's, no radio table.
#[test]
fn a_board_with_wifi_radios_has_the_package_of_its_driver() {
    let read = radios(&["routeros", "wifi-qcom"], &[], 2, 0);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert_eq!(captured.profile.radio_package.as_deref(), Some("wifi-qcom"));
    assert!(captured.profile.radios.is_empty());
    let read = radios(&["routeros", "wifi-qcom-ac"], &[], 2, 0);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert_eq!(
        captured.profile.radio_package.as_deref(),
        Some("wifi-qcom-ac")
    );
}

#[test]
fn a_60_ghz_board_has_its_radio_and_the_wireless_package() {
    let read = radios(&["routeros", "wireless"], &[], 0, 1);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert_eq!(captured.profile.radio_package.as_deref(), Some("wireless"));
    assert_eq!(captured.profile.w60g_ports().len(), 1);
}

#[test]
fn a_board_without_radios_has_neither_package_nor_radios() {
    let captured = capture(&four_ports(), &[], &ReadRadios::default()).expect("captured");
    assert_eq!(captured.profile.radio_package, None);
    assert!(captured.profile.radios.is_empty());
    // a package without radios is the operator's to look at
    let read = radios(&["routeros", "wifi-qcom"], &[], 0, 0);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert_eq!(captured.profile.radio_package, None);
    assert_eq!(captured.unresolved.len(), 1);
}

#[test]
fn radios_that_do_not_make_a_run_are_left_to_the_operator() {
    let read = radios(&["wireless"], &[("wlan1", 1600), ("wlan2", 1598)], 0, 0);
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert!(captured.profile.radios.is_empty());
    assert_eq!(captured.unresolved.len(), 1);
}

/// A point-to-point board (one port) has its antenna's gain left to the operator; an access
/// point with several ports reports one too (a wAP ac: 3 dBi), which says nothing.
#[test]
fn only_a_board_with_one_port_asks_for_its_antenna_gain() {
    let one_port = vec![port("ether1", 1598, None)];
    let mut read = radios(&["wireless"], &[("wlan1", 1600)], 0, 0);
    read.wireless[0].antenna_gain = Some(14);
    let captured = capture(&one_port, &[], &read).expect("captured");
    assert_eq!(captured.profile.radios.len(), 1);
    assert!(captured.unresolved[0].contains("14 dBi"));
    let captured = capture(&four_ports(), &[], &read).expect("captured");
    assert!(captured.unresolved.is_empty());
}

#[test]
fn poe_out_leaves_the_limits_to_the_operator() {
    let mut ports = four_ports();
    ports[1].poe_out = Some(PoeKind::PowerCycle);
    let captured = capture(&ports, &[], &ReadRadios::default()).expect("captured");
    assert!(
        captured
            .unresolved
            .iter()
            .any(|note| note.contains("PoE-Grenzen"))
    );
    assert!(captured.profile.poe_groups.is_empty());
}
