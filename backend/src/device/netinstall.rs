//! Scope: Netinstall of the device at a port of a RouterOS device, as a job of that neighbor
//! (C24, `docs/netinstall.md`); the parts in the submodules.
//!
//! A device that doesn't boot anymore (a boot loop after an update) only comes back with
//! Netinstall, which needs L2 to its boot port. The provisioner runs in pods with L3 only, so
//! the neighbor carries the port's frames to it in VXLAN (`neighbor`), and the provisioner
//! unpacks them itself from a UDP socket and answers as `netinstall-cli` does (`server`: ARP,
//! BOOTP, TFTP of the boot kernel from MikroTik's archive (`image`), the Netinstall protocol
//! (`protocol`) with the packages and a start script (`autorun`)).
//!
//! Since the whole way can't be tried in the lab (the sandbox gets no UDP from it), the job says
//! what it sees as it goes: the tunnel's ends, the first frame of each source, each BOOTP
//! request with its vendor class, the TFTP transfer with its block size and the blocks resent,
//! what the device says about itself (`DSCV`, without its key), each file, the frames counted
//! at the end, and it keeps every frame for a download (`capture`, pcap without the secrets).
//! One at a time in the provisioner: its UDP port is one.
pub mod autorun;
pub mod bootp;
pub mod cache;
pub mod capture;
pub mod image;
pub mod neighbor;
pub mod protocol;
pub mod server;
pub mod store;
pub mod tftp;
pub mod wire;

#[cfg(test)]
mod test;

use crate::{
    Error,
    config::CONFIG,
    device::{
        access::{Session, act},
        bootstrap, connect_for_job,
        ros::{hw_facts, radio::needed_radio_package},
        update::{self, Channel, DeviceLink, PackageDownloaded, Version},
        watchdog::{Watchers, restore_watchdogs},
    },
    device_state::NetinstallState,
    graphql::scalars::ScalarU64,
    job::Log,
    lock::LockAnyway,
    topology::{
        access::{DeviceTarget, device::DeviceAccess, interface::InterfaceAccess},
        findings::InterfaceRef,
    },
};
use async_graphql::{Enum, InputObject, SimpleObject};
use image::{BootArch, BootImages};
use log::{info, warn};
use mikrotik_model::action::PowerCycle;
use server::{Engine, Note, Stage, TransferState};
use std::{
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::UdpSocket, task::JoinHandle, time::Instant};

/// How long a device restarted by hand has to ask per BOOTP.
const BOOT_WAIT_MANUAL: Duration = Duration::from_secs(15 * 60);
/// … one whose power was cut.
const BOOT_WAIT_POWER: Duration = Duration::from_secs(3 * 60);
/// How long the device may be silent once it booted.
const SILENT_AT_MOST: Duration = Duration::from_secs(2 * 60);
/// How long a whole install may take after the boot.
const INSTALL_AT_MOST: Duration = Duration::from_secs(40 * 60);
/// How long the server answers after `TERM`: a lost one is asked for again.
const AFTER_TERM: Duration = Duration::from_secs(3);
/// How long the port's power stays off for a power cycle.
const POWER_OFF: Duration = Duration::from_secs(5);

/// What the device gets as packages.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum NetinstallPackages {
    /// `routeros` and the package its radios need: what NetBox uses of the device there, else
    /// what its board has (`hw_facts::radio_package`, by the board `DSCV` names)
    Automatic,
    /// `routeros` alone
    RouterosOnly,
}

/// What the device runs after the install.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum NetinstallConfig {
    /// nothing: no default configuration, reached by MAC only (`netinstall-cli -e`)
    Empty,
    /// NetBox's initial setup (`autorun`): password, address on the cable, API
    Netbox,
}

/// How the device gets to boot from the network.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum NetinstallReboot {
    /// someone restarts it (power, reset button held for Etherboot)
    Manual,
    /// the neighbor switches the port's PoE off and on
    PowerCycle,
}

