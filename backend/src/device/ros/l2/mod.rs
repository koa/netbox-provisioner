//! Scope: The bridges, ports and VLANs of a device out of NetBox; not the L3 on them (`addresses`,
//! `ospf`).
use crate::device::ros::{
    CAPS_BRIDGE_NAME, SetupError, VlanOnBridge,
    hw_facts::{SwitchChip, SwitchChips},
};
use crate::topology::access::AccessTopology;
use crate::topology::access::ip_addresses::IpAddressAccess;
use crate::topology::access::vxlan::VxlanAccess;
use crate::topology::access::wlan::WlanAccess;
use crate::topology::{
    InterfaceId, PhysicalPortId, VlanId,
    access::{
        cable::CablePortAccess, device::DeviceAccess, interface::InterfaceAccess, vlan::VlanAccess,
    },
};
use ipnet::IpNet;
use mikrotik_model::ascii::AsciiString;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
};

mod target;
pub(in crate::device::ros) use target::after_vlan_filtering_off;
#[cfg(test)]
mod test;

/// The highest VLAN ID RouterOS takes.
const MAX_VLAN_ID: u16 = 4094;

#[derive(Debug, Clone, PartialEq, Eq, Ord, PartialOrd)]
pub enum L2Port {
    TaggedEthernet {
        name: AsciiString,
        port: PhysicalPortId,
        root: InterfaceAccess,
    },
    UntaggedEthernet {
        name: AsciiString,
        port: PhysicalPortId,
        root: InterfaceAccess,
    },
    VxLan {
        name: AsciiString,
        vxlan: VxlanAccess,
    },
    CapsMan {
        wlan: WlanAccess,
    },
    Cap {
        wlan: WlanAccess,
    },
    CapsManMgmt,
    CapMgmt,
    /// An L3 address on this plane, together with the NetBox interface it is
    /// assigned to - whose tags (`ospf`/`dhcp`/`dhcp-client`) also apply to the
    /// logical interface the address ends up on.
    Ip {
        ip: IpAddressAccess,
        owner: InterfaceAccess,
    },
}

/// A device's full L2 setup, split into three independent kinds of L2 domains rather
/// than one flat list: a domain only needs the generality (and RouterOS config cost)
/// of a VLAN-filtering bridge once it actually carries more than one VLAN or a
/// VXLAN/CAPsMAN attachment (see `L2Setup::new`'s classification rule) - most domains
/// in practice are much simpler than that.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct L2Setup<N: NameGenerator> {
    pub name_generator: N,
    pub single_ports: Box<[SingleInterfaceEntry]>,
    pub simple_bridges: Box<[SimpleBridge]>,
    pub tagged_bridges: Box<[TaggedBridge]>,
    /// the ends of NetBox' WireGuard and GRE tunnels: interfaces of their own, never in a
    /// bridge (`super::wireguard`, `super::ipsec`)
    pub tunnels: Box<[TunnelInterface]>,
    /// the board's switch chips (`for_switch_chips`), none if unknown
    pub switch_chips: SwitchChips,
}

/// One physical port used standalone, with no RouterOS bridge interface created for
/// it at all (there is nothing to bridge together).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleInterfaceEntry {
    pub name: AsciiString,
    pub port: PhysicalPortId,
    pub root: InterfaceAccess,
    pub addresses: Box<[IpAddressAccess]>,
}
/// A tunnel's interface with its addresses, named as in NetBox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelInterface {
    pub name: AsciiString,
    pub interface: InterfaceAccess,
    pub addresses: Box<[IpAddressAccess]>,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SimpleBridgePort {
    Ethernet {
        name: AsciiString,
        port: PhysicalPortId,
        root: InterfaceAccess,
    },
    Ip(IpAddressAccess),
}

/// A RouterOS bridge without VLAN filtering, combining multiple ports into one flat
/// L2 domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleBridge {
    pub name: AsciiString,
    pub ports: BTreeSet<SimpleBridgePort>,
}

/// One VLAN's worth of ports on a `TaggedBridge`. Reuses `L2Port` directly (rather
/// than a separate per-context port enum) since a VLAN entry can legitimately carry
/// any of `L2Port`'s variants - including `VxLan`/`CapsMan`/`Cap`/`*Mgmt`, which is
/// exactly the per-household-VLAN VXLAN transport and WLAN mgmt-VLAN pattern this
/// network uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedBridgeEntry {
    pub ports: BTreeSet<L2Port>,
    pub vlan: Option<VlanAccess>,
    pub if_name: AsciiString,
}

impl SimpleBridge {
    /// Its ports that are no radio.
    pub fn switch_ports(&self) -> impl Iterator<Item = PhysicalPortId> + '_ {
        self.ports.iter().filter_map(|port| match port {
            SimpleBridgePort::Ethernet { port, .. } if !port.is_radio() => Some(*port),
            _ => None,
        })
    }
    /// Whether a radio is one of its ports.
    pub fn carries_radio(&self) -> bool {
        self.ports.iter().any(|port| {
            matches!(
                port,
                SimpleBridgePort::Ethernet { port, .. } if port.is_radio()
            )
        })
    }
    /// Whether the device has an address on it ([`L2Setup::queries_multicast`]).
    pub fn has_address(&self) -> bool {
        self.ports
            .iter()
            .any(|port| matches!(port, SimpleBridgePort::Ip(_)))
    }
}

impl TaggedBridge {
    /// Its ports that are no radio.
    pub fn switch_ports(&self) -> impl Iterator<Item = PhysicalPortId> + '_ {
        self.ports
            .values()
            .flat_map(|entry| &entry.ports)
            .filter_map(|port| match port {
                L2Port::TaggedEthernet { port, .. } | L2Port::UntaggedEthernet { port, .. }
                    if !port.is_radio() =>
                {
                    Some(*port)
                }
                _ => None,
            })
    }
    /// Whether a radio, a VXLAN or a CAPsMAN attachment is one of its ports.
    pub fn carries_radio(&self) -> bool {
        self.ports
            .values()
            .flat_map(|entry| &entry.ports)
            .any(|port| match port {
                L2Port::TaggedEthernet { port, .. } | L2Port::UntaggedEthernet { port, .. } => {
                    port.is_radio()
                }
                L2Port::VxLan { .. }
                | L2Port::CapsMan { .. }
                | L2Port::Cap { .. }
                | L2Port::CapsManMgmt
                | L2Port::CapMgmt => true,
                L2Port::Ip { .. } => false,
            })
    }
    /// Whether the device has an address in one of its VLANs ([`L2Setup::queries_multicast`]).
    pub fn has_address(&self) -> bool {
        self.ports
            .values()
            .flat_map(|entry| &entry.ports)
            .any(|port| matches!(port, L2Port::Ip { .. }))
    }
}

