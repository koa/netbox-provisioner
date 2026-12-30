//! Scope: Tests of the perimeter firewall and the forwards; nothing else.
//!
//! The perimeter firewall (`device::ros::firewall`, `docs/firewall.md`).
use super::empty_current;
use crate::{
    device::ros::{BaseDeviceDataTarget, l2::KeepNameGenerator},
    topology::{
        Device, DeviceId, Interface, IpAddressData, PhysicalPortId, ServiceData, ServiceTags,
        SiteData, TopologyHolder, builder::TopologyBuilder, findings::FindingKind,
    },
};
use mikrotik_model::{
    generator::Generator,
    model::{
        IpFirewallFilterAction, IpFirewallFilterById, IpFirewallFilterCfgBuilder,
        IpFirewallNatAction,
    },
    resource::DeserializeRosBuilder,
    value::Id,
};
use std::time::Duration;

/// A router with `ether1` tagged as given (`internet`, `nat`) and `ether2` without tags.
async fn router(internet: bool, nat: bool, stage: Option<Duration>) -> BaseDeviceDataTarget {
    let mut builder = TopologyBuilder::default();
    let core = builder.devices.next_id();
    builder.devices.insert(
        core,
        Device {
            name: "core".into(),
            has_routeros: true,
            ssh_stage_time: stage,
            ..Default::default()
        },
    );
    for (number, tagged) in [(1, true), (2, false)] {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: format!("ether{number}").into(),
                device: core,
                external: Some(PhysicalPortId::Ethernet(number)),
                enable_dhcp_client: true,
                internet: tagged && internet,
                nat: tagged && nat,
                ..Default::default()
            },
        );
    }
    let topology: TopologyHolder = builder.into();
    let core = topology.devices_by_id(core).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    target.generate_from(&core, KeepNameGenerator).unwrap();
    target
}

fn v4_comments(target: &BaseDeviceDataTarget) -> Vec<String> {
    target
        .ip_firewall_filter
        .iter()
        .map(|rule| rule.comment.as_ref().unwrap().to_string())
        .collect()
}
fn v6_comments(target: &BaseDeviceDataTarget) -> Vec<String> {
    target
        .ipv_6_firewall_filter
        .iter()
        .map(|rule| rule.comment.as_ref().unwrap().to_string())
        .collect()
}

/// An interface to the internet gets the rules, all from the list `uplink`, the drop ending
/// each chain marked to go last; IPv6 lets ICMPv6 and the DHCPv6 client's answers in, IPv4
/// what a port forwarding lets in.
#[tokio::test]
async fn an_internet_uplink_gets_the_perimeter() {
    let target = router(true, false, None).await;
    let prefixed = |names: &[&str]| {
        names
            .iter()
            .map(|name| format!("netbox-provisioner: {name}"))
            .collect::<Vec<_>>()
    };
    let ssh = [
        "input ssh blacklist",
        "input ssh stage3",
        "input ssh stage2",
        "input ssh stage1",
        "input ssh",
    ];
    let v4 = [
        &[
            "input established",
            "input invalid",
            "input ssh blacklisted",
            "input icmp",
        ][..],
        &ssh,
        &[
            "last input drop",
            "forward established",
            "forward invalid",
            "forward dstnat",
            "last forward drop",
        ],
    ]
    .concat();
    assert_eq!(v4_comments(&target), prefixed(&v4));
    let v6 = [
        &[
            "input established",
            "input invalid",
            "input ssh blacklisted",
            "input icmpv6",
            "input dhcpv6 client",
        ][..],
        &ssh,
        &[
            "last input drop",
            "forward established",
            "forward invalid",
            "last forward drop",
        ],
    ]
    .concat();
    assert_eq!(v6_comments(&target), prefixed(&v6));
    assert!(target.ip_firewall_filter.iter().all(|rule| {
        rule.in_interface_list
            .as_ref()
            .map(|l| l.to_string())
            .as_deref()
            == Some("uplink")
    }));
    // the stages from the end: the blacklist after the third, 10 minutes, the others a minute
    let blacklist = &target.ip_firewall_filter[4];
    assert_eq!(
        blacklist.action,
        IpFirewallFilterAction::AddSrcToAddressList
    );
    assert_eq!(
        blacklist
            .src_address_list
            .as_ref()
            .map(|l| l.to_string())
            .as_deref(),
        Some("ssh_stage3")
    );
    assert_eq!(
        blacklist
            .address_list
            .as_ref()
            .map(|l| l.to_string())
            .as_deref(),
        Some("ssh_blacklist")
    );
    assert_eq!(
        blacklist.address_list_timeout,
        Some(Duration::from_secs(10 * 60))
    );
    let first = &target.ip_firewall_filter[7];
    assert_eq!(first.src_address_list, None);
    assert_eq!(first.address_list_timeout, Some(Duration::from_secs(60)));
    // `internet` alone masquerades nothing
    assert!(target.ip_firewall_nat.is_empty());
}

