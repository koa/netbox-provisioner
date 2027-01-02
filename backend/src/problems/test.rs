//! Scope: Tests of the problems list (`problems::collect`); nothing else.
use super::*;
use crate::{
    last_state::{Reading, after},
    network_state::condition::ConditionKind,
    topology::{Device, IpAddressData, IpAddressId, builder::TopologyBuilder},
};

fn address(builder: &mut TopologyBuilder, ip: &str) -> IpAddressId {
    let id = builder.ip_addresses.next_id();
    builder.ip_addresses.insert(
        id,
        IpAddressData {
            ip: ip.parse().unwrap(),
            interface: None,
            prefix: None,
        },
    );
    id
}

/// `core` with its loopback, `bare` RouterOS without any address (NetBox's findings: no
/// loopback, no primary IPv4).
fn net() -> (Arc<Topology>, DeviceId, DeviceId) {
    let mut builder = TopologyBuilder::default();
    let primary = Some(address(&mut builder, "172.16.1.1/32"));
    let core = builder.devices.next_id();
    builder.devices.insert(
        core,
        Device {
            name: "core".into(),
            has_routeros: true,
            primary_ip_v4: primary,
            loopback_ip: primary,
            ..Device::default()
        },
    );
    let bare = builder.devices.next_id();
    builder.devices.insert(
        bare,
        Device {
            name: "bare".into(),
            has_routeros: true,
            ..Device::default()
        },
    );
    (Arc::new(builder.build()), core, bare)
}

fn devices(topology: &Arc<Topology>, ids: &[DeviceId]) -> Vec<DeviceAccess> {
    ids.iter()
        .map(|id| topology.get_device_by_id(id).unwrap())
        .collect()
}

fn condition_finding(
    topology: &Arc<Topology>,
    id: DeviceId,
    kind: ConditionKind,
) -> ConditionFinding {
    ConditionFinding {
        kind,
        device: device_ref(&topology.get_device_by_id(&id).unwrap()),
        link: None,
        port: None,
        poe: None,
        uptime: None,
        uplink: None,
        client: None,
    }
}

#[test]
fn a_device_has_netbox_findings_on_its_ports() {
    let (topology, core, bare) = net();
    let list = collect(
        &topology,
        Scope::Device(bare),
        &devices(&topology, &[bare]),
        &ConditionSnapshot::default(),
        &BTreeMap::new(),
        100,
    );
    assert!(!list.is_empty());
    for problem in &list {
        assert!(matches!(problem.what, ProblemWhat::Finding(_)));
        assert_eq!(problem.view, ProblemView::DevicePorts);
        assert_eq!(problem.devices[0].name.as_ref(), "bare");
        assert_eq!(problem.age, None);
    }
    let of_core = collect(
        &topology,
        Scope::Device(core),
        &devices(&topology, &[core]),
        &ConditionSnapshot::default(),
        &BTreeMap::new(),
        100,
    );
    assert!(
        of_core
            .iter()
            .all(|p| p.devices.iter().any(|d| d.name.as_ref() == "core")),
        "{of_core:?}"
    );
}

#[test]
fn a_device_not_reached_is_an_error_with_its_ages() {
    let (topology, core, _) = net();
    let reached = after(None, Reading::Reached(None), 40);
    let lost = after(Some(&reached), Reading::NotReached, 90);
    let last = BTreeMap::from([(core, lost)]);
    let list = collect(
        &topology,
        Scope::Device(core),
        &devices(&topology, &[core]),
        &ConditionSnapshot::default(),
        &last,
        100,
    );
    let not_reached = list
        .iter()
        .find(|p| matches!(p.what, ProblemWhat::NotReached(_)))
        .expect("not reached");
    assert_eq!(not_reached.severity, Severity::Error);
    assert_eq!(not_reached.view, ProblemView::DeviceOverview);
    assert_eq!(
        not_reached.age.map(Duration::from),
        Some(Duration::from_secs(10))
    );
    let ProblemWhat::NotReached(what) = &not_reached.what else {
        unreachable!()
    };
    assert_eq!(
        what.reached_age.map(Duration::from),
        Some(Duration::from_secs(60))
    );
}

