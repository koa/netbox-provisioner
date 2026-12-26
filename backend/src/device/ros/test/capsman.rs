//! Scope: Tests of the legacy CAPsMAN and its CAPs; nothing else.
//!
//! A Wireless LAN Group with a CAP of the legacy CAPsMAN (a radio `wlan1` in NetBox) next to
//! the controller, which has the WLAN's VLAN (VXLAN of its group) with an address.
use crate::{
    device::ros::{
        BaseDeviceDataTarget, CapsManDeviceDataTarget, WirelessDeviceDataCurrent,
        WirelessDeviceDataTarget,
        hw_facts::RadioPackage,
        l2::{EndpointNameGenerator, KeepNameGenerator, KeptNames, L2Port, L2Setup, NameGenerator},
        needed_radio_package,
    },
    topology::{
        Device, Interface, IpAddressData, PhysicalPortId, TopologyHolder, VlanData, VlanGroupData,
        VxlanData, WlanAuth, WlanData, WlanGroupData, WlanWpaSettings,
        access::device::DeviceAccess, builder::TopologyBuilder,
    },
};
use ipnet::IpNet;
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        CapsAuthenticationTypes, CapsManProvisioningNameFormat, InterfaceBridgeCfg,
        InterfaceBridgePortEdge, InterfaceBridgeProtocolMode, InterfaceWirelessByDefaultName,
        WirelessVlanMode,
    },
    value::HasNone,
};
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr},
};

/// `(controller, legacy CAP, wifi CAP)`
async fn wlan_group() -> (DeviceAccess, DeviceAccess, DeviceAccess) {
    wlan_group_with(1).await
}

/// The same with `radios` radios at the legacy CAP (`wlan1` …).
async fn wlan_group_with(radios: u16) -> (DeviceAccess, DeviceAccess, DeviceAccess) {
    wlan_group_built(radios, false).await
}

/// The group of [`wlan_group_with`]; with `controller_port` the controller also has `ether2`
/// in the WLAN's VLAN, as klr-sw-1 its LAN ports.
async fn wlan_group_built(
    radios: u16,
    controller_port: bool,
) -> (DeviceAccess, DeviceAccess, DeviceAccess) {
    let mut builder = TopologyBuilder::default();
    let controller = builder.devices.next_id();
    let legacy_cap = builder.devices.next_id();
    let wifi_cap = builder.devices.next_id();
    let wlan_group = builder.wlan_groups.next_id();
    let wlan = builder.wlans.next_id();
    let vxlan = builder.vxlans.next_id();
    let vlan_group = builder.vlan_groups.next_id();
    let vlan = builder.vlans.next_id();
    let address = |builder: &mut TopologyBuilder, ip: [u8; 4], len| {
        let id = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            id,
            IpAddressData {
                ip: IpNet::new(IpAddr::V4(Ipv4Addr::from(ip)), len).unwrap(),
                interface: None,
                prefix: None,
            },
        );
        id
    };
    let loopbacks = [
        address(&mut builder, [192, 168, 100, 1], 32),
        address(&mut builder, [192, 168, 100, 7], 32),
        address(&mut builder, [192, 168, 100, 6], 32),
    ];
    // a switch without RouterOS with the WLAN's VLAN at a port: no VTEP
    let switch = builder.devices.next_id();
    let switch_ip = address(&mut builder, [192, 168, 100, 5], 32);
    let gateway = address(&mut builder, [192, 168, 104, 1], 24);

    builder.vlans.insert(
        vlan,
        VlanData {
            name: "lab-wlan".into(),
            vlan_id: 104,
            group: vlan_group,
            terminations: Box::new([]),
            vxlan: Some(vxlan),
            wlans: Box::new([wlan]),
        },
    );
    builder.vlan_groups.insert(
        vlan_group,
        VlanGroupData {
            name: "group".into(),
            vlans: Box::new([vlan]),
        },
    );
    builder.vxlans.insert(
        vxlan,
        VxlanData {
            name: "lab-wlan".into(),
            vni: 1,
            vlans: Box::new([vlan]),
        },
    );
    builder.wlans.insert(
        wlan,
        WlanData {
            enabled: true,
            ssid: "lab wlan".into(),
            vlan: Some(vlan),
            wlan_auth: WlanAuth::Wpa(WlanWpaSettings::new("lab-wlan-preshared-key")),
            wlan_group,
        },
    );
    builder.wlan_groups.insert(
        wlan_group,
        WlanGroupData {
            name: "lab-wlan".into(),
            mgmt_vlan: None,
            controller,
            aps: Box::new([legacy_cap, wifi_cap]),
            wlans: Box::new([wlan]),
        },
    );
    let mut interface = |device, name: &str, external, vlan, ips: Box<[_]>| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                external,
                vlan,
                ips,
                ..Default::default()
            },
        );
    };
    interface(controller, "wlan", None, Some(vlan), Box::new([gateway]));
    if controller_port {
        interface(
            controller,
            "ether2",
            Some(PhysicalPortId::Ethernet(2)),
            Some(vlan),
            Box::new([]),
        );
    }
    interface(
        switch,
        "ether2",
        Some(PhysicalPortId::Ethernet(2)),
        Some(vlan),
        Box::new([]),
    );
    builder.devices.insert(
        switch,
        Device {
            name: "lab-keller-switch".into(),
            primary_ip_v4: Some(switch_ip),
            ..Default::default()
        },
    );
    interface(
        legacy_cap,
        "ether1",
        Some(PhysicalPortId::Ethernet(1)),
        None,
        Box::new([]),
    );
    for radio in 1..=radios {
        interface(
            legacy_cap,
            &format!("wlan{radio}"),
            Some(PhysicalPortId::Wlan(radio)),
            None,
            Box::new([]),
        );
    }
    interface(
        wifi_cap,
        "ether1",
        Some(PhysicalPortId::Ethernet(1)),
        None,
        Box::new([]),
    );
    interface(
        wifi_cap,
        "wifi1",
        Some(PhysicalPortId::Wifi(1)),
        None,
        Box::new([]),
    );
    for (device, name, loopback) in [
        (controller, "lab-core", loopbacks[0]),
        (legacy_cap, "lab-ap1", loopbacks[1]),
        (wifi_cap, "lab-wap", loopbacks[2]),
    ] {
        builder.devices.insert(
            device,
            Device {
                name: name.into(),
                primary_ip_v4: Some(loopback),
                loopback_ip: Some(loopback),
                wlan_controller_of: (device == controller).then_some(wlan_group),
                wlan_ap_of: (device != controller).then_some(wlan_group),
                country: Some("ch".into()),
                has_routeros: true,
                ..Default::default()
            },
        );
    }
    let topology: TopologyHolder = builder.into();
    (
        topology.devices_by_id(controller).await.unwrap(),
        topology.devices_by_id(legacy_cap).await.unwrap(),
        topology.devices_by_id(wifi_cap).await.unwrap(),
    )
}