impl TaggedBridgeEntry {
    /// Whether the device itself is in this VLAN: an address on it, or a DHCP client from
    /// a tag of a member port's bridge. Otherwise it only switches the VLAN (an AP between
    /// its WLAN and the VXLAN) and needs no VLAN interface.
    pub fn has_l3(&self) -> bool {
        self.ports.iter().any(|port| match port {
            L2Port::Ip { .. } => true,
            L2Port::TaggedEthernet { root, .. } | L2Port::UntaggedEthernet { root, .. } => {
                root.is_enable_dhcp_client()
            }
            _ => false,
        })
    }
    /// Whether it gets a VLAN interface on its bridge: the device is in it ([`Self::has_l3`])
    /// and its name isn't one of its ports' (a port named like the VLAN carries it itself).
    pub fn has_vlan_interface(&self) -> bool {
        let is_physical_name = self.ports.iter().any(|p| {
            matches!(
                p,
                L2Port::TaggedEthernet { name, .. } | L2Port::UntaggedEthernet { name, .. }
                    if *name == self.if_name
            )
        });
        !is_physical_name && self.has_l3()
    }
}

/// A VLAN a CRS1xx/2xx switch carries in its own tables instead of its bridge (E17,
/// [`L2Setup::switch_vlans`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchVlan {
    pub vlan_id: u16,
    /// the ports that tag it
    pub tagged: BTreeSet<AsciiString>,
    /// its access ports
    pub untagged: BTreeSet<AsciiString>,
    /// the device is in it, over a VLAN interface on the bridge: the switch's CPU port is a
    /// tagged member
    pub cpu: bool,
}

/// A VLAN-filtering RouterOS bridge, keyed by numeric VLAN ID. A key's VLAN ID is
/// either the real NetBox-assigned one, or - for a VLAN entry with no numeric ID yet,
/// or the "untagged, no VLAN" default entry - a synthetic one assigned by
/// `L2Setup::new` (see its `next_synthetic_vlan_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedBridge {
    pub name: AsciiString,
    pub ports: BTreeMap<u16, TaggedBridgeEntry>,
}

pub trait NameGenerator {
    fn generate_interface_name<'s>(&mut self, interface: &'s InterfaceAccess) -> Cow<'s, str>;
    fn generate_vxlan_name<'s>(&mut self, vxlan: &'s VxlanAccess) -> Cow<'s, str>;
    fn generate_vlan_name<'s>(
        &mut self,
        vlan: Option<&'s VlanAccess>,
        vlan_id: u16,
    ) -> Cow<'s, str>;
    fn generate_main_bridge<'s>(
        &mut self,
        root_device: Option<&'s InterfaceAccess>,
    ) -> Cow<'s, str>;
}
#[derive(Debug, Copy, Clone)]
pub struct KeepNameGenerator;
impl NameGenerator for KeepNameGenerator {
    fn generate_interface_name<'s>(&mut self, interface: &'s InterfaceAccess) -> Cow<'s, str> {
        Cow::Borrowed(interface.name())
    }

    fn generate_vxlan_name<'s>(&mut self, vxlan: &'s VxlanAccess) -> Cow<'s, str> {
        vxlan
            .name()
            .map(Cow::Borrowed)
            .unwrap_or_else(|| format!("vxlan-{}", vxlan.id().0).into())
    }

    fn generate_vlan_name<'s>(
        &mut self,
        _vlan: Option<&'s VlanAccess>,
        vlan_id: u16,
    ) -> Cow<'s, str> {
        format!("vlan-{}", vlan_id).into()
    }

    fn generate_main_bridge<'s>(
        &mut self,
        _root_device: Option<&'s InterfaceAccess>,
    ) -> Cow<'s, str> {
        "bridge".into()
    }
}
/// `inner`, but a port in `kept` (by its default name) keeps the name it has on the device: a
/// legacy radio CAPsMAN manages can't be renamed (`WirelessDeviceDataCurrent::managed_radios`).
pub struct KeptNames<N> {
    pub inner: N,
    pub kept: HashMap<AsciiString, AsciiString>,
}
impl<N: NameGenerator> NameGenerator for KeptNames<N> {
    fn generate_interface_name<'s>(&mut self, interface: &'s InterfaceAccess) -> Cow<'s, str> {
        let kept = interface
            .external_port()
            .and_then(|port| self.kept.get(&AsciiString::from(port.to_string())));
        match kept {
            Some(name) => name.to_string().into(),
            None => self.inner.generate_interface_name(interface),
        }
    }
    fn generate_vxlan_name<'s>(&mut self, vxlan: &'s VxlanAccess) -> Cow<'s, str> {
        self.inner.generate_vxlan_name(vxlan)
    }
    fn generate_vlan_name<'s>(
        &mut self,
        vlan: Option<&'s VlanAccess>,
        vlan_id: u16,
    ) -> Cow<'s, str> {
        self.inner.generate_vlan_name(vlan, vlan_id)
    }
    fn generate_main_bridge<'s>(
        &mut self,
        root_device: Option<&'s InterfaceAccess>,
    ) -> Cow<'s, str> {
        self.inner.generate_main_bridge(root_device)
    }
}
#[derive(Debug, Copy, Clone)]
pub struct EndpointNameGenerator;

