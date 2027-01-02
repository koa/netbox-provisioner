//! Scope: The steps of a plan for NetBox; not writing them (`write`).
//!
//! The steps of a [`super::NetboxPlan`]: what it creates, changes or deletes in NetBox.

use super::flags;
use crate::topology::{
    PoeMode, RadioRole, Topology,
    access::{AccessTopology, device::DeviceAccess, interface::InterfaceAccess},
    findings::{IpVersion, VlanRef},
};
use async_graphql::{SimpleObject, Union};

/// One object a plan creates or changes.
#[derive(Debug, Clone, PartialEq, Eq, Union)]
pub enum PlanStep {
    CreateDevice(CreateDevice),
    CreateInterface(CreateInterface),
    CreateAddress(CreateAddress),
    SetPrimaryIp(SetPrimaryIp),
    CreateCable(CreateCable),
    CreatePrefix(CreatePrefix),
    CreateIpRange(CreateIpRange),
    UpdateInterface(UpdateInterface),
    DeleteCable(DeleteCable),
    DeleteAddress(DeleteAddress),
    DeleteIpRange(DeleteIpRange),
    DeletePrefix(DeletePrefix),
    UpdatePort(UpdatePort),
    CreateWirelessLink(CreateWirelessLink),
    UpdateWirelessLink(UpdateWirelessLink),
    DeleteWirelessLink(DeleteWirelessLink),
    UpdatePortVlan(UpdatePortVlan),
    DeleteInterface(DeleteInterface),
    UpdateWirelessLan(UpdateWirelessLan),
    UpdateDeviceLocation(UpdateDeviceLocation),
    UpdateDeviceName(UpdateDeviceName),
    UpdateBoardProfile(UpdateBoardProfile),
    CreateTunnel(CreateTunnel),
    CreateTunnelTermination(CreateTunnelTermination),
    UpdateTunnelTermination(UpdateTunnelTermination),
    DeleteTunnel(DeleteTunnel),
}

/// An object a step refers to: one NetBox has, or the one step `n` of the plan creates
/// (`Planned(n)`, counted from the plan's first step, [`super::NetboxPlan::first`]), which has
/// no id in NetBox before it is written. The preview gives the latter an id of its own
/// (`preview_id`), and a plan computed on that preview gets it back as `Planned`
/// (`in_topology`): a NetBox id and one the provisioner made up never mix.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum ObjectId {
    Netbox(u32),
    Planned(usize),
}

impl ObjectId {
    /// The object with the id `id` in `topology`: one a plan creates if `topology` is the
    /// preview of a plan with that step ([`Topology::planned`]), else NetBox's.
    pub(crate) fn in_topology(topology: &Topology, id: u32) -> ObjectId {
        let step = (u32::MAX - id) as usize;
        if step < topology.planned() {
            ObjectId::Planned(step)
        } else {
            ObjectId::Netbox(id)
        }
    }
    /// Its id in the preview: NetBox's, or one from the top of the range, which NetBox doesn't
    /// hand out.
    pub(crate) fn preview_id(self) -> u32 {
        match self {
            ObjectId::Netbox(id) => id,
            ObjectId::Planned(step) => u32::MAX - step as u32,
        }
    }
    /// Whether a step of the plan creates it.
    pub fn is_planned(self) -> bool {
        matches!(self, ObjectId::Planned(_))
    }
}

/// An object of the topology, as a step refers to it.
pub(crate) trait PlanId {
    /// It, `id` its id in its topology.
    fn plan_id(&self, id: u32) -> ObjectId;
}

impl<A: AccessTopology> PlanId for A {
    fn plan_id(&self, id: u32) -> ObjectId {
        ObjectId::in_topology(&self.topology(), id)
    }
}

/// A device a step refers to, by name.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PlanDevice {
    #[graphql(skip)]
    pub id: ObjectId,
    pub name: Box<str>,
}

/// An interface a step refers to, by name and its device's.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PlanInterface {
    #[graphql(skip)]
    pub id: ObjectId,
    pub name: Box<str>,
    pub device: PlanDevice,
}

/// `device`, as a step refers to it.
pub(crate) fn plan_device(device: &DeviceAccess) -> PlanDevice {
    PlanDevice {
        id: device.plan_id(device.id().0),
        name: device.name().into(),
    }
}

/// `interface`, as a step refers to it.
pub(crate) fn plan_interface(interface: &InterfaceAccess) -> PlanInterface {
    PlanInterface {
        id: interface.plan_id(interface.id().0),
        name: interface.name().into(),
        device: match interface.device() {
            Some(device) => plan_device(&device),
            // NetBox has no interface without a device
            None => PlanDevice {
                id: ObjectId::Netbox(0),
                name: Box::default(),
            },
        },
    }
}

