//! Scope: The VLANs, WLANs, their groups and the connections as the UI's objects show them, from
//! NetBox alone; not what the generator makes of them (`device::ros`).
//!
//! docs/concepts/ui.md (U7): each is an object with views of its own (`/vlan/<id>`,
//! `/wlan-group/<id>`, `/connection/cable/<id>`, …) and in a list. What they read here is
//! NetBox's data, no device is asked: a VLAN's ports (untagged or tagged), its networks and
//! gateways, its WLANs; a WLAN group's controller, access points and WLANs; a connection's ends.
use super::{
    DeviceId, InterfaceId, Topology,
    findings::{DeviceRef, InterfaceRef, VlanRef, device_ref, interface_ref},
    natural::{naturalize, naturalize_interface},
};
use async_graphql::{Enum, SimpleObject};
use std::{collections::BTreeSet, sync::Arc};

#[cfg(test)]
mod test;

/// An object by its NetBox id and what names it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ObjectRef {
    pub id: u32,
    pub name: String,
}

/// What a port is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum InterfaceKind {
    Ethernet,
    Wireless,
    Loopback,
    Bridge,
    /// none of those: a VLAN interface, a tunnel, a VXLAN
    Virtual,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanGroupObject {
    pub id: u32,
    pub name: String,
    /// by VID
    pub vlans: Vec<VlanObject>,
}

/// A port the VLAN is at.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanPort {
    pub interface: InterfaceRef,
    /// tagged, else untagged (or the VLAN's own interface)
    pub tagged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct VlanObject {
    pub id: u32,
    pub name: String,
    pub vid: u16,
    pub group: ObjectRef,
    /// the VNI of the VXLAN carrying it to other devices
    pub vni: Option<u32>,
    /// the ports with the VLAN, by device and port
    pub ports: Vec<VlanPort>,
    /// the networks of the addresses on its ports (`192.168.10.0/24`)
    pub prefixes: Vec<String>,
    /// the devices with an address in it: its L3 gateways
    pub gateways: Vec<DeviceRef>,
    /// the WLANs on it, by SSID
    pub wlans: Vec<ObjectRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanGroupObject {
    pub id: u32,
    pub name: String,
    pub controller: Option<DeviceRef>,
    /// the access points, by name
    pub aps: Vec<DeviceRef>,
    /// the VLAN CAPsMAN uses
    pub management_vlan: Option<VlanRef>,
    /// by SSID
    pub wlans: Vec<WlanObject>,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanObject {
    pub id: u32,
    pub ssid: String,
    /// not switched off in NetBox: its access points send it
    pub enabled: bool,
    pub vlan: Option<VlanRef>,
    pub group: ObjectRef,
}

/// A NetBox location: a room, a flat, a floor.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct LocationObject {
    pub id: u32,
    /// its name and those of the ones it is in, the outermost first
    pub path: Vec<String>,
    pub site: Option<ObjectRef>,
    /// the devices without RouterOS at it and at the locations in it (a resident's PC, a
    /// printer), by name; the RouterOS ones are the devices' tree
    pub other_devices: Vec<DeviceRef>,
    /// the residents (NetBox owners) with a device at it or in it, by name
    pub residents: Vec<ObjectRef>,
}

/// A port of a device (an interface in NetBox) as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct PortObject {
    pub interface: InterfaceRef,
    pub label: String,
    pub kind: InterfaceKind,
    /// its untagged VLAN (or the VLAN of a VLAN interface)
    pub vlan: Option<VlanRef>,
    pub tagged_vlans: Vec<VlanRef>,
    /// with their length (`192.168.10.1/24`)
    pub addresses: Vec<String>,
    pub mtu: Option<u16>,
    pub poe: Option<super::PoeMode>,
    /// the bridge it is a port of
    pub bridge: Option<InterfaceRef>,
    /// its ports, for a bridge
    pub bridge_ports: Vec<InterfaceRef>,
    /// its cable or wireless link to another device's port
    pub connection: Option<ConnectionObject>,
    /// the OSPF and DHCP tags it has
    pub tags: Vec<String>,
}