/// `nat` without `internet` is guarded all the same (finding `NatWithoutInternet`); a device
/// without either gets no rule.
#[tokio::test]
async fn nat_alone_gets_it_too_and_no_uplink_none() {
    let nat = router(false, true, None).await;
    assert_eq!(
        v4_comments(&nat),
        v4_comments(&router(true, true, None).await)
    );
    assert_eq!(nat.ip_firewall_nat.len(), 1);
    let inside = router(false, false, None).await;
    assert!(inside.ip_firewall_filter.is_empty());
    assert!(inside.ipv_6_firewall_filter.is_empty());
}

/// The config context's `ssh_stage_time` sets the stages' timeout.
#[tokio::test]
async fn the_stage_time_comes_from_the_config_context() {
    let target = router(true, false, Some(Duration::from_secs(120))).await;
    assert_eq!(
        target.ip_firewall_filter[7].address_list_timeout,
        Some(Duration::from_secs(120))
    );
    assert_eq!(
        target.ip_firewall_filter[4].address_list_timeout,
        Some(Duration::from_secs(10 * 60))
    );
}

/// The provisioner's networks come after `invalid`, before the SSH stages, each in its
/// family's table; a device without uplink gets none.
#[tokio::test]
async fn the_provisioner_gets_in_before_the_ssh_stages() {
    let networks = [
        "192.168.0.0/16".parse().unwrap(),
        "2a02:16a:fe00:8000::/50".parse().unwrap(),
    ];
    let mut target = router(true, false, None).await;
    target.allow_provisioner(&networks);
    assert_eq!(
        v4_comments(&target)[2],
        "netbox-provisioner: input provisioner 192.168.0.0/16"
    );
    assert_eq!(
        v4_comments(&target)[3],
        "netbox-provisioner: input ssh blacklisted"
    );
    assert_eq!(
        v6_comments(&target)[2],
        "netbox-provisioner: input provisioner 2a02:16a:fe00:8000::/50"
    );
    assert_eq!(v4_comments(&target).len(), 15);
    let mut inside = router(false, false, None).await;
    inside.allow_provisioner(&networks);
    assert!(inside.ip_firewall_filter.is_empty());
}

/// A single IPv4 address goes in without `/32`, as RouterOS reports it (CHR 7.24.5: else the
/// diff never got empty); an IPv6 one keeps its `/128`.
#[tokio::test]
async fn a_host_is_written_as_routeros_reports_it() {
    let mut target = router(true, false, None).await;
    target.allow_provisioner(&[
        "100.64.0.1/32".parse().unwrap(),
        "2001:db8:64::1/128".parse().unwrap(),
    ]);
    let v4 = target.ip_firewall_filter[2]
        .src_address
        .as_ref()
        .map(|a| a.to_string());
    assert_eq!(v4.as_deref(), Some("100.64.0.1"));
    let v6 = target.ipv_6_firewall_filter[2]
        .src_address
        .as_ref()
        .map(|a| a.to_string());
    assert_eq!(v6.as_deref(), Some("2001:db8:64::1/128"));
}

