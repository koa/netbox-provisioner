//! Scope: What the map of the sites shows of the network's state: each site's overall state
//! and the links between sites; not drawing them (`geo_map`).
//!
//! From the same `networkState` as the network map: a site is as bad as its worst device or
//! link inside it, a link between two sites as bad as the worst of the links joining them.
use crate::graphql::authenticated::network_map::{
    MapEdge, MapEdgeKind, MapEdgeState, NetworkState as State, NodeState,
};
use std::collections::BTreeMap;

/// How a site or a link between sites stands, the worst last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    /// nothing of it runs OSPF, or the state is unknown
    Unknown,
    Up,
    /// OSPFv3 down or a device the others don't reach
    Degraded,
    Down,
}

impl Health {
    /// The CSS class of its colour (`.geo-site`, `.geo-link`).
    pub fn class(self) -> &'static str {
        match self {
            Health::Unknown => "unknown",
            Health::Up => "up",
            Health::Degraded => "degraded",
            Health::Down => "down",
        }
    }
}

fn node_health(state: &NodeState) -> Health {
    match state {
        NodeState::Reached => Health::Up,
        NodeState::Isolated => Health::Degraded,
        NodeState::Missing => Health::Down,
        NodeState::NotOspf | NodeState::Other => Health::Unknown,
    }
}

fn edge_health(state: MapEdgeState) -> Health {
    match state {
        MapEdgeState::Up => Health::Up,
        MapEdgeState::V3Down => Health::Degraded,
        MapEdgeState::Down => Health::Down,
        MapEdgeState::NotOspf | MapEdgeState::Unknown | MapEdgeState::Other => Health::Unknown,
    }
}

/// A site as the map of the sites shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteSummary {
    pub name: String,
    pub health: Health,
    pub devices: usize,
    /// its devices and links inside it that aren't up, by name, the worst first
    pub problems: Vec<(Health, String)>,
}

/// The links between two sites (`a` < `b`), drawn as one line.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteLink {
    pub a: i32,
    pub b: i32,
    pub health: Health,
    /// every link is a radio link / a tunnel (its dashes)
    pub radio: bool,
    pub tunnel: bool,
    /// each link, `device port – device port`, with its health
    pub links: Vec<(Health, String)>,
    /// the ways on the ground of the links through circuits with one (`geo_path`), each the
    /// circuits' ways in their order from `a` to `b`, each way as NetBox has it; one per
    /// different way, none: a straight line
    pub routes: Vec<Vec<Vec<(f64, f64)>>>,
}

/// The sites of `state`'s devices (by site id) and the links between them.
pub fn summarize(state: &State) -> (BTreeMap<i32, SiteSummary>, Vec<SiteLink>) {
    let mut sites = BTreeMap::<i32, SiteSummary>::new();
    let mut site_of = BTreeMap::<i32, i32>::new();
    for node in &state.nodes {
        let Some(site) = node.device.site else {
            continue;
        };
        site_of.insert(node.device.id, site);
        let summary = sites.entry(site).or_insert_with(|| SiteSummary {
            name: node.site_name.clone().unwrap_or_default(),
            health: Health::Unknown,
            devices: 0,
            problems: Vec::new(),
        });
        summary.devices += 1;
        let health = node_health(&node.state);
        summary.health = summary.health.max(health);
        if health > Health::Up {
            summary.problems.push((health, node.device.name.clone()));
        }
    }
    let mut links = BTreeMap::<(i32, i32), SiteLink>::new();
    for edge in &state.edges {
        let (Some(&a), Some(&b)) = (
            site_of.get(&edge.a.device.id),
            site_of.get(&edge.b.device.id),
        ) else {
            continue;
        };
        let health = edge_health(edge.state);
        if a == b {
            let summary = sites.get_mut(&a).expect("a node's site is summarized");
            summary.health = summary.health.max(health);
            if health > Health::Up {
                summary.problems.push((health, edge_name(edge)));
            }
            continue;
        }
        let key = (a.min(b), a.max(b));
        let link = links.entry(key).or_insert_with(|| SiteLink {
            a: key.0,
            b: key.1,
            health: Health::Unknown,
            radio: true,
            tunnel: true,
            links: Vec::new(),
            routes: Vec::new(),
        });
        link.health = link.health.max(health);
        link.radio &= edge.kind == MapEdgeKind::Radio;
        link.tunnel &= edge.kind == MapEdgeKind::Tunnel;
        link.links.push((health, edge_name(edge)));
        let mut route: Vec<Vec<(f64, f64)>> = edge
            .circuit_paths
            .iter()
            .map(|path| path.iter().map(|p| (p.latitude, p.longitude)).collect())
            .collect();
        // the edge runs from `b` to `a` of the link
        if a != key.0 {
            route.reverse();
        }
        if !route.is_empty() && !link.routes.contains(&route) {
            link.routes.push(route);
        }
    }
    for summary in sites.values_mut() {
        summary
            .problems
            .sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    }
    let mut links: Vec<SiteLink> = links.into_values().collect();
    for link in &mut links {
        link.links.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    }
    (sites, links)
}

fn edge_name(edge: &MapEdge) -> String {
    format!(
        "{} {} – {} {}",
        edge.a.device.name, edge.a.name, edge.b.device.name, edge.b.name
    )
}

/// The points of a line from site `a` to site `b` along `route` ([`SiteLink::routes`]): each
/// circuit's way turned so it starts at the end nearer to where the line is (NetBox has it from
/// its A end, which may be either), the sites' own places at both ends.
pub fn route_points(a: (f64, f64), b: (f64, f64), route: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    let distance = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1);
    let mut points = vec![a];
    for way in route {
        let (Some(&first), Some(&last)) = (way.first(), way.last()) else {
            continue;
        };
        let here = *points.last().expect("starts with a");
        if distance(here, last) < distance(here, first) {
            points.extend(way.iter().rev());
        } else {
            points.extend(way.iter());
        }
    }
    points.push(b);
    points
}