/// What kind of connection, as in its path (`/connection/<kind>/<id>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Enum)]
pub enum ConnectionKind {
    /// a NetBox cable, through patch panels and circuits
    Cable,
    /// a NetBox wireless link
    Link,
    /// a NetBox tunnel
    Tunnel,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ConnectionObject {
    pub kind: ConnectionKind,
    /// NetBox's id of the cable, wireless link or tunnel
    pub id: u32,
    /// a tunnel's name; none for a cable or link, which are named by their ends
    pub name: Option<String>,
    pub a: InterfaceRef,
    /// none for a tunnel whose other end is outside NetBox
    pub b: Option<InterfaceRef>,
    /// a cable's NetBox `type` (`cat6`, `smf-os2`)
    pub cable_type: Option<String>,
    /// a tunnel's NetBox `encapsulation` (`wireguard`, `gre`) and `status` (`active`, `planned`)
    pub encapsulation: Option<String>,
    pub status: Option<String>,
}

fn device_order(device: &DeviceRef) -> String {
    naturalize(&device.name)
}

fn port_order(port: &InterfaceRef) -> (String, String) {
    (
        naturalize(&port.device.name),
        naturalize_interface(&port.name),
    )
}

impl Topology {
    fn device_ref_of(self: &Arc<Self>, id: DeviceId) -> Option<DeviceRef> {
        self.get_device_by_id(&id).map(|device| device_ref(&device))
    }
    fn interface_ref_of(self: &Arc<Self>, id: InterfaceId) -> Option<InterfaceRef> {
        self.get_interface_by_id(id).map(|i| interface_ref(&i))
    }

    /// The port `id` with what NetBox says of it and its connection.
    pub fn port_object(self: &Arc<Self>, id: InterfaceId) -> Option<PortObject> {
        let interface = self.interfaces.get(&id)?;
        let reference = self.interface_ref_of(id)?;
        let addresses = interface
            .ips
            .iter()
            .filter_map(|a| self.ip_addresses.get(a))
            .map(|a| a.ip.to_string())
            .collect();
        let mut bridge_ports = self
            .interfaces
            .iter()
            .filter(|(_, other)| other.bridge == Some(id))
            .filter_map(|(other, _)| self.interface_ref_of(*other))
            .collect::<Vec<_>>();
        bridge_ports.sort_by_cached_key(port_order);
        let connection = self
            .connection_objects()
            .into_iter()
            .filter(|c| c.kind != ConnectionKind::Tunnel)
            .find(|c| c.a.id == id.0 || c.b.as_ref().is_some_and(|b| b.id == id.0));
        let mut tags = Vec::new();
        for (on, tag) in [
            (interface.use_ospf, "ospf"),
            (interface.enable_dhcp_server, "dhcp"),
            (interface.enable_dhcp_client, "dhcp-client"),
            (interface.nat, "nat"),
            (interface.internet, "internet"),
            (interface.bench, "bench"),
        ] {
            if on {
                tags.push(tag.to_string());
            }
        }
        Some(PortObject {
            interface: reference,
            label: interface.label.to_string(),
            kind: match interface.port_type {
                Some(super::PortType::Ethernet) => InterfaceKind::Ethernet,
                Some(super::PortType::Wireless) => InterfaceKind::Wireless,
                Some(super::PortType::Loopback) => InterfaceKind::Loopback,
                Some(super::PortType::Bridge) => InterfaceKind::Bridge,
                None => InterfaceKind::Virtual,
            },
            vlan: interface.vlan.and_then(|vlan| self.vlan_ref(vlan)),
            tagged_vlans: interface
                .tagged_vlans
                .iter()
                .filter_map(|vlan| self.vlan_ref(*vlan))
                .collect(),
            addresses,
            mtu: interface.mtu,
            poe: interface.poe,
            bridge: interface
                .bridge
                .and_then(|bridge| self.interface_ref_of(bridge)),
            bridge_ports,
            connection,
            tags,
        })
    }