impl NameGenerator for EndpointNameGenerator {
    fn generate_interface_name<'s>(&mut self, interface: &'s InterfaceAccess) -> Cow<'s, str> {
        // a 60 GHz radio is found by its name (`/interface/w60g` has no `default-name`), so
        // it can't be renamed
        if let Some(port @ PhysicalPortId::W60g(_)) = interface.external_port() {
            return port.to_string().into();
        }
        let mut parts = Vec::new();
        if let Some(short) = interface.short_name() {
            parts.push(short.to_string());
        }
        // A human-entered label on the interface itself is the strongest signal of
        // intent (e.g. "AP Keller", "Bachmann Dachboden") and is how most
        // customer/household links are documented in practice - NetBox rarely
        // models a separate cabled far-end device for those. Only fall back to
        // describing the cable's far end (useful for infrastructure links between
        // NetBox-modeled devices, which are typically left unlabeled) when no label
        // was given.
        if let Some(label) = interface.label() {
            parts.push(name_part(label));
        } else {
            enum WalkResult {
                None,
                Single(CablePortAccess),
                Multiple,
            }
            let mut walk_result = WalkResult::None;
            let cable_port_access = interface.cable_port();
            cable_port_access.walk_cable(
                &mut (|path| {
                    let far_port = path.far_port();
                    if far_port != &cable_port_access {
                        match &walk_result {
                            WalkResult::None => {
                                walk_result = WalkResult::Single(far_port.clone());
                            }
                            WalkResult::Single(access) if access == far_port => {}
                            _ => walk_result = WalkResult::Multiple,
                        }
                    }
                }),
            );
            if let WalkResult::Single(access) = walk_result {
                // Exactly one descriptor for the far end: the far device's name
                // (`e02-hegglin`, as in the reference exports), falling back to the far
                // port's short name and then its raw name only for an unnamed device -
                // not several combined, which used to produce redundant names like
                // `e02-hegglin-ether1`, and not the far port first, which produced
                // `e14-e01` for every link between two RouterOS devices.
                let far_descriptor = [
                    access.device().map(|device| device.name().to_string()),
                    match &access {
                        CablePortAccess::Interface(ifa) => {
                            ifa.short_name().map(|short| short.to_string())
                        }
                        _ => None,
                    },
                    access.name().map(str::to_string),
                ]
                .into_iter()
                .flatten()
                .map(|descriptor| name_part(&descriptor))
                .find(|descriptor| !descriptor.is_empty());
                parts.extend(far_descriptor);
            }
        }
        parts.retain(|part| !part.is_empty());
        if parts.is_empty() {
            parts.push(name_part(interface.name()));
        }
        parts.join("-").into()
    }

    /// `vxlan-{l2vpn-name}`, as in the reference exports (`vxlan-client-berg`).
    fn generate_vxlan_name<'s>(&mut self, vxlan: &'s VxlanAccess) -> Cow<'s, str> {
        vxlan
            .name()
            .map(name_part)
            .filter(|name| !name.is_empty())
            .map(|name| format!("vxlan-{name}").into())
            .unwrap_or_else(|| KeepNameGenerator.generate_vxlan_name(vxlan))
    }

    fn generate_vlan_name<'s>(
        &mut self,
        vlan: Option<&'s VlanAccess>,
        vlan_id: u16,
    ) -> Cow<'s, str> {
        vlan.and_then(|vlan| vlan.name())
            .map(name_part)
            .filter(|name| !name.is_empty())
            .map(|name| format!("vlan-{name}-{vlan_id}"))
            .unwrap_or_else(|| format!("vlan-{vlan_id}"))
            .into()
    }

    fn generate_main_bridge<'s>(
        &mut self,
        root_device: Option<&'s InterfaceAccess>,
    ) -> Cow<'s, str> {
        root_device
            .map(|d| name_part(d.name()))
            .filter(|name| !name.is_empty())
            .map(|name| format!("bridge-{name}").into())
            .unwrap_or_else(|| "bridge".into())
    }
}

