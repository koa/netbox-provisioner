//! Scope: Tests of `topology::findings`; nothing else.
use super::*;
use crate::{
    topology::test::example_topology,
    topology::{
        Cable, CablePort, Device, Interface, InterfaceId, IpAddressData, IpPrefixData, IpPrefixId,
        PhysicalPortId, RegionId, SiteData, SiteGroupId, VlanId, builder::TopologyBuilder,
    },
};
use std::{collections::BTreeMap, str::FromStr};

/// Two routers, each with `lo` (its primary IPv4) and `ether1`, cabled to each other with
/// `ospf` and a /30; a `loopback` and a `transfer` pool with room.
struct Net {
    builder: TopologyBuilder,
    r1: DeviceId,
    r2: DeviceId,
    e1: InterfaceId,
    e2: InterfaceId,
}

impl Net {
    fn new() -> Self {
        let mut builder = TopologyBuilder::default();
        let r1 = router(&mut builder, "r1", "172.16.1.1/32");
        let r2 = router(&mut builder, "r2", "172.16.1.2/32");
        let e1 = port(&mut builder, r1, "ether1", "172.17.1.1/30");
        let e2 = port(&mut builder, r2, "ether1", "172.17.1.2/30");
        // as „Verbindung“ labels them
        builder.interfaces.get_mut(&e1).unwrap().label = "r2".into();
        builder.interfaces.get_mut(&e2).unwrap().label = "r1".into();
        let cable = builder.cables.next_id();
        builder.cables.insert(
            cable,
            Cable {
                port_a: Box::new([CablePort::Interface(e1)]),
                port_b: Box::new([CablePort::Interface(e2)]),
                kind: None,
            },
        );
        pool(&mut builder, "172.16.1.0/24", PrefixPool::Loopback);
        pool(&mut builder, "2001:db8::/120", PrefixPool::Loopback);
        pool(&mut builder, "172.17.1.0/24", PrefixPool::Transfer);
        // a management root, which r2 reaches over the link
        builder.management_proxy = Some("r1".into());
        Net {
            builder,
            r1,
            r2,
            e1,
            e2,
        }
    }
    fn interface(&mut self, id: InterfaceId) -> &mut Interface {
        self.builder.interfaces.get_mut(&id).unwrap()
    }
    fn findings(self) -> Vec<Finding> {
        self.builder.build().findings().to_vec()
    }
}

fn router(builder: &mut TopologyBuilder, name: &str, loopback: &str) -> DeviceId {
    let id = builder.devices.next_id();
    builder.devices.insert(
        id,
        Device {
            name: name.into(),
            has_routeros: true,
            // a board the provisioner knows the ports of
            device_type: "RB750Gr3".into(),
            // its site's, for its radios
            country: Some("ch".into()),
            ..Device::default()
        },
    );
    let address = address(builder, loopback);
    let lo = builder.interfaces.next_id();
    builder.interfaces.insert(
        lo,
        Interface {
            name: "lo".into(),
            device: id,
            external: Some(PhysicalPortId::Loopback),
            port_type: Some(PortType::Loopback),
            ips: Box::new([address]),
            ..Interface::default()
        },
    );
    let device = builder.devices.get_mut(&id).unwrap();
    device.primary_ip_v4 = Some(address);
    device.loopback_ip = Some(address);
    id
}

fn port(builder: &mut TopologyBuilder, device: DeviceId, name: &str, ip: &str) -> InterfaceId {
    let address = address(builder, ip);
    let id = builder.interfaces.next_id();
    builder.interfaces.insert(
        id,
        Interface {
            name: name.into(),
            device,
            external: PhysicalPortId::from_str(name).ok(),
            port_type: Some(PortType::Ethernet),
            ips: Box::new([address]),
            use_ospf: true,
            ..Interface::default()
        },
    );
    id
}

fn address(builder: &mut TopologyBuilder, ip: &str) -> crate::topology::IpAddressId {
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

fn pool(builder: &mut TopologyBuilder, prefix: &str, pool: PrefixPool) -> IpPrefixId {
    let id = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        id,
        IpPrefixData {
            prefix: prefix.parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool: Some(pool),
            scope: None,
            dhcp_lease_time: None,
            bgp_groups: Box::new([]),
            firewall: Default::default(),
        },
    );
    id
}

#[test]
fn a_well_modeled_link_has_no_findings() {
    assert_eq!(Net::new().findings(), vec![]);
}

#[test]
fn mtu_and_ospf_differing_on_a_cable_are_errors() {
    let mut net = Net::new();
    net.interface(net.e2).mtu = Some(2000);
    net.interface(net.e2).use_ospf = false;
    let (e1, e2) = (net.e1, net.e2);
    // r2 has no `ospf` left at all, so no way to the root either
    let (unannounced, findings): (Vec<_>, Vec<_>) = net.findings().into_iter().partition(|f| {
        matches!(
            f.kind,
            FindingKind::LoopbackWithoutOspf(_) | FindingKind::NoWayToRoot(_)
        )
    });
    assert_eq!(unannounced.len(), 2, "{unannounced:#?}");
    assert_eq!(findings.len(), 2, "{findings:#?}");
    for finding in &findings {
        assert_eq!(finding.severity, Severity::Error);
        assert_eq!(finding.devices.len(), 2);
    }
    assert!(matches!(&findings[0].kind, FindingKind::MtuMismatch(m)
        if m.mtu == 1500 && m.far_mtu == 2000 && m.interface.id == e1.0));
    assert!(matches!(&findings[1].kind, FindingKind::OspfOnOneEnd(o)
        if o.interface.id == e1.0 && o.far_end.id == e2.0));
}

#[test]
fn a_cable_between_different_networks_is_an_error() {
    let mut net = Net::new();
    let e2 = net.e2;
    let other = address(&mut net.builder, "172.17.1.5/30");
    net.interface(e2).ips = Box::new([other]);
    // a root of its own: it no longer reaches r1's
    let r2 = net.r2;
    net.builder
        .devices
        .get_mut(&r2)
        .unwrap()
        .propagate_default_route = true;
    let findings = net.findings();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert!(matches!(findings[0].kind, FindingKind::NoCommonSubnet(_)));
}