/// The legacy CAP forwards its clients itself: like the CAP of `/interface/wifi`, it has the
/// WLAN's VLAN in its bridge and is a VTEP of the VXLAN carrying it to the controller.
#[tokio::test]
async fn legacy_cap_has_the_wlan_vlan() {
    let (controller, legacy_cap, wifi_cap) = wlan_group().await;
    assert!(legacy_cap.legacy_cap_of().is_some() && legacy_cap.wifi_cap_of().is_none());
    assert!(wifi_cap.wifi_cap_of().is_some());

    let setup = L2Setup::new(&legacy_cap, KeepNameGenerator).unwrap();
    assert_eq!(
        setup.tagged_bridges.len(),
        1,
        "a bridge for the WLAN's VLAN"
    );
    assert_eq!(
        setup.tagged_bridges[0].name,
        AsciiString::from("bridge-caps")
    );

    let controller_setup = L2Setup::new(&controller, KeepNameGenerator).unwrap();
    let vteps = controller_setup
        .tagged_bridges
        .iter()
        .flat_map(|bridge| bridge.ports.values())
        .flat_map(|entry| &entry.ports)
        .find_map(|port| match port {
            L2Port::VxLan { vxlan, .. } => Some(vxlan.vteps()),
            _ => None,
        })
        .expect("the controller has the WLAN's VXLAN");
    assert_eq!(
        &*vteps,
        [
            IpAddr::V4(Ipv4Addr::new(192, 168, 100, 1)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 100, 6)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 100, 7)),
        ]
    );
}

/// The legacy CAP's radios join the controller's CAPsMAN at its loopback, their clients the
/// CAP's bridge.
#[tokio::test]
async fn legacy_cap_joins_the_controller() {
    let (_, legacy_cap, _) = wlan_group().await;
    assert_eq!(
        needed_radio_package(&legacy_cap, b"SXT G-5HPacD"),
        Some(RadioPackage::Wireless)
    );
    let setup = L2Setup::new(&legacy_cap, KeepNameGenerator).unwrap();
    let mut target = WirelessDeviceDataTarget::new(b"SXT G-5HPacD");
    let current = WirelessDeviceDataCurrent {
        wireless_cap: Default::default(),
        wireless: Box::default(),
    };
    target
        .generate_from(&legacy_cap, &setup, Some(&current))
        .unwrap();
    let cap = &target.wireless_cap;
    assert!(cap.enabled);
    assert_eq!(
        cap.caps_man_addresses,
        [IpAddr::V4(Ipv4Addr::new(192, 168, 100, 1))].into()
    );
    assert_eq!(cap.interfaces, [AsciiString::from("wlan1")].into());
    assert_eq!(cap.bridge, HasNone::Value("bridge-caps".into()));
}

