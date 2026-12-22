//! Scope: Tests of the plan step of „Board erfassen“ in NetBox's preview; reading a device is
//! tested with `hw_facts::capture`.
use super::*;
use crate::{
    device::ros::hw_facts::{BoardProfile, ChipRun},
    topology::test::example_topology,
};

/// The step writes the profile to its device type, in the preview that every device of the type
/// has it, and a device of another type doesn't.
#[test]
fn the_preview_gives_every_device_of_the_type_the_profile() {
    let topology = example_topology();
    let device = topology
        .list_devices()
        .find(|device| device.has_routeros() && device.device_type_id().is_some())
        .expect("a RouterOS device");
    let profile = serde_json::json!({
        "schema": 1,
        "ethernet": [{
            "name": "ether", "count": 5, "l2mtu": 1598,
            "advertise": ["1G-baseT-full"]
        }],
        "chips": [{ "family": "qca8337", "ports": "all" }]
    });
    let mut plan = NetboxPlan::new(
        &device,
        Plan::BoardProfile {
            device_type: device.device_type().into(),
        },
    );
    plan.steps
        .push(PlanStep::UpdateBoardProfile(UpdateBoardProfile {
            device: plan_device(&device),
            device_type: device.device_type().into(),
            device_type_id: device.device_type_id().expect("its type"),
            profile: profile.to_string().into(),
            profile_before: None,
            unresolved: vec![],
        }));
    let after = plan.preview_topology().expect("preview");
    for other in after.list_devices() {
        let has = other.hw_profile().expect("valid").is_some();
        assert_eq!(
            has,
            other.device_type() == device.device_type(),
            "{}",
            other.name()
        );
    }
    let read = after
        .get_device_by_id(&device.id())
        .expect("the device")
        .hw_profile()
        .expect("valid")
        .expect("a profile");
    assert_eq!(read, BoardProfile::from_json(&profile).expect("valid"));
    // every RouterOS device of the type is one the plan changes the configuration of
    let configured: Vec<_> = plan.changed_devices(&[]).iter().map(|d| d.id()).collect();
    assert!(configured.contains(&device.id()));
}

fn captured() -> BoardProfile {
    BoardProfile::from_json(&serde_json::json!({
        "schema": 1,
        "ethernet": [{ "name": "ether", "count": 5, "l2mtu": 1598, "advertise": ["1G-baseT-full"] }],
        "radio_package": "wireless",
        "radios": [{ "stack": "wireless", "count": 1, "l2mtu": 1600 }]
    }))
    .expect("valid")
}

fn input() -> BoardProfileInput {
    BoardProfileInput::default()
}

/// What the operator gives goes into the profile; what is left out stays as the device type has it.
#[test]
fn entries_of_the_operator_are_merged_and_kept() {
    let mut profile = captured();
    let groups = vec![PoeGroupInput {
        ports: " 2-5 ".into(),
        low: 2000,
        high: Some(2000),
    }];
    merge(
        &mut profile,
        None,
        &BoardProfileInput {
            poe_groups: Some(groups),
            antenna_gain: Some(14),
            runs_wireless: Some(true),
            ..input()
        },
        None,
    );
    assert_eq!(profile.poe_groups.len(), 1);
    assert_eq!(profile.poe_groups[0].ports, "2-5");
    assert_eq!(profile.radios[0].antenna_gain, Some(14));
    assert!(profile.runs_wireless);
    // read again, with nothing typed: the entries of the device type stay
    let mut again = captured();
    merge(&mut again, Some(&profile), &input(), None);
    assert_eq!(again.poe_groups, profile.poe_groups);
    assert_eq!(again.radios[0].antenna_gain, Some(14));
    assert!(again.runs_wireless);
    // an empty list takes the groups away, a gain of 0 the gain
    merge(
        &mut again,
        Some(&profile),
        &BoardProfileInput {
            poe_groups: Some(vec![]),
            antenna_gain: Some(0),
            ..input()
        },
        None,
    );
    assert!(again.poe_groups.is_empty());
    assert_eq!(again.radios[0].antenna_gain, None);
}

#[test]
fn an_entry_answers_its_note_only() {
    let mut profile = captured();
    assert!(!answered("PoE-Grenzen (Strom je Gruppe)", &profile));
    assert!(!answered("Antennengewinn 14 dBi gemeldet", &profile));
    merge(
        &mut profile,
        None,
        &BoardProfileInput {
            poe_groups: Some(vec![PoeGroupInput {
                ports: "1".into(),
                low: 600,
                high: None,
            }]),
            ..input()
        },
        None,
    );
    assert!(answered("PoE-Grenzen (Strom je Gruppe)", &profile));
    assert!(!answered("Antennengewinn 14 dBi gemeldet", &profile));
    // a note of something else stays
    assert!(!answered("Switch-Chip nicht lesbar", &profile));
}

