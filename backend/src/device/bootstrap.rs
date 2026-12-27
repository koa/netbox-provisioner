//! Scope: The initial setup of a device not reachable over IP, from a neighbor over mac-telnet; not
//! the config applied after it (`ros`).
//!
//! Initial setup of a device that can't be reached over IP yet (factory settings, or not
//! configured for its place in the network): a neighbor that is already reachable opens a
//! `/tool mac-telnet` session to the device, logs in (setting the password from the device's
//! credentials when RouterOS asks for a new one) and puts the NetBox address of the cabled port
//! on it. From then on the device is reached over that address and configured by the normal
//! apply.
//!
//! NetBox doesn't know MAC addresses: which physical device gets the NetBox device's config is
//! chosen by the operator, from what the neighbor discovers on its port ([`Discovered`], MNDP;
//! a factory bridge announces, and answers mac-telnet on, the bridge's own MAC) or typed in.
//!
//! The API can't do this: `/tool/mac-telnet` there takes a host but gives no interactive
//! session, so it runs on the neighbor's console over SSH ([`Terminal`]).
use crate::{
    Error,
    config::{CONFIG, MikrotikCredentials},
    device::{
        Credentials, Path, connect, connect_reader, direct, proxied_stream,
        terminal::{LOGIN_FLAGS, Terminal, TerminalError, Tunnel},
        update, wrong_device,
    },
    device_state::BootstrapState,
    error_info::ApiError,
    facts::Freshness,
    graphql::scalars::{ScalarDuration, ScalarMac},
    job::Log,
    topology::access::{device::DeviceAccess, interface::InterfaceAccess},
};
use async_graphql::{ComplexObject, SimpleObject, futures_util::future::join_all};
use ipnet::IpNet;
use log::{info, warn};
use mikrotik_model::{
    MacAddress,
    command::Reads,
    model::{
        InterfaceEthernet, IpNeighborState, IpSshCfg, IpSshForwardingEnabled, SystemIdentityCfg,
    },
    resource::{SingleResource, collect_resource},
    value::RosValue,
};
use std::{collections::HashSet, net::IpAddr, str::FromStr, time::Duration};
use tokio::time::{Instant, sleep, timeout};

/// Why a device has no way to its initial setup (`Error::NoBootstrapPath`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootstrapObstacle {
    /// no port with an IPv4 address in NetBox, on the port or its bridge
    NoIpv4Port,
    /// no cable from such a port to a device the provisioner reaches, in the same network
    NoReachableNeighbor,
}

impl BootstrapObstacle {
    /// its name in the `obstacle` param
    pub(crate) fn code(self) -> &'static str {
        match self {
            BootstrapObstacle::NoIpv4Port => "NO_IPV4_PORT",
            BootstrapObstacle::NoReachableNeighbor => "NO_REACHABLE_NEIGHBOR",
        }
    }
}

impl std::fmt::Display for BootstrapObstacle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BootstrapObstacle::NoIpv4Port => "no port with an IPv4 address in NetBox",
            BootstrapObstacle::NoReachableNeighbor => {
                "no cable from a port with IPv4 address to a reachable device"
            }
        })
    }
}

/// Marks what the setup added besides the address, so it can be told apart on the device.
const COMMENT: &str = "netbox-provisioner setup";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// For the whole login and setup over mac-telnet, sessions that end early tried again.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(120);
/// For the next prompt of a login: RouterOS answers within seconds, or the client hangs.
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(20);
/// For a command in a mac-telnet session. A session that hangs ends by itself (`/tool
/// mac-telnet` prints [`SESSION_ENDED`] after about 20 s on CHR), so this only notices one
/// that never ends.
const SESSION_TIMEOUT: Duration = Duration::from_secs(60);

/// How [`bootstrap`] would reach a device.
#[derive(Clone, SimpleObject)]
#[graphql(complex)]
pub struct BootstrapPlan {
    /// the device that runs `/tool mac-telnet`
    pub neighbor: String,
    /// its port the cable starts at
    pub neighbor_port: Box<str>,
    #[graphql(skip)]
    pub setup: MacTelnetSetup,
    #[graphql(skip)]
    neighbor_device: DeviceAccess,
    /// where the neighbor is reached (over SSH)
    #[graphql(skip)]
    pub(crate) neighbor_address: IpAddr,
}

impl BootstrapPlan {
    /// The device running `/tool mac-telnet`: busy for the setup's length.
    pub fn neighbor_device(&self) -> &DeviceAccess {
        &self.neighbor_device
    }
}

#[ComplexObject]
impl BootstrapPlan {
    /// the port of the device being set up, by its factory name
    async fn port(&self) -> &str {
        &self.setup.port
    }
    /// what that port gets, from NetBox
    async fn address(&self) -> String {
        self.setup.address.to_string()
    }
    /// What the neighbor discovers on its port (`/ip/neighbor`), the candidates to set up. Over
    /// a bridge (a radio link) that includes devices further away.
    async fn discovered(&self) -> Result<Vec<Discovered>, ApiError> {
        Ok(discover(self).await?)
    }
}

/// How old what the neighbor sees on its port may be for the device page: RouterOS announces
/// itself every 30 to 60 s, a device plugged in shows up within that anyway.
const DISCOVERED_AGE: Duration = Duration::from_secs(10);
/// How old the neighbor's port names may be: only an apply on the neighbor changes them, and
/// that drops them (`facts::invalidate`).
const PORT_NAMES_AGE: Duration = Duration::from_secs(10 * 60);

/// A device the neighbor sees on its port.
#[derive(Clone, Debug, SimpleObject)]
pub struct Discovered {
    pub mac: ScalarMac,
    pub identity: Box<str>,
    pub board: Box<str>,
    pub version: Box<str>,
    /// the port as the neighbor names it (`ether2,bridge` behind a bridge)
    pub interface: Box<str>,
}

