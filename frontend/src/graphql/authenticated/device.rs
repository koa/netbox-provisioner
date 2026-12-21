//! Scope: The device page's queries and mutations; not those of a card with a module of its own.
//!
//! The device page (`pages::site::device::show`): its overview, subscribed (the device, its jobs,
//! what the provisioner would change, its RouterOS, partitions, device mode, leftovers and log),
//! and the jobs it starts (apply, setup, update, downgrade, reboot, power cycle, …).
use super::types::{
    ApplyWarning, Channel, DeviceModeChange, DeviceModeName, DeviceRef, DeviceTarget,
    DeviceVariablesFields, ErrorInfo, JobId, JobKind, JobState, LeftoverAction, Mac, Partition,
    Watching,
};
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct AllowApply {
    pub allow_apply: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "DeviceVariables")]
pub struct RefreshDevice {
    #[arguments(id: $id)]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub refresh_device: bool,
}

/// A device and how to reach it: another address, other credentials.
#[derive(cynic::QueryVariables, Debug)]
pub struct TargetVariables {
    pub id: i32,
    pub target: DeviceTarget,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "TargetVariables")]
pub struct DeviceOverview {
    pub topology: OverviewTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "TargetVariables")]
pub struct OverviewTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<OverviewDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess", variables = "TargetVariables")]
pub struct OverviewDevice {
    pub name: String,
    pub jobs: Vec<DeviceJob>,
    pub bootstrap_plan: Option<BootstrapPlan>,
    pub bootstrap_problem: Option<ErrorInfo>,
    pub update_neighbors: Vec<String>,
    pub power_supply: Option<PowerSupply>,
    pub watchdogs: Vec<Watchdog>,
    #[arguments(
        target: $target,
    )]
    pub access: Option<OverviewAccess>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Job")]
pub struct DeviceJob {
    pub id: i32,
    pub kind: JobKind,
    pub state: JobState,
    pub device_id: Option<i32>,
    pub device_name: Option<String>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BootstrapPlan {
    pub neighbor: String,
    pub neighbor_port: String,
    pub port: String,
    pub address: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PowerSupply {
    pub device: DeviceRef,
    pub port: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Watchdog {
    pub device: String,
    pub supplier: bool,
    pub watching: Watching,
    pub problem: Option<ErrorInfo>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "AccessibleDevice")]
pub struct OverviewAccess {
    pub generate_cfg: Option<OverviewCfg>,
    pub device_mode: Option<DeviceMode>,
    pub partitions: Option<Partitions>,
    pub leftovers: Option<Leftovers>,
    pub log: Option<Vec<LogEntry>>,
    pub routeros: Option<Routeros>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Connected {
    pub address: String,
    pub neighbor: Option<String>,
    pub identity: String,
    pub same_name: bool,
    pub confirmed: bool,
    pub way: AccessWay,
    /// the address kept for the device, which every access takes
    pub kept: bool,
}

/// Which kind of way reaches a device (`AccessWay`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessWay {
    Primary,
    Netbox,
    Manual,
    Neighbor,
    #[cynic(fallback)]
    Other,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "DeviceVariables")]
pub struct ForgetDeviceAddress {
    #[arguments(id: $id)]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub forget_device_address: bool,
}

#[derive(cynic::QueryFragment, Debug)]
pub struct DeviceStats {
    pub routerboard: Routerboard,
    pub netbox_device_type: String,
    pub board_matches: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "GraphqlSystemRouterboard")]
pub struct Routerboard {
    pub device_type: String,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "GeneratedCfg")]