/// What a Netinstall is asked to do (`netinstall`).
#[derive(Debug, Clone, InputObject)]
pub struct NetinstallInput {
    pub channel: Channel,
    pub packages: NetinstallPackages,
    pub config: NetinstallConfig,
    pub reboot: NetinstallReboot,
}

/// A port of a device a Netinstall can go through (`DeviceAccess.netinstallPorts`).
#[derive(Debug, Clone, SimpleObject)]
pub struct NetinstallPort {
    pub interface: InterfaceRef,
    /// the port at its cable's other end, where NetBox has one
    pub far_end: Option<InterfaceRef>,
    /// whether NetBox's initial setup can go into the start script: the device there runs
    /// RouterOS and has an IPv4 address on that cable
    pub setup: bool,
    /// whether NetBox has the port feeding PoE (`pse`): the power cycle is the default
    pub poe: bool,
}

/// The Ethernet ports of `device` a Netinstall can go through: every one with a factory name,
/// on a RouterOS device. Whatever is cabled or configured.
pub fn ports(device: &DeviceAccess) -> Vec<NetinstallPort> {
    if !device.has_routeros() {
        return Vec::new();
    }
    device
        .interfaces()
        .iter()
        .filter(|port| goes_through(port))
        .map(|port| {
            let far = port.connected_interfaces().first().cloned();
            NetinstallPort {
                interface: interface_ref(port),
                far_end: far.as_ref().map(interface_ref),
                setup: setup_plan(device, port).is_some(),
                poe: port.enable_poe(),
            }
        })
        .collect()
}

fn interface_ref(interface: &InterfaceAccess) -> InterfaceRef {
    crate::topology::findings::interface_ref(interface)
}

/// The device NetBox has at `port`'s cable and how its start script sets it up: a RouterOS
/// device with an IPv4 address in a network with the neighbor's, as the initial setup takes it
/// (`bootstrap::plans`).
fn setup_plan(
    neighbor: &DeviceAccess,
    port: &InterfaceAccess,
) -> Option<(DeviceAccess, autorun::Setup)> {
    // a device on the bench at this port (`bench`) before what NetBox has at its cable
    let on_bench = crate::device::bench::slots()
        .into_iter()
        .find(|(_, slot)| slot.bench == neighbor.id() && &*slot.port == port.name())
        .and_then(|(device, _)| neighbor.topology().get_device_by_id(&device));
    let far = match on_bench {
        Some(device) => device,
        None => {
            let far_port = port.connected_interfaces().first().cloned()?;
            far_port.device()?
        }
    };
    let far = Some(far).filter(DeviceAccess::has_routeros)?;
    let plan = bootstrap::plans(&far).ok()?.into_iter().find(|plan| {
        plan.neighbor_device().id() == neighbor.id() && &*plan.neighbor_port == port.name()
    })?;
    let credentials = bootstrap::credentials_of(&far).ok()?;
    let setup = autorun::Setup {
        identity: far.name().into(),
        user: credentials.user().into(),
        password: credentials.password().unwrap_or_default().into(),
        port: plan.setup.port.clone(),
        address: plan.setup.address,
    };
    Some((far, setup))
}

/// The provisioner's end of the tunnel is set up: the neighbor sends the port's frames from
/// `local` to `remote`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallPrepared {
    pub neighbor: Box<str>,
    pub port: Box<str>,
    pub vni: u32,
    pub local: Box<str>,
    pub remote: Box<str>,
    /// the version installed
    pub version: Box<str>,
    /// whether the port's PoE power cycling was switched off for the install
    pub poe_ping_off: bool,
}

/// The device is to boot from the network now: restarted by the neighbor's power cycle, or
/// by someone; for `wait` the job waits for its BOOTP request.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallRebooting {
    pub method: NetinstallReboot,
    pub wait: crate::graphql::scalars::ScalarDuration,
}

/// The first frame from `mac` came through the tunnel: what it was.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallHeard {
    pub mac: Box<str>,
    pub kind: Box<str>,
}

