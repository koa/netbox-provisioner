//! Scope: Tests of `ros::hw_facts`; nothing else.
use super::{
    RadioPackage, SwitchChip, SwitchChips, build_ethernet_ports, radio_package, same_board,
};
use crate::topology::PhysicalPortId;
use mikrotik_model::value::{Auto, HasNone};

#[test]
fn crs309_has_one_ether_and_eight_sfp_plus_ports() {
    let names: Vec<String> = build_ethernet_ports(b"CRS309-1G-8S+")
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    let mut wanted = vec!["ether1".to_string()];
    wanted.extend((1..=8).map(|n| format!("sfp-sfpplus{n}")));
    assert_eq!(names, wanted);
}

/// klr-sw-1: the module of a cage reports its shutdown temperature on its first lane only.
#[test]
fn crs354_qsfp_lanes_after_the_first_have_no_shutdown_temperature() {
    let ports = build_ethernet_ports(b"CRS354-48G-4S+2Q+");
    let temperatures: Vec<(String, Option<u8>)> = ports
        .iter()
        .filter(|port| port.default_name.to_string().starts_with("qsfpplus"))
        .map(|port| {
            (
                port.default_name.to_string(),
                port.data.sfp_shutdown_temperature,
            )
        })
        .collect();
    let wanted: Vec<(String, Option<u8>)> = (1..=2)
        .flat_map(|cage| {
            (1..=4).map(move |lane| (format!("qsfpplus{cage}-{lane}"), (lane == 1).then_some(95)))
        })
        .collect();
    assert_eq!(temperatures, wanted);
}

#[test]
fn crs318_poe_ports_have_their_power_settings() {
    let ports = build_ethernet_ports(b"CRS318-16P-2S+");
    let ether1 = &ports[0].data;
    assert_eq!(ether1.poe_voltage, Some(Auto::Auto));
    assert_eq!(ether1.power_cycle_interval, Some(HasNone::NoneValue));
    assert_eq!(ether1.power_cycle_ping_enabled, Some(false));
    let sfp1 = &ports[16].data;
    assert_eq!(sfp1.poe_voltage, None);
}

#[test]
fn hex_poe_has_poe_out_on_ether2_to_5() {
    let ports = build_ethernet_ports(b"RB960PGS");
    let names: Vec<_> = ports
        .iter()
        .map(|port| String::from_utf8_lossy(&port.default_name).into_owned())
        .collect();
    assert_eq!(
        names,
        ["ether1", "ether2", "ether3", "ether4", "ether5", "sfp1"]
    );
    assert_eq!(ports[0].data.poe_out, None);
    for port in &ports[1..5] {
        assert!(port.data.poe_out.is_some());
        assert_eq!(port.data.power_cycle_interval, Some(HasNone::NoneValue));
        assert_eq!(port.data.power_cycle_ping_enabled, Some(false));
        assert_eq!(port.data.poe_voltage, None);
    }
    assert_eq!(ports[5].data.l_2_mtu, Some(1600));
    assert_eq!(ports[5].data.poe_out, None);
}

#[test]
fn hap_ax2_poe_port_has_its_power_cycle_settings() {
    let ports = build_ethernet_ports(b"C52iG-5HaxD2HaxD");
    assert_eq!(ports.len(), 5);
    let ether1 = &ports[0];
    assert_eq!(&*ether1.default_name, b"ether1");
    assert_eq!(ether1.data.power_cycle_interval, Some(HasNone::NoneValue));
    assert_eq!(ether1.data.power_cycle_ping_enabled, Some(false));
    assert_eq!(ether1.data.poe_voltage, None);
    let ether2 = &ports[1];
    assert_eq!(&*ether2.default_name, b"ether2");
    assert_eq!(ether2.data.power_cycle_ping_enabled, None);
}

/// As bachman-wlan-dg reports it (7.20.4): `ether1` with `l2mtu=1598`, advertising up to 1G.
#[test]
fn cap_2n_has_one_port_and_runs_wireless() {
    let ports = build_ethernet_ports(b"RBcAP2n");
    assert_eq!(ports.len(), 1);
    assert_eq!(&*ports[0].default_name, b"ether1");
    assert_eq!(ports[0].data.l_2_mtu, Some(1598));
    assert_eq!(ports[0].data.advertise.len(), 6);
    assert_eq!(ports[0].data.poe_out, None);
    assert_eq!(radio_package(b"RBcAP2n"), Some(RadioPackage::Wireless));
}

