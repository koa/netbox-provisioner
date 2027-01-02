use super::{GreTunnelRemoveInput, peers, plan_remove};
use crate::helper::{
    CreateAddress, CreateInterface, CreatePrefix, CreateTunnel, CreateTunnelTermination,
    NetboxPlan, PlanInterface, PlanStep, plan_device,
};
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpPrefixData, PrefixPool, TopologyHolder,
    TunnelData, TunnelEnd, builder::TopologyBuilder, findings::FindingKind, test::example_topology,
};

/// What „GRE-Tunnel“ writes, its preview has: the tunnel `gre` between the two new interfaces
/// with their addresses, each end running from the address given, and the generator sees a
/// GRE tunnel there (cynic takes the JSON the preview makes of the steps).
#[test]
fn the_preview_has_the_tunnel_between_the_new_interfaces() {
    let topology = example_topology();
    let routers = topology
        .list_devices()
        .filter(|d| d.has_routeros() && d.primary_ip_v4().is_some())
        .take(2)
        .collect::<Vec<_>>();
    let (a, b) = (&routers[0], &routers[1]);
    let mut plan = NetboxPlan::new(a, None);
    let mut interfaces = Vec::new();
    let mut outside = Vec::new();
    for (end, address) in [(a, "2001:db8:a::1/128"), (b, "2001:db8:b::1/128")] {
        plan.steps.push(PlanStep::CreateInterface(CreateInterface {
            device: plan_device(end),
            name: "gre-test".into(),
            kind: "virtual".into(),
            vlan: None,
            tags: Box::default(),
            mac: None,
        }));
        let interface = PlanInterface {
            id: plan.last_created(),
            name: "gre-test".into(),
            device: plan_device(end),
        };
        // the endpoint, here on the tunnel's interface: only its address counts
        plan.steps.push(PlanStep::CreateAddress(CreateAddress {
            address: address.into(),
            device: plan_device(end),
            interface: "gre-test".into(),
            prefix: "2001:db8::/32".into(),
            on: interface.id,
        }));
        outside.push((plan.last_created(), Box::<str>::from(address)));
        interfaces.push(interface);
    }
    plan.steps.push(PlanStep::CreatePrefix(CreatePrefix {
        prefix: "10.255.97.0/31".into(),
        pool: "10.255.96.0/22".into(),
        description: "GRE".into(),
        site: None,
        vlan: None,
        dhcp_lease_time: None,
        holding: Box::default(),
    }));
    plan.steps.push(PlanStep::CreateTunnel(CreateTunnel {
        name: "a – b".into(),
        encapsulation: "gre".into(),
        status: "planned".into(),
        ipsec_profile: None,
        bgp_groups: vec!["intern".into()],
        tunnel_id: None,
        ipsec_profile_id: None,
        ipsec_profile_json: None,
    }));
    let tunnel = plan.last_created();
    for (interface, (outside_ip_id, outside_ip)) in interfaces.into_iter().zip(outside) {
        plan.steps
            .push(PlanStep::CreateTunnelTermination(CreateTunnelTermination {
                tunnel,
                tunnel_name: "a – b".into(),
                interface,
                role: "peer".into(),
                outside_ip: Some(outside_ip),
                outside_ip_id: Some(outside_ip_id),
                endpoint: None,
            }));
    }
    let after = plan.preview_topology().expect("a preview");
    let (_, created) = after
        .tunnels()
        .iter()
        .find(|(_, tunnel)| &*tunnel.name == "a – b")
        .expect("the tunnel");
    assert_eq!(&*created.encapsulation, "gre");
    assert_eq!(&*created.status, "planned");
    assert_eq!(created.bgp_groups.as_ref(), [Box::<str>::from("intern")]);
    assert_eq!(created.ends.len(), 2);
    for end in created.ends.iter() {
        let interface = after
            .get_interface_by_id(end.interface.expect("at an interface"))
            .expect("the new interface");
        assert_eq!(interface.name(), "gre-test");
        assert!(end.outside_ip.is_some());
    }
    // the planned tunnel is none the generator builds yet; switched to active it is
    let device = after.get_device_by_id(&a.id()).unwrap();
    assert!(crate::device::ros::ipsec::ends_at(&device).is_empty());
}

/// Two hubs with a GRE tunnel between `gre-b` and `gre-a`, each with an address of a `/31`
/// in its prefix, and the endpoints at `lo`.
fn hubs() -> (TopologyHolder, DeviceId) {
    hubs_with(|_| {})
}

