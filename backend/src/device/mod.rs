//! Scope: Reaching a device: credentials, the ways to it, the login and the connected
//! `AccessibleDevice`; not what is done with it once connected (the submodules).
use crate::{
    Error,
    config::CONFIG,
    facts::{self, Came, Fact, FactKey, FactKind, Freshness},
    graphql::scalars::ScalarDuration,
    job::Log,
    topology::access::device::DeviceAccess,
};
use access::{Reader, Session};
use async_graphql::{ComplexObject, SimpleObject};
use mikrotik_api::prelude::{Connection, Generation};
use mikrotik_model::{
    command::Reads,
    model::{SystemIdentityCfg, SystemRouterboardState},
    resource::SingleResource,
};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use surge_ping::{IcmpPacket, SurgeError, ping};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
};
use tokio_socks::tcp::Socks5Stream;

pub mod access;
#[cfg(test)]
pub(crate) mod answer;
pub mod batch;
pub mod bench;
pub mod bgp_back;
pub mod bootstrap;
pub mod dependency;
pub mod device_mode;
pub mod identity_confirmed;
pub mod interface_live;
pub mod internet;
pub mod leftovers;
pub mod link_check;
pub mod manual_address;
pub mod metrics;
pub mod neighbors;
pub mod netinstall;
pub mod ospf_auth;
pub mod partitions;
pub mod poe;
pub mod power_cycle;
pub(crate) mod radio_hold;
pub mod reboot;
pub mod rollout;
pub mod ros;
pub mod site_diff;
pub mod terminal;
pub mod update;
pub mod update_fallback;
pub mod uplink;
pub mod vpn;
pub mod watchdog;
pub mod wlan_seen;
pub mod www_certificate;
#[derive(Debug, Clone, PartialEq, Hash, Eq)]
pub enum Credentials {
    Named(Box<str>),
    Adhoc {
        username: Option<Box<str>>,
        password: Option<Box<str>>,
    },
}
impl Credentials {
    /// the name of credentials by name (`mikrotik_credentials`)
    pub fn name(&self) -> Option<&str> {
        match self {
            Credentials::Named(name) => Some(name),
            Credentials::Adhoc { .. } => None,
        }
    }
    /// What tells them apart in a fact's key: the name, or a hash of what was typed in (never
    /// the password itself).
    pub(crate) fn fact_key(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        match self {
            Credentials::Named(name) => format!("credentials {name}"),
            Credentials::Adhoc { .. } => {
                let mut hasher = DefaultHasher::new();
                self.hash(&mut hasher);
                format!("typed in {:016x}", hasher.finish())
            }
        }
    }
}

/// How a device is reached.
#[derive(Clone)]
pub enum Path {
    /// over IP: directly, or through the management proxy
    Routed,
    /// through an SSH tunnel to a neighbor on the same cable, which needs no route back on the
    /// device: how it is reached after its initial setup, until its first apply brings OSPF.
    /// Each connection gets its own SSH session: of two API logins at once over one session
    /// through RouterOS (lab-np2 to lab-sxt-a, 7.23.8) the second got no answer 4 times in 5,
    /// though the device logged it in (link-5-station's log, over router-stall-burri); with
    /// a session each, 15 of 15 went through.
    Neighbor(Arc<bootstrap::BootstrapPlan>),
}

/// Which kind of way reaches a device, for the metrics (`path`) and the device page: the
/// variant, not the address.
#[derive(Debug, Copy, Clone, PartialEq, Eq, async_graphql::Enum)]
pub enum AccessWay {
    /// its primary IP (the loopback), or the management proxy's address for its device
    Primary,
    /// another address NetBox has on it (on the cable of an initial setup)
    Netbox,
    /// an address NetBox doesn't have on it: typed in, or kept from that (`manual_address`)
    Manual,
    /// a tunnel through a neighbor on its cable
    Neighbor,
}

impl AccessWay {
    /// How `address` along `path` reaches `device`.
    pub fn of(device: &DeviceAccess, address: IpAddr, path: &Path) -> AccessWay {
        Self::classify(device, address, path, || {
            bootstrap::reachable_address(device)
        })
    }
    /// [`Self::of`], with the address the device is reached at in place of its primary IP
    /// (the management proxy's, for its device) asked only for an address NetBox hasn't.
    fn classify(
        device: &DeviceAccess,
        address: IpAddr,
        path: &Path,
        reachable: impl FnOnce() -> Option<IpAddr>,
    ) -> AccessWay {
        if let Path::Neighbor(_) = path {
            return AccessWay::Neighbor;
        }
        if device.primary_ip() == Some(address) {
            return AccessWay::Primary;
        }
        let in_netbox = device
            .interfaces()
            .iter()
            .flat_map(|interface| interface.ips())
            .any(|ip| ip.addr() == Some(address));
        if in_netbox {
            AccessWay::Netbox
        } else if reachable() == Some(address) {
            AccessWay::Primary
        } else {
            AccessWay::Manual
        }
    }
    /// the label of the metrics
    pub fn label(self) -> &'static str {
        match self {
            AccessWay::Primary => "primary",
            AccessWay::Netbox => "netbox",
            AccessWay::Manual => "manual",
            AccessWay::Neighbor => "neighbor",
        }
    }
}