/// As sat-switch reports it (7.23.8): five ports with `l2mtu=1598`, advertising up to 1G, on
/// an Atheros-8327, no radio.
#[test]
fn rb750gl_has_five_ports_on_its_switch_chip() {
    let ports = build_ethernet_ports(b"RB750GL");
    let names: Vec<_> = ports
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    assert_eq!(names, ["ether1", "ether2", "ether3", "ether4", "ether5"]);
    assert!(ports.iter().all(|port| port.data.l_2_mtu == Some(1598)
        && port.data.advertise.len() == 6
        && port.data.poe_out.is_none()));
    assert_eq!(radio_package(b"RB750GL"), None);
    let chips = SwitchChips::of(b"RB750GL");
    assert_eq!(
        chips.chip_of(PhysicalPortId::Ethernet(5)),
        Some(SwitchChip::Qca8337)
    );
}

/// As lab-crs226 reports it (7.24.6): 24 ports and two SFP+ cages with `l2mtu=1588`, the cages
/// advertising up to 10G without 2.5G and 5G, on the switch of a CRS1xx/2xx.
#[test]
fn crs226_has_24_ports_and_two_sfp_plus_cages() {
    let ports = build_ethernet_ports(b"CRS226-24G-2S+");
    let names: Vec<_> = ports
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    let mut wanted: Vec<_> = (1..=24).map(|n| format!("ether{n}")).collect();
    wanted.extend(["sfp-sfpplus1".to_string(), "sfpplus2".to_string()]);
    assert_eq!(names, wanted);
    assert!(
        ports
            .iter()
            .all(|port| port.data.l_2_mtu == Some(1588) && port.data.poe_out.is_none())
    );
    assert_eq!(ports[0].data.advertise.len(), 6);
    assert_eq!(ports[24].data.advertise.len(), 10);
    assert_eq!(
        SwitchChips::of(b"CRS226-24G-2S+").chip_of(PhysicalPortId::SfpPlus(2)),
        Some(SwitchChip::Crs1xx)
    );
}

/// As groove-38 reports it (7.14.1): `ether1` with `l2mtu=1600`, advertising up to 1G, no
/// switch chip, a radio of the legacy stack.
#[test]
fn groove_has_one_port_and_runs_wireless() {
    let ports = build_ethernet_ports(b"Groove A-52HPn");
    assert_eq!(ports.len(), 1);
    assert_eq!(&*ports[0].default_name, b"ether1");
    assert_eq!(ports[0].data.l_2_mtu, Some(1600));
    assert_eq!(ports[0].data.advertise.len(), 6);
    assert_eq!(ports[0].data.poe_out, None);
    assert_eq!(
        radio_package(b"Groove A-52HPn"),
        Some(RadioPackage::Wireless)
    );
    assert_eq!(
        SwitchChips::of(b"Groove A-52HPn").chip_of(PhysicalPortId::Ethernet(1)),
        None
    );
}

#[test]
fn first_wap_ac_has_one_port_and_runs_wireless() {
    let ports = build_ethernet_ports(b"RBwAPG-5HacT2HnD");
    assert_eq!(ports.len(), 1);
    assert_eq!(&*ports[0].default_name, b"ether1");
    assert_eq!(ports[0].data.l_2_mtu, Some(1600));
    assert_eq!(ports[0].data.poe_out, None);
    assert_eq!(
        radio_package(b"RBwAPG-5HacT2HnD"),
        Some(RadioPackage::Wireless)
    );
}

#[test]
fn hap_ac_poe_port_has_its_power_cycle_settings() {
    let ports = build_ethernet_ports(b"RB962UiGS-5HacT2HnT");
    let names: Vec<_> = ports
        .iter()
        .map(|port| String::from_utf8_lossy(&port.default_name).into_owned())
        .collect();
    assert_eq!(
        names,
        ["ether1", "ether2", "ether3", "ether4", "ether5", "sfp1"]
    );
    for port in &ports[..4] {
        assert_eq!(port.data.poe_out, None);
        assert_eq!(port.data.power_cycle_ping_enabled, None);
    }
    let ether5 = &ports[4].data;
    assert!(ether5.poe_out.is_some());
    assert_eq!(ether5.power_cycle_interval, Some(HasNone::NoneValue));
    assert_eq!(ether5.power_cycle_ping_enabled, Some(false));
    assert_eq!(ports[5].data.power_cycle_ping_enabled, None);
}

/// The lab's boards as `/system/routerboard` reports them against NetBox's device types.
#[test]
fn a_board_is_its_device_type_without_rb_and_spaces() {
    assert!(same_board("RB750Gr3", "RB750Gr3"));
    assert!(same_board("912UAG-2HPnD", "RB912UAG-2HPnD"));
    assert!(same_board("CRS318-16P-2S+", "crs318-16p-2s+"));
    // a revision is another board, NetBox has the first
    assert!(!same_board("SXT G-5HPacD r2", "RBSXTG-5HPacD"));
    assert!(!same_board("RBwAPG-5HacD2HnD", "Generic"));
}