/// What [`set_up`] does over a neighbor's console.
#[derive(Clone, Debug)]
pub struct MacTelnetSetup {
    /// tried in this order, at least one; empty in a [`plan`] until the operator picks the device
    pub macs: Box<[MacAddress]>,
    /// factory name of the port the MAC belongs to
    pub port: Box<str>,
    /// address the port gets
    pub address: IpNet,
    /// NetBox has the address on the port's bridge: it goes on the bridge the port is in on the
    /// device (or, if the port is in none, the bridge that answered mac-telnet, and the port
    /// back into it) instead of on the port taken out of its bridge. A bridge carrying a radio
    /// link stays whole that way.
    pub on_bridge: bool,
    /// the neighbor's address on the same cable: the provisioner's connections to the device
    /// come from there (through an SSH tunnel to the neighbor, see [`tunnel`]), so a factory
    /// firewall lets it through and the device needs no route
    pub neighbor_address: IpAddr,
    /// the neighbor's port to the device as the neighbor names it, set by [`bootstrap`]:
    /// `/tool mac-telnet` is tried with it as `interface` and without (see [`log_in`])
    pub neighbor_port: Option<String>,
}

/// The setup logs in on `neighbor`'s console and opens MAC-telnet on `neighbor_port` to the
/// device with one of `macs`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct SetupStarted {
    pub neighbor: Box<str>,
    pub neighbor_port: Box<str>,
    pub macs: Box<[Box<str>]>,
}

/// The console session is over; the setup waits up to `timeout` for the device's API at
/// `address`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct WaitingForApi {
    pub address: Box<str>,
    pub timeout: ScalarDuration,
}

/// The device answers the API at `address`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct SetupDone {
    pub address: Box<str>,
}

/// How long the device may take to answer the API after the setup.
const API_TIMEOUT: Duration = Duration::from_secs(30);

impl BootstrapPlan {
    pub fn port_address(&self) -> IpAddr {
        self.setup.address.addr()
    }
}

/// Finds a cabled port of `device` with an IPv4 address in NetBox (on the port, or on the bridge
/// it is a port of) whose far end is on a device that should be reachable (the management
/// proxy or a device with a primary IP; [`working_plan`] checks) and has an address in the same
/// subnet. The address goes
/// on the port itself for the setup; the apply moves it where NetBox has it.
pub fn plan(device: &DeviceAccess) -> Result<BootstrapPlan, Error> {
    Ok(plans(device)?.swap_remove(0))
}

/// The first of [`plans`] whose neighbor logs in over the API, tried all at once: NetBox may
/// give a neighbor a primary IP it can't be reached at (sat-switch's plan went over groove-38,
/// behind it and not set up itself, rather than over 1og-sw2). With none answering, the first
/// still, whose discovery tells why.
pub async fn working_plan(device: &DeviceAccess) -> Result<BootstrapPlan, Error> {
    let mut plans = plans(device)?;
    // the neighbor's login as a fact: what its own page or a page before found out
    let answers = join_all(plans.iter().map(|plan| async move {
        let Some(name) = plan.neighbor_device.credentials() else {
            return false;
        };
        let credentials = Credentials::Named(name.into());
        let login = crate::device::login(
            &plan.neighbor_device,
            plan.neighbor_address,
            &Path::Routed,
            &credentials,
        );
        login.await.value.is_ok()
    }))
    .await;
    let index = answers.iter().position(|answered| *answered).unwrap_or(0);
    Ok(plans.swap_remove(index))
}

/// Every [`plan`] of `device`, the one from the management proxy's device first: that one is
/// reachable whatever the network does, while another neighbor may be cut off itself (an MTU
/// change breaks OSPF until both ends of a link have it).
pub fn plans(device: &DeviceAccess) -> Result<Vec<BootstrapPlan>, Error> {
    let no_path = |reason| Error::NoBootstrapPath(device.name().into(), reason);
    let mut reason = BootstrapObstacle::NoIpv4Port;
    let mut plans = Vec::new();
    for port in device.interfaces() {
        let (port_address, on_bridge) = match ipv4(&port) {
            Some(address) => (address, false),
            None => match port.bridge().and_then(|b| ipv4(&b)) {
                Some(address) => (address, true),
                None => continue,
            },
        };
        reason = BootstrapObstacle::NoReachableNeighbor;
        for far in port.connected_interfaces() {
            let Some(neighbor) = far.device() else {
                continue;
            };
            let Some(neighbor_address) = reachable_address(&neighbor) else {
                continue;
            };
            let Some(neighbor_port_address) = ipv4(&far)
                .filter(|a| a.network() == port_address.network())
                .map(|a| a.addr())
            else {
                continue;
            };
            let Some(factory_name) = port.external_port() else {
                continue;
            };
            plans.push(BootstrapPlan {
                neighbor: neighbor.name().into(),
                neighbor_port: far.name().into(),
                setup: MacTelnetSetup {
                    macs: Box::new([]),
                    port: factory_name.to_string().into(),
                    address: port_address,
                    on_bridge,
                    neighbor_address: neighbor_port_address,
                    neighbor_port: None,
                },
                neighbor_device: neighbor,
                neighbor_address,
            });
        }
    }
    let bench = bench_plan(device);
    if plans.is_empty() && bench.is_none() {
        return Err(no_path(reason));
    }
    let proxy = CONFIG
        .management_proxy
        .as_ref()
        .map(|proxy| proxy.device.as_ref());
    plans.sort_by_key(|plan| proxy != Some(plan.neighbor.as_str()));
    // on the bench, it hangs there and nowhere else
    if let Some(bench) = bench {
        plans.insert(0, bench);
    }
    Ok(plans)
}

