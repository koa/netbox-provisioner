//! Scope: Tests of `network_state::edges`; nothing else.
use super::*;
use crate::network_state::lsa::{Lsa, lsa_state};
use crate::topology::{
    Cable, CablePort, Device, Interface, IpAddressData, IpAddressId, PhysicalPortId, PortType,
    Topology, builder::TopologyBuilder,
};
use std::{str::FromStr, sync::Arc};

/// r1 (router ID 172.16.1.1) and r2 (172.16.1.2), `ether1` cabled to each other in
/// 172.17.1.0/30 with `ospf`; r2's `ether2` to a device without RouterOS.
struct Net {
    topology: Arc<Topology>,
    r1: DeviceId,
    r2: DeviceId,
}

fn address(builder: &mut TopologyBuilder, ip: &str) -> IpAddressId {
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

fn device(builder: &mut TopologyBuilder, name: &str, loopback: Option<&str>) -> DeviceId {
    let primary = loopback.map(|ip| address(builder, ip));
    let id = builder.devices.next_id();
    builder.devices.insert(
        id,
        Device {
            name: name.into(),
            has_routeros: primary.is_some(),
            primary_ip_v4: primary,
            loopback_ip: primary,
            ..Device::default()
        },
    );
    id
}

fn port(
    builder: &mut TopologyBuilder,
    device: DeviceId,
    name: &str,
    ip: Option<&str>,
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
            use_ospf: ip.is_some(),
            ..Interface::default()
        },
    );
    id
}

fn cable(builder: &mut TopologyBuilder, a: InterfaceId, b: InterfaceId) {
    let id = builder.cables.next_id();
    builder.cables.insert(
        id,
        Cable {
            port_a: Box::new([CablePort::Interface(a)]),
            port_b: Box::new([CablePort::Interface(b)]),
            kind: None,
        },
    );
}

impl Net {
    fn new() -> Self {
        let mut builder = TopologyBuilder::default();
        let r1 = device(&mut builder, "r1", Some("172.16.1.1/32"));
        let r2 = device(&mut builder, "r2", Some("172.16.1.2/32"));
        let customer = device(&mut builder, "printer", None);
        let e1 = port(&mut builder, r1, "ether1", Some("172.17.1.1/30"));
        let e2 = port(&mut builder, r2, "ether1", Some("172.17.1.2/30"));
        cable(&mut builder, e1, e2);
        let e3 = port(&mut builder, r2, "ether2", None);
        let e4 = port(&mut builder, customer, "ether1", None);
        cable(&mut builder, e3, e4);
        Net {
            topology: Arc::new(builder.build()),
            r1,
            r2,
        }
    }
    /// The states of the edges, the OSPF one first.
    fn states(&self, lsas: &[&[(&str, &str)]]) -> Vec<EdgeState> {
        let lsdb = lsas
            .iter()
            .filter_map(|fields| row(fields))
            .collect::<Lsdb>();
        let devices = [self.r1, self.r2].map(|id| self.topology.get_device_by_id(&id).unwrap());
        let mut edges = edges(&devices, &lsdb);
        edges.sort_by_key(|edge| edge.a);
        edges.into_iter().map(|edge| edge.state).collect()
    }
}

fn row(fields: &[(&str, &str)]) -> Option<Lsa> {
    Lsa::from_state(&lsa_state(fields))
}

fn router(
    version: &'static str,
    originator: &'static str,
    body: &'static str,
) -> [(&'static str, &'static str); 5] {
    [
        ("instance", version),
        ("type", "router"),
        ("originator", originator),
        ("id", originator),
        ("body", body),
    ]
}

const R1_V2: &str = "options=E\n    type=network id=172.17.1.1 data=172.17.1.1 metric=100\n";
const R2_V2: &str = "options=E\n    type=network id=172.17.1.1 data=172.17.1.2 metric=100\n";
const SEGMENT_V2: [(&str, &str); 5] = [
    ("instance", "default-v2"),
    ("type", "network"),
    ("originator", "172.16.1.1"),
    ("id", "172.17.1.1"),
    (
        "body",
        "netmask=255.255.255.252\n    router-id=172.16.1.1\n    router-id=172.16.1.2\n",
    ),
];
/// both name the DR r1 on the segment (the DR itself too, as on lab-np2)
const R_V3: &str = "options=V6|E|R\n    type=network iface-id=7 neighbor-iface-if=7 neighbor-router-id=172.16.1.1 metric=100\n";
const SEGMENT_V3: [(&str, &str); 5] = [
    ("instance", "default-v3"),
    ("type", "network"),
    ("originator", "172.16.1.1"),
    ("id", "0.0.0.7"),
    (
        "body",
        "options=V6|E|R\n    router-id=172.16.1.1\n    router-id=172.16.1.2\n",
    ),
];

