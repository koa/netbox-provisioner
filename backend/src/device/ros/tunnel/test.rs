use super::misplaced;
use crate::device::ros::{SetupError, ipsec, wireguard};
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpAddressId, PhysicalPortId, TopologyHolder,
    TunnelData, TunnelEnd, builder::TopologyBuilder,
};

/// Two routers `a` and `b`, each with `lo` holding `loopbacks` (the same for both but the
/// last group: `2001:db8:a::1`, `2001:db8:b::1`), and a tunnel of `encapsulation` between
/// `a`'s interface `at_a` and `b`'s `tun-a`, with no `outside_ip` and, at `b`, the
/// `endpoint` given. `at_a` named `lo` is `a`'s loopback itself, `ether2` a port.
fn routers(
    encapsulation: &str,
    loopbacks: &[&str],
    at_a: &str,
    endpoint: Option<&str>,
) -> (TopologyHolder, DeviceId, DeviceId) {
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
    let mut address = |ip: String| {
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
    let mut ips = |device: &str| -> Box<[IpAddressId]> {
        loopbacks
            .iter()
            .map(|loopback| address(loopback.replace('X', device)))
            .collect()
    };
    let lo_a = ips("a");
    let lo_b = ips("b");
    let mut interface = |device, name: &str, ips: Box<[IpAddressId]>| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ips,
                external: (name == "ether2").then_some(PhysicalPortId::Ethernet(2)),
                ..Default::default()
            },
        );
        id
    };
    let lo_at_a = interface(devices[0], "lo", lo_a);
    interface(devices[1], "lo", lo_b);
    let at_a = if at_a == "lo" {
        lo_at_a
    } else {
        interface(devices[0], at_a, Box::new([]))
    };
    let at_b = interface(devices[1], "tun-a", Box::new([]));
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "a – b".into(),
            status: "active".into(),
            encapsulation: encapsulation.into(),
            tunnel_id: Some(13300),
            ends: Box::new([
                TunnelEnd {
                    interface: Some(at_a),
                    role: "peer".into(),
                    ..Default::default()
                },
                TunnelEnd {
                    interface: Some(at_b),
                    role: "peer".into(),
                    endpoint: endpoint.map(Into::into),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        },
    );
    (builder.into(), devices[0], devices[1])
}

/// Without `outside_ip` GRE runs between the global IPv6 at each `lo`; a ULA or an IPv4 there
/// doesn't count, two global ones leave the choice to `outside_ip`.
#[tokio::test]
async fn gre_runs_from_the_loopback_without_outside_ip() {
    let (topology, a, _) = routers(
        "gre",
        &["10.0.0.1/32", "fd00::X/128", "2001:db8:X::1/128"],
        "tun-b",
        None,
    );
    let a = topology.devices_by_id(a).await.unwrap();
    let ends = ipsec::ends_at(&a);
    assert_eq!(ends[0].local, Some("2001:db8:a::1".parse().unwrap()));
    assert_eq!(ends[0].remote, Some("2001:db8:b::1".parse().unwrap()));
    let (topology, a, _) = routers(
        "gre",
        &["2001:db8:X::1/128", "2001:db8:X::2/128"],
        "tun-b",
        None,
    );
    let a = topology.devices_by_id(a).await.unwrap();
    assert_eq!(ipsec::ends_at(&a)[0].local, None);
}

/// A WireGuard end with nothing else to reach the other at takes the other's loopback; one
/// with a name keeps it.
#[tokio::test]
async fn wireguard_takes_the_loopback_where_nothing_else_is() {
    let (topology, a, _) = routers("wireguard", &["2001:db8:X::1/128"], "tun-b", None);
    let a = topology.devices_by_id(a).await.unwrap();
    let ends = wireguard::ends_at(&a);
    assert_eq!(
        ends[0].other.as_ref().unwrap().endpoint.as_deref(),
        Some("2001:db8:b::1")
    );
    let (topology, a, _) = routers(
        "wireguard",
        &["2001:db8:X::1/128"],
        "tun-b",
        Some("b.example.net"),
    );
    let a = topology.devices_by_id(a).await.unwrap();
    let ends = wireguard::ends_at(&a);
    assert_eq!(
        ends[0].other.as_ref().unwrap().endpoint.as_deref(),
        Some("b.example.net")
    );
}

/// A tunnel ending at `lo` or a port fails the device and is no tunnel end: `lo` would become
/// a GRE6 interface named `lo`.
#[tokio::test]
async fn a_tunnel_at_lo_or_a_port_fails() {
    for (encapsulation, at) in [("gre", "lo"), ("wireguard", "lo"), ("gre", "ether2")] {
        let (topology, a, b) = routers(encapsulation, &["2001:db8:X::1/128"], at, None);
        let a = topology.devices_by_id(a).await.unwrap();
        assert!(
            matches!(
                misplaced(&a),
                Some(SetupError::TunnelAtWrongInterface { ref tunnel, ref interface })
                    if &**interface == at && &**tunnel == "a – b"
            ),
            "{encapsulation} at {at}"
        );
        assert!(ipsec::ends_at(&a).is_empty() && wireguard::ends_at(&a).is_empty());
        // the other end is fine
        let b = topology.devices_by_id(b).await.unwrap();
        assert!(misplaced(&b).is_none());
    }
}