/// The way to `device` while it is on the bench (`bench`): from the bench's port in its
/// network, onto the device's `ether1` (the port it is plugged in at, its PoE input on most
/// boards), else its Ethernet port NetBox has in a bridge, else its first one.
fn bench_plan(device: &DeviceAccess) -> Option<BootstrapPlan> {
    let slot = super::bench::slot_of(device)?;
    let neighbor_address = reachable_address(&slot.bench)?;
    let interfaces = device.interfaces();
    let ports = interfaces
        .iter()
        .filter(|port| port.is_ethernet() && port.external_port().is_some());
    let port = ports
        .clone()
        .find(|port| {
            port.external_port()
                .is_some_and(|id| id.to_string() == "ether1")
        })
        .or_else(|| ports.clone().find(|port| port.bridge().is_some()))
        .or_else(|| ports.clone().next())?;
    Some(BootstrapPlan {
        neighbor: slot.bench.name().into(),
        neighbor_port: slot.port.name().into(),
        setup: MacTelnetSetup {
            macs: Box::new([]),
            port: port.external_port()?.to_string().into(),
            address: IpNet::V4(slot.net.device_address()),
            on_bridge: false,
            neighbor_address: IpAddr::V4(slot.net.bench_address().addr()),
            neighbor_port: None,
        },
        neighbor_device: slot.bench,
        neighbor_address,
    })
}

/// Whether `plan` goes over the bench (`bench`): the device on it is reached only so.
pub fn over_bench(plan: &BootstrapPlan) -> bool {
    matches!(plan.setup.address, IpNet::V4(net) if super::bench::is_bench_address(&net))
}

/// What the bench sees at its `port` (`/ip/neighbor`), as the setup's plan shows it.
pub async fn seen_at(port: &InterfaceAccess) -> Result<Vec<Discovered>, Error> {
    let bench = port
        .device()
        .ok_or_else(|| Error::BenchPortUnknown(port.name().into()))?;
    let neighbor_address =
        reachable_address(&bench).ok_or_else(|| Error::BenchPortUnknown(port.name().into()))?;
    let plan = BootstrapPlan {
        neighbor: bench.name().into(),
        neighbor_port: port.name().into(),
        setup: MacTelnetSetup {
            macs: Box::new([]),
            port: "ether1".into(),
            address: IpNet::V4(ipnet::Ipv4Net::default()),
            on_bridge: false,
            neighbor_address,
            neighbor_port: None,
        },
        neighbor_device: bench,
        neighbor_address,
    };
    discover(&plan).await
}

/// The first IPv4 address NetBox has on `port`.
fn ipv4(port: &InterfaceAccess) -> Option<IpNet> {
    port.ips()
        .iter()
        .filter_map(|ip| ip.net())
        .find(|net| net.addr().is_ipv4())
}

/// Where `device` is reached: the management proxy's device directly at the proxy's address
/// (its primary IP may only be reachable through its own proxy), any other at its primary IP.
pub fn reachable_address(device: &DeviceAccess) -> Option<IpAddr> {
    match &CONFIG.management_proxy {
        Some(proxy) if proxy.device.as_ref() == device.name() => Some(proxy.address.ip()),
        _ => device.primary_ip(),
    }
}

async fn discover(plan: &BootstrapPlan) -> Result<Vec<Discovered>, Error> {
    let credentials = neighbor_credentials(plan)?;
    // the login shared with the pages (`device::login`)
    let neighbor = crate::device::login(
        &plan.neighbor_device,
        plan.neighbor_address,
        &Path::Routed,
        &credentials,
    )
    .await
    .result()?
    .client
    .clone();
    // NetBox has the factory name, `/ip/neighbor` the one the provisioner gave the port
    let mut names = vec![plan.neighbor_port.to_string()];
    let port_names = neighbor.at(Freshness::MaxAge(PORT_NAMES_AGE));
    names.extend(port_name(&port_names, &plan.neighbor_port).await?);
    let seen = neighbor.at(Freshness::MaxAge(DISCOVERED_AGE));
    let mut found = Vec::new();
    for seen in collect_resource::<IpNeighborState>(&seen).await?.iter() {
        let interface = seen.interface.to_string();
        let Some(mac) = seen
            .mac_address
            .as_ref()
            .and_then(|mac| MacAddress::from_str(&mac.to_string()).ok())
        else {
            continue;
        };
        if !interface.split(',').any(|i| names.iter().any(|n| n == i)) {
            continue;
        }
        let text = |value: Option<&mikrotik_model::ascii::AsciiString>| -> Box<str> {
            value.map(ToString::to_string).unwrap_or_default().into()
        };
        found.push(Discovered {
            mac: mac.into(),
            identity: text(seen.identity.as_ref()),
            board: text(seen.board.as_ref()),
            version: text(seen.version.as_ref()),
            interface: interface.into(),
        });
    }
    Ok(found)
}

/// Checks that the neighbor forwards the connections to the device (see [`tunnel`]) and
/// returns what it calls its port to the device, NetBox' name when that can't be read. Before
/// the console session, so a neighbor without forwarding leaves the device untouched.
async fn check_neighbor(plan: &BootstrapPlan) -> Result<String, Error> {
    let credentials = neighbor_credentials(plan)?;
    let neighbor = match connect_reader(
        &plan.neighbor_device,
        plan.neighbor_address,
        &Path::Routed,
        &credentials,
    )
    .await
    {
        Ok(neighbor) => neighbor,
        Err(error) => {
            warn!("cannot check {} over the API: {error}", plan.neighbor);
            // the name found out lately, e.g. while the page looked for the device
            let known = crate::device::access::Reader::stored(
                plan.neighbor_device.id(),
                &credentials.fact_key(),
            );
            return Ok(port_name(&known, &plan.neighbor_port)
                .await
                .ok()
                .flatten()
                .unwrap_or_else(|| plan.neighbor_port.to_string()));
        }
    };
    // RouterOS never answers a forward it doesn't allow, the tunnel would only time out
    if let Some(ssh) = IpSshCfg::fetch(&neighbor).await?
        && !matches!(
            ssh.forwarding_enabled,
            IpSshForwardingEnabled::Local | IpSshForwardingEnabled::Both
        )
    {
        return Err(Error::NeighborNoForwarding(
            plan.neighbor.as_str().into(),
            String::from_utf8_lossy(&ssh.forwarding_enabled.encode_ros()).into(),
        ));
    }
    // the name the page found out lately, else asked
    let port_names = neighbor.at(Freshness::MaxAge(PORT_NAMES_AGE));
    Ok(match port_name(&port_names, &plan.neighbor_port).await {
        Ok(name) => name.unwrap_or_else(|| plan.neighbor_port.to_string()),
        Err(error) => {
            warn!("cannot read the port names of {}: {error}", plan.neighbor);
            plan.neighbor_port.to_string()
        }
    })
}

