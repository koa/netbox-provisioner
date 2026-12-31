//! Scope: The query for a device's last state; nothing else.
//!
//! `DeviceAccess.lastState` (`backend::last_state`): what was read of the device last, kept by
//! the server; no device is asked, so it is there at once.
use super::types::WideInt;
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct LastStateVariables {
    pub id: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "LastStateVariables")]
pub struct DeviceLastState {
    pub topology: LastStateTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "LastStateVariables")]
pub struct LastStateTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<LastStateDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct LastStateDevice {
    pub last_state: Option<LastState>,
}

/// Ages and the uptime in nanoseconds (`ScalarDuration`).
#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LastState {
    pub age: u64,
    pub reached: bool,
    pub reached_age: Option<u64>,
    pub routeros: Option<String>,
    pub board: Option<String>,
    pub uptime: Option<u64>,
    pub cpu_load: Option<i32>,
    pub free_memory: Option<WideInt>,
    pub total_memory: Option<WideInt>,
    pub free_hdd_space: Option<WideInt>,
    pub total_hdd_space: Option<WideInt>,
}
