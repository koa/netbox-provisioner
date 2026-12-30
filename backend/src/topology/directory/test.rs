//! Scope: Tests of the jump search's directory (`Topology::directory`); nothing else.
use super::DirectoryKind;
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpAddressId, builder::TopologyBuilder,
};
use std::sync::Arc;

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

fn device(builder: &mut TopologyBuilder, name: &str) -> DeviceId {
    let id = builder.devices.next_id();
    builder.devices.insert(
        id,
        Device {
            name: name.into(),
            serial: Some("HFK0A1B2C3".into()),
            ..Device::default()
        },
    );
    id
}

#[test]
fn every_port_address_finds_its_port() {
    let mut builder = TopologyBuilder::default();
    let hex = device(&mut builder, "lab-hex");
    let v4 = address(&mut builder, "192.168.101.5/24");
    let v6 = address(&mut builder, "2a02:16a:fe00::5/64");
    let port = builder.interfaces.next_id();
    builder.interfaces.insert(
        port,
        Interface {
            name: "ether2".into(),
            device: hex,
            ips: [v4, v6].into(),
            mac: Some("4C:5E:0C:19:33:08".into()),
            ..Interface::default()
        },
    );
    let free = builder.interfaces.next_id();
    builder.interfaces.insert(
        free,
        Interface {
            name: "ether3".into(),
            device: hex,
            ..Interface::default()
        },
    );
    let topology = Arc::new(builder.build());
    let directory = topology.directory();
    let ports = directory
        .iter()
        .filter(|entry| entry.kind == DirectoryKind::Port)
        .collect::<Vec<_>>();
    assert_eq!(ports.len(), 1, "a port without address or MAC is no entry");
    assert_eq!(ports[0].name, "lab-hex ether2");
    assert_eq!(ports[0].device, Some(hex.0));
    assert_eq!(
        ports[0].terms,
        ["192.168.101.5", "2a02:16a:fe00::5", "4C:5E:0C:19:33:08"]
    );
    let devices = directory
        .iter()
        .filter(|entry| entry.kind == DirectoryKind::Device)
        .collect::<Vec<_>>();
    assert_eq!(devices[0].terms, ["HFK0A1B2C3"]);
}

#[test]
fn entries_go_by_kind_then_natural_name() {
    let mut builder = TopologyBuilder::default();
    device(&mut builder, "sw10");
    device(&mut builder, "sw9");
    let topology = Arc::new(builder.build());
    let names = topology
        .directory()
        .into_iter()
        .filter(|entry| entry.kind == DirectoryKind::Device)
        .map(|entry| entry.name)
        .collect::<Vec<_>>();
    assert_eq!(names, ["sw9", "sw10"]);
}
