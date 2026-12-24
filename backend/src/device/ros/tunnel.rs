//! Scope: What WireGuard (`wireguard`) and GRE (`ipsec`) tunnels from NetBox share: which
//! interface a termination may name, and the address an end runs from; not the tunnels
//! themselves.
//!
//! A termination names the tunnel's own interface, of type `virtual` in NetBox: not `lo`, not a
//! physical port, not a bridge nor one of its ports. At any other the provisioner would turn that
//! interface into the tunnel (`lo` into a GRE6 interface named `lo`, its addresses the
//! tunnel's), so such a device generates nothing ([`SetupError::TunnelAtWrongInterface`]) and
//! the tunnels leave such an end out.
//!
//! Where an end runs from is its termination's `outside_ip`, else its device's endpoint at
//! `lo` (an address in a prefix tagged `tunnel-endpoint`, [`endpoint`]), else the one global
//! IPv6 at `lo` (`DeviceAccess::loopback_ipv6`): the hubs' fixed loopback in the delegated
//! prefix, which is what `outside_ip` names there anyway. An endpoint address lies in no BGP
//! group, so the other end never learns the way to it through the tunnel itself (finding
//! `TunnelEndpointCarried`).
use super::SetupError;
use crate::topology::{
    InterfaceId, PrefixPool, Topology, TunnelEnd,
    access::{
        AccessTopology, device::DeviceAccess, interface::InterfaceAccess,
        ip_addresses::IpAddressAccess,
    },
};
use std::{collections::HashSet, net::IpAddr, sync::Arc};

#[cfg(test)]
mod test;

/// The encapsulations the provisioner generates.
pub const GENERATED: [&str; 2] = ["wireguard", "gre"];

/// Whether a termination may name `interface`: neither `lo` nor a physical port, a bridge or
/// a bridge's port.
pub fn fits(interface: &InterfaceAccess) -> bool {
    interface.name() != "lo"
        && interface.external_port().is_none()
        && !interface.is_bridge()
        && interface.bridge().is_none()
}

/// Where `end` runs from: its `outside_ip`, else the one global IPv6 at its device's `lo`.
pub fn outside(topology: &Arc<Topology>, end: &TunnelEnd) -> Option<IpAddr> {
    explicit(topology, end).or_else(|| loopback(topology, end).map(IpAddr::V6))
}

/// `end`'s `outside_ip` alone.
pub fn explicit(topology: &Arc<Topology>, end: &TunnelEnd) -> Option<IpAddr> {
    end.outside_ip
        .and_then(|address| topology.ip_address(address))
        .map(|address| address.ip.addr())
}

/// The endpoint of `end`'s device ([`endpoint`]), else the one global IPv6 at its `lo`.
pub fn loopback(topology: &Arc<Topology>, end: &TunnelEnd) -> Option<std::net::Ipv6Addr> {
    let device = end
        .interface
        .and_then(|interface| topology.get_interface_by_id(interface))
        .and_then(|interface| interface.device())?;
    match endpoint(&device).and_then(|address| address.addr()) {
        Some(IpAddr::V6(address)) => Some(address),
        _ => device.loopback_ipv6(),
    }
}

/// The address at `device`'s `lo` in a prefix tagged `tunnel-endpoint`, if it has exactly one.
pub fn endpoint(device: &DeviceAccess) -> Option<IpAddressAccess> {
    let topology = device.topology();
    let pools = topology
        .pool_prefixes(PrefixPool::TunnelEndpoint, true)
        .into_iter()
        .map(|prefix| prefix.net)
        .collect::<Vec<_>>();
    let mut found = device
        .interfaces()
        .iter()
        .filter(|interface| interface.name() == "lo")
        .flat_map(|interface| interface.ips())
        .filter(|address| {
            address
                .addr()
                .is_some_and(|ip| pools.iter().any(|pool| pool.contains(&ip)))
        })
        .collect::<Vec<_>>();
    match found.len() {
        1 => found.pop(),
        _ => None,
    }
}

/// Whether „Tunnel-Endpunkt“ would give `device` an endpoint: it has none, and its site has
/// a pool to take one from (`Topology::pool_prefixes_for`, as the helper takes it).
pub fn endpoint_wanted(device: &DeviceAccess) -> bool {
    let sites = device
        .site()
        .map(|site| site.id())
        .into_iter()
        .collect::<Vec<_>>();
    device.has_routeros()
        && endpoint(device).is_none()
        && !device
            .topology()
            .pool_prefixes_for(PrefixPool::TunnelEndpoint, true, &sites)
            .is_empty()
}

/// The interfaces of `device` a tunnel the provisioner generates ends at, by whether that
/// tunnel is `planned`: the tunnels set an active one up themselves (its MTU too), a planned
/// one's interface waits, left out, until its tunnel is active.
pub fn ends_of_generated(device: &DeviceAccess) -> (HashSet<InterfaceId>, HashSet<InterfaceId>) {
    let topology = device.topology();
    let mut active = HashSet::new();
    let mut planned = HashSet::new();
    for tunnel in topology
        .tunnels()
        .values()
        .filter(|tunnel| GENERATED.contains(&&*tunnel.encapsulation))
    {
        for interface in tunnel
            .ends
            .iter()
            .filter_map(|end| end.interface)
            .filter_map(|interface| topology.get_interface_by_id(interface))
            .filter(|interface| {
                interface
                    .device()
                    .is_some_and(|owner| owner.id() == device.id())
                    && fits(interface)
            })
        {
            if &*tunnel.status == "planned" {
                planned.insert(interface.id());
            } else {
                active.insert(interface.id());
            }
        }
    }
    (active, planned)
}

/// The first termination of a generated tunnel (not `planned`) at `device` naming an
/// interface that doesn't fit.
pub fn misplaced(device: &DeviceAccess) -> Option<SetupError> {
    let topology = device.topology();
    let mut tunnels = topology
        .tunnels()
        .iter()
        .filter(|(_, tunnel)| {
            GENERATED.contains(&&*tunnel.encapsulation) && &*tunnel.status != "planned"
        })
        .collect::<Vec<_>>();
    tunnels.sort_by_key(|(id, _)| **id);
    tunnels
        .into_iter()
        .flat_map(|(_, tunnel)| tunnel.ends.iter().map(move |end| (tunnel, end)))
        .filter_map(|(tunnel, end)| Some((tunnel, topology.get_interface_by_id(end.interface?)?)))
        .filter(|(_, interface)| {
            interface
                .device()
                .is_some_and(|owner| owner.id() == device.id())
        })
        .find(|(_, interface)| !fits(interface))
        .map(|(tunnel, interface)| SetupError::TunnelAtWrongInterface {
            tunnel: tunnel.name.clone(),
            interface: interface.name().into(),
        })
}