/// A BOOTP request: RouterBOOT's vendor class (option 60) and the architecture it means;
/// answered unless there is no kernel for it or another device is installing.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallBooting {
    pub mac: Box<str>,
    pub vendor_class: Option<Box<str>>,
    pub architecture: Option<BootArch>,
    pub answered: bool,
}

/// How a transfer stands.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum NetinstallTransferState {
    Started,
    Running,
    Done,
    /// the device stopped answering
    GaveUp,
    /// asked for a file there is none of
    Refused,
}

impl From<TransferState> for NetinstallTransferState {
    fn from(state: TransferState) -> Self {
        match state {
            TransferState::Started => NetinstallTransferState::Started,
            TransferState::Running => NetinstallTransferState::Running,
            TransferState::Done => NetinstallTransferState::Done,
            TransferState::GaveUp => NetinstallTransferState::GaveUp,
            TransferState::Refused => NetinstallTransferState::Refused,
        }
    }
}

/// A file going to the device: the boot kernel over TFTP (`tftp`, with the block size agreed
/// and the blocks sent again) or a package or the start script over Netinstall.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallTransfer {
    pub file: Box<str>,
    pub tftp: bool,
    pub state: NetinstallTransferState,
    pub bytes: ScalarU64,
    pub size: ScalarU64,
    pub block_size: Option<u32>,
    pub resent: u32,
}

/// The installing kernel asked for a server (`DSCV`): what the device says about itself, but
/// its license key.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallDiscovered {
    pub mac: Box<str>,
    pub board: Box<str>,
    pub architecture: Box<str>,
    pub kernel: Box<str>,
    pub software_id: Box<str>,
    pub storage: Option<ScalarU64>,
}

/// Something the server didn't expect: an installing kernel of another architecture, a
/// command out of order, a file asked for that isn't there, VXLAN from another address.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallUnexpected {
    pub what: Box<str>,
}

/// MikroTik wasn't reached for the newest release: the one in the store is installed (`store`).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallOffline {
    pub version: Box<str>,
    pub reason: Box<str>,
}

/// The device got everything and reboots into it.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallDone {
    pub mac: Box<str>,
    pub files: Vec<Box<str>>,
}

/// What went through the tunnel: datagrams received and sent, those of another VNI or not
/// VXLAN, frames from the device after its install (unanswered), and the frames kept for the
/// download.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallTraffic {
    pub received: ScalarU64,
    pub sent: ScalarU64,
    pub foreign: ScalarU64,
    pub after_install: u32,
    pub captured: u32,
}

/// What a Netinstall put on the neighbor is gone, but `left`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetinstallTornDown {
    pub left: Vec<Box<str>>,
    pub error: Option<crate::error_info::ErrorInfo>,
}

/// The neighbor running a Netinstall now, by name: one at a time.
static RUNNING: Mutex<Option<Box<str>>> = Mutex::new(None);

struct RunningGuard;

impl RunningGuard {
    fn take(neighbor: &str) -> Result<Self, Error> {
        let mut running = RUNNING.lock_anyway();
        if let Some(other) = running.as_ref() {
            return Err(Error::NetinstallBusy(other.clone()));
        }
        *running = Some(neighbor.into());
        Ok(RunningGuard)
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        *RUNNING.lock_anyway() = None;
    }
}

/// Whether a Netinstall can go through `port`: an Ethernet port with a factory name, which the
/// neighbor finds it by. `ports` offers what `check` takes.
fn goes_through(port: &InterfaceAccess) -> bool {
    port.is_ethernet_port() && port.external_port().is_some()
}

/// Checks before the job starts what can be checked without a device: the port, the setup
/// asked for, no other Netinstall.
pub fn check(
    neighbor: &DeviceAccess,
    port: &InterfaceAccess,
    input: &NetinstallInput,
) -> Result<(), Error> {
    if !goes_through(port) {
        return Err(Error::NetinstallSetup(
            format!("{} is no Ethernet port", port.name()).into(),
        ));
    }
    if input.config == NetinstallConfig::Netbox && setup_plan(neighbor, port).is_none() {
        return Err(Error::NetinstallNoSetup(port.name().into()));
    }
    if let Some(other) = RUNNING.lock_anyway().as_ref() {
        return Err(Error::NetinstallBusy(other.clone()));
    }
    Ok(())
}

