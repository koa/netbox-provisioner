//! Scope: The helpers „GRE-Tunnel“ between two hubs and „Tunnel abräumen“; not the tunnel
//! on the devices (`device::ros::ipsec`) nor the endpoint alone (`tunnel_endpoint`).
//!
//! Helper „GRE-Tunnel“ (C22): a GRE tunnel between two RouterOS devices, the form offering
//! the hubs (`vpn_hub`), as NetBox models one
//! (`docs/netbox-modeling.md#rezept-gre-tunnel-mit-ipsec-zwischen-hubs`):
//! - at each device its endpoint at `lo`, from the pool tagged `tunnel-endpoint` where it has
//!   none (`tunnel_endpoint::add_to`): the address the tunnel runs from, in no BGP group;
//! - at each a virtual interface `gre-<other device>`, the tunnel's own, with the MTU asked
//!   (1380 without: GRE over IPv6 and ESP take about 120 bytes of 1500);
//! - the next free `/31` of the transfer pool with an address at each, and a `/127` where an
//!   IPv6 transfer pool is (without, the plan says so, `NetboxPlan.without_ipv6_transfer`: BGP
//!   then runs over IPv4 alone): the addresses BGP runs over;
//! - the tunnel, `gre`, `planned`, with the IPsec profile and the BGP groups asked, and a
//!   termination `peer` at each interface with its endpoint as `outside_ip`.
//!
//! „Tunnel abräumen“ takes a GRE or WireGuard tunnel (`wireguard_tunnel`) out again: the tunnel
//! with its terminations, its own interfaces (`gre-`/`wg-`, virtual, no VLAN's) with their
//! addresses, their prefixes where nothing else is in them (`disconnect::delete_prefixes`), and
//! the endpoint of a device no other tunnel ends at, but a hub's (another may run from it).
use super::{
    CreateAddress, CreateInterface, CreatePrefix, CreateTunnel, CreateTunnelTermination,
    DeleteAddress, DeleteInterface, DeleteTunnel, NetboxPlan, ObjectId, PlanId, PlanInterface,
    PlanStep, UpdateInterface, plan_device, plan_interface, routes::Routes,
};
use crate::{
    Error,
    netbox::rest::NetboxRest,
    topology::{
        DeviceId, InterfaceId, PrefixPool, Topology,
        access::{AccessTopology, device::DeviceAccess, interface::InterfaceAccess},
    },
};
use async_graphql::{InputObject, SimpleObject};
use i18n::changelog::Plan;
use ipnet::IpNet;
use serde_json::{Value, json};
use std::sync::Arc;

#[cfg(test)]
mod test;

/// The MTU of a tunnel interface without one asked: GRE over IPv6 (44 bytes) and ESP in
/// transport mode (up to about 60) inside 1500.
pub const DEFAULT_MTU: u16 = 1380;

/// A GRE tunnel between `device` and `peer`.
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct GreTunnelInput {
    /// the device the plan is for
    pub device: u32,
    pub peer: u32,
    /// NetBox's IPsec profile; none: GRE unencrypted
    pub ipsec_profile: Option<u32>,
    /// the BGP groups it carries (custom field `bgp_groups`)
    pub bgp_groups: Vec<String>,
    /// the L3 MTU of both interfaces, [`DEFAULT_MTU`] without
    pub mtu: Option<u16>,
}

/// The GRE or WireGuard tunnel ending at `interface` of `device` out of NetBox („Tunnel
/// abräumen“; `wireguard_tunnel` plans the same tunnels towards any device).
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct GreTunnelRemoveInput {
    /// the device the plan is for
    pub device: u32,
    /// the tunnel's interface at the device
    pub interface: u32,
}

/// What the form of „GRE-Tunnel“ offers at a device.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct GreTunnelOptions {
    /// the other hubs (`vpn_hub`) with RouterOS: GRE needs a fixed IPv6 at both ends, which
    /// only the hubs have (`docs/concepts/vpn.md#wireguard-oder-ipsec`)
    pub peers: Vec<crate::topology::findings::DeviceRef>,
    /// NetBox's IPsec profiles
    pub ipsec_profiles: Vec<IpsecProfileChoice>,
    /// the BGP groups: the choice set `bgp_groups` and those prefixes and tunnels have
    pub bgp_groups: Vec<String>,
    /// whether a prefix is tagged `tunnel-endpoint`: without, a device without an endpoint gets
    /// none
    pub endpoint_pool: bool,
    pub default_mtu: u16,
}

