//! Scope: What NetBox lacks or doesn't fit together, from the topology alone; not what a device
//! says (`device::neighbors`, `device::interface_live`).
//!
//! What is missing in NetBox or doesn't fit together, computed from the topology alone (the
//! Befund „NetBox in sich“ of `docs/config-helper.md`). Only the devices with RouterOS
//! are looked at, the ones the provisioner manages. Data only: the frontend words it and links
//! each object to NetBox.
use crate::graphql::scalars::ScalarU64;
use crate::topology::interfaces::RowOf;
use crate::{
    device::ros::{
        DEFAULT_MTU, dhcp_serves_v4,
        hw_facts::{SwitchChips, device_type_has_ports, wifi_only_device},
        wireguard::connects_out,
    },
    topology::{
        DeviceId, PhysicalPortId, PortType, PrefixPool, Scope, ServiceId, SiteId, Topology,
        TunnelEnd, WatchdogTarget,
        access::{
            AccessTopology, device::DeviceAccess, interface::InterfaceAccess,
            ip_addresses::IpAddressAccess, ip_prefix::IpPrefixAccess, vlan::VlanAccess,
            wlan_group::WlanGroupAccess,
        },
        interfaces::InterfaceTask,
        management::ManagementTree,
        natural::naturalize_interface,
        vlan_domain,
    },
};
use async_graphql::{Enum, SimpleObject, Union};
use ipnet::IpNet;
use std::{
    collections::{BTreeMap, HashSet},
    net::IpAddr,
    sync::Arc,
};

/// How bad a finding is; ordered from the worst.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Enum)]
pub enum Severity {
    /// The generated config does something wrong or nothing at all.
    Error,
    /// Works, but is not as `docs/netbox-modeling.md` wants it, or a helper can't work with it.
    Warning,
    /// May be intended (a customer port), worth a look.
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct Finding {
    pub severity: Severity,
    /// The devices it concerns (both ends of a cable); none for the whole network.
    #[graphql(skip)]
    pub devices: Box<[DeviceId]>,
    pub kind: FindingKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Union)]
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
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Enum)]
pub enum IpVersion {
    V4,
    V6,
}

/// A NetBox device, by id (for the link) and name.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeviceRef {
    pub id: u32,
    pub name: Box<str>,
    /// its site, for the link to its page in the provisioner
    pub site: Option<u32>,
}
/// A NetBox interface and its device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct InterfaceRef {
    pub id: u32,
    pub name: Box<str>,
    pub device: DeviceRef,
}
/// A NetBox IP address.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct AddressRef {
    pub id: u32,
    /// with its prefix length, `172.17.1.1/30`
    pub address: Box<str>,
}