#[test]
fn a_link_without_ospf_is_a_hint() {
    let mut net = Net::new();
    let (e1, e2) = (net.e1, net.e2);
    net.interface(e1).use_ospf = false;
    net.interface(e2).use_ospf = false;
    // r2 loses its way to the root r1
    let (unannounced, findings): (Vec<_>, Vec<_>) = net.findings().into_iter().partition(|f| {
        matches!(
            f.kind,
            FindingKind::LoopbackWithoutOspf(_) | FindingKind::NoWayToRoot(_)
        )
    });
    assert_eq!(unannounced.len(), 3, "{unannounced:#?}");
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Hint);
    assert!(matches!(
        findings[0].kind,
        FindingKind::AddressWithoutOspf(_)
    ));
}

#[test]
fn a_link_to_a_device_without_routeros_is_not_checked() {
    let mut net = Net::new();
    net.builder.devices.get_mut(&net.r2).unwrap().has_routeros = false;
    let e2 = net.e2;
    net.interface(e2).use_ospf = false;
    net.interface(e2).mtu = Some(2000);
    assert_eq!(net.findings(), vec![]);
}

/// A device whose end has neither address nor `ospf`: with a loopback but no `ospf` nothing
/// announces it (schopf-burri), and it has no way to a root. A pure L2 radio bridge doesn't
/// run RouterOS.
#[test]
fn a_loopback_without_ospf_is_an_error() {
    let mut net = Net::new();
    let (r2, e2) = (net.r2, net.e2);
    net.interface(e2).use_ospf = false;
    net.interface(e2).ips = Box::new([]);
    let (no_way, findings): (Vec<_>, Vec<_>) = net
        .findings()
        .into_iter()
        .partition(|f| matches!(f.kind, FindingKind::NoWayToRoot(_)));
    assert_eq!(no_way.len(), 1, "{no_way:#?}");
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(&*findings[0].devices, [r2]);
    assert!(
        matches!(&findings[0].kind, FindingKind::LoopbackWithoutOspf(l)
        if &*l.address.address == "172.16.1.2/32")
    );
    // without a loopback, nothing to announce
    net = Net::new();
    net.interface(e2).use_ospf = false;
    net.interface(e2).ips = Box::new([]);
    net.builder.devices.get_mut(&r2).unwrap().primary_ip_v4 = None;
    net.builder
        .interfaces
        .retain(|_, i| !(i.device == r2 && &*i.name == "lo"));
    let findings = net.findings();
    assert!(
        findings
            .iter()
            .all(|f| !matches!(f.kind, FindingKind::LoopbackWithoutOspf(_))),
        "{findings:#?}"
    );
}

#[test]
fn primary_ipv4_and_loopback() {
    let mut net = Net::new();
    let (r1, r2, e2) = (net.r1, net.r2, net.e2);
    net.builder.devices.get_mut(&r1).unwrap().primary_ip_v4 = None;
    let on_port = net.interface(e2).ips[0];
    net.builder.devices.get_mut(&r2).unwrap().primary_ip_v4 = Some(on_port);
    net.builder
        .interfaces
        .retain(|_, i| !(i.device == r2 && &*i.name == "lo"));
    let kinds = net
        .findings()
        .into_iter()
        .map(|f| (f.severity, f.kind))
        .collect::<Vec<_>>();
    assert_eq!(kinds.len(), 3, "{kinds:#?}");
    assert!(
        matches!(&kinds[0], (Severity::Error, FindingKind::NoPrimaryIpv4(n)) if &*n.device.name == "r1")
    );
    assert!(
        matches!(&kinds[1], (Severity::Error, FindingKind::NoLoopback(n)) if &*n.device.name == "r2")
    );
    assert!(
        matches!(&kinds[2], (Severity::Warning, FindingKind::PrimaryIpv4NotOnLoopback(p))
        if p.interface.as_ref().is_some_and(|i| &*i.name == "ether1"))
    );
}

/// `TopologyBuilder` makes a prefix for every address, so the test takes it away after and
/// collects the findings again.
#[test]
fn an_address_without_its_prefix_is_an_error_where_dhcp_needs_it() {
    let mut net = Net::new();
    let e1 = net.e1;
    net.interface(e1).enable_dhcp_server = true;
    let mut topology = net.builder.build();
    let address = topology.interfaces[&e1].ips[0];
    topology.ip_addresses.get_mut(&address).unwrap().prefix = None;
    let findings = topology.with_findings().findings().to_vec();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert!(
        matches!(&findings[0].kind, FindingKind::AddressWithoutPrefix(a)
        if a.dhcp && &*a.address.address == "172.17.1.1/30")
    );
}

/// The cabled /30 has both hosts taken; the generator makes no DHCP server there. A port with
/// one host of its /30 left gets one, so no finding.
#[test]
fn dhcp_without_a_free_address_is_an_error() {
    let mut net = Net::new();
    let (r1, e1) = (net.r1, net.e1);
    net.interface(e1).enable_dhcp_server = true;
    let customer = port(&mut net.builder, r1, "ether2", "10.200.1.9/30");
    net.interface(customer).enable_dhcp_server = true;
    net.interface(customer).use_ospf = false;
    let findings = net.findings();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert!(matches!(&findings[0].kind, FindingKind::DhcpPoolEmpty(d)
        if &*d.address.address == "172.17.1.1/30"
            && d.prefix.as_ref().is_some_and(|p| &*p.prefix == "172.17.1.0/30")));
}

/// A router port to a radio bridge without RouterOS has the `/31` to the router at the other
/// end next to the network the bridges take their leases from: the port's one DHCP server
/// serves that one, the `/31` needs none.
#[test]
fn a_network_without_room_next_to_a_served_one_is_no_finding() {
    let mut net = Net::new();
    let r1 = net.r1;
    let port = port(&mut net.builder, r1, "ether8", "10.200.1.0/31");
    let served = address(&mut net.builder, "10.200.1.9/29");
    let interface = net.interface(port);
    interface.ips = [interface.ips[0], served].into();
    interface.enable_dhcp_server = true;
    let findings = net.findings();
    assert!(
        !findings
            .iter()
            .any(|f| matches!(&f.kind, FindingKind::DhcpPoolEmpty(_))),
        "{findings:#?}"
    );
}