/// An IPsec profile of NetBox.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct IpsecProfileChoice {
    pub id: u32,
    pub name: String,
}

/// The name of the tunnel interface at a device towards `other`.
fn interface_name(other: &DeviceAccess) -> Box<str> {
    format!("gre-{}", other.name()).into()
}

pub async fn plan(topology: &Arc<Topology>, input: &GreTunnelInput) -> Result<NetboxPlan, Error> {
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
    if let Some(name) = tunnel_between(topology, &a, &b, "gre") {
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
    let mut plan = NetboxPlan::new(
        &a,
        Plan::GreTunnel {
            a: a.name().into(),
            b: b.name().into(),
        },
    );
    let mut routes = None;
    let mut endpoints = Vec::new();
    for end in [&a, &b] {
        endpoints.push(super::tunnel_endpoint::add_to(&mut plan, end, &mut routes).await?);
    }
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
    // the addresses BGP runs over: IPv4 always, IPv6 where there is a pool for it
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
            description: format!("GRE {} – {}", a.name(), b.name()).into(),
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
    let (profile_name, profile_json) = match input.ipsec_profile {
        Some(id) => {
            let (name, json) = read_ipsec_profile(&rest, id).await?;
            (Some(name), Some(json.to_string().into()))
        }
        None => (None, None),
    };
    let name: Box<str> = format!("{} – {}", a.name(), b.name()).into();
    plan.steps.push(PlanStep::CreateTunnel(CreateTunnel {
        name: name.clone(),
        encapsulation: "gre".into(),
        status: "planned".into(),
        ipsec_profile: profile_name,
        bgp_groups: input.bgp_groups.iter().map(|g| g.as_str().into()).collect(),
        tunnel_id: None,
        ipsec_profile_id: input.ipsec_profile,
        ipsec_profile_json: profile_json,
    }));
    let tunnel = plan.last_created();
    for (interface, (outside_ip_id, outside_ip)) in interfaces.into_iter().zip(endpoints) {
        plan.steps
            .push(PlanStep::CreateTunnelTermination(CreateTunnelTermination {
                tunnel,
                tunnel_name: name.clone(),
                interface,
                role: "peer".into(),
                outside_ip: Some(outside_ip),
                outside_ip_id: Some(outside_ip_id),
                endpoint: None,
            }));
    }
    Ok(plan)
}

/// The name of a tunnel of `encapsulation` NetBox has between `a` and `b`.
pub(super) fn tunnel_between(
    topology: &Arc<Topology>,
    a: &DeviceAccess,
    b: &DeviceAccess,
    encapsulation: &str,
) -> Option<Box<str>> {
    topology.tunnels().values().find_map(|tunnel| {
        let devices = tunnel
            .ends
            .iter()
            .filter_map(|end| end.interface)
            .filter_map(|interface| topology.get_interface_by_id(interface))
            .filter_map(|interface| interface.device().map(|device| device.id()))
            .collect::<Vec<_>>();
        (&*tunnel.encapsulation == encapsulation
            && devices.contains(&a.id())
            && devices.contains(&b.id()))
        .then(|| tunnel.name.clone())
    })
}

pub fn plan_remove(
    topology: &Arc<Topology>,
    input: &GreTunnelRemoveInput,
) -> Result<NetboxPlan, Error> {
    let device = topology
        .get_device_by_id(&DeviceId(input.device))
        .ok_or(Error::UnknownDevice(input.device))?;
    let (tunnel_id, tunnel) = topology
        .tunnels()
        .iter()
        .find(|(_, tunnel)| {
            REMOVABLE.contains(&&*tunnel.encapsulation)
                && tunnel
                    .ends
                    .iter()
                    .any(|end| end.interface == Some(InterfaceId(input.interface)))
        })
        .map(|(id, tunnel)| (*id, tunnel))
        .ok_or(Error::UnknownTunnel(input.interface))?;
    let ends = tunnel
        .ends
        .iter()
        .filter_map(|end| end.interface)
        .filter_map(|interface| topology.get_interface_by_id(interface))
        .collect::<Vec<_>>();
    if !ends
        .iter()
        .any(|end| end.device().is_some_and(|owner| owner.id() == device.id()))
    {
        return Err(Error::UnknownTunnel(input.interface));
    }
    let mut plan = NetboxPlan::new(
        &device,
        Plan::GreTunnelCleared {
            tunnel: tunnel.name.clone(),
        },
    );
    plan.steps.push(PlanStep::DeleteTunnel(DeleteTunnel {
        id: ObjectId::in_topology(topology, tunnel_id.0),
        name: tunnel.name.clone(),
        ends: ends.iter().map(plan_interface).collect(),
    }));
    // the tunnel's own interfaces only (`gre-<other>`, `wg-<other>`, virtual, no VLAN's): a
    // termination at `lo`, a port or a VLAN interface by mistake leaves that interface as it is
    let own = ends
        .iter()
        .filter(|end| is_tunnel_interface(end))
        .collect::<Vec<_>>();
    let freed = own
        .iter()
        .flat_map(|end| end.ips().into_vec())
        .collect::<Vec<_>>();
    for end in &own {
        for address in end.ips().iter() {
            let Some(net) = address.net() else { continue };
            plan.steps.push(PlanStep::DeleteAddress(DeleteAddress {
                id: address.plan_id(address.id().0),
                address: net.to_string().into(),
                interface: plan_interface(end),
            }));
        }
    }
    for end in &own {
        plan.steps.push(PlanStep::DeleteInterface(DeleteInterface {
            interface: plan_interface(end),
        }));
    }
    // an endpoint no other tunnel of its device runs from, but a hub's: its tunnels towards the
    // other hubs come and go, and „Tunnel-Endpunkt“ would offer it again at once
    for end in &ends {
        let Some(owner) = end.device() else { continue };
        if owner.vpn_hub().is_some() {
            continue;
        }
        let others = topology.tunnels().iter().any(|(id, other)| {
            *id != tunnel_id
                && other.ends.iter().any(|other_end| {
                    other_end
                        .interface
                        .and_then(|interface| topology.get_interface_by_id(interface))
                        .and_then(|interface| interface.device())
                        .is_some_and(|device| device.id() == owner.id())
                })
        });
        if others {
            continue;
        }
        if let Some(endpoint) = crate::device::ros::tunnel::endpoint(&owner)
            && let (Some(net), Some(lo)) = (endpoint.net(), endpoint.interface())
        {
            plan.steps.push(PlanStep::DeleteAddress(DeleteAddress {
                id: endpoint.plan_id(endpoint.id().0),
                address: net.to_string().into(),
                interface: plan_interface(&lo),
            }));
        }
    }
    // the networks of the freed addresses, as „Verbindung abräumen“ takes them: only where
    // nothing else is in them
    super::disconnect::delete_prefixes(&mut plan, freed.iter());
    Ok(plan)
}

/// The encapsulations „Tunnel abräumen“ takes out: the ones the helpers make.
const REMOVABLE: [&str; 2] = ["gre", "wireguard"];

/// Whether `interface` is a tunnel's own, so it goes with the tunnel: one a tunnel may end at
/// (`device::ros::tunnel::fits`), no VLAN's, named as the helpers name them.
fn is_tunnel_interface(interface: &InterfaceAccess) -> bool {
    crate::device::ros::tunnel::fits(interface)
        && interface.untagged_vlan().is_none()
        && interface.tagged_vlans().next().is_none()
        && (interface.name().starts_with("gre-") || interface.name().starts_with("wg-"))
}

/// The other ends the form offers at `device`: the other hubs with RouterOS, in NetBox' order.
fn peers(device: &DeviceAccess) -> Vec<crate::topology::findings::DeviceRef> {
    let mut peers = device
        .topology()
        .list_devices()
        .filter(|other| {
            other.has_routeros() && other.vpn_hub().is_some() && other.id() != device.id()
        })
        .map(|other| crate::topology::findings::device_ref(&other))
        .collect::<Vec<_>>();
    peers.sort_by_key(|peer| crate::topology::natural::naturalize(&peer.name));
    peers
}

/// What the form offers at `device`: the profiles read from NetBox.
pub async fn options(device: &DeviceAccess) -> Result<GreTunnelOptions, Error> {
    let topology = device.topology();
    let peers = peers(device);
    let rest = NetboxRest::reader()?;
    let profiles = rest.find("vpn/ipsec-profiles/", &[("limit", "0")]).await?;
    let ipsec_profiles = profiles["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|profile| {
            Some(IpsecProfileChoice {
                id: profile["id"].as_u64()? as u32,
                name: profile["name"].as_str()?.into(),
            })
        })
        .collect();
    Ok(GreTunnelOptions {
        peers,
        ipsec_profiles,
        bgp_groups: bgp_group_choices(&rest, topology).await?,
        endpoint_pool: !topology
            .pool_prefixes(PrefixPool::TunnelEndpoint, true)
            .is_empty(),
        default_mtu: DEFAULT_MTU,
    })
}

