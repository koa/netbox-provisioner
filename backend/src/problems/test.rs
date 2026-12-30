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