/// What was typed is checked like any profile: a port range out of order is refused.
#[test]
fn a_bad_entry_makes_an_invalid_profile() {
    let mut profile = captured();
    merge(
        &mut profile,
        None,
        &BoardProfileInput {
            poe_groups: Some(vec![PoeGroupInput {
                ports: "5-2".into(),
                low: 600,
                high: None,
            }]),
            ..input()
        },
        None,
    );
    let value = serde_json::to_value(&profile).expect("json");
    assert!(BoardProfile::from_json(&value).is_err());
}

/// The model the device reports becomes one of the board's names, once; the names of the device
/// type's profile stay, and a name that differs only by case or `RB` isn't added twice.
#[test]
fn the_reported_model_becomes_a_name_of_the_board() {
    let mut profile = captured();
    merge(&mut profile, None, &input(), Some("RB941-2nD"));
    assert_eq!(profile.routerboard_models, ["RB941-2nD"]);
    let before = profile.clone();
    // the same board, reported without its RB
    let mut again = captured();
    merge(&mut again, Some(&before), &input(), Some("941-2nD"));
    assert_eq!(again.routerboard_models, ["RB941-2nD"]);
    // another name of it is added
    let mut other = captured();
    merge(&mut other, Some(&before), &input(), Some("941-2nD-r2"));
    assert_eq!(other.routerboard_models, ["RB941-2nD", "941-2nD-r2"]);
    assert!(other.names_board("rb941-2nd-R2"));
    // a CHR reports none
    let mut chr = captured();
    merge(&mut chr, None, &input(), None);
    assert!(chr.routerboard_models.is_empty());
}

fn with_unknown_chip() -> BoardProfile {
    let mut profile = captured();
    profile.chips = vec![ChipRun {
        family: "other".into(),
        ports: "all".into(),
        features: vec![],
    }];
    profile
}

/// What the operator says an unknown chip does goes to every chip the code has no name for, the
/// names the code doesn't know are left out, and what the device type has already stays.
#[test]
fn the_features_of_an_unknown_chip_are_taken_and_kept() {
    let mut profile = with_unknown_chip();
    merge(
        &mut profile,
        None,
        &BoardProfileInput {
            chip_features: Some(vec![
                "vlan-filtering-offload".into(),
                "bridge-offload".into(),
                "made-up".into(),
            ]),
            ..input()
        },
        None,
    );
    assert_eq!(
        profile.chips[0].features,
        ["bridge-offload", "vlan-filtering-offload"]
    );
    // read again, nothing typed: the same chip keeps them
    let mut again = with_unknown_chip();
    merge(&mut again, Some(&profile), &input(), None);
    assert_eq!(again.chips[0].features, profile.chips[0].features);
    // a chip the code knows takes none
    let mut known = captured();
    known.chips = vec![ChipRun {
        family: "qca8337".into(),
        ports: "all".into(),
        features: vec![],
    }];
    merge(
        &mut known,
        None,
        &BoardProfileInput {
            chip_features: Some(vec!["bridge-offload".into()]),
            ..input()
        },
        None,
    );
    assert!(known.chips[0].features.is_empty());
}

#[test]
fn a_chip_note_is_answered_once_its_features_are_named() {
    let note = "Switch-Chip `XY-9999` (switch1) ist dem Provisioner unbekannt: ohne Angabe";
    let mut profile = with_unknown_chip();
    assert!(!answered(note, &profile));
    profile.chips[0].features = vec!["bridge-offload".into()];
    assert!(answered(note, &profile));
    // a note about the ports of a chip isn't this one
    assert!(!answered(
        "Switch-Chip nicht lesbar: no answer",
        &with_unknown_chip()
    ));
}

fn templates(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(name, kind)| ((*name).to_owned(), (*kind).to_owned()))
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// Templates that fit the ports say nothing; the radios and virtual ones among them don't count.
#[test]
fn templates_that_fit_the_ports_have_no_note() {
    let ports = names(&["ether1", "ether2", "sfp1"]);
    let fitting = templates(&[
        ("ether1", "1000base-t"),
        ("ether2", "1000base-t"),
        ("sfp1", "1000base-x-sfp"),
        ("wlan1", "ieee802.11ac"),
        ("lo", "virtual"),
        ("bridge", "bridge"),
    ]);
    assert!(template_notes(&ports, &fitting).is_empty());
}

#[test]
fn a_port_without_a_template_and_a_template_without_a_port_are_named() {
    let ports = names(&["ether1", "ether2", "ether3"]);
    let notes = template_notes(
        &ports,
        &templates(&[("ether1", "1000base-t"), ("ether9", "1000base-t")]),
    );
    assert_eq!(notes.len(), 2);
    assert!(notes[0].contains("fehlen für die Ports ether2, ether3"));
    assert!(notes[1].contains("ohne Port am Gerät ether9"));
}

#[test]
fn a_device_type_without_templates_is_one_note_and_long_lists_are_cut() {
    let ports = names(&["ether1"]);
    let notes = template_notes(&ports, &[]);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("hat keine"));
    let many: Vec<String> = (1..=20).map(|n| format!("ether{n}")).collect();
    let notes = template_notes(&many, &templates(&[("ether1", "1000base-t")]));
    assert!(notes[0].contains("und 11 weitere"), "{}", notes[0]);
}