/// [`hubs`] with what `extra` adds.
fn hubs_with(extra: impl FnOnce(&mut TopologyBuilder)) -> (TopologyHolder, DeviceId) {
    let mut builder = TopologyBuilder::default();
    let mut devices = Vec::new();
    for name in ["a", "b"] {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                has_routeros: true,
                ..Default::default()
            },
        );
        devices.push(id);
    }
    let prefix = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        prefix,
        IpPrefixData {
            prefix: "10.255.97.0/31".parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool: None,
            scope: None,
            dhcp_lease_time: None,
            firewall: Default::default(),
            bgp_groups: Box::new([]),
        },
    );
    let mut address = |ip: &str, in_prefix: bool| {
        let id = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            id,
            IpAddressData {
                ip: ip.parse().unwrap(),
                interface: None,
                prefix: in_prefix.then_some(prefix),
            },
        );
        id
    };
    let inner = [
        address("10.255.97.0/31", true),
        address("10.255.97.1/31", true),
    ];
    let lo = [
        address("2001:db8:a::1/128", false),
        address("2001:db8:b::1/128", false),
    ];
    let mut ends = Vec::new();
    for (index, (device, other)) in [(devices[0], "b"), (devices[1], "a")]
        .into_iter()
        .enumerate()
    {
        let mut interface = |name: String, ips: Box<[crate::topology::IpAddressId]>| {
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: name.into(),
                    device,
                    ips,
                    ..Default::default()
                },
            );
            id
        };
        interface("lo".into(), Box::new([lo[index]]));
        let tunnel_interface = interface(format!("gre-{other}"), Box::new([inner[index]]));
        ends.push(TunnelEnd {
            interface: Some(tunnel_interface),
            role: "peer".into(),
            outside_ip: Some(lo[index]),
            ..Default::default()
        });
    }
    let tunnel = builder.tunnels.next_id();
    builder.tunnels.insert(
        tunnel,
        TunnelData {
            name: "a – b".into(),
            status: "active".into(),
            encapsulation: "gre".into(),
            ends: ends.into(),
            ..Default::default()
        },
    );
    // the endpoints' pools
    for net in ["2001:db8:a::/64", "2001:db8:b::/64"] {
        let id = builder.ip_prefixes.next_id();
        builder.ip_prefixes.insert(
            id,
            IpPrefixData {
                prefix: net.parse().unwrap(),
                addresses: Box::new([]),
                children: Box::new([]),
                parent: None,
                ranges: Box::new([]),
                pool: Some(PrefixPool::TunnelEndpoint),
                scope: None,
                dhcp_lease_time: None,
                firewall: Default::default(),
                bgp_groups: Box::new([]),
            },
        );
    }
    extra(&mut builder);
    (builder.into(), devices[0])
}

/// „Tunnel abräumen“ takes the tunnel, the addresses on its interfaces, the interfaces,
/// the endpoints at `lo` (no other tunnel ends at either device) and the prefix.
#[tokio::test]
async fn removing_takes_tunnel_addresses_interfaces_and_prefix() {
    let (holder, a) = hubs();
    let topology = holder.current().await.unwrap();
    let device = topology.get_device_by_id(&a).unwrap();
    let interface = device
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "gre-b")
        .map(|interface| interface.id().0)
        .unwrap();
    let plan = plan_remove(
        &topology,
        &GreTunnelRemoveInput {
            device: a.0,
            interface,
        },
    )
    .expect("a plan");
    let kinds = plan
        .steps
        .iter()
        .map(|step| match step {
            PlanStep::DeleteTunnel(_) => "tunnel".to_string(),
            PlanStep::DeleteAddress(delete) => format!("address {}", delete.address),
            PlanStep::DeleteInterface(delete) => format!(
                "interface {} {}",
                delete.interface.device.name, delete.interface.name
            ),
            PlanStep::DeletePrefix(delete) => format!("prefix {}", delete.prefix),
            other => panic!("{other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            "tunnel",
            "address 10.255.97.0/31",
            "address 10.255.97.1/31",
            "interface a gre-b",
            "interface b gre-a",
            "address 2001:db8:a::1/128",
            "address 2001:db8:b::1/128",
            "prefix 10.255.97.0/31",
        ]
    );
    // at an interface without a GRE tunnel there is nothing to take away
    let lo = device
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "lo")
        .map(|interface| interface.id().0)
        .unwrap();
    assert!(
        plan_remove(
            &topology,
            &GreTunnelRemoveInput {
                device: a.0,
                interface: lo,
            },
        )
        .is_err()
    );
}

