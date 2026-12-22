//! Scope: Tests that the profiles of the board table give back the table; nothing else.
use super::*;
use crate::device::ros::hw_facts::{
    BoardProfile, SwitchChips, build_ethernet_ports, build_w60g_ports, build_wireless_ports,
    poe_groups, poe_groups_of, radio_package, radio_package_of, runs_wireless, runs_wireless_of,
    w60g_ports, wireless_ports,
};

fn name(model: &[u8]) -> String {
    String::from_utf8_lossy(model).into_owned()
}

/// A profile, as NetBox holds it (JSON) and read back, is what the table gives for the board:
/// ports, chips, the radios' package and radios, and the PoE groups.
#[test]
fn every_profile_gives_back_what_the_table_gives() {
    for &model in BOARDS {
        let profile = table_profile(model).unwrap_or_else(|| panic!("no profile: {}", name(model)));
        let json = serde_json::to_value(&profile).expect("json");
        let read: BoardProfile =
            BoardProfile::from_json(&json).unwrap_or_else(|e| panic!("{}: {e}", name(model)));
        assert_eq!(read, profile, "{}", name(model));
        let board = name(model);
        assert_eq!(
            read.ethernet_ports(),
            build_ethernet_ports(model),
            "ports of {board}"
        );
        assert_eq!(
            read.switch_chips(),
            SwitchChips::of(model),
            "chips of {board}"
        );
        assert_eq!(
            radio_package_of(Some(&read), b"X"),
            radio_package(model),
            "package of {board}"
        );
        assert_eq!(
            runs_wireless_of(Some(&read), b"X"),
            runs_wireless(model),
            "runs_wireless of {board}"
        );
        assert_eq!(
            wireless_ports(Some(&read), b"X"),
            build_wireless_ports(model),
            "radios of {board}"
        );
        assert_eq!(
            w60g_ports(Some(&read), b"X"),
            build_w60g_ports(model),
            "60 GHz radios of {board}"
        );
        assert_eq!(
            &*poe_groups_of(Some(&read), b"X"),
            poe_groups(model),
            "PoE groups of {board}"
        );
    }
}

/// The list is the table: every model the ethernet table names is in it, and each of its
/// entries has ports. A board added to the table without being listed fails here.
#[test]
fn the_list_has_every_board_of_the_table() {
    let source = include_str!("../../hw_facts.rs");
    let start = source.find("fn board_runs(").expect("the table's function");
    let end = source[start..].find("\n}\n").expect("its end") + start;
    let mut in_table = Vec::new();
    for part in source[start..end].split("b\"").skip(1) {
        if let Some(literal) = part.split('"').next() {
            in_table.push(literal.as_bytes().to_vec());
        }
    }
    assert!(in_table.len() > 20, "the scan found {}", in_table.len());
    for model in &in_table {
        assert!(
            BOARDS.contains(&model.as_slice()),
            "{} is in the table, not in BOARDS",
            name(model)
        );
    }
    for &model in BOARDS {
        assert!(
            in_table.iter().any(|found| found == model),
            "{} is in BOARDS, not in the table",
            name(model)
        );
    }
    assert!(table_profile(b"Unknown").is_none());
}

/// A board's profile of the table in a few known cases, for the reader of the JSON.
#[test]
fn a_few_profiles_as_known() {
    let hap_ac = table_profile(b"RB962UiGS-5HacT2HnT").expect("profile");
    assert_eq!(hap_ac.ethernet.len(), 3);
    assert_eq!(hap_ac.ethernet[1].poe_out.as_deref(), Some("power-cycle"));
    assert_eq!(hap_ac.radio_package.as_deref(), Some("wireless"));
    assert_eq!(hap_ac.poe_groups[0].ports, "5");
    let crs354 = table_profile(b"CRS354-48G-4S+2Q+").expect("profile");
    assert_eq!(crs354.chips.len(), 2);
    assert_eq!(crs354.chips[0].family, "atheros8227");
    assert_eq!(crs354.chips[0].ports, "ether49-49");
    let sxt = table_profile(b"SXT G-5HPacD").expect("profile");
    assert_eq!(sxt.radios[0].antenna_gain, Some(14));
    assert_eq!(sxt.radios[0].l2mtu, None);
}

/// A board's profile names the model RouterOS reports, also without its `RB` (RouterOS 6 reports
/// some so), whatever case or spaces.
#[test]
fn a_profile_names_the_board_it_is_for() {
    for &model in BOARDS {
        let profile = table_profile(model).expect("profile");
        assert!(
            profile.names_board(&name(model)),
            "{} names itself",
            name(model)
        );
    }
    let lite = table_profile(b"RB941-2nD").expect("profile");
    assert_eq!(lite.routerboard_models, ["RB941-2nD", "941-2nD"]);
    assert!(lite.names_board("941-2nd"));
    assert!(!lite.names_board("RB750GL"));
    // no `RB` to take off
    let sxt = table_profile(b"SXT G-5HPacD r2").expect("profile");
    assert_eq!(sxt.routerboard_models, ["SXT G-5HPacD r2"]);
}