fn neighbor_credentials(plan: &BootstrapPlan) -> Result<Credentials, Error> {
    Ok(Credentials::Named(
        plan.neighbor_device
            .credentials()
            .ok_or(Error::MissingCredentials)?
            .into(),
    ))
}

/// The name the neighbor gives its Ethernet port with the factory name `factory_name`, if it
/// has one.
pub(crate) async fn port_name(
    neighbor: &impl Reads,
    factory_name: &str,
) -> Result<Option<String>, Error> {
    Ok(collect_resource::<InterfaceEthernet>(neighbor)
        .await?
        .iter()
        .find(|port| *port.status.default_name.0 == *factory_name.as_bytes())
        .map(|port| port.cfg.name.to_string()))
}

/// The MACs to try, for messages.
fn macs(macs: &[MacAddress]) -> String {
    macs.iter()
        .map(MacAddress::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn credentials_of(device: &DeviceAccess) -> Result<&'static MikrotikCredentials, Error> {
    device
        .credentials()
        .and_then(|name| CONFIG.mikrotik_credentials.get(name))
        .ok_or(Error::MissingCredentials)
}

/// Sets `device` up along `plan`, the console session going to `log` as it comes (passwords
/// replaced by `***`). `plan.setup.macs` is the device chosen by the operator. Cancelled, it
/// stops before the console session or while it waits for the API, not within the session.
/// Writes without asking for `allow_apply`, that is up to the caller (`WritesAllowed`).
pub async fn bootstrap(
    device: &DeviceAccess,
    plan: &BootstrapPlan,
    reset: bool,
    log: &Log,
) -> Result<(), Error> {
    let target = credentials_of(device)?;
    let neighbor = credentials_of(&plan.neighbor_device)?;
    let user = target.user();
    let password = target.password().unwrap_or_default();
    info!(
        "setting up {} from {} {} over mac-telnet to {}",
        device.name(),
        plan.neighbor,
        plan.neighbor_port,
        macs(&plan.setup.macs)
    );
    log.enter(BootstrapState::CheckingNeighbor);
    log.check()?;
    let mut setup = plan.setup.clone();
    setup.neighbor_port = Some(check_neighbor(plan).await?);
    log.enter(BootstrapState::Console);
    log.emit(SetupStarted {
        neighbor: plan.neighbor.as_str().into(),
        neighbor_port: plan.neighbor_port.clone(),
        macs: plan
            .setup
            .macs
            .iter()
            .map(|mac| mac.to_string().into())
            .collect(),
    });
    let mut terminal = neighbor_login(plan, neighbor, Some(log), |password| async move {
        Ok(match proxied_stream(plan.neighbor_address, 22).await? {
            Some(stream) => {
                Terminal::connect_with_stream(stream, neighbor.user(), password).await?
            }
            None => {
                Terminal::connect(direct(plan.neighbor_address, 22), neighbor.user(), password)
                    .await?
            }
        })
    })
    .await?;
    terminal.hide(password);
    terminal.stream_to(log);
    let result = set_up_with(
        &mut terminal,
        &setup,
        user,
        password,
        target.previous_password(),
        reset.then_some(device.name()),
    )
    .await;
    terminal.close().await;
    if let Err(error) = &result {
        warn!("setup of {} failed: {error}", device.name());
    }
    result?;
    let address = plan.port_address();
    log.enter(BootstrapState::WaitingForApi);
    // after a factory reset the device boots first, then its start script waits for its port
    let within = if reset {
        crate::device::reboot::REBOOT_TIMEOUT
    } else {
        API_TIMEOUT
    };
    log.emit(WaitingForApi {
        address: address.to_string().into(),
        timeout: within.into(),
    });
    log.unless_cancelled(wait_for_api(device, address, plan, within))
        .await??;
    log.emit(SetupDone {
        address: address.to_string().into(),
    });
    Ok(())
}

/// An SSH tunnel to `plan`'s neighbor, which makes the connections to the device it sets up:
/// from its own address on their cable, so the device needs no route back to the provisioner
/// before its first apply brings OSPF. Needs `/ip ssh forwarding-enabled=local` on the neighbor,
/// which every generated config has.
pub async fn tunnel(plan: &BootstrapPlan) -> Result<Tunnel, Error> {
    let neighbor = credentials_of(&plan.neighbor_device)?;
    neighbor_login(plan, neighbor, None, |password| async move {
        Ok(match proxied_stream(plan.neighbor_address, 22).await? {
            Some(stream) => Tunnel::connect_with_stream(stream, neighbor.user(), password).await?,
            None => {
                // without a limit, Linux gives up on an unanswered connect after about 2 min: an
                // apply's checks of a device behind a radio link that was down came that rarely
                let stream = timeout(
                    super::OPEN_TIMEOUT,
                    tokio::net::TcpStream::connect(direct(plan.neighbor_address, 22)),
                )
                .await
                .map_err(|_| Error::Timeout(plan.neighbor_address))?
                .map_err(|e| TerminalError::Ssh(e.into()))?;
                Tunnel::connect_with_stream(stream, neighbor.user(), password).await?
            }
        })
    })
    .await
}

/// Logs in over SSH on `plan`'s neighbor with `login`, given the password of `neighbor`, the
/// previous one where that is refused (A9). Refused, with the password login switched on over
/// the neighbor's API when its user has SSH keys (sat-switch, 7.23.8), once more, and back right
/// after: RouterOS keeps a session that is up, its forwards too (CHR 7.24.5). Only then, since
/// the API on the way through the management proxy can take long: each try of [`wait_for_api`]
/// opens a tunnel.
async fn neighbor_login<T, F>(
    plan: &BootstrapPlan,
    neighbor: &'static MikrotikCredentials,
    log: Option<&Log>,
    login: impl Fn(Option<&'static str>) -> F,
) -> Result<T, Error>
where
    F: Future<Output = Result<T, Error>>,
{
    let login = || with_any_password(neighbor, &login);
    let refused = match login().await {
        Err(Error::Terminal(TerminalError::LoginRefused(user))) => user,
        result => return result,
    };
    let credentials = Credentials::Named(
        plan.neighbor_device
            .credentials()
            .ok_or(Error::MissingCredentials)?
            .into(),
    );
    let api = connect(
        &plan.neighbor_device,
        plan.neighbor_address,
        &Path::Routed,
        &credentials,
    )
    .await?;
    let Some(relaxed) = update::allow_password_login(&api, log).await? else {
        return Err(TerminalError::LoginRefused(refused).into());
    };
    let result = login().await;
    if let Err(error) = &result {
        warn!(
            "ssh login on {} with the password login on: {error}",
            plan.neighbor
        );
    }
    if let Err(error) = update::restore_password_login(&api, Some(relaxed), log).await {
        warn!("ssh settings of {} not put back: {error}", plan.neighbor);
    }
    result
}

/// `login` with the current password of `credentials`, refused with the previous one, if any.
async fn with_any_password<T, F>(
    credentials: &'static MikrotikCredentials,
    login: impl Fn(Option<&'static str>) -> F,
) -> Result<T, Error>
where
    F: Future<Output = Result<T, Error>>,
{
    match (
        login(credentials.password()).await,
        credentials.previous_password(),
    ) {
        (Err(Error::Terminal(TerminalError::LoginRefused(_))), Some(previous)) => {
            login(Some(previous)).await
        }
        (result, _) => result,
    }
}

/// How a [`login`] ended.
enum Login {
    Done(LoggedIn),
    /// RouterOS said the credentials are wrong (also when the device answered too late)
    Refused,
    /// the session ended without an answer to the login
    Undecided,
}

/// What the device is logged in with after [`login`].
enum LoggedIn {
    /// the password from the credentials (set at RouterOS' request, or already in place)
    WithPassword,
    /// with an empty password and nobody asked for a new one (older RouterOS)
    WithoutPassword,
}

/// A login on the console ([`log_in`]).
struct ConsoleLogin<'a> {
    /// who logged in
    user: &'a str,
    how: LoggedIn,
    /// the MAC that answered
    mac: &'a MacAddress,
    /// with the factory settings
    factory: bool,
}

/// Logs in to the device at one of `setup.macs` from the neighbor's console `terminal` (factory
/// settings, or else `user` with `password`), makes sure `user` has `password` and gives the
/// port its address. Back at the neighbor's prompt afterwards.
pub async fn set_up(
    terminal: &mut Terminal,
    setup: &MacTelnetSetup,
    user: &str,
    password: &str,
    previous: Option<&str>,
) -> Result<(), Error> {
    set_up_with(terminal, setup, user, password, previous, None).await
}

/// [`set_up`], or with `reset` (the identity the device gets) its factory reset instead: the
/// device is set back with no default configuration and runs the start script a Netinstall
/// gives (`netinstall::autorun`) once it is up again, which sets up what [`set_up`] would.
pub async fn set_up_with(
    terminal: &mut Terminal,
    setup: &MacTelnetSetup,
    user: &str,
    password: &str,
    previous: Option<&str>,
    reset: Option<&str>,
) -> Result<(), Error> {
    // When the mac-telnet session ends early (the device reboots, a bridge change cuts it), the
    // next lines land on the neighbor's own console. Each command is guarded by a global set
    // only on the neighbor (globals are per device), so there it does nothing.
    terminal
        .run(&format!(":global {NEIGHBOR_MARK} true"), COMMAND_TIMEOUT)
        .await?;
    let result = set_up_marked(terminal, setup, user, password, previous, reset).await;
    if let Err(error) = terminal
        .run(
            &format!("/system script environment remove [find name=\"{NEIGHBOR_MARK}\"]"),
            COMMAND_TIMEOUT,
        )
        .await
    {
        warn!("{NEIGHBOR_MARK} stays on the neighbor: {error}");
    }
    result
}

/// Set on the neighbor's console while [`set_up`] runs.
const NEIGHBOR_MARK: &str = "netboxProvisionerNeighbor";

/// `command`, run only where [`NEIGHBOR_MARK`] isn't set.
fn off_the_neighbor(command: &str) -> String {
    format!(
        "{{:global {NEIGHBOR_MARK}; :if ([:typeof ${NEIGHBOR_MARK}] = \"nothing\") do={{{command}}} else={{:put (\"skipped on the \" . \"neighbor\")}}}}"
    )
}

async fn set_up_marked(
    terminal: &mut Terminal,
    setup: &MacTelnetSetup,
    user: &str,
    password: &str,
    previous: Option<&str>,
    reset: Option<&str>,
) -> Result<(), Error> {
    // A session can end at any point, when the device answers late (busy, just booted:
    // `/tool mac-telnet` gives up then). The commands are safe to run again, so after a login
    // that is up they run from the start, until all of them are through in one session.
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    loop {
        let login = log_in(terminal, setup, user, password, previous, deadline).await?;
        let commands = match reset {
            Some(identity) => reset_commands(setup, identity, user, password),
            None => setup_commands(setup, user, password, &login),
        };
        match run_in_session(terminal, &commands, password).await? {
            None => return Ok(()),
            Some(ended_before) if Instant::now() > deadline => {
                return Err(Error::ConsoleSessionEnded(ended_before));
            }
            Some(ended_before) => {
                info!(
                    "mac-telnet session to {} ended before {ended_before}, again",
                    login.mac
                );
            }
        }
    }
}

/// Logs in to one of `setup.macs`: with the factory settings (`admin` without password), or
/// else as `user` with `password` or the one before it (`passwords`, A9: its apply sets the
/// current one), for a device that has them already but no address yet.
/// Only a session that is up decides: RouterOS also says "incorrect username or password"
/// when the device answered too late, so every pair of credentials and MAC is tried again
/// until `deadline`, and counts as refused only if its last try was.
async fn log_in<'a>(
    terminal: &mut Terminal,
    setup: &'a MacTelnetSetup,
    user: &'a str,
    password: &'a str,
    previous: Option<&'a str>,
    deadline: Instant,
) -> Result<ConsoleLogin<'a>, Error> {
    let mut attempts = vec![("admin", "")];
    if !password.is_empty() || user != "admin" {
        attempts.push((user, password));
    }
    if let Some(previous) = previous.filter(|previous| !previous.is_empty()) {
        attempts.push((user, previous));
    }
    // Some RouterOS versions only answer with the neighbor's port as `interface` (seen on a
    // CRS), others only without (CHR 7.24.5); the one that got a login prompt stays
    let mut interfaces = vec![None];
    if let Some(port) = &setup.neighbor_port {
        interfaces.insert(0, Some(port.as_str()));
    }
    let mut answered: Vec<Option<Option<&str>>> = vec![None; setup.macs.len()];
    let mut refused = HashSet::new();
    loop {
        for (attempt, &(login_user, login_password)) in attempts.iter().enumerate() {
            for (index, mac) in setup.macs.iter().enumerate() {
                let tried = match answered[index] {
                    Some(interface) => vec![interface],
                    None => interfaces.clone(),
                };
                for interface in tried {
                    match login(
                        terminal,
                        mac,
                        interface,
                        login_user,
                        login_password,
                        password,
                    )
                    .await?
                    {
                        Login::Done(how) => {
                            return Ok(ConsoleLogin {
                                user: login_user,
                                how,
                                mac,
                                factory: login_password.is_empty(),
                            });
                        }
                        Login::Refused => {
                            refused.insert((attempt, index));
                            answered[index] = Some(interface);
                            break;
                        }
                        Login::Undecided => {
                            refused.remove(&(attempt, index));
                        }
                    }
                }
            }
        }
        if Instant::now() > deadline {
            return Err(if refused.len() == attempts.len() * setup.macs.len() {
                Error::ConsoleLoginRefused(macs(&setup.macs).into())
            } else {
                Error::ConsoleNoAnswer(macs(&setup.macs).into())
            });
        }
    }
}

