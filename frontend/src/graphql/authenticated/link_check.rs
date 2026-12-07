//! Scope: The query of „Strecke prüfen“; nothing else.
//!
//! One link of a device checked live (`AccessibleDevice.linkCheck`, E10,
//! `components::device::link_check`): its ends as their devices report them, and the pings
//! from the device to the others.
use super::types::{DeviceRef, DeviceTarget, InterfaceRef, WideInt};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct LinkCheckVariables {
    pub id: i32,
    pub target: DeviceTarget,
    pub interface: i32,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "LinkCheckVariables")]
pub struct LinkCheckQuery {
    pub topology: LinkCheckTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "LinkCheckVariables")]
pub struct LinkCheckTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<LinkCheckDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess", variables = "LinkCheckVariables")]
pub struct LinkCheckDevice {
    #[arguments(target: $target)]
    pub access: Option<LinkCheckAccess>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "AccessibleDevice", variables = "LinkCheckVariables")]
pub struct LinkCheckAccess {
    #[arguments(interface: $interface)]
    pub link_check: LinkCheck,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LinkCheck {
    pub ends: Vec<LinkEnd>,
    pub pings: Vec<LinkPing>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LinkEnd {
    pub port: InterfaceRef,
    pub unread: bool,
    pub up: Option<bool>,
    pub rate_bits_per_second: Option<WideInt>,
    pub signal: Option<i32>,
    pub signal_to_noise: Option<i32>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LinkPing {
    pub to: DeviceRef,
    pub address: String,
    pub sent: i32,
    pub received: i32,
    pub rtt_ms: Option<f64>,
    pub max_rtt_ms: Option<f64>,
    pub size: i32,
    pub full_size_sent: i32,
    pub full_size_received: i32,
    pub too_large: bool,
}