/// Against a rule set up by hand the rules go before it, the drops after it: what it lets in
/// still gets in.
#[tokio::test]
async fn the_drops_go_after_a_rule_set_up_by_hand() {
    let target = router(true, false, None).await;
    let mut current = empty_current(&target);
    let by_hand = IpFirewallFilterCfgBuilder {
        action: Some(IpFirewallFilterAction::Accept),
        chain: Some(b"forward".into()),
        comment: Some(b"http ingress".into()),
        dst_port: Some(b"443".into()),
        protocol: Some(b"tcp".into()),
        ..Default::default()
    }
    .build()
    .unwrap();
    current.ip_firewall_filter = Box::new([IpFirewallFilterById {
        id: Id(1),
        data: by_hand,
    }]);
    let mut script = String::new();
    let mut generator = Generator::new(&mut script);
    for mutation in target.generate_mutations(&current).unwrap() {
        if mutation.resource == b"ip/firewall/filter".as_slice() {
            generator.append_mutation(&mutation).unwrap();
        }
    }
    let moves = script
        .lines()
        .filter(|line| line.starts_with("move"))
        .collect::<Vec<_>>();
    assert_eq!(moves.len(), 14, "{script}");
    assert!(
        moves[..12]
            .iter()
            .all(|line| line.ends_with("destination=*1")),
        "{script}"
    );
    assert_eq!(
        moves[12..],
        [
            "move [find comment=\"netbox-provisioner: last input drop\" dynamic!=yes]",
            "move [find comment=\"netbox-provisioner: last forward drop\" dynamic!=yes]",
        ]
    );
    assert!(!script.contains("remove"), "{script}");
}

/// Routers of one site, each with `ether1` to the internet (`nat` as given), a client device
/// there, and its services with `forward`: (addresses, port mappings).
fn site(nat: &[bool], services: &[(&[&str], &[&str])]) -> (TopologyHolder, Vec<DeviceId>) {
    site_with(nat, &[], services, Parent::Device)
}

/// What a service of [`site_with`] hangs at in NetBox.
enum Parent {
    /// the client device
    Device,
    /// a virtual machine (a Kubernetes cluster) of the site
    MachineOfSite,
    /// a virtual machine of no site
    MachineWithoutSite,
}

/// [`site`] with the services at `parent`, and routers with `nat` at another site, after the
/// site's in the routers (`elsewhere`: whether each announces the default route, whether it is
/// an OSPF neighbor of the site's routers: `ospf` in one network with them on `ether2`).
fn site_with(
    nat: &[bool],
    elsewhere: &[(bool, bool)],
    services: &[(&[&str], &[&str])],
    parent: Parent,
) -> (TopologyHolder, Vec<DeviceId>) {
    let mut builder = TopologyBuilder::default();
    let site = builder.sites.next_id();
    let other_site = builder.sites.next_id();
    let mut routers = Vec::new();
    let at_site = nat.iter().map(|&nat| (site, nat, false, true));
    let at_other = elsewhere
        .iter()
        .map(|&(propagate, connected)| (other_site, true, propagate, connected));
    for (index, (site, nat, propagate_default_route, connected)) in
        at_site.chain(at_other).enumerate()
    {
        let router = builder.devices.next_id();
        builder.devices.insert(
            router,
            Device {
                name: format!("router{index}").into(),
                site: Some(site),
                has_routeros: true,
                propagate_default_route,
                ..Default::default()
            },
        );
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: "ether1".into(),
                device: router,
                external: Some(PhysicalPortId::Ethernet(1)),
                enable_dhcp_client: true,
                internet: true,
                nat,
                ..Default::default()
            },
        );
        if connected {
            let address = builder.ip_addresses.next_id();
            builder.ip_addresses.insert(
                address,
                IpAddressData {
                    ip: format!("10.9.0.{}/24", index + 1).parse().unwrap(),
                    interface: None,
                    prefix: None,
                },
            );
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: "ether2".into(),
                    device: router,
                    external: Some(PhysicalPortId::Ethernet(2)),
                    ips: Box::new([address]),
                    use_ospf: true,
                    ..Default::default()
                },
            );
        }
        routers.push(router);
    }
    let client = builder.devices.next_id();
    builder.devices.insert(
        client,
        Device {
            name: "server".into(),
            site: Some(site),
            ..Default::default()
        },
    );
    builder.sites.insert(
        site,
        SiteData {
            name: "site".into(),
            devices: routers[..nat.len()]
                .iter()
                .copied()
                .chain([client])
                .collect(),
            auto_rollout: false,
            asn: None,
            regions: Box::new([]),
            groups: Box::new([]),
            position: None,
        },
    );
    builder.sites.insert(
        other_site,
        SiteData {
            name: "internet".into(),
            devices: routers[nat.len()..].into(),
            auto_rollout: false,
            asn: None,
            regions: Box::new([]),
            groups: Box::new([]),
            position: None,
        },
    );
    for (index, (addresses, ports)) in services.iter().enumerate() {
        let addresses = addresses
            .iter()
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
            .collect();
        let id = builder.services.next_id();
        builder.services.insert(
            id,
            ServiceData {
                name: format!("service{index}").into(),
                device: matches!(parent, Parent::Device).then_some(client),
                site: matches!(parent, Parent::MachineOfSite).then_some(site),
                addresses,
                ports: ports.iter().map(|port| port.parse().unwrap()).collect(),
                tags: ServiceTags {
                    forward: true,
                    ..Default::default()
                },
            },
        );
    }
    (builder.into(), routers)
}