/// The controller runs the legacy CAPsMAN (and needs `wireless` for it); the CAPs forward
/// the WLAN's clients themselves, tagged with its VLAN.
#[tokio::test]
async fn controller_runs_the_legacy_capsman() {
    let (controller, _, _) = wlan_group().await;
    assert_eq!(
        needed_radio_package(&controller, b"CCR2004-1G-12S+2XS"),
        Some(RadioPackage::Wireless)
    );
    let mut target = CapsManDeviceDataTarget::new(b"CCR2004-1G-12S+2XS");
    target.generate_from(&controller).unwrap();

    assert!(target.manager.enabled);
    let name = AsciiString::from("lab_wlan");
    let configuration = &target.configuration[&name].0;
    assert_eq!(configuration.ssid, Some("lab wlan".into()));
    assert_eq!(configuration.security, Some(name.clone()));
    assert_eq!(configuration.datapath, Some(name.clone()));
    let security = &target.security[&name].0;
    assert_eq!(
        security.authentication_types,
        [CapsAuthenticationTypes::Wpa2Psk].into()
    );
    assert_eq!(security.passphrase, Some("lab-wlan-preshared-key".into()));
    let datapath = &target.datapath[&name].0;
    assert_eq!(datapath.bridge, None);
    assert_eq!(datapath.vlan_mode, Some(WirelessVlanMode::UseTag));
    assert_eq!(datapath.vlan_id, Some(104));
    assert_eq!(datapath.local_forwarding, Some(true));
    let provisioning = target.provisioning.values().next().unwrap();
    assert_eq!(provisioning.master_configuration, name);
    assert_eq!(
        provisioning.name_format,
        CapsManProvisioningNameFormat::PrefixIdentity
    );
    assert_eq!(provisioning.name_prefix, "cap".into());
}

/// ap-klr-solar: CAPsMAN manages the radio, still named `wlan1`; RouterOS refuses to rename
/// it ("interface managed by CAPsMAN"), so it keeps its name and settings everywhere (CAP,
/// bridge), and NetBox's name is a warning.
#[tokio::test]
async fn managed_legacy_radio_keeps_its_name() {
    let (_, legacy_cap, _) = wlan_group().await;
    let wlan1 = AsciiString::from("wlan1");
    let mut target = WirelessDeviceDataTarget::new(b"SXT G-5HPacD");
    let mut data = target.wireless[&Some(wlan1.clone())].clone();
    data.name = wlan1.clone();
    data.mtu = Some(1500);
    let mut current = WirelessDeviceDataCurrent {
        wireless_cap: Default::default(),
        wireless: Box::new([InterfaceWirelessByDefaultName {
            default_name: Some(wlan1.clone()),
            data: data.clone(),
        }]),
    };
    current.wireless_cap.enabled = true;
    current.wireless_cap.interfaces = [wlan1.clone()].into();

    let kept = current.managed_radios();
    assert_eq!(kept, HashMap::from([(wlan1.clone(), wlan1.clone())]));
    let mut names = EndpointNameGenerator;
    let interface = legacy_cap
        .interfaces()
        .iter()
        .find(|i| i.external_port() == Some(PhysicalPortId::Wlan(1)))
        .unwrap()
        .clone();
    let netbox_name: Box<str> = names.generate_interface_name(&interface).into();
    assert_ne!(&*netbox_name, "wlan1");
    let setup = L2Setup::new(&legacy_cap, KeptNames { inner: names, kept }).unwrap();
    if let Some(placement) = setup.placement_of_port(PhysicalPortId::Wlan(1)) {
        assert_eq!(placement.name, &wlan1);
    }
    target
        .generate_from(&legacy_cap, &setup, Some(&current))
        .unwrap();
    target.keep_managed_radios(&current, &HashSet::from([wlan1.clone()]));

    assert_eq!(target.wireless[&Some(wlan1.clone())], data);
    assert_eq!(target.wireless_cap.interfaces, [wlan1.clone()].into());
}