/// What the device needs, logged in as `login`: `user` with `password`, the address on the
/// port and the API open to the neighbor. Each command does nothing where it is done already.
/// Not with the factory settings: a device with its credentials, which lost its address (an
/// update gone wrong, the rescue of the update fallback), keeps the rest of its config.
fn setup_commands(
    setup: &MacTelnetSetup,
    user: &str,
    password: &str,
    login: &ConsoleLogin,
) -> Vec<String> {
    let ConsoleLogin {
        user: login_user,
        ref how,
        mac,
        factory,
    } = *login;
    // the port under the name the device has for it: a device with an old config has its
    // ports renamed (berghof-hansueli: no `ether1`, "input does not match any value of
    // interface")
    let port = format!(
        "[/interface ethernet get [find default-name=\"{}\"] name]",
        setup.port
    );
    let mut commands = Vec::new();
    if let LoggedIn::WithoutPassword = how {
        commands.push(format!(
            "/user set [find name=\"{login_user}\"] password=\"{}\"",
            quote(password)
        ));
    }
    if login_user != user {
        commands.push(format!(
            ":if ([:len [/user find name=\"{user}\"]] = 0) do={{/user add name=\"{user}\" group=full password=\"{}\"}}",
            quote(password)
        ));
    }
    let address = setup.address;
    // A DHCP client holding the address (a factory or old config; link-5-station) keeps
    // RouterOS from adding it statically ("already have such address"), and the setup's check
    // counts the lease as there: the apply then either fails on the address or takes the
    // lease, and the connection, away with the client. Off over mac-telnet, this needs no IP.
    commands.push(format!(
        "{{:local n 0; :foreach c in=[/ip dhcp-client find disabled=no] do={{\
         :if ([/ip dhcp-client get $c address] = \"{address}\") do={{\
         :put (\"dhcp-client on \" . [/ip dhcp-client get $c interface] . \" disabled: it held {address}\"); \
         /ip dhcp-client disable $c}}}}; \
         :while (([:len [/ip address find address=\"{address}\" dynamic=yes]] > 0) && ($n < 10)) do={{:delay 1s; :set n ($n + 1)}}}}"
    ));
    if setup.on_bridge {
        commands.push(format!(
            "{{:local e {port}; :local i $e; :local p [/interface bridge port find interface=$e]; \
             :if ([:len $p] > 0) do={{:set i [/interface bridge port get ($p->0) bridge]}} else={{\
             :local b [/interface bridge find mac-address={mac}]; :if ([:len $b] > 0) do={{\
             :set i [/interface bridge get ($b->0) name]; /interface bridge port add bridge=$i interface=$e}}}}; \
             /ip address remove [find address=\"{address}\" and interface!=$i]; \
             :if ([:len [/ip address find address=\"{address}\" interface=$i]] = 0) do={{/ip address add address=\"{address}\" interface=$i}}}}"
        ));
    } else {
        // stays inactive while the port is in a (factory) bridge, see below
        commands.push(format!(
            "{{:local e {port}; :if ([:len [/ip address find address=\"{address}\" interface=$e]] = 0) do={{/ip address add address=\"{address}\" interface=$e}}}}"
        ));
    }
    // a factory firewall drops everything not from the LAN ports
    let source = setup.neighbor_address;
    commands.push(format!(
        ":if (([:len [/ip firewall filter find]] > 0) && ([:len [/ip firewall filter find src-address={source} comment=\"{COMMENT}\"]] = 0)) do={{/ip firewall filter add chain=input src-address={source} action=accept comment=\"{COMMENT}\" place-before=[:pick [/ip firewall filter find] 0]}}"
    ));
    commands.push("/ip service set api disabled=no".into());
    // An API limited to some addresses (an old config; sat-switch back from the lab) closes the
    // connection at the login when the neighbor's isn't one of them; it is added, the apply
    // puts NetBox's back. 7.24 calls the field `available-from` (`address` still sets it),
    // 7.23 `address` and has no `available-from` (CHR 7.24.5, lab-np2 7.23.8).
    commands.push(format!(
        "{{:local s \"{source}/32\"; :local w [/ip service find name=api dynamic!=yes]; :local f \"available-from\"; :local a; \
         :do {{:set a [/ip service get $w available-from]}} on-error={{:set f \"address\"; :set a [/ip service get $w address]}}; \
         :if (([:len $a] > 0) && ([:typeof [:find $a $s]] = \"nil\")) do={{/ip service set $w address=($a, $s); \
         :put (\"api: \" . $s . \" added to \" . $f)}}}}"
    ));
    // A device reset to CAPs mode manages its radios by CAPsMAN, which refuses the first apply
    // to rename them; the apply turns the CAP on again where NetBox wants one. `:parse`, since
    // a table is missing without its package. A configured CAP keeps serving its clients.
    if factory {
        commands.push(
            ":foreach m in=(\"/interface wireless cap set enabled=no\",\"/interface wifi cap set enabled=no\") do={:do {:local f [:parse $m]; $f} on-error={}}"
                .into(),
        );
    }
    if !setup.on_bridge {
        // A factory bridge takes the port's traffic before the address sees it. Taking the port
        // out may cut this session, so it happens in the background once no mac-telnet session
        // is left (this one ends with `/quit` below, or else when its client gives up).
        commands.push(format!(
            ":execute {{:while ([:len [/user active find via=mac-telnet]] > 0) do={{:delay 1s}}; \
             /interface bridge port remove [find interface={port}]}}"
        ));
    }
    commands.push("/quit".into());
    commands
}