/// No prefix has the tag `pool` for `version`: its helper has nothing to hand out from.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PoolMissing {
    pub pool: PrefixPool,
    pub version: IpVersion,
}
/// Less than a tenth of the pool is free (addresses for `loopback`, `/32`s for `transfer`).
/// A site's own pool counts by itself (`Topology::pool_prefixes_for`).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PoolNearlyFull {
    pub pool: PrefixPool,
    pub version: IpVersion,
    /// the scope whose pool it is (`Topology::scope_of_prefix`), none for the pool without
    pub scope: Option<ScopeRef>,
    pub free: ScalarU64,
    pub size: ScalarU64,
}
/// What a prefix is scoped to, for a finding.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ScopeRef {
    pub kind: ScopeKind,
    /// the NetBox id of the site, location, region or site group
    pub id: u32,
    pub name: Box<str>,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum ScopeKind {
    Site,
    Location,
    Region,
    SiteGroup,
}
impl ScopeRef {
    fn of(topo: &Topology, scope: &Scope) -> Self {
        let (kind, id, name) = match scope {
            Scope::Site(site) => (
                ScopeKind::Site,
                site.0,
                topo.sites.get(site).map(|site| site.name.clone()),
            ),
            Scope::Location(location) => (
                ScopeKind::Location,
                location.0,
                topo.locations
                    .get(location)
                    .and_then(|location| location.path.last().cloned()),
            ),
            Scope::Region(region) => (
                ScopeKind::Region,
                region.0,
                topo.regions.get(region).cloned(),
            ),
            Scope::SiteGroup(group) => (
                ScopeKind::SiteGroup,
                group.0,
                topo.site_groups.get(group).cloned(),
            ),
        };
        ScopeRef {
            kind,
            id,
            name: name.unwrap_or_default(),
        }
    }
}
/// The device's radios need the country of its site (`radio::needs_country`), and its topmost
/// region (`region`, none without a region) is none the generator knows: generating fails.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NoCountry {
    pub device: DeviceRef,
    pub site: Option<SiteRef>,
    pub region: Option<Box<str>>,
}
/// Other NetBox devices (at other sites: NetBox allows it) have the device's name: its identity
/// doesn't tell them apart, so a device answering at its address with that name counts as this
/// one, whichever of them it is (`device::other_device_named`).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeviceNameTaken {
    pub device: DeviceRef,
    pub others: Vec<DeviceRef>,
}
/// The device has no interface `lo` (type virtual) for its loopback.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NoLoopback {
    pub device: DeviceRef,
}
/// The device has no primary IPv4: no OSPF router ID, no VXLAN endpoint, no address from
/// NetBox to reach it at.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NoPrimaryIpv4 {
    pub device: DeviceRef,
}
/// The primary IPv4 is on `lo`, but no interface has `ospf`: nothing announces it, so the
/// provisioner, which connects to it, doesn't reach the device (a radio bridge that has lost
/// its DHCP address to it).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct LoopbackWithoutOspf {
    pub device: DeviceRef,
    pub address: AddressRef,
}
/// The device has an `ospf` interface, but no way over OSPF neighbors to a management root (a
/// device with `propagate_default_route`, the management proxy's) and isn't one itself: its
/// ping watchdog watches nothing (`docs/watchdog.md`). Not where `watchdog_target` says what
/// it watches.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NoWayToRoot {
    pub device: DeviceRef,
}
/// The custom field `watchdog_target` is neither empty, `none` nor an IPv4: the watchdog
/// watches the parent as if it were empty.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WatchdogTargetInvalid {
    pub device: DeviceRef,
    pub value: Box<str>,
}
/// The primary IPv4 is not on `lo` (on `interface`, or on none).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PrimaryIpv4NotOnLoopback {
    pub device: DeviceRef,
    pub address: AddressRef,
    pub interface: Option<InterfaceRef>,
}
/// No prefix of the address' own length exists; `dhcp`: the interface has the tag `dhcp`, whose
/// server needs it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct AddressWithoutPrefix {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub dhcp: bool,
}
/// The interface has the tag `dhcp`, but the prefix of `address` (`prefix`) has no address
/// left for a pool (a /30 with both hosts taken, a /31), or `address` is a /32 without one (a
/// loopback, router-stall-burri): no DHCP server there.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DhcpPoolEmpty {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub prefix: Option<PrefixRef>,
}
/// `address` of a client (no RouterOS) on `interface` lies in the network of `server`, a DHCP
/// server, and the interface has MACs (`macs`) but no primary one: no static lease there, as
/// a lease takes the primary MAC only (`device::ros::dhcp::static_leases`). NetBox doesn't
/// make an assigned MAC primary by itself.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct LeaseMacNotPrimary {
    pub interface: InterfaceRef,
    pub address: AddressRef,
    pub macs: Box<[Box<str>]>,
    pub server: InterfaceRef,
}
/// A NetBox prefix.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PrefixRef {
    pub id: u32,
    /// `172.17.1.0/30`
    pub prefix: Box<str>,
}
/// A physical interface (Ethernet or radio) whose name is no RouterOS port name, so the
/// generator doesn't take it for a port.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PortLikeName {
    pub interface: InterfaceRef,
}
/// An end of a wireless link without RF role (AP or station): the provisioner doesn't set up
/// the radio bridge, the radio keeps the configuration it has.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct RadioWithoutRole {
    pub interface: InterfaceRef,
}
/// A `wlan<N>` port on a device whose board (by its NetBox device type) only has `wifi<N>`
/// radios: the generator takes the device for a CAP of the legacy CAPsMAN and plans
/// `/interface/wireless`, which the board doesn't have, so nothing of its radios is set up and
/// nothing says so.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanPortOnWifiBoard {
    pub interface: InterfaceRef,
    /// the NetBox device type's `model`
    pub device_type: Box<str>,
}
/// A RouterOS device whose device type has no board profile (`hw_profile`) and names no board
/// the provisioner has the ports of: nothing is generated for it. „Board erfassen“ reads the
/// profile from the running device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeviceTypeWithoutProfile {
    pub device: DeviceRef,
    /// the NetBox device type's `model`
    pub device_type: Box<str>,
}
/// The board profile of a device's device type isn't one this version reads: it is written by
/// the provisioner, not by hand, so it was changed, or a newer version wrote it. Nothing is
/// generated for the device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct BoardProfileInvalid {
    pub device: DeviceRef,
    pub device_type: Box<str>,
    /// what is wrong with it
    pub error: Box<str>,
}
/// A NetBox service, by id and name.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ServiceRef {
    pub id: u32,
    pub name: Box<str>,
}
/// A service with `forward` at an IPv4 address whose site has no router with `nat`, nor reaches
/// one announcing the default route over OSPF: no port forwarding reaches it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ForwardWithoutRouter {
    pub service: ServiceRef,
    pub address: AddressRef,
    pub site: SiteRef,
}
/// A service with `forward` at an IPv4 address of no site: neither its prefix (or one above),
/// nor the service's device or virtual machine (or its cluster), nor the device of its
/// interface has one, so no router forwards to it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ForwardWithoutSite {
    pub service: ServiceRef,
    pub address: AddressRef,
}
/// A NetBox site.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct SiteRef {
    pub id: u32,
    pub name: Box<str>,
}
/// The router forwards the port (`tcp/443`) to another service (`by`) already, or to this one
/// at another address: the service doesn't get it there.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ForwardPortTaken {
    pub service: ServiceRef,
    pub port: Box<str>,
    pub router: DeviceRef,
    pub by: ServiceRef,
}
/// A service with `forward` but without an address or a port: it opens nothing.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ForwardIncomplete {
    pub service: ServiceRef,
}
/// The gateway `interface` of a network whose `prefix` is tagged `guest` or `protected` has
/// `ospf`: a router is reached over it, so the generator puts no rules there
/// (`topology::internal_firewall`), the network stays open.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct InternalFirewallOnOspf {
    pub interface: InterfaceRef,
    pub prefix: PrefixRef,
}
/// The prefixes of one network (its gateway `interface`'s) have different tags `guest` and
/// `protected`: the network gets the rules of every tag one of them has.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct InternalFirewallTagsDiffer {
    pub interface: InterfaceRef,
    /// the first with a tag
    pub prefix: PrefixRef,
    /// the first with others
    pub other: PrefixRef,
}
/// A prefix tagged `guest` or `protected` has no address of a RouterOS device: no gateway puts
/// rules for it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct InternalFirewallWithoutGateway {
    pub prefix: PrefixRef,
}
/// Why an interface of a switch that routes in hardware is routed by the CPU.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Enum)]
pub enum CpuRoute {
    /// an uplink (`internet`, `nat`): the perimeter firewall and masquerade
    Uplink,
    /// the gateway of a network with an internal firewall
    InternalFirewall,
}
/// `interface` is on a switch that routes in hardware (a Prestera: CRS3xx…), but a firewall must
/// see what it routes, so its ports go through the CPU (`device::ros::l3hw`): that costs the
/// router (lab-np2, CRS318: about a third of its CPU at 165 Mbit/s instead of 1 %).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct RoutedByCpu {
    pub interface: InterfaceRef,
    pub reason: CpuRoute,
}
/// A NetBox tunnel.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelRef {
    pub id: u32,
    pub name: Box<str>,
}
/// The end of a WireGuard tunnel at `interface` is one the other end connects to (it doesn't
/// connect out itself, or the other does, `device::ros::wireguard::connects_out`), but its
/// termination has neither `outside_ip` nor `endpoint`, nor its device a global IPv6 at `lo`:
/// the other end doesn't know where to send, the tunnel doesn't come up.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelEndUnreachable {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
}
/// The tunnel at `interface` runs from `address` (its `outside_ip`, else the endpoint or global
/// IPv6 at its device's `lo`, `device::ros::tunnel::outside`), but that address lies in
/// `prefix`, which BGP carries through the same tunnel (its `bgp_groups`): the other end learns
/// the way to `address` through the tunnel, the tunnel's own packets go into it, and it flaps.
/// The address belongs into a prefix of no BGP group, tagged `tunnel-endpoint`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelEndpointCarried {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
    /// the address the tunnel runs from, `2001:db8::1`
    pub address: Box<str>,
    /// the widest prefix of the tunnel's groups holding it, `2001:db8::/48`
    pub prefix: Box<str>,
}
/// The termination of a tunnel the provisioner generates hangs at `interface`, which is `lo`, a
/// port, a bridge or a bridge's port (`device::ros::tunnel::fits`): the provisioner would turn
/// that interface into the tunnel, so the device generates nothing
/// (`TUNNEL_AT_WRONG_INTERFACE`). It belongs at a virtual interface of its own; `lo` gives the
/// address the tunnel runs from by itself.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TunnelAtWrongInterface {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
}
/// NetBox names the end of a WireGuard tunnel at `interface` `hub` or `spoke` (`role`), but the
/// devices' `vpn_hub` say otherwise: `hub` at a device without `vpn_hub` or below the other's,
/// `spoke` above it. The provisioner follows `vpn_hub` (who connects out, who passes routes on).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct HubRoleContradicts {
    pub interface: InterfaceRef,
    pub tunnel: TunnelRef,
    pub role: Box<str>,
    /// its device's `vpn_hub`
    pub hub: Option<u32>,
    /// the other termination; none outside NetBox
    pub other: Option<InterfaceRef>,
    /// the other's device's `vpn_hub`
    pub other_hub: Option<u32>,
}
/// An uplink with `nat` but without `internet`: the perimeter firewall guards it all the same
/// (`nat` needs `internet`, Z2), but NetBox doesn't say it is one to the internet.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NatWithoutInternet {
    pub interface: InterfaceRef,
}
/// The interface has a VLAN (NetBox id `vlan`) that is in no VLAN group, so the provisioner
/// doesn't read it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanWithoutGroup {
    pub interface: InterfaceRef,
    pub vlan: u32,
}
/// The ends of a cable have different MTUs: OSPF doesn't come up between them.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct MtuMismatch {
    pub interface: InterfaceRef,
    pub mtu: u16,
    pub far_end: InterfaceRef,
    pub far_mtu: u16,
}
/// Only `interface` (the port, or its bridge) of a cable has the tag `ospf`, `far_end` not,
/// both with IPv4 addresses.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct OspfOnOneEnd {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}
/// Both ends of a cable have IPv4 addresses (on the port or its bridge), but none in a common
/// network.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct NoCommonSubnet {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}
/// A cable between two routers with addresses in a common network, but `ospf` on neither end.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct AddressWithoutOspf {
    pub interface: InterfaceRef,
    pub far_end: InterfaceRef,
}

