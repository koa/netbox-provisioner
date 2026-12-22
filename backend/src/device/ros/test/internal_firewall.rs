//! Scope: Tests of the internal firewall's rules and its findings; nothing else.
//!
//! The internal firewall (`device::ros::firewall`, `topology::internal_firewall`,
//! `docs/firewall.md#interne-firewall`).
use crate::{
    device::ros::{BaseDeviceDataTarget, l2::KeepNameGenerator},
    topology::{
        Device, DeviceId, Interface, IpAddressData, IpPrefixData, IpPrefixId, PhysicalPortId,
        PrefixFirewall, ServiceData, ServiceTags, TopologyHolder, builder::TopologyBuilder,
        findings::FindingKind,
    },
};
use mikrotik_model::model::{IpFirewallFilterCfg, Ipv6FirewallFilterCfg};

/// A router with a guest network at `ether2` (its IPv6 prefix without the tag), a protected
/// one at `ether3`, an inside network at `ether4` and a guest network at `ether5` with `ospf`;
/// a media network the guests reach, a printer (`guest`) and a web server in the protected
/// network (`protected`), and a guest prefix without a gateway.
struct Net {
    topology: TopologyHolder,
    router: DeviceId,
}

fn build() -> Net {
    build_with(false)
}

/// With `uplink`, a second router with internet access (`uplink`, loopback 10.0.99.1) shares
/// the OSPF network 10.0.70.0/31 of the router, so it is a backup DNS server of the guests.
fn build_with(uplink: bool) -> Net {
    let mut builder = TopologyBuilder {
        aggregates: Box::new([
            "10.0.0.0/16".parse().unwrap(),
            "2001:db8::/32".parse().unwrap(),
        ]),
        ..Default::default()
    };
    let prefix = |builder: &mut TopologyBuilder, net: &str, firewall: PrefixFirewall| {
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
                firewall,
            },
        );
        id
    };
    let media = prefix(&mut builder, "10.0.50.0/24", PrefixFirewall::default());
    let admin = prefix(&mut builder, "10.0.40.0/24", PrefixFirewall::default());
    let guest = |access: &[IpPrefixId]| PrefixFirewall {
        guest: true,
        guest_access: access.into(),
        ..Default::default()
    };
    prefix(&mut builder, "10.0.20.0/24", guest(&[media]));
    prefix(
        &mut builder,
        "10.0.30.0/24",
        PrefixFirewall {
            protected: true,
            protected_access: Box::new([admin]),
            ..Default::default()
        },
    );
    prefix(&mut builder, "10.0.60.0/24", guest(&[]));
    prefix(&mut builder, "10.0.70.0/31", guest(&[]));
    let address = |builder: &mut TopologyBuilder, ip: &str| {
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
    };
    let router = builder.devices.next_id();
    builder.devices.insert(
        router,
        Device {
            name: "router".into(),
            has_routeros: true,
            dns_servers: Box::new(["10.0.40.53".parse().unwrap()]),
            ..Default::default()
        },
    );
    for (number, ips, use_ospf) in [
        (2, &["10.0.20.1/24", "2001:db8:20::1/64"][..], false),
        (3, &["10.0.30.1/24"], false),
        (4, &["10.0.40.1/24"], false),
        (5, &["10.0.70.0/31"], true),
    ] {
        let ips = ips.iter().map(|ip| address(&mut builder, ip)).collect();
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: format!("ether{number}").into(),
                device: router,
                external: Some(PhysicalPortId::Ethernet(number)),
                ips,
                use_ospf,
                ..Default::default()
            },
        );
    }
    for (ip, port, tags) in [
        (
            "10.0.40.5/24",
            "tcp/631",
            ServiceTags {
                guest: true,
                ..Default::default()
            },
        ),
        (
            "10.0.30.5/24",
            "tcp/80",
            ServiceTags {
                protected: true,
                ..Default::default()
            },
        ),
        // `protected` outside the protected network: no rule there
        (
            "10.0.40.6/24",
            "tcp/22",
            ServiceTags {
                protected: true,
                ..Default::default()
            },
        ),
    ] {
        let address = address(&mut builder, ip);
        let id = builder.services.next_id();
        builder.services.insert(
            id,
            ServiceData {
                name: port.into(),
                addresses: Box::new([address]),
                ports: Box::new([port.parse().unwrap()]),
                tags,
                ..Default::default()
            },
        );
    }
    if uplink {
        let loopback = address(&mut builder, "10.0.99.1/32");
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: "uplink".into(),
                has_routeros: true,
                primary_ip_v4: Some(loopback),
                loopback_ip: Some(loopback),
                ..Default::default()
            },
        );
        for (number, ip, use_ospf, internet) in [
            (1, "10.0.70.1/31", true, false),
            (2, "203.0.113.2/24", false, true),
        ] {
            let ips = vec![address(&mut builder, ip)].into();
            let interface = builder.interfaces.next_id();
            builder.interfaces.insert(
                interface,
                Interface {
                    name: format!("ether{number}").into(),
                    device: id,
                    external: Some(PhysicalPortId::Ethernet(number)),
                    ips,
                    use_ospf,
                    internet,
                    ..Default::default()
                },
            );
        }
    }
    Net {
        topology: builder.into(),
        router,
    }
}

