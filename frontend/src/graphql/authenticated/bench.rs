//! Scope: The queries of the bench (`device::bench`): where a device hangs, the benches it
//! could, putting it there and taking it off; nothing else.
use super::types::DeviceRef;
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchVariables {
    pub device: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "BenchVariables")]
pub struct BenchQuery {
    pub topology: BenchTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "BenchVariables")]
pub struct BenchTopology {
    #[arguments(id: $device)]
    pub device_by_id: Option<BenchDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct BenchDevice {
    pub bench: Option<BenchSlot>,
    pub bench_candidates: Vec<BenchCandidate>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchSlot {
    pub bench: DeviceRef,
    pub port: String,
    pub bench_address: String,
    pub device_address: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchCandidate {
    pub device: DeviceRef,
    pub ports: Vec<BenchPort>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BenchPort {
    pub name: String,
    pub poe: bool,
    pub taken_by: Option<String>,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchAssignVariables {
    pub id: i32,
    pub bench: i32,
    pub port: String,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchAssignVariables")]
pub struct BenchAssign {
    #[arguments(id: $id, bench: $bench, port: $port)]
    #[expect(dead_code, reason = "the card reads the slot anew")]
    pub bench_assign: BenchSlot,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BenchReleaseVariables {
    pub id: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BenchReleaseVariables")]
pub struct BenchRelease {
    #[arguments(id: $id)]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub bench_release: bool,
}