/// A /30 whose one client address is a static lease (a device without RouterOS, with its MAC)
/// has no free address, but the generator serves it with a `static-only` server: no finding.
/// Without the MAC there is no lease, and no server.
#[test]
fn a_network_of_static_leases_only_is_no_finding() {
    fn pool_empty(mac: Option<&str>) -> bool {
        let mut net = Net::new();
        let r1 = net.r1;
        let customer = port(&mut net.builder, r1, "ether2", "10.200.1.5/30");
        net.interface(customer).enable_dhcp_server = true;
        net.interface(customer).use_ospf = false;
        let client = net.builder.devices.next_id();
        net.builder.devices.insert(
            client,
            Device {
                name: "kunde".into(),
                ..Device::default()
            },
        );
        let eth0 = port(&mut net.builder, client, "eth0", "10.200.1.6/30");
        net.interface(eth0).use_ospf = false;
        net.interface(eth0).mac = mac.map(Box::from);
        net.findings().iter().any(|f| {
            matches!(&f.kind, FindingKind::DhcpPoolEmpty(d) if &*d.address.address == "10.200.1.5/30")
        })
    }
    assert!(!pool_empty(Some("AA:BB:CC:DD:EE:06")));
    assert!(pool_empty(None));
}

/// A /32 with the tag `dhcp` (router-stall-burri's loopback) has no address for a client
/// and no prefix of its own: the generator makes no DHCP server there.
#[test]
fn dhcp_on_a_host_address_is_an_error() {
    let mut net = Net::new();
    let r1 = net.r1;
    let lo = port(&mut net.builder, r1, "lo", "172.16.1.60/32");
    net.interface(lo).enable_dhcp_server = true;
    net.interface(lo).use_ospf = false;
    let mut topology = net.builder.build();
    let address = topology.interfaces[&lo].ips[0];
    topology.ip_addresses.get_mut(&address).unwrap().prefix = None;
    let findings = topology.with_findings().findings().to_vec();
    assert!(
        findings
            .iter()
            .any(|f| matches!(&f.kind, FindingKind::DhcpPoolEmpty(d)
            if &*d.address.address == "172.16.1.60/32" && d.prefix.is_none())),
        "{findings:#?}"
    );
}

/// Of two WLANs, the one without VLAN is an error at the controller and the AP.
#[test]
fn a_wlan_without_vlan_is_an_error() {
    use crate::topology::{
        VlanData, VlanGroupData, WlanAuth, WlanData, WlanGroupData, WlanOpenSettings,
    };
    let mut net = Net::new();
    let builder = &mut net.builder;
    let (group, vlan_group) = (builder.wlan_groups.next_id(), builder.vlan_groups.next_id());
    let vlan = builder.vlans.next_id();
    let (with, without) = (builder.wlans.next_id(), builder.wlans.next_id());
    builder.vlan_groups.insert(
        vlan_group,
        VlanGroupData {
            name: "group".into(),
            vlans: Box::new([vlan]),
        },
    );
    builder.vlans.insert(
        vlan,
        VlanData {
            name: "kunde".into(),
            vlan_id: 10,
            group: vlan_group,
            terminations: Box::new([]),
            vxlan: None,
            wlans: Box::new([with]),
        },
    );
    for (id, ssid, vlan) in [(with, "kunde", Some(vlan)), (without, "walter", None)] {
        builder.wlans.insert(
            id,
            WlanData {
                enabled: true,
                ssid: ssid.into(),
                vlan,
                wlan_auth: WlanAuth::Open(WlanOpenSettings { use_owe: false }),
                wlan_group: group,
            },
        );
    }
    builder.wlan_groups.insert(
        group,
        WlanGroupData {
            name: "Spitzwies".into(),
            mgmt_vlan: None,
            controller: net.r1,
            aps: Box::new([net.r2]),
            wlans: Box::new([with, without]),
        },
    );
    let (r1, r2) = (net.r1, net.r2);
    // the VLAN of the other WLAN has no gateway: a finding of its own
    let findings = net
        .findings()
        .into_iter()
        .filter(|f| !matches!(f.kind, FindingKind::VlanWithoutGateway(_)))
        .collect::<Vec<_>>();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(&*findings[0].devices, [r1, r2]);
    assert!(matches!(&findings[0].kind, FindingKind::WlanWithoutVlan(w)
        if &*w.ssid == "walter" && &*w.group.name == "Spitzwies"));
}

/// A WLAN group without controller is an error at its APs, none without APs.
#[test]
fn a_wlan_group_without_controller_is_an_error_at_its_aps() {
    let mut net = Net::new();
    let builder = &mut net.builder;
    let (group, unused) = (
        crate::topology::WlanGroupId(7),
        crate::topology::WlanGroupId(8),
    );
    builder
        .wlan_groups_without_controller
        .insert(group, "Spitzwies".into());
    builder
        .wlan_groups_without_controller
        .insert(unused, "leer".into());
    builder.devices.get_mut(&net.r2).unwrap().wlan_ap_of = Some(group);
    let r2 = net.r2;
    let findings = net.findings();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(&*findings[0].devices, [r2]);
    assert!(
        matches!(&findings[0].kind, FindingKind::WlanGroupWithoutController(w)
        if w.group.id == 7 && &*w.group.name == "Spitzwies")
    );
}

/// An AP needs the country of its site: none (no region) or one the generator doesn't know is
/// an error, a known one none.
#[test]
fn an_ap_without_a_known_country_is_an_error() {
    for (country, found) in [(None, true), (Some("europe"), true), (Some("ch"), false)] {
        let mut net = Net::new();
        let r2 = net.builder.devices.get_mut(&net.r2).unwrap();
        r2.wlan_ap_of = Some(crate::topology::WlanGroupId(7));
        r2.country = country.map(Into::into);
        let r2 = net.r2;
        let findings = net
            .findings()
            .into_iter()
            .filter(|f| matches!(f.kind, FindingKind::NoCountry(_)))
            .collect::<Vec<_>>();
        assert_eq!(
            findings.len(),
            usize::from(found),
            "{country:?}: {findings:#?}"
        );
        if let Some(finding) = findings.first() {
            assert_eq!(finding.severity, Severity::Error);
            assert_eq!(&*finding.devices, [r2]);
            assert!(matches!(&finding.kind, FindingKind::NoCountry(f)
                if f.region.as_deref() == country));
        }
    }
}

