//! Scope: The helper „Tunnel-Interface“; not the tunnels on the devices (`device::ros::tunnel`)
//! nor a new GRE tunnel (`gre_tunnel`).
//!
//! Helper „Tunnel-Interface“: the terminations of generated tunnels at an interface a tunnel may
//! not end at (`lo`, a port, a bridge: `tunnel::fits`, finding `TunnelAtWrongInterface`) move
//! to an interface of their own, as „GRE-Tunnel“ makes one:
//! - a virtual interface per tunnel, `gre-<other device>` (`wg-` for WireGuard), else named
//!   after the tunnel where its other end is outside NetBox, `gre-` in front unless the name has
//!   it already; with the MTU „GRE-Tunnel“ or „WireGuard-Tunnel“ gives one
//!   ([`super::gre_tunnel::DEFAULT_MTU`], [`super::wireguard_tunnel::DEFAULT_MTU`]);
//! - the termination moved there, its role and `outside_ip` as they are: without, the tunnel
//!   runs from the device's endpoint or loopback at `lo`, as it would have (`tunnel::outside`);
//! - the addresses inside the tunnel, which BGP runs over: where the other end has its own
//!   interface with an address of a `/31` (`/127`), the other one of it; where the other end
//!   hangs at a wrong interface too, the next free `/31` (and `/127`) of the transfer pool, its
//!   first address here, the second for the other end once it is moved; none where the other end
//!   is outside NetBox, its addresses are unknown.
//!
//! Where the device has an interface of that name already that a tunnel may end at and none
//! does, the termination moves there instead, its addresses as they are (none: as above). The
//! interface the terminations leave keeps its addresses: `lo` its loopback and endpoint.
use super::{
    CreateAddress, CreateInterface, CreatePrefix, NetboxPlan, ObjectId, PlanInterface, PlanStep,
    UpdateInterface, UpdateTunnelTermination, gre_tunnel::DEFAULT_MTU, plan_device, plan_interface,
    routes::Routes,
};
use crate::{
    Error,
    device::ros::tunnel,
    netbox::rest::NetboxRest,
    topology::{
        DeviceId, InterfaceId, PrefixPool, Topology, TunnelData,
        access::{device::DeviceAccess, interface::InterfaceAccess},
    },
};
use async_graphql::InputObject;
use i18n::changelog::Plan;
use ipnet::IpNet;
use std::sync::Arc;

#[cfg(test)]
mod test;

/// The terminations at `interface` of `device` moved to their own interfaces.
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct TunnelInterfaceInput {
    /// the device the plan is for
    pub device: u32,
    /// the interface the terminations hang at by mistake
    pub interface: u32,
}

/// The addresses inside a tunnel the end moved gets.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Inner {
    /// the other addresses of the other end's `/31` and `/127`, with their prefix
    Partners(Vec<(IpNet, IpNet)>),
    /// a new `/31` (and `/127`): the other end hangs at a wrong interface too
    New,
    /// none: the other end is outside NetBox, or has no address to pair with
    Unknown,
}

