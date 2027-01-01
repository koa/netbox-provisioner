//! Scope: Access to the topology's records, one module per kind; not what is derived from several
//! (`topology`'s other submodules).
use crate::topology::{DeviceId, InterfaceId, Topology};
use async_graphql::InputObject;
use device::DeviceAccess;
use interface::InterfaceAccess;
use std::cmp::Ordering;
use std::sync::Arc;

pub mod cable;
pub mod circuit_termination;
pub mod connections;
pub mod device;
pub mod front_port;
pub mod graphql;
pub mod interface;
pub mod ip_addresses;
pub mod ip_prefix;
pub mod ip_ranges;
pub mod rear_port;
pub mod site;
pub mod vlan;
pub mod vxlan;
pub mod wlan;
pub mod wlan_group;

pub trait AccessTopology {
    type Id: Copy + Ord;
    type Data;
    fn topology(&self) -> Arc<Topology>;
    fn id(&self) -> Self::Id;
    fn data(&self) -> Option<&Self::Data>;
    fn create(topology: Arc<Topology>, id: Self::Id) -> Self;

    fn create_access<Id, Access>(&self) -> impl Fn(Id) -> Access
    where
        Access: AccessTopology<Id = Id>,
    {
        |id| Access::create(self.topology(), id)
    }

    fn cmp(&self, other: &Self) -> Ordering {
        self.id().cmp(&other.id())
    }
}

impl Topology {
    pub fn list_wlan_groups(self: &Arc<Self>) -> impl Iterator<Item = wlan_group::WlanGroupAccess> {
        let topo = self;
        self.wlan_groups
            .keys()
            .copied()
            .map(move |id| wlan_group::WlanGroupAccess::create(topo.clone(), id))
    }
    pub fn list_devices(self: &Arc<Self>) -> impl Iterator<Item = DeviceAccess> {
        let topo = self;
        self.devices
            .keys()
            .copied()
            .map(move |id| DeviceAccess::create(topo.clone(), id))
    }
    pub fn list_front_ports(self: &Arc<Self>) -> impl Iterator<Item = front_port::FrontPortAccess> {
        let topo = self;
        self.front_ports
            .keys()
            .copied()
            .map(move |id| front_port::FrontPortAccess::create(topo.clone(), id))
    }
    pub fn get_device_by_id(self: &Arc<Self>, id: &DeviceId) -> Option<DeviceAccess> {
        if self.devices.contains_key(id) {
            Some(DeviceAccess::create(self.clone(), *id))
        } else {
            None
        }
    }
    pub fn list_vlans(self: &Arc<Self>) -> impl Iterator<Item = vlan::VlanAccess> {
        let topo = self;
        self.vlans
            .keys()
            .copied()
            .map(move |id| vlan::VlanAccess::create(topo.clone(), id))
    }
    /// Every address NetBox has in `network`, on whatever it is assigned to (only the hosts:
    /// `Topology::addresses_in`).
    pub fn address_records_in(
        self: &Arc<Self>,
        network: ipnet::IpNet,
    ) -> impl Iterator<Item = ip_addresses::IpAddressAccess> {
        let topo = self;
        self.ip_addresses
            .iter()
            .filter(move |(_, address)| network.contains(&address.ip.addr()))
            .map(move |(id, _)| ip_addresses::IpAddressAccess::create(topo.clone(), *id))
    }
    pub fn get_interface_by_id(self: &Arc<Self>, id: InterfaceId) -> Option<InterfaceAccess> {
        self.interfaces
            .contains_key(&id)
            .then(|| InterfaceAccess::create(self.clone(), id))
    }
}

#[derive(InputObject, Clone, serde::Deserialize)]
pub struct AdhocCredentials {
    username: Option<Box<str>>,
    #[graphql(secret)]
    password: Option<Box<str>>,
}

/// Without the password: a session's choice may go into a log.
impl std::fmt::Debug for AdhocCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdhocCredentials")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<secret>"))
            .finish()
    }
}

/// How to reach a device (`DeviceAccess::connect`): at `address`, else its primary IP; with
/// the credentials named `credentialName` or the ad-hoc ones, else those of its tenant. Empty,
/// the way NetBox gives. A session's choice (`session_access`), never a field's argument.
#[derive(InputObject, Default, Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTarget {
    address: Option<String>,
    credential_name: Option<Box<str>>,
    adhoc_credentials: Option<AdhocCredentials>,
}

impl DeviceTarget {
    /// At the NetBox address with the credentials named `credentials` (else the tenant's).
    pub fn named(credentials: Option<Box<str>>) -> Self {
        DeviceTarget {
            credential_name: credentials,
            ..Default::default()
        }
    }
}
