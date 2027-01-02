//! Scope: The helper „WireGuard-Tunnel“ between two RouterOS devices; not the tunnel on the
//! devices (`device::ros::wireguard`) nor taking one out.
//!
//! Helper „WireGuard-Tunnel“: a WireGuard tunnel between the device and another RouterOS
//! device, as NetBox models one (`docs/netbox-modeling.md#vpn-tunnel`, `docs/vpn.md`):
//! - at each a virtual interface `wg-<other device>`, the tunnel's own, with the MTU asked
//!   (1420 without, WireGuard's own);
//! - the next free `/31` of the transfer pool with an address at each, and a `/127` where an
//!   IPv6 transfer pool is (without, the plan says so: BGP then runs over IPv4 alone);
//! - the tunnel, `wireguard`, `active` (the preview shows the config, the rollout brings it),
//!   with the UDP port as its `tunnel_id` (the lowest from [`FIRST_PORT`] neither device uses
//!   for another WireGuard tunnel, or the one asked) and the BGP groups asked;
//! - a termination at each interface. Who waits for the other follows `vpn_hub` as the generator
//!   has it (`wireguard::connects_out`): the stronger hub; between equals the one asked, the other
//!   end then `spoke`. The waiting end must be reachable: at the name asked (custom field
//!   `endpoint`, a DDNS name), else at its tunnel endpoint (`tunnel_endpoint::add_to`, from the
//!   pool `tunnel-endpoint` where it has none yet) as `outside_ip`, else at the global IPv6 at its
//!   `lo`; without any of them nothing is planned (`WIREGUARD_UNREACHABLE`). The end connecting
//!   out needs none of them: it may sit behind NAT. But an IPv6 address of the waiting end needs
//!   an IPv6 tunnel endpoint at the connecting one, the sign it has IPv6 outside; without, a name
//!   is asked (`WIREGUARD_NEEDS_NAME`): chateau-11, IPv4 only over LTE, got the other's IPv6.
use super::{
    CreateAddress, CreateInterface, CreatePrefix, CreateTunnel, CreateTunnelTermination,
    NetboxPlan, PlanInterface, PlanStep, UpdateInterface, gre_tunnel, plan_device, routes::Routes,
};
use crate::{
    Error,
    device::ros::{tunnel, wireguard::connects_out},
    netbox::rest::NetboxRest,
    topology::{DeviceId, PrefixPool, Topology, access::device::DeviceAccess},
};
use async_graphql::{InputObject, SimpleObject};
use i18n::changelog::Plan;
use ipnet::IpNet;
use std::{collections::BTreeSet, sync::Arc};

#[cfg(test)]
mod test;

/// The MTU of a tunnel interface without one asked: WireGuard's own (over IPv6 and IPv4 alike).
pub const DEFAULT_MTU: u16 = 1420;
/// Where the ports of WireGuard tunnels start, WireGuard's own.
pub const FIRST_PORT: u32 = 51820;

/// A WireGuard tunnel between `device` and `peer`.
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct WireguardTunnelInput {
    /// the device the plan is for
    pub device: u32,
    pub peer: u32,
    /// the BGP groups it carries (custom field `bgp_groups`)
    pub bgp_groups: Vec<String>,
    /// the L3 MTU of both interfaces, [`DEFAULT_MTU`] without
    pub mtu: Option<u16>,
    /// the UDP port (`tunnel_id`), the next free one without
    pub port: Option<u32>,
    /// the name the waiting end is reached at (custom field `endpoint`, a DDNS name); without,
    /// its tunnel endpoint or the global IPv6 at its `lo`
    pub endpoint: Option<String>,
    /// between two equal hubs (`vpn_hub`): whether `device` waits for `peer` (else the other
    /// way round); otherwise the stronger hub waits
    #[graphql(default)]
    pub device_waits: bool,
}

/// What the form of „WireGuard-Tunnel“ offers at a device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WireguardTunnelOptions {
    /// the device's own `vpn_hub`
    pub hub: Option<u32>,
    /// whether the device is reachable without a name: a tunnel endpoint, the pool for one, or
    /// a global IPv6 at its `lo`
    pub reachable: bool,
    /// the other RouterOS devices
    pub peers: Vec<WireguardPeer>,
    /// the BGP groups: the choice set `bgp_groups` and those prefixes and tunnels have
    pub bgp_groups: Vec<String>,
    pub default_mtu: u16,
}

/// A device the form offers as the other end.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WireguardPeer {
    pub device: crate::topology::findings::DeviceRef,
    /// its `vpn_hub`
    pub hub: Option<u32>,
    /// as [`WireguardTunnelOptions::reachable`]
    pub reachable: bool,
    /// the next port neither end uses (`tunnel_id` of their WireGuard tunnels)
    pub free_port: u32,
}

/// The name of the tunnel interface at a device towards `other`.
fn interface_name(other: &DeviceAccess) -> Box<str> {
    format!("wg-{}", other.name()).into()
}