/// A new RouterOS device `name` at the site of `template`, the device it is cabled to: its
/// device type, role and tenant (the template's, which its credentials come from), platform
/// RouterOS. The preview takes the template's site and config context.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateDevice {
    pub name: Box<str>,
    pub site: Box<str>,
    pub device_type: Box<str>,
    pub role: Box<str>,
    #[graphql(skip)]
    pub site_id: u32,
    #[graphql(skip)]
    pub device_type_id: u32,
    /// its manufacturer, for the preview
    #[graphql(skip)]
    pub manufacturer: Box<str>,
    #[graphql(skip)]
    pub role_id: u32,
    #[graphql(skip)]
    pub role_slug: Box<str>,
    /// RouterOS for a device of the provisioner, none for a lease client
    #[graphql(skip)]
    pub platform_id: Option<u32>,
    #[graphql(skip)]
    pub platform: Option<Box<str>>,
    #[graphql(skip)]
    pub tenant_id: Option<u32>,
    /// the WLAN group of an access point (custom field `wlan_group`)
    pub wlan_group: Option<Box<str>>,
    #[graphql(skip)]
    pub wlan_group_id: Option<u32>,
    #[graphql(skip)]
    pub template: ObjectId,
}

/// A new interface `name` of NetBox type `kind` (`virtual`) on `device`, with an untagged
/// VLAN (802.1Q mode access), tags and, for a lease client, its primary MAC address.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateInterface {
    pub device: PlanDevice,
    pub name: Box<str>,
    pub kind: Box<str>,
    #[graphql(skip)]
    pub vlan: Option<u32>,
    pub tags: Box<[flags::InterfaceTag]>,
    pub mac: Option<Box<str>>,
}

/// A new IP address on `interface` (its name; it may be one the plan creates), the next free
/// one of `prefix` when the plan was computed: NetBox may have handed it out by the time the
/// plan is written, then writing stops.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateAddress {
    /// with its length, `192.168.100.9/32`
    pub address: Box<str>,
    pub device: PlanDevice,
    pub interface: Box<str>,
    /// the prefix it is taken from: the pool's, or the one the plan creates
    pub prefix: Box<str>,
    #[graphql(skip)]
    pub on: ObjectId,
}

/// `address` becomes the primary IP of `device` for `version`, instead of `before`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct SetPrimaryIp {
    pub device: PlanDevice,
    pub version: IpVersion,
    pub address: Box<str>,
    pub before: Option<Box<str>>,
    #[graphql(skip)]
    pub address_id: ObjectId,
    #[graphql(skip)]
    pub before_id: Option<ObjectId>,
}

/// A new cable between two interfaces, or from the open end of a patch panel (`a_end`, `a`
/// then names the panel's port) to an interface.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateCable {
    pub a: PlanInterface,
    pub b: PlanInterface,
    #[graphql(skip)]
    pub a_end: CableEnd,
}

/// What a cable's end is in NetBox.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub enum CableEnd {
    #[default]
    Interface,
    FrontPort,
    RearPort,
}

impl CableEnd {
    /// NetBox' object type.
    pub(super) fn object_type(self) -> &'static str {
        match self {
            CableEnd::Interface => "dcim.interface",
            CableEnd::FrontPort => "dcim.frontport",
            CableEnd::RearPort => "dcim.rearport",
        }
    }
    /// The path of its objects below `api/`.
    pub(super) fn path(self) -> &'static str {
        match self {
            CableEnd::Interface => "dcim/interfaces",
            CableEnd::FrontPort => "dcim/front-ports",
            CableEnd::RearPort => "dcim/rear-ports",
        }
    }
    /// The `__typename` of the preview's JSON.
    pub(super) fn typename(self) -> &'static str {
        match self {
            CableEnd::Interface => "InterfaceType",
            CableEnd::FrontPort => "FrontPortType",
            CableEnd::RearPort => "RearPortType",
        }
    }
}

/// A new prefix, the next free one of the pool prefix `pool` (or the parent prefix) when the
/// plan was computed (as for `CreateAddress`). It carries no tag: a pool's prefixes have one.
/// A customer network is scoped to its site and names its VLAN.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreatePrefix {
    /// `172.17.1.28/31`
    pub prefix: Box<str>,
    pub pool: Box<str>,
    pub description: Box<str>,
    #[graphql(skip)]
    pub site: Option<u32>,
    #[graphql(skip)]
    pub vlan: Option<u32>,
    /// the custom field `dhcp_lease_time` (seconds), for a network whose DHCP server has to
    /// hand out short leases
    pub dhcp_lease_time: Option<u32>,
    /// the addresses NetBox has in it already (an older link's, without its prefix), which
    /// the write expects there; any other address in it means the network is taken
    #[graphql(skip)]
    pub holding: Box<[Box<str>]>,
}

