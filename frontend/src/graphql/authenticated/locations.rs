//! Scope: The query of the locations; nothing else.
//!
//! `TopologyHolder.locations` (`backend::topology::objects`): every NetBox location with its
//! path and site.
use super::objects::ObjectRef;
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct Locations {
    pub topology: LocationsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct LocationsTopology {
    pub netbox_url: String,
    pub locations: Vec<LocationObject>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LocationObject {
    pub id: i32,
    pub path: Vec<String>,
    pub site: Option<ObjectRef>,
}