/// The steps of „Tunnel abräumen“ at `a`'s `gre-b`, worded.
async fn removed(holder: TopologyHolder, a: DeviceId) -> Vec<String> {
    let topology = holder.current().await.unwrap();
    let device = topology.get_device_by_id(&a).unwrap();
    let interface = device
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "gre-b")
        .map(|interface| interface.id().0)
        .unwrap();
    plan_remove(
        &topology,
        &GreTunnelRemoveInput {
            device: a.0,
            interface,
        },
    )
    .expect("a plan")
    .steps
    .iter()
    .map(|step| match step {
        PlanStep::DeleteTunnel(_) => "tunnel".to_string(),
        PlanStep::DeleteAddress(delete) => format!("address {}", delete.address),
        PlanStep::DeleteInterface(delete) => format!(
            "interface {} {}",
            delete.interface.device.name, delete.interface.name
        ),
        PlanStep::DeletePrefix(delete) => format!("prefix {}", delete.prefix),
        other => panic!("{other:?}"),
    })
    .collect()
}

/// A hub keeps its endpoint: its tunnels towards the other hubs come and go, and
/// „Tunnel-Endpunkt“ would offer it again at once. The other end, no hub, loses its.
#[tokio::test]
async fn a_hub_keeps_its_endpoint() {
    let (holder, a) = hubs_with(|builder| {
        let a = *builder.devices.keys().min().unwrap();
        builder.devices.get_mut(&a).unwrap().vpn_hub = Some(1);
    });
    let steps = removed(holder, a).await;
    assert!(
        !steps.contains(&"address 2001:db8:a::1/128".to_string()),
        "{steps:?}"
    );
    assert!(
        steps.contains(&"address 2001:db8:b::1/128".to_string()),
        "{steps:?}"
    );
}

/// A WireGuard tunnel (`wireguard_tunnel`) is taken out the same way.
#[tokio::test]
async fn a_wireguard_tunnel_is_taken_out_too() {
    let (holder, a) = hubs_with(|builder| {
        for tunnel in builder.tunnels.values_mut() {
            tunnel.encapsulation = "wireguard".into();
        }
    });
    let steps = removed(holder, a).await;
    assert_eq!(steps.first().map(String::as_str), Some("tunnel"));
    assert!(
        steps.contains(&"interface a gre-b".to_string()),
        "{steps:?}"
    );
}

/// A termination at a VLAN interface leaves that interface with its addresses, and a prefix
/// with more in it than the tunnel's addresses stays.
#[tokio::test]
async fn an_interface_not_the_tunnels_own_stays() {
    let (holder, a) = hubs_with(|builder| {
        let vlan = builder.vlans.next_id();
        builder.vlans.insert(
            vlan,
            crate::topology::VlanData {
                name: "transfer".into(),
                vlan_id: 97,
                group: crate::topology::VlanGroupId(1),
                terminations: Box::new([]),
                vxlan: None,
                wlans: Box::new([]),
            },
        );
        let b = *builder.devices.keys().max().unwrap();
        for interface in builder.interfaces.values_mut() {
            if interface.device == b && &*interface.name == "gre-a" {
                interface.vlan = Some(vlan);
            }
        }
    });
    let steps = removed(holder, a).await;
    assert!(
        steps.contains(&"interface a gre-b".to_string()),
        "{steps:?}"
    );
    assert!(
        !steps.contains(&"interface b gre-a".to_string()),
        "{steps:?}"
    );
    assert!(
        !steps.contains(&"address 10.255.97.1/31".to_string()),
        "{steps:?}"
    );
    // the /31 holds b's address still
    assert!(
        !steps.iter().any(|step| step.starts_with("prefix")),
        "{steps:?}"
    );
}

/// A tunnel whose endpoint lies in a prefix its BGP groups carry is a finding at each such
/// end; with the groups on a prefix beside the endpoints' (a customer network) it is none.
#[tokio::test]
async fn an_endpoint_the_tunnel_carries_is_a_finding() {
    let carried = |grouped: &'static str| {
        hubs_with(move |builder| {
            for (net, groups, pool) in [
                ("2001:db8::/32", grouped == "2001:db8::/32", None),
                ("2001:db8:a:1::/64", grouped == "2001:db8:a:1::/64", None),
            ] {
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
                        scope: None,
                        dhcp_lease_time: None,
                        firewall: Default::default(),
                        bgp_groups: if groups {
                            Box::new(["intern".into()])
                        } else {
                            Box::new([])
                        },
                    },
                );
            }
            for tunnel in builder.tunnels.values_mut() {
                tunnel.bgp_groups = Box::new(["intern".into()]);
            }
        })
        .0
    };
    let count = |holder: TopologyHolder| async move {
        holder
            .current()
            .await
            .unwrap()
            .findings()
            .iter()
            .filter(|f| matches!(f.kind, FindingKind::TunnelEndpointCarried(_)))
            .count()
    };
    // the site's /32 with the group holds both endpoints
    assert_eq!(count(carried("2001:db8::/32")).await, 2);
    assert_eq!(count(carried("2001:db8:a:1::/64")).await, 0);
}

