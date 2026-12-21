//! Scope: Tests of L3 hardware offloading on a Prestera switch (`device::ros::l3hw`); nothing
//! else.
use crate::{
    device::ros::{
        BaseDeviceDataTarget, L3HwDataCurrent, L3HwDataTarget,
        l2::KeepNameGenerator,
        l3hw::{chip_routes, cpu_ports, following_renames, switches_last},
    },
    topology::{
        Device, Interface, IpAddressData, IpPrefixData, PhysicalPortId, PrefixFirewall,
        TopologyHolder,
        builder::TopologyBuilder,
        findings::{CpuRoute, FindingKind},
    },
};
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        InterfaceEthernetListedSwitchByName, InterfaceEthernetListedSwitchCfg,
        InterfaceEthernetListedSwitchPortByName, InterfaceEthernetListedSwitchPortCfg,
        InterfaceEthernetSwitchL3HwSettingsCfg, ReferenceType,
    },
    resource::{ResourceMutation, ResourceMutationOperation},
};
use std::collections::{BTreeSet, HashMap};

/// A CRS318 with an uplink at `ether1` (`internet`, `nat`), a guest network at `ether2`, an
/// OSPF link at `ether3` and a plain network at `ether4`.
fn router() -> (TopologyHolder, crate::topology::DeviceId) {
    router_of("CRS318-16P-2S+")
}

/// [`router`] as the board `model` in NetBox.
fn router_of(model: &str) -> (TopologyHolder, crate::topology::DeviceId) {
    let mut builder = TopologyBuilder::default();
    let guest = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        guest,
        IpPrefixData {
            prefix: "10.0.20.0/24".parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool: None,
            scope: None,
            dhcp_lease_time: None,
            bgp_groups: Box::new([]),
            firewall: PrefixFirewall {
                guest: true,
                ..Default::default()
            },
        },
    );
    let core = builder.devices.next_id();
    builder.devices.insert(
        core,
        Device {
            name: "core".into(),
            has_routeros: true,
            device_type: model.into(),
            ..Default::default()
        },
    );
    for (number, ip, uplink, use_ospf) in [
        (1, None, true, false),
        (2, Some("10.0.20.1/24"), false, false),
        (3, Some("10.0.70.0/31"), false, true),
        (4, Some("10.0.40.1/24"), false, false),
    ] {
        let ips = ip
            .map(|ip| {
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
            })
            .into_iter()
            .collect();
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: format!("ether{number}").into(),
                device: core,
                external: Some(PhysicalPortId::Ethernet(number)),
                ips,
                enable_dhcp_client: uplink,
                internet: uplink,
                nat: uplink,
                use_ospf,
                ..Default::default()
            },
        );
    }
    (builder.into(), core)
}

/// The switch as RouterOS has it out of the box: offloading off, every port in the chip.
fn factory() -> L3HwDataCurrent {
    L3HwDataCurrent {
        switch: Box::new([InterfaceEthernetListedSwitchByName {
            name: b"switch1".as_slice().into(),
            data: InterfaceEthernetListedSwitchCfg {
                l_3_hw_offloading: Some(false),
                qos_hw_offloading: Some(false),
            },
        }]),
        switch_port: (1..=4)
            .map(|n| InterfaceEthernetListedSwitchPortByName {
                name: format!("ether{n}").as_str().into(),
                data: InterfaceEthernetListedSwitchPortCfg {
                    l_3_hw_offloading: Some(true),
                },
            })
            // the port towards the CPU, without the setting
            .chain([InterfaceEthernetListedSwitchPortByName {
                name: b"switch1-cpu".as_slice().into(),
                data: InterfaceEthernetListedSwitchPortCfg {
                    l_3_hw_offloading: None,
                },
            }])
            .collect(),
        settings: InterfaceEthernetSwitchL3HwSettingsCfg::default(),
    }
}

/// The switch of `factory` routes in hardware.
fn switch1() -> BTreeSet<AsciiString> {
    BTreeSet::from([AsciiString::from("switch1")])
}