#[test]
fn both_routers_on_the_segment_in_v2_and_v3_is_up() {
    let net = Net::new();
    let states = net.states(&[
        &router("default-v2", "172.16.1.1", R1_V2),
        &router("default-v2", "172.16.1.2", R2_V2),
        &SEGMENT_V2,
        &router("default-v3", "172.16.1.1", R_V3),
        &router("default-v3", "172.16.1.2", R_V3),
        &SEGMENT_V3,
    ]);
    // the customer's cable says nothing in OSPF
    assert_eq!(states, [EdgeState::Up, EdgeState::NotOspf]);
}

#[test]
fn up_in_v2_without_v3_neighbors_is_v3_down() {
    let net = Net::new();
    let states = net.states(&[
        &router("default-v2", "172.16.1.1", R1_V2),
        &router("default-v2", "172.16.1.2", R2_V2),
        &SEGMENT_V2,
    ]);
    assert_eq!(states[0], EdgeState::V3Down);
}

/// The far end went away: r1 has the network as a stub, no segment is left.
#[test]
fn a_stub_without_segment_is_down() {
    let net = Net::new();
    let states = net.states(&[
        &router(
            "default-v2",
            "172.16.1.1",
            "options=E\n    type=stub id=172.17.1.0 data=255.255.255.252 metric=100\n",
        ),
        &router("default-v2", "172.16.1.2", "options=E\n"),
    ]);
    assert_eq!(states[0], EdgeState::Down(DownReason::NoSegment));
}

/// r2 went away after it was DR: its network LSA lists both until it ages out, but r1 links
/// to it no more.
#[test]
fn a_segment_left_behind_doesnt_count() {
    let net = Net::new();
    let states = net.states(&[
        &router(
            "default-v2",
            "172.16.1.1",
            "options=E\n    type=stub id=172.17.1.0 data=255.255.255.252 metric=100\n",
        ),
        &router("default-v2", "172.16.1.2", R2_V2),
        &[
            ("instance", "default-v2"),
            ("type", "network"),
            ("originator", "172.16.1.2"),
            ("id", "172.17.1.2"),
            (
                "body",
                "netmask=255.255.255.252\n    router-id=172.16.1.1\n    router-id=172.16.1.2\n",
            ),
        ],
    ]);
    assert_eq!(states[0], EdgeState::Down(DownReason::NoSegment));
}

/// IPv6 off on r2: the v3 segment of an earlier time is left, r2 names no neighbor.
#[test]
fn a_v3_segment_left_behind_doesnt_count() {
    let net = Net::new();
    let states = net.states(&[
        &router("default-v2", "172.16.1.1", R1_V2),
        &router("default-v2", "172.16.1.2", R2_V2),
        &SEGMENT_V2,
        &router("default-v3", "172.16.1.1", R_V3),
        &router("default-v3", "172.16.1.2", "options=V6|E|R\n"),
        &SEGMENT_V3,
    ]);
    assert_eq!(states[0], EdgeState::V3Down);
}

#[test]
fn a_router_gone_from_the_area_is_named() {
    let net = Net::new();
    let states = net.states(&[&router("default-v2", "172.16.1.1", R1_V2)]);
    assert_eq!(
        states[0],
        EdgeState::Down(DownReason::RouterMissing(net.r2))
    );
}

/// r2 reaches the segment on another cable (a L2 segment over a switch), not this one.
#[test]
fn a_segment_without_one_of_the_routers_is_down() {
    let net = Net::new();
    let states = net.states(&[
        &router("default-v2", "172.16.1.1", R1_V2),
        &router("default-v2", "172.16.1.2", "options=E\n"),
        &[
            ("instance", "default-v2"),
            ("type", "network"),
            ("originator", "172.16.1.1"),
            ("id", "172.17.1.1"),
            (
                "body",
                "netmask=255.255.255.252\n    router-id=172.16.1.1\n    router-id=172.16.1.9\n",
            ),
        ],
    ]);
    assert_eq!(states[0], EdgeState::Down(DownReason::NotOnSegment(net.r2)));
}