async fn generate(topology: &TopologyHolder, device: DeviceId) -> BaseDeviceDataTarget {
    let device = topology.devices_by_id(device).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    target.generate_from(&device, KeepNameGenerator).unwrap();
    target
}

/// A service with `forward` at an IPv4 address gets its ports forwarded on the site's router
/// with `nat`, the same port outside; at an IPv6 address, an accept before the forward drop.
#[tokio::test]
async fn a_forward_gets_its_ports_through_the_perimeter() {
    let (topology, routers) = site(
        &[true],
        &[(
            &["192.168.88.10/24", "2001:db8:1::10/64"],
            &["tcp/443", "udp/1194"],
        )],
    );
    let target = generate(&topology, routers[0]).await;
    let dstnat = target
        .ip_firewall_nat
        .iter()
        .filter(|nat| nat.action == IpFirewallNatAction::DstNat)
        .map(|nat| {
            (
                nat.comment.as_ref().unwrap().to_string(),
                nat.chain.to_string(),
                nat.in_interface_list.as_ref().unwrap().to_string(),
                nat.protocol.as_ref().unwrap().to_string(),
                nat.dst_port.as_ref().unwrap().to_string(),
                nat.to_addresses.as_ref().unwrap().to_string(),
                nat.to_ports.is_none(),
            )
        })
        .collect::<Vec<_>>();
    let forward = |comment: &str, protocol: &str, port: &str| {
        (
            format!("netbox-provisioner: {comment}"),
            "dstnat".to_string(),
            "uplink".to_string(),
            protocol.to_string(),
            port.to_string(),
            "192.168.88.10".to_string(),
            true,
        )
    };
    assert_eq!(
        dstnat,
        [
            forward("dstnat 192.168.88.10 tcp/443", "tcp", "443"),
            forward("dstnat 192.168.88.10 udp/1194", "udp", "1194"),
        ]
    );
    let v6 = v6_comments(&target);
    assert_eq!(
        v6[v6.len() - 5..],
        [
            "forward established",
            "forward invalid",
            "forward 2001:db8:1::10 tcp/443",
            "forward 2001:db8:1::10 udp/1194",
            "last forward drop",
        ]
        .map(|name| format!("netbox-provisioner: {name}"))
    );
    let opening = &target.ipv_6_firewall_filter[target.ipv_6_firewall_filter.len() - 3];
    assert_eq!(
        opening
            .dst_address
            .as_ref()
            .map(|a| a.to_string())
            .as_deref(),
        Some("2001:db8:1::10/128")
    );
    assert_eq!(
        opening.dst_port.as_ref().map(|p| p.to_string()).as_deref(),
        Some("443")
    );
    assert_eq!(
        opening.protocol.as_ref().map(|p| p.to_string()).as_deref(),
        Some("tcp")
    );
    assert!(findings(&topology.current().await.unwrap()).is_empty());
}

/// The findings about forwards (the bare topology has others, no pools, no loopbacks).
fn findings(topology: &crate::topology::Topology) -> Vec<FindingKind> {
    topology
        .findings()
        .iter()
        .map(|finding| finding.kind.clone())
        .filter(|kind| {
            matches!(
                kind,
                FindingKind::ForwardWithoutRouter(_)
                    | FindingKind::ForwardWithoutSite(_)
                    | FindingKind::ForwardPortTaken(_)
                    | FindingKind::ForwardIncomplete(_)
            )
        })
        .collect()
}