impl Path {
    /// what tells it apart in a fact's key
    fn fact_key(&self) -> String {
        match self {
            Path::Routed => "routed".into(),
            Path::Neighbor(plan) => format!("over {} at {}", plan.neighbor, plan.neighbor_address),
        }
    }
}

/// A login to a device's API: the connection, and the identity of the device answering.
#[derive(Clone)]
pub struct Login {
    client: Reader,
    identity: Box<str>,
    /// the other NetBox device named like `identity` when it was checked
    /// ([`other_device_named`]): a rename in NetBox since checks it anew
    named_other: Option<Box<str>>,
    /// it went with the credentials' `previous_password` only
    password: Password,
}

/// Which password of a device's credentials a login went with (A9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Password {
    Current,
    /// `previous_password`: the device has the one before a change, its apply sets the
    /// current one
    Previous,
}

/// How long a login that went is taken as the way to the device (a page loaded again, a
/// neighbor checked for a setup): the connection is checked before it is used again.
const LOGIN_WENT: Duration = Duration::from_secs(60);
/// How long a refused login is taken as refused: it is until someone changes the credentials,
/// and every try counts against RouterOS' SSH blacklist.
const LOGIN_REFUSED: Duration = Duration::from_secs(10 * 60);
/// How long another device answering at the address is taken as answering there.
const LOGIN_WRONG_DEVICE: Duration = Duration::from_secs(60);
/// How long a login without answer is taken as without: a cable may just have been plugged in.
const LOGIN_NO_ANSWER: Duration = Duration::from_secs(20);
/// How long a connection that answered is given again without checking it: a page asks for a
/// device's login several times at once (its way, then the login itself), which checked it
/// each time.
const LOGIN_CHECKED: Duration = Duration::from_secs(2);
/// How long a login may take, connection included; through the management proxy a missing
/// route fails at once, a host that is down only after the TCP timeout.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// The login to `device` at `address` along `path` with `credentials`, as a fact
/// (`crate::facts`): a login that went a moment ago gives its connection again (checked
/// first), one refused or unanswered isn't tried again for a while ([`LOGIN_REFUSED`],
/// [`LOGIN_NO_ANSWER`]), and two at once are one.
pub(crate) async fn login(
    device: &DeviceAccess,
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
) -> Fact<Login> {
    let key = FactKey::new(
        FactKind::Login,
        Some(device.id()),
        format!("{address} {} {}", path.fact_key(), credentials.fact_key()),
    )
    .via(AccessWay::of(device, address, path).label());
    let ask = || {
        let (device, path, credentials) = (device.clone(), path.clone(), credentials.clone());
        async move {
            tokio::time::timeout(CONNECT_TIMEOUT, async {
                let LoggedIn { client, password } = connect_any(
                    address,
                    &path,
                    &credentials,
                    access::generation(device.id()),
                )
                .await?;
                let client = Reader::new(
                    client,
                    Some(device.id()),
                    scope(AccessWay::of(&device, address, &path), &credentials),
                );
                // through the facts: the page asking next takes it from there
                let identity: Box<str> = SystemIdentityCfg::fetch(&checking(&client))
                    .await?
                    .map(|identity| identity.name.to_string().into())
                    .unwrap_or_default();
                if let Some(other) = wrong_device(&device, &identity, &checking(&client)).await {
                    return Err(Error::WrongDevice {
                        device: device.name().into(),
                        address: address.to_string().into(),
                        other,
                    });
                }
                let named_other = other_device_named(&device, &identity);
                Ok(Login {
                    client,
                    identity,
                    named_other,
                    password,
                })
            })
            .await
            .unwrap_or(Err(Error::Timeout(address)))
        }
    };
    let fact = facts::get_judged(
        key.clone(),
        Freshness::MaxAge(Duration::ZERO),
        judge_login,
        ask(),
    )
    .await;
    if let (Came::Hit, Ok(login)) = (fact.came, &fact.value) {
        // NetBox renamed a device since: its identity is checked again (`wrong_device`)
        if other_device_named(device, &login.identity) != login.named_other {
            facts::forget(&key);
            return facts::get_judged(key, Freshness::MaxAge(Duration::ZERO), judge_login, ask())
                .await;
        }
        // any answer on the connection counts (`Reader::answered`), a read of a page too
        let recent = login.client.answered().elapsed() < LOGIN_CHECKED;
        // the connection may have gone since (a reboot, a tunnel closed)
        let alive = !login.client.is_closed()
            && (recent
                || matches!(
                    tokio::time::timeout(
                        Duration::from_secs(5),
                        SystemIdentityCfg::fetch(&checking(&login.client)),
                    )
                    .await,
                    Ok(Ok(_))
                ));
        if !alive {
            facts::forget(&key);
            return facts::get_judged(key, Freshness::MaxAge(Duration::ZERO), judge_login, ask())
                .await;
        }
        login.client.note_answered();
    }
    fact
}