/// The ports (`tunnel_id`) of the WireGuard tunnels ending at `device`.
fn ports_of(device: &DeviceAccess) -> BTreeSet<u32> {
    let topology = device.topology();
    topology
        .tunnels()
        .values()
        .filter(|tunnel| &*tunnel.encapsulation == "wireguard")
        .filter(|tunnel| {
            tunnel.ends.iter().any(|end| {
                end.interface
                    .and_then(|interface| topology.get_interface_by_id(interface))
                    .and_then(|interface| interface.device())
                    .is_some_and(|owner| owner.id() == device.id())
            })
        })
        .filter_map(|tunnel| tunnel.tunnel_id)
        .collect()
}

/// The lowest port from [`FIRST_PORT`] neither `a` nor `b` uses.
fn free_port(a: &DeviceAccess, b: &DeviceAccess) -> u32 {
    let taken = ports_of(a)
        .union(&ports_of(b))
        .copied()
        .collect::<BTreeSet<_>>();
    (FIRST_PORT..)
        .find(|port| !taken.contains(port))
        .expect("a free port")
}

/// Whether `device` can be reached without a name: its endpoint, the pool for one at its site,
/// or the global IPv6 at its `lo`.
fn reachable(device: &DeviceAccess) -> bool {
    tunnel::endpoint(device).is_some()
        || !device
            .topology()
            .pool_prefixes_for(PrefixPool::TunnelEndpoint, true, &super::sites_of([device]))
            .is_empty()
        || device.loopback_ipv6().is_some()
}

/// Whether `device` waits for `peer` (the other connects out): the stronger hub, between equals
/// as asked.
pub fn waits(device: &DeviceAccess, peer: &DeviceAccess, device_waits: bool) -> bool {
    let (own, other) = (device.vpn_hub(), peer.vpn_hub());
    if own == other {
        device_waits
    } else {
        !connects_out(own, "peer", Some(other))
    }
}