/// Without a router with `nat` in its site an IPv4 forward goes nowhere (an error naming the
/// site); the IPv6 opening is there all the same, on every router to the internet.
#[tokio::test]
async fn an_ipv4_forward_needs_a_nat_router() {
    let (topology, routers) = site(
        &[false],
        &[(&["192.168.88.10/24", "2001:db8:1::10/64"], &["tcp/443"])],
    );
    let target = generate(&topology, routers[0]).await;
    assert!(
        !target
            .ip_firewall_nat
            .iter()
            .any(|nat| nat.action == IpFirewallNatAction::DstNat)
    );
    assert!(
        v6_comments(&target)
            .contains(&"netbox-provisioner: forward 2001:db8:1::10 tcp/443".to_string())
    );
    let found = findings(&topology.current().await.unwrap());
    assert!(
        matches!(&found[..], [FindingKind::ForwardWithoutRouter(f)]
            if f.service.name.as_ref() == "service0" && f.site.name.as_ref() == "site"),
        "{found:?}"
    );
}

/// The comments of a router's port forwardings.
fn dstnat_comments(target: &BaseDeviceDataTarget) -> Vec<String> {
    target
        .ip_firewall_nat
        .iter()
        .filter(|nat| nat.action == IpFirewallNatAction::DstNat)
        .map(|nat| nat.comment.as_ref().unwrap().to_string())
        .collect()
}

/// Two routers with `nat` (one in use, the other a fallback) both forward the ports.
#[tokio::test]
async fn every_nat_router_forwards() {
    let (topology, routers) = site(
        &[true, true],
        &[(&["192.168.88.10/24"], &["tcp/80", "tcp/443"])],
    );
    for router in routers {
        assert_eq!(
            dstnat_comments(&generate(&topology, router).await),
            [
                "dstnat 192.168.88.10 tcp/80",
                "dstnat 192.168.88.10 tcp/443"
            ]
            .map(|c| format!("netbox-provisioner: {c}"))
        );
    }
    assert!(findings(&topology.current().await.unwrap()).is_empty());
}

/// A service at a virtual machine (a Kubernetes cluster announcing its LoadBalancer address as
/// a /32 over BGP, no prefix around it) is forwarded at the machine's site; a machine of no
/// site is an error.
#[tokio::test]
async fn a_service_of_a_virtual_machine_is_forwarded_at_its_site() {
    let services: &[(&[&str], &[&str])] = &[(&["172.31.88.3/32"], &["tcp/80", "tcp/443"])];
    let (topology, routers) = site_with(&[true], &[], services, Parent::MachineOfSite);
    assert_eq!(
        dstnat_comments(&generate(&topology, routers[0]).await),
        ["dstnat 172.31.88.3 tcp/80", "dstnat 172.31.88.3 tcp/443"]
            .map(|c| format!("netbox-provisioner: {c}"))
    );
    assert!(findings(&topology.current().await.unwrap()).is_empty());

    let (topology, routers) = site_with(&[true], &[], services, Parent::MachineWithoutSite);
    assert!(dstnat_comments(&generate(&topology, routers[0]).await).is_empty());
    let found = findings(&topology.current().await.unwrap());
    assert!(
        matches!(&found[..], [FindingKind::ForwardWithoutSite(f)] if f.address.address.as_ref() == "172.31.88.3/32"),
        "{found:?}"
    );
}

/// A port goes to one service per router: the one of the lower id; the other is an error. A
/// service without address or port opens nothing (a warning).
#[tokio::test]
async fn a_port_is_forwarded_once() {
    let (topology, routers) = site(
        &[true],
        &[
            (&["192.168.88.10/24"], &["tcp/443"]),
            (&["192.168.88.11/24"], &["tcp/443", "tcp/80"]),
            (&[], &["tcp/22"]),
        ],
    );
    let target = generate(&topology, routers[0]).await;
    let dstnat = target
        .ip_firewall_nat
        .iter()
        .filter(|nat| nat.action == IpFirewallNatAction::DstNat)
        .map(|nat| nat.comment.as_ref().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        dstnat,
        [
            "netbox-provisioner: dstnat 192.168.88.10 tcp/443",
            "netbox-provisioner: dstnat 192.168.88.11 tcp/80",
        ]
    );
    let topology = topology.current().await.unwrap();
    let found = findings(&topology);
    assert!(
        matches!(&found[..], [FindingKind::ForwardPortTaken(taken), FindingKind::ForwardIncomplete(incomplete)]
            if taken.service.name.as_ref() == "service1" && taken.by.name.as_ref() == "service0"
                && taken.port.as_ref() == "tcp/443" && incomplete.service.name.as_ref() == "service2"),
        "{found:?}"
    );
}

