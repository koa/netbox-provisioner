//! Scope: Tests of the UI's objects from NetBox (`topology::objects`); nothing else.
use super::ConnectionKind;
use crate::topology::{
    Cable, CablePort, Device, DeviceId, Interface, InterfaceId, IpAddressData, VlanData,
    VlanGroupData, VxlanData, WlanAuth, WlanData, WlanGroupData, WlanOpenSettings,
    builder::TopologyBuilder,
};
use std::sync::Arc;

fn device(builder: &mut TopologyBuilder, name: &str) -> DeviceId {
    let id = builder.devices.next_id();
    builder.devices.insert(
        id,
        Device {
            name: name.into(),
            has_routeros: true,
            ..Device::default()
        },
    );
    id
}

fn port(builder: &mut TopologyBuilder, device: DeviceId, name: &str) -> InterfaceId {
    let id = builder.interfaces.next_id();
    builder.interfaces.insert(
        id,
        Interface {
            name: name.into(),
            device,
            ..Interface::default()
        },
    );
    id
}

#[test]
fn a_vlan_knows_its_ports_networks_gateways_and_wlans() {
    let mut builder = TopologyBuilder::default();
    let router = device(&mut builder, "router");
    let switch = device(&mut builder, "switch");
    let group = builder.vlan_groups.next_id();
    let vlan = builder.vlans.next_id();
    let vxlan = builder.vxlans.next_id();
    let wlan_group = builder.wlan_groups.next_id();
    let wlan = builder.wlans.next_id();
    builder.vxlans.insert(
        vxlan,
        VxlanData {
            name: "vx".into(),
            vni: 10300,
            vlans: [vlan].into(),
        },
    );
    builder.vlan_groups.insert(
        group,
        VlanGroupData {
            name: "kunden".into(),
            vlans: [vlan].into(),
        },
    );
    builder.vlans.insert(
        vlan,
        VlanData {
            name: "kunde-301".into(),
            vlan_id: 301,
            group,
            terminations: Box::default(),
            vxlan: Some(vxlan),
            wlans: [wlan].into(),
        },
    );
    builder.wlan_groups.insert(
        wlan_group,
        WlanGroupData {
            name: "haus".into(),
            mgmt_vlan: None,
            controller: router,
            aps: [switch].into(),
            wlans: [wlan].into(),
        },
    );
    builder.wlans.insert(
        wlan,
        WlanData {
            ssid: "Haus".into(),
            enabled: true,
            vlan: Some(vlan),
            wlan_auth: WlanAuth::Open(WlanOpenSettings { use_owe: false }),
            wlan_group,
        },
    );
    let gateway = port(&mut builder, router, "vlan301");
    let address = builder.ip_addresses.next_id();
    builder.ip_addresses.insert(
        address,
        IpAddressData {
            ip: "192.168.30.1/24".parse().unwrap(),
            interface: Some(gateway),
            prefix: None,
        },
    );
    builder.interfaces.get_mut(&gateway).unwrap().vlan = Some(vlan);
    builder.interfaces.get_mut(&gateway).unwrap().ips = [address].into();
    let access = port(&mut builder, switch, "ether2");
    builder.interfaces.get_mut(&access).unwrap().vlan = Some(vlan);
    let trunk = port(&mut builder, switch, "ether10");
    builder.interfaces.get_mut(&trunk).unwrap().tagged_vlans = [vlan].into();
    let topology = Arc::new(builder.build());

    let groups = topology.vlan_group_objects();
    assert_eq!(groups.len(), 1);
    let object = &groups[0].vlans[0];
    assert_eq!(object.vid, 301);
    assert_eq!(object.vni, Some(10300));
    assert_eq!(object.prefixes, ["192.168.30.0/24"]);
    assert_eq!(object.gateways.len(), 1);
    assert_eq!(object.gateways[0].name.as_ref(), "router");
    let ports = object
        .ports
        .iter()
        .map(|p| {
            (
                format!("{} {}", p.interface.device.name, p.interface.name),
                p.tagged,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ports,
        [
            ("router vlan301".to_string(), false),
            ("switch ether2".to_string(), false),
            ("switch ether10".to_string(), true),
        ]
    );
    assert_eq!(object.wlans[0].name, "Haus");

    let wlan_groups = topology.wlan_group_objects();
    assert_eq!(
        wlan_groups[0].controller.as_ref().unwrap().name.as_ref(),
        "router"
    );
    assert_eq!(wlan_groups[0].aps[0].name.as_ref(), "switch");
    let vlan = wlan_groups[0].wlans[0].vlan.as_ref().unwrap();
    assert_eq!((vlan.vid, vlan.name.as_ref()), (301, "kunde-301"));
}

#[test]
fn a_cable_is_one_connection_from_either_end() {
    let mut builder = TopologyBuilder::default();
    let a = device(&mut builder, "a");
    let b = device(&mut builder, "b");
    let pa = port(&mut builder, a, "ether1");
    let pb = port(&mut builder, b, "ether2");
    let cable = builder.cables.next_id();
    builder.cables.insert(
        cable,
        Cable {
            port_a: [CablePort::Interface(pa)].into(),
            port_b: [CablePort::Interface(pb)].into(),
            kind: Some("cat6".into()),
        },
    );
    builder.interfaces.get_mut(&pa).unwrap().cable = Some(cable);
    builder.interfaces.get_mut(&pb).unwrap().cable = Some(cable);
    let topology = Arc::new(builder.build());
    let connections = topology.connection_objects();
    assert_eq!(connections.len(), 1);
    let connection = &connections[0];
    assert_eq!(connection.kind, ConnectionKind::Cable);
    assert_eq!(connection.id, cable.0);
    assert_eq!(connection.a.device.name.as_ref(), "a");
    assert_eq!(connection.b.as_ref().unwrap().device.name.as_ref(), "b");
    assert_eq!(connection.cable_type.as_deref(), Some("cat6"));
    let port = topology.port_object(pb).expect("port");
    assert_eq!(port.interface.name.as_ref(), "ether2");
    let far = port.connection.expect("its cable");
    assert_eq!(far.id, cable.0);
}