/// A NetBox VLAN.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanRef {
    pub id: u32,
    pub vid: u16,
    pub name: Box<str>,
}
/// More than one device has an address in the VLAN within one domain (`topology::vlan_domain`):
/// two gateways in one network. A switch giving the VLAN on L2 only has no address in it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanWithSeveralGateways {
    pub vlan: VlanRef,
    /// the interfaces with the addresses, on different devices
    pub interfaces: Box<[InterfaceRef]>,
}
/// No device has an address in the VLAN within one domain: its clients reach nothing. Not for
/// the management VLAN of a WLAN group, which CAPsMAN uses on L2.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanWithoutGateway {
    pub vlan: VlanRef,
    /// the interfaces with the VLAN untagged in that domain
    pub interfaces: Box<[InterfaceRef]>,
}
/// An Ethernet port carries tagged VLANs (its own, or its bridge's): not wanted, a VLAN goes to
/// another device over VXLAN (`vxlan_vni` of its group), own APs and switches over a direct
/// link.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct TaggedVlanOnPort {
    pub interface: InterfaceRef,
    pub vlans: Vec<VlanRef>,
}
/// A VLAN interface with a network whose VLAN reaches nobody: no other interface of the device
/// carries it (port, bridge), no WLAN has it, and no VXLAN or cable joins another device with it.
/// „VLAN am Port“ puts it on a port.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanWithoutPort {
    pub interface: InterfaceRef,
    pub vlan: VlanRef,
}
/// A part of a radio link NetBox doesn't have.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Enum)]
pub enum RadioPathPart {
    /// the cable from the bridge device to a router
    RouterCable,
    /// the wireless link to the other bridge device
    WirelessLink,
    /// the SSID of the wireless link
    Ssid,
    /// the cable from the other bridge device to a router
    PeerRouterCable,
}
/// A radio link from `radio` (a bridge device's) lacks `missing` in NetBox: the provisioner
/// can't set up the way between the two routers.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct RadioPathIncomplete {
    pub radio: InterfaceRef,
    pub missing: Box<[RadioPathPart]>,
}
/// The label of a port cabled to a RouterOS device doesn't name it (`None`: no label). The
/// generated port name carries it (`e02-ap1`), and „Verbindung“ sets it so.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct LabelNotFarEnd {
    pub interface: InterfaceRef,
    pub label: Option<Box<str>>,
    pub far_end: InterfaceRef,
}

/// A WLAN of `group` without a VLAN: its CAPs forward the clients themselves into the bridge
/// of the WLAN's VLAN, which carries them over the VXLAN to their network, so without one the
/// clients connect and reach nothing (no bridge, no VXLAN on the CAPs).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanWithoutVlan {
    /// NetBox id of the Wireless LAN
    pub id: u32,
    pub ssid: Box<str>,
    pub group: WlanGroupRef,
}
/// A Wireless LAN Group with APs (devices with it in `wlan_group`) but no `controller`: the
/// provisioner leaves the group out, and generating fails for its APs (`MissingController`).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanGroupWithoutController {
    pub group: WlanGroupRef,
}
/// A NetBox Wireless LAN Group.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanGroupRef {
    pub id: u32,
    pub name: Box<str>,
}

impl Topology {
    /// Every finding, the worst first.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }
    /// The findings about the devices of `site`.
    pub fn site_findings(&self, site: SiteId) -> Vec<Finding> {
        let devices = self
            .sites
            .get(&site)
            .map(|d| &d.devices[..])
            .unwrap_or_default();
        self.findings
            .iter()
            .filter(|finding| finding.devices.iter().any(|d| devices.contains(d)))
            .cloned()
            .collect()
    }
    /// The topology with its findings, which are computed through the access types on an
    /// `Arc` of it.
    pub(super) fn with_findings(self) -> Topology {
        let topology = Arc::new(self);
        let findings = collect(&topology);
        let mut topology =
            Arc::into_inner(topology).expect("no access to the topology left after collect");
        topology.findings = findings;
        topology
    }
}

fn collect(topo: &Arc<Topology>) -> Box<[Finding]> {
    let mut findings = Vec::new();
    pools(topo, &mut findings);
    wlans(topo, &mut findings);
    vlans(topo, &mut findings);
    forwards(topo, &mut findings);
    let mut devices = topo
        .list_devices()
        .filter(DeviceAccess::has_routeros)
        .collect::<Vec<_>>();
    devices.sort_by(|a, b| a.name().cmp(b.name()));
    for device in &devices {
        device_findings(device, &mut findings);
    }
    watchdogs(topo, &devices, &mut findings);
    internal_firewalls(topo, &devices, &mut findings);
    routed_by_cpu(&devices, &mut findings);
    vpn_hubs(topo, &mut findings);
    tunnel_endpoints(topo, &mut findings);
    misplaced_tunnels(topo, &mut findings);
    findings.sort_by_key(|finding| finding.severity);
    findings.into_boxed_slice()
}