/// ap-buero-1og: a CAP's `bridge-caps` reaches other bridges only through the WLAN group's
/// VXLAN, a segment shared with all of them, where STP blocked its port; it runs no STP.
/// ap-klr-solar: switching an RSTP bridge off emptied the STP settings, which RouterOS rejects.
#[tokio::test]
async fn caps_bridge_runs_no_stp() {
    let (_, legacy_cap, wifi_cap) = wlan_group().await;
    for (device, model) in [
        (&legacy_cap, b"SXT G-5HPacD".as_slice()),
        (&wifi_cap, b"C52iG-5HaxD2HaxD"),
    ] {
        let mut target = BaseDeviceDataTarget::new(model).unwrap();
        target.generate_from(device, KeepNameGenerator).unwrap();
        let bridge = &target.bridge[&AsciiString::from("bridge-caps")].0;
        assert_eq!(
            bridge.protocol_mode,
            InterfaceBridgeProtocolMode::None,
            "{}",
            device.name()
        );
        // RouterOS keeps the STP settings hidden and can't clear them (`forward-delay=""` is
        // invalid), so they stay at its defaults rather than being emptied
        let defaults = InterfaceBridgeCfg::default();
        assert_eq!(bridge.priority, defaults.priority);
        assert_eq!(bridge.forward_delay, defaults.forward_delay);
        assert_eq!(bridge.max_message_age, defaults.max_message_age);
        assert_eq!(bridge.forward_reserved_addresses, Some(false));
    }
}

/// klr-sw-1 (CRS354, 7.24.8): with the root bridge behind the WLAN's VXLAN, the controller
/// flooded nothing from its CPU into it, so phones in the WLAN got no router advertisement. A
/// bridge with STP (the VXLAN and a port) keeps it off the VXLAN, an edge port, which sends no
/// BPDU and ignores those coming in. A bridge whose only uplink is the VXLAN runs no STP.
#[tokio::test]
async fn stp_stays_off_the_vxlan() {
    for controller_port in [true, false] {
        let (controller, _, _) = wlan_group_built(1, controller_port).await;
        let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
        target
            .generate_from(&controller, KeepNameGenerator)
            .unwrap();
        let vxlan = target
            .vxlan
            .keys()
            .next()
            .expect("the WLAN's VXLAN")
            .clone();
        let ((bridge, _), port) = target
            .bridge_port
            .iter()
            .find(|((_, interface), _)| *interface == vxlan)
            .expect("the VXLAN in a bridge");
        let (protocol_mode, edge) = match controller_port {
            true => (
                InterfaceBridgeProtocolMode::Mstp,
                InterfaceBridgePortEdge::Yes,
            ),
            false => (
                InterfaceBridgeProtocolMode::None,
                InterfaceBridgePortEdge::Auto,
            ),
        };
        assert_eq!(target.bridge[bridge].0.protocol_mode, protocol_mode);
        assert_eq!(port.edge, edge, "with a port: {controller_port}");
    }
}

/// bachmann-keller-ap (the first wAP ac, 7.x): its radios are named after each other's default
/// name, `wlan1` is `wlan2` and the other way round, and the CAP lists both. They stay in the
/// CAP under their names (the plan once dropped `wlan1`: a name was taken for the other radio's
/// default name and replaced).
#[tokio::test]
async fn swapped_radio_names_stay_in_the_cap() {
    let (_, legacy_cap, _) = wlan_group_with(2).await;
    let radio = |default_name: &str, name: &str| {
        let mut data = mikrotik_model::hwconfig::generate_wlan(1600)(1).data;
        data.name = name.into();
        InterfaceWirelessByDefaultName {
            default_name: Some(default_name.into()),
            data,
        }
    };
    let mut current = WirelessDeviceDataCurrent {
        wireless_cap: Default::default(),
        // in the order the device lists them
        wireless: Box::new([radio("wlan2", "wlan1"), radio("wlan1", "wlan2")]),
    };
    current.wireless_cap.enabled = true;
    current.wireless_cap.interfaces = ["wlan2".into(), "wlan1".into()].into();
    let kept = current.managed_radios();
    let managed = kept.keys().cloned().collect::<HashSet<_>>();
    let setup = L2Setup::new(
        &legacy_cap,
        KeptNames {
            inner: EndpointNameGenerator,
            kept,
        },
    )
    .unwrap();
    let mut target = WirelessDeviceDataTarget::new(b"RBwAPG-5HacT2HnD");
    target
        .generate_from(&legacy_cap, &setup, Some(&current))
        .unwrap();
    target.keep_managed_radios(&current, &managed);
    assert_eq!(
        target.wireless_cap.interfaces,
        [AsciiString::from("wlan1"), "wlan2".into()].into()
    );
    assert_eq!(target.wireless[&Some("wlan1".into())].name, "wlan2".into());
}
