//! Scope: The backend's module tree and its one `Error` with every case a variant; not how an error
//! is reported (`error_info`).
use crate::device::ros::SetupError;
use mikrotik_model::resource::{MissingDependenciesError, ResourceMutationError};
use thiserror::Error;

pub mod auto_rollout;
pub mod board_export;
pub mod config;
pub mod context;
pub mod device;
pub mod device_state;
pub mod error_info;
pub mod facts;
pub mod graphql;
pub mod helper;
pub mod job;
pub mod journal;
pub mod last_state;
pub mod lock;
pub mod metrics;
pub mod netbox;
pub mod netbox_refresh;
pub mod network_state;
pub mod operation;
pub mod problems;
pub mod role;
pub mod saved_job;
pub mod session_access;
pub mod topology;

#[derive(Error, Debug)]
pub enum Error {
    /// the batch stopped before anything was applied, because of `0`
    #[error("the batch stopped before applying anything: {0} failed")]
    BatchStopped(Box<str>),
    /// the batch's script didn't run on the device within `0` of starting it
    #[error("the apply script didn't start within {0:?}")]
    ScriptNotStarted(std::time::Duration),
    /// devices of the batch weren't reached, applied or online after it, or a device outside it
    /// was cut off (`BatchIncomplete` says which why): all of it goes back
    #[error(
        "not through after the apply: {0}; every device of the batch loads its config from before"
    )]
    BatchIncomplete(Box<str>),
    /// the device doesn't reach the internet over both IPv4 and IPv6 before a batch that
    /// needs it: nothing is applied
    #[error("{0} doesn't reach the internet over IPv4 and IPv6")]
    NoInternet(Box<str>),
    #[error("Error accessing device: {0}")]
    MikrotikApi(#[from] mikrotik_api::error::Error),
    #[error("Error on data model: {0}")]
    MikrotikModel(#[from] mikrotik_model::resource::Error),
    #[error("Error credentials")]
    MissingCredentials,
    #[error("Cannot parse ip address {0}")]
    AddressParse(#[from] std::net::AddrParseError),
    #[error("Cannot generate mutations: {0}")]
    /// boxed: it is large (over 2 KB), and every `Result<_, Error>` would be as large
    ResourceMutation(Box<ResourceMutationError>),
    #[error("{0}")]
    MissingDependenciesError(Box<str>),
    #[error("Cannot write the script: {0}")]
    ErrorGeneratingString(#[from] std::fmt::Error),
    #[error("Cannot build setup {0}")]
    SetupError(#[from] SetupError),
    #[error("Cannot connect through the management proxy {0}: {1}")]
    Proxy(std::net::SocketAddr, tokio_socks::Error),
    #[error("Writing to devices is disabled (allow_apply)")]
    ApplyNotAllowed,
    #[error("Not allowed for this user")]
    NotAllowed,
    #[error("No device {0}")]
    UnknownDevice(u32),
    /// the port isn't one of the bench (NetBox tag `bench`), or is the device's own
    #[error("{0} is no port of the bench")]
    BenchPortUnknown(Box<str>),
    /// no device in NetBox has this name (anymore)
    #[error("No device {0}")]
    UnknownDeviceName(Box<str>),
    #[error("No site {0}")]
    UnknownSite(u32),
    #[error("No interface {0}")]
    UnknownInterface(u32),
    /// an interface (its id) at which NetBox has no GRE tunnel of the device
    #[error("No GRE tunnel at interface {0} of the device")]
    UnknownTunnel(u32),
    /// an interface (its id) of the device with no termination a tunnel may not have there
    /// (`device::ros::tunnel::fits`)
    #[error("No tunnel ends by mistake at interface {0} of the device")]
    NoMisplacedTunnel(u32),
    /// a tunnel of the kind NetBox has between the two devices already, by its name
    #[error("NetBox has the tunnel {0} between them already")]
    TunnelExists(Box<str>),
    /// a WireGuard port (`tunnel_id`) the device (by name) uses for another tunnel already
    #[error("{1} uses the WireGuard port {0} already")]
    WireguardPortTaken(u32, Box<str>),
    /// the end of a WireGuard tunnel the other connects to (by name) can't be reached: no name
    /// given, no tunnel endpoint nor pool for one, no global IPv6 at its `lo`
    #[error("Nothing to reach {0} at for the WireGuard tunnel")]
    WireguardUnreachable(Box<str>),
    /// the end of a WireGuard tunnel the other connects to (`waiting`, by name) is reached over
    /// IPv6 only without a name, but the end connecting (`connecting`) has no IPv6 tunnel
    /// endpoint: it may have no IPv6 outside (an LTE uplink behind CGNAT)
    #[error("{connecting} has no IPv6 tunnel endpoint to reach {waiting} over IPv6")]
    WireguardNeedsName {
        waiting: Box<str>,
        connecting: Box<str>,
    },
    /// an interface a helper would create (`device interface`) that NetBox has already
    #[error("NetBox has {0} already")]
    InterfaceTaken(Box<str>),
    #[error("No topology: NetBox couldn't be read")]
    NoTopology,
    #[error("No answer from {0}")]
    Timeout(std::net::IpAddr),
    #[error("{0} has no address in NetBox")]
    NoAddress(Box<str>),
    #[error("Console: {0}")]
    Terminal(#[from] device::terminal::TerminalError),
    #[error("No way known to set up {0}: {1}")]
    NoBootstrapPath(Box<str>, device::bootstrap::BootstrapObstacle),
    /// over mac-telnet to these MACs, with every credentials tried
    #[error("Login over mac-telnet to {0} refused")]
    ConsoleLoginRefused(Box<str>),
    /// over mac-telnet to these MACs, within the login timeout
    #[error("No answer to the login over mac-telnet to {0}")]
    ConsoleNoAnswer(Box<str>),
    /// a setup command (passwords replaced by `***`) and the error the console printed
    #[error("Setup command failed: {0}: {1}")]
    SetupCommand(Box<str>, Box<str>),
    /// the neighbor and its `/ip ssh forwarding-enabled`
    #[error("{0} doesn't forward connections to the device (forwarding-enabled={1})")]
    NeighborNoForwarding(Box<str>, Box<str>),
    /// the neighbor and the device's address: it took the connections, the device answered none
    #[error("{0} took the connection to {1}, but the device didn't answer the login")]
    NeighborNoAnswer(Box<str>, std::net::IpAddr),
    #[error("The mac-telnet session ended before {0}")]
    ConsoleSessionEnded(Box<str>),
    #[error("The device refused: {0}")]
    Refused(Box<str>),
    /// what reading the CA of `www_ca` answered
    #[error("The CA for WebFig over HTTPS can't be read: {0}")]
    WwwCaInvalid(Box<str>),
    /// what rcgen answered
    #[error("No certificate for WebFig issued: {0}")]
    WwwCertificateNotIssued(Box<str>),
    /// the certificate's name: imported without its key
    #[error("The certificate {0} was imported without its key")]
    WwwCertificateNotImported(Box<str>),
    /// the partitions the device has (one is needed, with the device mode allowing more)
    #[error("Cannot split the flash: {0} partitions, or the device mode doesn't allow partitions")]
    CannotRepartition(u32),
    #[error("The device-mode change was not confirmed at the device in time")]
    DeviceModeNotConfirmed,
    /// the features still off
    #[error("The device runs without {0} in its device mode")]
    DeviceModeUnchanged(Box<str>),
    #[error("Cannot fetch {0}: {1}")]
    Download(Box<str>, reqwest::Error),
    /// what MikroTik answers at this address instead of a version
    #[error("{0} names no RouterOS version: {1}")]
    UnknownRelease(Box<str>, Box<str>),
    /// a `/system/resource` field, or that table itself
    #[error("The device does not report {0}")]
    MissingDeviceState(&'static str),
    #[error("{0} is missing on the device after the upload")]
    UploadMissing(Box<str>),
    #[error("{file} on the device has {size} bytes, not {expected}")]
    UploadIncomplete {
        file: Box<str>,
        size: Box<str>,
        expected: usize,
    },
    /// the device runs another version or firmware than the update expected (a device without
    /// RouterBOARD has no firmware)
    #[error("Back after the reboot with RouterOS {version}, firmware {firmware:?}")]
    UnexpectedAfterReboot {
        version: Box<str>,
        firmware: Option<Box<str>>,
    },
    #[error("Not back after the reboot")]
    NotBackAfterReboot,
    /// an update saved in `Rebooting` found the device not booted since: the provisioner
    /// restarted before it sent the reboot
    #[error("The reboot wasn't sent before the restart of the provisioner")]
    RebootNotSent,
    /// an update with its fallback set failed with this (its message) before a restart of the
    /// provisioner
    #[error("The update failed before the restart: {0}")]
    UpdateFailedBefore(Box<str>),
    /// the device switched back to the partition with the RouterOS from before the update
    #[error("The update was rolled back: the device runs RouterOS {version} from {partition}")]
    UpdateRolledBack {
        partition: Box<str>,
        version: Box<str>,
    },
    /// the OSPF neighbors adjacent before the update that aren't after it (`<instance> <router-id>`)
    #[error("OSPF neighbors missing after the update: {0}")]
    OspfNeighborsMissing(Box<str>),
    /// An update of this device would have no way back (no second partition, no neighbor to
    /// reach it through) and wasn't confirmed so (`updateRouteros(withoutFallback:)`).
    #[error("{0} has no way back from an update; confirm updating it without one")]
    NoUpdateFallback(Box<str>),
    /// what the device page offered to clear on this device isn't there anymore
    #[error("{0} has no such leftover anymore")]
    LeftoverGone(Box<str>),
    /// the watchdogs of `device` are held suspended by the running job `job` of another device
    #[error("The watchdogs of {device} are suspended by job {job}, which restores them")]
    LeftoverHeld { device: Box<str>, job: u32 },
    /// a downgrade goes from RouterOS 7 to an older RouterOS 7
    #[error("No downgrade from RouterOS {running} to {target}")]
    NoDowngrade { running: Box<str>, target: Box<str> },
    /// the version asked for isn't one (`downgradeRouteros(version:)`)
    #[error("{0} is no RouterOS version")]
    NoVersion(Box<str>),
    /// no RouterOS device feeds this one over PoE (a `pse` port cabled to it in NetBox)
    #[error("No device powers {0} over PoE")]
    NoPowerSupply(Box<str>),
    /// the supplier has no Ethernet port with the factory name of NetBox's `port`
    #[error("{device} has no port {port} to switch PoE on")]
    PoePortNotFound { device: Box<str>, port: Box<str> },
    /// the boot kernels couldn't be taken out of MikroTik's `netinstall` archive
    #[error("No Netinstall boot kernel: {0}")]
    NetinstallImage(Box<str>),
    /// setting up or taking away the neighbor's side of a Netinstall failed
    #[error("Netinstall on the neighbor: {0}")]
    NetinstallSetup(Box<str>),
    /// the provisioner's end of the tunnel (its UDP socket, its address)
    #[error("Netinstall tunnel: {0}")]
    NetinstallTunnel(Box<str>),
    /// a power cycle asked for on a port without PoE out
    #[error("{device} can't switch PoE on {port}")]
    NetinstallNoPoe { device: Box<str>, port: Box<str> },
    /// nothing went on for too long; `stage` where it stood, `received` frames from the tunnel
    #[error("Netinstall stopped waiting at {stage} after {received} frames from the tunnel")]
    NetinstallTimeout { stage: Box<str>, received: u64 },
    /// NetBox's initial setup asked for, but NetBox has no device with an address on the cable
    #[error("No setup from NetBox for the device at {0}")]
    NetinstallNoSetup(Box<str>),
    /// one Netinstall at a time: its port is the provisioner's
    #[error("A Netinstall runs already on {0}")]
    NetinstallBusy(Box<str>),
    #[error("{0} runs a job already")]
    Busy(Box<str>),
    #[error("No job {0}")]
    UnknownJob(u32),
    /// no job saved before the restart waits for this device
    #[error("No saved job of device {0}")]
    NoSavedJob(u32),
    #[error("Cancelled")]
    Cancelled,
    /// a bug: the job's work panicked with this message
    #[error("Internal error: {0}")]
    Panic(Box<str>),
    #[error("Ping: {0}")]
    Ping(#[from] surge_ping::SurgeError),
    #[error("NetBox: {0}")]
    Netbox(#[from] crate::netbox::NetboxError),
    /// the plan written isn't the one shown: NetBox changed in between
    #[error("The plan changed since it was shown")]
    PlanOutdated,
    /// what is not as the plan found it
    #[error("NetBox changed since the plan: {0}")]
    NetboxChanged(Box<str>),
    #[error("No preview: the topology isn't built from a NetBox response")]
    NoPreview,
    #[error("Cannot compute the preview: {0}")]
    Preview(Box<str>),
    /// the pool (`loopback`, `transfer`) and the IP version
    #[error("No free address in the {0} pool for IPv{1}")]
    NoFreeAddress(&'static str, u8),
    /// an address NetBox takes on no interface, whose network has no host left in NetBox
    #[error("{0} can't go on an interface in NetBox, and its network has no free host")]
    NoHostFree(Box<str>),
    /// why the routes couldn't be read, without which no address is handed out
    #[error("Cannot check which addresses the network routes: {0}")]
    NoRouteCheck(Box<str>),
    /// a device whose device type NetBox didn't give an id (a device the provisioner made up)
    #[error("The device type of {0} has no id in NetBox")]
    NoDeviceTypeId(Box<str>),
    /// why the board of a device couldn't be read into a profile
    #[error("Cannot read the board: {0}")]
    BoardRead(Box<str>),
    #[error("Job {0} wrote nothing to NetBox to take back")]
    NothingToUndo(u32),
    /// both ends of a link on this device
    #[error("Both ends are on {0}")]
    SameDevice(Box<str>),
    #[error("{0} doesn't run RouterOS")]
    NoRouterOs(Box<str>),
    /// a port (`device port`) cabled elsewhere, to `far` if the cable reaches an interface
    #[error("{port} has a cable to {far:?} already")]
    PortCabled {
        port: Box<str>,
        far: Option<Box<str>>,
    },
    /// a port (`device port`) whose cable goes to a patch panel: a direct cable would replace
    /// what NetBox documents of the building
    #[error("{0} is cabled to a patch panel")]
    PortPatched(Box<str>),
    #[error("{port} is a port of bridge {bridge}")]
    PortInBridge { port: Box<str>, bridge: Box<str> },
    /// a port with an IPv4 address not in a network with the other end
    #[error("{port} has {address} already")]
    PortAddressed { port: Box<str>, address: Box<str> },
    #[error("NetBox has no tag {0}")]
    TagMissing(Box<str>),
    /// an address a helper would delete is the primary IP of `device`
    #[error("{address} is the primary IP of {device}")]
    PrimaryAddress { address: Box<str>, device: Box<str> },
    /// a port (`device port`) without cable or transfer address
    #[error("{0} has no link to take out of NetBox")]
    NothingToDisconnect(Box<str>),
    /// an interface (`device interface`) without address, `dhcp` or VLAN
    #[error("{0} has no customer network to take out of NetBox")]
    NoCustomerNet(Box<str>),
    /// a port (`device port`) in no bridge
    #[error("{0} is in no bridge")]
    NoBridge(Box<str>),
    /// an address to take over (`192.168.1.1/24`) that NetBox has already
    #[error("NetBox has {0} already")]
    AddressInNetbox(Box<str>),
    /// an address to take over that isn't one (`address/length`)
    #[error("{0} is no address with its length")]
    InvalidAddress(Box<str>),
    /// a lease's MAC address that isn't one
    #[error("{0} is no MAC address")]
    InvalidMac(Box<str>),
    /// a lease's address in no DHCP network of the router (`router address`)
    #[error("{0} is in no DHCP network of the router")]
    NoDhcpNetwork(Box<str>),
    /// another VLAN of the device (`vlan` of `group`) has the VID
    #[error("VLAN {vlan} of {group} has VID {vid} on the device already")]
    VlanIdTaken {
        vid: u16,
        vlan: Box<str>,
        group: Box<str>,
    },
    /// the VXLAN of `group` is in `bridge` on the device (`None`: the default bridge), the port
    /// would be in another one
    #[error("The VXLAN of {group} is in bridge {bridge:?} on the device")]
    VxlanInBridge {
        group: Box<str>,
        bridge: Option<Box<str>>,
    },
    /// a port (`device port`) with `dhcp-client` or `nat`
    #[error("{0} is an uplink")]
    PortUplink(Box<str>),
    /// a port (`device port`) with this VLAN untagged and none tagged already
    #[error("{port} has VLAN {vlan} already")]
    PortHasVlan { port: Box<str>, vlan: u16 },
    #[error("{0} has no site")]
    NoSite(Box<str>),
    #[error("The device needs a name")]
    NoDeviceName,
    #[error("NetBox has a device {0} already")]
    DeviceNameTaken(Box<str>),
    /// not a WLAN group with a controller
    #[error("Unknown WLAN group {0}")]
    UnknownWlanGroup(u32),
    /// NetBox has no platform of this name
    #[error("NetBox has no platform {0}")]
    NoPlatform(Box<str>),
    /// not a prefix of the device's site
    #[error("Unknown prefix {0}")]
    UnknownPrefix(u32),
    #[error("Unknown VLAN {0}")]
    UnknownVlan(u32),
    /// a network's length not inside its parent prefix, or longer than `/30`
    #[error("No /{length} network in {parent}")]
    NetworkLength { length: u8, parent: Box<str> },
    #[error("No free /{length} in {parent}")]
    NoFreeNetwork { parent: Box<str>, length: u8 },
    /// „Kunden-Netz“ without a prefix to take a network from
    #[error("No prefix chosen")]
    NoParent,
    /// „Kunden-Netz“: a DHCP range asked without an IPv4 network with `dhcp`
    #[error("A DHCP range needs an IPv4 network with dhcp")]
    DhcpRangeWithoutDhcp,
    /// „Kunden-Netz“: a DHCP range from the `first` to the `last` address of the network
    /// (numbers in it) that isn't within its hosts after the gateway
    #[error(
        "DHCP range {first} to {last} is not within the hosts of a /{length} after its gateway"
    )]
    DhcpRangeOutside { first: u32, last: u32, length: u8 },
    /// NetBox has no IP range role with the slug `dhcp`
    #[error("NetBox has no IP range role dhcp")]
    NoDhcpRole,
    /// a WLAN the topology doesn't have (none, or its group has no controller)
    #[error("WLAN {0} is unknown")]
    UnknownWlan(u32),
    /// a WLAN (its SSID) whose security isn't a WPA personal key: that stays the admins'
    #[error("{0} has no WPA personal key")]
    WlanNotPersonal(Box<str>),
    /// a WLAN key that isn't 12 to 63 printable ASCII characters
    #[error("a WLAN key needs 12 to 63 printable ASCII characters")]
    PskInvalid,
    /// an SSID that isn't 1 to 32 bytes, or with spaces around it
    #[error("an SSID needs 1 to 32 bytes, without spaces around")]
    SsidInvalid,
    /// an SSID another WLAN of the group has
    #[error("SSID {0} is taken in the WLAN group")]
    SsidTaken(Box<str>),
    /// a change that changes nothing
    #[error("nothing to change")]
    NothingToChange,
    /// „Strecke prüfen“ at a row that is no direct or radio link (`interface`)
    #[error("{0} is no link")]
    NotALink(Box<str>),
    /// a device renamed to no name (`device`)
    #[error("no new name for {0}")]
    NameMissing(Box<str>),
    /// a socket whose rear port leads to no switch port (`device port`)
    #[error("socket {0} leads to no switch port")]
    SocketWithoutPort(Box<str>),
    /// a device with no port for its link: none cabled to its parent, none free (`device`)
    #[error("{0} has no port for its link")]
    NoUplinkPort(Box<str>),
    /// a port a RouterOS device is linked at (`device`): its network goes with the link
    #[error("{0} is linked at the port")]
    DeviceAtPort(Box<str>),
    /// a NetBox location that isn't there (`id`)
    #[error("unknown location {0}")]
    UnknownLocation(u32),
    /// a device that would take other credentials from its new location's tenant, and the
    /// provisioner couldn't log in any more (`device`)
    #[error("{0} would get other credentials")]
    OtherCredentials(Box<str>),
    /// a resident's change would leave one of its devices unreached (`device`)
    #[error("{0} would be cut off")]
    CutOff(Box<str>),
    /// an object (`what` by its NetBox `id`) of another resident, or an owner the user isn't
    #[error("{what:?} {id} isn't yours")]
    NotOwned {
        what: topology::ownership::Belonging,
        id: u32,
    },
    /// a device not the resident's at the port or socket of its change (`device`)
    #[error("{0} of another is at the port")]
    ForeignDeviceAtPort(Box<str>),
    /// a resident's changes link two of its devices to one port or socket (`port`, its row id)
    #[error("two devices linked to port {0}")]
    TwoDevicesAtPort(u32),
    /// a device not the resident's at another port of the device it takes off its link, fed
    /// by it or reached through it (`device`)
    #[error("{0} of another hangs at the device")]
    ForeignDeviceBehind(Box<str>),
    /// a resident's change would leave a device of another unreached (`device`)
    #[error("{0} of another would be cut off")]
    ForeignDeviceCutOff(Box<str>),
    /// a port (`device port`) whose NetBox type is no Ethernet
    #[error("{0} is no Ethernet port")]
    NotEthernet(Box<str>),
    /// a device with no radio port, or several
    #[error("{0} has no single radio port")]
    NoSingleRadio(Box<str>),
    /// a radio (`device port`) of a bridge device without RouterOS that no radio of the other
    /// one pairs with: by its wireless link, or by name
    #[error("{0} has no counterpart on the other bridge")]
    RadioUnpaired(Box<str>),
    /// a radio bridge whose Ethernet ports reach no router
    #[error("{0} is cabled to no router")]
    NoRouterPort(Box<str>),
    /// a radio port (`device port`) with a wireless link to `far`
    #[error("{port} has a wireless link to {far:?} already")]
    WirelessLinkElsewhere {
        port: Box<str>,
        far: Option<Box<str>>,
    },
    /// an encrypted wireless link whose PSK NetBox doesn't give (the token's rights)
    #[error("NetBox gives no PSK for the wireless link at {0}")]
    PskUnreadable(Box<str>),
    /// a network with less hosts than the ends on it
    #[error("{net} has no room for {ends} addresses")]
    NetworkTooSmall { net: Box<str>, ends: u8 },
    /// a name another interface of the device has
    #[error("{device} has an interface {name} already")]
    NameTaken { device: Box<str>, name: Box<str> },
    /// the watchdog of a device powering the one to update couldn't be suspended (`cause`, as
    /// the device or the connection answered)
    #[error("The watchdog of {device} could not be suspended: {cause}")]
    WatchdogNotSuspended { device: Box<str>, cause: Box<str> },
    /// `address`, where `device` was looked for, answers with the identity of `other`, another
    /// device in NetBox (an address taken twice, a DHCP client left on)
    #[error("{address} is {other}, not {device}")]
    WrongDevice {
        device: Box<str>,
        address: Box<str>,
        other: Box<str>,
    },
    /// an error kept as a fact (`facts`), which every user of the fact shares
    #[error(transparent)]
    Shared(std::sync::Arc<Error>),
}

impl Error {
    /// The error itself, out of the [`Error::Shared`] it may be in.
    pub fn root(&self) -> &Error {
        match self {
            Error::Shared(error) => error.root(),
            error => error,
        }
    }
    /// What went wrong with the connection, where the error is the connection failing: it may
    /// pass, the next try may go through (a radio link losing packets, a route away for a
    /// moment). None for an answer of the device, a refused login, the wrong device.
    pub fn connection_trouble(&self) -> Option<ConnectionTrouble> {
        use ConnectionTrouble::{Closed, Timeout, Unreachable};
        use device::terminal::TerminalError as Terminal;
        use mikrotik_api::error::Error as Api;
        match self.root() {
            Error::Timeout(_) | Error::NeighborNoAnswer(..) => Some(Timeout),
            Error::MikrotikApi(Api::LoginTimeout(_) | Api::ReplyTimeout(_)) => Some(Timeout),
            Error::MikrotikApi(Api::ConnectionClosed | Api::ClosedAtLogin) => Some(Closed),
            Error::MikrotikApi(Api::Io(io)) => io_trouble(io),
            Error::Terminal(Terminal::Ssh(ssh)) => match ssh {
                russh::Error::IO(io) => io_trouble(io),
                russh::Error::ConnectionTimeout
                | russh::Error::KeepaliveTimeout
                | russh::Error::InactivityTimeout => Some(Timeout),
                russh::Error::Disconnect | russh::Error::HUP | russh::Error::SendError => {
                    Some(Closed)
                }
                _ => None,
            },
            Error::Terminal(
                Terminal::LoginTimeout(_)
                | Terminal::UploadNoAnswer { .. }
                | Terminal::UploadStalled { .. },
            ) => Some(Timeout),
            Error::Terminal(Terminal::Closed(_)) => Some(Closed),
            Error::Proxy(_, socks) => match socks {
                // RouterOS answers it for a target it doesn't reach
                tokio_socks::Error::GeneralSocksServerFailure
                | tokio_socks::Error::NetworkUnreachable
                | tokio_socks::Error::HostUnreachable
                | tokio_socks::Error::ConnectionRefused => Some(Unreachable),
                tokio_socks::Error::TtlExpired => Some(Timeout),
                tokio_socks::Error::Io(io) => io_trouble(io),
                _ => None,
            },
            _ => None,
        }
    }
}

/// How a connection to a device failed ([`Error::connection_trouble`]).
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ConnectionTrouble {
    /// no answer in time
    Timeout,
    /// the network said it doesn't reach the device (host or network unreachable, refused)
    Unreachable,
    /// the connection went away in the middle
    Closed,
}

fn io_trouble(io: &std::io::Error) -> Option<ConnectionTrouble> {
    use std::io::ErrorKind;
    match io.kind() {
        ErrorKind::TimedOut => Some(ConnectionTrouble::Timeout),
        ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::ConnectionRefused
        | ErrorKind::AddrNotAvailable => Some(ConnectionTrouble::Unreachable),
        ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::BrokenPipe
        | ErrorKind::UnexpectedEof
        | ErrorKind::NotConnected => Some(ConnectionTrouble::Closed),
        _ => None,
    }
}

impl From<ResourceMutationError> for Error {
    fn from(value: ResourceMutationError) -> Self {
        Error::ResourceMutation(Box::new(value))
    }
}

impl From<MissingDependenciesError<'_, '_>> for Error {
    fn from(value: MissingDependenciesError) -> Self {
        Error::MissingDependenciesError(value.to_string().into_boxed_str())
    }
}
