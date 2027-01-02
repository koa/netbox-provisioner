//! Scope: The helper „Loopback“; nothing else.
//!
//! Helper „Loopback“: the device gets `lo` (virtual) with the next free address of each
//! loopback pool (`/32`, `/128`), and those become its primary IPs, its router ID and
//! management address (`docs/netbox-modeling.md`). What it has already stays: an `lo`, an
//! address of a version on it, a primary IP that is that address.
//!
//! A free address in NetBox may still be in use by a device NetBox doesn't know of: an address
//! the network routes (`routes::Routes`) is skipped and shown in the plan
//! (`NetboxPlan.undocumented`), so it can be documented.
use super::{
    CreateAddress, CreateInterface, NetboxPlan, PlanId, PlanStep, SetPrimaryIp, plan_device,
    routes::Routes,
};
use crate::topology::PrefixRef;
use crate::{
    Error,
    netbox::rest::NetboxRest,
    topology::{
        PrefixPool,
        access::{AccessTopology, device::DeviceAccess},
        findings::IpVersion,
    },
};
use i18n::changelog::Plan;
use ipnet::IpNet;
use std::net::IpAddr;

pub async fn plan(device: &DeviceAccess) -> Result<NetboxPlan, Error> {
    let mut plan = NetboxPlan::new(
        device,
        Plan::Loopback {
            device: device.name().into(),
        },
    );
    let mut routes = None;
    add_to(&mut plan, device, &mut routes).await?;
    Ok(plan)
}

/// Adds what `device` lacks of its loopback to `plan`, which may have addresses for other
/// devices already (they aren't handed out twice). `routes` is read once an address is needed.
pub(crate) async fn add_to(
    plan: &mut NetboxPlan,
    device: &DeviceAccess,
    routes: &mut Option<Routes>,
) -> Result<(), Error> {
    let lo = device
        .interfaces()
        .iter()
        .find(|i| i.name() == "lo")
        .cloned();
    let on = match &lo {
        Some(lo) => lo.plan_id(lo.id().0),
        None => {
            plan.steps.push(PlanStep::CreateInterface(CreateInterface {
                device: plan_device(device),
                name: "lo".into(),
                kind: "virtual".into(),
                vlan: None,
                tags: Box::default(),
                mac: None,
            }));
            plan.last_created()
        }
    };
    // read once an address is needed: a plan that only sets what exists asks no router
    let mut rest = None;
    for v6 in [false, true] {
        let version = if v6 { IpVersion::V6 } else { IpVersion::V4 };
        // a tunnel's endpoint at `lo` is no loopback (`tunnel_endpoint`)
        let endpoints = device
            .topology()
            .pool_prefixes(PrefixPool::TunnelEndpoint, true);
        let existing = lo.iter().flat_map(|lo| lo.ips()).find(|ip| {
            ip.net().is_some_and(|net| {
                matches!(net, IpNet::V6(_)) == v6
                    && !endpoints.iter().any(|pool| pool.net.contains(&net.addr()))
            })
        });
        let (address_id, address) = match &existing {
            Some(ip) => (
                ip.plan_id(ip.id().0),
                ip.net().map(|net| net.to_string()).unwrap_or_default(),
            ),
            None => {
                if routes.is_none() {
                    let read = Routes::read(device.topology()).await?;
                    plan.checked_with = Some(read.router.clone());
                    *routes = Some(read);
                }
                let routes = routes.as_ref().expect("read above");
                if rest.is_none() {
                    rest = Some(NetboxRest::reader()?);
                }
                let rest = rest.as_ref().expect("read above");
                let FreeAddress { prefix, host } =
                    next_free(device, rest, routes, plan, PrefixPool::Loopback, v6).await?;
                let address = IpNet::new(host, if v6 { 128 } else { 32 })
                    .map_err(|error| Error::Preview(error.to_string().into()))?
                    .to_string();
                plan.steps.push(PlanStep::CreateAddress(CreateAddress {
                    address: address.clone().into(),
                    device: plan_device(device),
                    interface: "lo".into(),
                    prefix: prefix.to_string().into(),
                    on,
                }));
                (plan.last_created(), address)
            }
        };
        let primary = if v6 {
            device.primary_ip_v6()
        } else {
            device.primary_ip_v4()
        };
        let before_id = primary.as_ref().map(|ip| ip.plan_id(ip.id().0));
        if Some(address_id) != before_id {
            plan.steps.push(PlanStep::SetPrimaryIp(SetPrimaryIp {
                device: plan_device(device),
                version,
                address: address.into(),
                before: primary
                    .as_ref()
                    .and_then(|ip| ip.net())
                    .map(|net| net.to_string().into()),
                address_id,
                before_id,
            }));
        }
    }
    Ok(())
}

/// An address NetBox has free in a pool ([`next_free`]).
pub(crate) struct FreeAddress {
    /// the pool's prefix it is in
    pub prefix: IpNet,
    pub host: IpAddr,
}

/// How many free addresses of a pool prefix are looked at: past that many in use but not
/// documented, NetBox is too far off for a helper to pick one.
const CANDIDATES: usize = 32;

/// The first address of `pool` (the loopback or tunnel endpoint pool) for the IP version and the
/// device's site (`Topology::pool_prefixes_for`) that NetBox has free (`available-ips`) and the
/// network doesn't route, and the prefix it is in. The routed ones passed over go into
/// `plan.undocumented`.
pub(crate) async fn next_free(
    device: &DeviceAccess,
    rest: &NetboxRest,
    routes: &Routes,
    plan: &mut NetboxPlan,
    pool: PrefixPool,
    v6: bool,
) -> Result<FreeAddress, Error> {
    let sites = device
        .site()
        .map(|site| site.id())
        .into_iter()
        .collect::<Vec<_>>();
    for PrefixRef { id, net: prefix } in device.topology().pool_prefixes_for(pool, v6, &sites) {
        let free = rest
            .get(&format!(
                "ipam/prefixes/{}/available-ips/?limit={CANDIDATES}",
                id.0
            ))
            .await?;
        let candidates = free
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|free| free["address"].as_str())
            .filter_map(|address| address.parse::<IpNet>().ok());
        for candidate in candidates {
            // an IPv6 prefix's first address is its subnet-router anycast (RFC 4291), which
            // NetBox hands out in a pool all the same
            if v6 && candidate.addr() == prefix.network() {
                continue;
            }
            let planned = plan.steps.iter().any(|step| {
                matches!(step, PlanStep::CreateAddress(create)
                    if create.address.split('/').next() == Some(&candidate.addr().to_string()))
            }) || device.topology().planned_in(IpNet::from(candidate.addr()));
            if planned {
                continue;
            }
            match routes.in_use(candidate.addr(), prefix) {
                Some(taken) => plan.undocumented.push(taken),
                None => {
                    return Ok(FreeAddress {
                        prefix,
                        host: candidate.addr(),
                    });
                }
            }
        }
    }
    let name = match pool {
        PrefixPool::Loopback => "loopback",
        PrefixPool::Transfer => "transfer",
        PrefixPool::TunnelEndpoint => "tunnel-endpoint",
    };
    Err(Error::NoFreeAddress(name, if v6 { 6 } else { 4 }))
}
