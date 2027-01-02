//! Scope: Tests of `graphql::resident::live`; nothing else.
use super::{behind, joined, learned_at, plugged_in, way_out};
use crate::device::metrics::{BridgeHost, Capsman, Lease, WlanClient};
use crate::{
    device::neighbors::SeenNeighbor,
    topology::{
        VlanId,
        access::device::DeviceAccess,
        findings::{DeviceRef, InterfaceRef},
        management::ManagementTree,
    },
};
use std::{str::FromStr, time::Duration};

fn mac(text: &str) -> mikrotik_model::MacAddress {
    mikrotik_model::MacAddress::from_str(text).expect("a MAC")
}

fn client(address: &str, ssid: &str) -> WlanClient {
    WlanClient {
        mac_address: mac(address),
        interface: "wifi1".into(),
        ssid: ssid.into(),
        ap: "lab-wap".into(),
        capsman: Capsman::Wifi,
        rx_bytes: 0,
        tx_bytes: 0,
        rx_packets: 0,
        tx_packets: 0,
        signal: -60,
        signal_to_noise: None,
        uptime: Duration::ZERO,
        band: None,
    }
}

fn lease(address: &str, mac_text: &str, hostname: Option<&str>) -> Lease {
    Lease {
        server: "dhcp-vlan104".into(),
        address: address.parse().expect("an address"),
        mac_address: mac(mac_text),
        hostname: hostname.map(Box::from),
    }
}

/// A lease and a WLAN client with one MAC are one device; a client without lease comes last,
/// the leases by address; a host name padded with NULs ends at them.
#[test]
fn leases_and_clients_join_by_mac() {
    let devices = joined(
        &[
            lease("192.168.104.20", "02:00:00:00:00:02", Some("tablet\0\0")),
            lease("192.168.104.3", "02:00:00:00:00:01", None),
        ],
        &[
            client("02:00:00:00:00:02", "lab-wlan"),
            client("02:00:00:00:00:09", "lab-wlan"),
        ],
    );
    let addresses = devices
        .iter()
        .map(|device| device.address.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(
        addresses,
        [Some("192.168.104.3"), Some("192.168.104.20"), None]
    );
    assert_eq!(devices[1].hostname.as_deref(), Some("tablet"));
    assert!(devices[1].wlan.is_some());
    assert!(devices[0].wlan.is_none());
    assert!(devices[2].wlan.is_some());
}

fn seen(device: u32, port: Option<u32>) -> SeenNeighbor {
    let device_ref = DeviceRef {
        id: device,
        name: format!("device {device}").into(),
        site: Some(1),
    };
    SeenNeighbor {
        identity: device_ref.name.clone(),
        interface_name: "ether2".into(),
        board: "cAP ax".into(),
        device: Some(device_ref.clone()),
        interface: port.map(|id| InterfaceRef {
            id,
            name: "ether2".into(),
            device: device_ref,
        }),
    }
}

/// The router seeing the device at another NetBox port than its Anschluss names that port;
/// at its Anschluss, at a port NetBox doesn't have, or only another device: nothing.
#[test]
fn the_port_the_router_sees_the_device_at() {
    let other = seen(7, Some(71));
    assert_eq!(
        plugged_in(6, 61, &[other.clone(), seen(6, Some(62))]).map(|port| port.id),
        Some(62)
    );
    assert_eq!(plugged_in(6, 61, &[seen(6, Some(61))]), None);
    assert_eq!(plugged_in(6, 61, &[seen(6, None)]), None);
    assert_eq!(plugged_in(6, 61, &[other]), None);
}

fn host(mac_text: &str, port: &str, default_name: Option<&str>) -> BridgeHost {
    BridgeHost {
        mac_address: mac(mac_text),
        port: port.into(),
        default_name: default_name.map(Box::from),
    }
}

/// Behind a port are the leases whose MAC the bridge learned there, by the port's own or its
/// default name (NetBox's); a MAC learned elsewhere or without lease isn't.
#[test]
fn the_leases_behind_a_port() {
    let hosts = [
        host("02:00:00:00:00:01", "e03-wohnung", Some("ether3")),
        host("02:00:00:00:00:02", "e04-buero", Some("ether4")),
        host("02:00:00:00:00:03", "e03-wohnung", Some("ether3")),
    ];
    let leases = [
        lease("192.168.104.20", "02:00:00:00:00:01", Some("laptop")),
        lease("192.168.104.21", "02:00:00:00:00:02", None),
    ];
    let devices = behind("ether3", &hosts, &leases);
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].address.as_deref(), Some("192.168.104.20"));
    assert_eq!(devices[0].hostname.as_deref(), Some("laptop"));
    assert_eq!(behind("e04-buero", &hosts, &leases).len(), 1);
    assert!(behind("ether5", &hosts, &leases).is_empty());
}

/// In the stored export, every network with a router handing out its addresses has a way out
/// to a router with an uplink, each router the parent of the one before; one of them announces
/// the default route without a port tagged `internet`.
#[test]
fn every_network_s_way_ends_at_an_uplink() {
    let topology = crate::topology::test::example_topology();
    let tree = ManagementTree::of(&topology, topology.management_proxy());
    let ways = topology
        .list_vlans()
        .filter_map(|vlan| way_out(&tree, &vlan))
        .collect::<Vec<_>>();
    assert!(!ways.is_empty());
    let without = ways
        .iter()
        .filter(|way| way.uplink.is_none())
        .map(|way| way.network)
        .collect::<Vec<_>>();
    assert_eq!(without, Vec::<VlanId>::new());
    for way in &ways {
        for pair in way.routers.windows(2) {
            assert_eq!(tree.parent(pair[0].id()), Some(pair[1].id()));
        }
        assert_eq!(
            way.uplink.as_ref().map(DeviceAccess::id),
            way.routers.last().map(DeviceAccess::id)
        );
    }
}

/// A client plugs in where a switch learned its MAC at a port whose cable leads to no RouterOS
/// device: r1's free ether5, not r2's ether1, the link to r1 the MAC came over; learned only on
/// links it has no port.
#[test]
fn a_client_is_plugged_in_where_no_router_is_behind() {
    let net = crate::topology::interfaces::test::Net::new();
    let (r1, r2) = (net.r1, net.r2);
    let topology = std::sync::Arc::new(net.builder.build());
    let device = |id| topology.get_device_by_id(&id).expect("a router");
    let client = "02:00:00:00:00:07";
    let hosts = [
        (device(r2), host(client, "e01-r1", Some("ether1"))),
        (device(r1), host(client, "e05", Some("ether5"))),
    ];
    let port = learned_at(&mac(client).to_string(), &hosts).expect("a port");
    assert_eq!((&*port.device.name, &*port.name), ("r1", "ether5"));
    assert!(learned_at(&mac(client).to_string(), &hosts[..1]).is_none());
    assert!(learned_at("02:00:00:00:00:08", &hosts).is_none());
}