/// `client` asking anew what was read before the device last answered (the operation's pins
/// too, `facts::Pins`), keeping what it got as the fact any reader of the login takes next.
/// Checks at once join one asking begun since.
fn checking(client: &Reader) -> Reader {
    client.at(Freshness::Since(client.answered()))
}

/// How old a login may be, by what it came to.
fn judge_login(login: &Result<Arc<Login>, Arc<Error>>) -> Option<Duration> {
    use mikrotik_api::error::Error as ApiError;
    Some(match login {
        Ok(_) => LOGIN_WENT,
        Err(error) => match error.root() {
            Error::MikrotikApi(ApiError::LoginFailed) | Error::MissingCredentials => LOGIN_REFUSED,
            Error::WrongDevice { .. } => LOGIN_WRONG_DEVICE,
            _ => LOGIN_NO_ANSWER,
        },
    })
}

/// The password the newest login to `device` went with, without logging in; the current one
/// without such a login.
pub(crate) fn known_password(device: crate::topology::DeviceId) -> Password {
    facts::peek_newest::<Login>(FactKind::Login, device, |_| true)
        .and_then(|fact| fact.value.ok())
        .map_or(Password::Current, |login| login.password)
}

/// Whether a login to `device` at `address` along `path` went within [`LOGIN_WENT`]: such a
/// way is tried first.
pub(crate) fn went_lately(
    device: &DeviceAccess,
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
) -> bool {
    let key = FactKey::new(
        FactKind::Login,
        Some(device.id()),
        format!("{address} {} {}", path.fact_key(), credentials.fact_key()),
    );
    facts::peek::<Login>(&key).is_some_and(|fact| fact.value.is_ok() && fact.age() <= LOGIN_WENT)
}

/// A connection to a device, whatever [`Path`] it takes ([`open_stream`]).
pub enum DeviceStream {
    /// Made by the neighbor (boxed: it carries the SSH session).
    Tunnel(Box<terminal::TunnelStream>),
    /// Through the management proxy.
    Proxied(Socks5Stream<TcpStream>),
    Direct(TcpStream),
}

impl AsyncRead for DeviceStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            DeviceStream::Tunnel(stream) => std::pin::Pin::new(stream).poll_read(cx, buf),
            DeviceStream::Proxied(stream) => std::pin::Pin::new(stream).poll_read(cx, buf),
            DeviceStream::Direct(stream) => std::pin::Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for DeviceStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            DeviceStream::Tunnel(stream) => std::pin::Pin::new(stream).poll_write(cx, buf),
            DeviceStream::Proxied(stream) => std::pin::Pin::new(stream).poll_write(cx, buf),
            DeviceStream::Direct(stream) => std::pin::Pin::new(stream).poll_write(cx, buf),
        }
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            DeviceStream::Tunnel(stream) => std::pin::Pin::new(stream).poll_flush(cx),
            DeviceStream::Proxied(stream) => std::pin::Pin::new(stream).poll_flush(cx),
            DeviceStream::Direct(stream) => std::pin::Pin::new(stream).poll_flush(cx),
        }
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            DeviceStream::Tunnel(stream) => std::pin::Pin::new(stream).poll_shutdown(cx),
            DeviceStream::Proxied(stream) => std::pin::Pin::new(stream).poll_shutdown(cx),
            DeviceStream::Direct(stream) => std::pin::Pin::new(stream).poll_shutdown(cx),
        }
    }
}

pub struct AccessibleDevice {
    address: IpAddr,
    path: Path,
    credentials: Credentials,
    /// the login (`login`'s fact): the connection, the identity of the device answering at
    /// `address` and which of the credentials' passwords it went with
    login: Arc<Login>,
    device_config: DeviceAccess,
    /// an apply changing a radio suspended its watch address (`radio_hold`): the checks after
    /// it keep what the device has there
    watchdog_held: std::sync::atomic::AtomicBool,
    /// what the plan of an apply decided on the OSPF segments (`ospf_auth`): the checks after it
    /// keep the segments it moved at the provisioner's credentials, and look for their
    /// neighbors
    ospf_decision: std::sync::Mutex<ospf_auth::Decision>,
    /// the youngest age the request takes facts at (`access(maxAge:)`), below the resolvers'
    /// own
    max_age: Option<Duration>,
}