/// A site without a router with `nat` of its own (the cluster in one building, the internet in
/// another) is forwarded to by the routers with `nat` announcing the default route that its
/// routers reach over OSPF, where its answers go out; one that doesn't announce it, or isn't
/// reached, forwards nothing. With none reached, the error names the site.
#[tokio::test]
async fn without_a_nat_router_at_its_site_the_default_routers_forward() {
    let services: &[(&[&str], &[&str])] = &[(&["172.31.88.3/32"], &["tcp/80"])];
    let elsewhere = [(true, true), (true, true), (false, true), (true, false)];
    let (topology, routers) = site_with(&[false], &elsewhere, services, Parent::MachineOfSite);
    let forwarding = [routers[1], routers[2]];
    for router in routers {
        let comments = dstnat_comments(&generate(&topology, router).await);
        if forwarding.contains(&router) {
            assert_eq!(comments, ["netbox-provisioner: dstnat 172.31.88.3 tcp/80"]);
        } else {
            assert!(comments.is_empty(), "{comments:?}");
        }
    }
    assert!(findings(&topology.current().await.unwrap()).is_empty());

    let (topology, routers) =
        site_with(&[false], &[(true, false)], services, Parent::MachineOfSite);
    assert!(dstnat_comments(&generate(&topology, routers[1]).await).is_empty());
    let found = findings(&topology.current().await.unwrap());
    assert!(
        matches!(&found[..], [FindingKind::ForwardWithoutRouter(f)] if f.site.name.as_ref() == "site"),
        "{found:?}"
    );
}

/// A router with an uplink and WireGuard tunnels lets each port in once, IPv4 and IPv6, before
/// the drop of `input`; a `disabled` tunnel's port stays closed, a `planned` one isn't
/// generated. Without an uplink there is no perimeter and no rule.
#[tokio::test]
async fn a_wireguard_port_gets_through_the_perimeter() {
    use crate::topology::{TunnelData, TunnelEnd};
    async fn with_tunnels(internet: bool) -> BaseDeviceDataTarget {
        let mut builder = TopologyBuilder::default();
        let core = builder.devices.next_id();
        builder.devices.insert(
            core,
            Device {
                name: "core".into(),
                has_routeros: true,
                ..Default::default()
            },
        );
        let mut interface = |name: &str, number: Option<u16>| {
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: name.into(),
                    device: core,
                    external: number.map(PhysicalPortId::Ethernet),
                    enable_dhcp_client: number.is_some(),
                    internet: number.is_some() && internet,
                    ..Default::default()
                },
            );
            id
        };
        interface("ether1", Some(1));
        let ends = [
            ("wg-a", 13300, "active"),
            ("wg-b", 13300, "active"),
            ("wg-c", 13301, "disabled"),
            ("wg-d", 13302, "planned"),
        ]
        .map(|(name, port, status)| (interface(name, None), port, status));
        for (at, port, status) in ends {
            let id = builder.tunnels.next_id();
            builder.tunnels.insert(
                id,
                TunnelData {
                    name: "tunnel".into(),
                    status: status.into(),
                    encapsulation: "wireguard".into(),
                    tunnel_id: Some(port),
                    ends: Box::new([TunnelEnd {
                        interface: Some(at),
                        role: "hub".into(),
                        ..Default::default()
                    }]),
                    ..Default::default()
                },
            );
        }
        let topology: TopologyHolder = builder.into();
        let core = topology.devices_by_id(core).await.unwrap();
        let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
        target.generate_from(&core, KeepNameGenerator).unwrap();
        target
    }
    let target = with_tunnels(true).await;
    for comments in [v4_comments(&target), v6_comments(&target)] {
        let at = |name: &str| comments.iter().position(|c| c.ends_with(name));
        let wireguard = comments
            .iter()
            .filter(|c| c.contains("wireguard"))
            .collect::<Vec<_>>();
        assert_eq!(
            wireguard,
            ["netbox-provisioner: input wireguard 13300"],
            "{comments:#?}"
        );
        assert!(at("input wireguard 13300") < at("last input drop"));
        assert!(at("input ssh") < at("input wireguard 13300"));
    }
    let rule = target
        .ip_firewall_filter
        .iter()
        .find(|rule| {
            rule.comment
                .as_ref()
                .is_some_and(|c| c.to_string().ends_with("wireguard 13300"))
        })
        .unwrap();
    assert_eq!(rule.action, IpFirewallFilterAction::Accept);
    assert_eq!(rule.chain.to_string(), "input");
    assert_eq!(rule.protocol.as_ref().unwrap().to_string(), "udp");
    assert_eq!(rule.dst_port.as_ref().unwrap().to_string(), "13300");
    assert_eq!(
        rule.in_interface_list.as_ref().unwrap().to_string(),
        "uplink"
    );
    let without_uplink = with_tunnels(false).await;
    assert!(without_uplink.ip_firewall_filter.is_empty());
}

