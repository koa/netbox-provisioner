//! Scope: What a reboot or an update must wait for (PoE chains, the ways to the devices) and the
//! leases holding them; not the update itself (`update`).
//!
//! What a reboot must wait for (`docs/network-update.md`). A device that powers
//! another one (NetBox `poe_mode=pse` on the port cabled to it) must not reboot while that one
//! updates: the consumer has the packages on its flash from the upload on and installs them at
//! the next boot; losing power then can brick it. And a device must not reboot while one the
//! provisioner reaches only through it updates: the update would lose its device in the middle
//! of an upload or of waiting for its reboot.
//!
//! Each update holds an [`UpdateLease`] from before the upload to the end, each reboot of an
//! update a [`RebootLease`] until the device is back. A reboot waits until none of the devices
//! the device powers (directly or further down the chain) holds an update lease and every
//! device holding one is still reached ([`Paths`]) without it and the devices rebooting
//! already; an update waits to start while one of the devices powering it reboots or the
//! rebooting devices cut it off. Both are checked and taken under one lock, so the two can't
//! cross. The leases live in the provisioner process: updates started elsewhere (or before a
//! restart) aren't seen.
use crate::{
    config::CONFIG,
    job::Log,
    lock::LockAnyway,
    network_state::{
        edges::{EdgeState, edges},
        read::{read, readers},
    },
    topology::{access::device::DeviceAccess, management::ManagementTree},
};
use async_graphql::{Enum, SimpleObject};
use log::debug;
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};

/// How long an update waits for the link-state database before it takes every way NetBox has.
const LSDB_WAIT: Duration = Duration::from_secs(10);

/// The devices up and down the PoE chains of the device that updates.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct PoeChain {
    /// the devices powering it, directly or further up
    pub suppliers: Box<[Box<str>]>,
    /// the devices it powers, directly or further down
    pub consumers: Box<[Box<str>]>,
}

/// The update waits for `device`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, SimpleObject)]
pub struct WaitingForDevice {
    pub device: Box<str>,
    pub reason: DeviceWait,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Enum)]
pub enum DeviceWait {
    /// a device powering this one reboots; the update starts when it is back
    SupplierRebooting,
    /// a device this one powers updates; this one reboots when that is done
    ConsumerUpdating,
    /// a rebooting device cuts this one off; the update starts when it is back
    BehindRebooting,
    /// a device reached only through this one (and those rebooting) updates; this one reboots
    /// when that is done
    BehindUpdating,
}

/// The devices running an update and the devices rebooting for one, by name.
#[derive(Default)]
struct Leases {
    updating: Vec<Box<str>>,
    rebooting: Vec<Box<str>>,
}

static LEASES: LazyLock<(Mutex<Leases>, Notify)> = LazyLock::new(Default::default);

/// The ways the provisioner reaches the devices, by name: from the management roots
/// (`ManagementTree`: the management proxy's device and those announcing the default route)
/// over NetBox's cables and wireless links, without those OSPF says are down now. A way over
/// a device without OSPF (a switch carrying a link) counts, the LSDB says nothing about it.
/// Before them lies the provisioner's own way (`own_way`): the devices the hosts tagged
/// `provisioner` are cabled to and every device they reach the roots only through. One of them
/// away, the provisioner reaches nothing.
#[derive(Debug, Default, Clone)]
pub struct Paths {
    roots: BTreeSet<Box<str>>,
    links: HashMap<Box<str>, BTreeSet<Box<str>>>,
    own_way: BTreeSet<Box<str>>,
}