/// Of the two ends of a wireless link, the one without RF role is reported.
#[test]
fn a_link_end_without_rf_role_is_a_warning() {
    use crate::topology::{Radio, RadioRole};
    let mut net = Net::new();
    for (device, radio) in [
        (net.r1, None),
        (
            net.r2,
            Some(Radio {
                role: RadioRole::Station,
                frequency: None,
                channel_width: None,
                tx_power: None,
                link: None,
            }),
        ),
    ] {
        let id = net.builder.interfaces.next_id();
        net.builder.interfaces.insert(
            id,
            Interface {
                name: "wlan60-1".into(),
                device,
                external: Some(PhysicalPortId::W60g(1)),
                port_type: Some(PortType::Wireless),
                radio,
                wireless_link: Some(crate::topology::WirelessLinkEnd {
                    id: 1,
                    peer: None,
                    link: crate::topology::RadioLink {
                        ssid: "link".into(),
                        encrypted: false,
                        psk: None,
                        country: None,
                        frequency_mode: None,
                    },
                }),
                ..Interface::default()
            },
        );
    }
    let r1 = net.r1;
    // the link has no peer: incomplete, a finding of its own
    let findings = net
        .findings()
        .into_iter()
        .filter(|f| !matches!(f.kind, FindingKind::RadioPathIncomplete(_)))
        .collect::<Vec<_>>();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(&*findings[0].devices, [r1]);
    assert!(matches!(&findings[0].kind, FindingKind::RadioWithoutRole(r)
        if &*r.interface.name == "wlan60-1"));
}

/// `nat` without `internet` is a warning at the uplink; with both none (Z2).
#[test]
fn nat_without_internet_is_a_warning() {
    let uplink = |internet| {
        let mut net = Net::new();
        let uplink = port(&mut net.builder, net.r1, "ether5", "100.64.0.2/30");
        net.interface(uplink).nat = true;
        net.interface(uplink).internet = internet;
        (net.r1, net.findings())
    };
    let (r1, findings) = uplink(false);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(&*findings[0].devices, [r1]);
    assert!(
        matches!(&findings[0].kind, FindingKind::NatWithoutInternet(f)
        if &*f.interface.name == "ether5")
    );
    assert_eq!(uplink(true).1, vec![]);
}

/// Without a management root on its way the watchdog watches nothing: a warning, also at a
/// device without `ospf` (every RouterOS device has it), unless `watchdog_target` says what
/// it watches; one that can't be read is an error.
#[test]
fn a_device_without_a_way_to_a_root_is_a_warning() {
    fn findings(change: impl Fn(&mut Net)) -> Vec<Finding> {
        let mut net = Net::new();
        net.builder.management_proxy = None;
        change(&mut net);
        net.findings()
    }
    let none = findings(|_| {});
    assert_eq!(none.len(), 2, "{none:#?}");
    assert!(
        none.iter()
            .all(|finding| finding.severity == Severity::Warning
                && matches!(&finding.kind, FindingKind::NoWayToRoot(_)))
    );
    // a root, and the device its parent reaches
    let rooted = findings(|net| {
        net.builder
            .devices
            .get_mut(&net.r2)
            .unwrap()
            .propagate_default_route = true;
    });
    assert_eq!(rooted, vec![]);
    // r1 without `ospf` loses its way to the root r2
    let no_ospf = findings(|net| {
        net.builder
            .devices
            .get_mut(&net.r2)
            .unwrap()
            .propagate_default_route = true;
        net.builder.interfaces.get_mut(&net.e1).unwrap().use_ospf = false;
    });
    assert!(
        no_ospf
            .iter()
            .any(|finding| finding.severity == Severity::Warning
                && matches!(&finding.kind, FindingKind::NoWayToRoot(f) if &*f.device.name == "r1")),
        "{no_ospf:#?}"
    );
    let set = |net: &mut Net, target: Option<&str>| {
        for id in [net.r1, net.r2] {
            net.builder.devices.get_mut(&id).unwrap().watchdog_target =
                WatchdogTarget::parse(target);
        }
    };
    assert_eq!(findings(|net| set(net, Some("none"))), vec![]);
    assert_eq!(findings(|net| set(net, Some("172.16.1.9"))), vec![]);
    let invalid = findings(|net| set(net, Some("off")));
    assert_eq!(invalid.len(), 2, "{invalid:#?}");
    assert!(invalid.iter().all(|finding| finding.severity == Severity::Error
        && matches!(&finding.kind, FindingKind::WatchdogTargetInvalid(f) if &*f.value == "off")));
}

/// A radio of `device` with a wireless link whose other end NetBox doesn't have.
fn lone_radio(net: &mut Net, device: DeviceId) {
    let radio = net.builder.interfaces.next_id();
    net.builder.interfaces.insert(
        radio,
        Interface {
            name: "wlan60-1".into(),
            device,
            external: Some(PhysicalPortId::W60g(1)),
            port_type: Some(PortType::Wireless),
            wireless_link: Some(crate::topology::WirelessLinkEnd {
                id: 1,
                peer: None,
                link: crate::topology::RadioLink {
                    ssid: "link".into(),
                    encrypted: false,
                    psk: None,
                    country: None,
                    frequency_mode: None,
                },
            }),
            ..Interface::default()
        },
    );
}

/// Each radio of a link without peer lacks the link and the cable to its router.
#[test]
fn a_radio_without_peer_and_router_is_incomplete() {
    let mut net = Net::new();
    let r2 = net.r2;
    lone_radio(&mut net, r2);
    let r2 = net.r2;
    let incomplete = net
        .findings()
        .into_iter()
        .filter(|f| matches!(f.kind, FindingKind::RadioPathIncomplete(_)))
        .collect::<Vec<_>>();
    assert_eq!(incomplete.len(), 1, "{incomplete:#?}");
    assert_eq!(incomplete[0].severity, Severity::Warning);
    assert_eq!(&*incomplete[0].devices, [r2]);
    assert!(
        matches!(&incomplete[0].kind, FindingKind::RadioPathIncomplete(r)
        if *r.missing == [RadioPathPart::RouterCable, RadioPathPart::WirelessLink])
    );
}