pub async fn plan(
    topology: &Arc<Topology>,
    input: &TunnelInterfaceInput,
) -> Result<NetboxPlan, Error> {
    let device = topology
        .get_device_by_id(&DeviceId(input.device))
        .ok_or(Error::UnknownDevice(input.device))?;
    let at = topology
        .get_interface_by_id(InterfaceId(input.interface))
        .filter(|interface| {
            interface
                .device()
                .is_some_and(|owner| owner.id() == device.id())
        })
        .ok_or(Error::UnknownInterface(input.interface))?;
    let tunnels = misplaced_at(topology, &at);
    if tunnels.is_empty() {
        return Err(Error::NoMisplacedTunnel(input.interface));
    }
    let mut plan = NetboxPlan::new(
        &device,
        Plan::TunnelInterface {
            device: device.name().into(),
            interface: at.name().into(),
        },
    );
    let mut names = device
        .interfaces()
        .iter()
        .map(|interface| Box::<str>::from(interface.name()))
        .collect::<Vec<_>>();
    let mut routes = None;
    // free interfaces an earlier tunnel of the plan took
    let mut moved = Vec::new();
    for (id, tunnel) in tunnels {
        let name = interface_name(topology, &device, &at, tunnel);
        // one of that name a tunnel may end at and none does yet: the tunnel's own already
        let free = device
            .interfaces()
            .iter()
            .find(|interface| {
                interface.name() == &*name
                    && tunnel::fits(interface)
                    && !topology.tunnels().values().any(|other| {
                        other
                            .ends
                            .iter()
                            .any(|end| end.interface == Some(interface.id()))
                    })
            })
            .filter(|free| !moved.contains(&free.id()))
            .cloned();
        let interface = match &free {
            Some(free) => {
                moved.push(free.id());
                plan_interface(free)
            }
            None => {
                if names.contains(&name) {
                    return Err(Error::InterfaceTaken(
                        format!("{} {name}", device.name()).into(),
                    ));
                }
                names.push(name.clone());
                plan.steps.push(PlanStep::CreateInterface(CreateInterface {
                    device: plan_device(&device),
                    name: name.clone(),
                    kind: "virtual".into(),
                    vlan: None,
                    tags: Box::default(),
                    mac: None,
                }));
                let interface = PlanInterface {
                    id: plan.last_created(),
                    name,
                    device: plan_device(&device),
                };
                let mtu = match &*tunnel.encapsulation {
                    "gre" => Some(DEFAULT_MTU),
                    "wireguard" => Some(super::wireguard_tunnel::DEFAULT_MTU),
                    _ => None,
                };
                if let Some(mtu) = mtu {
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
                }
                interface
            }
        };
        plan.steps
            .push(PlanStep::UpdateTunnelTermination(UpdateTunnelTermination {
                tunnel: ObjectId::in_topology(topology, id),
                tunnel_name: tunnel.name.clone(),
                from: plan_interface(&at),
                to: interface.clone(),
            }));
        // one with addresses keeps them, as they are
        let addressed = free.as_ref().is_some_and(|free| !free.ips().is_empty());
        let inner = match addressed {
            true => Inner::Unknown,
            false => inner(topology, &at, tunnel),
        };
        match inner {
            Inner::Partners(partners) => {
                for (address, prefix) in partners {
                    plan.steps.push(PlanStep::CreateAddress(CreateAddress {
                        address: address.to_string().into(),
                        device: plan_device(&device),
                        interface: interface.name.clone(),
                        prefix: prefix.to_string().into(),
                        on: interface.id,
                    }));
                }
            }
            Inner::New => {
                new_transfer(
                    topology,
                    &mut plan,
                    &mut routes,
                    &device,
                    &interface,
                    tunnel,
                )
                .await?
            }
            Inner::Unknown => {}
        }
    }
    Ok(plan)
}

/// The generated tunnels with a termination at `at`, by id, where a tunnel may not end
/// (`tunnel::fits`): none at any other.
fn misplaced_at<'a>(topology: &'a Topology, at: &InterfaceAccess) -> Vec<(u32, &'a TunnelData)> {
    if tunnel::fits(at) {
        return Vec::new();
    }
    let mut tunnels = topology
        .tunnels()
        .iter()
        .filter(|(_, tunnel)| {
            tunnel::GENERATED.contains(&&*tunnel.encapsulation)
                && tunnel.ends.iter().any(|end| end.interface == Some(at.id()))
        })
        .map(|(id, tunnel)| (id.0, tunnel))
        .collect::<Vec<_>>();
    tunnels.sort_by_key(|(id, _)| *id);
    tunnels
}

/// The interfaces of `tunnel`'s other ends than `at`.
fn others(
    topology: &Arc<Topology>,
    at: &InterfaceAccess,
    tunnel: &TunnelData,
) -> Vec<InterfaceAccess> {
    tunnel
        .ends
        .iter()
        .filter_map(|end| end.interface)
        .filter(|interface| *interface != at.id())
        .filter_map(|interface| topology.get_interface_by_id(interface))
        .collect()
}