#[test]
fn the_last_condition_read_counts_without_its_unreachable() {
    let (topology, core, _) = net();
    let mut snapshot = ConditionSnapshot::default();
    snapshot.read(
        &[core],
        &[
            condition_finding(&topology, core, ConditionKind::Unreachable),
            condition_finding(&topology, core, ConditionKind::Rebooted),
        ],
        70,
    );
    let list = collect(
        &topology,
        Scope::Device(core),
        &devices(&topology, &[core]),
        &snapshot,
        &BTreeMap::new(),
        100,
    );
    let kinds = list
        .iter()
        .filter_map(|p| match &p.what {
            ProblemWhat::Condition(finding) => Some(finding.kind),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(kinds, [ConditionKind::Rebooted]);
    let rebooted = list
        .iter()
        .find(|p| matches!(p.what, ProblemWhat::Condition(_)))
        .unwrap();
    assert_eq!(rebooted.severity, Severity::Hint);
    assert_eq!(
        rebooted.age.map(Duration::from),
        Some(Duration::from_secs(30))
    );
}

#[test]
fn a_new_condition_read_replaces_a_devices_findings() {
    let (topology, core, _) = net();
    let mut snapshot = ConditionSnapshot::default();
    snapshot.read(
        &[core],
        &[condition_finding(&topology, core, ConditionKind::Rebooted)],
        70,
    );
    snapshot.read(&[core], &[], 80);
    assert_eq!(snapshot.devices[&core], (80, Vec::new()));
}

#[test]
fn the_worst_comes_first() {
    let (topology, core, bare) = net();
    let mut snapshot = ConditionSnapshot::default();
    snapshot.read(
        &[core],
        &[condition_finding(&topology, core, ConditionKind::Rebooted)],
        70,
    );
    let list = collect(
        &topology,
        Scope::Network,
        &devices(&topology, &[core, bare]),
        &snapshot,
        &BTreeMap::new(),
        100,
    );
    let severities = list.iter().map(|p| p.severity).collect::<Vec<_>>();
    let mut sorted = severities.clone();
    sorted.sort();
    assert_eq!(severities, sorted);
    assert!(severities.len() >= 2);
}

#[test]
fn a_location_holds_its_devices_and_those_in_the_ones_in_it() {
    use crate::topology::{LocationData, LocationId, SiteId};
    let mut builder = TopologyBuilder::default();
    let site = Some(SiteId(1));
    builder.locations.insert(
        LocationId(10),
        LocationData {
            path: ["Haus".into()].into(),
            site,
        },
    );
    builder.locations.insert(
        LocationId(11),
        LocationData {
            path: ["Haus".into(), "Keller".into()].into(),
            site,
        },
    );
    builder.locations.insert(
        LocationId(20),
        LocationData {
            path: ["Stall".into()].into(),
            site,
        },
    );
    let mut place = |name: &str, location: u32| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                site,
                location_id: Some(LocationId(location)),
                ..Device::default()
            },
        );
        id
    };
    let haus = place("haus", 10);
    let keller = place("keller", 11);
    let stall = place("stall", 20);
    let topology = Arc::new(builder.build());
    let device = |id| topology.get_device_by_id(&id).unwrap();
    assert!(super::in_location(&topology, &device(haus), LocationId(10)));
    assert!(super::in_location(
        &topology,
        &device(keller),
        LocationId(10)
    ));
    assert!(!super::in_location(
        &topology,
        &device(stall),
        LocationId(10)
    ));
    assert!(!super::in_location(
        &topology,
        &device(haus),
        LocationId(11)
    ));
}

/// A hint of NetBox's findings is no problem (it stays in the site's view of NetBox's findings),
/// and a problem says where its device is: its site, then its location's path.
#[test]
fn hints_stay_out_and_a_problem_names_its_place() {
    use crate::topology::{Cable, CablePort, Interface, PhysicalPortId, PortType, SiteId};
    use std::str::FromStr;
    let mut builder = TopologyBuilder::default();
    builder.sites.insert(
        SiteId(1),
        crate::topology::SiteData {
            name: "Lab".into(),
            devices: Box::new([]),
            auto_rollout: false,
            asn: None,
            regions: Box::new([]),
            groups: Box::new([]),
            position: None,
        },
    );
    let router = |builder: &mut TopologyBuilder, name: &str| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                has_routeros: true,
                site: Some(SiteId(1)),
                location: ["Keller".into(), "Rack".into()].into(),
                ..Device::default()
            },
        );
        let port = builder.interfaces.next_id();
        builder.interfaces.insert(
            port,
            Interface {
                name: "ether1".into(),
                device: id,
                external: PhysicalPortId::from_str("ether1").ok(),
                port_type: Some(PortType::Ethernet),
                ..Interface::default()
            },
        );
        (id, port)
    };
    let (a, a_port) = router(&mut builder, "a");
    let (b, b_port) = router(&mut builder, "b");
    // no labels: each end is a hint (`LabelNotFarEnd`)
    let cable = builder.cables.next_id();
    builder.cables.insert(
        cable,
        Cable {
            port_a: Box::new([CablePort::Interface(a_port)]),
            port_b: Box::new([CablePort::Interface(b_port)]),
            kind: None,
        },
    );
    let topology = Arc::new(builder.build());
    assert!(
        topology
            .findings()
            .iter()
            .any(|f| f.severity == Severity::Hint)
    );
    let list = collect(
        &topology,
        Scope::Network,
        &devices(&topology, &[a, b]),
        &ConditionSnapshot::default(),
        &BTreeMap::new(),
        100,
    );
    assert!(!list.is_empty());
    assert!(
        list.iter().all(|p| p.severity != Severity::Hint),
        "{list:?}"
    );
    assert!(
        list.iter()
            .filter(|p| !p.devices.is_empty())
            .all(|p| p.place == ["Lab", "Keller", "Rack"]),
        "{list:?}"
    );
}