/// The device a connection reached. Only the identity tells it apart from another one at the
/// same address; [`AccessibleDevice::create_client`] refuses one named like another NetBox
/// device, a different identity (a factory `MikroTik`, a name NetBox doesn't know) only shows.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct Connected {
    /// the device in NetBox it was looked for as
    pub device: Box<str>,
    pub address: Box<str>,
    /// the neighbor whose SSH tunnel the connection goes through, `None` when routed
    pub neighbor: Option<Box<str>>,
    pub identity: Box<str>,
    /// the identity is the device's name in NetBox
    pub same_name: bool,
    /// it is another device's name in NetBox, and an admin confirmed this is the right one
    /// all the same (`identity_confirmed`)
    pub confirmed: bool,
    /// which kind of way it went
    pub way: AccessWay,
    /// the address is the one kept for the device (`manual_address`), which every access takes
    pub kept: bool,
}

/// A job connects to `device`: the one it works on, or one powering it.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct Connecting {
    pub device: Box<str>,
}

/// The other NetBox device whose name `identity` is ([`other_device_named`]), unless the device
/// at `client` reports the serial number NetBox has for `device` (E23): after names were
/// swapped in NetBox, a device answers with the other's name until it is applied, and is the
/// right one all the same. A device without a serial number in NetBox, or one not reporting
/// it (a CHR has no `/system/routerboard`), stays the wrong one, unless an admin confirmed
/// that identity for it (E43, [`identity_confirmed`]).
pub(crate) async fn wrong_device(
    device: &DeviceAccess,
    identity: &str,
    client: &impl Reads,
) -> Option<Box<str>> {
    // a confirmation for another identity goes (the apply set the new name)
    let confirmed = identity_confirmed::seen(device.id(), identity);
    let other = other_device_named(device, identity)?;
    if confirmed {
        return None;
    }
    let serial = device.serial().map(str::trim).filter(|s| !s.is_empty());
    if let Some(serial) = serial
        && let Ok(Some(board)) = SystemRouterboardState::fetch(client).await
        && board.serial_number.to_string().eq_ignore_ascii_case(serial)
    {
        return None;
    }
    Some(other)
}

/// Its own name is never another device's, even where NetBox has a second device of that name
/// (at another site: NetBox allows it): the identity then fits this one as well as the other.
pub(crate) fn other_device_named(device: &DeviceAccess, identity: &str) -> Option<Box<str>> {
    if identity == device.name() {
        return None;
    }
    device
        .topology()
        .list_devices()
        .find(|other| other.id() != device.id() && other.name() == identity)
        .map(|other| other.name().into())
}

#[derive(SimpleObject)]
#[graphql(complex)]
pub struct PingResult {
    ttl: Option<u8>,
    #[graphql(skip)]
    duration: Duration,
}
#[ComplexObject]
impl PingResult {
    async fn duration(&self) -> ScalarDuration {
        self.duration.into()
    }
}

impl AccessibleDevice {
    /// The device as NetBox has it, which this connection is to.
    pub(crate) fn device_access(&self) -> &DeviceAccess {
        &self.device_config
    }
    /// The same connection, generating for `device` instead: the device as NetBox has it
    /// after a helper's plan (`NetboxPlan.previewAccess`).
    pub(crate) fn generating_for(mut self, device: DeviceAccess) -> Self {
        self.device_config = device;
        self
    }
    /// Logs in to `device_config` at `address` along `path` ([`login`]: a login that went a
    /// moment ago is taken again, one refused or unanswered fails at once for a while).
    pub async fn create_client(
        device_config: DeviceAccess,
        address: IpAddr,
        path: Path,
        credentials: Credentials,
    ) -> Result<AccessibleDevice, Error> {
        let login = login(&device_config, address, &path, &credentials)
            .await
            .result()?;
        Ok(AccessibleDevice {
            address,
            path,
            credentials,
            login,
            device_config,
            watchdog_held: Default::default(),
            ospf_decision: Default::default(),
            max_age: None,
        })
    }
    /// The same, taking facts at most `max_age` old (`access(maxAge:)`).
    pub(crate) fn with_max_age(mut self, max_age: Option<Duration>) -> Self {
        self.max_age = max_age;
        self
    }
    /// The device actually answering: where, how and with which identity.
    pub fn connected_device(&self) -> Connected {
        Connected {
            device: self.device_config.name().into(),
            address: self.address.to_string().into(),
            neighbor: match &self.path {
                Path::Routed => None,
                Path::Neighbor(plan) => Some(plan.neighbor.as_str().into()),
            },
            identity: self.login.identity.clone(),
            same_name: *self.login.identity == *self.device_config.name(),
            confirmed: identity_confirmed::confirmed(self.device_config.id())
                .is_some_and(|confirmed| confirmed == self.login.identity),
            way: AccessWay::of(&self.device_config, self.address, &self.path),
            kept: manual_address::kept(self.device_config.id()) == Some(self.address),
        }
    }
    /// What reads over the login, shared by everyone reading the device in this request.
    pub(crate) fn reader(&self) -> &Reader {
        &self.login.client
    }
    /// A job's own connection to the same device ([`Session`]).
    pub(crate) async fn connect_again(&self) -> Result<Session, Error> {
        let generation = access::generation(self.device_config.id());
        let connection = connect_with(
            self.address,
            &self.path,
            &self.credentials,
            self.login.password,
            generation,
        )
        .await?;
        Ok(Session::of(
            connection,
            self.device_config.id(),
            scope(
                AccessWay::of(&self.device_config, self.address, &self.path),
                &self.credentials,
            ),
        ))
    }
    /// Which password the login went with: [`Password::Previous`] is a deviation an apply
    /// takes away ([`Self::set_current_password`]).
    pub fn password(&self) -> Password {
        self.login.password
    }
    /// The user of the credentials it logged in with.
    pub(crate) fn credentials_user(&self) -> Box<str> {
        resolve(&self.credentials, Password::Current)
            .map(|login| login.user)
            .unwrap_or("admin")
            .into()
    }