/// A termination hanging at `lo` by mistake (here `a`'s, `lo` with its loopback beside the
/// endpoint) is a finding at that `lo`; the row of `lo` offers nothing to take the tunnel
/// away, and taking it away from the other end deletes nothing of `lo` but the endpoint.
#[tokio::test]
async fn a_termination_at_lo_is_a_finding_and_lo_stays() {
    use crate::topology::interfaces::ActionHelper;
    let (holder, a) = hubs_with(|builder| {
        let loopback = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            loopback,
            IpAddressData {
                ip: "10.0.0.1/32".parse().unwrap(),
                interface: None,
                prefix: None,
            },
        );
        let a = builder
            .devices
            .iter()
            .find(|(_, d)| &*d.name == "a")
            .map(|(id, _)| *id)
            .unwrap();
        let (lo, data) = builder
            .interfaces
            .iter_mut()
            .find(|(_, i)| &*i.name == "lo" && i.device == a)
            .map(|(id, i)| (*id, i))
            .unwrap();
        data.ips = data.ips.iter().copied().chain([loopback]).collect();
        let tunnel = builder.tunnels.values_mut().next().unwrap();
        let mut ends = tunnel.ends.to_vec();
        ends[0].interface = Some(lo);
        tunnel.ends = ends.into();
    });
    let topology = holder.current().await.unwrap();
    let device = topology.get_device_by_id(&a).unwrap();
    assert_eq!(device.name(), "a");
    let wrong = topology
        .findings()
        .iter()
        .filter_map(|f| match &f.kind {
            FindingKind::TunnelAtWrongInterface(w) => {
                Some(format!("{} {}", w.interface.device.name, w.interface.name))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(wrong, ["a lo"]);
    let view = device.interface_view();
    let lo_row = view
        .rows
        .iter()
        .find(|row| &*row.interface.name == "lo")
        .expect("a row of lo");
    assert!(
        lo_row
            .actions
            .iter()
            .all(|action| action.helper != ActionHelper::GreTunnelRemove),
        "{:?}",
        lo_row.actions
    );
    assert!(
        lo_row
            .findings
            .iter()
            .any(|f| matches!(f.kind, FindingKind::TunnelAtWrongInterface(_)))
    );
    // from b's end: the tunnel, b's interface with its address, the endpoints, the prefix
    // without addresses left; a's loopback stays
    let b = topology.list_devices().find(|d| d.name() == "b").unwrap();
    let gre_a = b
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "gre-a")
        .map(|interface| interface.id().0)
        .unwrap();
    let plan = plan_remove(
        &topology,
        &GreTunnelRemoveInput {
            device: b.id().0,
            interface: gre_a,
        },
    )
    .expect("a plan");
    let deleted = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::DeleteAddress(delete) => Some(delete.address.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!deleted.iter().any(|a| a == "10.0.0.1/32"), "{deleted:?}");
    assert!(
        !plan.steps.iter().any(|step| matches!(step,
            PlanStep::DeleteInterface(delete) if &*delete.interface.name == "lo")),
        "{:?}",
        plan.steps
    );
}

/// The form offers the other hubs only: a router without `vpn_hub` has no fixed IPv6 for GRE,
/// a device without RouterOS no tunnel at all.
#[tokio::test]
async fn only_other_hubs_are_offered() {
    let mut builder = TopologyBuilder::default();
    let mut add = |name: &str, has_routeros: bool, vpn_hub: Option<u32>| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                has_routeros,
                vpn_hub,
                ..Default::default()
            },
        );
        id
    };
    let own = add("hub-a", true, Some(2));
    add("hub-b", true, Some(1));
    add("router", true, None);
    add("hub-without-routeros", false, Some(1));
    let topology: TopologyHolder = builder.into();
    let device = topology.devices_by_id(own).await.unwrap();
    let names = peers(&device)
        .into_iter()
        .map(|peer| peer.name.to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["hub-b"]);
}