/// NetBox' device type of the outdoor RB5009 is `RB5009UPr+S+OUT`, the board reports none of it.
#[test]
fn a_sales_variant_in_netbox_is_its_board() {
    assert!(same_board("RB5009UPr+S+", "RB5009UPr+S+OUT"));
    assert!(same_board("rb5009upr+s+out", "RB5009UPr+S+"));
    assert!(same_board("RB5009UPr+S+", "RB5009UPr+S+IN"));
    assert!(!same_board("RB5009UG+S+", "RB5009UPr+S+OUT"));
}

/// The product names the lab's NetBox has as device types.
#[test]
fn a_product_name_in_netbox_is_its_board() {
    assert!(same_board("RB962UiGS-5HacT2HnT", "hAP ac"));
    assert!(same_board("wAPG-5HaxD2HaxD", "wAP ax"));
    assert!(same_board("C52iG-5HaxD2HaxD", "hAP ax²"));
    assert!(same_board("CRS326-24G-2S+", "CRS326-24G-2S+RM"));
    // a kit of two revisions
    assert!(same_board("RBwAPG-60ad", "Wireless Wire"));
    assert!(same_board("RBwAPG-60ad-A", "Wireless Wire"));
    // the modem's part number after `&` isn't the board's
    assert!(same_board("S53UG+5HaxD2HaxD", "S53UG+5HaxD2HaxD&FG621-EA"));
    assert!(!same_board("RBwAPG-5HacD2HnD", "hAP ac"));
}

#[test]
fn rb5009_has_a_2_5g_port_poe_out_on_all_eight_and_one_sfp_plus_cage() {
    let ports = build_ethernet_ports(b"RB5009UPr+S+");
    let names: Vec<_> = ports
        .iter()
        .map(|port| String::from_utf8_lossy(&port.default_name).into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "ether1",
            "ether2",
            "ether3",
            "ether4",
            "ether5",
            "ether6",
            "ether7",
            "ether8",
            "sfp-sfpplus1"
        ]
    );
    for port in &ports[..8] {
        assert!(port.data.poe_out.is_some());
    }
    assert_eq!(ports[8].data.poe_out, None);
}

#[test]
fn wap_ax_has_two_ports_and_runs_wifi_qcom() {
    let ports = build_ethernet_ports(b"wAPG-5HaxD2HaxD");
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0].default_name.to_string(), "ether1");
    assert_eq!(ports[1].default_name.to_string(), "ether2");
    assert!(ports.iter().all(|port| port.data.poe_out.is_none()));
    assert!(ports.iter().all(|port| port.data.l_2_mtu == Some(1600)));
    assert_eq!(
        radio_package(b"wAPG-5HaxD2HaxD"),
        Some(RadioPackage::WifiQcom)
    );
}

#[test]
fn hap_lite_has_four_ports_and_one_radio_and_runs_wireless() {
    use super::build_wireless_ports;
    let ports = build_ethernet_ports(b"RB941-2nD");
    let names: Vec<_> = ports
        .iter()
        .map(|port| String::from_utf8_lossy(&port.default_name).into_owned())
        .collect();
    assert_eq!(names, ["ether1", "ether2", "ether3", "ether4"]);
    assert!(ports.iter().all(|port| port.data.poe_out.is_none()));
    assert_eq!(build_wireless_ports(b"RB941-2nD").len(), 1);
    assert_eq!(radio_package(b"RB941-2nD"), Some(RadioPackage::Wireless));
    assert!(same_board("RB941-2nD", "hAP lite"));
}

/// What the provisioner writes for 1og-tv (hEX, RB750Gr2, 6.42.6): five ports with `l2mtu=1598`
/// advertising up to 1G on a QCA-8337.
fn rb750gr2_profile() -> serde_json::Value {
    serde_json::json!({
        "schema": 1,
        "ethernet": [{
            "name": "ether", "count": 5, "l2mtu": 1598,
            "advertise": [
                "10M-baseT-half", "10M-baseT-full", "100M-baseT-half", "100M-baseT-full",
                "1G-baseT-half", "1G-baseT-full"
            ]
        }],
        "chips": [{ "family": "qca8337", "ports": "ether1-5" }]
    })
}

#[test]
fn a_profile_describes_a_board_the_table_does_not_have() {
    use super::{BoardProfile, ethernet_ports};
    assert!(build_ethernet_ports(b"RB750Gr2").is_empty());
    let profile = BoardProfile::from_json(&rb750gr2_profile()).expect("valid");
    let ports = ethernet_ports(Some(&profile), b"RB750Gr2");
    let names: Vec<_> = ports.iter().map(|p| p.default_name.to_string()).collect();
    assert_eq!(names, ["ether1", "ether2", "ether3", "ether4", "ether5"]);
    assert!(ports.iter().all(|port| port.data.l_2_mtu == Some(1598)
        && port.data.advertise.len() == 6
        && port.data.poe_out.is_none()));
    let chips = SwitchChips::of_device(Some(&profile), b"RB750Gr2");
    assert_eq!(
        chips.chip_of(PhysicalPortId::Ethernet(5)),
        Some(SwitchChip::Qca8337)
    );
}

