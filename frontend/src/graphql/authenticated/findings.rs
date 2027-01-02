//! Scope: The query for the findings about NetBox; nothing else.
//!
//! The findings about NetBox itself (`TopologyHolder.findings`, `components::findings`); the
//! interface view groups the same type onto its rows (`super::interfaces`).
use super::{
    helper::Helper,
    types::{
        AddressRef, DeviceRef, InterfaceRef, IpVersion, PrefixRef, ServiceRef, Severity, SiteRef,
        VlanRef, WideInt, WlanGroupRef,
    },
};
use crate::graphql::schema::schema;

#[derive(cynic::QueryVariables, Debug)]
pub struct FindingsVariables {
    pub site: Option<i32>,
    pub device: Option<i32>,
    pub after: Option<Helper>,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Subscription", variables = "FindingsVariables")]
pub struct Findings {
    pub topology: FindingsTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder", variables = "FindingsVariables")]
pub struct FindingsTopology {
    pub netbox_url: String,
    #[arguments(siteId: $site, deviceId: $device, after: $after)]
    pub findings: Vec<Finding>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct Finding {
    pub severity: Severity,
    pub kind: FindingKind,
}

/// One this frontend doesn't know yet is `Unknown`.
#[derive(cynic::InlineFragments, Debug, Clone, PartialEq)]
pub enum FindingKind {
    PoolMissing(PoolMissing),
    PoolNearlyFull(PoolNearlyFull),
    NoLoopback(NoLoopback),
    NoPrimaryIpv4(NoPrimaryIpv4),
    PrimaryIpv4NotOnLoopback(PrimaryIpv4NotOnLoopback),
    AddressWithoutPrefix(AddressWithoutPrefix),
    DhcpPoolEmpty(DhcpPoolEmpty),
    LeaseMacNotPrimary(LeaseMacNotPrimary),
    PortLikeName(PortLikeName),
    VlanWithoutGroup(VlanWithoutGroup),
    MtuMismatch(MtuMismatch),
    OspfOnOneEnd(OspfOnOneEnd),
    NoCommonSubnet(NoCommonSubnet),
    AddressWithoutOspf(AddressWithoutOspf),
    WlanWithoutVlan(WlanWithoutVlan),
    WlanGroupWithoutController(WlanGroupWithoutController),
    RadioWithoutRole(RadioWithoutRole),
    WlanPortOnWifiBoard(WlanPortOnWifiBoard),
    DeviceTypeWithoutProfile(DeviceTypeWithoutProfile),
    BoardProfileInvalid(BoardProfileInvalid),
    NatWithoutInternet(NatWithoutInternet),
    LoopbackWithoutOspf(LoopbackWithoutOspf),
    NoCountry(NoCountry),
    VlanWithSeveralGateways(VlanWithSeveralGateways),
    VlanWithoutGateway(VlanWithoutGateway),
    TaggedVlanOnPort(TaggedVlanOnPort),
    RadioPathIncomplete(RadioPathIncomplete),
    LabelNotFarEnd(LabelNotFarEnd),
    VlanWithoutPort(VlanWithoutPort),
    ForwardWithoutRouter(ForwardWithoutRouter),
    ForwardWithoutSite(ForwardWithoutSite),
    ForwardPortTaken(ForwardPortTaken),
    ForwardIncomplete(ForwardIncomplete),
    NoWayToRoot(NoWayToRoot),
    WatchdogTargetInvalid(WatchdogTargetInvalid),
    InternalFirewallOnOspf(InternalFirewallOnOspf),
    InternalFirewallTagsDiffer(InternalFirewallTagsDiffer),
    InternalFirewallWithoutGateway(InternalFirewallWithoutGateway),
    RoutedByCpu(RoutedByCpu),
    TunnelEndUnreachable(TunnelEndUnreachable),
    HubRoleContradicts(HubRoleContradicts),
    TunnelEndpointCarried(TunnelEndpointCarried),
    TunnelAtWrongInterface(TunnelAtWrongInterface),
    DeviceNameTaken(DeviceNameTaken),
    #[cynic(fallback)]
    Unknown,
}

impl FindingKind {
    /// Its GraphQL type (`NoLoopback`), as `i18n::helper::finding_kind` takes it; `Unknown` for
    /// one this frontend doesn't know.
    pub fn name(&self) -> &'static str {
        match self {
            FindingKind::PoolMissing(_) => "PoolMissing",
            FindingKind::PoolNearlyFull(_) => "PoolNearlyFull",
            FindingKind::NoLoopback(_) => "NoLoopback",
            FindingKind::NoPrimaryIpv4(_) => "NoPrimaryIpv4",
            FindingKind::PrimaryIpv4NotOnLoopback(_) => "PrimaryIpv4NotOnLoopback",
            FindingKind::AddressWithoutPrefix(_) => "AddressWithoutPrefix",
            FindingKind::DhcpPoolEmpty(_) => "DhcpPoolEmpty",
            FindingKind::LeaseMacNotPrimary(_) => "LeaseMacNotPrimary",
            FindingKind::PortLikeName(_) => "PortLikeName",
            FindingKind::VlanWithoutGroup(_) => "VlanWithoutGroup",
            FindingKind::MtuMismatch(_) => "MtuMismatch",
            FindingKind::OspfOnOneEnd(_) => "OspfOnOneEnd",
            FindingKind::NoCommonSubnet(_) => "NoCommonSubnet",
            FindingKind::AddressWithoutOspf(_) => "AddressWithoutOspf",
            FindingKind::WlanWithoutVlan(_) => "WlanWithoutVlan",
            FindingKind::WlanGroupWithoutController(_) => "WlanGroupWithoutController",
            FindingKind::RadioWithoutRole(_) => "RadioWithoutRole",
            FindingKind::WlanPortOnWifiBoard(_) => "WlanPortOnWifiBoard",
            FindingKind::DeviceTypeWithoutProfile(_) => "DeviceTypeWithoutProfile",
            FindingKind::BoardProfileInvalid(_) => "BoardProfileInvalid",
            FindingKind::NatWithoutInternet(_) => "NatWithoutInternet",
            FindingKind::LoopbackWithoutOspf(_) => "LoopbackWithoutOspf",
            FindingKind::NoCountry(_) => "NoCountry",
            FindingKind::VlanWithSeveralGateways(_) => "VlanWithSeveralGateways",
            FindingKind::VlanWithoutGateway(_) => "VlanWithoutGateway",
            FindingKind::TaggedVlanOnPort(_) => "TaggedVlanOnPort",
            FindingKind::RadioPathIncomplete(_) => "RadioPathIncomplete",
            FindingKind::LabelNotFarEnd(_) => "LabelNotFarEnd",
            FindingKind::VlanWithoutPort(_) => "VlanWithoutPort",
            FindingKind::ForwardWithoutRouter(_) => "ForwardWithoutRouter",
            FindingKind::ForwardWithoutSite(_) => "ForwardWithoutSite",
            FindingKind::ForwardPortTaken(_) => "ForwardPortTaken",
            FindingKind::ForwardIncomplete(_) => "ForwardIncomplete",
            FindingKind::NoWayToRoot(_) => "NoWayToRoot",
            FindingKind::WatchdogTargetInvalid(_) => "WatchdogTargetInvalid",
            FindingKind::InternalFirewallOnOspf(_) => "InternalFirewallOnOspf",
            FindingKind::InternalFirewallTagsDiffer(_) => "InternalFirewallTagsDiffer",
            FindingKind::InternalFirewallWithoutGateway(_) => "InternalFirewallWithoutGateway",
            FindingKind::RoutedByCpu(_) => "RoutedByCpu",
            FindingKind::TunnelEndUnreachable(_) => "TunnelEndUnreachable",
            FindingKind::HubRoleContradicts(_) => "HubRoleContradicts",
            FindingKind::TunnelEndpointCarried(_) => "TunnelEndpointCarried",
            FindingKind::TunnelAtWrongInterface(_) => "TunnelAtWrongInterface",
            FindingKind::DeviceNameTaken(_) => "DeviceNameTaken",
            FindingKind::Unknown => "Unknown",
        }
    }
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PoolMissing {
    pub pool: PrefixPool,
    pub version: IpVersion,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PoolNearlyFull {
    pub pool: PrefixPool,
    pub version: IpVersion,
    pub scope: Option<ScopeRef>,
    pub free: WideInt,
    pub size: WideInt,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DeviceTypeWithoutProfile {
    pub device: DeviceRef,
    pub device_type: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct BoardProfileInvalid {
    pub device: DeviceRef,
    pub device_type: String,
    pub error: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NoLoopback {
    pub device: DeviceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NoPrimaryIpv4 {
    pub device: DeviceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PrimaryIpv4NotOnLoopback {
    pub device: DeviceRef,
    pub address: AddressRef,
    pub interface: Option<InterfaceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct AddressWithoutPrefix {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub dhcp: bool,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DhcpPoolEmpty {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub prefix: Option<PrefixRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LeaseMacNotPrimary {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub macs: Vec<String>,
    pub server: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct PortLikeName {
    pub interface: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WlanPortOnWifiBoard {
    pub interface: InterfaceRef,
    pub device_type: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanWithoutGroup {
    pub interface: InterfaceRef,
    pub vlan: i32,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct MtuMismatch {
    pub interface: InterfaceRef,
    pub mtu: i32,
    pub far_end: InterfaceRef,
    pub far_mtu: i32,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct OspfOnOneEnd {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NoCommonSubnet {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct AddressWithoutOspf {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WlanWithoutVlan {
    pub id: i32,
    pub ssid: String,
    pub group: WlanGroupRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WlanGroupWithoutController {
    pub group: WlanGroupRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct RadioWithoutRole {
    pub interface: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NatWithoutInternet {
    pub interface: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct InternalFirewallOnOspf {
    pub interface: InterfaceRef,
    pub prefix: PrefixRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct InternalFirewallTagsDiffer {
    pub interface: InterfaceRef,
    pub prefix: PrefixRef,
    pub other: PrefixRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct InternalFirewallWithoutGateway {
    pub prefix: PrefixRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LoopbackWithoutOspf {
    pub device: DeviceRef,
    pub address: AddressRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NoWayToRoot {
    pub device: DeviceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DeviceNameTaken {
    pub device: DeviceRef,
    pub others: Vec<DeviceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct WatchdogTargetInvalid {
    pub device: DeviceRef,
    pub value: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct NoCountry {
    pub device: DeviceRef,
    pub site: Option<SiteRef>,
    pub region: Option<String>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanWithSeveralGateways {
    pub vlan: VlanRef,
    pub interfaces: Vec<InterfaceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanWithoutGateway {
    pub vlan: VlanRef,
    pub interfaces: Vec<InterfaceRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TaggedVlanOnPort {
    pub interface: InterfaceRef,
    pub vlans: Vec<VlanRef>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct RadioPathIncomplete {
    pub radio: InterfaceRef,
    pub missing: Vec<RadioPathPart>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct LabelNotFarEnd {
    pub interface: InterfaceRef,
    pub label: Option<String>,
    pub far_end: InterfaceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct VlanWithoutPort {
    pub interface: InterfaceRef,
    pub vlan: VlanRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ForwardWithoutRouter {
    pub service: ServiceRef,
    pub address: AddressRef,
    pub site: SiteRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ForwardWithoutSite {
    pub service: ServiceRef,
    pub address: AddressRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ForwardPortTaken {
    pub service: ServiceRef,
    pub port: String,
    pub router: DeviceRef,
    pub by: ServiceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ForwardIncomplete {
    pub service: ServiceRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct RoutedByCpu {
    pub interface: InterfaceRef,
    pub reason: CpuRoute,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelRef {
    pub id: i32,
    pub name: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelEndUnreachable {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelEndpointCarried {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
    pub address: String,
    pub prefix: String,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct TunnelAtWrongInterface {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct HubRoleContradicts {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
    pub role: String,
    pub hub: Option<i32>,
    pub other: Option<InterfaceRef>,
    pub other_hub: Option<i32>,
}

/// Why the CPU routes an interface of a switch that routes in hardware (`CpuRoute`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuRoute {
    Uplink,
    InternalFirewall,
    #[cynic(fallback)]
    Other,
}

/// What a pool's prefixes are scoped to (`ScopeRef`).
#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct ScopeRef {
    pub kind: ScopeKind,
    pub id: i32,
    pub name: String,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    Site,
    Location,
    Region,
    SiteGroup,
    #[cynic(fallback)]
    Other,
}

/// The tag of a pool (`PrefixPool`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefixPool {
    Loopback,
    Transfer,
    TunnelEndpoint,
    #[cynic(fallback)]
    Other,
}

/// What a radio bridge lacks (`RadioPathPart`).
#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioPathPart {
    RouterCable,
    WirelessLink,
    Ssid,
    PeerRouterCable,
    #[cynic(fallback)]
    Other,
}
