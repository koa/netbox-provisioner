//! Scope: Reading the link-state databases; not parsing them (`lsa`).
//!
//! Reading the link-state database from one router of each OSPF network (a site behind a
//! tunnel is one of its own): the management proxy's device if it is there (it is reached
//! directly), else the network's OSPF routers by name, the first that answers. What it answers is a fact (`access::Reader::at`), so the map's viewers share a
//! reading.

use super::{edges::Lsdb, lsa::Lsa};
use crate::{
    Error,
    config::CONFIG,
    facts::Freshness,
    topology::{
        DeviceId,
        access::{DeviceTarget, device::DeviceAccess},
    },
};
use mikrotik_model::{model::RoutingOspfLsaState, resource::collect_resource};
use std::time::Duration;

/// How old a reading may be: the map asks every few seconds, reading 500 LSAs takes 0.04 s.
pub const LSDB_AGE: Duration = Duration::from_secs(5);

/// The routers to read from, in turn.
pub fn readers(devices: &[DeviceAccess]) -> Vec<DeviceAccess> {
    let proxy = CONFIG.management_proxy.as_ref().map(|proxy| &*proxy.device);
    let mut readers = devices
        .iter()
        .filter(|device| device.has_routeros() && device.interfaces().iter().any(|i| i.use_ospf()))
        .cloned()
        .collect::<Vec<_>>();
    readers.sort_by_key(|device| (Some(device.name()) != proxy, device.name().to_string()));
    readers
}

/// The LSDBs read ([`read`]), joined, and the devices they are from.
pub struct LsdbRead {
    /// the device read first: of the first OSPF network, the management proxy's if it is
    /// there
    pub device: DeviceAccess,
    /// those read from for the other OSPF networks
    pub others: Vec<DeviceAccess>,
    pub lsdb: Lsdb,
    /// when the oldest of them was read
    pub as_of: tokio::time::Instant,
}

/// How many routers of an OSPF network are tried before it is left out: a network whose
/// routers don't answer would otherwise hold the map up for each in turn.
const TRIES_PER_NETWORK: usize = 2;

/// The LSDBs of the OSPF networks `devices` make up, each read from the first of its
/// `readers` that answers, joined into one: the networks are apart (a site behind a tunnel
/// speaks BGP to the others, not OSPF), their router IDs too. A network is a group of devices
/// joined by NetBox's cables and wireless links; one whose routers are in an LSDB read
/// already counts as read. The last failure if no router answers at all (none without
/// readers).
pub async fn read(
    devices: &[DeviceAccess],
    readers: &[DeviceAccess],
) -> Result<Option<LsdbRead>, Error> {
    let networks = networks(devices);
    let mut lsas = Vec::new();
    let mut read_from: Vec<DeviceAccess> = Vec::new();
    let mut as_of: Option<tokio::time::Instant> = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut failure = None;
    // the networks in the order of their first reader: the management proxy's first
    let mut ordered = Vec::<&std::collections::BTreeSet<DeviceId>>::new();
    for reader in readers {
        if let Some(network) = networks.iter().find(|n| n.contains(&reader.id()))
            && !ordered.iter().any(|known| std::ptr::eq(*known, network))
        {
            ordered.push(network);
        }
    }
    for network in ordered {
        let ours = readers
            .iter()
            .filter(|reader| network.contains(&reader.id()))
            .collect::<Vec<_>>();
        if ours
            .iter()
            .any(|reader| router_id(reader).is_some_and(|id| seen.contains(&id)))
        {
            continue;
        }
        for reader in ours.into_iter().take(TRIES_PER_NETWORK) {
            match read_one(reader).await {
                Ok(Some((rows, when))) => {
                    seen.extend(rows.iter().filter_map(|lsa| match lsa {
                        Lsa::Router { originator, .. } => Some(*originator),
                        _ => None,
                    }));
                    lsas.extend(rows);
                    as_of = Some(as_of.map_or(when, |earlier| earlier.min(when)));
                    read_from.push(reader.clone());
                    break;
                }
                Ok(None) => {}
                Err(error) => failure = Some(error),
            }
        }
    }
    let mut read_from = read_from.into_iter();
    match (read_from.next(), as_of) {
        (Some(device), Some(as_of)) => Ok(Some(LsdbRead {
            device,
            others: read_from.collect(),
            lsdb: lsas.into_iter().collect(),
            as_of,
        })),
        _ => failure.map_or(Ok(None), Err),
    }
}

/// The LSAs `device` has and when it was read; none where it has no credentials.
async fn read_one(
    device: &DeviceAccess,
) -> Result<Option<(Vec<Lsa>, tokio::time::Instant)>, Error> {
    let Some(accessible) = device.connect(DeviceTarget::default()).await? else {
        return Ok(None);
    };
    let reader = accessible.reader().at(Freshness::MaxAge(LSDB_AGE));
    let rows = collect_resource::<RoutingOspfLsaState>(&reader).await?;
    Ok(Some((
        rows.iter().filter_map(Lsa::from_state).collect(),
        reader.as_of(),
    )))
}

/// The router ID of `device`: its primary IPv4.
fn router_id(device: &DeviceAccess) -> Option<std::net::Ipv4Addr> {
    match device.primary_ip_v4()?.addr()? {
        std::net::IpAddr::V4(id) => Some(id),
        std::net::IpAddr::V6(_) => None,
    }
}

/// The groups of `devices` NetBox's cables and wireless links join (`edges`), each a
/// possible OSPF network of its own; a tunnel joins none.
pub fn networks(devices: &[DeviceAccess]) -> Vec<std::collections::BTreeSet<DeviceId>> {
    let topology = devices.first().map(|d| d.topology().clone());
    let device_of = |interface| {
        topology
            .as_ref()
            .and_then(|t| t.get_interface_by_id(interface))
            .and_then(|i| i.device())
            .map(|d| d.id())
    };
    let mut groups: Vec<std::collections::BTreeSet<DeviceId>> = devices
        .iter()
        .map(|device| std::collections::BTreeSet::from([device.id()]))
        .collect();
    for edge in super::edges::edges(devices, &Lsdb::default()) {
        let (Some(a), Some(b)) = (device_of(edge.a), device_of(edge.b)) else {
            continue;
        };
        let index = |id| {
            groups
                .iter()
                .position(|g: &std::collections::BTreeSet<_>| g.contains(&id))
        };
        let (ia, ib) = match (index(a), index(b)) {
            (Some(ia), Some(ib)) => (ia, ib),
            (Some(ia), None) => {
                groups[ia].insert(b);
                continue;
            }
            (None, Some(ib)) => {
                groups[ib].insert(a);
                continue;
            }
            (None, None) => {
                groups.push(std::collections::BTreeSet::from([a, b]));
                continue;
            }
        };
        if ia != ib {
            let merged = groups.remove(ia.max(ib));
            groups[ia.min(ib)].extend(merged);
        }
    }
    groups
}
