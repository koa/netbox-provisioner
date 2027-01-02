//! Scope: The query of the locations; nothing else.
//!
//! `TopologyHolder.locations` (`backend::topology::objects`): every NetBox location with its
//! path and site, the devices without RouterOS in it and its residents.
use super::{objects::ObjectRef, types::DeviceRef};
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
    /// the devices without RouterOS at it and in it
    pub other_devices: Vec<DeviceRef>,
    /// the residents with a device at it or in it
    pub residents: Vec<ObjectRef>,
}
