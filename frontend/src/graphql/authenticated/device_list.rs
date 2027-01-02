//! Scope: The query of the list of every device; nothing else.
//!
//! Every site with its devices, each with its location, its last state and its findings
//! (`pages::device_list`); no device is asked.
use super::{last_state::LastState, list_devices::FindingSeverity};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct DeviceList {
    pub topology: DeviceListTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct DeviceListTopology {
    pub all_sites: Vec<ListSite>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "SiteAccess")]
pub struct ListSite {
    pub id: i32,
    pub name: String,
    pub devices: Vec<ListDevice>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct ListDevice {
    pub id: i32,
    pub name: String,
    pub location_path: Vec<String>,
    pub location_id: Option<i32>,
    pub serial: Option<String>,
    pub has_routeros: bool,
    pub last_state: Option<LastState>,
    pub findings: Vec<FindingSeverity>,
}