    pub async fn simple_ping(&self, count: u8) -> Result<Box<[PingResult]>, SurgeError> {
        let mut result = Vec::new();
        for _i in 0..count {
            let (packet, duration) = ping(self.address, &[]).await?;
            let ttl = match packet {
                IcmpPacket::V4(v4) => v4.get_ttl(),
                IcmpPacket::V6(v6) => Some(v6.get_max_hop_limit()),
            };
            result.push(PingResult { ttl, duration })
        }
        Ok(result.into_boxed_slice())
    }
}
impl update::DeviceLink for AccessibleDevice {
    async fn api(&self) -> Result<Session, Error> {
        self.connect_again().await
    }
    async fn upload(
        &self,
        name: &str,
        data: &[u8],
        progress: &(impl Fn(usize) + Sync),
    ) -> Result<(), Error> {
        let UserPassword { user, password } = resolve(&self.credentials, self.login.password)?;
        let stream = open_stream(self.address, &self.path, 22).await?;
        match terminal::upload(stream, user, password, name, data, progress).await {
            // the first SSH login after the initial setup of lab-crs226 (6.47.10) got no answer
            // in time, the next one went through: likely RouterOS making its host key then
            Err(terminal::TerminalError::LoginTimeout(_)) => {
                log::info!("{}: no SSH login in time, trying once more", self.address);
                let stream = open_stream(self.address, &self.path, 22).await?;
                terminal::upload(stream, user, password, name, data, progress).await?;
            }
            result => result?,
        }
        Ok(())
    }
}

/// A user and its password, out of [`Credentials`].
struct UserPassword<'a> {
    user: &'a str,
    password: Option<&'a str>,
}

/// User and `which` password of `credentials`; ad hoc ones have one only.
fn resolve(credentials: &Credentials, which: Password) -> Result<UserPassword<'_>, Error> {
    let (user, password) = match credentials {
        Credentials::Named(name) => {
            let c = CONFIG
                .mikrotik_credentials
                .get(name.as_ref())
                .ok_or(Error::MissingCredentials)?;
            match which {
                Password::Current => (c.user(), c.password()),
                Password::Previous => (
                    c.user(),
                    Some(c.previous_password().ok_or(Error::MissingCredentials)?),
                ),
            }
        }
        Credentials::Adhoc { username, password } => (
            username.as_ref().map(Box::as_ref).unwrap_or("admin"),
            password.as_ref().map(Box::as_ref),
        ),
    };
    Ok(UserPassword { user, password })
}

/// Whether `credentials` have a password from before a change to try.
fn has_previous(credentials: &Credentials) -> bool {
    resolve(credentials, Password::Previous).is_ok()
}

/// An API login and the password it went with ([`connect_any`]).
struct LoggedIn {
    client: Connection,
    password: Password,
}

/// Logs in to the API of the device at `address` along `path`, with the current password, and
/// where that is refused with the previous one, if any (A9); which one went.
async fn connect_any(
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
    generation: Generation,
) -> Result<LoggedIn, Error> {
    use mikrotik_api::error::Error as ApiError;
    match connect_with(
        address,
        path,
        credentials,
        Password::Current,
        generation.clone(),
    )
    .await
    {
        Err(Error::MikrotikApi(ApiError::LoginFailed)) if has_previous(credentials) => {
            let client =
                connect_with(address, path, credentials, Password::Previous, generation).await?;
            log::info!("{address}: logged in with the previous password");
            Ok(LoggedIn {
                client,
                password: Password::Previous,
            })
        }
        connected => Ok(LoggedIn {
            client: connected?,
            password: Password::Current,
        }),
    }
}

/// A job's own connection to `device` at `address` along `path` ([`connect_any`], whichever
/// password went), without the checks of [`login`].
pub(crate) async fn connect(
    device: &DeviceAccess,
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
) -> Result<Session, Error> {
    let generation = access::generation(device.id());
    Ok(Session::of(
        connect_any(address, path, credentials, generation)
            .await?
            .client,
        device.id(),
        scope(AccessWay::of(device, address, path), credentials),
    ))
}

