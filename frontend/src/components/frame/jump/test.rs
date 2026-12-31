//! Scope: Tests of the jump search's hits and targets; nothing else.
use super::{SHOWN, Target, hits, target};
use crate::{
    graphql::authenticated::directory::{DirectoryEntry, DirectoryKind},
    routes::{AppRoute, DeviceView},
};

fn entry(kind: DirectoryKind, id: i32, name: &str, terms: &[&str]) -> DirectoryEntry {
    DirectoryEntry {
        kind,
        id,
        name: name.into(),
        device: Some(3),
        site: Some(1),
        terms: terms.iter().map(|t| t.to_string()).collect(),
    }
}

#[test]
fn a_port_is_found_by_any_of_its_addresses() {
    let entries = [
        entry(DirectoryKind::Device, 3, "lab-hex", &["HFK0A1B2C3"]),
        entry(
            DirectoryKind::Port,
            40,
            "lab-hex ether2",
            &["192.168.101.5", "2a02:16a:fe00::5"],
        ),
    ];
    let found = hits(&entries, "2A02:16A");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].entry.name, "lab-hex ether2");
    assert_eq!(found[0].term, Some("2a02:16a:fe00::5"));
    assert_eq!(
        target(found[0].entry),
        Some(Target::Route(AppRoute::device_tab(3u32, DeviceView::Ports)))
    );
}

#[test]
fn a_name_starting_with_it_comes_first() {
    let entries = [
        entry(DirectoryKind::Port, 40, "lab-hex ether2", &[]),
        entry(DirectoryKind::Device, 9, "x-hex", &[]),
        entry(DirectoryKind::Device, 3, "hex-keller", &[]),
    ];
    let names = hits(&entries, "hex")
        .into_iter()
        .map(|hit| hit.entry.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["hex-keller", "x-hex", "lab-hex ether2"]);
}

#[test]
fn no_text_finds_nothing_and_many_are_cut() {
    let entries = (0..30)
        .map(|n| entry(DirectoryKind::Device, n, &format!("sw{n}"), &[]))
        .collect::<Vec<_>>();
    assert!(hits(&entries, "  ").is_empty());
    assert_eq!(hits(&entries, "sw").len(), SHOWN);
}

#[test]
fn an_address_finds_its_port_before_the_prefixes() {
    let entries = [
        entry(DirectoryKind::Prefix, 1, "192.168.101.0/24", &[]),
        entry(
            DirectoryKind::Port,
            40,
            "lab-hex ether2",
            &["192.168.101.5"],
        ),
    ];
    let names = hits(&entries, "192.168.101")
        .into_iter()
        .map(|hit| hit.entry.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["lab-hex ether2", "192.168.101.0/24"]);
}

#[test]
fn what_has_no_page_yet_opens_in_netbox() {
    assert_eq!(
        target(&entry(DirectoryKind::Prefix, 7, "192.168.30.0/24", &[])),
        Some(Target::Netbox("ipam/prefixes/7/".into()))
    );
    assert_eq!(
        target(&entry(DirectoryKind::Vlan, 7, "lab-kunde-301", &["301"])),
        Some(Target::Route(AppRoute::vlan(
            7u32,
            crate::routes::VlanView::Overview
        )))
    );
}