/// A router with an uplink and a GRE tunnel with IPsec lets IKE, ESP and GRE in from the other
/// end's `outside_ip`, over IPv6 only, before the drop of `input`; a tunnel without a profile
/// only GRE.
#[tokio::test]
async fn a_gre_tunnel_gets_through_the_perimeter() {
    use crate::topology::{IpAddressData, IpsecProfileData, TunnelData, TunnelEnd};
    let mut builder = TopologyBuilder::default();
    let mut device = |name: &str| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                has_routeros: true,
                ..Default::default()
            },
        );
        id
    };
    let (core, other) = (device("core"), device("other"));
    let mut address = |ip: &str| {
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
    let addresses = [
        "2001:db8:a::1/128",
        "2001:db8:b::1/128",
        "2001:db8:c::1/128",
    ]
    .map(&mut address);
    let mut interface = |device, name: &str, number: Option<u16>| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                external: number.map(PhysicalPortId::Ethernet),
                enable_dhcp_client: number.is_some(),
                internet: number.is_some(),
                ..Default::default()
            },
        );
        id
    };
    interface(core, "ether1", Some(1));
    for (local, remote, ipsec, index) in [
        ("gre-b", addresses[1], true, 0),
        ("gre-c", addresses[2], false, 1),
    ] {
        let at_core = interface(core, local, None);
        let at_other = interface(other, &format!("gre-core{index}"), None);
        let id = builder.tunnels.next_id();
        builder.tunnels.insert(
            id,
            TunnelData {
                name: "tunnel".into(),
                status: "active".into(),
                encapsulation: "gre".into(),
                ends: Box::new([
                    TunnelEnd {
                        interface: Some(at_core),
                        role: "peer".into(),
                        outside_ip: Some(addresses[0]),
                        ..Default::default()
                    },
                    TunnelEnd {
                        interface: Some(at_other),
                        role: "peer".into(),
                        outside_ip: Some(remote),
                        ..Default::default()
                    },
                ]),
                ipsec: ipsec.then(IpsecProfileData::default),
                ..Default::default()
            },
        );
    }
    let topology: TopologyHolder = builder.into();
    let core = topology.devices_by_id(core).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    target.generate_from(&core, KeepNameGenerator).unwrap();
    assert!(
        !v4_comments(&target)
            .iter()
            .any(|c| c.contains("gre") || c.contains("esp") || c.contains("ike"))
    );
    let comments = v6_comments(&target);
    let tunnel = comments
        .iter()
        .filter(|c| c.contains("2001:db8"))
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        tunnel,
        [
            "netbox-provisioner: input ike 2001:db8:b::1",
            "netbox-provisioner: input esp 2001:db8:b::1",
            "netbox-provisioner: input gre 2001:db8:b::1",
            "netbox-provisioner: input gre 2001:db8:c::1",
        ],
        "{comments:#?}"
    );
    let at = |name: &str| comments.iter().position(|c| c.ends_with(name));
    assert!(at("input gre 2001:db8:c::1") < at("last input drop"));
    let esp = target
        .ipv_6_firewall_filter
        .iter()
        .find(|rule| {
            rule.comment
                .as_ref()
                .is_some_and(|c| c.to_string().ends_with("esp 2001:db8:b::1"))
        })
        .unwrap();
    assert_eq!(esp.protocol.as_ref().unwrap().to_string(), "ipsec-esp");
    assert_eq!(
        esp.in_interface_list.as_ref().unwrap().to_string(),
        "uplink"
    );
}