impl Paths {
    /// The ways in the network of `device`, with the LSDB of one of its routers; every way
    /// NetBox has if none answers within `LSDB_WAIT`.
    pub async fn of(device: &DeviceAccess) -> Paths {
        let devices = device.topology().list_devices().collect::<Vec<_>>();
        let lsdb = timeout(LSDB_WAIT, read(&devices, &readers(&devices)))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .map(|read| read.lsdb);
        let proxy = CONFIG.management_proxy.as_ref().map(|proxy| &*proxy.device);
        let tree = ManagementTree::of(device.topology(), proxy);
        let topology = device.topology();
        let mut paths = Paths {
            roots: devices
                .iter()
                .filter(|device| tree.is_root(device.id()))
                .map(|device| device.name().into())
                .collect(),
            links: HashMap::new(),
            own_way: BTreeSet::new(),
        };
        let answered = lsdb.is_some();
        for edge in edges(&devices, &lsdb.unwrap_or_default()) {
            let up = match edge.state {
                EdgeState::Up | EdgeState::V3Down | EdgeState::NotOspf => true,
                EdgeState::Down(_) => !answered,
            };
            let end = |interface| {
                topology
                    .get_interface_by_id(interface)
                    .and_then(|interface| interface.device())
            };
            if let (true, Some(a), Some(b)) = (up, end(edge.a), end(edge.b)) {
                paths.link(a.name(), b.name());
            }
        }
        let attached = devices
            .iter()
            .filter(|device| device.is_provisioner_host())
            .flat_map(|host| {
                host.interfaces()
                    .iter()
                    .flat_map(|interface| interface.connected_interfaces().into_vec())
                    .filter_map(|far| far.device())
                    .chain(host.has_routeros().then(|| host.clone()))
                    .map(|device| Box::<str>::from(device.name()))
                    .collect::<Vec<_>>()
            })
            .collect();
        paths.provisioner_at(attached);
        paths
    }
    /// The provisioner's hosts are cabled to `attached`: they and every device they reach the
    /// roots only through are its own way. When they reach no root at all, only they are.
    pub fn provisioner_at(&mut self, attached: BTreeSet<Box<str>>) {
        let reach_a_root = |without: Option<&str>| {
            let mut seen = attached
                .iter()
                .map(|device| &**device)
                .filter(|device| Some(*device) != without)
                .collect::<HashSet<_>>();
            let mut todo = seen.iter().copied().collect::<VecDeque<_>>();
            while let Some(near) = todo.pop_front() {
                if self.roots.contains(near) {
                    return true;
                }
                for far in self.links.get(near).into_iter().flatten() {
                    if Some(&**far) != without && seen.insert(far) {
                        todo.push_back(far);
                    }
                }
            }
            false
        };
        let between = if attached.is_empty() || !reach_a_root(None) {
            BTreeSet::new()
        } else {
            self.links
                .keys()
                .filter(|device| !attached.contains(*device) && !reach_a_root(Some(device)))
                .cloned()
                .collect()
        };
        self.own_way = attached.into_iter().chain(between).collect();
    }
    /// Whether `device` is on the provisioner's own way: its reboot cuts the provisioner off
    /// from every device.
    pub fn on_own_way(&self, device: &str) -> bool {
        self.own_way.contains(device)
    }
    /// The devices sharing a ring with `device`: a part of the ways (a block of at least three
    /// devices) where every two are joined twice, without a device in common. Either way around
    /// the ring holds while one of them is away, not while two are.
    pub fn ring_mates(&self, device: &str) -> BTreeSet<Box<str>> {
        self.rings()
            .into_iter()
            .filter(|ring| ring.contains(device))
            .flatten()
            .filter(|mate| &**mate != device)
            .collect()
    }
    /// The rings of the ways: their blocks (Tarjan's biconnected components) of at least three
    /// devices.
    fn rings(&self) -> Vec<BTreeSet<Box<str>>> {
        #[derive(Default)]
        struct Search<'a> {
            index: HashMap<&'a str, usize>,
            low: HashMap<&'a str, usize>,
            edges: Vec<(&'a str, &'a str)>,
            blocks: Vec<BTreeSet<Box<str>>>,
        }
        fn visit<'a>(
            paths: &'a Paths,
            search: &mut Search<'a>,
            at: &'a str,
            from: Option<&'a str>,
        ) {
            let index = search.index.len();
            search.index.insert(at, index);
            search.low.insert(at, index);
            let mut nexts = paths
                .links
                .get(at)
                .into_iter()
                .flatten()
                .map(|next| &**next)
                .collect::<Vec<_>>();
            nexts.sort_unstable();
            for next in nexts {
                if Some(next) == from {
                    continue;
                }
                match search.index.get(next).copied() {
                    None => {
                        search.edges.push((at, next));
                        visit(paths, search, next, Some(at));
                        let low = search.low[next].min(search.low[at]);
                        search.low.insert(at, low);
                        if search.low[next] >= search.index[at] {
                            let mut block = BTreeSet::new();
                            while let Some((a, b)) = search.edges.pop() {
                                block.insert(Box::from(a));
                                block.insert(Box::from(b));
                                if (a, b) == (at, next) {
                                    break;
                                }
                            }
                            search.blocks.push(block);
                        }
                    }
                    Some(index) if index < search.index[at] => {
                        search.edges.push((at, next));
                        let low = search.low[at].min(index);
                        search.low.insert(at, low);
                    }
                    Some(_) => {}
                }
            }
        }
        let mut search = Search::default();
        let mut devices = self
            .links
            .keys()
            .map(|device| &**device)
            .collect::<Vec<_>>();
        devices.sort_unstable();
        for device in devices {
            if !search.index.contains_key(device) {
                visit(self, &mut search, device, None);
            }
        }
        search
            .blocks
            .into_iter()
            .filter(|block| block.len() >= 3)
            .collect()
    }
    /// Ways from `roots` only, the links added with [`Self::link`] (a test's network).
    pub fn rooted(roots: &[&str]) -> Paths {
        Paths {
            roots: roots.iter().map(|&root| root.into()).collect(),
            links: HashMap::new(),
            own_way: BTreeSet::new(),
        }
    }
    /// A link between `a` and `b`, both ways.
    pub fn link(&mut self, a: &str, b: &str) {
        if a != b {
            self.links.entry(a.into()).or_default().insert(b.into());
            self.links.entry(b.into()).or_default().insert(a.into());
        }
    }
    #[cfg(test)]
    fn new(roots: &[&str], links: &[(&str, &str)]) -> Paths {
        let mut paths = Paths::rooted(roots);
        for (a, b) in links {
            paths.link(a, b);
        }
        paths
    }
    /// Whether a root reaches `device` without passing `away`. With a device of its own way
    /// away the provisioner reaches none.
    fn reaches(&self, device: &str, away: &BTreeSet<&str>) -> bool {
        if away.iter().any(|away| self.own_way.contains(*away)) {
            return false;
        }
        let mut seen = self
            .roots
            .iter()
            .map(|root| &**root)
            .filter(|root| !away.contains(root))
            .collect::<HashSet<_>>();
        let mut todo = seen.iter().copied().collect::<VecDeque<_>>();
        while let Some(near) = todo.pop_front() {
            if near == device {
                return true;
            }
            for far in self.links.get(near).into_iter().flatten() {
                if !away.contains(&**far) && seen.insert(far) {
                    todo.push_back(far);
                }
            }
        }
        false
    }
    /// The hops from the nearest root to each device a root reaches.
    pub fn depths(&self) -> HashMap<Box<str>, u32> {
        let mut depths = self
            .roots
            .iter()
            .map(|root| (root.clone(), 0))
            .collect::<HashMap<_, _>>();
        let mut todo = self.roots.iter().cloned().collect::<VecDeque<_>>();
        while let Some(near) = todo.pop_front() {
            let next = depths[&near] + 1;
            for far in self.links.get(&near).into_iter().flatten() {
                if !depths.contains_key(far) {
                    depths.insert(far.clone(), next);
                    todo.push_back(far.clone());
                }
            }
        }
        depths
    }
    /// The devices a root reaches only through `device`.
    pub fn behind(&self, device: &str) -> BTreeSet<Box<str>> {
        self.cut_off(
            self.links.keys().map(|device| &**device),
            &BTreeSet::from([device]),
        )
    }
    /// Of `devices`, those a root reaches now but not with `away` gone. A device reached
    /// without a way NetBox knows (not at all now) is no one's to wait for.
    fn cut_off<'a>(
        &self,
        devices: impl IntoIterator<Item = &'a str>,
        away: &BTreeSet<&str>,
    ) -> BTreeSet<Box<str>> {
        devices
            .into_iter()
            .filter(|device| !away.contains(device))
            .filter(|device| self.reaches(device, &BTreeSet::new()) && !self.reaches(device, away))
            .map(Box::from)
            .collect()
    }
}

