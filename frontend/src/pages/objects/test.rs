//! Scope: Tests of the objects' list filters (`objects::matches`, `keep_connection`).
use super::{ConnectionFilter, keep_connection, matches};
use crate::{
    graphql::authenticated::{
        objects::{ConnectionKind as Kind, ConnectionObject},
        types::{DeviceRef, InterfaceRef},
    },
    routes::ConnectionKind,
};

fn port(device: &str, name: &str) -> InterfaceRef {
    InterfaceRef {
        id: 1,
        name: name.into(),
        device: DeviceRef {
            id: 1,
            name: device.into(),
            site: Some(1),
        },
    }
}

fn connection(kind: Kind, a: &str, b: Option<&str>) -> ConnectionObject {
    ConnectionObject {
        kind,
        id: 12,
        name: None,
        a: port(a, "ether1"),
        b: b.map(|b| port(b, "ether2")),
        cable_type: Some("cat6".into()),
        encapsulation: None,
        status: None,
    }
}

#[test]
fn an_empty_search_finds_everything_and_case_is_aside() {
    assert!(matches("", &[]));
    assert!(matches(" KUNDE ", &["lab-kunde-301"]));
    assert!(!matches("gast", &["lab-kunde-301"]));
}

#[test]
fn connections_filter_by_kind_and_their_ends() {
    let cable = connection(Kind::Cable, "lab-hex", Some("lab-crs226"));
    let link = connection(Kind::Link, "lab-sxt-a", Some("lab-sxt-b"));
    let all = |kind, q: &str| {
        [&cable, &link]
            .into_iter()
            .filter(|c| {
                keep_connection(
                    c,
                    &ConnectionFilter {
                        kind,
                        q: q.into(),
                        problems: false,
                    },
                )
            })
            .count()
    };
    assert_eq!(all(None, ""), 2);
    assert_eq!(all(Some(ConnectionKind::Cable), ""), 1);
    assert_eq!(all(None, "crs226"), 1);
    assert_eq!(all(None, "cat6"), 2);
    assert_eq!(all(Some(ConnectionKind::Tunnel), ""), 0);
}

/// A connection's state is the LSDB's edge between its two ends, either way round; without an
/// edge or a far end there is none, and only a link down counts as a problem.
#[test]
fn a_connection_takes_the_state_of_the_edge_between_its_ends() {
    use super::{connection_state, is_problem, link_key};
    use crate::graphql::authenticated::network_map::MapEdgeState;
    let mut cable = connection(Kind::Cable, "lab-hex", Some("lab-crs226"));
    cable.a.id = 15;
    if let Some(b) = cable.b.as_mut() {
        b.id = 7;
    }
    let states = [(link_key(15, 7), MapEdgeState::V3Down)]
        .into_iter()
        .collect();
    assert_eq!(
        connection_state(&cable, &states),
        Some(MapEdgeState::V3Down)
    );
    assert!(is_problem(connection_state(&cable, &states)));
    let outside = connection(Kind::Tunnel, "lab-hex", None);
    assert_eq!(connection_state(&outside, &states), None);
    assert!(!is_problem(None));
    assert!(!is_problem(Some(MapEdgeState::NotOspf)));
}