/// A radio bridge device is reached at its loopback only: without one an error.
#[test]
fn a_bridge_device_without_loopback_is_an_error() {
    let mut net = Net::new();
    let lo = net
        .builder
        .interfaces
        .iter()
        .find(|(_, i)| i.device == net.r2 && &*i.name == "lo")
        .map(|(id, _)| *id)
        .unwrap();
    net.interface(lo).name = "loopback".into();
    let r2 = net.r2;
    lone_radio(&mut net, r2);
    let no_loopback = net
        .findings()
        .into_iter()
        .filter(|f| matches!(f.kind, FindingKind::NoLoopback(_)))
        .collect::<Vec<_>>();
    assert_eq!(no_loopback.len(), 1, "{no_loopback:#?}");
    assert_eq!(no_loopback[0].severity, Severity::Error);
}

/// A label names the device at the far end, without case and punctuation; none is a hint.
#[test]
fn a_label_not_naming_the_far_end_is_a_hint() {
    let mut net = Net::new();
    let (e1, e2) = (net.e1, net.e2);
    net.interface(e1).label = "R2 core".into();
    net.interface(e2).label = "".into();
    let findings = net.findings();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Hint);
    assert!(matches!(&findings[0].kind, FindingKind::LabelNotFarEnd(l)
        if l.interface.id == e2.0 && l.label.is_none() && &*l.far_end.device.name == "r1"));
}

/// A VLAN `vid` in a group of its own, with a VNI (`vxlan`) or without.
fn new_vlan(net: &mut Net, vid: u16, vxlan: bool) -> VlanId {
    use crate::topology::{VlanData, VlanGroupData, VxlanData};
    let builder = &mut net.builder;
    let (id, group) = (builder.vlans.next_id(), builder.vlan_groups.next_id());
    builder.vlan_groups.insert(
        group,
        VlanGroupData {
            name: "group".into(),
            vlans: Box::new([id]),
        },
    );
    let vxlan = vxlan.then(|| {
        let vxlan = builder.vxlans.next_id();
        builder.vxlans.insert(
            vxlan,
            VxlanData {
                name: format!("vlan{vid}").into(),
                vni: vid.into(),
                vlans: Box::new([id]),
            },
        );
        vxlan
    });
    builder.vlans.insert(
        id,
        VlanData {
            name: format!("vlan{vid}").into(),
            vlan_id: vid,
            group,
            terminations: Box::new([]),
            vxlan,
            wlans: Box::new([]),
        },
    );
    id
}

/// A customer port `ether2` on `device` with `vlan` untagged and `ip`, if any.
fn customer_port(net: &mut Net, device: DeviceId, vlan: VlanId, ip: Option<&str>) -> InterfaceId {
    let id = port(
        &mut net.builder,
        device,
        "ether2",
        ip.unwrap_or("10.9.9.9/24"),
    );
    let interface = net.interface(id);
    interface.use_ospf = false;
    interface.vlan = Some(vlan);
    if ip.is_none() {
        interface.ips = Box::new([]);
    }
    id
}

/// Joined by a VNI, two devices with an address in the VLAN are two gateways in one network.
#[test]
fn two_gateways_in_a_vxlan_are_an_error() {
    let mut net = Net::new();
    let vlan = new_vlan(&mut net, 10, true);
    let (r1, r2) = (net.r1, net.r2);
    customer_port(&mut net, r1, vlan, Some("10.0.10.1/24"));
    customer_port(&mut net, r2, vlan, Some("10.0.10.2/24"));
    let findings = net
        .findings()
        .into_iter()
        .filter(|f| !matches!(f.kind, FindingKind::AddressWithoutPrefix(_)))
        .collect::<Vec<_>>();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(&*findings[0].devices, [r1, r2]);
    assert!(
        matches!(&findings[0].kind, FindingKind::VlanWithSeveralGateways(f)
        if f.vlan.vid == 10 && f.interfaces.len() == 2)
    );
}