/// The commands of a factory reset over the mac-telnet session: the start script of a
/// Netinstall (`netinstall::autorun`) written to a file a line at a time (a console line is short), on
/// `flash/` where the device has it (its root is in RAM then and lost at the reboot), then
/// `/system reset-configuration` running it after the reset, in the background (`:execute`:
/// the console would ask to confirm), and `/quit`. Every command does nothing on the neighbor
/// (`off_the_neighbor`), above all the reset.
fn reset_commands(
    setup: &MacTelnetSetup,
    identity: &str,
    user: &str,
    password: &str,
) -> Vec<String> {
    let script =
        crate::device::netinstall::autorun::script(&crate::device::netinstall::autorun::Setup {
            identity: identity.into(),
            user: user.into(),
            password: password.into(),
            port: setup.port.clone(),
            address: setup.address,
        });
    let file = ":local f \"netbox-bench.rsc\"; :if ([:len [/file find name=\"flash\"]] > 0) do={:set f \"flash/netbox-bench.rsc\"}";
    let mut commands = vec![format!(
        "{{{file}; /file remove [find name=$f]; /file add name=$f contents=\"\"}}"
    )];
    // a line each: a part cut through the password would keep the console's log from hiding it
    for line in script.lines() {
        let part = format!("{}\\n", quote(line));
        commands.push(format!(
            "{{{file}; /file set [find name=$f] contents=([/file get [find name=$f] contents] . \"{part}\")}}"
        ));
    }
    commands.push(format!(
        "{{{file}; :execute (\"/system reset-configuration no-defaults=yes skip-backup=yes run-after-reset=\" . $f)}}"
    ));
    commands.push("/quit".into());
    commands
}