/// Two hubs at two sites, each with a prefix of the group `intern` scoped to its site and a
/// cable with `ospf` from `ether2` to a switch of its own (sw-a, sw-b: two OSPF networks), and
/// a GRE tunnel with that group between `gre-b` of hub-a (172.16.1.1) and `gre-a` of hub-b
/// (172.16.2.1); `groups` false leaves the tunnel without groups. The devices: hub-a, hub-b,
/// sw-a, sw-b.
pub(in crate::network_state) fn two_sites(groups: bool) -> (Arc<Topology>, Vec<DeviceAccess>) {
    use crate::topology::{IpPrefixData, Scope, SiteData, TunnelData, TunnelEnd};
    let mut builder = TopologyBuilder::default();
    let mut site = |name: &str| {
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
    };
    let (site_a, site_b) = (site("A"), site("B"));
    let a = device(&mut builder, "hub-a", Some("172.16.1.1/32"));
    let b = device(&mut builder, "hub-b", Some("172.16.2.1/32"));
    builder.devices.get_mut(&a).unwrap().site = Some(site_a);
    builder.devices.get_mut(&b).unwrap().site = Some(site_b);
    for (net, site) in [("10.1.0.0/16", site_a), ("10.2.0.0/16", site_b)] {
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
                scope: Some(Scope::Site(site)),
                dhcp_lease_time: None,
                firewall: Default::default(),
                bgp_groups: Box::new(["intern".into()]),
            },
        );
    }
    let sw_a = device(&mut builder, "sw-a", Some("172.16.1.2/32"));
    let sw_b = device(&mut builder, "sw-b", Some("172.16.2.2/32"));
    builder.devices.get_mut(&sw_a).unwrap().site = Some(site_a);
    builder.devices.get_mut(&sw_b).unwrap().site = Some(site_b);
    for (hub, switch, net) in [(a, sw_a, "10.1.255"), (b, sw_b, "10.2.255")] {
        let at_hub = port(&mut builder, hub, "ether2", Some(&format!("{net}.0/31")));
        let at_switch = port(&mut builder, switch, "ether1", Some(&format!("{net}.1/31")));
        cable(&mut builder, at_hub, at_switch);
    }
    let at_a = port(&mut builder, a, "gre-b", Some("172.17.0.116/31"));
    let at_b = port(&mut builder, b, "gre-a", Some("172.17.0.117/31"));
    for interface in [at_a, at_b] {
        let interface = builder.interfaces.get_mut(&interface).unwrap();
        interface.external = None;
        interface.port_type = None;
        interface.use_ospf = false;
    }
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "hub-a – hub-b".into(),
            status: "active".into(),
            encapsulation: "gre".into(),
            ends: [at_a, at_b]
                .map(|interface| TunnelEnd {
                    interface: Some(interface),
                    role: "peer".into(),
                    ..Default::default()
                })
                .into(),
            bgp_groups: if groups {
                Box::new(["intern".into()])
            } else {
                Box::new([])
            },
            ..Default::default()
        },
    );
    let topology = Arc::new(builder.build());
    let devices = [a, b, sw_a, sw_b]
        .into_iter()
        .map(|id| topology.get_device_by_id(&id).unwrap())
        .collect();
    (topology, devices)
}

fn external(originator: &str, net: &str) -> Lsa {
    Lsa::External {
        originator: originator.parse().unwrap(),
        net: net.parse().unwrap(),
    }
}

/// A tunnel carries where each hub redistributes a route of the other's site it learned
/// over BGP (inside its prefixes of the tunnel's groups); a hub redistributing only its own
/// routes leaves it down, and without groups the LSDB can't tell.
#[test]
fn a_tunnel_carries_by_the_routes_each_end_redistributes() {
    let carries = |groups, lsas: Vec<Lsa>| {
        let (_topology, devices) = two_sites(groups);
        let edges = tunnel_edges(&devices, &lsas.into_iter().collect());
        assert_eq!(edges.len(), 1);
        assert_eq!(&*edges[0].encapsulation, "gre");
        edges[0].carries
    };
    let both = vec![
        external("172.16.1.1", "10.2.5.0/24"),
        external("172.16.2.1", "10.1.7.0/24"),
    ];
    assert_eq!(carries(true, both.clone()), Some(true));
    // hub-b redistributes its own network only: nothing of site A reaches it
    let one = vec![
        external("172.16.1.1", "10.2.5.0/24"),
        external("172.16.2.1", "10.2.9.0/24"),
    ];
    assert_eq!(carries(true, one), Some(false));
    assert_eq!(carries(true, Vec::new()), Some(false));
    assert_eq!(carries(false, both), None);
}

