//! Scope: Devices set up at a port of another RouterOS device, the bench, before they go to
//! the place NetBox has them at (the two ends of a radio bridge, from the store); kept in
//! `state_dir`. Not the setup itself (`bootstrap`, `netinstall`), not the apply.
//!
//! NetBox has the device at its place already, with its final configuration. On the bench
//! it hangs at a port NetBox knows nothing of, so the bench gives it a way of its own: a
//! `/30` of `169.254.<net>.0` per slot, the bench's port `.1`, the device `.2`. The setup
//! (mac-telnet or the start script after a Netinstall) puts `.2` on the device's port, the
//! provisioner reaches it through an SSH tunnel to the bench from `.1`, as from any
//! neighbor (`bootstrap::plans` takes the bench first). While the slot is there, the
//! generator keeps the bench's addresses on both devices (on the device on the L3 interface
//! its port ends up in) and lets the API in from the slot's network: the apply brings the
//! final configuration over that very way. Released, the next apply takes them away.
use crate::{
    Error,
    lock::LockAnyway,
    saved_job::state_file,
    topology::{DeviceId, access::device::DeviceAccess},
};
use ipnet::Ipv4Net;
use log::warn;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

/// Where a device hangs on the bench.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// the bench's device
    pub bench: DeviceId,
    /// the bench's port, by its NetBox name
    pub port: Box<str>,
    /// the third octet of the slot's network `169.254.<net>.0/30`
    pub net: u8,
}

impl Slot {
    fn network(&self, host: u8) -> Ipv4Net {
        Ipv4Net::new(Ipv4Addr::new(169, 254, self.net, host), 30).expect("prefix length 30")
    }
    /// The bench's address at its port.
    pub fn bench_address(&self) -> Ipv4Net {
        self.network(1)
    }
    /// The device's address on the bench.
    pub fn device_address(&self) -> Ipv4Net {
        self.network(2)
    }
    /// The slot's network.
    pub fn net(&self) -> Ipv4Net {
        self.network(0)
    }
}

/// Whether `address` is one of the bench's (in `169.254.0.0/16`).
pub fn is_bench_address(address: &Ipv4Net) -> bool {
    let octets = address.addr().octets();
    octets[0] == 169 && octets[1] == 254
}

static SLOTS: LazyLock<Mutex<BTreeMap<DeviceId, Slot>>> =
    LazyLock::new(|| Mutex::new(load().unwrap_or_default()));

fn file() -> Option<PathBuf> {
    state_file("bench.json")
}

fn load() -> Option<BTreeMap<DeviceId, Slot>> {
    let path = file()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| warn!("{} not read: {error}", path.display()))
        .ok()
}

fn save(slots: &BTreeMap<DeviceId, Slot>) {
    let Some(path) = file() else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    let written = std::fs::File::create(&temporary).and_then(|file| {
        serde_json::to_writer_pretty(&file, slots)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    });
    if let Err(error) = written {
        warn!("Cannot save the bench: {error}");
    }
}

/// The slot of `device`, while it is on the bench.
pub fn slot_of(device: DeviceId) -> Option<Slot> {
    SLOTS.lock_anyway().get(&device).cloned()
}

/// Every device on the bench with its slot.
pub fn slots() -> Vec<(DeviceId, Slot)> {
    SLOTS
        .lock_anyway()
        .iter()
        .map(|(device, slot)| (*device, slot.clone()))
        .collect()
}

/// Whether `device` has a bench address to keep: it is on the bench, or is the bench of one.
pub fn keeps_bench_addresses(device: DeviceId) -> bool {
    SLOTS
        .lock_anyway()
        .iter()
        .any(|(on, slot)| *on == device || slot.bench == device)
}

/// Why a device can't go onto the bench.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// another device has the port
    PortTaken(DeviceId),
    /// all 254 networks are in use
    Full,
}

/// Puts `device` on the bench at `bench`'s `port`; a device there already moves (its network
/// stays). The address at the bench's port is the caller's.
pub fn assign(device: DeviceId, bench: DeviceId, port: &str) -> Result<Slot, Refused> {
    let mut slots = SLOTS.lock_anyway();
    if let Some((other, _)) = slots
        .iter()
        .find(|(other, slot)| **other != device && slot.bench == bench && &*slot.port == port)
    {
        return Err(Refused::PortTaken(*other));
    }
    let net = match slots.get(&device) {
        Some(slot) => slot.net,
        None => (1..=254)
            .find(|net| slots.values().all(|slot| slot.net != *net))
            .ok_or(Refused::Full)?,
    };
    let slot = Slot {
        bench,
        port: port.into(),
        net,
    };
    slots.insert(device, slot.clone());
    save(&slots);
    Ok(slot)
}