/// Without a VNI a VLAN on two devices without a cable carrying it is two networks: one gateway
/// each is right, a device without one has none.
#[test]
fn without_a_vni_each_device_is_its_own_network() {
    let mut net = Net::new();
    let vlan = new_vlan(&mut net, 10, false);
    let (r1, r2) = (net.r1, net.r2);
    customer_port(&mut net, r1, vlan, Some("10.0.10.1/24"));
    customer_port(&mut net, r2, vlan, Some("10.0.11.1/24"));
    let gateways = |findings: Vec<Finding>| {
        findings
            .into_iter()
            .filter(|f| {
                matches!(
                    f.kind,
                    FindingKind::VlanWithSeveralGateways(_) | FindingKind::VlanWithoutGateway(_)
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(gateways(net.findings()), vec![]);

    let mut net = Net::new();
    let vlan = new_vlan(&mut net, 10, false);
    let r2 = net.r2;
    customer_port(&mut net, r2, vlan, None);
    let findings = gateways(net.findings());
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(&*findings[0].devices, [r2]);
}

/// Tagged VLANs on an Ethernet port, its own or its bridge's, are a warning.
#[test]
fn tagged_vlans_on_a_port_are_a_warning() {
    let mut net = Net::new();
    let vlan = new_vlan(&mut net, 20, true);
    let e1 = net.e1;
    net.interface(e1).tagged_vlans = Box::new([vlan]);
    let findings = net
        .findings()
        .into_iter()
        .filter(|f| matches!(f.kind, FindingKind::TaggedVlanOnPort(_)))
        .collect::<Vec<_>>();
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert!(matches!(&findings[0].kind, FindingKind::TaggedVlanOnPort(f)
        if f.interface.id == e1.0 && f.vlans.iter().map(|v| v.vid).eq([20])));
}

#[test]
fn port_like_names_and_vlans_without_group() {
    let mut net = Net::new();
    let r1 = net.r1;
    let id = net.builder.interfaces.next_id();
    net.builder.interfaces.insert(
        id,
        Interface {
            name: "ether3-alt".into(),
            device: r1,
            port_type: Some(PortType::Ethernet),
            ..Interface::default()
        },
    );
    let mut topology = net.builder.build();
    topology.interfaces.get_mut(&id).unwrap().vlan = Some(VlanId(99));
    let findings = topology.with_findings().findings().to_vec();
    assert_eq!(findings.len(), 2, "{findings:#?}");
    assert!(matches!(findings[0].kind, FindingKind::PortLikeName(_)));
    assert!(matches!(
        findings[1].kind,
        FindingKind::VlanWithoutGroup(VlanWithoutGroup { vlan: 99, .. })
    ));
}

#[test]
fn missing_and_full_pools() {
    let mut builder = TopologyBuilder::default();
    pool(&mut builder, "172.16.1.0/29", PrefixPool::Loopback);
    for ip in 0..8 {
        address(&mut builder, &format!("172.16.1.{ip}/32"));
    }
    pool(&mut builder, "172.17.1.0/28", PrefixPool::Transfer);
    for net in ["172.17.1.0/30", "172.17.1.4/30", "172.17.1.8/29"] {
        let id = builder.ip_prefixes.next_id();
        builder.ip_prefixes.insert(
            id,
            IpPrefixData {
                prefix: net.parse().unwrap(),
                addresses: Box::new([]),
                children: Box::new([]),
                parent: None,
                ranges: Box::new([]),
                pool: None,
                scope: None,
                dhcp_lease_time: None,
                bgp_groups: Box::new([]),
                firewall: Default::default(),
            },
        );
    }
    let findings = builder.build().findings().to_vec();
    let kinds = findings.into_iter().map(|f| f.kind).collect::<Vec<_>>();
    assert_eq!(
        kinds,
        vec![
            FindingKind::PoolNearlyFull(PoolNearlyFull {
                pool: PrefixPool::Loopback,
                version: IpVersion::V4,
                scope: None,
                free: 0.into(),
                size: 8.into(),
            }),
            FindingKind::PoolMissing(PoolMissing {
                pool: PrefixPool::Loopback,
                version: IpVersion::V6,
            }),
            FindingKind::PoolNearlyFull(PoolNearlyFull {
                pool: PrefixPool::Transfer,
                version: IpVersion::V4,
                scope: None,
                free: 0.into(),
                size: 16.into(),
            }),
        ]
    );
}

/// Counts what the stored production response has, by kind and severity, into
/// `target/netbox-example/findings.txt` for review.
#[test]
fn findings_of_netbox_example() {
    let topology = example_topology();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut lines = Vec::new();
    for finding in topology.findings() {
        let kind = format!("{:?}", finding.kind);
        let name = kind.split('(').next().unwrap_or_default().to_string();
        *counts
            .entry(format!("{:?} {name}", finding.severity))
            .or_default() += 1;
        lines.push(format!("{:?} {kind}", finding.severity));
    }
    let summary = counts
        .iter()
        .map(|(kind, count)| format!("{count:4} {kind}"))
        .collect::<Vec<_>>()
        .join("\n");
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/netbox-example");
    std::fs::create_dir_all(&out_dir).expect("output directory");
    std::fs::write(
        out_dir.join("findings.txt"),
        format!("{summary}\n\n{}\n", lines.join("\n")),
    )
    .expect("write findings");
    println!("{summary}");
    assert!(!counts.is_empty());
}

/// The preview of a helper names the finding kinds (`i18n::helper::finding_kind`): every kind
/// the schema has has words there.
#[test]
fn every_finding_kind_has_a_short_name() {
    let sdl = crate::graphql::create_schema(TopologyBuilder::default().into()).sdl();
    let union = sdl
        .lines()
        .find_map(|line| line.strip_prefix("union FindingKind = "))
        .expect("the union in the schema");
    let untranslated = union
        .split(" | ")
        .filter(|kind| i18n::helper::finding_kind(kind.to_string()) == *kind)
        .collect::<Vec<_>>();
    assert!(untranslated.is_empty(), "no short name: {untranslated:?}");
}

/// A client in a DHCP server's network with a MAC assigned but none primary gets no static
/// lease: an error at the router and the client. Made primary, or without any MAC (a fixed
/// address set on the client itself), no finding.
#[test]
fn a_lease_client_without_a_primary_mac_is_an_error() {
    fn findings(mac: Option<&str>, macs: &[&str]) -> Vec<Finding> {
        let mut net = Net::new();
        let r1 = net.r1;
        let customer = port(&mut net.builder, r1, "ether2", "10.200.1.1/24");
        net.interface(customer).enable_dhcp_server = true;
        net.interface(customer).use_ospf = false;
        let client = net.builder.devices.next_id();
        net.builder.devices.insert(
            client,
            Device {
                name: "pc".into(),
                ..Device::default()
            },
        );
        let eth0 = port(&mut net.builder, client, "eth0", "10.200.1.10/24");
        let interface = net.interface(eth0);
        interface.use_ospf = false;
        interface.mac = mac.map(Into::into);
        interface.macs = macs.iter().copied().map(Into::into).collect();
        net.findings()
    }
    let found = findings(None, &["02:00:00:00:00:01"]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].severity, Severity::Error);
    assert_eq!(found[0].devices.len(), 2);
    assert!(matches!(&found[0].kind, FindingKind::LeaseMacNotPrimary(f)
        if &*f.address.address == "10.200.1.10/24"
            && &*f.interface.name == "eth0"
            && &*f.server.name == "ether2"
            && f.macs.len() == 1));
    let primary = findings(Some("02:00:00:00:00:01"), &["02:00:00:00:00:01"]);
    assert_eq!(primary, vec![]);
    assert_eq!(findings(None, &[]), vec![]);
}

/// The findings of a WireGuard tunnel from r1 (`hub1`, `vpn_hub`) to r2 (`hub2`) with NetBox's
/// `roles` and the ends' addresses (`reachable`: a DDNS name), or to outside NetBox where r2's
/// role is none; only those about the tunnel.
fn tunnel_findings(
    hub1: Option<u32>,
    hub2: Option<u32>,
    roles: (&str, Option<&str>),
    reachable: (bool, bool),
) -> Vec<Finding> {
    use crate::topology::{TunnelData, TunnelEnd};
    let mut net = Net::new();
    net.builder.devices.get_mut(&net.r1).unwrap().vpn_hub = hub1;
    net.builder.devices.get_mut(&net.r2).unwrap().vpn_hub = hub2;
    let mut wg = |device, name: &str| {
        let id = net.builder.interfaces.next_id();
        net.builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ..Interface::default()
            },
        );
        id
    };
    let at1 = wg(net.r1, "wg-r2");
    let at2 = wg(net.r2, "wg-r1");
    let end = |interface, role: &str, reachable: bool| TunnelEnd {
        interface: Some(interface),
        role: role.into(),
        endpoint: reachable.then(|| "router.example.net".into()),
        ..TunnelEnd::default()
    };
    let mut ends = vec![end(at1, roles.0, reachable.0)];
    if let Some(role) = roles.1 {
        ends.push(end(at2, role, reachable.1));
    }
    let id = net.builder.tunnels.next_id();
    net.builder.tunnels.insert(
        id,
        TunnelData {
            name: "r1 – r2".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            ends: ends.into(),
            ..TunnelData::default()
        },
    );
    net.findings()
        .into_iter()
        .filter(|f| {
            matches!(
                f.kind,
                FindingKind::TunnelEndUnreachable(_) | FindingKind::HubRoleContradicts(_)
            )
        })
        .collect()
}

/// The end the other connects to needs an address: the hub's, of both where neither connects
/// out, ours where the other end is outside NetBox and we wait.
#[test]
fn an_end_others_connect_to_without_address_is_an_error() {
    let unreachable = |found: Vec<Finding>| {
        found
            .iter()
            .map(|f| match &f.kind {
                FindingKind::TunnelEndUnreachable(f) => {
                    assert_eq!(&*f.tunnel.name, "r1 – r2");
                    f.interface.device.name.to_string()
                }
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let found = tunnel_findings(Some(10), None, ("hub", Some("spoke")), (false, false));
    assert_eq!(found[0].severity, Severity::Error);
    assert_eq!(unreachable(found), ["r1"]);
    let hub_reachable = tunnel_findings(Some(10), None, ("hub", Some("spoke")), (true, false));
    assert_eq!(hub_reachable, vec![]);
    let peers = tunnel_findings(None, None, ("peer", Some("peer")), (false, true));
    assert_eq!(unreachable(peers), ["r1"]);
    let outside = tunnel_findings(Some(10), None, ("hub", None), (false, false));
    assert_eq!(unreachable(outside), ["r1"]);
    let connects_out = tunnel_findings(None, None, ("spoke", None), (false, false));
    assert_eq!(connects_out, vec![]);
}

/// `hub` at the weaker device or one without `vpn_hub`, `spoke` at the stronger: a warning, the
/// provisioner follows `vpn_hub`.
#[test]
fn a_role_against_vpn_hub_is_a_warning() {
    let contradicting = |hub1, hub2, roles| {
        tunnel_findings(hub1, hub2, roles, (true, true))
            .iter()
            .map(|f| match &f.kind {
                FindingKind::HubRoleContradicts(c) => {
                    assert_eq!(f.severity, Severity::Warning);
                    (c.interface.device.name.to_string(), c.role.to_string())
                }
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let r = |name: &str, role: &str| (name.to_string(), role.to_string());
    assert_eq!(contradicting(Some(10), None, ("hub", Some("spoke"))), []);
    assert_eq!(
        contradicting(Some(10), Some(20), ("hub", Some("spoke"))),
        [r("r1", "hub"), r("r2", "spoke")]
    );
    assert_eq!(
        contradicting(None, None, ("hub", Some("spoke"))),
        [r("r1", "hub")]
    );
    assert_eq!(
        contradicting(Some(10), Some(10), ("hub", Some("spoke"))),
        []
    );
    assert_eq!(contradicting(None, None, ("hub", None)), [r("r1", "hub")]);
    assert_eq!(contradicting(Some(10), None, ("spoke", None)), []);
    assert_eq!(contradicting(None, None, ("peer", Some("peer"))), []);
}

/// A prefix `net` of `site`, in `pool` or none.
fn site_prefix(
    builder: &mut TopologyBuilder,
    net: &str,
    pool: Option<PrefixPool>,
    site: Option<SiteId>,
) -> IpPrefixId {
    let id = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        id,
        IpPrefixData {
            prefix: net.parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool,
            scope: site.map(crate::topology::Scope::Site),
            dhcp_lease_time: None,
            bgp_groups: Box::new([]),
            firewall: Default::default(),
        },
    );
    id
}

fn add_site(builder: &mut TopologyBuilder, name: &str) -> SiteId {
    let id = builder.sites.next_id();
    builder.sites.insert(
        id,
        SiteData {
            name: name.into(),
            devices: Box::new([]),
            auto_rollout: false,
            asn: None,
            regions: Box::new([]),
            groups: Box::new([]),
            position: None,
        },
    );
    id
}

#[test]
fn a_site_takes_its_own_pool_else_the_pool_of_no_site() {
    let mut builder = TopologyBuilder::default();
    let main = add_site(&mut builder, "main");
    let other = add_site(&mut builder, "other");
    let bare = add_site(&mut builder, "bare");
    let shared = site_prefix(
        &mut builder,
        "2001:db8::/120",
        Some(PrefixPool::Loopback),
        None,
    );
    let main_own = site_prefix(
        &mut builder,
        "2001:db8:1::/120",
        Some(PrefixPool::Loopback),
        Some(main),
    );
    // the other site's aggregate, its pool below it without a scope of its own
    site_prefix(&mut builder, "2001:db9::/48", None, Some(other));
    let other_own = site_prefix(
        &mut builder,
        "2001:db9::/120",
        Some(PrefixPool::Loopback),
        None,
    );
    let topo = builder.build();
    let ids = |sites: &[SiteId]| {
        topo.pool_prefixes_for(PrefixPool::Loopback, true, sites)
            .into_iter()
            .map(|prefix| prefix.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&[main]), [main_own]);
    assert_eq!(ids(&[other]), [other_own]);
    assert_eq!(ids(&[bare]), [shared]);
    assert_eq!(ids(&[]), [shared]);
    assert_eq!(ids(&[main, other]), [main_own, other_own]);
    assert!(
        topo.pool_prefixes_for(PrefixPool::Loopback, false, &[main])
            .is_empty()
    );
}

#[test]
fn a_pool_of_a_region_or_site_group_serves_its_sites() {
    let mut builder = TopologyBuilder::default();
    let east = add_site(&mut builder, "ost");
    let west = add_site(&mut builder, "west");
    let apart = add_site(&mut builder, "abseits");
    let in_region = |site: &mut SiteData| {
        site.regions = [RegionId(2), RegionId(1)].into();
        site.groups = [SiteGroupId(1)].into();
    };
    for site in [east, west] {
        in_region(builder.sites.get_mut(&site).unwrap());
    }
    let shared = site_prefix(
        &mut builder,
        "10.0.0.0/24",
        Some(PrefixPool::Transfer),
        None,
    );
    let site_scope = |builder: &mut TopologyBuilder, net: &str, scope: Scope| {
        let id = site_prefix(builder, net, Some(PrefixPool::Transfer), None);
        builder.ip_prefixes.get_mut(&id).unwrap().scope = Some(scope);
        id
    };
    let region = site_scope(&mut builder, "10.1.0.0/24", Scope::Region(RegionId(1)));
    let group = site_scope(
        &mut builder,
        "10.2.0.0/24",
        Scope::SiteGroup(SiteGroupId(1)),
    );
    let own = site_scope(&mut builder, "10.3.0.0/24", Scope::Site(east));
    let topo = builder.build();
    let ids = |sites: &[SiteId]| {
        topo.pool_prefixes_for(PrefixPool::Transfer, false, sites)
            .into_iter()
            .map(|prefix| prefix.id)
            .collect::<Vec<_>>()
    };
    // the site's own first, then the wider ones by address
    assert_eq!(ids(&[east]), [own, region, group]);
    assert_eq!(ids(&[west]), [region, group]);
    assert_eq!(ids(&[apart]), [shared]);
}

#[test]
fn a_sites_own_pool_fills_by_itself() {
    let mut builder = TopologyBuilder::default();
    let site = add_site(&mut builder, "aussen");
    site_prefix(
        &mut builder,
        "172.16.1.0/24",
        Some(PrefixPool::Loopback),
        None,
    );
    site_prefix(
        &mut builder,
        "172.16.9.0/29",
        Some(PrefixPool::Loopback),
        Some(site),
    );
    for ip in 0..8 {
        address(&mut builder, &format!("172.16.9.{ip}/32"));
    }
    let findings = builder.build().findings().to_vec();
    let full = findings
        .into_iter()
        .filter_map(|f| match f.kind {
            FindingKind::PoolNearlyFull(full) => Some(full),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        full,
        [PoolNearlyFull {
            pool: PrefixPool::Loopback,
            version: IpVersion::V4,
            scope: Some(ScopeRef {
                kind: ScopeKind::Site,
                id: site.0,
                name: "aussen".into(),
            }),
            free: 0.into(),
            size: 8.into(),
        }]
    );
}

/// ap-aussen, a wAP ax whose radios NetBox named `wlan1`/`wlan2`: the generator took it for a
/// CAP of the legacy CAPsMAN and made nothing of its radios, without a word.
#[test]
fn a_wlan_port_on_a_board_with_wifi_radios_is_an_error() {
    let count = |device_type: &str| {
        let mut net = Net::new();
        let r1 = net.r1;
        for (name, external) in [
            ("wlan1", PhysicalPortId::Wlan(1)),
            ("wifi1", PhysicalPortId::Wifi(1)),
        ] {
            let id = net.builder.interfaces.next_id();
            net.builder.interfaces.insert(
                id,
                Interface {
                    name: name.into(),
                    device: r1,
                    port_type: Some(PortType::Wireless),
                    external: Some(external),
                    ..Interface::default()
                },
            );
        }
        let mut topology = net.builder.build();
        topology.devices.get_mut(&r1).unwrap().device_type = device_type.into();
        topology
            .with_findings()
            .findings()
            .iter()
            .filter(|finding| matches!(finding.kind, FindingKind::WlanPortOnWifiBoard(_)))
            .count()
    };
    // one finding, for `wlan1` only
    assert_eq!(count("wAP ax"), 1);
    assert_eq!(count("wAPG-5HaxD2HaxD"), 1);
    // a board that runs both stacks, and one none of the known
    assert_eq!(count("wAP ac"), 0);
    assert_eq!(count("Generic"), 0);
}

/// A RouterOS device whose device type has no profile and no entry in the board table gets
/// nothing generated: an error at it. One with a valid profile, or a board the table knows
/// (also by a name NetBox gives it), has none; a profile that isn't valid is one of its own.
#[test]
fn a_device_type_without_a_board_profile_is_an_error() {
    let profile = serde_json::json!({
        "schema": 1,
        "ethernet": [{ "name": "ether", "count": 5, "l2mtu": 1598, "advertise": ["1G-baseT-full"] }]
    });
    let kinds = |device_type: &str, hw_profile: Option<serde_json::Value>| {
        let net = Net::new();
        let r1 = net.r1;
        let mut topology = net.builder.build();
        let device = topology.devices.get_mut(&r1).unwrap();
        device.device_type = device_type.into();
        device.hw_profile = hw_profile.map(Box::new);
        topology
            .with_findings()
            .findings()
            .iter()
            .filter_map(|finding| match &finding.kind {
                FindingKind::DeviceTypeWithoutProfile(_) => Some("without"),
                FindingKind::BoardProfileInvalid(_) => Some("invalid"),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds("RB750Gr2", None), ["without"]);
    assert!(kinds("RB750Gr2", Some(profile.clone())).is_empty());
    // the table knows the board, also under the name MikroTik sells it with
    assert!(kinds("RB750GL", None).is_empty());
    assert!(kinds("hAP ac", None).is_empty());
    // a profile of a newer version, or one without ports: the table doesn't help
    let mut newer = profile;
    newer["schema"] = 2.into();
    assert_eq!(kinds("RB750GL", Some(newer)), ["invalid"]);
    assert_eq!(kinds("RB750Gr2", Some(serde_json::json!({}))), ["invalid"]);
}

/// A name NetBox has twice (another site) is a warning at each RouterOS device of it, naming
/// the other; a device without RouterOS gets none of its own.
#[test]
fn a_name_netbox_has_twice_is_a_warning() {
    let mut net = Net::new();
    let r2 = net.r2;
    let twin = net.builder.devices.next_id();
    net.builder.devices.insert(
        twin,
        Device {
            name: "r2".into(),
            ..Device::default()
        },
    );
    let taken: Vec<_> = net
        .findings()
        .into_iter()
        .filter(|f| matches!(f.kind, FindingKind::DeviceNameTaken(_)))
        .collect();
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert_eq!(taken[0].severity, Severity::Warning);
    assert_eq!(&*taken[0].devices, [r2]);
    let FindingKind::DeviceNameTaken(f) = &taken[0].kind else {
        unreachable!()
    };
    assert_eq!(f.device.id, r2.0);
    assert_eq!(f.others.iter().map(|o| o.id).collect::<Vec<_>>(), [twin.0]);
}
