//! Scope: The query at which site a device is, for `/device/<id>`; nothing else.
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct DeviceSiteVariables {
    pub id: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "DeviceSiteVariables")]
pub struct DeviceSite {
    pub topology: DeviceSiteTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "DeviceSiteVariables")]
pub struct DeviceSiteTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<DeviceSiteDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct DeviceSiteDevice {
    pub site: Option<DeviceSiteSite>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "SiteAccess")]
pub struct DeviceSiteSite {
    pub id: i32,
}
