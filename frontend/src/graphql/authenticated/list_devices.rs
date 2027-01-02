//! Scope: The queries for the sites and their devices; nothing else.
//!
//! The sites with their devices (sites page, the ▾ in a page's head) and a site's devices with
//! their last state (the site's view „Geräte“); no device is asked.
use super::{last_state::LastState, types::Severity};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription")]
pub struct ListSites {
    pub topology: SitesTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct SitesTopology {
    pub all_sites: Vec<Site>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "SiteAccess")]
pub struct Site {
    pub id: i32,
    pub name: String,
    pub devices: Vec<SiteDevice>,
    pub findings: Vec<FindingSeverity>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct SiteDevice {
    pub id: i32,
    pub name: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "Finding")]
pub struct FindingSeverity {
    pub severity: Severity,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct SiteDevicesVariables {
    pub site: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "SiteDevicesVariables")]
pub struct SiteDevices {
    pub topology: SiteDevicesTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "SiteDevicesVariables")]
pub struct SiteDevicesTopology {
    #[arguments(id: $site)]
    pub site_by_id: Option<SiteWithDevices>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "SiteAccess")]
pub struct SiteWithDevices {
    pub devices: Vec<DeviceRow>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct DeviceRow {
    pub id: i32,
    pub name: String,
    pub location_path: Vec<String>,
    pub location_id: Option<i32>,
    pub last_state: Option<LastState>,
    pub findings: Vec<FindingSeverity>,
}
