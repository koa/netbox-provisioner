//! Scope: What all NetBox helpers share: the plan, its preview and the GraphQL input naming a
//! helper; not one helper (its module).
//!
//! The helpers of `docs/config-helper.md`: for a standard case, a plan of the NetBox
//! objects to create or change, shown with its effect (`NetboxPlan.preview`) before it is
//! written. They write to NetBox only, never to a device; the device gets it by applying its
//! config as always.
//!
//! A plan is computed again when it is written (`write`): it must be the one shown
//! (`fingerprint`), and each step checks that NetBox is still as the plan found it, so a
//! change made in between stops it instead of being overwritten. Every write is an event of
//! the job (`NetboxWritten`), which is what `undo` takes back.
pub mod address_takeover;
pub mod board_profile;
pub mod bridge_leave;
pub mod cable_takeover;
pub mod connect_device;
pub mod connection;
pub mod customer_disconnect;
pub mod customer_net;
pub mod device_location;
pub mod disconnect;
pub mod flags;
pub mod foreign_radio_bridge;
pub mod gre_tunnel;
pub mod lease_takeover;
pub mod loopback;
pub mod new_device;
mod plan;
pub mod poe;
pub mod port_vlan;
pub mod radio_bridge;
pub mod radio_disconnect;
pub mod rename;
pub mod routes;
pub mod sequence;
pub mod tunnel_endpoint;
pub mod tunnel_interface;
pub mod wireguard_tunnel;
pub mod wlan;
mod write;

pub use plan::{
    CableEnd, CreateAddress, CreateCable, CreateDevice, CreateInterface, CreateIpRange,
    CreatePrefix, CreateTunnel, CreateTunnelTermination, CreateWirelessLink, DeleteAddress,
    DeleteCable, DeleteInterface, DeleteIpRange, DeletePrefix, DeleteTunnel, DeleteWirelessLink,
    LocationRef, ObjectId, PlanDevice, PlanInterface, PlanStep, SetPrimaryIp, UpdateBoardProfile,
    UpdateDeviceLocation, UpdateDeviceName, UpdateInterface, UpdatePort, UpdatePortVlan,
    UpdateTunnelTermination, UpdateWirelessLan, UpdateWirelessLink,
};
pub(crate) use plan::{PlanId, plan_device, plan_interface};
pub use write::{FieldChange, NetboxUndone, NetboxWritten, undo, write};

use crate::{
    Error,
    device::AccessibleDevice,
    netbox::WlanStatus,
    topology::{
        DeviceId, Topology, VlanId, VxlanId,
        access::{AccessTopology, device::DeviceAccess, interface::InterfaceAccess},
        findings::{DeviceRef, InterfaceRef, IpVersion},
    },
};
use async_graphql::{ComplexObject, OneofObject, SimpleObject};
use i18n::changelog;
use ipnet::IpNet;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    net::IpAddr,
    sync::Arc,
};

/// Which helper computes a plan, and for what: computed again when it is written.
#[derive(Debug, Clone, PartialEq, Eq, OneofObject)]
pub enum Helper {
    /// `lo` with an address of each loopback pool, as primary IPs, for the device of this id
    Loopback(u32),
    /// a direct link between two routers, for the device of `interface`
    Connection(connection::ConnectionInput),
    /// the link of a port out of NetBox: cable, transfer addresses, their prefix
    Disconnect(disconnect::DisconnectInput),
    /// the tags `ospf`, `dhcp`, `dhcp-client`, `nat`, `internet` of a device's interfaces
    Flags(flags::FlagsInput),
    /// a network of the device's site on a port or VLAN of it
    CustomerNet(customer_net::CustomerNetInput),
    /// a port feeding another one over PoE
    Poe(poe::PoeInput),
    /// a port's PoE mode out of NetBox, with its counterpart at the far end
    PoeRemove(poe::PoeRemoveInput),
    /// two radio bridge devices between two routers, for the AP's device
    RadioBridge(radio_bridge::RadioBridgeInput),
    /// a radio link's network out of NetBox, the wireless link if asked
    RadioDisconnect(radio_disconnect::RadioDisconnectInput),
    /// a customer port's network and VLANs out of NetBox
    CustomerDisconnect(customer_disconnect::CustomerDisconnectInput),
    /// a VLAN untagged on a port of the device
    PortVlan(port_vlan::PortVlanInput),
    /// NetBox's link at a port replaced by the one the device sees, for the port's device
    CableTakeover(cable_takeover::CableTakeoverInput),
    /// a port out of its bridge, with its VLANs
    BridgeLeave(bridge_leave::BridgeLeaveInput),
    /// a new device cabled to a free port of a router, for the router
    NewDevice(new_device::NewDeviceInput),
    /// an address only the device has on its NetBox interface, for the device
    AddressTakeover(address_takeover::AddressTakeoverInput),
    /// a static DHCP lease only the router has as a client device, for the router
    LeaseTakeover(lease_takeover::LeaseTakeoverInput),
    /// a WLAN's SSID or key, for its group's controller
    Wlan(wlan::WlanInput),
    /// a device's port linked to a router's port (also through a socket), for the router
    ConnectDevice(connect_device::ConnectDeviceInput),
    /// the location of a device (a room), for the device
    DeviceLocation(device_location::DeviceLocationInput),
    /// new names of devices, for the first of them
    Rename(rename::RenameInput),
    /// the board profile of the device's device type, read from the device, for the device
    BoardProfile(board_profile::BoardProfileInput),
    /// the endpoint at `lo` tunnels run from, for the device of this id
    TunnelEndpoint(u32),
    /// a GRE tunnel between two devices, for the first
    GreTunnel(gre_tunnel::GreTunnelInput),
    /// a GRE tunnel out of NetBox, for a device at it
    GreTunnelRemove(gre_tunnel::GreTunnelRemoveInput),
    /// a WireGuard tunnel between two devices, for the first
    WireguardTunnel(wireguard_tunnel::WireguardTunnelInput),
    /// the terminations at an interface a tunnel may not end at moved to its own, for the
    /// device
    TunnelInterface(tunnel_interface::TunnelInterfaceInput),
}

