//! Scope: Devices set up at a port of the bench before they go to the place NetBox has them at
//! (an end of a radio bridge, a spare); which device hangs at which port, kept in `state_dir`.
//! Not the steps themselves (`bootstrap`, `netinstall`, the apply), which the page „Werkbank“
//! runs one after the other (`docs/bench.md`).
//!
//! A port of the bench is an Ethernet port of a RouterOS device the provisioner reaches,
//! tagged `bench` in NetBox. Each has a `/30` of its own, `169.254.<net>.0`, `<net>` its place
//! among all of them: its generator puts `.1` on it. A device NetBox has at its place, with
//! its final configuration, goes onto such a port (a slot): its setup (a factory reset or the
//! start script after a Netinstall) puts `.2` on its port, the provisioner reaches it through
//! an SSH tunnel to the bench from `.1`, as from any neighbor (`bootstrap::plans` takes the
//! bench first) and only so (`DeviceAccess::find_way`: a spare's original keeps running at its
//! place). While the slot is there the generator keeps `.2` on the device (on the L3 interface
//! its port ends up in) and lets the API in from the slot's network: the apply brings the
//! final configuration over that very way. Released, the next apply in the field takes it away.
use crate::{
    Error,
    lock::LockAnyway,
    saved_job::state_file,
    topology::{
        DeviceId, InterfaceId, Topology,
        access::{device::DeviceAccess, front_port::FrontPortAccess, interface::InterfaceAccess},
        findings::{DeviceRef, InterfaceRef, device_ref, interface_ref},
        natural::naturalize_interface,
    },
};
use ipnet::Ipv4Net;
use log::warn;
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

/// The ports of the bench, in the order their networks are counted: by device, then port. A
/// port is an Ethernet port of a RouterOS device tagged `bench`, or the one behind a socket
/// tagged `bench` (a front port of a patch panel, `FrontPortAccess::interface_behind`): the
/// switch needn't stand on the bench.
pub fn ports(topology: &Arc<Topology>) -> Vec<InterfaceAccess> {
    let tagged = topology
        .list_devices()
        .filter(DeviceAccess::has_routeros)
        .flat_map(|device| device.interfaces().into_vec())
        .filter(InterfaceAccess::is_bench);
    let behind_sockets = topology
        .list_front_ports()
        .filter(FrontPortAccess::is_bench)
        .filter_map(|socket| socket.interface_behind());
    let mut ports = Vec::<InterfaceAccess>::new();
    for port in tagged.chain(behind_sockets) {
        let routeros = port.device().is_some_and(|device| device.has_routeros());
        if routeros
            && port.external_port().is_some()
            && !ports.iter().any(|other| other.id() == port.id())
        {
            ports.push(port);
        }
    }
    ports.sort_by_cached_key(|port| {
        (
            port.device().map(|device| device.name().to_string()),
            naturalize_interface(port.name()),
        )
    });
    ports.truncate(254);
    ports
}

/// Whether `port` is one of the bench's (tagged, or behind a socket tagged `bench`).
pub fn is_bench_port(port: &InterfaceAccess) -> bool {
    port.is_bench() || socket_of(port).is_some()
}

/// The socket tagged `bench` that leads to `port`, if any.
pub fn socket_of(port: &InterfaceAccess) -> Option<FrontPortAccess> {
    port.device()?
        .topology()
        .list_front_ports()
        .filter(FrontPortAccess::is_bench)
        .find(|socket| {
            socket
                .interface_behind()
                .is_some_and(|behind| behind.id() == port.id())
        })
}

/// The network of a port of the bench (`169.254.<net>.0/30`), by its place in [`ports`].
pub fn network_of(port: &InterfaceAccess) -> Option<BenchNet> {
    let topology = port.device()?.topology().clone();
    ports(&topology)
        .iter()
        .position(|other| other.id() == port.id())
        .map(|index| BenchNet(index as u8 + 1))
}

/// The `/30` of a port of the bench: `169.254.<0>.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchNet(pub u8);