impl<G: NameGenerator> L2Setup<G> {
    pub fn new(device: &DeviceAccess, mut name_generator: G) -> Result<Self, SetupError> {
        let mut planes = BTreeMap::<(Option<InterfaceId>, Option<VlanId>), BTreeSet<L2Port>>::new();
        let mut vlans = HashMap::new();
        let mut root_interfaces = HashMap::<InterfaceId, InterfaceAccess>::new();
        let referenced_bridges = device
            .interfaces()
            .iter()
            .filter_map(|interface| interface.bridge().map(|bridge| bridge.id()))
            .collect::<HashSet<_>>();
        let wireguard = super::wireguard::ends_at(device)
            .into_iter()
            .map(|end| end.interface)
            .chain(
                super::ipsec::ends_at(device)
                    .into_iter()
                    .map(|end| end.interface),
            )
            .collect::<HashSet<_>>();
        // a planned tunnel's interface waits for its tunnel: nothing of it yet
        let (_, planned) = super::tunnel::ends_of_generated(device);
        let mut tunnels = Vec::new();
        for interface in device.interfaces() {
            if planned.contains(&interface.id()) {
                continue;
            }
            if wireguard.contains(&interface.id()) {
                tunnels.push(TunnelInterface {
                    name: AsciiString::from(interface.name()),
                    addresses: interface.ips(),
                    interface: interface.clone(),
                });
                continue;
            }
            let root_device = interface.bridge().unwrap_or(interface.clone());
            // An interface that carries a VLAN but names no bridge (and isn't one
            // itself) joins the device's default bridge - the root-less group, the
            // same one VXLAN/CAPsMAN/CAP entries land in - so a VLAN that only needs
            // L2 here (e.g. AP access ports in a VXLAN-transported household VLAN)
            // doesn't require modeling a bridge in NetBox at all.
            let carries_vlan =
                interface.untagged_vlan().is_some() || interface.tagged_vlans().next().is_some();
            let is_bridge = interface.is_bridge() || referenced_bridges.contains(&interface.id());
            let bridge_id = if interface.bridge().is_none() && carries_vlan && !is_bridge {
                None
            } else {
                Some(root_device.id())
            };
            if let Some(bridge_id) = bridge_id {
                root_interfaces
                    .entry(bridge_id)
                    .or_insert_with(|| root_device.clone());
            }
            let mut vlan_added = false;
            if let Some(port) = interface.external_port() {
                // a CAP's radio keeps its name: CAPsMAN binds it, and RouterOS refuses to
                // rename a bound radio
                let name =
                    if matches!(port, PhysicalPortId::Wifi(_)) && device.wifi_cap_of().is_some() {
                        Cow::Owned(port.to_string())
                    } else {
                        name_generator.generate_interface_name(&interface)
                    };
                for (vlan, port) in interface
                    .tagged_vlans()
                    .map(|vlan| {
                        (
                            vlan,
                            L2Port::TaggedEthernet {
                                name: name.to_string().into(),
                                port,
                                root: root_device.clone(),
                            },
                        )
                    })
                    .chain(interface.untagged_vlan().map(|vlan| {
                        (
                            vlan,
                            L2Port::UntaggedEthernet {
                                name: name.to_string().into(),
                                port,
                                root: root_device.clone(),
                            },
                        )
                    }))
                {
                    vlan_added = true;
                    planes
                        .entry((bridge_id, Some(vlan.id)))
                        .or_default()
                        .insert(port);
                    vlans.insert(vlan.id, vlan);
                }
                // A member port without a VLAN of its own is in its bridge's untagged
                // VLAN, if the bridge has one: a bridge in NetBox with an untagged VLAN
                // is a flat port group in that VLAN (e.g. a switch LAN in a household
                // VLAN), so a tunnel or gateway of that VLAN must reach these ports.
                let bridge_vlan = interface.bridge().and_then(|bridge| bridge.untagged_vlan());
                if !vlan_added && let Some(vlan) = bridge_vlan {
                    vlan_added = true;
                    planes
                        .entry((bridge_id, Some(vlan.id)))
                        .or_default()
                        .insert(L2Port::UntaggedEthernet {
                            name: name.to_string().into(),
                            port,
                            root: root_device.clone(),
                        });
                    vlans.insert(vlan.id, vlan);
                }
                if !vlan_added {
                    planes
                        .entry((bridge_id, None))
                        .or_default()
                        .insert(L2Port::UntaggedEthernet {
                            name: name.to_string().into(),
                            port,
                            root: root_device.clone(),
                        });
                }
            }
            // An interface's own IP addresses belong on whichever VLAN it itself
            // represents - its `untagged_vlan()`, same as for a physical access port
            // above - not unconditionally on the no-VLAN bucket. This is what lets a
            // NetBox-modeled "VLAN interface" (a virtual interface with no external
            // port, just a `vlan` and `ips`) carry that VLAN's L3 address.
            let ip_vlan = interface.untagged_vlan();
            let ip_vlan_id = ip_vlan.as_ref().map(|vlan| vlan.id);
            if let Some(vlan) = ip_vlan {
                vlans.insert(vlan.id, vlan);
            }
            for ip in interface.ips().into_iter() {
                planes
                    .entry((bridge_id, ip_vlan_id))
                    .or_default()
                    .insert(L2Port::Ip {
                        ip,
                        owner: interface.clone(),
                    });
            }
        }
        if let Some(wlan) = device.wlan_ap_of() {
            if let Some(vlan) = wlan.mgmt_vlan() {
                plane_of_vlan(&mut planes, vlan.id).insert(L2Port::CapMgmt);
                vlans.insert(vlan.id, vlan);
            }
            for wlan in wlan.wlan() {
                if let Some(vlan) = wlan.vlan() {
                    plane_of_vlan(&mut planes, vlan.id).insert(L2Port::Cap { wlan });
                    vlans.insert(vlan.id, vlan);
                }
            }
        }
        if let Some(wlan) = device.wlan_controller_of() {
            if let Some(vlan) = wlan.mgmt_vlan() {
                plane_of_vlan(&mut planes, vlan.id).insert(L2Port::CapsManMgmt);
                vlans.insert(vlan.id, vlan);
            }
            for wlan in wlan.wlan() {
                if let Some(vlan) = wlan.vlan() {
                    plane_of_vlan(&mut planes, vlan.id).insert(L2Port::CapsMan { wlan });
                    vlans.insert(vlan.id, vlan);
                }
            }
        }
        // Every VLAN used here that is also used on another device, in a VLAN group
        // with a VNI, reaches those devices through the group's VXLAN: a VLAN trunk,
        // so the VXLAN joins each such VLAN tagged. It goes root-less and so lands
        // wherever that VLAN is (an explicit bridge carrying it, or the default
        // bridge), like the CAP/CAPsMAN entries.
        for vlan in vlans.values() {
            check_l2_domain(device, vlan)?;
            if let Some(vxlan) = vlan.tunnel() {
                let name = AsciiString::from(name_generator.generate_vxlan_name(&vxlan).as_ref());
                plane_of_vlan(&mut planes, vlan.id).insert(L2Port::VxLan { name, vxlan });
            }
        }
        // Regroup by root device: each root ends up with its own map of
        // vlan -> ports, which the classification below turns into exactly one
        // single_ports/simple_bridges/tagged_bridges entry.
        let mut by_root =
            BTreeMap::<Option<InterfaceId>, BTreeMap<Option<VlanId>, BTreeSet<L2Port>>>::new();
        for ((root, vlan), ports) in planes {
            by_root.entry(root).or_default().insert(vlan, ports);
        }

        // Entries of the root-less group (VXLAN/CAPsMAN/CAP attachments from
        // `plane_of_vlan`, and interfaces carrying a VLAN without naming a bridge)
        // belong wherever that same NetBox VLAN is actually carried by an explicit
        // bridge, if any - merge them in. A VLAN with no explicit bridge keeps its
        // place in the root-less group, which becomes the device's default
        // `TaggedBridge` (see classification below). The untagged/no-VLAN entry is
        // never merged: it has no VLAN identity that could match another bridge.
        if let Some(virtual_group) = by_root.remove(&None) {
            for (vlan, virtual_ports) in virtual_group {
                let merged = vlan
                    .is_some()
                    .then(|| by_root.values_mut().find_map(|sub| sub.get_mut(&vlan)))
                    .flatten()
                    .map(|existing| existing.extend(virtual_ports.iter().cloned()));
                if merged.is_none() {
                    by_root.entry(None).or_default().insert(vlan, virtual_ports);
                }
            }
        }

        // Only now, after merging, can the same numeric VLAN ID still show up in
        // more than one place - the same NetBox VLAN on two explicit bridges, or two
        // different NetBox VLANs sharing an ID on one device. Also collects the
        // real IDs in use, to seed `next_synthetic_vlan_id` so it never collides.
        let mut planes_by_real_vlan_id = HashMap::<u16, Vec<BTreeSet<L2Port>>>::new();
        for sub in by_root.values() {
            for (vlan_id, ports) in sub {
                if let Some(numeric_id) = vlan_id
                    .as_ref()
                    .and_then(|vlan_id| vlans.get(vlan_id))
                    .and_then(VlanAccess::vlan_id)
                {
                    planes_by_real_vlan_id
                        .entry(numeric_id)
                        .or_default()
                        .push(ports.clone());
                }
            }
        }
        let used_real_vlan_ids = planes_by_real_vlan_id
            .keys()
            .copied()
            .collect::<HashSet<_>>();
        planes_by_real_vlan_id.retain(|_, planes| planes.len() > 1);
        if !planes_by_real_vlan_id.is_empty() {
            return Err(SetupError::AmbiguousVlanIds(planes_by_real_vlan_id));
        }

        // Merging is per VLAN, so a bridge-less trunk port could end up split
        // across an explicit bridge and the default one - but a port can only be a
        // member of one bridge.
        // The same goes for the VXLAN, which joins every tunneled VLAN: two of them
        // on different bridges would make it a member of both.
        let mut root_of_port = HashMap::<&AsciiString, Option<InterfaceId>>::new();
        for (root, sub) in &by_root {
            for port in sub.values().flatten() {
                if let L2Port::TaggedEthernet { name, .. }
                | L2Port::UntaggedEthernet { name, .. }
                | L2Port::VxLan { name, .. } = port
                    && *root_of_port.entry(name).or_insert(*root) != *root
                {
                    let split = by_root
                        .iter()
                        .flat_map(|(root, sub)| {
                            sub.iter().map(move |(vlan, ports)| (root, vlan, ports))
                        })
                        .filter(|(_, _, ports)| {
                            ports.iter().any(|p| {
                                matches!(p, L2Port::TaggedEthernet { name: n, .. }
                                    | L2Port::UntaggedEthernet { name: n, .. }
                                    | L2Port::VxLan { name: n, .. } if n == name)
                            })
                        })
                        .map(|(root, vlan, _)| {
                            let vlan = vlan.and_then(|id| vlans.get(&id));
                            VlanOnBridge {
                                vlan: vlan.and_then(VlanAccess::vlan_id),
                                vlan_name: vlan.and_then(VlanAccess::name).map(Box::from),
                                bridge: root
                                    .and_then(|id| root_interfaces.get(&id))
                                    .map(|bridge| bridge.name().into()),
                            }
                        })
                        .collect();
                    return Err(SetupError::PortInMultipleBridges {
                        port: name.clone(),
                        vlans: split,
                    });
                }
            }
        }

        let mut next_synthetic_vlan_id = {
            let mut used = used_real_vlan_ids;
            move || {
                let mut candidate = 60000;
                while !used.insert(candidate) {
                    candidate += 1;
                }
                candidate
            }
        };

        let mut single_ports = Vec::new();
        let mut simple_bridges = Vec::new();
        let mut tagged_bridges = Vec::new();
        for (root, sub) in by_root {
            let has_special_port = sub.values().flatten().any(|p| {
                matches!(
                    p,
                    L2Port::VxLan { .. }
                        | L2Port::CapsMan { .. }
                        | L2Port::Cap { .. }
                        | L2Port::CapsManMgmt
                        | L2Port::CapMgmt
                )
            });
            let is_flat = sub.len() == 1 && sub.contains_key(&None);
            if root.is_some() && is_flat && !has_special_port {
                let ports = sub.into_values().next().expect("checked len == 1 above");
                let untagged = ports
                    .iter()
                    .filter_map(|p| match p {
                        L2Port::UntaggedEthernet { name, port, root } => Some((name, *port, root)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let addresses = ports
                    .iter()
                    .filter_map(|p| match p {
                        L2Port::Ip { ip, .. } => Some(ip.clone()),
                        _ => None,
                    })
                    .collect::<Box<[_]>>();
                if let [(name, port, port_root)] = untagged.as_slice() {
                    single_ports.push(SingleInterfaceEntry {
                        name: (*name).clone(),
                        port: *port,
                        root: (*port_root).clone(),
                        addresses,
                    });
                } else {
                    let name = AsciiString::from(
                        name_generator
                            .generate_main_bridge(root.and_then(|id| root_interfaces.get(&id)))
                            .as_ref(),
                    );
                    let bridge_ports = ports
                        .iter()
                        .filter_map(|p| match p {
                            L2Port::UntaggedEthernet { name, port, root } => {
                                Some(SimpleBridgePort::Ethernet {
                                    name: name.clone(),
                                    port: *port,
                                    root: root.clone(),
                                })
                            }
                            L2Port::Ip { ip, .. } => Some(SimpleBridgePort::Ip(ip.clone())),
                            _ => None,
                        })
                        .collect();
                    simple_bridges.push(SimpleBridge {
                        name,
                        ports: bridge_ports,
                    });
                }
            } else {
                // On a WLAN AP the default bridge is the one the CAP datapath (or the
                // legacy CAP's `bridge`) references, so WLAN clients, the VXLAN and local
                // access ports of the same VLAN share one L2 domain.
                let name = if root.is_none() && device.wlan_ap_of().is_some() {
                    AsciiString::from(CAPS_BRIDGE_NAME.as_slice())
                } else {
                    AsciiString::from(
                        name_generator
                            .generate_main_bridge(root.and_then(|id| root_interfaces.get(&id)))
                            .as_ref(),
                    )
                };
                let mut entries = BTreeMap::new();
                for (vlan_id, ports) in sub {
                    let vlan = vlan_id.and_then(|id| vlans.get(&id).cloned());
                    let numeric_vlan_id = vlan
                        .as_ref()
                        .and_then(VlanAccess::vlan_id)
                        .unwrap_or_else(&mut next_synthetic_vlan_id);
                    // A bridge member port never carries its own IP once enslaved, so
                    // the L3 presence for a VLAN always sits on the bridge itself (the
                    // "no VLAN"/native entry) or on a dedicated `/interface/vlan`
                    // sub-interface (every other entry) - never on a member port's own
                    // name, regardless of how many physical ports carry that VLAN.
                    let if_name = if vlan_id.is_none() {
                        name.clone()
                    } else {
                        AsciiString::from(
                            name_generator
                                .generate_vlan_name(vlan.as_ref(), numeric_vlan_id)
                                .as_ref(),
                        )
                    };
                    entries.insert(
                        numeric_vlan_id,
                        TaggedBridgeEntry {
                            ports,
                            vlan,
                            if_name,
                        },
                    );
                }
                tagged_bridges.push(TaggedBridge {
                    name,
                    ports: entries,
                });
            }
        }

        Ok(L2Setup {
            tunnels: tunnels.into(),
            name_generator,
            single_ports: single_ports.into_boxed_slice(),
            simple_bridges: simple_bridges.into_boxed_slice(),
            tagged_bridges: tagged_bridges.into_boxed_slice(),
            switch_chips: SwitchChips::default(),
        })
    }

    /// The setup for a board with these switch chips (`hw_facts::SwitchChips`), with as much
    /// as they can in hardware. Every chip but a CRS1xx/2xx's offloads only one bridge, so the
    /// bridges whose switch ports are all on chips that keep VLAN filtering in hardware become
    /// one (`into_one_bridge`); a port of the CPU in such a bridge runs in software either way.
    /// A bridge that snoops IGMP (`snoops_multicast`) on a chip that can't offload snooping
    /// stays out: it runs on the CPU anyway.
    pub fn for_switch_chips(mut self, chips: SwitchChips) -> Self {
        self.switch_chips = chips.clone();
        fn mergeable(
            chips: &SwitchChips,
            ports: impl Iterator<Item = PhysicalPortId>,
            carries_radio: bool,
        ) -> bool {
            let mut on_chips = ports.filter_map(|port| chips.chip_of(port)).peekable();
            on_chips.peek().is_some()
                && on_chips.all(|chip| {
                    chip.offloads_vlan_filtering()
                        && (chip.offloads_igmp_snooping() || !carries_radio)
                })
        }
        self.into_one_bridge(
            |bridge| mergeable(&chips, bridge.switch_ports(), bridge.carries_radio()),
            |bridge| mergeable(&chips, bridge.switch_ports(), bridge.carries_radio()),
        )
    }

    /// Whether the VLANs of `bridge` go into the switch's own tables
    /// ([`SwitchChip::vlans_in_switch_table`], E17): every port of it is an Ethernet port on
    /// such a chip, every VLAN has an ID of RouterOS's range, and nothing but addresses is in
    /// it besides (a VXLAN, radio or CAPsMAN needs the CPU, which bridges them in software
    /// anyway). Such a bridge stays without VLAN filtering.
    pub fn vlans_in_switch_table(&self, bridge: &TaggedBridge) -> bool {
        bridge.switch_ports().next().is_some()
            && bridge
                .ports
                .keys()
                .all(|vlan_id| (1..=4094).contains(vlan_id))
            && bridge
                .ports
                .values()
                .flat_map(|entry| &entry.ports)
                .all(|port| match port {
                    L2Port::TaggedEthernet { port, .. } | L2Port::UntaggedEthernet { port, .. } => {
                        !port.is_radio()
                            && self
                                .switch_chips
                                .chip_of(*port)
                                .is_some_and(SwitchChip::vlans_in_switch_table)
                    }
                    L2Port::Ip { .. } => true,
                    _ => false,
                })
    }

    /// The VLANs of the bridges whose VLANs go into the switch's tables
    /// ([`Self::vlans_in_switch_table`]), by VLAN ID.
    pub fn switch_vlans(&self) -> Box<[SwitchVlan]> {
        let mut vlans = self
            .tagged_bridges
            .iter()
            .filter(|bridge| self.vlans_in_switch_table(bridge))
            .flat_map(|bridge| &bridge.ports)
            .map(|(&vlan_id, entry)| {
                let mut vlan = SwitchVlan {
                    vlan_id,
                    tagged: BTreeSet::new(),
                    untagged: BTreeSet::new(),
                    cpu: entry.has_vlan_interface(),
                };
                for port in &entry.ports {
                    match port {
                        L2Port::TaggedEthernet { name, .. } => {
                            vlan.tagged.insert(name.clone());
                        }
                        L2Port::UntaggedEthernet { name, .. } => {
                            vlan.untagged.insert(name.clone());
                        }
                        _ => {}
                    }
                }
                vlan
            })
            .collect::<Vec<_>>();
        vlans.sort_by_key(|vlan| vlan.vlan_id);
        vlans.into()
    }

    /// Whether a bridge with these ports snoops IGMP/MLD. Without it Android and ChromeOS got
    /// no IPv6 address in the WLAN behind srv-router-berg (SLAAC only, the WLAN on a VXLAN in
    /// the router's bridge), so a bridge with a radio, VXLAN or CAPsMAN attachment snoops
    /// always; before that no bridge snooped and the clients on cable got their addresses. Any
    /// other bridge snoops too, but where a chip of its ports would offload the bridge without
    /// snooping and not with it.
    pub fn snoops_multicast(
        &self,
        ports: impl Iterator<Item = PhysicalPortId>,
        carries_radio: bool,
        vlan_filtering: bool,
    ) -> bool {
        carries_radio
            || !ports
                .filter_map(|port| self.switch_chips.chip_of(port))
                .any(|chip| {
                    chip.offloads_bridges()
                        && !chip.offloads_igmp_snooping()
                        && (!vlan_filtering || chip.offloads_vlan_filtering())
                })
    }

    /// Whether a bridge that snoops ([`Self::snoops_multicast`]) is the querier and a
    /// permanent multicast router too (`multicast-router=permanent` of the bridge itself, its
    /// CPU gets every group): where the device has an address on it, in the WLAN the router.
    /// Android and ChromeOS in the WLAN behind srv-router-berg lost their IPv6 address now and
    /// then (internal websites unreachable, IPv6 only). On a CHR (`tests/chr_network/
    /// multicast.rs`) the querier alone broke it every time: the bridge registers its own
    /// groups in VLAN 1 only, not in the VLAN of its VLAN interface, so a client coming back
    /// got no answer to its RS and couldn't reach the router, till the next unsolicited RA;
    /// as a permanent multicast router it worked. In the WLAN the cause were other devices'
    /// router advertisements (`setup_router_advertisements`); with only the router's it works
    /// there with both set. Not on a bridge without an address of the device (an AP between
    /// its WLAN and the VXLAN): its IGMP queries would come from 0.0.0.0, which some clients
    /// ignore. Two queriers in a segment elect one, the lowest address.
    pub fn queries_multicast(&self, snoops: bool, has_address: bool) -> bool {
        snoops && has_address
    }

    /// The bridges `merge_simple` and `merge_tagged` pick as one VLAN-filtering bridge; the
    /// others stay as they are. With one bridge or none to merge nothing changes. Each flat
    /// bridge becomes a VLAN of its own, with an ID local to the device from 4094 down that no
    /// merged VLAN has; it is never tagged towards another device, its ports are access ports.
    /// A VLAN entry without a VLAN ID of RouterOS's range (the native entry of a tagged bridge)
    /// gets one the same way. A VLAN with an address gets a VLAN interface, named after the
    /// bridge it was (`vlan-switch-clients-4094`). The bridge is `bridge-caps` if that is one
    /// of them, else the main bridge (`bridge`, `bridge-switch` if a bridge left out has that
    /// name).
    pub fn into_one_bridge(
        mut self,
        merge_simple: impl Fn(&SimpleBridge) -> bool,
        merge_tagged: impl Fn(&TaggedBridge) -> bool,
    ) -> Self {
        let (merged_simple, mut kept_simple): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.simple_bridges)
                .into_iter()
                .partition(&merge_simple);
        let (merged_tagged, mut kept_tagged): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.tagged_bridges)
                .into_iter()
                .partition(&merge_tagged);
        if merged_simple.len() + merged_tagged.len() <= 1 {
            kept_simple.extend(merged_simple);
            kept_tagged.extend(merged_tagged);
            self.simple_bridges = kept_simple.into_boxed_slice();
            self.tagged_bridges = kept_tagged.into_boxed_slice();
            return self;
        }
        let mut used = merged_tagged
            .iter()
            .flat_map(|bridge| bridge.ports.keys().copied())
            .filter(|id| *id <= MAX_VLAN_ID)
            .collect::<HashSet<_>>();
        let mut next_local_id = move || {
            let mut candidate = MAX_VLAN_ID;
            while !used.insert(candidate) {
                candidate -= 1;
            }
            candidate
        };
        let main = AsciiString::from(self.name_generator.generate_main_bridge(None).as_ref());
        let name = merged_tagged
            .iter()
            .find(|bridge| *bridge.name == CAPS_BRIDGE_NAME[..])
            .map(|bridge| bridge.name.clone())
            .unwrap_or_else(|| {
                // a bridge left out may carry the name already
                if kept_tagged.iter().any(|bridge| bridge.name == main)
                    || kept_simple.iter().any(|bridge| bridge.name == main)
                {
                    AsciiString::from(format!("{main}-switch").as_str())
                } else {
                    main
                }
            });
        let local_vlan_name = |bridge: &AsciiString, id: u16| {
            let bridge = bridge.to_string();
            let part = name_part(bridge.strip_prefix("bridge-").unwrap_or(&bridge));
            AsciiString::from(format!("vlan-{part}-{id}").as_str())
        };
        let mut entries = BTreeMap::new();
        for bridge in merged_tagged {
            for (id, mut entry) in bridge.ports {
                let id = if id <= MAX_VLAN_ID {
                    id
                } else {
                    let local = next_local_id();
                    entry.if_name = local_vlan_name(&bridge.name, local);
                    local
                };
                entries.insert(id, entry);
            }
        }
        for bridge in merged_simple {
            let id = next_local_id();
            let owner = bridge.ports.iter().find_map(|port| match port {
                SimpleBridgePort::Ethernet { root, .. } => Some(root.clone()),
                SimpleBridgePort::Ip(_) => None,
            });
            let ports = bridge
                .ports
                .into_iter()
                .filter_map(|port| match port {
                    SimpleBridgePort::Ethernet { name, port, root } => {
                        Some(L2Port::UntaggedEthernet { name, port, root })
                    }
                    SimpleBridgePort::Ip(ip) => {
                        let owner = ip.interface().or_else(|| owner.clone())?;
                        Some(L2Port::Ip { ip, owner })
                    }
                })
                .collect();
            entries.insert(
                id,
                TaggedBridgeEntry {
                    ports,
                    vlan: None,
                    if_name: local_vlan_name(&bridge.name, id),
                },
            );
        }
        kept_tagged.push(TaggedBridge {
            name,
            ports: entries,
        });
        self.tagged_bridges = kept_tagged.into_boxed_slice();
        self.simple_bridges = kept_simple.into_boxed_slice();
        self
    }

    /// A unified view over every logical L3 interface this device ends up with,
    /// regardless of which of the three L2 domain kinds it came from - used by
    /// IP/DHCP and OSPF setup, which don't care about that distinction.
    pub fn logical_interfaces(&self) -> impl Iterator<Item = LogicalInterface<'_>> {
        let singles = self.single_ports.iter().map(|s| LogicalInterface {
            if_name: &s.name,
            ports: Box::new([&s.name]),
            addresses: s.addresses.clone(),
            use_ospf: s.root.use_ospf(),
            enable_dhcp_client: s.root.is_enable_dhcp_client(),
            enable_dhcp_server: s.root.is_enable_dhcp_server(),
            nat: s.root.is_nat(),
            internet: s.root.is_internet(),
        });
        let simple = self.simple_bridges.iter().map(|b| {
            let addresses = b
                .ports
                .iter()
                .filter_map(|p| match p {
                    SimpleBridgePort::Ip(ip) => Some(ip.clone()),
                    _ => None,
                })
                .collect();
            let roots = b
                .ports
                .iter()
                .filter_map(|p| match p {
                    SimpleBridgePort::Ethernet { root, .. } => Some(root),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let ports = b
                .ports
                .iter()
                .filter_map(|p| match p {
                    SimpleBridgePort::Ethernet { name, .. } => Some(name),
                    _ => None,
                })
                .collect();
            LogicalInterface {
                if_name: &b.name,
                ports,
                addresses,
                use_ospf: roots.iter().any(|r| r.use_ospf()),
                enable_dhcp_client: roots.iter().any(|r| r.is_enable_dhcp_client()),
                enable_dhcp_server: roots.iter().any(|r| r.is_enable_dhcp_server()),
                nat: roots.iter().any(|r| r.is_nat()),
                internet: roots.iter().any(|r| r.is_internet()),
            }
        });
        let tagged = self.tagged_bridges.iter().flat_map(|b| {
            b.ports.values().map(|entry| {
                let addresses = entry
                    .ports
                    .iter()
                    .filter_map(|p| match p {
                        L2Port::Ip { ip, .. } => Some(ip.clone()),
                        _ => None,
                    })
                    .collect();
                // Tags count from the bridge the member ports belong to and from
                // whichever interface owns an address on this VLAN - the latter is
                // the only place to put them for a VLAN on the default bridge, which
                // has no NetBox interface of its own.
                let roots = entry
                    .ports
                    .iter()
                    .filter_map(|p| match p {
                        L2Port::TaggedEthernet { root, .. }
                        | L2Port::UntaggedEthernet { root, .. } => Some(root),
                        L2Port::Ip { owner, .. } => Some(owner),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let ports = entry
                    .ports
                    .iter()
                    .filter_map(|p| match p {
                        L2Port::TaggedEthernet { name, .. }
                        | L2Port::UntaggedEthernet { name, .. } => Some(name),
                        _ => None,
                    })
                    .collect();
                LogicalInterface {
                    if_name: &entry.if_name,
                    ports,
                    addresses,
                    use_ospf: roots.iter().any(|r| r.use_ospf()),
                    enable_dhcp_client: roots.iter().any(|r| r.is_enable_dhcp_client()),
                    enable_dhcp_server: roots.iter().any(|r| r.is_enable_dhcp_server()),
                    nat: roots.iter().any(|r| r.is_nat()),
                    internet: roots.iter().any(|r| r.is_internet()),
                }
            })
        });
        let tunnels = self.tunnels.iter().map(|t| LogicalInterface {
            if_name: &t.name,
            ports: Box::new([]),
            addresses: t.addresses.clone(),
            use_ospf: t.interface.use_ospf(),
            enable_dhcp_client: false,
            enable_dhcp_server: false,
            nat: false,
            internet: false,
        });
        singles.chain(simple).chain(tagged).chain(tunnels)
    }
}

/// One logical L3-capable interface (a standalone port, a flat bridge, or one VLAN of
/// a tagged bridge), as seen by `L2Setup::logical_interfaces`.
pub struct LogicalInterface<'a> {
    pub if_name: &'a AsciiString,
    /// the Ethernet ports beneath it, by their generated names: the port itself, a flat
    /// bridge's, or those carrying the VLAN (`l3hw::cpu_ports`)
    pub ports: Box<[&'a AsciiString]>,
    pub addresses: Box<[IpAddressAccess]>,
    pub use_ospf: bool,
    pub enable_dhcp_client: bool,
    pub enable_dhcp_server: bool,
    pub nat: bool,
    pub internet: bool,
}

/// Turns free text from NetBox (labels, device and VLAN names) into one part of a
/// RouterOS interface name: lowercase, German umlauts transliterated (`Büro` ->
/// `buero`), every run of other characters outside `[a-z0-9]` (spaces, `/`, `.`,
/// accents...) a single `-`, no leading/trailing `-`. Interface names have to stay
/// ASCII, and a `/` would even be misread as a table path in a RouterOS script.
/// Deliberately no case-based word splitting (`to_case`), which would also split
/// at digits and turn `1og-sw2` into `1-og-sw-2`.
fn name_part(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut pending_separator = false;
    let mut buf = [0u8; 4];
    for c in raw.chars().flat_map(char::to_lowercase) {
        let piece = match c {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => c.encode_utf8(&mut buf),
            _ => {
                pending_separator = true;
                continue;
            }
        };
        if pending_separator && !result.is_empty() {
            result.push('-');
        }
        pending_separator = false;
        result.push_str(piece);
    }
    result
}

impl<G: NameGenerator> L2Setup<G> {
    /// The bridge a WLAN of this AP or controller is in: the one carrying its VLAN, where
    /// its clients join through the CAP's datapath (or, with the legacy CAPsMAN, the
    /// CAP's `bridge`). `None` for a WLAN without VLAN.
    pub fn bridge_of_wlan(&self, wlan: &WlanAccess) -> Option<&AsciiString> {
        self.tagged_bridges.iter().find_map(|bridge| {
            bridge
                .ports
                .values()
                .any(|entry| {
                    entry.ports.iter().any(|port| {
                        matches!(port, L2Port::Cap { wlan: w } | L2Port::CapsMan { wlan: w }
                            if w == wlan)
                    })
                })
                .then_some(&bridge.name)
        })
    }

    /// Where a physical port ended up.
    pub fn placement_of_port(&self, port: PhysicalPortId) -> Option<PortPlacement<'_>> {
        let standalone = self
            .single_ports
            .iter()
            .find(|entry| entry.port == port)
            .map(|entry| PortPlacement {
                name: &entry.name,
                bridge: None,
            });
        let in_simple_bridge = || {
            self.simple_bridges.iter().find_map(|bridge| {
                bridge.ports.iter().find_map(|member| match member {
                    SimpleBridgePort::Ethernet { name, port: p, .. } if *p == port => {
                        Some(PortPlacement {
                            name,
                            bridge: Some(&bridge.name),
                        })
                    }
                    _ => None,
                })
            })
        };
        let in_tagged_bridge = || {
            self.tagged_bridges.iter().find_map(|bridge| {
                bridge
                    .ports
                    .values()
                    .flat_map(|entry| &entry.ports)
                    .find_map(|member| match member {
                        L2Port::TaggedEthernet { name, port: p, .. }
                        | L2Port::UntaggedEthernet { name, port: p, .. }
                            if *p == port =>
                        {
                            Some(PortPlacement {
                                name,
                                bridge: Some(&bridge.name),
                            })
                        }
                        _ => None,
                    })
            })
        };
        standalone
            .or_else(in_simple_bridge)
            .or_else(in_tagged_bridge)
    }
}

/// Where a physical port ended up ([`L2Setup::placement_of_port`]).
#[derive(Debug, Clone, Copy)]
pub struct PortPlacement<'a> {
    /// its generated interface name
    pub name: &'a AsciiString,
    /// the bridge it is a member of (`None` for a standalone port)
    pub bridge: Option<&'a AsciiString>,
}

/// Rejects a VLAN whose L2 domain - every device it is tunneled to, or just this
/// device for a local VLAN - would be broken: a loop through a cable next to the
/// tunnel, more than one IP network, or more than one DHCP server. Each of these
/// would only show up as an outage after provisioning, so nothing gets generated.
fn check_l2_domain(device: &DeviceAccess, vlan: &VlanAccess) -> Result<(), SetupError> {
    let vlan_name = || vlan.name().unwrap_or_default().into();
    let carries =
        |interface: &InterfaceAccess| interface.carried_vlans().iter().any(|v| v.id == vlan.id);
    let tunneled = vlan.tunnel().is_some();
    let domain = if tunneled {
        vlan.devices()
    } else {
        Box::new([device.clone()])
    };
    if tunneled {
        for interface in device.interfaces().iter().filter(|i| carries(i)) {
            for far in interface.connected_interfaces() {
                let far_device = far.device();
                let on_other_device = far_device.as_ref().is_some_and(|d| d.id() != device.id());
                if on_other_device && carries(&far) {
                    return Err(SetupError::VlanOnCableAndTunnel {
                        vlan: vlan_name(),
                        interface: interface.name().into(),
                        far_end: describe(&far),
                    });
                }
            }
        }
    }
    let mut networks = BTreeMap::<IpNet, Vec<String>>::new();
    let mut dhcp_servers = Vec::new();
    for member in domain.iter() {
        for interface in member.interfaces().iter() {
            if interface.untagged_vlan().is_none_or(|v| v.id != vlan.id) {
                continue;
            }
            for net in interface.ips().iter().filter_map(IpAddressAccess::net) {
                networks
                    .entry(net.trunc())
                    .or_default()
                    .push(describe(interface));
            }
            if interface.is_enable_dhcp_server() {
                dhcp_servers.push(describe(interface));
            }
        }
    }
    for family_is_v4 in [true, false] {
        let family = networks
            .iter()
            .filter(|(net, _)| matches!(net, IpNet::V4(_)) == family_is_v4)
            .map(|(net, owners)| format!("{net} ({})", owners.join(", ")))
            .collect::<Vec<_>>();
        if family.len() > 1 {
            return Err(SetupError::MultipleNetworksOnVlan {
                vlan: vlan_name(),
                networks: family,
            });
        }
    }
    if dhcp_servers.len() > 1 {
        return Err(SetupError::MultipleDhcpServersOnVlan {
            vlan: vlan_name(),
            servers: dhcp_servers,
        });
    }
    Ok(())
}

/// `device:interface`, for error messages.
fn describe(interface: &InterfaceAccess) -> String {
    let device = interface.device();
    let device_name = device.as_ref().map(|d| d.name()).unwrap_or_default();
    format!("{device_name}:{}", interface.name())
}

fn plane_of_vlan(
    planes: &mut BTreeMap<(Option<InterfaceId>, Option<VlanId>), BTreeSet<L2Port>>,
    vlan: VlanId,
) -> &mut BTreeSet<L2Port> {
    planes.entry((None, Some(vlan))).or_default()
}