/// The networks tagged `guest` or `protected` (`topology::internal_firewall`) at the
/// interfaces of `devices`: a gateway with `ospf` (`InternalFirewallOnOspf`), prefixes of one
/// network with different tags (`InternalFirewallTagsDiffer`), and a tagged prefix without a
/// gateway (`InternalFirewallWithoutGateway`).
fn internal_firewalls(topo: &Arc<Topology>, devices: &[DeviceAccess], findings: &mut Vec<Finding>) {
    let prefix_ref = |prefix: &IpPrefixAccess| PrefixRef {
        id: prefix.id().0,
        prefix: prefix
            .prefix()
            .map(|net| net.to_string())
            .unwrap_or_default()
            .into(),
    };
    let tags = |prefix: &IpPrefixAccess| {
        prefix
            .data()
            .map(|d| (d.firewall.guest, d.firewall.protected))
            .unwrap_or_default()
    };
    let mut with_gateway = HashSet::new();
    for device in devices {
        for interface in device.interfaces() {
            let prefixes = interface
                .ips()
                .iter()
                .filter_map(IpAddressAccess::prefix)
                .collect::<Vec<_>>();
            with_gateway.extend(prefixes.iter().map(AccessTopology::id));
            let Some(tagged) = prefixes.iter().find(|p| tags(p) != (false, false)) else {
                continue;
            };
            if interface.use_ospf() {
                findings.push(Finding {
                    severity: Severity::Error,
                    devices: Box::new([device.id()]),
                    kind: FindingKind::InternalFirewallOnOspf(InternalFirewallOnOspf {
                        interface: interface_ref(&interface),
                        prefix: prefix_ref(tagged),
                    }),
                });
            }
            if let Some(other) = prefixes.iter().find(|p| tags(p) != tags(tagged)) {
                findings.push(Finding {
                    severity: Severity::Warning,
                    devices: Box::new([device.id()]),
                    kind: FindingKind::InternalFirewallTagsDiffer(InternalFirewallTagsDiffer {
                        interface: interface_ref(&interface),
                        prefix: prefix_ref(tagged),
                        other: prefix_ref(other),
                    }),
                });
            }
        }
    }
    let mut without = topo
        .ip_prefixes
        .iter()
        .filter(|(id, data)| {
            (data.firewall.guest || data.firewall.protected) && !with_gateway.contains(*id)
        })
        .map(|(id, _)| IpPrefixAccess::create(topo.clone(), *id))
        .collect::<Vec<_>>();
    without.sort_by_key(AccessTopology::id);
    for prefix in without {
        findings.push(Finding {
            severity: Severity::Warning,
            devices: Box::default(),
            kind: FindingKind::InternalFirewallWithoutGateway(InternalFirewallWithoutGateway {
                prefix: prefix_ref(&prefix),
            }),
        });
    }
}

/// The interfaces of `devices` whose switch routes in hardware but a firewall must see what they
/// route (`RoutedByCpu`, `device::ros::l3hw`).
fn routed_by_cpu(devices: &[DeviceAccess], findings: &mut Vec<Finding>) {
    for device in devices {
        let profile = device.hw_profile().ok().flatten();
        if !SwitchChips::of_device(profile.as_ref(), device.device_type().as_bytes())
            .route_in_hardware()
        {
            continue;
        }
        let gateways = device.gateway_firewalls();
        let mut interfaces = device.interfaces().into_vec();
        interfaces.sort_by_cached_key(|interface| naturalize_interface(interface.name()));
        for interface in interfaces {
            let reason = if interface.is_nat() || interface.is_internet() {
                CpuRoute::Uplink
            } else if gateways.iter().any(|g| *g.interface == *interface.name()) {
                CpuRoute::InternalFirewall
            } else {
                continue;
            };
            findings.push(Finding {
                severity: Severity::Warning,
                devices: Box::new([device.id()]),
                kind: FindingKind::RoutedByCpu(RoutedByCpu {
                    interface: interface_ref(&interface),
                    reason,
                }),
            });
        }
    }
}

/// The ends of the WireGuard tunnels at RouterOS devices the provisioner generates (not
/// `planned`): one others connect to without an address (`TunnelEndUnreachable`), and a role
/// that contradicts the devices' `vpn_hub` (`HubRoleContradicts`).
fn vpn_hubs(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    let mut tunnels = topo
        .tunnels()
        .iter()
        .filter(|(_, t)| &*t.encapsulation == "wireguard" && &*t.status != "planned")
        .collect::<Vec<_>>();
    tunnels.sort_by_key(|(id, _)| **id);
    let at = |end: &TunnelEnd| end.interface.and_then(|i| topo.get_interface_by_id(i));
    let hub = |interface: &InterfaceAccess| interface.device().and_then(|d| d.vpn_hub());
    for (id, tunnel) in tunnels {
        let tunnel_ref = TunnelRef {
            id: id.0,
            name: tunnel.name.clone(),
        };
        for (index, end) in tunnel.ends.iter().enumerate() {
            let Some(interface) = at(end) else {
                continue;
            };
            let Some(device) = interface.device().filter(DeviceAccess::has_routeros) else {
                continue;
            };
            let other = tunnel
                .ends
                .iter()
                .enumerate()
                .find(|(other, _)| *other != index)
                .map(|(_, other)| (other, at(other)));
            let own_hub = device.vpn_hub();
            let other_hub = other
                .as_ref()
                .map(|(_, other)| other.as_ref().and_then(hub));
            let out = connects_out(own_hub, &end.role, other_hub);
            let other_out = match &other {
                Some((other, _)) => connects_out(other_hub.flatten(), &other.role, Some(own_hub)),
                None => !out,
            };
            if (!out || other_out)
                && end.outside_ip.is_none()
                && end.endpoint.is_none()
                && device.loopback_ipv6().is_none()
            {
                findings.push(Finding {
                    severity: Severity::Error,
                    devices: Box::new([device.id()]),
                    kind: FindingKind::TunnelEndUnreachable(TunnelEndUnreachable {
                        interface: interface_ref(&interface),
                        tunnel: tunnel_ref.clone(),
                    }),
                });
            }
            let contradicts = match &*end.role {
                "hub" => own_hub.is_none() || other_hub.is_some_and(|other| other > own_hub),
                "spoke" => other_hub.is_some_and(|other| other < own_hub),
                _ => false,
            };
            if contradicts {
                findings.push(Finding {
                    severity: Severity::Warning,
                    devices: Box::new([device.id()]),
                    kind: FindingKind::HubRoleContradicts(HubRoleContradicts {
                        interface: interface_ref(&interface),
                        tunnel: tunnel_ref.clone(),
                        role: end.role.clone(),
                        hub: own_hub,
                        other: other
                            .as_ref()
                            .and_then(|(_, other)| other.as_ref().map(interface_ref)),
                        other_hub: other_hub.flatten(),
                    }),
                });
            }
        }
    }
}

/// The ends of the tunnels the provisioner generates (not `planned`) at an interface that
/// can't be a tunnel's (`TunnelAtWrongInterface`), as `device::ros::tunnel::misplaced` fails
/// the device for them.
fn misplaced_tunnels(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    use crate::device::ros::tunnel;
    let mut tunnels = topo
        .tunnels()
        .iter()
        .filter(|(_, t)| tunnel::GENERATED.contains(&&*t.encapsulation) && &*t.status != "planned")
        .collect::<Vec<_>>();
    tunnels.sort_by_key(|(id, _)| **id);
    for (id, data) in tunnels {
        for end in data.ends.iter() {
            let Some(interface) = end.interface.and_then(|i| topo.get_interface_by_id(i)) else {
                continue;
            };
            let Some(device) = interface.device().filter(DeviceAccess::has_routeros) else {
                continue;
            };
            if tunnel::fits(&interface) {
                continue;
            }
            findings.push(Finding {
                severity: Severity::Error,
                devices: Box::new([device.id()]),
                kind: FindingKind::TunnelAtWrongInterface(TunnelAtWrongInterface {
                    interface: interface_ref(&interface),
                    tunnel: TunnelRef {
                        id: id.0,
                        name: data.name.clone(),
                    },
                }),
            });
        }
    }
}

