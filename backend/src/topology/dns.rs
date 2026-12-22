//! Scope: Which routers answer DNS as a backup in a device's OSPF network, and what a device's
//! clients are told; not setting it up (`device::ros::services`).
//!
//! A router with internet access (an interface tagged `internet`) answers DNS for the routers
//! and the clients around it, as a backup should the DNS servers of the config context
//! (`dns_servers`) fail: its own DNS comes from its uplink and works without anything inside.
//! Every router and DHCP server of the same OSPF network (one local network, a VPN joins none)
//! gets the addresses of all of them behind the context's servers.
use crate::topology::{
    DeviceId, access::device::DeviceAccess, management::ospf_networks, natural::naturalize,
};
use ipnet::IpNet;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::IpAddr,
};

#[cfg(test)]
pub(crate) mod test;

impl DeviceAccess {
    /// Whether the device is a router with internet access: RouterOS with an interface tagged
    /// `internet` (`nat` needs it), the ones the perimeter firewall guards.
    pub fn has_internet(&self) -> bool {
        self.has_routeros()
            && self
                .interfaces()
                .iter()
                .any(|interface| interface.is_internet())
    }

    /// The loopbacks of the routers with internet access in the device's OSPF network, itself
    /// among them where it is one: by name, the IPv4 one of each first, then its IPv6 one.
    pub fn internet_resolvers(&self) -> Box<[IpAddr]> {
        let mut routers = ospf_network_of(self)
            .into_iter()
            .filter(DeviceAccess::has_internet)
            .collect::<Vec<_>>();
        routers.sort_by_cached_key(|router| naturalize(router.name()));
        routers
            .iter()
            .flat_map(|router| {
                router
                    .loopback_ip()
                    .and_then(|ip| ip.addr())
                    .into_iter()
                    .chain(router.loopback_ipv6().map(IpAddr::V6))
            })
            .collect()
    }

    /// What the device's clients (its DHCP servers, router advertisements, the guest firewall)
    /// get as DNS servers: those of the config context in their order, then the routers with
    /// internet access of the OSPF network as the backup.
    pub fn client_dns_servers(&self) -> Box<[IpAddr]> {
        let mut seen = HashSet::new();
        self.dns_servers()
            .iter()
            .copied()
            .chain(self.internet_resolvers())
            .filter(|ip| seen.insert(*ip))
            .collect()
    }
}

/// The RouterOS devices of the device's OSPF network: those reached through routers sharing an
/// IPv4 network of an `ospf` interface, the device itself included. Tunnels (VPN) join none.
fn ospf_network_of(device: &DeviceAccess) -> Vec<DeviceAccess> {
    let mut routers = device
        .topology()
        .list_devices()
        .filter(DeviceAccess::has_routeros)
        .collect::<Vec<_>>();
    if !routers.iter().any(|router| router.id() == device.id()) {
        routers.push(device.clone());
    }
    let networks = routers
        .iter()
        .map(|router| (router.id(), ospf_networks(router)))
        .collect::<HashMap<DeviceId, BTreeSet<IpNet>>>();
    let mut found = HashSet::from([device.id()]);
    let mut todo = vec![device.id()];
    while let Some(near) = todo.pop() {
        for far in &routers {
            if !found.contains(&far.id()) && !networks[&near].is_disjoint(&networks[&far.id()]) {
                found.insert(far.id());
                todo.push(far.id());
            }
        }
    }
    routers
        .into_iter()
        .filter(|router| found.contains(&router.id()))
        .collect()
}
