//! Scope: Tests of the helper „WireGuard-Tunnel“; nothing else.
use super::{WireguardTunnelInput, free_port, plan, reachable, waits};
use crate::helper::{
    CreateAddress, CreateInterface, CreatePrefix, CreateTunnel, CreateTunnelTermination,
    NetboxPlan, PlanInterface, PlanStep, plan_device,
};
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpPrefixData, PrefixPool, TopologyHolder,
    TunnelData, TunnelEnd, builder::TopologyBuilder, findings::FindingKind, test::example_topology,
};
use crate::{Error, device::ros::wireguard};

/// What „WireGuard-Tunnel“ writes, its preview has: the tunnel `wireguard` with its port between
/// the two new interfaces, the waiting end at its name, and the generator builds it at both ends,
/// the spoke connecting out to that name.
#[test]
fn the_preview_has_the_tunnel_with_port_and_name() {
    let topology = example_topology();
    let routers = topology
        .list_devices()
        .filter(|d| d.has_routeros() && d.primary_ip_v4().is_some())
        .take(2)
        .collect::<Vec<_>>();
    let (a, b) = (&routers[0], &routers[1]);
    let mut plan = NetboxPlan::new(a, None);
    let mut interfaces = Vec::new();
    for (end, address) in [(a, "10.255.97.0/31"), (b, "10.255.97.1/31")] {
        plan.steps.push(PlanStep::CreateInterface(CreateInterface {
            device: plan_device(end),
            name: "wg-test".into(),
            kind: "virtual".into(),
            vlan: None,
            tags: Box::default(),
            mac: None,
        }));
        let interface = PlanInterface {
            id: plan.last_created(),
            name: "wg-test".into(),
            device: plan_device(end),
        };
        plan.steps.push(PlanStep::CreateAddress(CreateAddress {
            address: address.into(),
            device: plan_device(end),
            interface: "wg-test".into(),
            prefix: "10.255.97.0/31".into(),
            on: interface.id,
        }));
        interfaces.push(interface);
    }
    plan.steps.push(PlanStep::CreatePrefix(CreatePrefix {
        prefix: "10.255.97.0/31".into(),
        pool: "10.255.96.0/22".into(),
        description: "WireGuard".into(),
        site: None,
        vlan: None,
        dhcp_lease_time: None,
        holding: Box::default(),
    }));
    plan.steps.push(PlanStep::CreateTunnel(CreateTunnel {
        name: "WireGuard a – b".into(),
        encapsulation: "wireguard".into(),
        status: "active".into(),
        ipsec_profile: None,
        bgp_groups: vec![],
        tunnel_id: Some(51821),
        ipsec_profile_id: None,
        ipsec_profile_json: None,
    }));
    let tunnel = plan.last_created();
    // `a` waits at its name, `b` connects out as `spoke`
    for (interface, (role, endpoint)) in interfaces
        .into_iter()
        .zip([("peer", Some("a.example.net")), ("spoke", None)])
    {
        plan.steps
            .push(PlanStep::CreateTunnelTermination(CreateTunnelTermination {
                tunnel,
                tunnel_name: "WireGuard a – b".into(),
                interface,
                role: role.into(),
                outside_ip: None,
                outside_ip_id: None,
                endpoint: endpoint.map(Into::into),
            }));
    }
    let after = plan.preview_topology().expect("a preview");
    let (_, created) = after
        .tunnels()
        .iter()
        .find(|(_, tunnel)| &*tunnel.name == "WireGuard a – b")
        .expect("the tunnel");
    assert_eq!(&*created.encapsulation, "wireguard");
    assert_eq!(created.tunnel_id, Some(51821));
    let at_a = wireguard::ends_at(&after.get_device_by_id(&a.id()).unwrap());
    let at_b = wireguard::ends_at(&after.get_device_by_id(&b.id()).unwrap());
    let (end_a, end_b) = (
        at_a.iter()
            .find(|end| end.name.to_string() == "wg-test")
            .unwrap(),
        at_b.iter()
            .find(|end| end.name.to_string() == "wg-test")
            .unwrap(),
    );
    assert_eq!(end_a.port, Some(51821));
    assert_eq!(
        end_b
            .other
            .as_ref()
            .and_then(|other| other.endpoint.as_deref()),
        Some("a.example.net")
    );
    assert!(end_b.connects_out() && !end_a.connects_out());
    let unreachable = after.findings().iter().any(|finding| {
        matches!(&finding.kind, FindingKind::TunnelEndUnreachable(end)
            if &*end.tunnel.name == "WireGuard a – b")
    });
    assert!(!unreachable, "the waiting end has its name");
}

/// Two RouterOS devices `a` and `b` with these `vpn_hub`s, `a` with a WireGuard tunnel to `c`
/// on port 51820, and `extra` on top.
fn devices(
    hubs: [Option<u32>; 2],
    extra: impl FnOnce(&mut TopologyBuilder, [DeviceId; 3]),
) -> (TopologyHolder, [DeviceId; 3]) {
    let mut builder = TopologyBuilder::default();
    let ids: [DeviceId; 3] = std::array::from_fn(|index| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: ["a", "b", "c"][index].into(),
                has_routeros: true,
                vpn_hub: hubs.get(index).copied().flatten(),
                ..Default::default()
            },
        );
        id
    });
    let mut ends = Vec::new();
    for (device, name) in [(ids[0], "wg-c"), (ids[2], "wg-a")] {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ..Default::default()
            },
        );
        ends.push(TunnelEnd {
            interface: Some(id),
            role: "peer".into(),
            ..Default::default()
        });
    }
    let tunnel = builder.tunnels.next_id();
    builder.tunnels.insert(
        tunnel,
        TunnelData {
            name: "WireGuard a – c".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            tunnel_id: Some(51820),
            ends: ends.into(),
            ..Default::default()
        },
    );
    extra(&mut builder, ids);
    (builder.into(), ids)
}

