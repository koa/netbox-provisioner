//! Scope: The directory of the jump search: every object the UI has a page for, with the words it
//! is found by; not the search itself (the frontend filters it).
//!
//! docs/concepts/ui.md („Sprungsuche“, U2, U6): one query when the topology is new, then the
//! browser filters as the user types. An object is found by its name and what an admin types
//! instead: a device by its serial number and primary addresses, a port by every address on it
//! (IPv4 and IPv6) and its MACs, a VLAN by its VID, a WLAN by its SSID, a prefix by itself.
//! Only a port with an address or a MAC is an entry: the others are found by their device.
use super::{Topology, natural::naturalize};
use async_graphql::{Enum, SimpleObject};
use std::sync::Arc;

#[cfg(test)]
mod test;

/// What an entry is, in the order the search lists a type's hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Enum)]
pub enum DirectoryKind {
    Device,
    Port,
    Site,
    Location,
    VlanGroup,
    Vlan,
    WlanGroup,
    Wlan,
    Prefix,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct DirectoryEntry {
    pub kind: DirectoryKind,
    /// its NetBox id
    pub id: u32,
    /// as the result names it: a port with its device (`lab-hex ether2`), a location with the
    /// ones it is in
    pub name: String,
    /// the device of a port
    pub device: Option<u32>,
    /// its site, where it has one
    pub site: Option<u32>,
    /// what else it is found by, as typed: addresses without their length, MACs, VID, SSID,
    /// serial number
    pub terms: Vec<String>,
}

impl Topology {
    /// Every entry of the jump search, by kind and then NetBox's order of names.
    pub fn directory(self: &Arc<Self>) -> Vec<DirectoryEntry> {
        let address = |id: &super::IpAddressId| {
            self.ip_addresses
                .get(id)
                .map(|address| address.ip.addr().to_string())
        };
        let mut entries = Vec::new();
        for (id, device) in &self.devices {
            let mut terms = Vec::new();
            terms.extend(device.serial.as_deref().map(str::to_string));
            terms.extend(device.primary_ip_v4.as_ref().and_then(address));
            terms.extend(device.primary_ip_v6.as_ref().and_then(address));
            entries.push(DirectoryEntry {
                kind: DirectoryKind::Device,
                id: id.0,
                name: device.name.to_string(),
                device: None,
                site: device.site.map(|site| site.0),
                terms,
            });
        }
        for (id, interface) in &self.interfaces {
            let mut terms = interface.ips.iter().filter_map(address).collect::<Vec<_>>();
            terms.extend(interface.mac.as_deref().map(str::to_string));
            terms.extend(interface.macs.iter().map(|mac| mac.to_string()));
            terms.dedup();
            if terms.is_empty() {
                continue;
            }
            let Some(device) = self.devices.get(&interface.device) else {
                continue;
            };
            entries.push(DirectoryEntry {
                kind: DirectoryKind::Port,
                id: id.0,
                name: format!("{} {}", device.name, interface.name),
                device: Some(interface.device.0),
                site: device.site.map(|site| site.0),
                terms,
            });
        }
        for (id, site) in &self.sites {
            entries.push(DirectoryEntry {
                kind: DirectoryKind::Site,
                id: id.0,
                name: site.name.to_string(),
                device: None,
                site: Some(id.0),
                terms: Vec::new(),
            });
        }
        for (id, location) in &self.locations {
            entries.push(DirectoryEntry {
                kind: DirectoryKind::Location,
                id: id.0,
                name: location.path.join(" › "),
                device: None,
                site: location.site.map(|site| site.0),
                terms: Vec::new(),
            });
        }
        for (id, group) in &self.vlan_groups {
            entries.push(plain(DirectoryKind::VlanGroup, id.0, &group.name));
        }
        for (id, vlan) in &self.vlans {
            entries.push(DirectoryEntry {
                terms: vec![vlan.vlan_id.to_string()],
                ..plain(DirectoryKind::Vlan, id.0, &vlan.name)
            });
        }
        for (id, group) in &self.wlan_groups {
            entries.push(plain(DirectoryKind::WlanGroup, id.0, &group.name));
        }
        for (id, wlan) in &self.wlans {
            entries.push(plain(DirectoryKind::Wlan, id.0, &wlan.ssid));
        }
        for (id, prefix) in &self.ip_prefixes {
            entries.push(plain(
                DirectoryKind::Prefix,
                id.0,
                &prefix.prefix.to_string(),
            ));
        }
        entries.sort_by_cached_key(|entry| (entry.kind, naturalize(&entry.name), entry.id));
        entries
    }
}

fn plain(kind: DirectoryKind, id: u32, name: &str) -> DirectoryEntry {
    DirectoryEntry {
        kind,
        id,
        name: name.to_string(),
        device: None,
        site: None,
        terms: Vec::new(),
    }
}