fn changes(mutations: &[ResourceMutation]) -> Vec<String> {
    mutations
        .iter()
        .filter(|m| !m.fields.is_empty())
        .map(|m| {
            let key = match &m.operation {
                ResourceMutationOperation::UpdateByKey(key) => {
                    String::from_utf8_lossy(&key.value).into_owned()
                }
                _ => String::new(),
            };
            let fields = m
                .fields
                .iter()
                .map(|f| {
                    format!(
                        "{}={}",
                        String::from_utf8_lossy(f.key),
                        String::from_utf8_lossy(&f.value)
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            format!("{} {key} {fields}", String::from_utf8_lossy(m.resource)).replace("  ", " ")
        })
        .collect()
}

/// Offloading goes on, IPv6 too; the uplink and the guest network's port go through the CPU,
/// so the firewall sees them; the OSPF link and the plain network stay in the chip. The ports
/// come before the switch: the uplink never routes in the chip, not even for a moment.
#[tokio::test]
async fn the_ports_a_firewall_must_see_go_through_the_cpu() {
    let (topology, core) = router();
    let device = topology.devices_by_id(core).await.unwrap();
    let mut base = BaseDeviceDataTarget::new(b"CRS318-16P-2S+").unwrap();
    let l2 = base.generate_from(&device, KeepNameGenerator).unwrap();
    let cpu = cpu_ports(&device, &l2);
    assert_eq!(
        cpu.iter().map(|p| p.to_string()).collect::<Vec<_>>(),
        ["ether1", "ether2"]
    );
    let current = factory();
    let mut target = L3HwDataTarget::new(b"CRS318-16P-2S+");
    target.generate_from(&current, &switch1(), &cpu, &HashMap::new());
    let mutations = switches_last(
        target
            .generate_mutations(&current)
            .unwrap()
            .into_iter()
            .map(ResourceMutation::into_owned)
            .collect(),
    );
    let mut changed = changes(&mutations);
    assert_eq!(
        changed.pop().as_deref(),
        Some("interface/ethernet/switch switch1 l3-hw-offloading=yes")
    );
    changed.sort();
    assert_eq!(
        changed,
        [
            "interface/ethernet/switch/l3hw-settings ipv6-hw=yes",
            "interface/ethernet/switch/port ether1 l3-hw-offloading=no",
            "interface/ethernet/switch/port ether2 l3-hw-offloading=no",
        ]
    );
}

/// A port the apply renames is set under its new name, after the rename: the port is the
/// interface, RouterOS renames both.
#[test]
fn a_renamed_port_is_set_after_its_rename() {
    let current = factory();
    let (old, new) = (AsciiString::from("ether2"), AsciiString::from("e02-guest"));
    let renames = HashMap::from([(&old, &new)]);
    let cpu = BTreeSet::from([&new]);
    let mut target = L3HwDataTarget::new(b"CRS318-16P-2S+");
    target.generate_from(&current, &switch1(), &cpu, &renames);
    let renamed = following_renames(&current, &renames);
    let mutations = target.generate_mutations(&renamed).unwrap();
    let port = mutations
        .iter()
        .find(|m| {
            m.resource == b"interface/ethernet/switch/port".as_slice() && !m.fields.is_empty()
        })
        .expect("the renamed port is set");
    // the port goes through the CPU only after the rename: offloading stays off this time
    assert!(
        !mutations
            .iter()
            .any(|m| m.resource == b"interface/ethernet/switch".as_slice() && !m.fields.is_empty()),
        "offloading went on with a port of the firewall renamed"
    );
    assert!(matches!(&port.operation,
        ResourceMutationOperation::UpdateByKey(key) if key.value.as_ref() == b"e02-guest"));
    assert!(
        port.ordering
            .finds
            .iter()
            .any(|(kind, name)| *kind == ReferenceType::Interface && name.as_ref() == b"e02-guest"),
        "finds the interface by its new name: {:?}",
        port.ordering.finds
    );
}

/// A CRS354's second switch, the `Atheros-8227` of its management port, keeps offloading off:
/// RouterOS refuses it there (klr-sw-1); only the Prestera's goes on. The chip types as
/// klr-sw-1 reports them.
#[test]
fn a_switch_whose_chip_doesnt_route_keeps_its_offloading() {
    assert!(chip_routes("Marvell-98DX3257"));
    assert!(chip_routes("Marvell-98DX226S"));
    assert!(!chip_routes("Atheros-8227"));
    assert!(!chip_routes("Marvell-98PX1012"));
    let mut current = factory();
    current.switch = [("switch1", true), ("switch2", false)]
        .into_iter()
        .map(|(name, on)| InterfaceEthernetListedSwitchByName {
            name: name.into(),
            data: InterfaceEthernetListedSwitchCfg {
                l_3_hw_offloading: Some(on),
                qos_hw_offloading: Some(false),
            },
        })
        .collect();
    let mut target = L3HwDataTarget::new(b"CRS354-48G-4S+2Q+");
    target.generate_from(&current, &switch1(), &BTreeSet::new(), &HashMap::new());
    let mutations = target.generate_mutations(&current).unwrap();
    assert!(
        !changes(&mutations)
            .iter()
            .any(|change| change.starts_with("interface/ethernet/switch ")),
        "{:?}",
        changes(&mutations)
    );
}

/// The findings name the interfaces a CRS318 routes by the CPU, and why; a hEX routes everything
/// by its CPU anyway and gets none.
#[tokio::test]
async fn the_findings_name_what_the_cpu_routes() {
    let routed = |model| async move {
        let (topology, _) = router_of(model);
        let topology = topology.current().await.unwrap();
        topology
            .findings()
            .iter()
            .filter_map(|finding| match &finding.kind {
                FindingKind::RoutedByCpu(f) => Some((f.interface.name.to_string(), f.reason)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        routed("CRS318-16P-2S+").await,
        [
            ("ether1".to_string(), CpuRoute::Uplink),
            ("ether2".to_string(), CpuRoute::InternalFirewall),
        ]
    );
    assert!(routed("RB750Gr3").await.is_empty());
}
