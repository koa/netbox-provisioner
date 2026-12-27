//! Scope: Access to an interface and what is connected to it; nothing else.
use crate::topology::{
    Interface, InterfaceId, PhysicalPortId, PoeMode, PortType, Radio, Topology, WirelessLinkEnd,
    access::{
        AccessTopology,
        cable::{CableAccess, CablePortAccess},
        device::DeviceAccess,
        ip_addresses::IpAddressAccess,
        vlan::VlanAccess,
    },
};
use async_graphql::Object;
use mikrotik_model::ascii::AsciiString;
use std::cmp::Ordering;
use std::{
    fmt::{Debug, Formatter},
    sync::Arc,
};

#[derive(Clone, PartialEq, Eq)]
pub struct InterfaceAccess {
    topology: Arc<Topology>,
    id: InterfaceId,
}
impl PartialOrd for InterfaceAccess {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(Ord::cmp(self, other))
    }
}
impl Ord for InterfaceAccess {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}

impl AccessTopology for InterfaceAccess {
    type Id = InterfaceId;
    type Data = Interface;

    fn topology(&self) -> Arc<Topology> {
        self.topology.clone()
    }

    fn id(&self) -> Self::Id {
        self.id
    }

    fn data(&self) -> Option<&Self::Data> {
        self.topology.interfaces.get(&self.id)
    }

    fn create(topology: Arc<Topology>, id: Self::Id) -> Self {
        InterfaceAccess { topology, id }
    }
}

impl InterfaceAccess {
    pub fn id(&self) -> InterfaceId {
        self.id
    }
    pub fn name(&self) -> &str {
        self.data().map(|d| d.name.as_ref()).unwrap_or_default()
    }
    pub fn cable(&self) -> Option<CableAccess> {
        self.data().and_then(|c| c.cable).map(self.create_access())
    }
    pub fn label(&self) -> Option<&str> {
        self.data()
            .map(|d| d.label.as_ref())
            .filter(|l| !l.is_empty())
    }

    pub fn use_ospf(&self) -> bool {
        self.data().map(|d| d.use_ospf).unwrap_or(false)
    }
    pub fn is_enable_dhcp_client(&self) -> bool {
        self.data().map(|d| d.enable_dhcp_client).unwrap_or(false)
    }
    pub fn is_enable_dhcp_server(&self) -> bool {
        self.data().map(|d| d.enable_dhcp_server).unwrap_or(false)
    }
    pub fn is_nat(&self) -> bool {
        self.data().map(|d| d.nat).unwrap_or(false)
    }
    pub fn is_internet(&self) -> bool {
        self.data().map(|d| d.internet).unwrap_or(false)
    }
    /// A port of the bench (NetBox tag `bench`, `device::bench`).
    pub fn is_bench(&self) -> bool {
        self.data().is_some_and(|d| d.bench)
    }
    pub fn external_port(&self) -> Option<PhysicalPortId> {
        self.data().and_then(|d| d.external)
    }
    /// RF role, channel and wireless link of a radio port, if NetBox has an RF role.
    pub fn radio(&self) -> Option<&Radio> {
        self.data().and_then(|d| d.radio.as_ref())
    }
    pub fn is_ethernet_port(&self) -> bool {
        self.external_port()
            .map(|p| p.is_ethernet())
            .unwrap_or(false)
    }
    /// An Ethernet port by its RouterOS name, on a device without RouterOS by its NetBox type
    /// (a Wave Nano's `eth0`).
    pub fn is_any_ethernet_port(&self) -> bool {
        self.is_ethernet_port()
            || (self.is_ethernet() && self.device().is_some_and(|d| !d.has_routeros()))
    }

    pub fn device(&self) -> Option<DeviceAccess> {
        self.data().map(|d| d.device).map(self.create_access())
    }
    pub fn connected_interfaces(&self) -> Box<[InterfaceAccess]> {
        self.cable_port().connected_interfaces()
    }

    pub fn cable_port(&self) -> CablePortAccess {
        CablePortAccess::Interface(self.clone())
    }

    pub fn ips(&self) -> Box<[IpAddressAccess]> {
        self.data()
            .map(|d| d.ips.iter().copied().map(self.create_access()).collect())
            .unwrap_or_default()
    }

    /// The short name of its port among the ports of its device
    /// ([`PhysicalPortId::short_name_among`]): what its generated name starts with.
    pub fn short_name(&self) -> Option<AsciiString> {
        let port = self.external_port()?;
        let siblings = self
            .device()
            .map(|device| device.interfaces())
            .unwrap_or_default()
            .iter()
            .filter_map(InterfaceAccess::external_port)
            .collect::<Vec<_>>();
        Some(port.short_name_among(siblings))
    }