/// The ends of the tunnels the provisioner generates (not `planned`) with BGP groups whose
/// address lies in a prefix those groups carry (`TunnelEndpointCarried`).
fn tunnel_endpoints(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    use crate::device::ros::tunnel;
    let mut tunnels = topo
        .tunnels()
        .iter()
        .filter(|(_, t)| {
            tunnel::GENERATED.contains(&&*t.encapsulation)
                && &*t.status != "planned"
                && !t.bgp_groups.is_empty()
        })
        .collect::<Vec<_>>();
    if tunnels.is_empty() {
        return;
    }
    tunnels.sort_by_key(|(id, _)| **id);
    let carried = topo.bgp_prefixes();
    for (id, data) in tunnels {
        for end in data.ends.iter() {
            let Some(interface) = end.interface.and_then(|i| topo.get_interface_by_id(i)) else {
                continue;
            };
            let Some(device) = interface.device().filter(DeviceAccess::has_routeros) else {
                continue;
            };
            let Some(address) = tunnel::outside(topo, end) else {
                continue;
            };
            let Some(prefix) = carried
                .iter()
                .filter(|prefix| prefix.net.contains(&address))
                .filter(|prefix| prefix.groups.iter().any(|g| data.bgp_groups.contains(g)))
                .min_by_key(|prefix| prefix.net.prefix_len())
            else {
                continue;
            };
            findings.push(Finding {
                severity: Severity::Error,
                devices: Box::new([device.id()]),
                kind: FindingKind::TunnelEndpointCarried(TunnelEndpointCarried {
                    interface: interface_ref(&interface),
                    tunnel: TunnelRef {
                        id: id.0,
                        name: data.name.clone(),
                    },
                    address: address.to_string().into(),
                    prefix: prefix.net.to_string().into(),
                }),
            });
        }
    }
}

/// The watchdog targets of `devices`: none where one is expected (`NoWayToRoot`), or one that
/// can't be read (`WatchdogTargetInvalid`).
fn watchdogs(topo: &Arc<Topology>, devices: &[DeviceAccess], findings: &mut Vec<Finding>) {
    let tree = ManagementTree::of(topo, topo.management_proxy());
    for device in devices {
        let kind = match device.watchdog_target() {
            WatchdogTarget::Invalid(value) => {
                FindingKind::WatchdogTargetInvalid(WatchdogTargetInvalid {
                    device: device_ref(device),
                    value,
                })
            }
            WatchdogTarget::Parent
                if !tree.is_root(device.id()) && tree.parent(device.id()).is_none() =>
            {
                FindingKind::NoWayToRoot(NoWayToRoot {
                    device: device_ref(device),
                })
            }
            _ => continue,
        };
        let severity = match kind {
            FindingKind::WatchdogTargetInvalid(_) => Severity::Error,
            _ => Severity::Warning,
        };
        findings.push(Finding {
            severity,
            devices: [device.id()].into(),
            kind,
        });
    }
}

fn pools(topo: &Topology, findings: &mut Vec<Finding>) {
    for (pool, version) in [
        (PrefixPool::Loopback, IpVersion::V4),
        (PrefixPool::Loopback, IpVersion::V6),
        (PrefixPool::Transfer, IpVersion::V4),
    ] {
        let prefixes = topo
            .ip_prefixes
            .iter()
            .filter(|(_, p)| p.pool == Some(pool) && version_of(&p.prefix) == version)
            .collect::<Vec<_>>();
        if prefixes.is_empty() {
            findings.push(Finding {
                severity: Severity::Warning,
                devices: Box::new([]),
                kind: FindingKind::PoolMissing(PoolMissing { pool, version }),
            });
            continue;
        }
        // (size, used) per scope whose pool it is, none first
        let mut by_scope = BTreeMap::<Option<&Scope>, (u128, u128)>::new();
        for (id, prefix) in prefixes {
            let (size, used) = by_scope.entry(topo.scope_of_prefix(*id)).or_default();
            *size = size.saturating_add(host_count(&prefix.prefix));
            *used = used.saturating_add(match pool {
                PrefixPool::Loopback | PrefixPool::TunnelEndpoint => {
                    topo.ip_addresses
                        .values()
                        .filter(|a| prefix.prefix.contains(&a.ip.addr()))
                        .count() as u128
                }
                PrefixPool::Transfer => prefix
                    .children
                    .iter()
                    .filter_map(|child| topo.ip_prefixes.get(child))
                    .map(|child| host_count(&child.prefix))
                    .sum(),
            });
        }
        for (scope, (size, used)) in by_scope {
            let free = size.saturating_sub(used);
            if free * 10 < size {
                findings.push(Finding {
                    severity: Severity::Warning,
                    devices: Box::new([]),
                    kind: FindingKind::PoolNearlyFull(PoolNearlyFull {
                        pool,
                        version,
                        scope: scope.map(|scope| ScopeRef::of(topo, scope)),
                        free: u64::try_from(free).unwrap_or(u64::MAX).into(),
                        size: u64::try_from(size).unwrap_or(u64::MAX).into(),
                    }),
                });
            }
        }
    }
}

/// The services with `forward` that don't open what they say (`topology::forwards`), at the
/// routers concerned and the service's device.
fn forwards(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    let forwards = topo.forwards();
    let service_ref = |id: ServiceId| ServiceRef {
        id: id.0,
        name: topo
            .services
            .get(&id)
            .map(|s| s.name.clone())
            .unwrap_or_default(),
    };
    let own_device = |id: ServiceId| topo.services.get(&id).and_then(|s| s.device);
    let device = |id: DeviceId| topo.get_device_by_id(&id);
    for unrouted in forwards.unrouted {
        findings.push(Finding {
            severity: Severity::Error,
            devices: own_device(unrouted.service).into_iter().collect(),
            kind: FindingKind::ForwardWithoutRouter(ForwardWithoutRouter {
                service: service_ref(unrouted.service),
                address: address_ref(&IpAddressAccess::create(topo.clone(), unrouted.address)),
                site: SiteRef {
                    id: unrouted.site.0,
                    name: topo
                        .sites
                        .get(&unrouted.site)
                        .map(|s| s.name.clone())
                        .unwrap_or_default(),
                },
            }),
        });
    }
    for (service, address) in forwards.without_site {
        findings.push(Finding {
            severity: Severity::Error,
            devices: own_device(service).into_iter().collect(),
            kind: FindingKind::ForwardWithoutSite(ForwardWithoutSite {
                service: service_ref(service),
                address: address_ref(&IpAddressAccess::create(topo.clone(), address)),
            }),
        });
    }
    for taken in forwards.taken {
        let Some(router) = device(taken.router) else {
            continue;
        };
        findings.push(Finding {
            severity: Severity::Error,
            devices: [taken.router]
                .into_iter()
                .chain(own_device(taken.service))
                .collect(),
            kind: FindingKind::ForwardPortTaken(ForwardPortTaken {
                service: service_ref(taken.service),
                port: taken.port.to_string().into(),
                router: device_ref(&router),
                by: service_ref(taken.by),
            }),
        });
    }
    for service in forwards.incomplete {
        findings.push(Finding {
            severity: Severity::Warning,
            devices: own_device(service).into_iter().collect(),
            kind: FindingKind::ForwardIncomplete(ForwardIncomplete {
                service: service_ref(service),
            }),
        });
    }
}