/// The Netinstall of the device at `port` of `neighbor`, as `input` says.
pub async fn run(
    neighbor: DeviceAccess,
    port: InterfaceAccess,
    input: NetinstallInput,
    log: Log,
) -> Result<(), Error> {
    let _running = RunningGuard::take(neighbor.name())?;
    log.enter(NetinstallState::Reading);
    let factory = port
        .external_port()
        .map(|id| id.to_string())
        .ok_or_else(|| {
            Error::NetinstallSetup(format!("{} has no factory name", port.name()).into())
        })?;
    let setup = match input.config {
        NetinstallConfig::Netbox => Some(
            setup_plan(&neighbor, &port)
                .ok_or_else(|| Error::NetinstallNoSetup(port.name().into()))?,
        ),
        NetinstallConfig::Empty => None,
    };
    let far_device = port
        .connected_interfaces()
        .first()
        .and_then(InterfaceAccess::device)
        .filter(DeviceAccess::has_routeros);
    let link = connect_for_job(&neighbor, DeviceTarget::default(), &log).await?;
    let session = link.api().await?;
    let version = log
        .unless_cancelled(version_to_install(input.channel, &log))
        .await??;
    log.enter(NetinstallState::Downloading);
    let (images, _) = log.unless_cancelled(cache::images(&version)).await??;
    log.emit(PackageDownloaded {
        file: format!("netinstall-{version}.tar.gz").into(),
        bytes: images
            .images
            .values()
            .map(|image| image.len() as u64)
            .sum::<u64>()
            .into(),
    });
    // its own address: the VXLAN goes directly, never through the management proxy or a
    // tunnel; IPv4 first, as tried with netinstall-cli in the lab
    let local = neighbor
        .primary_ip_v4()
        .and_then(|address| address.addr())
        .or_else(|| neighbor.primary_ip())
        .ok_or_else(|| {
            Error::NetinstallSetup(format!("{} has no primary IP", neighbor.name()).into())
        })?;
    let udp_port = CONFIG.netinstall.port();
    // of the neighbor's family: a socket of both would see IPv4 as mapped IPv6 addresses
    let socket = UdpSocket::bind(SocketAddr::new(unspecified(local), udp_port))
        .await
        .map_err(|error| Error::NetinstallTunnel(format!("UDP port {udp_port}: {error}").into()))?;
    let remote = match CONFIG.netinstall.address {
        Some(address) if address.is_ipv4() != local.is_ipv4() => {
            return Err(Error::NetinstallTunnel(
                format!("netinstall.address {address} is not of the family of {local}").into(),
            ));
        }
        Some(address) => address,
        None => own_address(local, udp_port)?,
    };
    let suspended = match &far_device {
        Some(device) => {
            Watchers::of(device, true)
                .suspend(&log, NetinstallState::SuspendingWatchdogs)
                .await?
        }
        None => Vec::new(),
    };
    log.enter(NetinstallState::Preparing);
    let prepared = neighbor::prepare(&session, &factory, local, remote, udp_port).await;
    let result = match prepared {
        Ok(prepared) => {
            log.emit(NetinstallPrepared {
                neighbor: neighbor.name().into(),
                port: port.name().into(),
                vni: prepared.vni,
                local: SocketAddr::new(local, udp_port).to_string().into(),
                remote: SocketAddr::new(remote, udp_port).to_string().into(),
                version: version.to_string().into(),
                poe_ping_off: prepared.poe_ping_off,
            });
            let order = Order {
                socket,
                prepared: &prepared,
                session: &session,
                images,
                version: &version,
                input: &input,
                setup: setup.as_ref().map(|(_, setup)| setup),
                far_device: far_device.as_ref(),
                neighbor: neighbor.name(),
                log: &log,
            };
            let served = serve(order).await;
            log.enter(NetinstallState::TearingDown);
            tear_down(&neighbor, &session, &prepared, &log).await;
            served
        }
        Err(error) => Err(error),
    };
    restore_watchdogs(suspended, &log, NetinstallState::RestoringWatchdogs).await;
    result?;
    if let Some((device, _)) = &setup {
        log.enter(NetinstallState::WaitingForDevice);
        wait_for_device(device, &log).await?;
    }
    Ok(())
}