async fn generate(net: &Net) -> BaseDeviceDataTarget {
    let device = net.topology.devices_by_id(net.router).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"RB750Gr3").unwrap();
    target.generate_from(&device, KeepNameGenerator).unwrap();
    target
}

fn comment_of(comment: &Option<mikrotik_model::ascii::AsciiString>) -> String {
    comment
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default()
        .trim_start_matches("netbox-provisioner: ")
        .into()
}

fn v4(target: &BaseDeviceDataTarget) -> Vec<(String, &IpFirewallFilterCfg)> {
    target
        .ip_firewall_filter
        .iter()
        .map(|rule| (comment_of(&rule.comment), rule))
        .collect()
}

fn v6(target: &BaseDeviceDataTarget) -> Vec<(String, &Ipv6FirewallFilterCfg)> {
    target
        .ipv_6_firewall_filter
        .iter()
        .map(|rule| (comment_of(&rule.comment), rule))
        .collect()
}

/// A guest network: the router's DHCP, DNS and ICMP, nothing else of it; inside the media
/// network, the printer and the DNS server, nothing else; the rest (the internet) routes.
/// A protected network: reached by the admin network and at its web server, nothing else.
/// What is established goes past the rules (FastTrack), first of all.
#[tokio::test]
async fn guests_and_protected_networks_get_their_rules() {
    let net = build();
    let target = generate(&net).await;
    let comments = v4(&target).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
    assert_eq!(
        comments,
        [
            "forward fasttrack",
            "input guest ether2 established",
            "input guest ether2 dhcp",
            "input guest ether2 dns udp",
            "input guest ether2 dns tcp",
            "input guest ether2 icmp",
            "input guest ether2 drop",
            "forward guest ether2 established",
            "forward guest ether2 10.0.50.0/24",
            "forward guest ether2 10.0.40.5 tcp/631",
            "forward guest ether2 10.0.40.53 tcp/53",
            "forward guest ether2 10.0.40.53 udp/53",
            "forward guest ether2 inside 10.0.0.0/16",
            "forward protected ether3 established",
            "forward protected ether3 10.0.40.0/24",
            "forward protected ether3 10.0.30.5 tcp/80",
            "forward protected ether3 drop",
        ]
    );
    let rules = v4(&target);
    let rule = |comment: &str| {
        rules
            .iter()
            .find(|(c, _)| c == comment)
            .map(|(_, rule)| *rule)
            .unwrap()
    };
    let input_drop = rule("input guest ether2 drop");
    assert_eq!(
        input_drop.in_interface.as_deref(),
        Some(b"ether2".as_slice())
    );
    assert_eq!(input_drop.in_interface_list, None);
    let inside = rule("forward guest ether2 inside 10.0.0.0/16");
    assert_eq!(
        inside.dst_address.as_deref(),
        Some(b"10.0.0.0/16".as_slice())
    );
    let printer = rule("forward guest ether2 10.0.40.5 tcp/631");
    assert_eq!(
        printer.dst_address.as_deref(),
        Some(b"10.0.40.5".as_slice())
    );
    assert_eq!(printer.dst_port.as_deref(), Some(b"631".as_slice()));
    let fasttrack = rule("forward fasttrack");
    assert_eq!(
        fasttrack.action,
        mikrotik_model::model::IpFirewallFilterAction::FasttrackConnection
    );
    assert_eq!(fasttrack.in_interface, None);
    assert_eq!(fasttrack.in_interface_list, None);
    let admin = rule("forward protected ether3 10.0.40.0/24");
    assert_eq!(admin.out_interface.as_deref(), Some(b"ether3".as_slice()));
    assert_eq!(
        admin.src_address.as_deref(),
        Some(b"10.0.40.0/24".as_slice())
    );
    assert_eq!(admin.in_interface, None);

    // over IPv6 the networks are what they are over IPv4, though only their IPv4 prefixes
    // have the tag (the protected one has no IPv6 yet); no DHCP (SLAAC)
    let comments = v6(&target).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
    assert_eq!(
        comments,
        [
            "forward fasttrack",
            "input guest ether2 established",
            "input guest ether2 dns udp",
            "input guest ether2 dns tcp",
            "input guest ether2 icmpv6",
            "input guest ether2 drop",
            "forward guest ether2 established",
            "forward guest ether2 inside 2001:db8::/32",
            "forward protected ether3 established",
            "forward protected ether3 drop",
        ]
    );
}