/// The groups without a controller, at their APs; the WLANs without a VLAN, at the group's
/// controller and APs.
fn wlans(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    let mut without_controller = topo
        .wlan_groups_without_controller
        .iter()
        .collect::<Vec<_>>();
    without_controller.sort_by(|a, b| a.1.cmp(b.1));
    for (id, name) in without_controller {
        let mut aps = topo
            .list_devices()
            .filter(DeviceAccess::has_routeros)
            .filter(|device| device.wlan_ap_of().is_some_and(|group| group.id() == *id))
            .collect::<Vec<_>>();
        if aps.is_empty() {
            continue; // nothing is built from it
        }
        aps.sort_by(|a, b| a.name().cmp(b.name()));
        findings.push(Finding {
            severity: Severity::Error,
            devices: aps.iter().map(DeviceAccess::id).collect(),
            kind: FindingKind::WlanGroupWithoutController(WlanGroupWithoutController {
                group: WlanGroupRef {
                    id: id.0,
                    name: name.clone(),
                },
            }),
        });
    }
    let mut groups = topo
        .wlan_groups
        .keys()
        .map(|id| WlanGroupAccess::create(topo.clone(), *id))
        .collect::<Vec<_>>();
    groups.sort_by(|a, b| a.name().cmp(&b.name()));
    for group in groups {
        let devices = group
            .controller()
            .into_iter()
            .chain(group.aps())
            .filter(DeviceAccess::has_routeros)
            .map(|device| device.id())
            .collect::<Box<[_]>>();
        let mut wlans = group
            .wlan()
            .filter(|wlan| wlan.vlan().is_none())
            .collect::<Vec<_>>();
        wlans.sort_by(|a, b| a.ssid().cmp(&b.ssid()));
        for wlan in wlans {
            findings.push(Finding {
                severity: Severity::Error,
                devices: devices.clone(),
                kind: FindingKind::WlanWithoutVlan(WlanWithoutVlan {
                    id: wlan.id().0,
                    ssid: wlan.ssid().unwrap_or_default().into(),
                    group: WlanGroupRef {
                        id: group.id().0,
                        name: group.name().unwrap_or_default().into(),
                    },
                }),
            });
        }
    }
}

/// One gateway per VLAN domain.
fn vlans(topo: &Arc<Topology>, findings: &mut Vec<Finding>) {
    let mut vlans = topo.list_vlans().collect::<Vec<_>>();
    vlans.sort_by_key(|vlan| (vlan.vlan_id(), vlan.id.0));
    for vlan in vlans {
        let Some(vlan_ref) = vlan_ref(&vlan) else {
            continue;
        };
        for domain in vlan_domain::domains(&vlan) {
            let devices = domain
                .iter()
                .filter_map(|id| topo.get_device_by_id(id))
                .collect::<Vec<_>>();
            let gateways = devices
                .iter()
                .map(|device| (device, vlan_domain::l3_interfaces(&vlan, device)))
                .filter(|(_, l3)| !l3.is_empty())
                .collect::<Vec<_>>();
            // CAPsMAN finds its CAPs in a management VLAN on L2, it needs no gateway
            let management = topo
                .wlan_groups
                .values()
                .any(|g| g.mgmt_vlan == Some(vlan.id));
            match gateways.len() {
                0 if management => {}
                0 => {
                    let interfaces = devices
                        .iter()
                        .flat_map(|device| device.interfaces().into_vec())
                        .filter(|i| i.untagged_vlan().map(|v| v.id) == Some(vlan.id))
                        .map(|i| interface_ref(&i))
                        .collect::<Vec<_>>();
                    findings.push(Finding {
                        severity: Severity::Warning,
                        devices: domain.iter().copied().collect(),
                        kind: FindingKind::VlanWithoutGateway(VlanWithoutGateway {
                            vlan: vlan_ref.clone(),
                            interfaces: interfaces.into(),
                        }),
                    });
                }
                1 => {}
                _ => findings.push(Finding {
                    severity: Severity::Error,
                    devices: gateways.iter().map(|(device, _)| device.id()).collect(),
                    kind: FindingKind::VlanWithSeveralGateways(VlanWithSeveralGateways {
                        vlan: vlan_ref.clone(),
                        interfaces: gateways
                            .iter()
                            .flat_map(|(_, l3)| l3.iter().map(interface_ref))
                            .collect(),
                    }),
                }),
            }
        }
    }
}

pub(crate) fn vlan_ref(vlan: &VlanAccess) -> Option<VlanRef> {
    Some(VlanRef {
        id: vlan.id.0,
        vid: vlan.vlan_id()?,
        name: vlan.name().unwrap_or_default().into(),
    })
}

/// A label naming the device: one contains the other, compared without case and anything but
/// letters and digits (`AP1` names `lab-ap1`, `SXT A` names `lab-sxt-a`).
pub(crate) fn names(label: &str, device: &str) -> bool {
    let plain = |text: &str| {
        text.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect::<String>()
    };
    let (label, device) = (plain(label), plain(device));
    !label.is_empty() && (device.contains(&label) || label.contains(&device))
}