/// The address the provisioner sends from towards `towards`: its own as the neighbor sees it,
/// unless something between translates it (then `netinstall.address`).
fn own_address(towards: IpAddr, port: u16) -> Result<IpAddr, Error> {
    let probe = std::net::UdpSocket::bind(SocketAddr::new(unspecified(towards), 0))
        .and_then(|socket| {
            socket.connect(SocketAddr::new(towards, port))?;
            socket.local_addr()
        })
        .map_err(|error| {
            Error::NetinstallTunnel(format!("no own address towards {towards}: {error}").into())
        })?;
    Ok(probe.ip())
}

/// The unspecified address of `address`'s family.
fn unspecified(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(_) => IpAddr::from([0, 0, 0, 0]),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    }
}

/// Takes away what the job set up on the neighbor, over a new connection where the one it
/// had broke meanwhile; says what is left.
async fn tear_down(
    neighbor: &DeviceAccess,
    session: &Session,
    prepared: &neighbor::Prepared,
    log: &Log,
) {
    let script = neighbor::take_away(prepared);
    let mut outcome = neighbor::run_take_away(session, &script).await;
    let mut fresh = None;
    if outcome.is_err() {
        // the session may be gone after a long install: once more on a new one
        match connect_for_job(neighbor, DeviceTarget::default(), log).await {
            Ok(link) => match link.api().await {
                Ok(new) => {
                    outcome = neighbor::run_take_away(&new, &script).await;
                    fresh = Some(new);
                }
                Err(error) => outcome = Err(error),
            },
            Err(error) => outcome = Err(error),
        }
    }
    let reading = fresh.as_ref().unwrap_or(session);
    let left = neighbor::left(reading, prepared)
        .await
        .unwrap_or_else(|error| {
            warn!(
                "{}: what a Netinstall left not read: {error}",
                neighbor.name()
            );
            vec!["?".into()]
        });
    log.emit(NetinstallTornDown {
        left,
        error: outcome.err().as_ref().map(Into::into),
    });
}

/// What [`serve`] works with.
struct Order<'a> {
    socket: UdpSocket,
    prepared: &'a neighbor::Prepared,
    session: &'a Session,
    images: BootImages,
    version: &'a Version,
    input: &'a NetinstallInput,
    setup: Option<&'a autorun::Setup>,
    far_device: Option<&'a DeviceAccess>,
    neighbor: &'a str,
    log: &'a Log,
}

