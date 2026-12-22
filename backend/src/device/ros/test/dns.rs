//! Scope: Tests of the DNS servers a device asks and hands out (`setup_dns`) with the routers
//! with internet access of its OSPF network as the backup; not the firewall around them.
use crate::{
    device::ros::BaseDeviceDataTarget,
    topology::dns::test::{Net, net},
};
use ipnet::Ipv4Net;
use std::net::{IpAddr, Ipv4Addr};

fn v4(ips: &[&str]) -> Vec<Ipv4Addr> {
    ips.iter().map(|ip| ip.parse().unwrap()).collect()
}

/// The device's DNS setup, with a DHCP network behind its first port (gateway `gateway`) as the
/// DHCP setup makes it: the gateway is the network's DNS server first.
fn setup(net: &Net, device: crate::topology::DeviceId, gateway: &str) -> BaseDeviceDataTarget {
    let device = net.topology.get_device_by_id(&device).unwrap();
    let mut target = BaseDeviceDataTarget::new(b"RB750Gr3").unwrap();
    let network: Ipv4Net = "10.0.40.0/24".parse().unwrap();
    let entry = &mut target.dhcp_v_4_server_network.entry(network).or_default().0;
    entry.dns_server = Box::new([gateway.parse().unwrap()]);
    target.setup_dns(&device);
    target
}

fn dhcp_dns(target: &BaseDeviceDataTarget) -> Vec<Ipv4Addr> {
    target
        .dhcp_v_4_server_network
        .values()
        .next()
        .unwrap()
        .0
        .dns_server
        .to_vec()
}

fn asked(target: &BaseDeviceDataTarget) -> Vec<IpAddr> {
    target.dns.servers.to_vec()
}

fn ips(addresses: &[&str]) -> Vec<IpAddr> {
    addresses.iter().map(|ip| ip.parse().unwrap()).collect()
}

/// With the context's servers a router without internet access asks them and, behind them, the
/// routers with internet access of its network, and hands out the same; it resolves for nobody.
#[test]
fn a_router_asks_and_hands_out_the_context_and_the_internet_routers_behind_it() {
    let net = net(&["172.31.88.2"]);
    let target = setup(&net, net.plain, "10.0.40.1");
    let backup = ["172.31.88.2", "172.16.1.2", "172.16.1.3"];
    assert_eq!(asked(&target), ips(&backup));
    assert_eq!(dhcp_dns(&target), v4(&backup));
    assert!(!target.dns.allow_remote_requests);
}

/// A router with internet access answers for the others, asks the context's servers and its
/// uplink's (not the other internet routers: they would ask each other), and hands out the
/// context and every internet router of its network, itself among them.
#[test]
fn a_router_with_internet_answers_and_asks_no_other_internet_router() {
    let net = net(&["172.31.88.2"]);
    let target = setup(&net, net.a, "10.0.40.1");
    assert_eq!(asked(&target), ips(&["172.31.88.2"]));
    assert_eq!(
        dhcp_dns(&target),
        v4(&["172.31.88.2", "172.16.1.2", "172.16.1.3"])
    );
    assert!(target.dns.allow_remote_requests);
}

/// Without a context a DHCP network names the router itself first, the internet routers behind;
/// the router answers it, and asks the internet routers where it has no uplink of its own.
#[test]
fn without_a_context_the_router_itself_comes_first() {
    let net = net(&[]);
    let target = setup(&net, net.plain, "10.0.40.1");
    assert_eq!(
        dhcp_dns(&target),
        v4(&["10.0.40.1", "172.16.1.2", "172.16.1.3"])
    );
    assert!(target.dns.allow_remote_requests);
    assert_eq!(asked(&target), ips(&["172.16.1.2", "172.16.1.3"]));
}

/// A router with internet access keeps what its uplink gives; the others of its network are
/// only handed out.
#[test]
fn without_a_context_a_router_with_internet_asks_nobody_and_answers() {
    let net = net(&[]);
    let target = setup(&net, net.b, "10.0.40.1");
    assert!(asked(&target).is_empty());
    assert_eq!(
        dhcp_dns(&target),
        v4(&["10.0.40.1", "172.16.1.2", "172.16.1.3"])
    );
    assert!(target.dns.allow_remote_requests);
}

/// A router with internet access without a DHCP server answers all the same, and a router without
/// either asks the backup but resolves for nobody.
#[test]
fn a_router_without_dhcp_server() {
    let net = net(&[]);
    for (device, answers, asks) in [
        (net.a, true, vec![]),
        (net.plain, false, ips(&["172.16.1.2", "172.16.1.3"])),
        // another network: no internet router there but itself
        (net.far, true, vec![]),
    ] {
        let device = net.topology.get_device_by_id(&device).unwrap();
        let mut target = BaseDeviceDataTarget::new(b"RB750Gr3").unwrap();
        target.setup_dns(&device);
        assert_eq!(
            target.dns.allow_remote_requests,
            answers,
            "{}",
            device.name()
        );
        assert_eq!(asked(&target), asks, "{}", device.name());
    }
}

/// The router of another OSPF network (a VPN away) is nobody's backup.
#[test]
fn a_router_of_another_network_is_no_backup() {
    let net = net(&["172.31.88.2"]);
    let target = setup(&net, net.far, "10.0.40.1");
    assert_eq!(dhcp_dns(&target), v4(&["172.31.88.2", "172.16.9.1"]));
    let target = setup(&net, net.plain, "10.0.40.1");
    assert!(!dhcp_dns(&target).contains(&"172.16.9.1".parse().unwrap()));
}