fn device_findings(device: &DeviceAccess, findings: &mut Vec<Finding>) {
    let topo = device.topology();
    let mut push = |severity, devices: &[DeviceId], kind| {
        findings.push(Finding {
            severity,
            devices: devices.into(),
            kind,
        })
    };
    let this = [device.id()];
    let mut namesakes = topo
        .list_devices()
        .filter(|other| other.id() != device.id() && other.name() == device.name())
        .map(|other| device_ref(&other))
        .collect::<Vec<_>>();
    if !namesakes.is_empty() {
        namesakes.sort_by_key(|other| other.id);
        push(
            Severity::Warning,
            &this,
            FindingKind::DeviceNameTaken(DeviceNameTaken {
                device: device_ref(device),
                others: namesakes,
            }),
        );
    }
    let interfaces = device.interfaces();
    if !interfaces
        .iter()
        .any(|i| i.name() == "lo" && port_type(i) == Some(PortType::Loopback))
    {
        push(
            Severity::Error,
            &this,
            FindingKind::NoLoopback(NoLoopback {
                device: device_ref(device),
            }),
        );
    }
    if device.has_routeros() {
        match device.hw_profile() {
            Err(error) => push(
                Severity::Error,
                &this,
                FindingKind::BoardProfileInvalid(BoardProfileInvalid {
                    device: device_ref(device),
                    device_type: device.device_type().into(),
                    error: error.to_string().into(),
                }),
            ),
            Ok(None) if !device_type_has_ports(device.device_type()) => push(
                Severity::Error,
                &this,
                FindingKind::DeviceTypeWithoutProfile(DeviceTypeWithoutProfile {
                    device: device_ref(device),
                    device_type: device.device_type().into(),
                }),
            ),
            Ok(_) => {}
        }
    }
    if crate::device::ros::radio::needs_country(device)
        && crate::device::ros::radio::country_settings(device).is_err()
    {
        push(
            Severity::Error,
            &this,
            FindingKind::NoCountry(NoCountry {
                device: device_ref(device),
                site: device
                    .data()
                    .and_then(|d| d.site)
                    .zip(device.site())
                    .map(|(id, site)| SiteRef {
                        id: id.0,
                        name: site.name().into(),
                    }),
                region: device.country().map(Into::into),
            }),
        );
    }
    match device.primary_ip_v4() {
        // OSPF takes its router ID from it, and the provisioner reaches the device there
        None => push(
            Severity::Error,
            &this,
            FindingKind::NoPrimaryIpv4(NoPrimaryIpv4 {
                device: device_ref(device),
            }),
        ),
        Some(address) => {
            let interface = address.interface();
            if interface.as_ref().map(InterfaceAccess::name) == Some("lo")
                && !interfaces.iter().any(InterfaceAccess::use_ospf)
            {
                push(
                    Severity::Error,
                    &this,
                    FindingKind::LoopbackWithoutOspf(LoopbackWithoutOspf {
                        device: device_ref(device),
                        address: address_ref(&address),
                    }),
                );
            }
            if interface.as_ref().map(InterfaceAccess::name) != Some("lo") {
                push(
                    Severity::Warning,
                    &this,
                    FindingKind::PrimaryIpv4NotOnLoopback(PrimaryIpv4NotOnLoopback {
                        device: device_ref(device),
                        address: address_ref(&address),
                        interface: interface.as_ref().map(interface_ref),
                    }),
                )
            }
        }
    }
    let mut interfaces = interfaces.into_vec();
    interfaces.sort_by(|a, b| a.name().cmp(b.name()));
    for interface in &interfaces {
        // the interface's one DHCP server serves the networks with a pool or a static lease
        // (`static-only`), a network without (the `/31` to the router at the other end of a
        // radio bridge without RouterOS) only needs no clients
        let serves = interface.ips().iter().any(|address| {
            address.prefix().is_some_and(|prefix| {
                matches!(prefix.prefix(), Some(IpNet::V4(net)) if dhcp_serves_v4(&prefix, net))
            })
        });
        for address in interface.ips() {
            let Some(net) = address.net() else { continue };
            // a /32 or /128 (a loopback) needs no prefix of its own
            if net.prefix_len() < net.max_prefix_len() && address.prefix().is_none() {
                let dhcp = interface.is_enable_dhcp_server();
                push(
                    if dhcp {
                        Severity::Error
                    } else {
                        Severity::Warning
                    },
                    &this,
                    FindingKind::AddressWithoutPrefix(AddressWithoutPrefix {
                        interface: interface_ref(interface),
                        address: address_ref(&address),
                        dhcp,
                    }),
                );
            }
            if interface.is_enable_dhcp_server()
                && !serves
                && let IpNet::V4(v4) = net
            {
                let empty = match address.prefix() {
                    Some(prefix) => match prefix.prefix() {
                        Some(IpNet::V4(prefix_net)) if !dhcp_serves_v4(&prefix, prefix_net) => {
                            Some(Some(PrefixRef {
                                id: prefix.id().0,
                                prefix: prefix_net.to_string().into(),
                            }))
                        }
                        _ => None,
                    },
                    None => (v4.prefix_len() == 32).then_some(None),
                };
                if let Some(prefix) = empty {
                    push(
                        Severity::Error,
                        &this,
                        FindingKind::DhcpPoolEmpty(DhcpPoolEmpty {
                            interface: interface_ref(interface),
                            address: address_ref(&address),
                            prefix,
                        }),
                    );
                }
            }
            // a client the server should give a static lease, without the MAC it needs
            if interface.is_enable_dhcp_server() && matches!(net, IpNet::V4(_)) {
                for client in address.prefix().iter().flat_map(|prefix| prefix.ips()) {
                    let Some(client_interface) = client.interface() else {
                        continue;
                    };
                    let Some(client_device) = client_interface.device() else {
                        continue;
                    };
                    if matches!(client.addr(), Some(IpAddr::V4(_)))
                        && !client_device.has_routeros()
                        && client_interface.mac().is_none()
                        && !client_interface.macs().is_empty()
                    {
                        push(
                            Severity::Error,
                            &[device.id(), client_device.id()],
                            FindingKind::LeaseMacNotPrimary(LeaseMacNotPrimary {
                                interface: interface_ref(&client_interface),
                                address: address_ref(&client),
                                macs: client_interface.macs().into(),
                                server: interface_ref(interface),
                            }),
                        );
                    }
                }
            }
        }
        if matches!(
            port_type(interface),
            Some(PortType::Ethernet | PortType::Wireless)
        ) && interface.external_port().is_none()
        {
            push(
                Severity::Warning,
                &this,
                FindingKind::PortLikeName(PortLikeName {
                    interface: interface_ref(interface),
                }),
            );
        }
        if interface.has_wireless_link() && interface.radio().is_none() {
            push(
                Severity::Warning,
                &this,
                FindingKind::RadioWithoutRole(RadioWithoutRole {
                    interface: interface_ref(interface),
                }),
            );
        }
        if matches!(interface.external_port(), Some(PhysicalPortId::Wlan(_)))
            && wifi_only_device(
                device.hw_profile().ok().flatten().as_ref(),
                device.device_type(),
            )
        {
            push(
                Severity::Error,
                &this,
                FindingKind::WlanPortOnWifiBoard(WlanPortOnWifiBoard {
                    interface: interface_ref(interface),
                    device_type: device.device_type().into(),
                }),
            );
        }
        if interface.is_nat() && !interface.is_internet() {
            push(
                Severity::Warning,
                &this,
                FindingKind::NatWithoutInternet(NatWithoutInternet {
                    interface: interface_ref(interface),
                }),
            );
        }
        if port_type(interface) == Some(PortType::Ethernet) {
            let tagged = match interface.tagged_vlans().collect::<Vec<_>>() {
                own if !own.is_empty() => own,
                _ if interface.untagged_vlan().is_none() => interface
                    .bridge()
                    .map(|bridge| bridge.tagged_vlans().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            if !tagged.is_empty() {
                push(
                    Severity::Warning,
                    &this,
                    FindingKind::TaggedVlanOnPort(TaggedVlanOnPort {
                        interface: interface_ref(interface),
                        vlans: tagged.iter().filter_map(vlan_ref).collect(),
                    }),
                );
            }
        }
        if let Some(far_end) = interface.connected_interfaces().into_iter().find(|far| {
            far.device()
                .is_some_and(|d| d.has_routeros() && d.id() != device.id())
        }) && let Some(far_device) = far_end.device()
            && !interface
                .label()
                .is_some_and(|label| names(label, far_device.name()))
        {
            push(
                Severity::Hint,
                &this,
                FindingKind::LabelNotFarEnd(LabelNotFarEnd {
                    interface: interface_ref(interface),
                    label: interface.label().map(Into::into),
                    far_end: interface_ref(&far_end),
                }),
            );
        }
        if port_type(interface).is_none()
            && !interface.is_bridge()
            && !interface.ips().is_empty()
            && let Some(vlan) = interface.untagged_vlan()
            && let Some(vlan_ref) = vlan_ref(&vlan)
            // a switched off WLAN is the resident's choice: its VLAN isn't forgotten
            && vlan.all_wlans().next().is_none()
            && !interfaces.iter().any(|other| {
                other.id() != interface.id()
                    && other.carried_vlans().iter().any(|v| v.id == vlan.id)
            })
            && vlan_domain::domain_of(&vlan, device).len() <= 1
        {
            push(
                Severity::Warning,
                &this,
                FindingKind::VlanWithoutPort(VlanWithoutPort {
                    interface: interface_ref(interface),
                    vlan: vlan_ref,
                }),
            );
        }
        if let Some(data) = interface.data() {
            for vlan in data.vlan.iter().chain(data.tagged_vlans.iter()) {
                if !topo.vlans.contains_key(vlan) {
                    push(
                        Severity::Warning,
                        &this,
                        FindingKind::VlanWithoutGroup(VlanWithoutGroup {
                            interface: interface_ref(interface),
                            vlan: vlan.0,
                        }),
                    );
                }
            }
        }
        for far_end in interface.connected_interfaces() {
            let Some(far_device) = far_end.device().filter(DeviceAccess::has_routeros) else {
                continue;
            };
            // both ends are looked at, report it from one
            if far_end.id() < interface.id() {
                continue;
            }
            let both = [device.id(), far_device.id()];
            let mtu = interface.mtu().unwrap_or(DEFAULT_MTU);
            let far_mtu = far_end.mtu().unwrap_or(DEFAULT_MTU);
            if mtu != far_mtu {
                push(
                    Severity::Error,
                    &both,
                    FindingKind::MtuMismatch(MtuMismatch {
                        interface: interface_ref(interface),
                        mtu,
                        far_end: interface_ref(&far_end),
                        far_mtu,
                    }),
                );
            }
            let near = interface.bridge().unwrap_or_else(|| interface.clone());
            let far = far_end.bridge().unwrap_or_else(|| far_end.clone());
            let near_nets = ipv4_nets(&near);
            let far_nets = ipv4_nets(&far);
            // an end without address is L2 only (a bridge device), OSPF doesn't stop there
            if near_nets.is_empty() || far_nets.is_empty() {
                continue;
            }
            let common = near_nets
                .iter()
                .any(|a| far_nets.iter().any(|b| a.trunc() == b.trunc()));
            if near.use_ospf() != far.use_ospf() {
                let (with, without) = if near.use_ospf() {
                    (&near, &far)
                } else {
                    (&far, &near)
                };
                push(
                    Severity::Error,
                    &both,
                    FindingKind::OspfOnOneEnd(OspfOnOneEnd {
                        interface: interface_ref(with),
                        far_end: interface_ref(without),
                    }),
                );
            }
            if !common {
                push(
                    Severity::Error,
                    &both,
                    FindingKind::NoCommonSubnet(NoCommonSubnet {
                        interface: interface_ref(&near),
                        far_end: interface_ref(&far),
                    }),
                );
            } else if !near.use_ospf() && !far.use_ospf() {
                push(
                    Severity::Hint,
                    &both,
                    FindingKind::AddressWithoutOspf(AddressWithoutOspf {
                        interface: interface_ref(&near),
                        far_end: interface_ref(&far),
                    }),
                );
            }
        }
    }
    if device.is_bridge_device() {
        radio_path(device, findings);
    }
}

/// What a bridge device's radio link lacks, said once per link: from the end with the lower
/// id, or from this one where the other is missing.
fn radio_path(device: &DeviceAccess, findings: &mut Vec<Finding>) {
    for RowOf { row, .. } in device.interface_rows() {
        let Some(path) = row
            .radio_path
            .filter(|_| row.task == InterfaceTask::RadioLink)
        else {
            continue;
        };
        let Some(radio) = path.radio.clone() else {
            continue;
        };
        if path
            .peer_radio
            .as_ref()
            .is_some_and(|peer| peer.device.id < device.id().0)
        {
            continue;
        }
        let missing = [
            (path.router_port.is_none(), RadioPathPart::RouterCable),
            (path.peer_radio.is_none(), RadioPathPart::WirelessLink),
            (
                path.peer_radio.is_some() && path.ssid.is_none(),
                RadioPathPart::Ssid,
            ),
            (
                path.peer_radio.is_some() && path.peer_router_port.is_none(),
                RadioPathPart::PeerRouterCable,
            ),
        ]
        .into_iter()
        .filter_map(|(missing, part)| missing.then_some(part))
        .collect::<Vec<_>>();
        if missing.is_empty() {
            continue;
        }
        let devices = [
            Some(device.id().0),
            path.router_port.as_ref().map(|p| p.device.id),
            path.peer_radio.as_ref().map(|p| p.device.id),
            path.peer_router_port.as_ref().map(|p| p.device.id),
        ]
        .into_iter()
        .flatten()
        .map(DeviceId)
        .collect::<std::collections::BTreeSet<_>>();
        findings.push(Finding {
            severity: Severity::Warning,
            devices: devices.into_iter().collect(),
            kind: FindingKind::RadioPathIncomplete(RadioPathIncomplete {
                radio,
                missing: missing.into(),
            }),
        });
    }
}

fn port_type(interface: &InterfaceAccess) -> Option<PortType> {
    interface.data().and_then(|d| d.port_type)
}

fn ipv4_nets(interface: &InterfaceAccess) -> Vec<IpNet> {
    interface
        .ips()
        .iter()
        .filter_map(IpAddressAccess::net)
        .filter(|net| matches!(net, IpNet::V4(_)))
        .collect()
}

fn version_of(net: &IpNet) -> IpVersion {
    match net {
        IpNet::V4(_) => IpVersion::V4,
        IpNet::V6(_) => IpVersion::V6,
    }
}

/// How many addresses `net` spans.
fn host_count(net: &IpNet) -> u128 {
    1u128
        .checked_shl(u32::from(net.max_prefix_len() - net.prefix_len()))
        .unwrap_or(u128::MAX)
}

pub(crate) fn device_ref(device: &DeviceAccess) -> DeviceRef {
    DeviceRef {
        id: device.id().0,
        name: device.name().into(),
        site: device.data().and_then(|d| d.site).map(|site| site.0),
    }
}

pub(crate) fn interface_ref(interface: &InterfaceAccess) -> InterfaceRef {
    InterfaceRef {
        id: interface.id().0,
        name: interface.name().into(),
        device: interface
            .device()
            .as_ref()
            .map(device_ref)
            .unwrap_or(DeviceRef {
                id: 0,
                name: Box::default(),
                site: None,
            }),
    }
}

pub(crate) fn address_ref(address: &IpAddressAccess) -> AddressRef {
    AddressRef {
        id: address.id().0,
        address: address
            .net()
            .map(|net| net.to_string())
            .unwrap_or_default()
            .into(),
    }
}

#[cfg(test)]
mod test;
