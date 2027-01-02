//! Scope: What the head of a device's page reads of it on its own; not the page's overview
//! (`device`).
//!
//! The head (`components::device::head`) watches the device apart from the page below it: its
//! name, whether a job runs on it, the networks it filters as their gateway, and through the chosen target the device it reached, its
//! board and whether applying would change anything.
use super::{
    device::{Connected, DeviceStats, TargetVariablesFields, WwwCertificate},
    types::JobState,
};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "TargetVariables")]
pub struct DeviceHeadWatch {
    pub topology: HeadTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "TargetVariables")]
pub struct HeadTopology {
    /// NetBox's web UI, ending in `/`, for „In NetBox“
    pub netbox_url: String,
    #[arguments(id: $id)]
    pub device_by_id: Option<HeadDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess", variables = "TargetVariables")]
pub struct HeadDevice {
    pub name: String,
    pub location_path: Vec<String>,
    pub primary_ipv4: Option<HeadAddress>,
    pub primary_ipv6: Option<HeadAddress>,
    pub jobs: Vec<HeadJob>,
    pub internal_firewall: Vec<GatewayFirewall>,
    /// the board's name as the last state has it (`board-name`, „hEX“), the one every list shows
    pub last_state: Option<HeadLastState>,
    pub access: Option<HeadAccess>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "LastState")]
pub struct HeadLastState {
    pub board: Option<String>,
}

/// What a device's label can say besides its name: where it is and how it is reached.
#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "IpAddressAccess")]
pub struct HeadAddress {
    pub address: Option<HeadNet>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "IpNetGraphql")]
pub struct HeadNet {
    pub ip: String,
}

/// A network the device filters as its gateway (the internal firewall).
#[derive(cynic::QueryFragment, Debug, PartialEq)]
pub struct GatewayFirewall {
    pub interface: String,
    pub guest: bool,
    pub protected: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Job")]
pub struct HeadJob {
    pub state: JobState,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "AccessibleDevice")]
pub struct HeadAccess {
    pub connected: Connected,
    pub device_stats: DeviceStats,
    pub generate_cfg: Option<HeadCfg>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "GeneratedCfg")]
pub struct HeadCfg {
    pub diff: HeadDiff,
    pub previous_password: bool,
    pub www_certificate: WwwCertificate,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "CfgDiff")]
pub struct HeadDiff {
    pub script: String,
}