    /// Every location with its site, by site and path.
    pub fn location_objects(self: &Arc<Self>) -> Vec<LocationObject> {
        let mut locations = self
            .locations
            .iter()
            .map(|(id, location)| {
                // at it or in it: same site, its path a beginning of the device's
                let inside = |device: &DeviceId| {
                    self.devices.get(device).is_some_and(|data| {
                        data.site == location.site && data.location.starts_with(&location.path)
                    })
                };
                let mut other_devices = self
                    .devices
                    .iter()
                    .filter(|(device, data)| !data.has_routeros && inside(device))
                    .filter_map(|(device, _)| self.device_ref_of(*device))
                    .collect::<Vec<_>>();
                other_devices.sort_by_cached_key(|device| naturalize(&device.name));
                let mut residents = self
                    .owners
                    .iter()
                    .filter(|(_, owner)| owner.devices.iter().any(inside))
                    .map(|(owner, data)| ObjectRef {
                        id: owner.0,
                        name: data.name.to_string(),
                    })
                    .collect::<Vec<_>>();
                residents.sort_by_cached_key(|resident| naturalize(&resident.name));
                LocationObject {
                    id: id.0,
                    path: location.path.iter().map(ToString::to_string).collect(),
                    site: location.site.and_then(|site| {
                        Some(ObjectRef {
                            id: site.0,
                            name: self.sites.get(&site)?.name.to_string(),
                        })
                    }),
                    other_devices,
                    residents,
                }
            })
            .collect::<Vec<_>>();
        locations.sort_by(|a, b| {
            let site = |l: &LocationObject| l.site.as_ref().map(|s| naturalize(&s.name));
            site(a).cmp(&site(b)).then_with(|| a.path.cmp(&b.path))
        });
        locations
    }

    /// Every VLAN group with its VLANs, by name.
    pub fn vlan_group_objects(self: &Arc<Self>) -> Vec<VlanGroupObject> {
        let mut groups = self
            .vlan_groups
            .iter()
            .map(|(id, group)| {
                let mut vlans = group
                    .vlans
                    .iter()
                    .filter_map(|vlan| self.vlan_object(*vlan))
                    .collect::<Vec<_>>();
                vlans.sort_by_key(|vlan| (vlan.vid, vlan.id));
                VlanGroupObject {
                    id: id.0,
                    name: group.name.to_string(),
                    vlans,
                }
            })
            .collect::<Vec<_>>();
        groups.sort_by_cached_key(|group| (naturalize(&group.name), group.id));
        groups
    }

    fn vlan_object(self: &Arc<Self>, id: super::VlanId) -> Option<VlanObject> {
        let vlan = self.vlans.get(&id)?;
        let group = self.vlan_groups.get(&vlan.group);
        let mut ports = Vec::new();
        let mut prefixes = BTreeSet::new();
        let mut gateways = Vec::new();
        for (interface_id, interface) in &self.interfaces {
            let untagged = interface.vlan == Some(id);
            let tagged = interface.tagged_vlans.contains(&id);
            if !untagged && !tagged {
                continue;
            }
            let Some(reference) = self.interface_ref_of(*interface_id) else {
                continue;
            };
            if untagged && !interface.ips.is_empty() {
                for address in interface
                    .ips
                    .iter()
                    .filter_map(|a| self.ip_addresses.get(a))
                {
                    prefixes.insert(address.ip.trunc().to_string());
                }
                if !gateways.contains(&reference.device) {
                    gateways.push(reference.device.clone());
                }
            }
            ports.push(VlanPort {
                interface: reference,
                tagged,
            });
        }
        ports.sort_by_cached_key(|port| port_order(&port.interface));
        gateways.sort_by_cached_key(device_order);
        let mut wlans = vlan
            .wlans
            .iter()
            .filter_map(|wlan| {
                Some(ObjectRef {
                    id: wlan.0,
                    name: self.wlans.get(wlan)?.ssid.to_string(),
                })
            })
            .collect::<Vec<_>>();
        wlans.sort_by(|a, b| a.name.cmp(&b.name));
        Some(VlanObject {
            id: id.0,
            name: vlan.name.to_string(),
            vid: vlan.vlan_id,
            group: ObjectRef {
                id: vlan.group.0,
                name: group.map(|g| g.name.to_string()).unwrap_or_default(),
            },
            vni: vlan
                .vxlan
                .and_then(|vxlan| self.vxlans.get(&vxlan))
                .map(|vxlan| vxlan.vni),
            ports,
            prefixes: prefixes.into_iter().collect(),
            gateways,
            wlans,
        })
    }

