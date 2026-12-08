//! Scope: What the head of a site's page counts of it on its own; not the site's devices
//! (`list_devices`) nor its diff (`site_diff`).
//!
//! The figures beside a site's name (`components::site::figures`): which of its devices the
//! OSPF database has reached, as the map reads it, and which the diffs the provisioner has
//! stored say differ from NetBox. Neither asks a device.
use super::{network_map::NodeState, types::ErrorInfo};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct SiteFiguresVariables {
    pub site: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "SiteFiguresVariables")]
pub struct SiteFigures {
    pub topology: FiguresTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "SiteFiguresVariables")]
pub struct FiguresTopology {
    #[arguments(siteId: $site)]
    pub network_state: FiguresState,
    #[arguments(id: $site)]
    pub site_by_id: Option<FiguresSite>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "NetworkState")]
pub struct FiguresState {
    pub nodes: Vec<FiguresNode>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "MapNode")]
pub struct FiguresNode {
    pub state: NodeState,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "SiteAccess")]
pub struct FiguresSite {
    pub devices: Vec<FiguresDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct FiguresDevice {
    pub known_diff: FiguresDiff,
}

/// The diff stored for a device: none before it was read.
#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "KnownDiff")]
pub struct FiguresDiff {
    pub diff: Option<DiffScript>,
    pub error: Option<ErrorInfo>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "CfgDiff")]
pub struct DiffScript {
    pub script: String,
}