/// Where a device sits in the PoE chains and the ways of the network.
#[derive(Debug, Clone, Default)]
pub struct PowerChain {
    device: Box<str>,
    /// the devices that power this one, directly or further up
    suppliers: BTreeSet<Box<str>>,
    /// the devices this one powers, directly or further down
    consumers: BTreeSet<Box<str>>,
    paths: Arc<Paths>,
}

impl PowerChain {
    /// A device without PoE relations and ways (test setups).
    pub fn unpowered(device: &str) -> PowerChain {
        PowerChain {
            device: device.into(),
            ..Default::default()
        }
    }
    #[cfg(test)]
    fn new(device: &str, suppliers: &[&str], consumers: &[&str]) -> PowerChain {
        PowerChain {
            device: device.into(),
            suppliers: suppliers.iter().map(|&d| d.into()).collect(),
            consumers: consumers.iter().map(|&d| d.into()).collect(),
            paths: Default::default(),
        }
    }
    /// A device without PoE relations on `paths` (a test's network).
    pub fn on_paths(device: &str, paths: &Arc<Paths>) -> PowerChain {
        PowerChain {
            device: device.into(),
            paths: paths.clone(),
            ..Default::default()
        }
    }
    pub async fn of(device: &DeviceAccess) -> PowerChain {
        let paths = Paths::of(device).await;
        debug!("{}: {paths:?}", device.name());
        PowerChain {
            device: device.name().into(),
            suppliers: names(supplier_devices(device)),
            consumers: names(consumer_devices(device)),
            paths: Arc::new(paths),
        }
    }
    /// Waits until no supplier reboots and the rebooting devices don't cut it off, then marks
    /// the device as updating.
    pub async fn updating(&self, log: &Log) -> UpdateLease {
        if !self.suppliers.is_empty() || !self.consumers.is_empty() {
            log.emit(PoeChain {
                suppliers: self.suppliers.iter().cloned().collect(),
                consumers: self.consumers.iter().cloned().collect(),
            });
        }
        let device = self.device.clone();
        acquire(log, |leases| {
            let mut waits = waits(
                blocking(&leases.rebooting, &self.suppliers),
                DeviceWait::SupplierRebooting,
            );
            if waits.is_empty() {
                waits = waits_behind(&self.paths, &device, &leases.rebooting);
            }
            if waits.is_empty() {
                leases.updating.push(device.clone());
            }
            waits
        })
        .await;
        UpdateLease(self.device.clone())
    }
    /// Waits until no consumer updates and every device updating is still reached without
    /// this one, then marks the device as rebooting.
    pub async fn rebooting(&self, log: &Log) -> RebootLease {
        reboot_lease(&self.device, &self.consumers, &self.paths, log).await
    }
    /// Waits until neither the device nor a consumer updates, then marks `supplier`, which
    /// feeds it, as rebooting: its power is cut (`power_cycle`), which bricks a device
    /// installing packages as well, and an update of it (or of one it powers) waits for the
    /// lease like for a supplier's reboot.
    pub async fn power_cut(&self, supplier: &str, log: &Log) -> RebootLease {
        let mut cut = self.consumers.clone();
        cut.insert(self.device.clone());
        reboot_lease(supplier, &cut, &self.paths, log).await
    }
}