/// Restarts the device as asked and serves it through the tunnel until it got everything.
async fn serve(order: Order<'_>) -> Result<(), Error> {
    let Order {
        socket,
        prepared,
        session,
        images,
        version,
        input,
        setup,
        far_device,
        neighbor,
        log,
    } = order;
    let capture = capture::open(log.job_id().unwrap_or_default());
    let mut engine = Engine::new(images);
    let peer = SocketAddr::new(prepared.local, prepared.udp_port);
    let mut traffic = Traffic::default();
    log.enter(NetinstallState::Rebooting);
    let boot_wait = match input.reboot {
        NetinstallReboot::PowerCycle => {
            if !prepared.poe {
                return Err(Error::NetinstallNoPoe {
                    device: neighbor.into(),
                    port: prepared.port.clone(),
                });
            }
            act(
                session,
                &PowerCycle {
                    port: &prepared.port,
                    duration: POWER_OFF,
                },
            )
            .await?;
            BOOT_WAIT_POWER
        }
        NetinstallReboot::Manual => BOOT_WAIT_MANUAL,
    };
    log.emit(NetinstallRebooting {
        method: input.reboot,
        wait: boot_wait.into(),
    });
    log.enter(NetinstallState::WaitingForBoot);
    let started = Instant::now();
    let mut booted_at = None;
    let mut finished_at = None;
    // started at the BOOTP request, for the boot kernel's architecture: mostly the packages'
    // too, else downloaded anew once the installing kernel says (`DSCV`)
    let mut routeros: Option<(&str, JoinHandle<Result<protocol::File, Error>>)> = None;
    // the files once downloaded, from the task gathering them
    let (files_ready, mut files) = tokio::sync::mpsc::unbounded_channel();
    let mut gathering = false;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let mut buffer = vec![0u8; 4096];
    let mut shown = Stage::WaitingForBoot;
    let mut foreign_noted = false;
    // whatever it comes to, the frames counted are said (below)
    let outcome = loop {
        if let Err(error) = log.check() {
            break Err(error);
        }
        let now = Instant::now();
        let answers = tokio::select! {
            received = socket.recv_from(&mut buffer) => {
                let (length, from) = match received {
                    Ok(received) => received,
                    Err(error) => break Err(Error::NetinstallTunnel(error.to_string().into())),
                };
                let datagram = &buffer[..length];
                match wire::decapsulate(datagram) {
                    Some((vni, frame)) if vni == prepared.vni => {
                        traffic.received += 1;
                        if from.ip() != prepared.local && !foreign_noted {
                            foreign_noted = true;
                            log.emit(NetinstallUnexpected {
                                what: format!("VXLAN from {from}, not {peer}").into(),
                            });
                        }
                        capture.lock_anyway().record(frame);
                        engine.frame(frame, now)
                    }
                    _ => {
                        traffic.foreign += 1;
                        Vec::new()
                    }
                }
            }
            _ = tick.tick() => engine.tick(now),
            Some(done) = files.recv() => match done {
                Ok(done) => {
                    engine.set_files(done);
                    Vec::new()
                }
                Err(error) => break Err(error),
            }
        };
        let mut sent = Ok(());
        for answer in answers {
            capture.lock_anyway().record(&answer);
            sent = socket
                .send_to(&wire::encapsulate(prepared.vni, &answer), peer)
                .await
                .map(|_| ())
                .map_err(|error| Error::NetinstallTunnel(format!("to {peer}: {error}").into()));
            if sent.is_err() {
                break;
            }
            traffic.sent += 1;
        }
        if let Err(error) = sent {
            break Err(error);
        }
        for note in engine.take_notes() {
            match &note {
                Note::Booting {
                    answered: true,
                    arch: Some(arch),
                    ..
                } if routeros.is_none() && !gathering => {
                    let arch = arch.package_name();
                    let download = download(version.clone(), "routeros", arch, log.clone());
                    routeros = Some((arch, tokio::spawn(download)));
                }
                Note::Discovered { discovery, .. } if !gathering => {
                    let arch = image::package_arch(&discovery.arch)
                        .or_else(|| engine.arch().map(BootArch::package_name));
                    if let Some(arch) = arch {
                        let routeros = match routeros.take() {
                            Some((started, routeros)) if started == arch => routeros,
                            other => {
                                if let Some((_, other)) = other {
                                    other.abort();
                                }
                                let download =
                                    download(version.clone(), "routeros", arch, log.clone());
                                tokio::spawn(download)
                            }
                        };
                        let radio = match input.packages {
                            NetinstallPackages::RouterosOnly => None,
                            NetinstallPackages::Automatic => {
                                radio_package(far_device, &discovery.board)
                            }
                        };
                        let autorun = setup.map(autorun::script).unwrap_or_default();
                        gathering = true;
                        let gathered =
                            gather(routeros, radio, version.clone(), arch, autorun, log.clone());
                        let ready = files_ready.clone();
                        tokio::spawn(async move {
                            let _ = ready.send(gathered.await);
                        });
                    }
                }
                _ => {}
            }
            emit(&note, log);
        }
        if engine.stage != shown {
            shown = engine.stage;
            // a device whose installing kernel runs already (a job before stopped, Etherboot
            // by the reset button) asks per `DSCV` without BOOTP and TFTP: booted all the same
            if shown > Stage::WaitingForBoot && booted_at.is_none() {
                booted_at = Some(now);
            }
            match shown {
                Stage::Booting | Stage::Starting
                    if log.phase() == Some(NetinstallState::WaitingForBoot.into()) =>
                {
                    log.enter(NetinstallState::Booting);
                }
                Stage::WaitingForPackages | Stage::Installing
                    if log.phase() != Some(NetinstallState::Installing.into()) =>
                {
                    log.enter(NetinstallState::Installing);
                }
                Stage::Done => finished_at = Some(now),
                _ => {}
            }
        }
        if finished_at.is_some_and(|at| now.duration_since(at) > AFTER_TERM) {
            break Ok(());
        }
        let silent = engine
            .silent_for(now)
            .is_some_and(|silent| silent > SILENT_AT_MOST);
        let timed_out = match booted_at {
            None => now.duration_since(started) > boot_wait,
            Some(at) => silent || now.duration_since(at) > INSTALL_AT_MOST,
        };
        if timed_out {
            break Err(Error::NetinstallTimeout {
                stage: format!("{:?}", engine.stage).into(),
                received: traffic.received,
            });
        }
    };
    traffic.emit(&engine, &capture, log);
    outcome?;
    let mac = engine
        .device()
        .map(|mac| wire::mac_text(&mac))
        .unwrap_or_default();
    info!(
        "{neighbor}: Netinstall of {mac} through {} done",
        prepared.port
    );
    log.emit(NetinstallDone {
        mac: mac.into(),
        files: engine_files(&engine),
    });
    Ok(())
}

