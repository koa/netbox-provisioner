//! Scope: The queries of the page „Werkbank“ (`device::bench`): its ports with what hangs
//! there, the devices that can go onto it, the check of one, putting it there and taking it
//! off, and the steps' jobs (factory reset, apply); nothing else. Netinstall is
//! `netinstall::StartNetinstall`.
use super::types::{DeviceRef, InterfaceRef, JobId, Mac};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct BenchQuery {
    pub allow_apply: bool,
    pub topology: BenchTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct BenchTopology {
    pub bench: Vec<BenchPort>,
    pub bench_targets: Vec<BenchTarget>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchPort {
    pub interface: InterfaceRef,
    pub bench: DeviceRef,
    pub socket: Option<BenchSocket>,
    pub poe: bool,
    pub bench_address: String,
    pub device_address: String,
    pub device: Option<DeviceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchSocket {
    pub name: String,
    pub panel: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchTarget {
    pub device: DeviceRef,
    pub site: String,
    pub device_type: String,
}

/// What the bench sees at each of its ports.
#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct BenchSeenQuery {
    pub topology: BenchSeenTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct BenchSeenTopology {
    pub bench: Vec<BenchSeenPort>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "BenchPort")]
pub struct BenchSeenPort {
    pub interface: InterfaceRef,
    pub seen: Vec<Seen>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "Discovered")]
pub struct Seen {
    pub mac: Mac,
    pub identity: String,
    pub board: String,
    pub version: String,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchCheckVariables {
    pub id: i32,
    pub board: Option<String>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "BenchCheckVariables")]
pub struct BenchCheckQuery {
    pub topology: BenchCheckTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "BenchCheckVariables")]
pub struct BenchCheckTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<BenchCheckDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess", variables = "BenchCheckVariables")]
pub struct BenchCheckDevice {
    #[arguments(board: $board)]
    pub bench_check: BenchCheck,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchCheck {
    pub in_operation: bool,
    pub device_type: String,
    pub board_matches: Option<bool>,
    pub routeros: bool,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchAssignVariables {
    pub id: i32,
    pub interface: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchAssignVariables")]
pub struct BenchAssign {
    #[arguments(id: $id, interface: $interface)]
    #[expect(dead_code, reason = "the page reads the ports anew")]
    pub bench_assign: BenchAssigned,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "BenchPort")]
pub struct BenchAssigned {
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub device_address: String,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchDeviceVariables {
    pub id: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchDeviceVariables")]
pub struct BenchRelease {
    #[arguments(id: $id)]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub bench_release: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchDeviceVariables")]
pub struct BenchApply {
    #[arguments(id: $id)]
    pub apply_cfg: JobId,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchResetVariables {
    pub id: i32,
    pub mac: Mac,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchResetVariables")]
pub struct BenchReset {
    #[arguments(id: $id, mac: $mac, reset: true)]
    pub bootstrap: JobId,
}
