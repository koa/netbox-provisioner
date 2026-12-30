//! Scope: The query for the map of the sites; nothing else.
//!
//! The map of the sites (`components::geo_map`): the network's state as the network map reads
//! it (`networkState` of every site) and where the sites are (NetBox's latitude and longitude).
use super::network_map::NetworkState;
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct GeoMap {
    pub topology: GeoTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct GeoTopology {
    pub network_state: NetworkState,
    pub all_sites: Vec<GeoSite>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "SiteAccess")]
pub struct GeoSite {
    pub id: i32,
    pub name: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}