/// What `/tool mac-telnet` prints when its session is over, back on the neighbor.
const SESSION_ENDED: &str = "Welcome back!";

/// Runs `commands` in the mac-telnet session, each once the one before is through, the last
/// (`/quit`) ending it. `Some(command)` if the session ended before `command` was through;
/// what was typed after its end landed on the neighbor and did nothing there.
async fn run_in_session(
    terminal: &mut Terminal,
    commands: &[String],
    password: &str,
) -> Result<Option<Box<str>>, Error> {
    let Some((quit, commands)) = commands.split_last() else {
        return Ok(None);
    };
    for command in commands {
        terminal.send_line(&off_the_neighbor(command)).await?;
        let output = match terminal
            .sync_unless(&[SESSION_ENDED], SESSION_TIMEOUT)
            .await?
        {
            Ok(output) => output,
            Err(_) => {
                // the rest went to the neighbor, wait until it is through there
                terminal.sync(COMMAND_TIMEOUT).await?;
                return Ok(Some(hidden(command, password)));
            }
        };
        if let Some(error) = console_error(&output) {
            return Err(Error::SetupCommand(hidden(command, password), error.into()));
        }
    }
    terminal.send_line(&off_the_neighbor(quit)).await?;
    terminal.expect(&[SESSION_ENDED], SESSION_TIMEOUT).await?;
    // back on the neighbor
    terminal.sync(COMMAND_TIMEOUT).await?;
    Ok(None)
}