impl BenchNet {
    fn host(&self, host: u8) -> Ipv4Net {
        Ipv4Net::new(Ipv4Addr::new(169, 254, self.0, host), 30).expect("prefix length 30")
    }
    /// The bench's address at its port.
    pub fn bench_address(&self) -> Ipv4Net {
        self.host(1)
    }
    /// The address of the device on the bench.
    pub fn device_address(&self) -> Ipv4Net {
        self.host(2)
    }
    pub fn net(&self) -> Ipv4Net {
        self.host(0)
    }
}

/// Whether `address` is one of the bench's (in `169.254.0.0/16`).
pub fn is_bench_address(address: &Ipv4Net) -> bool {
    let octets = address.addr().octets();
    octets[0] == 169 && octets[1] == 254
}

/// Where a device hangs on the bench, as NetBox has the port now.
#[derive(Clone)]
pub struct Slot {
    pub bench: DeviceAccess,
    pub port: InterfaceAccess,
    pub net: BenchNet,
}

/// The port of the bench each device on it hangs at, as `state_dir/bench.json` has it.
static SLOTS: LazyLock<Mutex<BTreeMap<DeviceId, InterfaceId>>> =
    LazyLock::new(|| Mutex::new(load().unwrap_or_default()));

fn file() -> Option<PathBuf> {
    state_file("bench.json")
}

fn load() -> Option<BTreeMap<DeviceId, InterfaceId>> {
    let path = file()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| warn!("{} not read: {error}", path.display()))
        .ok()
}

fn save(slots: &BTreeMap<DeviceId, InterfaceId>) {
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

/// The slot of `device` while it is on the bench at a port NetBox still tags `bench`.
pub fn slot_of(device: &DeviceAccess) -> Option<Slot> {
    let port = *SLOTS.lock_anyway().get(&device.id())?;
    let port = device.topology().get_interface_by_id(port)?;
    if !is_bench_port(&port) {
        return None;
    }
    Some(Slot {
        bench: port.device()?,
        net: network_of(&port)?,
        port,
    })
}

/// The device on the bench at `port`, if any.
pub fn device_at(port: &InterfaceAccess) -> Option<DeviceAccess> {
    let device = SLOTS
        .lock_anyway()
        .iter()
        .find(|(_, at)| **at == port.id())
        .map(|(device, _)| *device)?;
    port.device()?.topology().get_device_by_id(&device)
}

/// Puts `device` on the bench at `port`, taking off whatever hung there and wherever the device
/// hung before.
pub fn assign(device: &DeviceAccess, port: &InterfaceAccess) -> Result<Slot, Error> {
    if !is_bench_port(port) || network_of(port).is_none() {
        return Err(Error::BenchPortUnknown(port.name().into()));
    }
    if port.device().map(|bench| bench.id()) == Some(device.id()) {
        return Err(Error::BenchPortUnknown(port.name().into()));
    }
    {
        let mut slots = SLOTS.lock_anyway();
        slots.retain(|_, at| *at != port.id());
        slots.insert(device.id(), port.id());
        save(&slots);
    }
    crate::facts::invalidate(device.id(), crate::facts::FactKind::ABOUT_DEVICES);
    slot_of(device).ok_or_else(|| Error::BenchPortUnknown(port.name().into()))
}

/// Takes `device` off the bench; whether it was on it.
pub fn release(device: DeviceId) -> bool {
    let mut slots = SLOTS.lock_anyway();
    let was = slots.remove(&device).is_some();
    if was {
        save(&slots);
        crate::facts::invalidate(device, crate::facts::FactKind::ABOUT_DEVICES);
    }
    was
}

/// A port of the bench, as the page „Werkbank“ shows it (`TopologyHolder.bench`).
#[derive(Clone, async_graphql::SimpleObject)]
#[graphql(complex)]
pub struct BenchPort {
    pub interface: InterfaceRef,
    pub bench: DeviceRef,
    /// the socket tagged `bench` it is reached by, where the switch doesn't stand on the
    /// bench: its label (else its name) and its patch panel
    pub socket: Option<BenchSocket>,
    /// NetBox has it feeding PoE (`pse`): a Netinstall switches the device off and on
    pub poe: bool,
    pub bench_address: Box<str>,
    pub device_address: Box<str>,
    /// the device on the bench there
    pub device: Option<DeviceRef>,
    #[graphql(skip)]
    pub access: InterfaceAccess,
}

impl BenchPort {
    pub fn of(port: &InterfaceAccess) -> Option<Self> {
        let net = network_of(port)?;
        Some(Self {
            interface: interface_ref(port),
            bench: device_ref(&port.device()?),
            socket: socket_of(port).and_then(|socket| {
                let name = socket
                    .label()
                    .filter(|label| !label.is_empty())
                    .or(socket.name())?;
                Some(BenchSocket {
                    name: name.into(),
                    panel: socket.device()?.name().into(),
                })
            }),
            poe: port.enable_poe(),
            bench_address: net.bench_address().to_string().into(),
            device_address: net.device_address().to_string().into(),
            device: device_at(port).as_ref().map(device_ref),
            access: port.clone(),
        })
    }
}

/// A socket of the bench (`BenchPort.socket`).
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchSocket {
    pub name: Box<str>,
    pub panel: Box<str>,
}

#[async_graphql::ComplexObject]
impl BenchPort {
    /// What the bench sees at the port (`/ip/neighbor`): the device plugged in.
    async fn seen(
        &self,
    ) -> Result<Vec<crate::device::bootstrap::Discovered>, crate::error_info::ApiError> {
        Ok(crate::device::bootstrap::seen_at(&self.access).await?)
    }
}

/// A device that can go onto the bench (`TopologyHolder.benchTargets`): RouterOS in NetBox.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchTarget {
    pub device: DeviceRef,
    pub site: Box<str>,
    /// NetBox's device type (its model)
    pub device_type: Box<str>,
}

