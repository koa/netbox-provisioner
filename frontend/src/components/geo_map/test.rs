//! Scope: Tests of what the map of the sites shows of the network's state; nothing else.
use super::summary::*;
use crate::graphql::authenticated::{
    network_map::{MapEdge, MapEdgeKind, MapEdgeState, MapNode, NetworkState as State, NodeState},
    types::{DeviceRef, InterfaceRef},
};

fn device(id: i32, site: i32) -> DeviceRef {
    DeviceRef {
        id,
        name: format!("d{id}"),
        site: Some(site),
    }
}

fn node(id: i32, site: i32, state: NodeState) -> MapNode {
    MapNode {
        device: device(id, site),
        routeros: true,
        state,
        site_name: Some(format!("S{site}")),
        position: None,
    }
}

fn edge(a: (i32, i32), b: (i32, i32), kind: MapEdgeKind, state: MapEdgeState) -> MapEdge {
    let port = |(id, site): (i32, i32)| InterfaceRef {
        id,
        name: "e1".into(),
        device: device(id, site),
    };
    MapEdge {
        kind,
        a: port(a),
        b: port(b),
        state,
        reason: None,
        reason_device: None,
        encapsulation: None,
        circuit_paths: Vec::new(),
    }
}

fn state(nodes: Vec<MapNode>, edges: Vec<MapEdge>) -> State {
    State {
        read_from: None,
        also_read_from: Vec::new(),
        age: 0,
        error: None,
        outside: 0,
        outside_at: vec![],
        rollout: vec![],
        nodes,
        edges,
    }
}

#[test]
fn a_site_is_as_bad_as_its_worst_device_or_link_inside() {
    let (sites, links) = summarize(&state(
        vec![
            node(1, 10, NodeState::Reached),
            node(2, 10, NodeState::Reached),
            node(3, 20, NodeState::Reached),
            node(4, 20, NodeState::Missing),
            node(5, 30, NodeState::NotOspf),
        ],
        vec![edge(
            (1, 10),
            (2, 10),
            MapEdgeKind::Cable,
            MapEdgeState::V3Down,
        )],
    ));
    assert!(links.is_empty());
    assert_eq!(sites[&10].health, Health::Degraded);
    assert_eq!(
        sites[&10].problems,
        vec![(Health::Degraded, "d1 e1 – d2 e1".into())]
    );
    assert_eq!(sites[&20].health, Health::Down);
    assert_eq!(sites[&20].problems, vec![(Health::Down, "d4".into())]);
    assert_eq!(sites[&20].devices, 2);
    assert_eq!(sites[&30].health, Health::Unknown);
    assert_eq!(sites[&30].name, "S30");
}

#[test]
fn the_links_between_two_sites_are_one_line_as_bad_as_the_worst() {
    let (sites, links) = summarize(&state(
        vec![
            node(1, 10, NodeState::Reached),
            node(2, 20, NodeState::Reached),
            node(3, 20, NodeState::Reached),
            node(4, 30, NodeState::Reached),
        ],
        vec![
            edge((2, 20), (1, 10), MapEdgeKind::Radio, MapEdgeState::Up),
            edge((3, 20), (1, 10), MapEdgeKind::Radio, MapEdgeState::Down),
            edge((3, 20), (4, 30), MapEdgeKind::Tunnel, MapEdgeState::Up),
        ],
    ));
    // a link between sites leaves the sites themselves as they are
    assert_eq!(sites[&10].health, Health::Up);
    assert_eq!(links.len(), 2);
    let (first, second) = (&links[0], &links[1]);
    assert_eq!((first.a, first.b), (10, 20));
    assert_eq!(first.health, Health::Down);
    assert!(first.radio && !first.tunnel);
    assert_eq!(first.links[0], (Health::Down, "d3 e1 – d1 e1".into()));
    assert_eq!((second.a, second.b), (20, 30));
    assert!(second.tunnel && !second.radio);
    assert_eq!(second.health, Health::Up);
}

#[test]
fn a_device_without_a_site_is_on_no_point() {
    let mut lone = node(9, 0, NodeState::Missing);
    lone.device.site = None;
    let (sites, links) = summarize(&state(
        vec![node(1, 10, NodeState::Reached), lone],
        vec![edge(
            (1, 10),
            (9, 0),
            MapEdgeKind::Cable,
            MapEdgeState::Down,
        )],
    ));
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[&10].health, Health::Up);
    assert!(links.is_empty());
}

#[test]
fn a_link_through_a_circuit_follows_its_way_turned_toward_the_sites() {
    use crate::graphql::authenticated::network_map::GeoPoint;
    let way = |points: &[(f64, f64)]| {
        points
            .iter()
            .map(|&(latitude, longitude)| GeoPoint {
                latitude,
                longitude,
            })
            .collect::<Vec<_>>()
    };
    let mut through = edge((2, 20), (1, 10), MapEdgeKind::Cable, MapEdgeState::Up);
    // NetBox has the circuits from site 10's side (Z at 20), the edge runs from 20 to 10
    through.circuit_paths = vec![
        way(&[(1.0, 1.0), (1.5, 1.5)]),
        way(&[(0.1, 0.1), (0.9, 0.9)]),
    ];
    let straight = edge((3, 20), (1, 10), MapEdgeKind::Cable, MapEdgeState::Up);
    let (_, links) = summarize(&state(
        vec![
            node(1, 10, NodeState::Reached),
            node(2, 20, NodeState::Reached),
            node(3, 20, NodeState::Reached),
        ],
        vec![through, straight],
    ));
    let route = &links[0].routes;
    assert_eq!(route.len(), 1, "the straight link adds no way");
    // from site 10 (a): the way at 0.1 first, then the one at 1.0
    assert_eq!(route[0][0][0], (0.1, 0.1));
    let points = route_points((0.0, 0.0), (2.0, 2.0), &route[0]);
    assert_eq!(
        points,
        vec![
            (0.0, 0.0),
            (0.1, 0.1),
            (0.9, 0.9),
            (1.0, 1.0),
            (1.5, 1.5),
            (2.0, 2.0)
        ]
    );
    // a way NetBox has the other way round is turned
    let turned = route_points((0.0, 0.0), (2.0, 2.0), &[vec![(1.5, 1.5), (1.0, 1.0)]]);
    assert_eq!(turned, vec![(0.0, 0.0), (1.0, 1.0), (1.5, 1.5), (2.0, 2.0)]);
}