/// A new IP range with the role `dhcp` (E6): the pool of the network's DHCP server instead of
/// the free rest of it. Planned with its network, so NetBox has no range there yet.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateIpRange {
    /// `192.0.2.128/24`
    pub start: Box<str>,
    /// `192.0.2.254/24`
    pub end: Box<str>,
    pub description: Box<str>,
}

/// Changes of an interface: a new label (empty to take it off), a new MTU, a PoE mode (each
/// none to keep it; `poe_removed` takes the mode off) and tags added or taken off. `poe_before`
/// is checked only with `poe` or `poe_removed`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateInterface {
    pub interface: PlanInterface,
    pub label: Option<Box<str>>,
    pub label_before: Option<Box<str>>,
    pub mtu: Option<u16>,
    pub mtu_before: Option<u16>,
    pub tags_added: Box<[flags::InterfaceTag]>,
    pub tags_removed: Vec<flags::InterfaceTag>,
    pub poe: Option<PoeMode>,
    pub poe_before: Option<PoeMode>,
    pub poe_removed: bool,
}

/// Changes of a port: a new name, an RF role, the bridge it becomes a port of (each none to keep
/// it), or the bridge it leaves. The port must still have its name, `rf_role_before` and
/// `bridge_before`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdatePort {
    pub interface: PlanInterface,
    pub name: Option<Box<str>>,
    pub rf_role: Option<RadioRole>,
    pub rf_role_before: Option<RadioRole>,
    /// the name of the bridge, for reading
    pub bridge: Option<Box<str>>,
    /// the name of the bridge it leaves (`bridge_before`), for reading: no bridge then
    pub leaves_bridge: Option<Box<str>>,
    #[graphql(skip)]
    pub bridge_id: Option<ObjectId>,
    #[graphql(skip)]
    pub bridge_before: Option<ObjectId>,
}

/// A new wireless link between two radio ports, WPA personal with `psk`.
#[derive(Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateWirelessLink {
    pub a: PlanInterface,
    pub b: PlanInterface,
    pub ssid: Box<str>,
    #[graphql(skip)]
    pub psk: Box<str>,
}

/// Changes of the wireless link `id` between `a` and `b`: a new SSID (instead of
/// `ssid_before`), a PSK where it has none (WPA personal then). Shown is only that it gets one.
#[derive(Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateWirelessLink {
    #[graphql(skip)]
    pub id: ObjectId,
    pub a: PlanInterface,
    pub b: PlanInterface,
    pub ssid: Option<Box<str>>,
    pub ssid_before: Box<str>,
    pub psk_set: bool,
    #[graphql(skip)]
    pub psk: Option<Box<str>>,
}

// The PSK is left out: it is new each time the plan is computed, which must not change the
// plan's fingerprint (and it isn't shown).
impl std::fmt::Debug for CreateWirelessLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateWirelessLink")
            .field("a", &self.a)
            .field("b", &self.b)
            .field("ssid", &self.ssid)
            .finish_non_exhaustive()
    }
}
impl std::fmt::Debug for UpdateWirelessLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateWirelessLink")
            .field("id", &self.id)
            .field("a", &self.a)
            .field("b", &self.b)
            .field("ssid", &self.ssid)
            .field("ssid_before", &self.ssid_before)
            .field("psk_set", &self.psk_set)
            .finish_non_exhaustive()
    }
}

/// Changes of the WLAN `id` (a NetBox wireless LAN, `ssid_before` now): a new SSID, a new WPA
/// personal key in place of `psk_before`. Shown is only that the key changes.
#[derive(Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateWirelessLan {
    pub id: u32,
    pub ssid: Option<Box<str>>,
    pub ssid_before: Box<str>,
    pub psk_set: bool,
    #[graphql(skip)]
    pub psk: Option<Box<str>>,
    /// switched on (`true`) or off; none: as it is
    pub enabled: Option<bool>,
    /// the key it has, checked before writing: NetBox changed in between otherwise
    #[graphql(skip)]
    pub psk_before: Box<str>,
}

// The keys are left out: the fingerprint is shown to the client, and the log must not have
// them. A plan with another key is another plan all the same, its input differs.
impl std::fmt::Debug for UpdateWirelessLan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateWirelessLan")
            .field("id", &self.id)
            .field("ssid", &self.ssid)
            .field("ssid_before", &self.ssid_before)
            .field("psk_set", &self.psk_set)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

/// A NetBox location by id, with its name and the names of the ones it is in, the outermost
/// first.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct LocationRef {
    pub id: u32,
    pub path: Box<[Box<str>]>,
}

/// The location of `device`: `location` (none: the site only) in place of `location_before`,
/// which it must still have.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateDeviceLocation {
    pub device: PlanDevice,
    pub location: Option<LocationRef>,
    pub location_before: Option<LocationRef>,
}