/// Whose facts what is read along `path` with `credentials` is (`access::Scope`).
fn scope(way: AccessWay, credentials: &Credentials) -> access::Scope {
    access::Scope {
        credentials: credentials.fact_key().into(),
        way: way.label(),
    }
}

/// [`connect`], for what only reads.
pub(crate) async fn connect_reader(
    device: &DeviceAccess,
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
) -> Result<Reader, Error> {
    Ok(connect(device, address, path, credentials).await?.reader())
}

/// Logs in to the API of the device at `address` along `path` with `which` password.
async fn connect_with(
    address: IpAddr,
    path: &Path,
    credentials: &Credentials,
    which: Password,
    generation: Generation,
) -> Result<Connection, Error> {
    let UserPassword {
        user: username,
        password,
    } = resolve(credentials, which)?;
    let Path::Neighbor(plan) = path else {
        let stream = open_stream(address, path, 8728).await?;
        return Ok(Connection::connect_with_stream(
            stream,
            username.as_bytes(),
            password.map(str::as_bytes),
            generation,
        )
        .await?);
    };
    for attempt in 1..=NEIGHBOR_LOGIN_TRIES {
        let stream = open_stream(address, path, 8728).await?;
        let login = Connection::connect_with_stream(
            stream,
            username.as_bytes(),
            password.map(str::as_bytes),
            generation.clone(),
        );
        match tokio::time::timeout(NEIGHBOR_LOGIN_TIMEOUT, login).await {
            Ok(connected) => return Ok(connected?),
            Err(_) => log::info!(
                "{address}: no answer to the login over {} ({attempt})",
                plan.neighbor
            ),
        }
    }
    Err(Error::NeighborNoAnswer(
        plan.neighbor.as_str().into(),
        address,
    ))
}

/// How long a login over a neighbor may take, each of [`NEIGHBOR_LOGIN_TRIES`]: across the
/// cable the device answers within a second. RouterOS takes a forward also when its connection
/// doesn't come about (CHR 7.24.5: a firewall dropping it, a route elsewhere), which leaves the
/// login without an answer; of five logins at once over berghof-burri, three never reached
/// berghof-hansueli (7.21.5, its log), the others went through.
const NEIGHBOR_LOGIN_TIMEOUT: Duration = Duration::from_secs(10);
const NEIGHBOR_LOGIN_TRIES: u32 = 3;

/// A connection to `port` at `address` along `path`: routed through the management proxy
/// unless it is the proxy, or made by the neighbor.
async fn open_stream(address: IpAddr, path: &Path, port: u16) -> Result<DeviceStream, Error> {
    Ok(match path {
        // boxed: the tunnel reads the neighbor's `/ip ssh` over a routed connection first
        Path::Neighbor(plan) => DeviceStream::Tunnel(Box::new(
            Box::pin(bootstrap::tunnel(plan))
                .await?
                .into_stream(address, port)
                .await?,
        )),
        Path::Routed => match proxied_stream(address, port).await? {
            Some(stream) => DeviceStream::Proxied(stream),
            None => {
                let stream =
                    tokio::time::timeout(OPEN_TIMEOUT, TcpStream::connect(direct(address, port)))
                        .await
                        .map_err(|_| Error::Timeout(address))?
                        .map_err(|e| terminal::TerminalError::Ssh(e.into()))?;
                let _ = stream.set_nodelay(true);
                DeviceStream::Direct(stream)
            }
        },
    })
}

/// How long opening a connection may take, directly or through the management proxy (each
/// try of it).
pub(crate) const OPEN_TIMEOUT: Duration = Duration::from_secs(20);

/// Where a direct connection to `port` at `address` goes, when [`proxied_stream`] gives none:
/// the management proxy's own device at the ports configured for it
/// (`management_proxy.ports`), everything else as it is.
pub fn direct(address: IpAddr, port: u16) -> SocketAddr {
    let port = match &CONFIG.management_proxy {
        Some(proxy) if proxy.address.ip() == address => proxy.device_port(port),
        _ => port,
    };
    SocketAddr::new(address, port)
}