/// One `/tool mac-telnet` login, logged in at the device's prompt when [`Login::Done`], else
/// back at the neighbor's.
async fn login(
    terminal: &mut Terminal,
    mac: &MacAddress,
    interface: Option<&str>,
    user: &str,
    password: &str,
    new_password: &str,
) -> Result<Login, TerminalError> {
    let command = match interface {
        Some(interface) => format!("/tool mac-telnet {mac} interface=\"{}\"", quote(interface)),
        None => format!("/tool mac-telnet {mac}"),
    };
    terminal.send_line(&command).await?;
    match terminal.expect(&["Login: "], COMMAND_TIMEOUT).await {
        Ok(_) => {}
        Err(TerminalError::Timeout { .. }) => {
            // no answer on this way to the device, the client gives up on Ctrl-C
            terminal.send("\x03").await?;
            terminal.sync(COMMAND_TIMEOUT).await?;
            return Ok(Login::Undecided);
        }
        Err(error) => return Err(error),
    }
    terminal.send_line(&format!("{user}{LOGIN_FLAGS}")).await?;
    terminal.expect(&["Password: "], COMMAND_TIMEOUT).await?;
    terminal.send_line(password).await?;
    let mut how = if password.is_empty() {
        LoggedIn::WithoutPassword
    } else {
        LoggedIn::WithPassword
    };
    // RouterOS may print a password prompt twice; each is answered once
    let (mut new_answered, mut repeat_answered) = (false, false);
    let mut refused = false;
    loop {
        // "repeat new password>" before "new password>", it ends at the same place
        const PROMPTS: [&str; 8] = [
            SESSION_ENDED,
            // "Login failed, incorrect username or password", then the session ends
            "incorrect username or password",
            "[Y/n]",
            // the notice about the default configuration of a factory device: keep it, the
            // apply reconciles it with NetBox later
            "or hit any other key to continue",
            "repeat new password> ",
            "new password> ",
            "Login: ",
            "] > ",
        ];
        let prompt = match terminal.expect(&PROMPTS, ATTEMPT_TIMEOUT).await {
            Ok(prompt) => PROMPTS[prompt],
            Err(TerminalError::Timeout { .. }) => {
                // The client can wait for good on a device that answered too late; it leaves
                // the session on Ctrl-C.
                terminal.send("\x03").await?;
                terminal.expect(&[SESSION_ENDED], COMMAND_TIMEOUT).await?;
                terminal.sync(COMMAND_TIMEOUT).await?;
                return Ok(Login::Undecided);
            }
            Err(error) => return Err(error),
        };
        match prompt {
            SESSION_ENDED => {
                terminal.expect(&["] > "], COMMAND_TIMEOUT).await?;
                return Ok(if refused {
                    Login::Refused
                } else {
                    Login::Undecided
                });
            }
            "incorrect username or password" => refused = true,
            "[Y/n]" => terminal.send("n").await?,
            // a space, in case the key isn't taken: leading blanks don't matter on the prompt
            "or hit any other key to continue" => terminal.send(" ").await?,
            "repeat new password> " if !repeat_answered => {
                terminal.send_line(new_password).await?;
                repeat_answered = true;
                how = LoggedIn::WithPassword;
            }
            "new password> " if !new_answered => {
                terminal.send_line(new_password).await?;
                new_answered = true;
            }
            "repeat new password> " | "new password> " => {}
            "Login: " => {
                // refused: leave the session, back to the neighbor's prompt
                terminal.send("\x03").await?;
                terminal.expect(&["] > "], COMMAND_TIMEOUT).await?;
                return Ok(Login::Refused);
            }
            _ => {
                // through the prompts RouterOS redraws after the login
                return Ok(
                    match terminal
                        .sync_unless(&[SESSION_ENDED], SESSION_TIMEOUT)
                        .await?
                    {
                        Ok(_) => Login::Done(how),
                        Err(_) => {
                            terminal.sync(COMMAND_TIMEOUT).await?;
                            Login::Undecided
                        }
                    },
                );
            }
        }
    }
}

/// The error a console command printed, if any.
fn console_error(output: &str) -> Option<&str> {
    output.lines().map(str::trim).find(|line| {
        line.starts_with("failure:")
            || line.starts_with("syntax error")
            || line.starts_with("expected ")
            || line.starts_with("bad command name")
            || line.starts_with("input does not match")
            || line.contains("no such item")
    })
}

/// `command` for a message, which the log and the UI show: `password` replaced by `***`.
fn hidden(command: &str, password: &str) -> Box<str> {
    match password {
        "" => command.into(),
        password => command.replace(&quote(password), "***").into(),
    }
}

/// Escapes a value for a double quoted RouterOS console string.
pub(crate) fn quote(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
}

/// Waits until the device answers the API at its new address with its credentials, through an
/// SSH tunnel to `plan`'s neighbor. Each try has its own time limit: neither the tunnel nor a
/// connection through it nor the login gives up by itself (the setup of link-5-ap hung here),
/// and a tunnel whose try ran out is made again.
async fn wait_for_api(
    device: &DeviceAccess,
    address: IpAddr,
    plan: &BootstrapPlan,
    within: Duration,
) -> Result<(), Error> {
    let credentials = Credentials::Named(
        device
            .credentials()
            .ok_or(Error::MissingCredentials)?
            .into(),
    );
    let deadline = Instant::now() + within;
    let path = Path::Neighbor(plan.clone().into());
    loop {
        let attempt = async {
            let client = connect_reader(device, address, &path, &credentials).await?;
            let identity = SystemIdentityCfg::fetch(&client)
                .await?
                .map(|identity| Box::<str>::from(identity.name.to_string()));
            // named like another device, unless its serial number is this one's
            Ok(match identity {
                Some(identity) => wrong_device(device, &identity, &client).await,
                None => None,
            })
        };
        let limit = deadline
            .saturating_duration_since(Instant::now())
            .clamp(MIN_API_ATTEMPT, API_ATTEMPT);
        let error = match timeout(limit, attempt).await {
            // the address answered from another device in NetBox: waiting won't change that
            Ok(Ok(Some(other))) => {
                return Err(Error::WrongDevice {
                    device: device.name().into(),
                    address: address.to_string().into(),
                    other,
                });
            }
            Ok(Ok(_)) => return Ok(()),
            Ok(Err(error)) => {
                info!("{address}: no api over {} yet: {error}", plan.neighbor);
                error
            }
            // each try opens its own SSH session to the neighbor
            Err(_) => {
                info!("{address}: no api over {} within {limit:?}", plan.neighbor);
                Error::Timeout(address)
            }
        };
        if Instant::now() > deadline {
            return Err(error);
        }
        sleep(Duration::from_secs(2)).await;
    }
}

/// The longest one try of [`wait_for_api`] may take, and the least the last one gets.
const API_ATTEMPT: Duration = Duration::from_secs(10);
const MIN_API_ATTEMPT: Duration = Duration::from_secs(3);

#[cfg(test)]
mod test;