/// The board profile of the device type of `device` (custom field `hw_profile`, read from the
/// device by the helper „Board erfassen“): `profile` in place of `profile_before`, which it must
/// still have. Every device of the type takes it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateBoardProfile {
    pub device: PlanDevice,
    pub device_type: Box<str>,
    #[graphql(skip)]
    pub device_type_id: u32,
    /// as JSON
    pub profile: Box<str>,
    pub profile_before: Option<Box<str>>,
    /// what the device doesn't report in a way the profile can take: the operator adds it
    pub unresolved: Vec<Box<str>>,
}

/// The name of `device`: `name` in place of `name_before`, which it must still have. A device
/// renamed in a swap gets a name for the moment first, so two steps rename it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateDeviceName {
    pub device: PlanDevice,
    pub name: Box<str>,
    pub name_before: Box<str>,
}

/// The VLAN of a port: `vlan` untagged (802.1Q mode access), or none (no mode); no tagged
/// VLANs either way. The port must still have `vlan_before` and `tagged_before`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdatePortVlan {
    pub interface: PlanInterface,
    pub vlan: Option<VlanRef>,
    pub vlan_before: Option<VlanRef>,
    pub tagged_before: Box<[VlanRef]>,
}

/// A new tunnel (`vpn.tunnel`, C22) of NetBox's `encapsulation`, its terminations in the steps
/// after it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateTunnel {
    pub name: Box<str>,
    /// `gre`, `wireguard`
    pub encapsulation: Box<str>,
    /// `planned`: the operator switches it to `active` once the diffs look right
    pub status: Box<str>,
    /// its IPsec profile's name
    pub ipsec_profile: Option<Box<str>>,
    /// the custom field `bgp_groups`
    pub bgp_groups: Vec<Box<str>>,
    /// NetBox's `tunnel_id`: a WireGuard tunnel's UDP port
    pub tunnel_id: Option<u32>,
    #[graphql(skip)]
    pub ipsec_profile_id: Option<u32>,
    /// the profile as the topology's query has it (`fetch_topology::IpsecProfile`), for the
    /// preview
    #[graphql(skip)]
    pub ipsec_profile_json: Option<Box<str>>,
}

/// A termination of `tunnel` at `interface`, the tunnel running from `outside_ip`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct CreateTunnelTermination {
    #[graphql(skip)]
    pub tunnel: ObjectId,
    pub tunnel_name: Box<str>,
    pub interface: PlanInterface,
    /// `peer`, `hub`, `spoke`
    pub role: Box<str>,
    /// with its length, `2001:db8::1/128`; none: the device's endpoint or the other end's
    /// way decides (`device::ros::tunnel::outside`)
    pub outside_ip: Option<Box<str>>,
    #[graphql(skip)]
    pub outside_ip_id: Option<ObjectId>,
    /// the custom field `endpoint`: the name the end is reached at (a DDNS name)
    pub endpoint: Option<Box<str>>,
}

/// The termination of `tunnel` at `from` moved to `to`: NetBox must still have exactly one
/// there. Its role and `outside_ip` stay.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct UpdateTunnelTermination {
    #[graphql(skip)]
    pub tunnel: ObjectId,
    pub tunnel_name: Box<str>,
    pub from: PlanInterface,
    pub to: PlanInterface,
}

/// The tunnel `id` with its terminations, at `ends`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteTunnel {
    #[graphql(skip)]
    pub id: ObjectId,
    pub name: Box<str>,
    pub ends: Vec<PlanInterface>,
}

/// The interface `interface`, a virtual one without addresses left (they go in earlier
/// steps).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteInterface {
    pub interface: PlanInterface,
}

/// The wireless link `id` between `a` and `b`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteWirelessLink {
    #[graphql(skip)]
    pub id: ObjectId,
    pub a: PlanInterface,
    pub b: PlanInterface,
}

/// The cable at `port`, to `far` if it reaches an interface (through patch panels too).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteCable {
    #[graphql(skip)]
    pub id: ObjectId,
    pub port: PlanInterface,
    pub far: Option<PlanInterface>,
}

/// The IP address `address` (with its length) on `interface`.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteAddress {
    #[graphql(skip)]
    pub id: ObjectId,
    pub address: Box<str>,
    pub interface: PlanInterface,
}

/// The IP range `start`–`end` (with the length, `192.0.2.128/24`) of a prefix the plan deletes
/// after it: a DHCP server's pool, as „Kunden-Netz“ makes it (`CreateIpRange`).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeleteIpRange {
    #[graphql(skip)]
    pub id: ObjectId,
    pub start: Box<str>,
    pub end: Box<str>,
}

/// The prefix `prefix`, empty once the plan's addresses are gone.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DeletePrefix {
    #[graphql(skip)]
    pub id: ObjectId,
    pub prefix: Box<str>,
}

#[cfg(test)]
mod test;