/// A connection to `port` at `address` through the management proxy; `None` if it is to be
/// reached directly (no proxy configured, or it is the proxy itself).
///
/// RouterOS answers "general failure" for an unreachable target, but now and then also for a
/// reachable one (seen right after another connection to it), so that is tried twice more.
pub async fn proxied_stream(
    address: IpAddr,
    port: u16,
) -> Result<Option<Socks5Stream<TcpStream>>, Error> {
    let Some(proxy) = CONFIG
        .management_proxy
        .as_ref()
        .filter(|proxy| proxy.address.ip() != address)
    else {
        return Ok(None);
    };
    let mut attempt = 0;
    loop {
        let connected = tokio::time::timeout(
            OPEN_TIMEOUT,
            Socks5Stream::connect_with_password(
                proxy.address,
                (address, port),
                &proxy.user,
                &proxy.password,
            ),
        )
        .await
        .map_err(|_| Error::Timeout(address))?;
        match connected {
            Ok(stream) => return Ok(Some(stream)),
            Err(tokio_socks::Error::GeneralSocksServerFailure) if attempt < 2 => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(e) => return Err(Error::Proxy(proxy.address, e)),
        }
    }
}
/// Connects to `device` for a job, which shows where it got to: a connection that takes long
/// (the NetBox address first, then each neighbor's tunnel) is otherwise a job without events.
/// The way is the one the session that started the job chose (`session_access`).
pub(crate) async fn connect_for_job(
    device: &DeviceAccess,
    log: &Log,
) -> Result<AccessibleDevice, Error> {
    log.emit(Connecting {
        device: device.name().into(),
    });
    // connecting changes nothing: a connection failing in passing is tried again
    let link = retrying(log, RetryStep::Connect, || async {
        log.unless_cancelled(device.connect()).await?
    })
    .await?
    .ok_or(Error::MissingCredentials)?;
    log.emit(link.connected_device());
    Ok(link)
}

/// How often [`retrying`] tries a step.
pub(crate) const TRIES: u32 = 3;
/// How long [`retrying`] waits before the next try.
const RETRY_PAUSE: Duration = Duration::from_secs(10);

/// `attempt` again, up to [`TRIES`] in all, while its connection fails in passing
/// ([`Error::connection_trouble`]: no answer in time, the network not reaching the device for a
/// moment, the connection going away): a radio link losing packets now and then failed whole
/// updates (Berg 925, 2026-12-19; about one asking in 200 to the devices behind it). Only for a
/// step that changes nothing on the device or may be done again as it is. Each try again is a
/// [`ConnectionRetried`] in the job.
pub(crate) async fn retrying<T, F, Fut>(
    log: &Log,
    step: RetryStep,
    mut attempt: F,
) -> Result<T, Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, Error>>,
{
    let mut tried = 1;
    loop {
        match attempt().await {
            Err(error) if tried < TRIES && error.connection_trouble().is_some() => {
                tried += 1;
                log.emit(ConnectionRetried {
                    step,
                    attempt: tried,
                    tries: TRIES,
                    cause: error.to_string().into(),
                });
                log.unless_cancelled(tokio::time::sleep(RETRY_PAUSE))
                    .await?;
            }
            result => return result,
        }
    }
}

/// A step of a job tried again, its connection having failed in passing ([`retrying`]).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ConnectionRetried {
    pub step: RetryStep,
    /// the try about to start, from 2
    pub attempt: u32,
    /// how many tries there are in all
    pub tries: u32,
    /// why the try before failed
    pub cause: Box<str>,
}

/// What [`retrying`] tries again.
#[derive(Debug, Copy, Clone, PartialEq, Eq, async_graphql::Enum)]
pub enum RetryStep {
    /// connecting to the device at the start of the job
    Connect,
    /// a new API connection during the job
    Session,
    /// reading what the device runs
    ReadState,
    /// uploading a package
    Upload,
}

#[cfg(test)]
mod tests {
    use super::{RetryStep, TRIES, other_device_named, retrying};
    use crate::{
        ConnectionTrouble, Error,
        job::{Event, Log},
        topology::{Device, TopologyHolder, builder::TopologyBuilder},
    };
    use std::{
        io,
        net::{IpAddr, Ipv6Addr},
        sync::atomic::{AtomicU32, Ordering},
    };

    fn unreachable() -> Error {
        Error::Terminal(super::terminal::TerminalError::Ssh(
            io::Error::from(io::ErrorKind::HostUnreachable).into(),
        ))
    }

