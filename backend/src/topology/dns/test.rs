//! Scope: Tests of which routers back up DNS in an OSPF network; not their setup.
use crate::topology::{
    Device, DeviceId, Interface, InterfaceId, IpAddressData, IpAddressId, PhysicalPortId, PortType,
    Topology, builder::TopologyBuilder,
};
use std::{net::IpAddr, str::FromStr, sync::Arc};

pub(crate) fn address(builder: &mut TopologyBuilder, ip: &str) -> IpAddressId {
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

/// A RouterOS device with a loopback (and an IPv6 one with `lo6`).
pub(crate) fn router(
    builder: &mut TopologyBuilder,
    name: &str,
    loopback: &str,
    dns_servers: &[&str],
) -> DeviceId {
    let primary = address(builder, loopback);
    let id = builder.devices.next_id();
    builder.devices.insert(
        id,
        Device {
            name: name.into(),
            has_routeros: true,
            primary_ip_v4: Some(primary),
            loopback_ip: Some(primary),
            dns_servers: dns_servers.iter().map(|ip| ip.parse().unwrap()).collect(),
            ..Device::default()
        },
    );
    id
}

/// A port with `ip` in an OSPF network, tagged `internet` where asked.
pub(crate) fn port(
    builder: &mut TopologyBuilder,
    device: DeviceId,
    name: &str,
    ip: Option<&str>,
    internet: bool,
) -> InterfaceId {
    let ips = ip.map(|ip| address(builder, ip)).into_iter().collect();
    let id = builder.interfaces.next_id();
    builder.interfaces.insert(
        id,
        Interface {
            name: name.into(),
            device,
            external: PhysicalPortId::from_str(name).ok(),
            port_type: Some(PortType::Ethernet),
            ips,
            use_ospf: ip.is_some() && !internet,
            internet,
            ..Interface::default()
        },
    );
    id
}

/// One local network of three routers (`r-ospf` has no uplink, `r-a` and `r-b` have one) in
/// 172.17.1.0/24, and `r-far`, with internet access too, in another one (a VPN away).
pub(crate) struct Net {
    pub topology: Arc<Topology>,
    pub plain: DeviceId,
    pub a: DeviceId,
    pub b: DeviceId,
    pub far: DeviceId,
}

pub(crate) fn net(context: &[&str]) -> Net {
    let mut builder = TopologyBuilder::default();
    let plain = router(&mut builder, "r-ospf", "172.16.1.1/32", context);
    let a = router(&mut builder, "r-a", "172.16.1.2/32", context);
    let b = router(&mut builder, "r-b", "172.16.1.3/32", context);
    let far = router(&mut builder, "r-far", "172.16.9.1/32", context);
    for (device, ip) in [
        (plain, "172.17.1.1/24"),
        (a, "172.17.1.2/24"),
        (b, "172.17.1.3/24"),
    ] {
        port(&mut builder, device, "ether1", Some(ip), false);
    }
    port(&mut builder, far, "ether1", Some("172.17.9.1/24"), false);
    for device in [a, b, far] {
        port(&mut builder, device, "ether2", None, true);
    }
    Net {
        topology: Arc::new(builder.build()),
        plain,
        a,
        b,
        far,
    }
}

fn ips(addresses: &[&str]) -> Vec<IpAddr> {
    addresses.iter().map(|ip| ip.parse().unwrap()).collect()
}

#[test]
fn only_a_router_with_an_internet_interface_has_internet() {
    let net = net(&[]);
    let has = |id| net.topology.get_device_by_id(&id).unwrap().has_internet();
    assert!(!has(net.plain));
    assert!(has(net.a) && has(net.b) && has(net.far));
}

/// The backup is the internet routers of the one OSPF network, by name, itself among them; the
/// one in another network (behind a VPN) is none.
#[test]
fn the_backup_is_the_internet_routers_of_the_ospf_network() {
    let net = net(&[]);
    let resolvers = |id| {
        net.topology
            .get_device_by_id(&id)
            .unwrap()
            .internet_resolvers()
    };
    let expected = ips(&["172.16.1.2", "172.16.1.3"]);
    assert_eq!(&*resolvers(net.plain), &expected[..]);
    assert_eq!(&*resolvers(net.a), &expected[..]);
    assert_eq!(&*resolvers(net.far), &ips(&["172.16.9.1"])[..]);
}

/// The clients get the context's servers first, the backup behind them, none twice.
#[test]
fn clients_get_the_context_first_and_the_backup_behind() {
    let net = net(&["172.31.88.2", "172.16.1.3"]);
    let clients = net
        .topology
        .get_device_by_id(&net.plain)
        .unwrap()
        .client_dns_servers();
    assert_eq!(
        &*clients,
        &ips(&["172.31.88.2", "172.16.1.3", "172.16.1.2"])[..]
    );
}