/// Waits until none of `waiting_for` updates and every device updating is reached without
/// `device` and the devices rebooting, then marks `device` as rebooting.
async fn reboot_lease(
    device: &str,
    waiting_for: &BTreeSet<Box<str>>,
    paths: &Paths,
    log: &Log,
) -> RebootLease {
    let device: Box<str> = device.into();
    acquire(log, |leases| {
        let mut waits = waits(
            blocking(&leases.updating, waiting_for),
            DeviceWait::ConsumerUpdating,
        );
        if waits.is_empty() {
            let mut away = leases
                .rebooting
                .iter()
                .map(|device| &**device)
                .collect::<BTreeSet<_>>();
            away.insert(&device);
            waits = self::waits(
                paths.cut_off(leases.updating.iter().map(|device| &**device), &away),
                DeviceWait::BehindUpdating,
            );
        }
        if waits.is_empty() {
            leases.rebooting.push(device.clone());
        }
        waits
    })
    .await;
    RebootLease(device)
}

/// What an update of `device` waits for among the devices `rebooting`: those cutting it off
/// alone, or all of them where only together they do.
fn waits_behind(paths: &Paths, device: &str, rebooting: &[Box<str>]) -> Vec<WaitingForDevice> {
    let all = rebooting
        .iter()
        .map(|device| &**device)
        .collect::<BTreeSet<_>>();
    if paths.cut_off([device], &all).is_empty() {
        return Vec::new();
    }
    let alone = rebooting
        .iter()
        .filter(|rebooting| {
            !paths
                .cut_off([device], &BTreeSet::from([&***rebooting]))
                .is_empty()
        })
        .cloned()
        .collect::<BTreeSet<_>>();
    let cutting = if alone.is_empty() {
        rebooting.iter().cloned().collect()
    } else {
        alone
    };
    waits(cutting, DeviceWait::BehindRebooting)
}