    /// A connection failing in passing is tried again, the cause in the job, until a try goes
    /// through; an answer of the device isn't.
    #[tokio::test(start_paused = true)]
    async fn a_connection_failing_in_passing_is_tried_again() {
        let log = Log::new("retry");
        let tried = AtomicU32::new(0);
        let result = retrying(&log, RetryStep::Upload, || async {
            match tried.fetch_add(1, Ordering::SeqCst) {
                0 => Err(Error::Timeout(IpAddr::V6(Ipv6Addr::LOCALHOST))),
                1 => Err(unreachable()),
                _ => Ok("through"),
            }
        })
        .await;
        assert_eq!(result.ok(), Some("through"));
        let retried = log
            .events()
            .into_iter()
            .filter_map(|event| match event {
                Event::ConnectionRetried(retried) => Some((retried.step, retried.attempt)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(retried, [(RetryStep::Upload, 2), (RetryStep::Upload, 3)]);

        let tried = AtomicU32::new(0);
        let result: Result<(), Error> = retrying(&log, RetryStep::Connect, || async {
            tried.fetch_add(1, Ordering::SeqCst);
            Err(unreachable())
        })
        .await;
        assert!(result.is_err());
        assert_eq!(tried.load(Ordering::SeqCst), TRIES);

        let tried = AtomicU32::new(0);
        let result: Result<(), Error> = retrying(&log, RetryStep::Connect, || async {
            tried.fetch_add(1, Ordering::SeqCst);
            Err(Error::MissingCredentials)
        })
        .await;
        assert!(result.is_err());
        assert_eq!(
            tried.load(Ordering::SeqCst),
            1,
            "no connection trouble, no try again"
        );
    }

    /// The primary IP, another NetBox address of the device and one NetBox doesn't have are
    /// told apart: the metrics' `path`.
    #[tokio::test]
    async fn the_kind_of_way_follows_netbox() {
        use super::{AccessWay, Path};
        use crate::topology::{Interface, IpAddressData};
        let mut builder = TopologyBuilder::default();
        let device = builder.devices.next_id();
        let ip = |builder: &mut TopologyBuilder, address: &str| {
            let id = builder.ip_addresses.next_id();
            builder.ip_addresses.insert(
                id,
                IpAddressData {
                    ip: address.parse().unwrap(),
                    interface: None,
                    prefix: None,
                },
            );
            id
        };
        let loopback = ip(&mut builder, "10.0.0.1/32");
        let cable = ip(&mut builder, "10.9.0.2/30");
        builder.devices.insert(
            device,
            Device {
                name: "router".into(),
                primary_ip: Some(loopback),
                ..Default::default()
            },
        );
        for (name, address) in [("lo", loopback), ("ether2", cable)] {
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: name.into(),
                    device,
                    ips: Box::new([address]),
                    ..Interface::default()
                },
            );
        }
        let holder = Into::<TopologyHolder>::into(builder);
        let device = holder.devices_by_id(device).await.unwrap();
        let way = |address: &str| {
            AccessWay::classify(&device, address.parse().unwrap(), &Path::Routed, || None)
        };
        assert_eq!(way("10.0.0.1"), AccessWay::Primary);
        assert_eq!(way("10.9.0.2"), AccessWay::Netbox);
        assert_eq!(way("192.168.88.1"), AccessWay::Manual);
    }

    /// An address kept goes when forgotten; the primary IP is tried again only after a while.
    #[test]
    fn a_kept_address_holds_until_forgotten() {
        use super::manual_address::{forget, kept, probe_due, went};
        use crate::topology::DeviceId;
        let device = DeviceId(990_001);
        let address = "192.168.88.1".parse().unwrap();
        assert_eq!(kept(device), None);
        went(device, "router", address);
        assert_eq!(kept(device), Some(address));
        assert!(probe_due(device));
        assert!(!probe_due(device), "not again right away");
        forget(device, "router");
        assert_eq!(kept(device), None);
        assert!(probe_due(device), "forgotten, its probe went too");
    }

    /// What the connection did, apart from what the device answered.
    #[test]
    fn connection_troubles_are_told_apart() {
        let api = |error| Error::MikrotikApi(error);
        assert_eq!(
            Error::Timeout(IpAddr::V6(Ipv6Addr::LOCALHOST)).connection_trouble(),
            Some(ConnectionTrouble::Timeout)
        );
        assert_eq!(
            unreachable().connection_trouble(),
            Some(ConnectionTrouble::Unreachable)
        );
        assert_eq!(
            api(mikrotik_api::error::Error::ConnectionClosed).connection_trouble(),
            Some(ConnectionTrouble::Closed)
        );
        assert_eq!(
            api(mikrotik_api::error::Error::LoginFailed).connection_trouble(),
            None
        );
        assert_eq!(
            Error::Shared(std::sync::Arc::new(unreachable())).connection_trouble(),
            Some(ConnectionTrouble::Unreachable)
        );
    }

    /// a factory identity or one NetBox doesn't know only shows; the name of another NetBox
    /// device is that device (berghof-haus-stall's address answered by another one)
    #[tokio::test]
    async fn an_identity_naming_another_device_is_that_device() {
        let mut builder = TopologyBuilder::default();
        let mut ids = Vec::new();
        for name in ["berghof-haus-stall", "link-5-ap", "berghof-haus-stall"] {
            let id = builder.devices.next_id();
            builder.devices.insert(
                id,
                Device {
                    name: name.into(),
                    ..Default::default()
                },
            );
            ids.push(id);
        }
        let holder = Into::<TopologyHolder>::into(builder);
        let device = holder.devices_by_id(ids[0]).await.unwrap();
        // a second device of the same name (another site) doesn't make its own name another's
        assert_eq!(other_device_named(&device, "berghof-haus-stall"), None);
        assert_eq!(other_device_named(&device, "MikroTik"), None);
        assert_eq!(
            other_device_named(&device, "link-5-ap").as_deref(),
            Some("link-5-ap")
        );
    }
}