fn engine_files(engine: &Engine) -> Vec<Box<str>> {
    engine.file_names().into_iter().map(Box::from).collect()
}

#[derive(Default)]
struct Traffic {
    received: u64,
    sent: u64,
    foreign: u64,
}

impl Traffic {
    fn emit(&self, engine: &Engine, capture: &Arc<Mutex<capture::Capture>>, log: &Log) {
        log.emit(NetinstallTraffic {
            received: self.received.into(),
            sent: self.sent.into(),
            foreign: self.foreign.into(),
            after_install: engine.ignored_after,
            captured: u32::try_from(capture.lock_anyway().frames()).unwrap_or(u32::MAX),
        });
    }
}

/// The radio package for the device: what NetBox uses there, else what the board has.
fn radio_package(far_device: Option<&DeviceAccess>, board: &str) -> Option<&'static str> {
    match far_device {
        Some(device) => needed_radio_package(device, board.as_bytes()),
        None => hw_facts::radio_package(board.as_bytes()),
    }
    .map(|package| package.name())
}

/// Downloads `package` of `version` for `arch` (`smips`), unless it's kept from before.
async fn download(
    version: Version,
    package: &'static str,
    arch: &'static str,
    log: Log,
) -> Result<protocol::File, Error> {
    let name = format!("{package}-{version}-{arch}.npk");
    let (data, _) = cache::package(&version, &name).await?;
    log.emit(PackageDownloaded {
        file: name.clone().into(),
        bytes: (data.len() as u64).into(),
    });
    Ok(protocol::File { name, data })
}

/// The files to install: `routeros`, the radio package, the start script.
async fn gather(
    routeros: JoinHandle<Result<protocol::File, Error>>,
    radio: Option<&'static str>,
    version: Version,
    arch: &'static str,
    autorun: String,
    log: Log,
) -> Result<Vec<protocol::File>, Error> {
    let mut files = vec![
        routeros
            .await
            .map_err(|error| Error::NetinstallImage(error.to_string().into()))??,
    ];
    if let Some(radio) = radio {
        files.push(download(version, radio, arch, log).await?);
    }
    files.push(protocol::File {
        name: "autorun.scr".into(),
        data: Arc::from(autorun.into_bytes()),
    });
    Ok(files)
}