/// The name of `tunnel`'s own interface at `device`: after the other end's device, else after
/// the tunnel.
fn interface_name(
    topology: &Arc<Topology>,
    device: &DeviceAccess,
    at: &InterfaceAccess,
    tunnel: &TunnelData,
) -> Box<str> {
    let prefix = match &*tunnel.encapsulation {
        "wireguard" => "wg-",
        _ => "gre-",
    };
    let peer = others(topology, at, tunnel)
        .into_iter()
        .filter_map(|interface| interface.device())
        .find(|other| other.id() != device.id());
    if let Some(peer) = peer {
        return format!("{prefix}{}", peer.name()).into();
    }
    let mut name = String::new();
    for c in tunnel.name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_end_matches('-');
    if name.starts_with(prefix) {
        name.into()
    } else {
        format!("{prefix}{name}").into()
    }
}

/// The addresses inside `tunnel` its end at `at` gets.
fn inner(topology: &Arc<Topology>, at: &InterfaceAccess, tunnel: &TunnelData) -> Inner {
    let others = others(topology, at, tunnel);
    let [other] = others.as_slice() else {
        return Inner::Unknown;
    };
    if !tunnel::fits(other) {
        return match other.device() {
            Some(device) if device.has_routeros() => Inner::New,
            _ => Inner::Unknown,
        };
    }
    let partners = other
        .ips()
        .iter()
        .filter_map(|address| address.net())
        .filter(|net| net.prefix_len() + 1 == net.max_prefix_len())
        .filter_map(|net| {
            let partner = if net.addr() == net.network() {
                net.broadcast()
            } else {
                net.network()
            };
            if topology.ip_address_with_host(partner).is_some() {
                return None;
            }
            Some((IpNet::new(partner, net.prefix_len()).ok()?, net.trunc()))
        })
        .collect::<Vec<_>>();
    if partners.is_empty() {
        Inner::Unknown
    } else {
        Inner::Partners(partners)
    }
}

/// The next free `/31` of the transfer pool of both ends' sites (and `/127` where there is an
/// IPv6 one), its first address at `interface`.
async fn new_transfer(
    topology: &Arc<Topology>,
    plan: &mut NetboxPlan,
    routes: &mut Option<Routes>,
    device: &DeviceAccess,
    interface: &PlanInterface,
    tunnel: &TunnelData,
) -> Result<(), Error> {
    let rest = NetboxRest::reader()?;
    if routes.is_none() {
        let read = Routes::read(topology).await?;
        plan.checked_with = Some(read.router.clone());
        *routes = Some(read);
    }
    let routes = routes.as_ref().expect("read above");
    // the pools of both ends' sites, as „GRE-Tunnel“ and „WireGuard-Tunnel“ take them
    let ends = tunnel
        .ends
        .iter()
        .filter_map(|end| end.interface)
        .filter_map(|interface| topology.get_interface_by_id(interface))
        .filter_map(|interface| interface.device())
        .collect::<Vec<_>>();
    let sites = super::sites_of(std::iter::once(device).chain(ends.iter()));
    for v6 in [false, true] {
        if v6
            && topology
                .pool_prefixes_for(PrefixPool::Transfer, true, &sites)
                .is_empty()
        {
            continue;
        }
        let super::FreeNetwork { pool, net } =
            super::connection::next_free_in(topology, &rest, routes, plan, &sites, v6).await?;
        plan.steps.push(PlanStep::CreatePrefix(CreatePrefix {
            prefix: net.to_string().into(),
            pool: pool.to_string().into(),
            description: format!("Tunnel {}", tunnel.name).into(),
            site: None,
            vlan: None,
            dhcp_lease_time: None,
            holding: Box::default(),
        }));
        plan.steps.push(PlanStep::CreateAddress(CreateAddress {
            device: interface.device.clone(),
            address: IpNet::new(net.network(), net.prefix_len())
                .expect("the network's length")
                .to_string()
                .into(),
            interface: interface.name.clone(),
            prefix: net.to_string().into(),
            on: interface.id,
        }));
    }
    Ok(())
}