/// Takes `device` off the bench; its slot, if it had one.
pub fn release(device: DeviceId) -> Option<Slot> {
    let mut slots = SLOTS.lock_anyway();
    let slot = slots.remove(&device);
    if slot.is_some() {
        save(&slots);
    }
    slot
}

/// Where a device hangs on the bench, as GraphQL shows it (`DeviceAccess.bench`).
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchSlot {
    pub bench: crate::topology::findings::DeviceRef,
    /// the bench's port, by its NetBox name
    pub port: Box<str>,
    pub bench_address: Box<str>,
    pub device_address: Box<str>,
}

impl BenchSlot {
    pub fn of(device: &DeviceAccess) -> Option<Self> {
        let slot = slot_of(device.id())?;
        let bench = device.topology().get_device_by_id(&slot.bench)?;
        Some(Self {
            bench: crate::topology::findings::device_ref(&bench),
            port: slot.port.clone(),
            bench_address: slot.bench_address().to_string().into(),
            device_address: slot.device_address().to_string().into(),
        })
    }
}

/// A RouterOS device the provisioner reaches (a primary IP) and its ports a device can go
/// onto the bench at (`DeviceAccess.benchCandidates`).
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchCandidate {
    pub device: crate::topology::findings::DeviceRef,
    pub ports: Vec<BenchPort>,
}

/// A port of a bench.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchPort {
    pub name: Box<str>,
    /// whether NetBox has it feeding PoE (`pse`): a Netinstall can power cycle the device
    pub poe: bool,
    /// the device on the bench there now
    pub taken_by: Option<Box<str>>,
}

/// The Ethernet ports of `bench` a device can hang at: with a factory name, outside any bridge
/// in NetBox (a bridge would take the port's traffic before the bench's address).
pub fn ports(bench: &DeviceAccess) -> Vec<BenchPort> {
    let slots = slots();
    let mut ports = bench
        .interfaces()
        .iter()
        .filter(|port| port.is_ethernet() && port.external_port().is_some())
        .filter(|port| port.bridge().is_none())
        .map(|port| BenchPort {
            name: port.name().into(),
            poe: port.enable_poe(),
            taken_by: slots
                .iter()
                .find(|(_, slot)| slot.bench == bench.id() && &*slot.port == port.name())
                .and_then(|(device, _)| bench.topology().get_device_by_id(device))
                .map(|device| device.name().into()),
        })
        .collect::<Vec<_>>();
    ports.sort_by_cached_key(|port| crate::topology::natural::naturalize_interface(&port.name));
    ports
}

/// The RouterOS devices with a primary IP but `device` itself, with their ports for the bench.
pub fn candidates(device: &DeviceAccess) -> Vec<BenchCandidate> {
    let mut benches = device
        .topology()
        .list_devices()
        .filter(|bench| bench.id() != device.id())
        .filter(|bench| bench.has_routeros() && bench.primary_ip().is_some())
        .map(|bench| BenchCandidate {
            device: crate::topology::findings::device_ref(&bench),
            ports: ports(&bench),
        })
        .filter(|candidate| !candidate.ports.is_empty())
        .collect::<Vec<_>>();
    benches.sort_by_cached_key(|candidate| {
        crate::topology::natural::naturalize(&candidate.device.name)
    });
    benches
}

/// Puts `device` on the bench at `bench`'s `port` (`Mutation.benchAssign`).
pub fn assign_at(
    device: &DeviceAccess,
    bench: &DeviceAccess,
    port: &str,
) -> Result<BenchSlot, Error> {
    if !ports(bench).iter().any(|p| &*p.name == port) {
        return Err(Error::BenchPortUnknown(port.into()));
    }
    assign(device.id(), bench.id(), port).map_err(|refused| match refused {
        Refused::PortTaken(other) => Error::BenchPortTaken(
            port.into(),
            bench
                .topology()
                .get_device_by_id(&other)
                .map(|other| other.name().into())
                .unwrap_or_else(|| other.0.to_string().into()),
        ),
        Refused::Full => Error::BenchFull,
    })?;
    crate::facts::invalidate(device.id(), crate::facts::FactKind::ABOUT_DEVICES);
    crate::facts::invalidate(bench.id(), crate::facts::FactKind::ABOUT_DEVICES);
    BenchSlot::of(device).ok_or(Error::UnknownDevice(bench.id().0))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_slot_has_a_30_with_the_bench_first() {
        let slot = Slot {
            bench: DeviceId(1),
            port: "e03".into(),
            net: 7,
        };
        assert_eq!(slot.bench_address().to_string(), "169.254.7.1/30");
        assert_eq!(slot.device_address().to_string(), "169.254.7.2/30");
        assert_eq!(slot.net().to_string(), "169.254.7.0/30");
        assert!(is_bench_address(&slot.device_address()));
        assert!(!is_bench_address(&"192.168.1.1/24".parse().unwrap()));
    }
}