    /// Every WLAN group with its WLANs, by name.
    pub fn wlan_group_objects(self: &Arc<Self>) -> Vec<WlanGroupObject> {
        let mut groups = self
            .wlan_groups
            .iter()
            .map(|(id, group)| {
                let mut aps = group
                    .aps
                    .iter()
                    .filter_map(|ap| self.device_ref_of(*ap))
                    .collect::<Vec<_>>();
                aps.sort_by_cached_key(device_order);
                let group_ref = ObjectRef {
                    id: id.0,
                    name: group.name.to_string(),
                };
                let mut wlans = group
                    .wlans
                    .iter()
                    .filter_map(|wlan_id| {
                        let wlan = self.wlans.get(wlan_id)?;
                        Some(WlanObject {
                            id: wlan_id.0,
                            ssid: wlan.ssid.to_string(),
                            enabled: wlan.enabled,
                            vlan: wlan.vlan.and_then(|vlan| self.vlan_ref(vlan)),
                            group: group_ref.clone(),
                        })
                    })
                    .collect::<Vec<_>>();
                wlans.sort_by(|a, b| a.ssid.cmp(&b.ssid));
                WlanGroupObject {
                    id: id.0,
                    name: group.name.to_string(),
                    controller: self.device_ref_of(group.controller),
                    aps,
                    management_vlan: group.mgmt_vlan.and_then(|vlan| self.vlan_ref(vlan)),
                    wlans,
                }
            })
            .collect::<Vec<_>>();
        groups.sort_by_cached_key(|group| (naturalize(&group.name), group.id));
        groups
    }

    fn vlan_ref(&self, id: super::VlanId) -> Option<VlanRef> {
        let vlan = self.vlans.get(&id)?;
        Some(VlanRef {
            id: id.0,
            vid: vlan.vlan_id,
            name: vlan.name.clone(),
        })
    }

    /// Every cable between two devices' interfaces (through patch panels and circuits), every
    /// wireless link and every tunnel, by kind and then by their first end.
    pub fn connection_objects(self: &Arc<Self>) -> Vec<ConnectionObject> {
        let mut connections = Vec::new();
        let mut seen = BTreeSet::new();
        for (id, interface) in &self.interfaces {
            let Some(access) = self.get_interface_by_id(*id) else {
                continue;
            };
            if let Some(cable) = interface.cable {
                for far in access.connected_interfaces().iter() {
                    let pair = (id.0.min(far.id().0), id.0.max(far.id().0));
                    if !seen.insert((ConnectionKind::Cable, pair)) {
                        continue;
                    }
                    let kind = self.cables.get(&cable).and_then(|c| c.kind.clone());
                    connections.push(ConnectionObject {
                        kind: ConnectionKind::Cable,
                        id: cable.0,
                        name: None,
                        a: interface_ref(&access),
                        b: Some(interface_ref(far)),
                        cable_type: kind.map(|kind| kind.to_string()),
                        encapsulation: None,
                        status: None,
                    });
                }
            }
            if let Some(link) = &interface.wireless_link
                && seen.insert((ConnectionKind::Link, (link.id, 0)))
            {
                connections.push(ConnectionObject {
                    kind: ConnectionKind::Link,
                    id: link.id,
                    name: None,
                    a: interface_ref(&access),
                    b: link.peer.and_then(|peer| self.interface_ref_of(peer)),
                    cable_type: None,
                    encapsulation: None,
                    status: None,
                });
            }
        }
        for (id, tunnel) in &self.tunnels {
            let mut ends = tunnel
                .ends
                .iter()
                .filter_map(|end| self.interface_ref_of(end.interface?));
            let Some(a) = ends.next() else {
                continue;
            };
            connections.push(ConnectionObject {
                kind: ConnectionKind::Tunnel,
                id: id.0,
                name: Some(tunnel.name.to_string()),
                a,
                b: ends.next(),
                cable_type: None,
                encapsulation: Some(tunnel.encapsulation.to_string()),
                status: Some(tunnel.status.to_string()),
            });
        }
        // the ends in a fixed order, whichever the interfaces were met in: the first by device
        // and port is A
        for connection in &mut connections {
            if let Some(b) = connection.b.take() {
                if port_order(&b) < port_order(&connection.a) {
                    connection.b = Some(std::mem::replace(&mut connection.a, b));
                } else {
                    connection.b = Some(b);
                }
            }
        }
        connections.sort_by_cached_key(|c| (c.kind, port_order(&c.a), c.id));
        connections
    }
}