/// The BGP groups a tunnel's form offers: the choice set of the custom field `bgp_groups`, and
/// those prefixes and tunnels have (a choice taken out of the set).
pub(super) async fn bgp_group_choices(
    rest: &NetboxRest,
    topology: &Arc<Topology>,
) -> Result<Vec<String>, Error> {
    let choices = rest
        .find(
            "extras/custom-field-choice-sets/",
            &[("name", "bgp_groups")],
        )
        .await?;
    let mut bgp_groups = choices["results"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|set| set["extra_choices"].as_array().cloned().unwrap_or_default())
        .filter_map(|choice| choice[0].as_str().map(String::from))
        .collect::<Vec<_>>();
    bgp_groups.extend(
        topology
            .bgp_prefixes()
            .into_iter()
            .flat_map(|prefix| prefix.groups.into_iter())
            .chain(
                topology
                    .tunnels()
                    .values()
                    .flat_map(|tunnel| tunnel.bgp_groups.iter().cloned()),
            )
            .map(String::from),
    );
    bgp_groups.sort();
    bgp_groups.dedup();
    Ok(bgp_groups)
}

/// The name of NetBox's IPsec profile `id` and the profile as the topology's query has it
/// (`fetch_topology::IpsecProfile`), read over REST: the preview needs it whole.
pub async fn read_ipsec_profile(rest: &NetboxRest, id: u32) -> Result<(Box<str>, Value), Error> {
    // a choice is `{ value, label }` over REST, a plain value in GraphQL
    fn value(field: &Value) -> Value {
        field.get("value").cloned().unwrap_or_else(|| field.clone())
    }
    let profile = rest.get(&format!("vpn/ipsec-profiles/{id}/")).await?;
    let ike = rest
        .get(&format!(
            "vpn/ike-policies/{}/",
            profile["ike_policy"]["id"].as_u64().unwrap_or_default()
        ))
        .await?;
    let ipsec = rest
        .get(&format!(
            "vpn/ipsec-policies/{}/",
            profile["ipsec_policy"]["id"].as_u64().unwrap_or_default()
        ))
        .await?;
    let mut ike_proposals = Vec::new();
    for proposal in ike["proposals"].as_array().into_iter().flatten() {
        let full = rest
            .get(&format!(
                "vpn/ike-proposals/{}/",
                proposal["id"].as_u64().unwrap_or_default()
            ))
            .await?;
        ike_proposals.push(json!({
            "authentication_method": value(&full["authentication_method"]),
            "encryption_algorithm": value(&full["encryption_algorithm"]),
            "authentication_algorithm": value(&full["authentication_algorithm"]),
            "group": value(&full["group"]),
            "sa_lifetime": full["sa_lifetime"],
        }));
    }
    let mut esp_proposals = Vec::new();
    for proposal in ipsec["proposals"].as_array().into_iter().flatten() {
        let full = rest
            .get(&format!(
                "vpn/ipsec-proposals/{}/",
                proposal["id"].as_u64().unwrap_or_default()
            ))
            .await?;
        esp_proposals.push(json!({
            "encryption_algorithm": value(&full["encryption_algorithm"]),
            "authentication_algorithm": value(&full["authentication_algorithm"]),
            "sa_lifetime_seconds": full["sa_lifetime_seconds"],
        }));
    }
    // an empty choice is "" over REST, none in GraphQL
    let none_if_empty = |field: Value| match field.as_str() {
        Some("") => Value::Null,
        _ => field,
    };
    for proposal in ike_proposals.iter_mut().chain(esp_proposals.iter_mut()) {
        for key in ["authentication_algorithm", "encryption_algorithm"] {
            proposal[key] = none_if_empty(proposal[key].take());
        }
    }
    let name: Box<str> = profile["name"].as_str().unwrap_or_default().into();
    Ok((
        name.clone(),
        json!({
            "id": id.to_string(),
            "name": name,
            "mode": value(&profile["mode"]),
            "ike_policy": {
                "version": value(&ike["version"]),
                "mode": none_if_empty(value(&ike["mode"])),
                "proposals": ike_proposals,
            },
            "ipsec_policy": {
                "pfs_group": value(&ipsec["pfs_group"]),
                "proposals": esp_proposals,
            },
        }),
    ))
}