/// The job's event of `note`.
fn emit(note: &Note, log: &Log) {
    match note {
        Note::Heard { source, kind } => log.emit(NetinstallHeard {
            mac: wire::mac_text(source).into(),
            kind: kind.as_str().into(),
        }),
        Note::Booting {
            mac,
            vendor_class,
            arch,
            answered,
        } => log.emit(NetinstallBooting {
            mac: wire::mac_text(mac).into(),
            vendor_class: vendor_class.as_deref().map(Into::into),
            architecture: *arch,
            answered: *answered,
        }),
        Note::Image {
            state,
            bytes,
            size,
            block_size,
            resent,
        } => log.emit(NetinstallTransfer {
            file: bootp::BOOT_FILE.into(),
            tftp: true,
            state: (*state).into(),
            bytes: (*bytes).into(),
            size: (*size).into(),
            block_size: block_size.map(u32::from),
            resent: *resent,
        }),
        Note::Discovered { mac, discovery } => log.emit(NetinstallDiscovered {
            mac: wire::mac_text(mac).into(),
            board: discovery.board.as_str().into(),
            architecture: discovery.arch.as_str().into(),
            kernel: discovery.kernel.as_str().into(),
            software_id: discovery.software_id.as_str().into(),
            storage: discovery.storage.map(Into::into),
        }),
        Note::WrongArch { installer, booted } => log.emit(NetinstallUnexpected {
            what: format!(
                "installing kernel {installer}, booted as {}",
                booted.package_name()
            )
            .into(),
        }),
        Note::File {
            name,
            state,
            sent,
            size,
        } => log.emit(NetinstallTransfer {
            file: name.as_str().into(),
            tftp: false,
            state: (*state).into(),
            bytes: (*sent).into(),
            size: (*size).into(),
            block_size: None,
            resent: 0,
        }),
        Note::Finished => {}
        Note::Unexpected(what) => log.emit(NetinstallUnexpected {
            what: what.as_str().into(),
        }),
    }
}

/// Waits until the device answers after its first boot (`Connected`): at its address on the
/// cable through the neighbor, as after the initial setup (`DeviceAccess::connect` falls back
/// to it).
async fn wait_for_device(device: &DeviceAccess, log: &Log) -> Result<(), Error> {
    let deadline = Instant::now() + crate::device::reboot::REBOOT_TIMEOUT;
    loop {
        let tried = log
            .unless_cancelled(tokio::time::timeout(
                Duration::from_secs(30),
                device.connect(DeviceTarget::default()),
            ))
            .await?;
        if let Ok(Ok(Some(link))) = tried {
            log.emit(link.connected_device());
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(Error::NotBackAfterReboot);
        }
        log.unless_cancelled(tokio::time::sleep(Duration::from_secs(10)))
            .await?;
    }
}

/// The download of a job's capture.
pub fn capture_of(job: u32) -> Option<Vec<u8>> {
    capture::of(job).map(|capture| capture.lock_anyway().pcap())
}

/// How long MikroTik gets to name the newest release before the store's is taken.
const ASK_NEWEST: Duration = Duration::from_secs(20);

/// The release to install: the channel's newest, from MikroTik; without the internet the one
/// in the store, said in the job (`NetinstallOffline`).
async fn version_to_install(channel: Channel, log: &Log) -> Result<Version, Error> {
    let error = match tokio::time::timeout(ASK_NEWEST, update::newest(7, channel)).await {
        Ok(Ok(version)) => return Ok(version),
        Ok(Err(error)) => error,
        Err(_) => Error::NetinstallImage(
            format!("MikroTik didn't answer in {} s", ASK_NEWEST.as_secs()).into(),
        ),
    };
    let Some(version) = store::version(channel) else {
        return Err(error);
    };
    log.emit(NetinstallOffline {
        version: version.to_string().into(),
        reason: error.to_string().into(),
    });
    Ok(version)
}

/// The port of `neighbor` with NetBox id `interface`.
pub fn port_of(neighbor: &DeviceAccess, interface: u32) -> Option<InterfaceAccess> {
    neighbor
        .interfaces()
        .iter()
        .find(|port| port.id().0 == interface)
        .cloned()
}