pub async fn plan(
    topology: &Arc<Topology>,
    input: &WireguardTunnelInput,
) -> Result<NetboxPlan, Error> {
    let device = |id| {
        topology
            .get_device_by_id(&DeviceId(id))
            .ok_or(Error::UnknownDevice(id))
    };
    let (a, b) = (device(input.device)?, device(input.peer)?);
    if a.id() == b.id() {
        return Err(Error::SameDevice(a.name().into()));
    }
    for end in [&a, &b] {
        if !end.has_routeros() {
            return Err(Error::NoRouterOs(end.name().into()));
        }
    }
    if let Some(name) = gre_tunnel::tunnel_between(topology, &a, &b, "wireguard") {
        return Err(Error::TunnelExists(name));
    }
    for (end, other) in [(&a, &b), (&b, &a)] {
        let name = interface_name(other);
        if end.interfaces().iter().any(|i| i.name() == &*name) {
            return Err(Error::InterfaceTaken(
                format!("{} {name}", end.name()).into(),
            ));
        }
    }
    let port = match input.port {
        Some(port) => {
            for end in [&a, &b] {
                if ports_of(end).contains(&port) {
                    return Err(Error::WireguardPortTaken(port, end.name().into()));
                }
            }
            port
        }
        None => free_port(&a, &b),
    };
    let a_waits = waits(&a, &b, input.device_waits);
    let (waiting, connecting) = if a_waits { (&a, &b) } else { (&b, &a) };
    let endpoint = input
        .endpoint
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(Box::<str>::from);
    if endpoint.is_none() && !reachable(waiting) {
        return Err(Error::WireguardUnreachable(waiting.name().into()));
    }
    let v6_endpoint = |device: &DeviceAccess| {
        matches!(
            tunnel::endpoint(device).and_then(|address| address.addr()),
            Some(std::net::IpAddr::V6(_))
        )
    };
    let waiting_at_v4 = matches!(
        tunnel::endpoint(waiting).and_then(|address| address.addr()),
        Some(std::net::IpAddr::V4(_))
    );
    if endpoint.is_none() && !waiting_at_v4 && !v6_endpoint(connecting) {
        return Err(Error::WireguardNeedsName {
            waiting: waiting.name().into(),
            connecting: connecting.name().into(),
        });
    }
    let mut plan = NetboxPlan::new(
        &a,
        Plan::WireguardTunnel {
            a: a.name().into(),
            b: b.name().into(),
        },
    );
    let mut routes = None;
    // where the waiting end is reached: the name, else its endpoint (a new one from the pool),
    // else (no step) the global IPv6 at its `lo`
    let outside = if endpoint.is_some() {
        None
    } else if tunnel::endpoint(waiting).is_some()
        || !topology
            .pool_prefixes_for(
                PrefixPool::TunnelEndpoint,
                true,
                &super::sites_of([waiting]),
            )
            .is_empty()
    {
        Some(super::tunnel_endpoint::add_to(&mut plan, waiting, &mut routes).await?)
    } else {
        None
    };
    let mtu = input.mtu.unwrap_or(DEFAULT_MTU);
    let mut interfaces = Vec::new();
    for (end, other) in [(&a, &b), (&b, &a)] {
        let name = interface_name(other);
        plan.steps.push(PlanStep::CreateInterface(CreateInterface {
            device: plan_device(end),
            name: name.clone(),
            kind: "virtual".into(),
            vlan: None,
            tags: Box::default(),
            mac: None,
        }));
        let interface = PlanInterface {
            id: plan.last_created(),
            name,
            device: plan_device(end),
        };
        plan.steps.push(PlanStep::UpdateInterface(UpdateInterface {
            interface: interface.clone(),
            label: None,
            label_before: None,
            mtu: Some(mtu),
            mtu_before: None,
            tags_added: Box::default(),
            tags_removed: Vec::new(),
            poe: None,
            poe_before: None,
            poe_removed: false,
        }));
        interfaces.push(interface);
    }
    // the addresses in the tunnel, which BGP runs over: IPv4 always, IPv6 where there is a pool
    let rest = NetboxRest::reader()?;
    if routes.is_none() {
        let read = Routes::read(topology).await?;
        plan.checked_with = Some(read.router.clone());
        routes = Some(read);
    }
    let routes = routes.expect("read above");
    let sites = super::sites_of([&a, &b]);
    for v6 in [false, true] {
        if v6
            && topology
                .pool_prefixes_for(PrefixPool::Transfer, true, &sites)
                .is_empty()
        {
            plan.without_ipv6_transfer = true;
            continue;
        }
        let super::FreeNetwork { pool, net } =
            super::connection::next_free_in(topology, &rest, &routes, &mut plan, &sites, v6)
                .await?;
        plan.steps.push(PlanStep::CreatePrefix(CreatePrefix {
            prefix: net.to_string().into(),
            pool: pool.to_string().into(),
            description: format!("WireGuard {} – {}", a.name(), b.name()).into(),
            site: None,
            vlan: None,
            dhcp_lease_time: None,
            holding: Box::default(),
        }));
        for (interface, address) in interfaces.iter().zip([net.network(), net.broadcast()]) {
            plan.steps.push(PlanStep::CreateAddress(CreateAddress {
                device: interface.device.clone(),
                address: IpNet::new(address, net.prefix_len())
                    .expect("the network's length")
                    .to_string()
                    .into(),
                interface: interface.name.clone(),
                prefix: net.to_string().into(),
                on: interface.id,
            }));
        }
    }
    let name: Box<str> = format!("WireGuard {} – {}", a.name(), b.name()).into();
    plan.steps.push(PlanStep::CreateTunnel(CreateTunnel {
        name: name.clone(),
        encapsulation: "wireguard".into(),
        status: "active".into(),
        ipsec_profile: None,
        bgp_groups: input.bgp_groups.iter().map(|g| g.as_str().into()).collect(),
        tunnel_id: Some(port),
        ipsec_profile_id: None,
        ipsec_profile_json: None,
    }));
    let tunnel_id = plan.last_created();
    // between equal hubs the one connecting out is `spoke`, else both `peer`: `vpn_hub` decides
    let equal = a.vpn_hub() == b.vpn_hub();
    for (end, interface) in [&a, &b].into_iter().zip(interfaces) {
        let is_waiting = end.id() == waiting.id();
        let role = if equal && end.id() == connecting.id() {
            "spoke"
        } else {
            "peer"
        };
        let (outside_ip_id, outside_ip) = match (&outside, is_waiting) {
            (Some((id, address)), true) => (Some(*id), Some(address.clone())),
            _ => (None, None),
        };
        plan.steps
            .push(PlanStep::CreateTunnelTermination(CreateTunnelTermination {
                tunnel: tunnel_id,
                tunnel_name: name.clone(),
                interface,
                role: role.into(),
                outside_ip,
                outside_ip_id,
                endpoint: endpoint.clone().filter(|_| is_waiting),
            }));
    }
    Ok(plan)
}

/// What the form offers at `device`: every other RouterOS device, in NetBox' order, the groups
/// read from NetBox.
pub async fn options(device: &DeviceAccess) -> Result<WireguardTunnelOptions, Error> {
    let topology = device.topology();
    let mut peers = topology
        .list_devices()
        .filter(|other| other.has_routeros() && other.id() != device.id())
        .map(|other| WireguardPeer {
            device: crate::topology::findings::device_ref(&other),
            hub: other.vpn_hub(),
            reachable: reachable(&other),
            free_port: free_port(device, &other),
        })
        .collect::<Vec<_>>();
    peers.sort_by_key(|peer| crate::topology::natural::naturalize(&peer.device.name));
    let rest = NetboxRest::reader()?;
    Ok(WireguardTunnelOptions {
        hub: device.vpn_hub(),
        reachable: reachable(device),
        peers,
        bgp_groups: gre_tunnel::bgp_group_choices(&rest, topology).await?,
        default_mtu: DEFAULT_MTU,
    })
}
