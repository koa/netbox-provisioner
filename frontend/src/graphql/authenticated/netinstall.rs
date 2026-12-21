//! Scope: The queries of a Netinstall: its ports, starting it, its capture; nothing else.
//!
//! A Netinstall of the device at a port (`Mutation.netinstall`, `docs/netinstall.md`): the ports
//! it can go through (`DeviceAccess.netinstallPorts`), starting it, and the frames its tunnel
//! saw as pcap (`Job.netinstallCapture`), and the files kept for it without the internet
//! (`Query.netinstallStore`).
use super::types::{Channel, InterfaceRef, JobId, WideInt};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct NetinstallPortsVariables {
    pub device: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "NetinstallPortsVariables")]
pub struct NetinstallPortsQuery {
    pub topology: NetinstallPortsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(
    graphql_type = "TopologyHolder",
    variables = "NetinstallPortsVariables"
)]
pub struct NetinstallPortsTopology {
    #[arguments(id: $device)]
    pub device_by_id: Option<NetinstallPortsDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct NetinstallPortsDevice {
    pub netinstall_ports: Vec<NetinstallPort>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NetinstallPort {
    pub interface: InterfaceRef,
    pub far_end: Option<InterfaceRef>,
    pub setup: bool,
    pub poe: bool,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[cynic(graphql_type = "NetinstallPackages")]
pub enum Packages {
    Automatic,
    RouterosOnly,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[cynic(graphql_type = "NetinstallConfig")]
pub enum Config {
    Empty,
    Netbox,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[cynic(graphql_type = "NetinstallReboot")]
pub enum Reboot {
    Manual,
    PowerCycle,
}

#[derive(cynic::InputObject, Debug, Clone)]
pub struct NetinstallInput {
    pub channel: Channel,
    pub packages: Packages,
    pub config: Config,
    pub reboot: Reboot,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct StartNetinstallVariables {
    pub id: i32,
    pub interface: i32,
    pub input: NetinstallInput,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "StartNetinstallVariables")]
pub struct StartNetinstall {
    #[arguments(id: $id, interface: $interface, input: $input)]
    pub netinstall: JobId,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct NetinstallStoreQuery {
    pub netinstall_store: NetinstallStore,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NetinstallStore {
    pub enabled: bool,
    pub version: Option<String>,
    pub files: i32,
    pub bytes: WideInt,
    pub checked_age: Option<i32>,
    pub downloading: Option<String>,
    pub error: Option<String>,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct NetinstallCaptureVariables {
    pub job: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "NetinstallCaptureVariables")]
pub struct NetinstallCaptureQuery {
    #[arguments(id: $job)]
    pub job: Option<NetinstallCaptureJob>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Job")]
pub struct NetinstallCaptureJob {
    pub netinstall_capture: Option<String>,
}
