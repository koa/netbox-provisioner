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
    let captured = capture(&ports, &[switch("switch1", "QCA-8337")]).expect("captured");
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
            ports: "all".into()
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
    let captured = capture(&ports, &[switch("switch1", "Atheros-8327")]).expect("captured");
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
    let captured = capture(&ports, &[switch("switch1", "Atheros-8327")]).expect("captured");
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
    let captured = capture(&ports, &[switch("switch1", "XY-9999")]).expect("captured");
    assert!(captured.profile.chips.is_empty());
    assert_eq!(captured.unresolved.len(), 1);
    assert!(captured.unresolved[0].contains("XY-9999"));
}

#[test]
fn what_is_missing_or_not_describable_is_refused() {
    assert_eq!(capture(&[], &[]), Err(CaptureError::NoPorts));
    let mut no_mtu = port("ether1", 1598, None);
    no_mtu.l2mtu = None;
    assert!(matches!(
        capture(&[no_mtu], &[]),
        Err(CaptureError::Incomplete(_))
    ));
    assert!(matches!(
        capture(&[port("qsfp28-1-1", 1584, None)], &[]),
        Err(CaptureError::NotDescribable(_))
    ));
    // the numbering must be the one a profile generates
    assert!(matches!(
        capture(&[port("ether2", 1598, None)], &[]),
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
    let captured = capture(&ports, &[]).expect("captured");
    let runs: Vec<_> = captured
        .profile
        .ethernet
        .iter()
        .map(|run| (run.name.as_str(), run.count))
        .collect();
    assert_eq!(runs, [("ether", 2), ("qsfp-plus", 8)]);
}