impl Helper {
    pub async fn plan(&self, topology: &Arc<Topology>) -> Result<NetboxPlan, Error> {
        match self {
            Helper::Loopback(_) => loopback::plan(&self.device(topology)?).await,
            Helper::Connection(input) => connection::plan(topology, input).await,
            Helper::Disconnect(input) => disconnect::plan(topology, input),
            Helper::Flags(input) => flags::plan(topology, input),
            Helper::CustomerNet(input) => customer_net::plan(topology, input).await,
            Helper::Poe(input) => poe::plan(topology, input),
            Helper::PoeRemove(input) => poe::plan_remove(topology, input),
            Helper::RadioBridge(input) => radio_bridge::plan(topology, input).await,
            Helper::RadioDisconnect(input) => radio_disconnect::plan(topology, input),
            Helper::CustomerDisconnect(input) => customer_disconnect::plan(topology, input),
            Helper::PortVlan(input) => port_vlan::plan(topology, input),
            Helper::CableTakeover(input) => cable_takeover::plan(topology, input).await,
            Helper::BridgeLeave(input) => bridge_leave::plan(topology, input),
            Helper::NewDevice(input) => new_device::plan(topology, input).await,
            Helper::AddressTakeover(input) => address_takeover::plan(topology, input),
            Helper::LeaseTakeover(input) => lease_takeover::plan(topology, input).await,
            Helper::Wlan(input) => wlan::plan(topology, input),
            Helper::ConnectDevice(input) => connect_device::plan(topology, input).await,
            Helper::DeviceLocation(input) => device_location::plan(topology, input),
            Helper::Rename(input) => rename::plan(topology, input),
            Helper::BoardProfile(input) => {
                board_profile::plan(&self.device(topology)?, input).await
            }
            Helper::TunnelEndpoint(_) => tunnel_endpoint::plan(&self.device(topology)?).await,
            Helper::GreTunnel(input) => gre_tunnel::plan(topology, input).await,
            Helper::GreTunnelRemove(input) => gre_tunnel::plan_remove(topology, input),
            Helper::WireguardTunnel(input) => wireguard_tunnel::plan(topology, input).await,
            Helper::TunnelInterface(input) => tunnel_interface::plan(topology, input).await,
        }
    }
    /// The device the plan is for, whose job writes it.
    pub fn device(&self, topology: &Arc<Topology>) -> Result<DeviceAccess, Error> {
        match self {
            Helper::Loopback(id) | Helper::TunnelEndpoint(id) => topology
                .get_device_by_id(&DeviceId(*id))
                .ok_or(Error::UnknownDevice(*id)),
            Helper::GreTunnel(gre_tunnel::GreTunnelInput { device, .. })
            | Helper::GreTunnelRemove(gre_tunnel::GreTunnelRemoveInput { device, .. })
            | Helper::WireguardTunnel(wireguard_tunnel::WireguardTunnelInput { device, .. })
            | Helper::TunnelInterface(tunnel_interface::TunnelInterfaceInput { device, .. }) => {
                topology
                    .get_device_by_id(&DeviceId(*device))
                    .ok_or(Error::UnknownDevice(*device))
            }
            Helper::BoardProfile(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::Connection(input) => topology
                .get_interface_by_id(crate::topology::InterfaceId(input.interface))
                .and_then(|interface| interface.device())
                .ok_or(Error::UnknownInterface(input.interface)),
            Helper::Disconnect(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::Flags(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::CustomerNet(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::Poe(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::PoeRemove(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::RadioBridge(input) => topology
                .get_device_by_id(&DeviceId(input.ap))
                .ok_or(Error::UnknownDevice(input.ap)),
            Helper::RadioDisconnect(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::CustomerDisconnect(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::PortVlan(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::CableTakeover(input) => topology
                .get_interface_by_id(crate::topology::InterfaceId(input.port))
                .and_then(|interface| interface.device())
                .ok_or(Error::UnknownInterface(input.port)),
            Helper::BridgeLeave(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::NewDevice(input) => topology
                .get_interface_by_id(crate::topology::InterfaceId(input.port))
                .and_then(|interface| interface.device())
                .ok_or(Error::UnknownInterface(input.port)),
            Helper::AddressTakeover(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::LeaseTakeover(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::Wlan(input) => wlan::wlan(topology, input.wlan)?
                .wlan_group()
                .and_then(|group| group.controller())
                .ok_or(Error::UnknownWlan(input.wlan)),
            Helper::ConnectDevice(input) => topology
                .get_interface_by_id(crate::topology::InterfaceId(input.port))
                .and_then(|interface| interface.device())
                .ok_or(Error::UnknownInterface(input.port)),
            Helper::DeviceLocation(input) => topology
                .get_device_by_id(&DeviceId(input.device))
                .ok_or(Error::UnknownDevice(input.device)),
            Helper::Rename(input) => {
                let first = input.renames.first().map_or(0, |entry| entry.device);
                topology
                    .get_device_by_id(&DeviceId(first))
                    .ok_or(Error::UnknownDevice(first))
            }
        }
    }
}

/// A network NetBox has free in a pool (`connection::next_free`,
/// `radio_bridge::next_free_network`).
pub(crate) struct FreeNetwork {
    /// the pool's prefix it is in
    pub pool: IpNet,
    pub net: IpNet,
}

/// What a helper writes to NetBox for `device`, in this order: each step leaves NetBox valid.
#[derive(Clone, SimpleObject)]
#[graphql(complex)]
pub struct NetboxPlan {
    pub steps: Vec<PlanStep>,
    /// what it does, for the changelog of NetBox (`i18n::changelog::message`, with the user)
    #[graphql(skip)]
    pub description: Vec<changelog::Plan>,
    /// the router whose routes the new addresses were checked against
    pub checked_with: Option<Box<str>>,
    /// addresses NetBox has free that the network routes: passed over, to be documented
    pub undocumented: Vec<routes::UndocumentedAddress>,
    /// devices whose only link to a router the plan takes the addresses from: applying cuts
    /// them off until a new link is applied at both ends
    pub cut_off: Vec<DeviceRef>,
    /// the two ends of a radio link whose radio settings change: they hear each other only once
    /// both have them, so only applying them together works (one after the other, the first
    /// one's fallback brings its old settings back)
    pub apply_together: Box<[DeviceRef]>,
    /// a bridge the plan takes the last port of: its network reaches nobody then
    pub emptied_bridge: Option<InterfaceRef>,
    /// an address of the device NetBox takes on no interface (a network ID, an IPv4 broadcast),
    /// written as another host of its network: the next apply replaces it on the device
    pub replaced_address: Option<address_takeover::ReplacedAddress>,
    /// a tunnel's addresses get no `/127`: no IPv6 transfer pool for its sites, so BGP runs
    /// over IPv4 alone (`gre_tunnel`)
    pub without_ipv6_transfer: bool,
    #[graphql(skip)]
    device: DeviceAccess,
    /// the number of its first step, counted over the plans it follows: the steps of the plan
    /// whose preview it is computed on ([`Topology::planned`]); it refers to its own objects as
    /// [`ObjectId::Planned`] from there on
    #[graphql(skip)]
    first: usize,
}

#[ComplexObject]
impl NetboxPlan {
    /// Identifies the plan: writing refuses a plan that has become another one by then.
    async fn fingerprint(&self) -> String {
        self.fingerprint_value()
    }
    /// The device as NetBox has it after the plan: its findings, and over `access` the script
    /// applying would bring then. Its management address may be a new one the device doesn't
    /// have yet: the address it has now, chosen as the session's „Zugang“, reaches it.
    async fn preview(&self) -> Result<DeviceAccess, crate::error_info::ApiError> {
        Ok(self.preview_device(self.device.id())?)
    }
    /// The device reached as now (the way the session chose, `session_access`), with its
    /// config generated from NetBox after the plan: `generateCfg` is what applying would do
    /// then. `device` is another device of NetBox than the plan's (the lab test of the helpers
    /// compares each one's with what the rollout applies).
    async fn preview_access(
        &self,
        device: Option<u32>,
    ) -> Result<Option<AccessibleDevice>, crate::error_info::ApiError> {
        let id = device.map_or(self.device.id(), DeviceId);
        let now = self
            .device
            .topology()
            .get_device_by_id(&id)
            .ok_or(Error::UnknownDevice(id.0))?;
        let preview = self.preview_device(id)?;
        Ok(now
            .connect()
            .await?
            .map(|access| access.generating_for(preview)))
    }
}

impl NetboxPlan {
    /// A plan for `device` doing `description`; none for a part [`append`](Self::append)ed
    /// to a plan that says it.
    pub fn new(device: &DeviceAccess, description: impl Into<Option<changelog::Plan>>) -> Self {
        Self {
            steps: Vec::new(),
            description: description.into().into_iter().collect(),
            checked_with: None,
            undocumented: Vec::new(),
            cut_off: Vec::new(),
            apply_together: Box::default(),
            emptied_bridge: None,
            replaced_address: None,
            without_ipv6_transfer: false,
            device: device.clone(),
            first: device.topology().planned(),
        }
    }
    /// The number of its first step ([`first`](Self::first)).
    pub(crate) fn first(&self) -> usize {
        self.first
    }
    /// The object the last step created.
    pub(crate) fn last_created(&self) -> ObjectId {
        ObjectId::Planned(self.first + self.steps.len() - 1)
    }
    /// The object step `step` of it (counted from its first) creates.
    pub(crate) fn created_by(&self, step: usize) -> ObjectId {
        ObjectId::Planned(self.first + step)
    }
    /// `part`'s steps behind its own: `part` must be computed on its preview, so that both
    /// count their steps alike.
    pub(crate) fn append_steps(&mut self, part: &mut NetboxPlan) -> Result<(), Error> {
        if part.first != self.first + self.steps.len() {
            return Err(Error::Preview(
                "a part of a plan computed on another plan's preview".into(),
            ));
        }
        self.steps.append(&mut part.steps);
        Ok(())
    }
    pub fn device(&self) -> &DeviceAccess {
        &self.device
    }
    /// The devices of the topology a step changes something at (one the plan creates isn't
    /// there); a room is NetBox's only, the device's configuration stays.
    pub fn touched_devices(&self) -> Vec<DeviceAccess> {
        let mut touched = Vec::<ObjectId>::new();
        for step in &self.steps {
            match step {
                // its identity, and the names of the ports cabled to it, which name it
                PlanStep::UpdateDeviceName(update) => {
                    touched.push(update.device.id);
                    let topology = self.device.topology();
                    if let Some(device) =
                        topology.get_device_by_id(&DeviceId(update.device.id.preview_id()))
                    {
                        touched.extend(
                            device
                                .interfaces()
                                .iter()
                                .flat_map(|port| port.connected_interfaces())
                                .filter_map(|far| far.device())
                                .map(|far| ObjectId::Netbox(far.id().0)),
                        );
                    }
                }
                PlanStep::UpdatePortVlan(update) => touched.push(update.interface.device.id),
                PlanStep::CreateCable(create) => {
                    touched.extend([create.a.device.id, create.b.device.id])
                }
                PlanStep::DeleteCable(delete) => {
                    touched.push(delete.port.device.id);
                    touched.extend(delete.far.iter().map(|far| far.device.id));
                }
                PlanStep::CreateInterface(create) => touched.push(create.device.id),
                PlanStep::CreateAddress(create) => touched.push(create.device.id),
                PlanStep::SetPrimaryIp(set) => touched.push(set.device.id),
                PlanStep::UpdateInterface(update) => touched.push(update.interface.device.id),
                PlanStep::DeleteAddress(delete) => touched.push(delete.interface.device.id),
                PlanStep::UpdatePort(update) => touched.push(update.interface.device.id),
                PlanStep::DeleteInterface(delete) => touched.push(delete.interface.device.id),
                PlanStep::CreateTunnelTermination(create) => {
                    touched.push(create.interface.device.id)
                }
                PlanStep::UpdateTunnelTermination(update) => {
                    touched.extend([update.from.device.id, update.to.device.id])
                }
                PlanStep::DeleteTunnel(delete) => {
                    touched.extend(delete.ends.iter().map(|end| end.device.id))
                }
                PlanStep::CreateWirelessLink(link) => {
                    touched.extend([link.a.device.id, link.b.device.id])
                }
                PlanStep::UpdateWirelessLink(link) => {
                    touched.extend([link.a.device.id, link.b.device.id])
                }
                PlanStep::DeleteWirelessLink(link) => {
                    touched.extend([link.a.device.id, link.b.device.id])
                }
                // a WLAN changes its group's devices (`resident::change`); a new device is no
                // RouterOS device of the topology yet; a prefix or range changes what the
                // plan's own steps do with it
                PlanStep::UpdateBoardProfile(update) => {
                    // every device of the type: its ports change what is generated
                    let topology = self.device.topology();
                    touched.extend(
                        topology
                            .list_devices()
                            .filter(|other| other.device_type() == &*update.device_type)
                            .map(|other| ObjectId::Netbox(other.id().0)),
                    );
                }
                PlanStep::UpdateWirelessLan(_)
                | PlanStep::UpdateDeviceLocation(_)
                | PlanStep::CreateDevice(_)
                | PlanStep::CreatePrefix(_)
                | PlanStep::CreateIpRange(_)
                | PlanStep::CreateTunnel(_)
                | PlanStep::DeleteIpRange(_)
                | PlanStep::DeletePrefix(_) => {}
            }
        }
        let topology = self.device.topology();
        touched
            .into_iter()
            .filter_map(|id| topology.get_device_by_id(&DeviceId(id.preview_id())))
            .collect()
    }

    /// The RouterOS devices whose configuration it changes: `configured`, those the steps
    /// touch, a changed WLAN's group's APs, the devices with a VLAN a device joins or leaves
    /// over VXLAN, and those of a VXLAN whose VTEPs change (a VTEP's new primary IP). A switch
    /// without RouterOS changes in NetBox only.
    pub fn changed_devices(&self, configured: &[DeviceAccess]) -> Vec<DeviceAccess> {
        let plan = self;
        let topology = plan.device().topology();
        let aps = plan
            .steps
            .iter()
            .filter_map(|step| match step {
                PlanStep::UpdateWirelessLan(update) => wlan::wlan(topology, update.id).ok(),
                _ => None,
            })
            .filter_map(|wlan| wlan.wlan_group())
            .flat_map(|group| group.aps());
        // a port's VLAN tunneled over VXLAN: a device joining or leaving it changes the VTEPs of
        // every other device with it
        let preview = plan.preview_topology().ok();
        let vteps = preview.iter().flat_map(|after| {
            plan.steps
                .iter()
                .filter_map(|step| match step {
                    PlanStep::UpdatePortVlan(update) => Some(update),
                    _ => None,
                })
                .flat_map(move |update| {
                    let device = DeviceId(update.interface.device.id.preview_id());
                    update
                        .vlan
                        .iter()
                        .chain(&update.vlan_before)
                        .flat_map(move |vlan| vtep_peers(topology, after, VlanId(vlan.id), device))
                })
        });
        let vxlans = preview
            .iter()
            .flat_map(|after| vtep_change(topology, after))
            .collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        configured
            .iter()
            .cloned()
            .chain(plan.touched_devices())
            .chain(aps)
            .chain(vteps)
            .chain(vxlans)
            .filter(|device| device.has_routeros() && seen.insert(device.id()))
            .collect()
    }
    /// `part`'s steps behind this plan's ([`append_steps`](Self::append_steps)), with what it
    /// found.
    pub fn append(&mut self, mut part: NetboxPlan) -> Result<(), Error> {
        self.append_steps(&mut part)?;
        self.description.extend(part.description);
        self.undocumented.extend(part.undocumented);
        for cut in part.cut_off {
            if !self.cut_off.iter().any(|known| known.id == cut.id) {
                self.cut_off.push(cut);
            }
        }
        if part.checked_with.is_some() {
            self.checked_with = part.checked_with;
        }
        if !part.apply_together.is_empty() {
            let mut together = std::mem::take(&mut self.apply_together).into_vec();
            for device in part.apply_together {
                if !together.iter().any(|known| known.id == device.id) {
                    together.push(device);
                }
            }
            self.apply_together = together.into();
        }
        if self.emptied_bridge.is_none() {
            self.emptied_bridge = part.emptied_bridge;
        }
        if self.replaced_address.is_none() {
            self.replaced_address = part.replaced_address;
        }
        self.without_ipv6_transfer |= part.without_ipv6_transfer;
        Ok(())
    }
    pub fn fingerprint_value(&self) -> String {
        let mut hasher = DefaultHasher::new();
        format!("{:?}", self.steps).hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }
    /// The NetBox topology after the plan (`Topology::rebuilt_with`).
    pub fn preview_topology(&self) -> Result<Arc<Topology>, Error> {
        let topology = self
            .device
            .topology()
            .rebuilt_with(self.first + self.steps.len(), |json| self.apply_to(json))
            .ok_or(Error::NoPreview)?
            .map_err(|error| Error::Preview(error.to_string().into()))?;
        Ok(Arc::new(topology))
    }
    /// The device `id` in the preview.
    fn preview_device(&self, id: DeviceId) -> Result<DeviceAccess, Error> {
        self.preview_topology()?
            .get_device_by_id(&id)
            .ok_or(Error::UnknownDevice(id.0))
    }

    /// The plan on the JSON of NetBox' `FetchTopology`, for the preview. Created objects get
    /// their `ObjectId::preview_id`.
    fn apply_to(&self, json: &mut Value) {
        let created_id = |step: usize| self.created_by(step).preview_id().to_string();
        let target_id = |target: ObjectId| target.preview_id().to_string();
        fn device(json: &mut Value, id: ObjectId) -> Option<&mut Value> {
            let id = id.preview_id().to_string();
            json["device_list"]
                .as_array_mut()?
                .iter_mut()
                .find(|device| device["id"] == id.as_str())
        }
        fn interface<'j>(json: &'j mut Value, id: &str) -> Option<&'j mut Value> {
            json["device_list"]
                .as_array_mut()?
                .iter_mut()
                .filter_map(|device| device["interfaces"].as_array_mut())
                .flatten()
                .find(|interface| interface["id"] == id)
        }
        for (index, step) in self.steps.iter().enumerate() {
            match step {
                // the device it is cabled to as template: site, config context; its tenant
                // is the template's own or its location's, the location isn't taken
                PlanStep::CreateDevice(create) => {
                    if let Some(mut new) = device(json, create.template).cloned() {
                        new["id"] = json!(created_id(index));
                        new["name"] = json!(create.name);
                        new["primary_ip4"] = Value::Null;
                        new["primary_ip6"] = Value::Null;
                        new["role"] = json!({ "slug": create.role_slug });
                        // the board profile of the type, from a device that has it
                        let profile = json["device_list"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|other| &other["device_type"])
                            .find(|other| other["model"] == json!(create.device_type))
                            .map(|other| other["custom_field_data"].clone())
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({}));
                        new["device_type"] = json!({
                            "id": create.device_type_id.to_string(),
                            "model": create.device_type,
                            "manufacturer": { "slug": create.manufacturer },
                            "custom_field_data": profile,
                        });
                        new["platform"] = match &create.platform {
                            Some(platform) => json!({ "name": platform }),
                            None => Value::Null,
                        };
                        new["interfaces"] = json!([]);
                        new["frontports"] = json!([]);
                        new["rearports"] = json!([]);
                        new["serial"] = json!("");
                        new["location"] = Value::Null;
                        // the write sets none: a router's `provisioner` tag would make the new
                        // device the provisioner's host in the preview
                        if new.get("tags").is_some() {
                            new["tags"] = json!([]);
                        }
                        new["custom_field_data"] = match create.wlan_group_id {
                            Some(group) => json!({ "wlan_group": group }),
                            None => json!({}),
                        };
                        // a new device is the operator's; a resident gets it from an admin
                        new["owner"] = Value::Null;
                        new["tenant"] = match create.tenant_id {
                            Some(tenant) => json!({ "id": tenant.to_string() }),
                            None => Value::Null,
                        };
                        if let Some(devices) = json["device_list"].as_array_mut() {
                            devices.push(new);
                        }
                    }
                }
                PlanStep::CreateInterface(create) => {
                    if let Some(interfaces) = device(json, create.device.id)
                        .and_then(|device| device["interfaces"].as_array_mut())
                    {
                        interfaces.push(json!({
                            "id": created_id(index),
                            "name": create.name,
                            "label": "",
                            "ip_addresses": [],
                            "enabled": true,
                            "type": create.kind,
                            "mtu": null,
                            "speed": null,
                            "duplex": null,
                            "bridge": null,
                            "tags": create.tags.iter().map(|tag| json!({ "slug": tag.slug() })).collect::<Vec<_>>(),
                            "untagged_vlan": create.vlan.map(|vlan| json!({ "id": vlan.to_string() })),
                            "tagged_vlans": [],
                            "poe_mode": null,
                            "poe_type": null,
                            "rf_role": null,
                            "rf_channel_frequency": null,
                            "rf_channel_width": null,
                            "tx_power": null,
                            "wireless_link": null,
                            "owner": null,
                            "primary_mac_address": create.mac.as_ref().map(|mac| json!({ "mac_address": mac })),
                            "mac_addresses": create.mac.iter().map(|mac| json!({ "mac_address": mac })).collect::<Vec<_>>(),
                        }));
                    }
                }
                PlanStep::CreateAddress(create) => {
                    if let Some(addresses) = interface(json, &target_id(create.on))
                        .and_then(|interface| interface["ip_addresses"].as_array_mut())
                    {
                        addresses.push(json!({ "id": created_id(index) }));
                    }
                    if let Some(addresses) = json["ip_address_list"].as_array_mut() {
                        addresses.push(json!({
                            "id": created_id(index),
                            "address": create.address,
                        }));
                    }
                }
                PlanStep::SetPrimaryIp(set) => {
                    let field = match set.version {
                        IpVersion::V4 => "primary_ip4",
                        IpVersion::V6 => "primary_ip6",
                    };
                    if let Some(device) = device(json, set.device.id) {
                        device[field] = json!({ "id": target_id(set.address_id) });
                    }
                }
                PlanStep::CreateCable(create) => {
                    let end = |end: CableEnd, interface: &PlanInterface| json!([{ "__typename": end.typename(), "id": interface.id.preview_id().to_string() }]);
                    if let Some(cables) = json["cable_list"].as_array_mut() {
                        cables.push(json!({
                            "id": created_id(index),
                            "type": null,
                            "a_terminations": end(create.a_end, &create.a),
                            "b_terminations": end(CableEnd::Interface, &create.b),
                        }));
                    }
                }
                PlanStep::CreatePrefix(create) => {
                    if let Some(prefixes) = json["prefix_list"].as_array_mut() {
                        prefixes.push(json!({
                            "id": created_id(index),
                            "prefix": create.prefix,
                            "description": create.description,
                            "tags": [],
                            "custom_field_data": { "dhcp_lease_time": create.dhcp_lease_time },
                            "scope": create.site.map(|site| json!({ "__typename": "SiteType", "id": site.to_string() })),
                        }));
                    }
                }
                PlanStep::CreateIpRange(create) => {
                    if let Some(ranges) = json["ip_range_list"].as_array_mut() {
                        ranges.push(json!({
                            "id": created_id(index),
                            "role": { "slug": "dhcp" },
                            "start_address": create.start,
                            "end_address": create.end,
                        }));
                    }
                }
                PlanStep::DeleteCable(delete) => {
                    let id = delete.id.preview_id().to_string();
                    if let Some(cables) = json["cable_list"].as_array_mut() {
                        cables.retain(|cable| cable["id"] != id.as_str());
                    }
                }
                PlanStep::DeleteAddress(delete) => {
                    let id = delete.id.preview_id().to_string();
                    if let Some(addresses) =
                        interface(json, &delete.interface.id.preview_id().to_string())
                            .and_then(|interface| interface["ip_addresses"].as_array_mut())
                    {
                        addresses.retain(|address| address["id"] != id.as_str());
                    }
                    if let Some(addresses) = json["ip_address_list"].as_array_mut() {
                        addresses.retain(|address| address["id"] != id.as_str());
                    }
                }
                PlanStep::DeleteIpRange(delete) => {
                    let id = delete.id.preview_id().to_string();
                    if let Some(ranges) = json["ip_range_list"].as_array_mut() {
                        ranges.retain(|range| range["id"] != id.as_str());
                    }
                }
                PlanStep::DeletePrefix(delete) => {
                    let id = delete.id.preview_id().to_string();
                    if let Some(prefixes) = json["prefix_list"].as_array_mut() {
                        prefixes.retain(|prefix| prefix["id"] != id.as_str());
                    }
                }
                PlanStep::UpdatePort(update) => {
                    if let Some(interface) =
                        interface(json, &update.interface.id.preview_id().to_string())
                    {
                        if let Some(name) = &update.name {
                            interface["name"] = json!(name);
                        }
                        if let Some(role) = update.rf_role {
                            interface["rf_role"] = json!(role.value());
                        }
                        if let Some(bridge) = update.bridge_id {
                            interface["bridge"] = json!({ "id": target_id(bridge) });
                        } else if update.leaves_bridge.is_some() {
                            interface["bridge"] = Value::Null;
                        }
                    }
                }
                PlanStep::CreateWirelessLink(create) => {
                    let link = json!({
                        "id": created_id(index),
                        "interface_a": { "id": create.a.id.preview_id().to_string() },
                        "interface_b": { "id": create.b.id.preview_id().to_string() },
                        "ssid": create.ssid,
                        "auth_type": "wpa-personal",
                        "auth_psk": create.psk,
                        "custom_field_data": {},
                    });
                    for end in [&create.a, &create.b] {
                        if let Some(interface) = interface(json, &end.id.preview_id().to_string()) {
                            interface["wireless_link"] = link.clone();
                        }
                    }
                }
                PlanStep::UpdateDeviceName(update) => {
                    if let Some(device) = device(json, update.device.id) {
                        device["name"] = json!(update.name);
                    }
                }
                PlanStep::UpdateBoardProfile(update) => {
                    let profile: Value =
                        serde_json::from_str(&update.profile).unwrap_or(Value::Null);
                    for other in json["device_list"].as_array_mut().into_iter().flatten() {
                        if other["device_type"]["model"] == json!(update.device_type) {
                            other["device_type"]["custom_field_data"]["hw_profile"] =
                                profile.clone();
                        }
                    }
                }
                PlanStep::UpdateDeviceLocation(update) => {
                    let location = update.location.as_ref().map(|location| {
                        let id = location.id.to_string();
                        // its tenant, which a device without its own takes the credentials of
                        let tenant = json["location_list"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|entry| entry["id"] == id.as_str())
                            .map(|entry| entry["tenant"].clone())
                            .unwrap_or(Value::Null);
                        json!({ "id": id, "tenant": tenant })
                    });
                    if let Some(device) = device(json, update.device.id) {
                        device["location"] = location.unwrap_or(Value::Null);
                    }
                }
                PlanStep::UpdateWirelessLan(update) => {
                    let id = update.id.to_string();
                    for group in json["wireless_lan_group_list"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                    {
                        for wlan in group["wireless_lans"].as_array_mut().into_iter().flatten() {
                            if wlan["id"] == id.as_str() {
                                if let Some(ssid) = &update.ssid {
                                    wlan["ssid"] = json!(ssid);
                                }
                                if let Some(psk) = &update.psk {
                                    wlan["auth_psk"] = json!(psk);
                                }
                                if let Some(enabled) = update.enabled {
                                    wlan["status"] = json!(WlanStatus::switched(enabled).value());
                                }
                            }
                        }
                    }
                }
                PlanStep::UpdatePortVlan(update) => {
                    if let Some(interface) =
                        interface(json, &update.interface.id.preview_id().to_string())
                    {
                        interface["untagged_vlan"] = match &update.vlan {
                            Some(vlan) => json!({ "id": vlan.id.to_string() }),
                            None => Value::Null,
                        };
                        interface["tagged_vlans"] = json!([]);
                    }
                }
                PlanStep::DeleteInterface(delete) => {
                    let id = delete.interface.id.preview_id().to_string();
                    if let Some(interfaces) = device(json, delete.interface.device.id)
                        .and_then(|device| device["interfaces"].as_array_mut())
                    {
                        interfaces.retain(|interface| interface["id"] != id.as_str());
                    }
                }
                PlanStep::CreateTunnel(create) => {
                    let profile = create
                        .ipsec_profile_json
                        .as_deref()
                        .and_then(|profile| serde_json::from_str::<Value>(profile).ok())
                        .unwrap_or(Value::Null);
                    if let Some(tunnels) = json["tunnel_list"].as_array_mut() {
                        tunnels.push(json!({
                            "id": created_id(index),
                            "name": create.name,
                            "status": create.status,
                            "encapsulation": create.encapsulation,
                            "tunnel_id": create.tunnel_id,
                            "description": "",
                            "terminations": [],
                            "custom_field_data": { "bgp_groups": create.bgp_groups },
                            "ipsec_profile": profile,
                        }));
                    }
                }
                PlanStep::CreateTunnelTermination(create) => {
                    let tunnel = target_id(create.tunnel);
                    // GraphQL's `Int` is an i32: the preview's ids above `i32::MAX` go bit for
                    // bit, as the topology reads them back (`topology::fetch::tunnels`)
                    let interface = create.interface.id.preview_id() as i32;
                    if let Some(terminations) = json["tunnel_list"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                        .find(|candidate| candidate["id"] == tunnel.as_str())
                        .and_then(|tunnel| tunnel["terminations"].as_array_mut())
                    {
                        terminations.push(json!({
                            "id": created_id(index),
                            "role": create.role,
                            "termination_type": { "app_label": "dcim", "model": "interface" },
                            "termination_id": interface,
                            "outside_ip": create
                                .outside_ip_id
                                .map(|id| json!({ "id": target_id(id) })),
                            "custom_field_data": { "endpoint": create.endpoint },
                        }));
                    }
                }
                PlanStep::UpdateTunnelTermination(update) => {
                    let tunnel = target_id(update.tunnel);
                    // bit for bit, as `CreateTunnelTermination`
                    let from = update.from.id.preview_id() as i32;
                    let to = update.to.id.preview_id() as i32;
                    for termination in json["tunnel_list"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                        .filter(|candidate| candidate["id"] == tunnel.as_str())
                        .flat_map(|tunnel| tunnel["terminations"].as_array_mut())
                        .flatten()
                        .filter(|termination| termination["termination_id"] == from)
                    {
                        termination["termination_id"] = json!(to);
                    }
                }
                PlanStep::DeleteTunnel(delete) => {
                    let id = delete.id.preview_id().to_string();
                    if let Some(tunnels) = json["tunnel_list"].as_array_mut() {
                        tunnels.retain(|tunnel| tunnel["id"] != id.as_str());
                    }
                }
                PlanStep::DeleteWirelessLink(delete) => {
                    for end in [&delete.a, &delete.b] {
                        if let Some(interface) = interface(json, &end.id.preview_id().to_string()) {
                            interface["wireless_link"] = Value::Null;
                        }
                    }
                }
                PlanStep::UpdateWirelessLink(update) => {
                    for end in [&update.a, &update.b] {
                        if let Some(interface) = interface(json, &end.id.preview_id().to_string()) {
                            let link = &mut interface["wireless_link"];
                            if let Some(ssid) = &update.ssid {
                                link["ssid"] = json!(ssid);
                            }
                            if let Some(psk) = &update.psk {
                                link["auth_type"] = json!("wpa-personal");
                                link["auth_psk"] = json!(psk);
                            }
                        }
                    }
                }
                PlanStep::UpdateInterface(update) => {
                    if let Some(interface) =
                        interface(json, &update.interface.id.preview_id().to_string())
                    {
                        if let Some(label) = &update.label {
                            interface["label"] = json!(label);
                        }
                        if let Some(mtu) = update.mtu {
                            interface["mtu"] = json!(mtu);
                        }
                        if let Some(poe) = update.poe {
                            interface["poe_mode"] = json!(poe.value());
                        }
                        if update.poe_removed {
                            interface["poe_mode"] = Value::Null;
                        }
                        if let Some(tags) = interface["tags"].as_array_mut() {
                            for tag in &update.tags_removed {
                                tags.retain(|t| t["slug"] != tag.slug());
                            }
                            for tag in &update.tags_added {
                                tags.push(json!({ "slug": tag.slug() }));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The other devices with `vlan` over its VXLAN, when `device` joins or leaves it: before
/// (`topology`) and `after` the plan. Where `device` is no VTEP (a switch without RouterOS)
/// that names more devices than change, along with the one whose trunk to it does.
fn vtep_peers(
    topology: &Arc<Topology>,
    after: &Arc<Topology>,
    vlan: VlanId,
    device: DeviceId,
) -> Vec<DeviceAccess> {
    let devices = |topology: &Arc<Topology>| {
        topology
            .list_vlans()
            .find(|other| other.id == vlan && other.vxlan().is_some())
            .map(|other| other.devices().into_vec())
            .unwrap_or_default()
    };
    let before = devices(topology);
    let after = devices(after);
    let has = |devices: &[DeviceAccess]| devices.iter().any(|other| other.id() == device);
    if has(&before) == has(&after) {
        return Vec::new();
    }
    before
        .into_iter()
        .chain(after)
        .filter(|other| other.id() != device)
        .collect()
}

/// The RouterOS devices of each VXLAN whose VTEPs (the RouterOS devices with a VLAN tunneled
/// over it, and their primary IPv4) differ between `topology` and `after`, as `topology` has
/// them; one only `after` has is new and no device of it yet.
fn vtep_change(topology: &Arc<Topology>, after: &Arc<Topology>) -> Vec<DeviceAccess> {
    let vteps = |topology: &Arc<Topology>| {
        let mut vteps = BTreeMap::<VxlanId, BTreeMap<DeviceId, Option<IpAddr>>>::new();
        for vlan in topology.list_vlans() {
            let Some(vxlan) = vlan.tunnel() else { continue };
            for device in vlan.devices().iter().filter(|d| d.has_routeros()) {
                vteps
                    .entry(AccessTopology::id(&vxlan))
                    .or_default()
                    .insert(device.id(), device.primary_ip_v4().and_then(|ip| ip.addr()));
            }
        }
        vteps
    };
    let (before, now) = (vteps(topology), vteps(after));
    let empty = BTreeMap::new();
    before
        .keys()
        .chain(now.keys())
        .filter(|vxlan| before.get(vxlan).unwrap_or(&empty) != now.get(vxlan).unwrap_or(&empty))
        .flat_map(|vxlan| {
            before
                .get(vxlan)
                .unwrap_or(&empty)
                .keys()
                .chain(now.get(vxlan).unwrap_or(&empty).keys())
        })
        .filter_map(|id| topology.get_device_by_id(id))
        .collect()
}

/// A random WPA key of 24 letters and digits.
pub(crate) fn new_psk() -> Box<str> {
    use rand::RngExt;
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..24)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect::<String>()
        .into()
}

/// `device port`, for messages.
/// `port` of `device` for the changelog (`i18n::changelog::Port`).
pub(crate) fn changelog_port(device: &DeviceAccess, port: &InterfaceAccess) -> changelog::Port {
    changelog::Port {
        device: device.name().into(),
        name: port.name().into(),
    }
}

/// `interface` of its own device for the changelog.
pub(crate) fn changelog_port_of(interface: &InterfaceAccess) -> changelog::Port {
    changelog::Port {
        device: interface
            .device()
            .map(|d| d.name().into())
            .unwrap_or_default(),
        name: interface.name().into(),
    }
}

pub(crate) fn port_name(interface: &InterfaceAccess) -> Box<str> {
    let device = interface.device();
    format!(
        "{} {}",
        device.as_ref().map(|d| d.name()).unwrap_or_default(),
        interface.name()
    )
    .into()
}

/// The sites of `devices`, each once: whose pools a helper takes from
/// (`Topology::pool_prefixes_for`).
pub(crate) fn sites_of<'a>(
    devices: impl IntoIterator<Item = &'a DeviceAccess>,
) -> Vec<crate::topology::SiteId> {
    let mut sites = Vec::new();
    for site in devices
        .into_iter()
        .filter_map(|device| device.site().map(|site| site.id()))
    {
        if !sites.contains(&site) {
            sites.push(site);
        }
    }
    sites
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        topology::access::{AccessTopology, interface::InterfaceAccess},
        topology::test::example_topology,
    };

    /// The preview is NetBox after the plan: a created interface with its new address, which
    /// is the primary IP; the topology the plan is computed from stays as it was.
    #[test]
    fn preview_has_what_the_plan_creates() {
        let topology = example_topology();
        let device = topology
            .list_devices()
            .find(|d| d.has_routeros() && d.primary_ip_v4().is_some())
            .expect("a router");
        let mut plan = NetboxPlan::new(&device, None);
        plan.steps = vec![
            PlanStep::CreateInterface(CreateInterface {
                device: plan_device(&device),
                name: "lo-test".into(),
                kind: "virtual".into(),
                vlan: None,
                tags: Box::default(),
                mac: None,
            }),
            PlanStep::CreateAddress(CreateAddress {
                address: "192.0.2.1/32".into(),
                device: plan_device(&device),
                interface: "lo-test".into(),
                prefix: "192.0.2.0/24".into(),
                on: ObjectId::Planned(0),
            }),
            PlanStep::SetPrimaryIp(SetPrimaryIp {
                device: plan_device(&device),
                version: IpVersion::V4,
                address: "192.0.2.1/32".into(),
                before: None,
                address_id: ObjectId::Planned(1),
                before_id: device.primary_ip_v4().map(|ip| ip.plan_id(ip.id().0)),
            }),
        ];
        let after = plan.preview_device(plan.device().id()).expect("preview");
        let lo = after
            .interfaces()
            .into_iter()
            .find(|i| i.name() == "lo-test")
            .expect("created interface");
        let address = lo
            .ips()
            .first()
            .and_then(|ip| ip.net())
            .map(|n| n.to_string());
        assert_eq!(address.as_deref(), Some("192.0.2.1/32"));
        let primary = after
            .primary_ip_v4()
            .and_then(|ip| ip.net())
            .map(|n| n.to_string());
        assert_eq!(primary.as_deref(), Some("192.0.2.1/32"));
        assert!(!device.interfaces().iter().any(|i| i.name() == "lo-test"));
    }

    /// A VTEP getting another primary IPv4 changes the VTEP list of every other one of its
    /// VXLAN: they are among the devices the plan changes, a router without the VXLAN isn't.
    #[test]
    fn a_vteps_new_address_changes_its_peers() {
        let topology = example_topology();
        let vxlan_devices = |vlan: &crate::topology::access::vlan::VlanAccess| {
            vlan.devices()
                .iter()
                .filter(|d| d.has_routeros() && d.primary_ip_v4().is_some())
                .map(DeviceAccess::id)
                .collect::<BTreeSet<_>>()
        };
        let peers = topology
            .list_vlans()
            .filter(|vlan| vlan.tunnel().is_some())
            .map(|vlan| vxlan_devices(&vlan))
            .find(|devices| devices.len() > 1)
            .expect("a VXLAN with two VTEPs");
        let vtep = *peers.first().expect("a VTEP");
        let device = topology.get_device_by_id(&vtep).expect("the VTEP");
        let mut plan = NetboxPlan::new(&device, None);
        plan.steps = vec![
            PlanStep::CreateInterface(CreateInterface {
                device: plan_device(&device),
                name: "lo-test".into(),
                kind: "virtual".into(),
                vlan: None,
                tags: Box::default(),
                mac: None,
            }),
            PlanStep::CreateAddress(CreateAddress {
                address: "192.0.2.1/32".into(),
                device: plan_device(&device),
                interface: "lo-test".into(),
                prefix: "192.0.2.0/24".into(),
                on: ObjectId::Planned(0),
            }),
            PlanStep::SetPrimaryIp(SetPrimaryIp {
                device: plan_device(&device),
                version: IpVersion::V4,
                address: "192.0.2.1/32".into(),
                before: None,
                address_id: ObjectId::Planned(1),
                before_id: device.primary_ip_v4().map(|ip| ip.plan_id(ip.id().0)),
            }),
        ];
        let changed = plan
            .changed_devices(&[])
            .iter()
            .map(DeviceAccess::id)
            .collect::<BTreeSet<_>>();
        assert!(peers.is_subset(&changed), "{peers:?} in {changed:?}");
        let all_vteps = topology
            .list_vlans()
            .filter(|vlan| vlan.tunnel().is_some())
            .flat_map(|vlan| vxlan_devices(&vlan))
            .collect::<BTreeSet<_>>();
        assert!(
            topology
                .list_devices()
                .filter(|d| d.has_routeros() && !all_vteps.contains(&d.id()))
                .all(|d| !changed.contains(&d.id())),
            "only VTEPs: {changed:?}"
        );
    }

    /// A link's steps in the preview: the cable joins the two ports, both have their address
    /// in the new prefix, label, MTU and `ospf`.
    #[test]
    fn preview_has_the_new_link() {
        let topology = example_topology();
        let free_port = |not: Option<DeviceId>| {
            topology
                .list_devices()
                .filter(|d| d.has_routeros() && Some(d.id()) != not)
                .flat_map(|d| d.interfaces().into_vec())
                .find(|i| {
                    i.is_ethernet_port()
                        && i.cable().is_none()
                        && i.ips().is_empty()
                        && i.bridge().is_none()
                        && !i.use_ospf()
                })
                .expect("a free port")
        };
        let a = free_port(None);
        let b = free_port(a.device().map(|d| d.id()));
        let (a_device, b_device) = (a.device().unwrap(), b.device().unwrap());
        let mut plan = NetboxPlan::new(&a_device, None);
        let update = |end: &InterfaceAccess, far: &DeviceAccess| {
            PlanStep::UpdateInterface(UpdateInterface {
                interface: plan_interface(end),
                label: Some(far.name().into()),
                label_before: end.label().map(Box::from),
                mtu: Some(2000),
                mtu_before: end.mtu(),
                tags_added: vec![flags::InterfaceTag::Ospf].into(),
                tags_removed: Vec::new(),
                poe: None,
                poe_before: None,
                poe_removed: false,
            })
        };
        let address = |end: &InterfaceAccess, address: &str| {
            PlanStep::CreateAddress(CreateAddress {
                address: address.into(),
                device: plan_device(&end.device().unwrap()),
                interface: end.name().into(),
                prefix: "192.0.2.0/31".into(),
                on: ObjectId::Netbox(end.id().0),
            })
        };
        plan.steps = vec![
            PlanStep::CreateCable(CreateCable {
                a: plan_interface(&a),
                b: plan_interface(&b),
                a_end: CableEnd::Interface,
            }),
            PlanStep::CreatePrefix(CreatePrefix {
                prefix: "192.0.2.0/31".into(),
                pool: "192.0.2.0/24".into(),
                description: "test".into(),
                site: None,
                vlan: None,
                dhcp_lease_time: None,
                holding: Box::default(),
            }),
            address(&a, "192.0.2.0/31"),
            address(&b, "192.0.2.1/31"),
            update(&a, &b_device),
            update(&b, &a_device),
        ];
        let after = plan.preview_topology().expect("preview");
        let a_after = after.get_interface_by_id(a.id()).unwrap();
        let connected = a_after.connected_interfaces();
        assert_eq!(
            connected.iter().map(|i| i.id()).collect::<Vec<_>>(),
            [b.id()]
        );
        for (end, address, far) in [
            (&a, "192.0.2.0/31", &b_device),
            (&b, "192.0.2.1/31", &a_device),
        ] {
            let end = after.get_interface_by_id(end.id()).unwrap();
            let net = end
                .ips()
                .first()
                .and_then(|ip| ip.net())
                .map(|n| n.to_string());
            assert_eq!(net.as_deref(), Some(address));
            let prefix = end
                .ips()
                .first()
                .and_then(|ip| ip.prefix())
                .and_then(|p| p.prefix());
            assert_eq!(
                prefix.map(|p| p.to_string()).as_deref(),
                Some("192.0.2.0/31")
            );
            assert_eq!(end.label(), Some(far.name()));
            assert_eq!(end.mtu(), Some(2000));
            assert!(end.use_ospf());
        }
    }
}