fn waits(devices: BTreeSet<Box<str>>, reason: DeviceWait) -> Vec<WaitingForDevice> {
    devices
        .into_iter()
        .map(|device| WaitingForDevice { device, reason })
        .collect()
}

/// The devices powering `device`, directly or further up.
pub fn supplier_devices(device: &DeviceAccess) -> Vec<DeviceAccess> {
    walk(device, |device| {
        device
            .interfaces()
            .iter()
            .flat_map(|port| port.connected_interfaces())
            .filter(|far| far.enable_poe())
            .filter_map(|far| far.device())
            .collect()
    })
}

/// The devices `device` powers, directly or further down.
pub fn consumer_devices(device: &DeviceAccess) -> Vec<DeviceAccess> {
    walk(device, |device| {
        device
            .interfaces()
            .iter()
            .filter(|port| port.enable_poe())
            .flat_map(|port| port.connected_interfaces())
            .filter_map(|far| far.device())
            .collect()
    })
}

fn names(devices: Vec<DeviceAccess>) -> BTreeSet<Box<str>> {
    devices.iter().map(|device| device.name().into()).collect()
}

/// The devices reachable from `device` over `next`, without `device` itself, nearest first.
fn walk(
    device: &DeviceAccess,
    next: impl Fn(&DeviceAccess) -> Vec<DeviceAccess>,
) -> Vec<DeviceAccess> {
    let mut seen = HashSet::from([device.id()]);
    let mut found = Vec::new();
    let mut todo = std::collections::VecDeque::from([device.clone()]);
    while let Some(device) = todo.pop_front() {
        for other in next(&device) {
            if seen.insert(other.id()) {
                found.push(other.clone());
                todo.push_back(other);
            }
        }
    }
    found
}

/// The leased devices in `related`, deduplicated.
fn blocking(leased: &[Box<str>], related: &BTreeSet<Box<str>>) -> BTreeSet<Box<str>> {
    leased
        .iter()
        .filter(|device| related.contains(*device))
        .cloned()
        .collect()
}

/// Runs `try_take` under the lock until it takes the lease (returns nothing to wait for),
/// logging each thing it waits for once.
async fn acquire(log: &Log, mut try_take: impl FnMut(&mut Leases) -> Vec<WaitingForDevice>) {
    let (leases, changed) = &*LEASES;
    let mut logged = HashSet::new();
    loop {
        // registered before the check, so a release in between still wakes us
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let blocking = try_take(&mut leases.lock_anyway());
        if blocking.is_empty() {
            return;
        }
        for reason in blocking {
            if logged.insert(reason.clone()) {
                log.emit(reason);
            }
        }
        notified.await;
    }
}

fn release(list: impl FnOnce(&mut Leases) -> &mut Vec<Box<str>>, device: &str) {
    let (leases, changed) = &*LEASES;
    {
        let mut leases = leases.lock_anyway();
        let list = list(&mut leases);
        if let Some(at) = list.iter().position(|d| &**d == device) {
            list.remove(at);
        }
    }
    changed.notify_waiters();
}

/// The device updates; released when dropped.
pub struct UpdateLease(Box<str>);

impl Drop for UpdateLease {
    fn drop(&mut self) {
        release(|leases| &mut leases.updating, &self.0);
    }
}

/// The device reboots for an update; released when dropped.
pub struct RebootLease(Box<str>);

impl Drop for RebootLease {
    fn drop(&mut self) {
        release(|leases| &mut leases.rebooting, &self.0);
    }
}

#[cfg(test)]
mod test;