/// Every RouterOS device but the benches themselves, by site and name.
pub fn targets(topology: &Arc<Topology>) -> Vec<BenchTarget> {
    let benches = ports(topology)
        .iter()
        .filter_map(|port| port.device().map(|device| device.id()))
        .collect::<Vec<_>>();
    let mut targets = topology
        .list_devices()
        .filter(|device| device.has_routeros() && !benches.contains(&device.id()))
        .map(|device| BenchTarget {
            device: device_ref(&device),
            site: device
                .site()
                .map(|site| site.name().into())
                .unwrap_or_default(),
            device_type: device.device_type().into(),
        })
        .collect::<Vec<_>>();
    targets.sort_by_cached_key(|target| {
        (
            target.site.to_string(),
            crate::topology::natural::naturalize(&target.device.name),
        )
    });
    targets
}

/// What the page says about a device before it goes onto the bench (`DeviceAccess.benchCheck`).
#[derive(Debug, Clone, async_graphql::SimpleObject)]
pub struct BenchCheck {
    /// it answers at its place: what is prepared on the bench is a spare, the original stays
    pub in_operation: bool,
    /// NetBox's device type (its model)
    pub device_type: Box<str>,
    /// the board seen at the port is NetBox's device type; `None` without one seen
    pub board_matches: Option<bool>,
    /// it runs RouterOS in NetBox: the provisioner can configure it
    pub routeros: bool,
}

/// Whether `device` answers at its place (its primary IP, not over the bench), and its board
/// against `board`, the one seen at the port.
pub async fn check(device: &DeviceAccess, board: Option<&str>) -> BenchCheck {
    let in_operation = match (
        crate::device::bootstrap::reachable_address(device),
        device.credentials(),
    ) {
        (Some(address), Some(credentials)) => crate::device::login(
            device,
            address,
            &crate::device::Path::Routed,
            &crate::device::Credentials::Named(credentials.into()),
        )
        .await
        .value
        .is_ok(),
        _ => false,
    };
    BenchCheck {
        in_operation,
        device_type: device.device_type().into(),
        board_matches: board
            .map(|board| crate::device::ros::hw_facts::same_board(board, device.device_type())),
        routeros: device.has_routeros(),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_port_has_a_30_with_the_bench_first() {
        let net = BenchNet(7);
        assert_eq!(net.bench_address().to_string(), "169.254.7.1/30");
        assert_eq!(net.device_address().to_string(), "169.254.7.2/30");
        assert_eq!(net.net().to_string(), "169.254.7.0/30");
        assert!(is_bench_address(&net.device_address()));
        assert!(!is_bench_address(&"192.168.1.1/24".parse().unwrap()));
    }
}