pub struct OverviewCfg {
    pub age: i32,
    pub diff: super::types::CfgDiff,
    pub warnings: Vec<ApplyWarning>,
    pub previous_password: bool,
    pub www_certificate: WwwCertificate,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WwwCertificate {
    Off,
    InPlace,
    Needed,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DeviceMode {
    pub mode: DeviceModeName,
    pub changes: Vec<DeviceModeChange>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Partitions {
    pub partitions: Vec<Partition>,
    pub can_split: bool,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Leftovers {
    pub apply_fallback: Option<ScheduledLeft>,
    pub update_fallback: Option<ScheduledLeft>,
    pub watchdogs: Option<WatchdogsLeft>,
    pub netinstall: Option<ScheduledLeft>,
    pub apply_script_running: bool,
    pub packages: Vec<PackageLeft>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ScheduledLeft {
    pub next_run: Option<String>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WatchdogsLeft {
    pub next_run: Option<String>,
    pub watching: Watching,
    pub held_by: Option<WatchdogsHeld>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WatchdogsHeld {
    pub job: i32,
    pub device: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PackageLeft {
    pub file: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub time: String,
    pub topics: String,
    pub message: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
#[cynic(graphql_type = "RouterOsVersions")]
pub struct Routeros {
    pub version: String,
    pub packages: Vec<String>,
    pub wanted: Vec<String>,
    pub default_channel: Channel,
    pub adjust_packages: bool,
    pub previous: Option<String>,
    pub channels: Vec<ChannelUpdate>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ChannelUpdate {
    pub channel: Channel,
    pub newest: String,
    pub upgrade: bool,
    pub update: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "TargetVariables")]
pub struct ApplyDeviceCfg {
    #[arguments(
        id: $id,
        target: $target,
    )]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub apply_cfg: JobId,
}

/// A device answering with another's name, and that name (`confirmDeviceIdentity`).
#[derive(cynic::QueryVariables, Debug)]
pub struct ConfirmIdentityVariables {
    pub id: i32,
    pub identity: String,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "ConfirmIdentityVariables")]
pub struct ConfirmDeviceIdentity {
    #[arguments(id: $id, identity: $identity)]
    #[expect(dead_code, reason = "selected because a mutation needs a field")]
    pub confirm_device_identity: bool,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "TargetVariables")]
pub struct RebootDevice {
    #[arguments(
        id: $id,
        target: $target,
    )]
    pub reboot_device: JobId,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "TargetVariables")]
pub struct ChangeDeviceMode {
    #[arguments(
        id: $id,
        target: $target,
    )]
    pub change_device_mode: JobId,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "TargetVariables")]
pub struct RepartitionDevice {
    #[arguments(
        id: $id,
        target: $target,
    )]
    pub repartition_device: JobId,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "DeviceVariables")]
pub struct PowerCycle {
    #[arguments(id: $id)]
    pub power_cycle: JobId,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query", variables = "DeviceVariables")]
pub struct BootstrapCandidates {
    pub topology: CandidatesTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "DeviceVariables")]
pub struct CandidatesTopology {
    #[arguments(id: $id)]
    pub device_by_id: Option<CandidatesDevice>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "DeviceAccess")]
pub struct CandidatesDevice {
    pub bootstrap_plan: Option<CandidatesPlan>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "BootstrapPlan")]
pub struct CandidatesPlan {
    pub discovered: Vec<Discovered>,
}

/// A device the neighbor sees on its port, to set up.
#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Discovered {
    pub mac: Mac,
    pub identity: String,
    pub board: String,
    pub version: String,
    pub interface: String,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BootstrapVariables {
    pub id: i32,
    pub mac: Mac,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BootstrapVariables")]
pub struct BootstrapDevice {
    #[arguments(id: $id, mac: $mac)]
    pub bootstrap: JobId,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct UpdateVariables {
    pub id: i32,
    pub channel: Option<Channel>,
    pub target: DeviceTarget,
    pub suspend_watchdogs: Option<bool>,
    pub without_fallback: Option<bool>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "UpdateVariables")]
pub struct UpdateRouteros {
    #[arguments(
        id: $id,
        channel: $channel,
        target: $target,
        suspendWatchdogs: $suspend_watchdogs,
        withoutFallback: $without_fallback,
    )]
    pub update_routeros: JobId,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct DowngradeVariables {
    pub id: i32,
    pub version: String,
    pub target: DeviceTarget,
    pub suspend_watchdogs: Option<bool>,
    pub without_fallback: Option<bool>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "DowngradeVariables")]
pub struct DowngradeRouteros {
    #[arguments(
        id: $id,
        version: $version,
        target: $target,
        suspendWatchdogs: $suspend_watchdogs,
        withoutFallback: $without_fallback,
    )]
    pub downgrade_routeros: JobId,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct ClearLeftoverVariables {
    pub id: i32,
    pub action: LeftoverAction,
    pub target: DeviceTarget,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "ClearLeftoverVariables")]
pub struct ClearLeftover {
    #[arguments(
        id: $id,
        action: $action,
        target: $target,
    )]
    pub clear_leftover: JobId,
}

#[derive(cynic::QueryVariables, Debug)]
pub struct BootPartitionVariables {
    pub id: i32,
    pub partition: String,
    pub target: DeviceTarget,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Mutation", variables = "BootPartitionVariables")]
pub struct BootPartition {
    #[arguments(
        id: $id,
        partition: $partition,
        target: $target,
    )]
    pub boot_partition: JobId,
}