    pub fn interface_name(&self) -> Option<AsciiString> {
        self.short_name().map(|short| {
            if let Some(label) = self.label() {
                let mut name = short.0.to_vec();
                name.push(b'-');
                for char in label.chars() {
                    if char.is_ascii_alphanumeric() {
                        name.push(char as u8);
                    } else {
                        match char {
                            '-' | '.' => name.push(b'-'),
                            'ä' => name.extend_from_slice(b"ae"),
                            'ö' => name.extend_from_slice(b"oe"),
                            'ü' => name.extend_from_slice(b"ue"),
                            _ => {}
                        }
                    }
                }
                name.into_boxed_slice().into()
            } else {
                short
            }
        })
    }
    pub fn untagged_vlan(&self) -> Option<VlanAccess> {
        self.data().and_then(|d| d.vlan).map(self.create_access())
    }
    pub fn tagged_vlans(&self) -> impl Iterator<Item = VlanAccess> {
        self.data()
            .into_iter()
            .flat_map(|data| data.tagged_vlans.iter().copied().map(self.create_access()))
    }
    /// VLANs this interface carries on its own (untagged and tagged), or else the
    /// ones of the bridge it is a member of - what ends up on the cable.
    pub fn carried_vlans(&self) -> Box<[VlanAccess]> {
        let own = self
            .untagged_vlan()
            .into_iter()
            .chain(self.tagged_vlans())
            .collect::<Box<[_]>>();
        if !own.is_empty() {
            return own;
        }
        self.bridge()
            .map(|bridge| {
                bridge
                    .untagged_vlan()
                    .into_iter()
                    .chain(bridge.tagged_vlans())
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn bridge(&self) -> Option<InterfaceAccess> {
        self.data().and_then(|d| d.bridge).map(self.create_access())
    }
    /// Whether NetBox models this interface itself as a bridge (interface type
    /// `bridge`), regardless of whether any port references it yet.
    /// NetBox type Ethernet (copper or SFP), on any device; `is_ethernet_port` also needs a
    /// RouterOS port name.
    pub fn is_ethernet(&self) -> bool {
        self.data()
            .is_some_and(|d| d.port_type == Some(PortType::Ethernet))
    }
    pub fn is_bridge(&self) -> bool {
        self.data()
            .is_some_and(|d| d.port_type == Some(PortType::Bridge))
    }
    /// The L3 MTU NetBox gives the port, `None` for RouterOS's 1500.
    /// its MAC address (upper case), which only a lease client has in NetBox
    pub fn mac(&self) -> Option<&str> {
        self.data().and_then(|d| d.mac.as_deref())
    }
    /// every MAC assigned to it in NetBox, the primary one among them
    pub fn macs(&self) -> &[Box<str>] {
        self.data().map(|d| &*d.macs).unwrap_or_default()
    }
    pub fn mtu(&self) -> Option<u16> {
        self.data().and_then(|d| d.mtu)
    }
    /// NetBox `speed` in kbit/s: the port runs at it, without auto-negotiation.
    pub fn speed(&self) -> Option<u32> {
        self.data().and_then(|d| d.speed)
    }
    pub fn duplex(&self) -> Option<crate::topology::Duplex> {
        self.data().and_then(|d| d.duplex)
    }
    pub fn enable_poe(&self) -> bool {
        self.poe() == Some(PoeMode::Pse)
    }
    pub fn poe(&self) -> Option<PoeMode> {
        self.data().and_then(|d| d.poe)
    }
    /// NetBox `poe_type` `passive-…`
    pub fn passive_poe(&self) -> bool {
        self.data().is_some_and(|d| d.passive_poe)
    }
    /// An end of a NetBox wireless link.
    pub fn has_wireless_link(&self) -> bool {
        self.wireless_link().is_some()
    }
    /// The NetBox wireless link it is an end of.
    pub fn wireless_link(&self) -> Option<&WirelessLinkEnd> {
        self.data().and_then(|d| d.wireless_link.as_ref())
    }
    /// The interface at the other end of its wireless link.
    pub fn wireless_peer(&self) -> Option<InterfaceAccess> {
        let peer = self.wireless_link()?.peer?;
        self.topology().get_interface_by_id(peer)
    }
    /// NetBox type 802.11ad/ay: a 60 GHz radio.
    pub fn is_sixty_ghz(&self) -> bool {
        self.data().is_some_and(|d| d.sixty_ghz)
    }
}

impl Debug for InterfaceAccess {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let device = self.device();
        let device_name = device.as_ref().map(|d| d.name()).unwrap_or_default();
        let if_name = self.name();
        write!(f, "InterfaceAccess({:?};{device_name}:{if_name})", self.id)
    }
}

#[Object]
impl InterfaceAccess {
    #[graphql(name = "id")]
    async fn api_id(&self) -> u32 {
        self.id.0
    }
    #[graphql(name = "name")]
    async fn api_name(&self) -> &str {
        self.name()
    }
    #[graphql(name = "ips")]
    async fn api_ips(&self) -> Box<[IpAddressAccess]> {
        self.ips()
    }
}