/// Each hub with its switch is an OSPF network of its own: the tunnel joins none.
#[test]
fn a_tunnel_joins_no_ospf_networks() {
    let (_topology, devices) = two_sites(true);
    let names = |ids: &std::collections::BTreeSet<DeviceId>| {
        let mut names = devices
            .iter()
            .filter(|device| ids.contains(&device.id()))
            .map(|device| device.name().to_string())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let mut networks = crate::network_state::read::networks(&devices)
        .iter()
        .map(names)
        .collect::<Vec<_>>();
    networks.sort();
    assert_eq!(networks, [["hub-a", "sw-a"], ["hub-b", "sw-b"]]);
}

/// r1 `ether5` and r2 `ether5` over a circuit with a way and one without: the edge carries the
/// circuit's way (as NetBox has it), the other none.
#[test]
fn a_cable_through_a_circuit_carries_its_way() {
    use crate::topology::{CircuitTermination, CircuitTerminationId};
    let mut builder = TopologyBuilder::default();
    let r1 = device(&mut builder, "r1", Some("172.16.1.1/32"));
    let r2 = device(&mut builder, "r2", Some("172.16.1.2/32"));
    let way: Box<[(i32, i32)]> = Box::new([(47_000_000, 8_000_000), (47_100_000, 8_100_000)]);
    let circuit = |builder: &mut TopologyBuilder, path: &[(i32, i32)]| {
        let [a, z]: [CircuitTerminationId; 2] =
            std::array::from_fn(|_| builder.circuit_terminations.next_id());
        for (end, peer) in [(a, z), (z, a)] {
            builder.circuit_terminations.insert(
                end,
                CircuitTermination {
                    circuit: "fiber".into(),
                    peer: Some(peer),
                    cable: None,
                    path: path.into(),
                },
            );
        }
        (a, z)
    };
    let with_way = circuit(&mut builder, &way);
    let without = circuit(&mut builder, &[]);
    for (number, (a, z)) in [(5, with_way), (6, without)] {
        let e1 = port(&mut builder, r1, &format!("ether{number}"), None);
        let e2 = port(&mut builder, r2, &format!("ether{number}"), None);
        for (port, end) in [(e1, a), (e2, z)] {
            let id = builder.cables.next_id();
            builder.cables.insert(
                id,
                Cable {
                    port_a: Box::new([CablePort::Interface(port)]),
                    port_b: Box::new([CablePort::CircuitTermination(end)]),
                    kind: None,
                },
            );
        }
    }
    let topology = Arc::new(builder.build());
    let devices = [r1, r2].map(|id| topology.get_device_by_id(&id).unwrap());
    let mut edges = edges(&devices, &Lsdb::default());
    edges.sort_by_key(|edge| edge.a);
    assert_eq!(edges.len(), 2);
    assert_eq!(&*edges[0].paths, &[way]);
    assert!(edges[1].paths.is_empty());
}

/// What the cable-editor writes into `geo_path` (GeoJSON, longitude first) becomes the way; what
/// isn't a `LineString` of at least two valid points none.
#[test]
fn a_circuit_s_way_is_read_from_geojson() {
    use crate::topology::fetch::geo_path;
    let line = serde_json::json!({
        "type": "LineString",
        "coordinates": [[8.8449, 47.4396], [8.85, 47.44]],
    });
    assert_eq!(
        &*geo_path(Some(&line)),
        &[(47_439_600, 8_844_900), (47_440_000, 8_850_000)]
    );
    for wrong in [
        serde_json::json!({"type": "Point", "coordinates": [8.8, 47.4]}),
        serde_json::json!({"type": "LineString", "coordinates": [[8.8, 47.4]]}),
        serde_json::json!({"type": "LineString", "coordinates": [[8.8, 147.4], [8.8, 47.4]]}),
        serde_json::json!("nonsense"),
    ] {
        assert!(geo_path(Some(&wrong)).is_empty(), "{wrong}");
    }
    assert!(geo_path(None).is_empty());
}
