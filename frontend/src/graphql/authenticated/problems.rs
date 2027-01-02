//! Scope: The query for the open problems of the network, a site or a device; nothing else.
//!
//! `TopologyHolder.problems` (`backend::problems`): NetBox's findings, the devices not reached
//! when read last and the last „Zustand“ read, the worst first; no device is asked.
use super::{
    condition::ConditionFinding,
    findings::Finding,
    types::{DeviceRef, Severity},
};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct ProblemsVariables {
    pub site: Option<i32>,
    pub location: Option<i32>,
    pub device: Option<i32>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "ProblemsVariables")]
pub struct Problems {
    pub topology: ProblemsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "ProblemsVariables")]
pub struct ProblemsTopology {
    pub netbox_url: String,
    #[arguments(siteId: $site, locationId: $location, deviceId: $device)]
    pub problems: Vec<Problem>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Problem {
    pub severity: Severity,
    pub devices: Vec<DeviceRef>,
    pub view: ProblemView,
    pub what: ProblemWhat,
    /// nanoseconds; none for NetBox's findings
    pub age: Option<u64>,
    /// its first device's site, then its location's path
    pub place: Vec<String>,
}

/// Where a problem is looked at (`ProblemView`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemView {
    DeviceOverview,
    DevicePorts,
    NetworkProblems,
    #[cynic(fallback)]
    Other,
}

#[derive(cynic::InlineFragments, Debug, Clone, PartialEq)]
pub enum ProblemWhat {
    Finding(Finding),
    ConditionFinding(ConditionFinding),
    NotReached(NotReached),
    #[cynic(fallback)]
    Other,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NotReached {
    /// nanoseconds; none if never reached
    pub reached_age: Option<u64>,
}