/// The findings: the guest network at `ether5` has `ospf` (no rules, above), the prefixes of
/// `ether2` differ, `10.0.60.0/24` has no gateway.
#[tokio::test]
async fn the_findings_name_what_doesnt_fit() {
    let net = build();
    let topology = net.topology.current().await.unwrap();
    let found = topology
        .findings()
        .iter()
        .filter_map(|finding| match &finding.kind {
            FindingKind::InternalFirewallOnOspf(f) => {
                Some(format!("ospf {} {}", f.interface.name, f.prefix.prefix))
            }
            FindingKind::InternalFirewallTagsDiffer(f) => Some(format!(
                "differ {} {} {}",
                f.interface.name, f.prefix.prefix, f.other.prefix
            )),
            FindingKind::InternalFirewallWithoutGateway(f) => {
                Some(format!("without {}", f.prefix.prefix))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            "ospf ether5 10.0.70.0/31",
            "differ ether2 10.0.20.0/24 2001:db8:20::/64",
            "without 10.0.60.0/24",
        ]
    );
}

/// The device page's head names the networks with rules, by their gateway: not the one at
/// `ether5`, which has `ospf` and gets none.
#[tokio::test]
async fn the_device_names_its_gateways_with_rules() {
    let net = build();
    let device = net.topology.devices_by_id(net.router).await.unwrap();
    let named = device
        .gateway_firewalls()
        .iter()
        .map(|net| format!("{} {} {}", net.interface, net.guest, net.protected))
        .collect::<Vec<_>>();
    assert_eq!(named, ["ether2 true false", "ether3 false true"]);
}

/// The guests are told the routers with internet access of the network as DNS servers behind the
/// context's, so the guest firewall lets their DNS through too (UDP and TCP, IPv4).
#[tokio::test]
async fn guests_reach_the_backup_dns_servers_too() {
    let net = build_with(true);
    let target = generate(&net).await;
    let comments = v4(&target).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
    for backup in [
        "forward guest ether2 10.0.99.1 tcp/53",
        "forward guest ether2 10.0.99.1 udp/53",
    ] {
        assert!(
            comments.iter().any(|c| c == backup),
            "{backup} in {comments:?}"
        );
    }
    // behind the context's server
    let position = |name: &str| comments.iter().position(|c| c == name).unwrap();
    assert!(
        position("forward guest ether2 10.0.40.53 tcp/53")
            < position("forward guest ether2 10.0.99.1 tcp/53")
    );
}