/// The profile of a board the table has gives what the table gives: a profile can replace the
/// table entry.
#[test]
fn a_profile_of_the_rb750gl_equals_its_table_entry() {
    use super::BoardProfile;
    let profile = BoardProfile::from_json(&rb750gr2_profile()).expect("valid");
    assert_eq!(
        profile.ethernet_ports(),
        build_ethernet_ports(b"RB750GL"),
        "the ports of an RB750GL"
    );
    assert_eq!(
        profile.switch_chips(),
        SwitchChips::of(b"RB750GL"),
        "the chip of an RB750GL"
    );
}

#[test]
fn without_a_profile_the_table_decides() {
    use super::ethernet_ports;
    assert_eq!(
        ethernet_ports(None, b"RB750GL"),
        build_ethernet_ports(b"RB750GL")
    );
    assert_eq!(
        SwitchChips::of_device(None, b"RB750GL"),
        SwitchChips::of(b"RB750GL")
    );
}

#[test]
fn what_a_later_version_adds_to_a_profile_is_ignored() {
    use super::BoardProfile;
    let mut json = rb750gr2_profile();
    json["features"] = serde_json::json!(["l3-offload", "something-new"]);
    json["ethernet"][0]["something"] = serde_json::json!(true);
    json["chips"][0]["ports_future"] = serde_json::json!("x");
    assert!(BoardProfile::from_json(&json).is_ok());
}

#[test]
fn an_invalid_profile_is_refused() {
    use super::{BoardProfile, ProfileError};
    let with = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut json = rb750gr2_profile();
        change(&mut json);
        BoardProfile::from_json(&json)
    };
    assert!(matches!(
        with(&|json| json["schema"] = 2.into()),
        Err(ProfileError::NewerSchema { found: 2 })
    ));
    assert!(matches!(
        with(&|json| json["ethernet"] = serde_json::json!([])),
        Err(ProfileError::NoPorts)
    ));
    assert!(matches!(
        with(&|json| json["ethernet"][0]["advertise"][0] = "fast".into()),
        Err(ProfileError::Ethernet { .. })
    ));
    assert!(matches!(
        with(&|json| json["ethernet"][0]["name"] = "wlan".into()),
        Err(ProfileError::Ethernet { .. })
    ));
    assert!(matches!(
        with(&|json| json["ethernet"][0]["count"] = 0.into()),
        Err(ProfileError::Ethernet { .. })
    ));
    assert!(matches!(
        with(&|json| json["ethernet"][0]["l2mtu"] = 12.into()),
        Err(ProfileError::Ethernet { .. })
    ));
    assert!(matches!(
        with(&|json| json["chips"][0]["family"] = "mystery".into()),
        Err(ProfileError::Chip { .. })
    ));
    assert!(matches!(
        with(&|json| json["chips"][0]["ports"] = "ether5-1".into()),
        Err(ProfileError::Chip { .. })
    ));
    assert!(matches!(
        with(&|json| *json = serde_json::json!("text")),
        Err(ProfileError::Json(_))
    ));
}

#[test]
fn a_profile_can_have_sfp_cages_and_poe_out() {
    use super::BoardProfile;
    let json = serde_json::json!({
        "schema": 1,
        "ethernet": [
            { "name": "ether", "count": 1, "l2mtu": 1598, "advertise": ["1G-baseT-full"] },
            { "name": "ether", "count": 4, "l2mtu": 1598, "advertise": ["1G-baseT-full"],
              "poe_out": "power-cycle" },
            { "name": "sfp", "count": 1, "l2mtu": 1600, "advertise": ["1G-baseX"] }
        ],
        "chips": [{ "family": "qca8337", "ports": "ether1-5+sfp1" }]
    });
    let profile = BoardProfile::from_json(&json).expect("valid");
    let ports = profile.ethernet_ports();
    let names: Vec<_> = ports.iter().map(|p| p.default_name.to_string()).collect();
    assert_eq!(
        names,
        ["ether1", "ether2", "ether3", "ether4", "ether5", "sfp1"]
    );
    assert_eq!(
        ports
            .iter()
            .filter(|port| port.data.poe_out.is_some())
            .count(),
        4
    );
    assert_eq!(
        profile.switch_chips().chip_of(PhysicalPortId::Sfp(1)),
        Some(SwitchChip::Qca8337)
    );
}