/// A global IPv6 at `lo` of `device`.
fn global_ipv6_at_lo(builder: &mut TopologyBuilder, device: DeviceId) {
    let address = builder.ip_addresses.next_id();
    builder.ip_addresses.insert(
        address,
        IpAddressData {
            ip: "2001:db8:b::1/128".parse().unwrap(),
            interface: None,
            prefix: None,
        },
    );
    let id = builder.interfaces.next_id();
    builder.interfaces.insert(
        id,
        Interface {
            name: "lo".into(),
            device,
            ips: Box::new([address]),
            ..Default::default()
        },
    );
}

fn input(device: DeviceId, peer: DeviceId) -> WireguardTunnelInput {
    WireguardTunnelInput {
        device: device.0,
        peer: peer.0,
        bgp_groups: vec![],
        mtu: None,
        port: None,
        endpoint: None,
        device_waits: false,
    }
}

#[tokio::test]
async fn the_port_is_the_first_neither_end_uses() {
    let (holder, [a, b, c]) = devices([None, None], |_, _| {});
    let topology = holder.current().await.unwrap();
    let device = |id| topology.get_device_by_id(&id).unwrap();
    assert_eq!(free_port(&device(a), &device(b)), 51821);
    assert_eq!(free_port(&device(b), &device(c)), 51821);
    assert_eq!(free_port(&device(b), &device(b)), 51820);
    let mut asked = input(b, a);
    asked.port = Some(51820);
    assert!(matches!(
        plan(&topology, &asked).await,
        Err(Error::WireguardPortTaken(51820, name)) if &*name == "a"
    ));
}

#[tokio::test]
async fn the_stronger_hub_waits_between_equals_the_one_asked() {
    let (holder, [a, b, _]) = devices([Some(10), None], |_, _| {});
    let topology = holder.current().await.unwrap();
    let device = |id| topology.get_device_by_id(&id).unwrap();
    assert!(waits(&device(a), &device(b), false));
    assert!(!waits(&device(b), &device(a), true));
    let (holder, [a, b, _]) = devices([None, None], |_, _| {});
    let topology = holder.current().await.unwrap();
    let device = |id| topology.get_device_by_id(&id).unwrap();
    assert!(waits(&device(a), &device(b), true));
    assert!(!waits(&device(a), &device(b), false));
}

/// The waiting end without name, endpoint, pool and global IPv6: nothing to connect to.
#[tokio::test]
async fn a_waiting_end_nobody_can_reach_plans_nothing() {
    let (holder, [a, b, _]) = devices([None, None], |_, _| {});
    let topology = holder.current().await.unwrap();
    assert!(!reachable(&topology.get_device_by_id(&b).unwrap()));
    assert!(matches!(
        plan(&topology, &input(a, b)).await,
        Err(Error::WireguardUnreachable(name)) if &*name == "b"
    ));
    let (holder, [_, b, _]) = devices([None, None], |builder, [_, b, _]| {
        global_ipv6_at_lo(builder, b)
    });
    let topology = holder.current().await.unwrap();
    assert!(reachable(&topology.get_device_by_id(&b).unwrap()));
    let (holder, [_, b, _]) = devices([None, None], |builder, _| {
        let id = builder.ip_prefixes.next_id();
        builder.ip_prefixes.insert(
            id,
            IpPrefixData {
                prefix: "2001:db8:e::/64".parse().unwrap(),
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
    });
    let topology = holder.current().await.unwrap();
    assert!(
        reachable(&topology.get_device_by_id(&b).unwrap()),
        "the pool"
    );
}

#[tokio::test]
async fn a_second_wireguard_tunnel_between_the_same_two_is_refused() {
    let (holder, [a, _, c]) = devices([None, None], |_, _| {});
    let topology = holder.current().await.unwrap();
    let mut asked = input(a, c);
    asked.endpoint = Some("c.example.net".into());
    assert!(matches!(
        plan(&topology, &asked).await,
        Err(Error::TunnelExists(name)) if &*name == "WireGuard a – c"
    ));
}

/// The waiting end reached only over IPv6 without a name, the connecting end without an IPv6
/// tunnel endpoint (chateau-11, IPv4 over LTE): a name is asked.
#[tokio::test]
async fn an_ipv6_end_needs_a_name_for_an_end_without_ipv6() {
    let (holder, [a, b, _]) = devices([None, None], |builder, [_, b, _]| {
        global_ipv6_at_lo(builder, b)
    });
    let topology = holder.current().await.unwrap();
    assert!(matches!(
        plan(&topology, &input(a, b)).await,
        Err(Error::WireguardNeedsName { waiting, connecting })
            if &*waiting == "b" && &*connecting == "a"
    ));
}
