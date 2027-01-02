//! Scope: How an `Error` reaches the API, as code and parameters; not the error cases themselves
//! (`Error` in `lib.rs`) nor their German words (`i18n::error`).
//!
//! Errors as the API reports them: in the extensions of a GraphQL error (`ApiError`), as a
//! job's `error`, in job events and as `bootstrapProblem`. `code` names the case, `params` hold
//! the values a text about it needs; the frontend words it by `code` and shows `message`, the
//! English `Display` (also what the log has), only for a code it doesn't know yet.
use crate::{Error, device::ros::SetupError};
use async_graphql::{ErrorExtensions, Name, SimpleObject, Value};

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct ErrorInfo {
    pub code: &'static str,
    pub params: Box<[ErrorParam]>,
    pub message: Box<str>,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct ErrorParam {
    pub name: &'static str,
    pub value: Box<str>,
}

/// For wording it in German (the journal, `crate::journal`).
impl i18n::error::Problem for ErrorInfo {
    fn code(&self) -> &str {
        self.code
    }
    fn param(&self, name: &str) -> &str {
        self.params
            .iter()
            .find(|param| param.name == name)
            .map_or("", |param| &param.value)
    }
    fn message(&self) -> &str {
        &self.message
    }
}

impl From<&Error> for ErrorInfo {
    fn from(error: &Error) -> Self {
        fn cause(cause: impl std::fmt::Display) -> Vec<(&'static str, String)> {
            vec![("cause", cause.to_string())]
        }
        let (code, params) = match error {
            Error::SetupError(error) => return error.into(),
            Error::Shared(error) => return (&**error).into(),
            Error::MikrotikApi(error) => ("DEVICE_API", cause(error)),
            Error::MikrotikModel(error) => ("DEVICE_MODEL", cause(error)),
            Error::MissingCredentials => ("MISSING_CREDENTIALS", vec![]),
            Error::AddressParse(error) => ("INVALID_ADDRESS", cause(error)),
            Error::ResourceMutation(error) => ("MUTATIONS", cause(error)),
            Error::MissingDependenciesError(detail) => ("MISSING_DEPENDENCIES", cause(detail)),
            Error::ErrorGeneratingString(error) => ("SCRIPT", cause(error)),
            Error::Proxy(address, error) => (
                "PROXY",
                vec![
                    ("address", address.to_string()),
                    ("cause", error.to_string()),
                ],
            ),
            Error::ApplyNotAllowed => ("APPLY_NOT_ALLOWED", vec![]),
            Error::NotAllowed => ("NOT_ALLOWED", vec![]),
            Error::UnknownDevice(id) => ("UNKNOWN_DEVICE", vec![("id", id.to_string())]),
            Error::BenchPortUnknown(port) => {
                ("BENCH_PORT_UNKNOWN", vec![("port", port.to_string())])
            }
            Error::UnknownDeviceName(name) => {
                ("UNKNOWN_DEVICE_NAME", vec![("device", name.to_string())])
            }
            Error::UnknownSite(id) => ("UNKNOWN_SITE", vec![("id", id.to_string())]),
            Error::UnknownInterface(id) => ("UNKNOWN_INTERFACE", vec![("id", id.to_string())]),
            Error::UnknownTunnel(id) => ("UNKNOWN_TUNNEL", vec![("id", id.to_string())]),
            Error::NoMisplacedTunnel(id) => ("NO_MISPLACED_TUNNEL", vec![("id", id.to_string())]),
            Error::TunnelExists(name) => ("TUNNEL_EXISTS", vec![("tunnel", name.to_string())]),
            Error::WireguardPortTaken(port, device) => (
                "WIREGUARD_PORT_TAKEN",
                vec![("port", port.to_string()), ("device", device.to_string())],
            ),
            Error::WireguardUnreachable(device) => (
                "WIREGUARD_UNREACHABLE",
                vec![("device", device.to_string())],
            ),
            Error::WireguardNeedsName {
                waiting,
                connecting,
            } => (
                "WIREGUARD_NEEDS_NAME",
                vec![
                    ("waiting", waiting.to_string()),
                    ("connecting", connecting.to_string()),
                ],
            ),
            Error::InterfaceTaken(interface) => (
                "INTERFACE_TAKEN",
                vec![("interface", interface.to_string())],
            ),
            Error::NoTopology => ("NO_TOPOLOGY", vec![]),
            Error::Timeout(address) => ("TIMEOUT", vec![("address", address.to_string())]),
            Error::NoAddress(device) => ("NO_ADDRESS", vec![("device", device.to_string())]),
            Error::Terminal(error) => ("CONSOLE", cause(error)),
            Error::NoBootstrapPath(device, obstacle) => (
                "NO_BOOTSTRAP_PATH",
                vec![
                    ("device", device.to_string()),
                    ("obstacle", obstacle.code().into()),
                ],
            ),
            Error::ConsoleLoginRefused(macs) => {
                ("CONSOLE_LOGIN_REFUSED", vec![("macs", macs.to_string())])
            }
            Error::ConsoleNoAnswer(macs) => ("CONSOLE_NO_ANSWER", vec![("macs", macs.to_string())]),
            Error::SetupCommand(command, error) => (
                "SETUP_COMMAND",
                vec![
                    ("command", command.to_string()),
                    ("cause", error.to_string()),
                ],
            ),
            Error::NeighborNoAnswer(neighbor, address) => (
                "NEIGHBOR_NO_ANSWER",
                vec![
                    ("neighbor", neighbor.to_string()),
                    ("address", address.to_string()),
                ],
            ),
            Error::NeighborNoForwarding(neighbor, forwarding) => (
                "NEIGHBOR_NO_FORWARDING",
                vec![
                    ("neighbor", neighbor.to_string()),
                    ("forwarding", forwarding.to_string()),
                ],
            ),
            Error::ConsoleSessionEnded(command) => (
                "CONSOLE_SESSION_ENDED",
                vec![("command", command.to_string())],
            ),
            Error::Refused(error) => ("REFUSED", cause(error)),
            Error::WwwCaInvalid(error) => ("WWW_CA_INVALID", cause(error)),
            Error::WwwCertificateNotIssued(error) => ("WWW_CERTIFICATE_NOT_ISSUED", cause(error)),
            Error::WwwCertificateNotImported(name) => (
                "WWW_CERTIFICATE_NOT_IMPORTED",
                vec![("name", name.to_string())],
            ),
            Error::CannotRepartition(count) => {
                ("CANNOT_REPARTITION", vec![("count", count.to_string())])
            }
            Error::DeviceModeNotConfirmed => ("DEVICE_MODE_NOT_CONFIRMED", vec![]),
            Error::DeviceModeUnchanged(features) => (
                "DEVICE_MODE_UNCHANGED",
                vec![("features", features.to_string())],
            ),
            Error::Download(url, error) => (
                "DOWNLOAD",
                vec![("url", url.to_string()), ("cause", error.to_string())],
            ),
            Error::UnknownRelease(url, answer) => (
                "UNKNOWN_RELEASE",
                vec![("url", url.to_string()), ("answer", answer.to_string())],
            ),
            Error::MissingDeviceState(field) => {
                ("MISSING_DEVICE_STATE", vec![("field", field.to_string())])
            }
            Error::UploadMissing(file) => ("UPLOAD_MISSING", vec![("file", file.to_string())]),
            Error::UploadIncomplete {
                file,
                size,
                expected,
            } => (
                "UPLOAD_INCOMPLETE",
                vec![
                    ("file", file.to_string()),
                    ("size", size.to_string()),
                    ("expected", expected.to_string()),
                ],
            ),
            Error::UnexpectedAfterReboot { version, firmware } => (
                "UNEXPECTED_AFTER_REBOOT",
                [("version", version.to_string())]
                    .into_iter()
                    .chain(
                        firmware
                            .iter()
                            .map(|firmware| ("firmware", firmware.to_string())),
                    )
                    .collect(),
            ),
            Error::NotBackAfterReboot => ("NOT_BACK_AFTER_REBOOT", vec![]),
            Error::RebootNotSent => ("REBOOT_NOT_SENT", vec![]),
            Error::UpdateFailedBefore(message) => (
                "UPDATE_FAILED_BEFORE",
                vec![("message", message.to_string())],
            ),
            Error::UpdateRolledBack { partition, version } => (
                "UPDATE_ROLLED_BACK",
                vec![
                    ("partition", partition.to_string()),
                    ("version", version.to_string()),
                ],
            ),
            Error::NoPowerSupply(device) => {
                ("NO_POWER_SUPPLY", vec![("device", device.to_string())])
            }
            Error::PoePortNotFound { device, port } => (
                "POE_PORT_NOT_FOUND",
                vec![("device", device.to_string()), ("port", port.to_string())],
            ),
            Error::NetinstallImage(cause) => {
                ("NETINSTALL_IMAGE", vec![("cause", cause.to_string())])
            }
            Error::NetinstallSetup(cause) => {
                ("NETINSTALL_SETUP", vec![("cause", cause.to_string())])
            }
            Error::NetinstallTunnel(cause) => {
                ("NETINSTALL_TUNNEL", vec![("cause", cause.to_string())])
            }
            Error::NetinstallNoPoe { device, port } => (
                "NETINSTALL_NO_POE",
                vec![("device", device.to_string()), ("port", port.to_string())],
            ),
            Error::NetinstallTimeout { stage, received } => (
                "NETINSTALL_TIMEOUT",
                vec![
                    ("stage", stage.to_string()),
                    ("received", received.to_string()),
                ],
            ),
            Error::NetinstallNoSetup(port) => {
                ("NETINSTALL_NO_SETUP", vec![("port", port.to_string())])
            }
            Error::NetinstallBusy(device) => {
                ("NETINSTALL_BUSY", vec![("device", device.to_string())])
            }
            Error::LeftoverGone(device) => ("LEFTOVER_GONE", vec![("device", device.to_string())]),
            Error::LeftoverHeld { device, job } => (
                "LEFTOVER_HELD",
                vec![("device", device.to_string()), ("job", job.to_string())],
            ),
            Error::NoDowngrade { running, target } => (
                "NO_DOWNGRADE",
                vec![
                    ("running", running.to_string()),
                    ("target", target.to_string()),
                ],
            ),
            Error::NoVersion(version) => ("NO_VERSION", vec![("version", version.to_string())]),
            Error::NoUpdateFallback(device) => {
                ("NO_UPDATE_FALLBACK", vec![("device", device.to_string())])
            }
            Error::OspfNeighborsMissing(neighbors) => (
                "OSPF_NEIGHBORS_MISSING",
                vec![("neighbors", neighbors.to_string())],
            ),
            Error::Busy(device) => ("BUSY", vec![("device", device.to_string())]),
            Error::BatchStopped(device) => ("BATCH_STOPPED", vec![("device", device.to_string())]),
            Error::ScriptNotStarted(waited) => (
                "SCRIPT_NOT_STARTED",
                vec![("seconds", waited.as_secs().to_string())],
            ),
            Error::BatchIncomplete(devices) => {
                ("BATCH_INCOMPLETE", vec![("devices", devices.to_string())])
            }
            Error::NoInternet(device) => ("NO_INTERNET", vec![("device", device.to_string())]),
            Error::UnknownJob(id) => ("UNKNOWN_JOB", vec![("id", id.to_string())]),
            Error::NoSavedJob(device) => ("NO_SAVED_JOB", vec![("device", device.to_string())]),
            Error::Cancelled => ("CANCELLED", vec![]),
            Error::Panic(message) => ("PANIC", vec![("message", message.to_string())]),
            Error::Ping(error) => ("PING", cause(error)),
            Error::Netbox(crate::netbox::NetboxError::WriteNotAllowed) => {
                ("NETBOX_WRITE_NOT_ALLOWED", vec![])
            }
            Error::Netbox(error) => ("NETBOX", cause(error)),
            Error::PlanOutdated => ("PLAN_OUTDATED", vec![]),
            Error::NetboxChanged(what) => ("NETBOX_CHANGED", vec![("what", what.to_string())]),
            Error::NoPreview => ("NO_PREVIEW", vec![]),
            Error::Preview(error) => ("PREVIEW", cause(error)),
            Error::NoFreeAddress(pool, version) => (
                "NO_FREE_ADDRESS",
                vec![("pool", pool.to_string()), ("version", version.to_string())],
            ),
            Error::NoHostFree(address) => ("NO_HOST_FREE", vec![("address", address.to_string())]),
            Error::NoDeviceTypeId(device) => {
                ("NO_DEVICE_TYPE_ID", vec![("device", device.to_string())])
            }
            Error::BoardRead(reason) => ("BOARD_READ", vec![("reason", reason.to_string())]),
            Error::NoRouteCheck(reason) => ("NO_ROUTE_CHECK", vec![("reason", reason.to_string())]),
            Error::NothingToUndo(job) => ("NOTHING_TO_UNDO", vec![("job", job.to_string())]),
            Error::SameDevice(device) => ("SAME_DEVICE", vec![("device", device.to_string())]),
            Error::NoRouterOs(device) => ("NO_ROUTEROS", vec![("device", device.to_string())]),
            Error::PortCabled { port, far } => {
                let mut params = vec![("port", port.to_string())];
                params.extend(far.as_ref().map(|far| ("far", far.to_string())));
                ("PORT_CABLED", params)
            }
            Error::PortPatched(port) => ("PORT_PATCHED", vec![("port", port.to_string())]),
            Error::PortInBridge { port, bridge } => (
                "PORT_IN_BRIDGE",
                vec![("port", port.to_string()), ("bridge", bridge.to_string())],
            ),
            Error::PortAddressed { port, address } => (
                "PORT_ADDRESSED",
                vec![("port", port.to_string()), ("address", address.to_string())],
            ),
            Error::TagMissing(tag) => ("TAG_MISSING", vec![("tag", tag.to_string())]),
            Error::PrimaryAddress { address, device } => (
                "PRIMARY_ADDRESS",
                vec![
                    ("address", address.to_string()),
                    ("device", device.to_string()),
                ],
            ),
            Error::NothingToDisconnect(port) => {
                ("NOTHING_TO_DISCONNECT", vec![("port", port.to_string())])
            }
            Error::NoCustomerNet(interface) => (
                "NO_CUSTOMER_NET",
                vec![("interface", interface.to_string())],
            ),
            Error::NoBridge(port) => ("NO_BRIDGE", vec![("port", port.to_string())]),
            Error::AddressInNetbox(address) => {
                ("ADDRESS_IN_NETBOX", vec![("address", address.to_string())])
            }
            Error::InvalidAddress(address) => {
                ("INVALID_ADDRESS", vec![("address", address.to_string())])
            }
            Error::InvalidMac(mac) => ("INVALID_MAC", vec![("mac", mac.to_string())]),
            Error::NoDhcpNetwork(address) => {
                ("NO_DHCP_NETWORK", vec![("address", address.to_string())])
            }
            Error::VlanIdTaken { vid, vlan, group } => (
                "VLAN_ID_TAKEN",
                vec![
                    ("vid", vid.to_string()),
                    ("vlan", vlan.to_string()),
                    ("group", group.to_string()),
                ],
            ),
            Error::VxlanInBridge { group, bridge } => (
                "VXLAN_IN_BRIDGE",
                std::iter::once(("group", group.to_string()))
                    .chain(bridge.iter().map(|bridge| ("bridge", bridge.to_string())))
                    .collect(),
            ),
            Error::PortUplink(port) => ("PORT_UPLINK", vec![("port", port.to_string())]),
            Error::PortHasVlan { port, vlan } => (
                "PORT_HAS_VLAN",
                vec![("port", port.to_string()), ("vlan", vlan.to_string())],
            ),
            Error::NoSite(device) => ("NO_SITE", vec![("device", device.to_string())]),
            Error::NoDeviceName => ("NO_DEVICE_NAME", vec![]),
            Error::DeviceNameTaken(name) => ("DEVICE_NAME_TAKEN", vec![("name", name.to_string())]),
            Error::UnknownWlanGroup(id) => ("UNKNOWN_WLAN_GROUP", vec![("id", id.to_string())]),
            Error::NoPlatform(name) => ("NO_PLATFORM", vec![("name", name.to_string())]),
            Error::UnknownPrefix(id) => ("UNKNOWN_PREFIX", vec![("id", id.to_string())]),
            Error::UnknownVlan(id) => ("UNKNOWN_VLAN", vec![("id", id.to_string())]),
            Error::NetworkLength { length, parent } => (
                "NETWORK_LENGTH",
                vec![
                    ("length", length.to_string()),
                    ("parent", parent.to_string()),
                ],
            ),
            Error::NoParent => ("NO_PARENT", Vec::new()),
            Error::DhcpRangeWithoutDhcp => ("DHCP_RANGE_WITHOUT_DHCP", Vec::new()),
            Error::DhcpRangeOutside {
                first,
                last,
                length,
            } => (
                "DHCP_RANGE_OUTSIDE",
                vec![
                    ("first", first.to_string()),
                    ("last", last.to_string()),
                    ("length", length.to_string()),
                ],
            ),
            Error::NoDhcpRole => ("NO_DHCP_ROLE", Vec::new()),
            Error::NoFreeNetwork { parent, length } => (
                "NO_FREE_NETWORK",
                vec![
                    ("parent", parent.to_string()),
                    ("length", length.to_string()),
                ],
            ),
            Error::NotEthernet(port) => ("NOT_ETHERNET", vec![("port", port.to_string())]),
            Error::UnknownWlan(id) => ("UNKNOWN_WLAN", vec![("wlan", id.to_string())]),
            Error::WlanNotPersonal(ssid) => ("WLAN_NOT_PERSONAL", vec![("ssid", ssid.to_string())]),
            Error::PskInvalid => ("PSK_INVALID", vec![]),
            Error::SsidInvalid => ("SSID_INVALID", vec![]),
            Error::SsidTaken(ssid) => ("SSID_TAKEN", vec![("ssid", ssid.to_string())]),
            Error::NothingToChange => ("NOTHING_TO_CHANGE", vec![]),
            Error::NotALink(interface) => {
                ("NOT_A_LINK", vec![("interface", interface.to_string())])
            }
            Error::NameMissing(device) => ("NAME_MISSING", vec![("device", device.to_string())]),
            Error::SocketWithoutPort(socket) => {
                ("SOCKET_WITHOUT_PORT", vec![("socket", socket.to_string())])
            }
            Error::NoUplinkPort(device) => ("NO_UPLINK_PORT", vec![("device", device.to_string())]),
            Error::DeviceAtPort(device) => ("DEVICE_AT_PORT", vec![("device", device.to_string())]),
            Error::CutOff(device) => ("CUT_OFF", vec![("device", device.to_string())]),
            Error::UnknownLocation(id) => ("UNKNOWN_LOCATION", vec![("id", id.to_string())]),
            Error::OtherCredentials(device) => {
                ("OTHER_CREDENTIALS", vec![("device", device.to_string())])
            }
            Error::NotOwned { what, id } => (
                "NOT_OWNED",
                vec![("what", what.code().to_string()), ("id", id.to_string())],
            ),
            Error::ForeignDeviceAtPort(device) => (
                "FOREIGN_DEVICE_AT_PORT",
                vec![("device", device.to_string())],
            ),
            Error::TwoDevicesAtPort(port) => {
                ("TWO_DEVICES_AT_PORT", vec![("port", port.to_string())])
            }
            Error::ForeignDeviceBehind(device) => (
                "FOREIGN_DEVICE_BEHIND",
                vec![("device", device.to_string())],
            ),
            Error::ForeignDeviceCutOff(device) => (
                "FOREIGN_DEVICE_CUT_OFF",
                vec![("device", device.to_string())],
            ),
            Error::NoSingleRadio(device) => {
                ("NO_SINGLE_RADIO", vec![("device", device.to_string())])
            }
            Error::RadioUnpaired(port) => ("RADIO_UNPAIRED", vec![("port", port.to_string())]),
            Error::NoRouterPort(device) => ("NO_ROUTER_PORT", vec![("device", device.to_string())]),
            Error::WirelessLinkElsewhere { port, far } => {
                let mut params = vec![("port", port.to_string())];
                params.extend(far.as_ref().map(|far| ("far", far.to_string())));
                ("WIRELESS_LINK_ELSEWHERE", params)
            }
            Error::PskUnreadable(port) => ("PSK_UNREADABLE", vec![("port", port.to_string())]),
            Error::NetworkTooSmall { net, ends } => (
                "NETWORK_TOO_SMALL",
                vec![("net", net.to_string()), ("ends", ends.to_string())],
            ),
            Error::NameTaken { device, name } => (
                "NAME_TAKEN",
                vec![("device", device.to_string()), ("name", name.to_string())],
            ),
            Error::WatchdogNotSuspended { device, cause } => (
                "WATCHDOG_NOT_SUSPENDED",
                vec![("device", device.to_string()), ("cause", cause.to_string())],
            ),
            Error::WrongDevice {
                device,
                address,
                other,
            } => (
                "WRONG_DEVICE",
                vec![
                    ("device", device.to_string()),
                    ("address", address.to_string()),
                    ("other", other.to_string()),
                ],
            ),
        };
        info(code, params, error)
    }
}

impl From<&SetupError> for ErrorInfo {
    fn from(error: &SetupError) -> Self {
        fn one(name: &'static str, value: impl std::fmt::Display) -> Vec<(&'static str, String)> {
            vec![(name, value.to_string())]
        }
        let (code, params) = match error {
            SetupError::Access(error) => ("DEVICE_MODEL", one("cause", error)),
            SetupError::RouterboardNotDefined => ("NO_ROUTERBOARD", vec![]),
            SetupError::NoPortsFound(model) => ("NO_PORTS", one("model", model)),
            SetupError::InvalidBoardProfile { device_type, error } => (
                "BOARD_PROFILE_INVALID",
                vec![
                    ("device_type", device_type.to_string()),
                    ("error", error.to_string()),
                ],
            ),
            SetupError::PortNotFound(port) => ("PORT_NOT_FOUND", one("port", port)),
            SetupError::PortsMoved { ports } => (
                "PORTS_MOVED",
                one(
                    "ports",
                    ports
                        .iter()
                        .map(|port| {
                            format!(
                                "{} ({}, benannt als {})",
                                port.name, port.default_name, port.named_for
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
            ),
            SetupError::MissingPrefixOnIpAddress { ip, interface } => (
                "NO_PREFIX",
                vec![
                    ("net", ip.to_string()),
                    ("interface", interface.to_string()),
                ],
            ),
            SetupError::MissingAddressOnPrefix { prefix } => {
                ("NO_ADDRESS_ON_PREFIX", one("prefix", prefix))
            }
            SetupError::MissingApMgmtIf => ("NO_AP_MGMT_INTERFACE", vec![]),
            SetupError::AmbiguousVlanIds(_) => ("AMBIGUOUS_VLAN_IDS", vec![]),
            SetupError::VlanOnCableAndTunnel {
                vlan,
                interface,
                far_end,
            } => (
                "VLAN_LOOP",
                vec![
                    ("vlan", vlan.to_string()),
                    ("interface", interface.to_string()),
                    ("farEnd", far_end.clone()),
                ],
            ),
            SetupError::MultipleNetworksOnVlan { vlan, networks } => (
                "NETWORKS_ON_VLAN",
                vec![
                    ("vlan", vlan.to_string()),
                    ("networks", networks.join(", ")),
                ],
            ),
            SetupError::MultipleDhcpServersOnVlan { vlan, servers } => (
                "DHCP_SERVERS_ON_VLAN",
                vec![("vlan", vlan.to_string()), ("servers", servers.join(", "))],
            ),
            SetupError::MissingVtepAddress(vxlan) => ("NO_VTEP_ADDRESS", one("vxlan", vxlan)),
            // one line per VLAN in each of `vlans`, `vlanNames`, `bridges`; empty: untagged,
            // no name, no bridge
            SetupError::PortInMultipleBridges { port, vlans } => {
                let lines = |value: fn(&crate::device::ros::VlanOnBridge) -> String| {
                    vlans.iter().map(value).collect::<Vec<_>>().join("\n")
                };
                (
                    "PORT_IN_BRIDGES",
                    vec![
                        ("port", port.to_string()),
                        (
                            "vlans",
                            lines(|v| v.vlan.map(|id| id.to_string()).unwrap_or_default()),
                        ),
                        (
                            "vlanNames",
                            lines(|v| v.vlan_name.as_deref().unwrap_or_default().into()),
                        ),
                        (
                            "bridges",
                            lines(|v| v.bridge.as_deref().unwrap_or_default().into()),
                        ),
                    ],
                )
            }
            SetupError::UnsupportedChannelWidth(width) => ("CHANNEL_WIDTH", one("width", width)),
            SetupError::NoRadioProfile(radio) => ("NO_RADIO_PROFILE", one("radio", radio)),
            SetupError::MissingWirelessLink(radio) => ("NO_WIRELESS_LINK", one("radio", radio)),
            SetupError::MissingPsk(link) => ("NO_PSK", one("link", link)),
            SetupError::MissingCountry(device) => ("NO_COUNTRY", one("device", device)),
            SetupError::UnknownCountry(region) => ("UNKNOWN_COUNTRY", one("region", region)),
            SetupError::InvalidFrequencyMode(mode) => ("FREQUENCY_MODE", one("mode", mode)),
            SetupError::MissingPackage(package) => ("MISSING_PACKAGE", one("package", package)),
            SetupError::MissingController(device) => ("NO_CONTROLLER", one("device", device)),
            SetupError::BgpWithoutAddress { interface } => {
                ("BGP_WITHOUT_ADDRESS", one("interface", interface))
            }
            SetupError::BgpWithoutAsn { interface } => {
                ("BGP_WITHOUT_ASN", one("interface", interface))
            }
            SetupError::NoBgpInstances { interface } => {
                ("NO_BGP_INSTANCES", one("interface", interface))
            }
            SetupError::BgpUnreadable { interface, reason } => (
                "BGP_UNREADABLE",
                vec![
                    ("interface", interface.to_string()),
                    ("reason", reason.to_string()),
                ],
            ),
            SetupError::WireguardWithoutPort { interface } => {
                ("WIREGUARD_WITHOUT_PORT", one("interface", interface))
            }
            SetupError::NoWireguardSecret { interface } => {
                ("NO_WIREGUARD_SECRET", one("interface", interface))
            }
            SetupError::GreWithoutOutsideIp { interface } => {
                ("GRE_WITHOUT_OUTSIDE_IP", one("interface", interface))
            }
            SetupError::GreOutsideWithoutInterface { interface } => {
                ("GRE_OUTSIDE_WITHOUT_INTERFACE", one("interface", interface))
            }
            SetupError::TunnelAtWrongInterface { tunnel, interface } => (
                "TUNNEL_AT_WRONG_INTERFACE",
                vec![
                    ("tunnel", tunnel.to_string()),
                    ("interface", interface.to_string()),
                ],
            ),
            SetupError::IpsecUnsupported { interface, value } => (
                "IPSEC_UNSUPPORTED",
                vec![
                    ("interface", interface.to_string()),
                    ("value", value.to_string()),
                ],
            ),
            SetupError::NoIpsecSecret { interface } => {
                ("NO_IPSEC_SECRET", one("interface", interface))
            }
            SetupError::IpsecUnreadable { interface, reason } => (
                "IPSEC_UNREADABLE",
                vec![
                    ("interface", interface.to_string()),
                    ("reason", reason.to_string()),
                ],
            ),
            SetupError::WlanVlansNotTagged(device) => {
                ("WLAN_VLANS_UNTAGGED", one("device", device))
            }
            SetupError::MtuMismatch {
                port,
                mtu,
                far_end,
                far_mtu,
            } => (
                "MTU_MISMATCH",
                vec![
                    ("port", port.to_string()),
                    ("mtu", mtu.to_string()),
                    ("farEnd", far_end.clone()),
                    ("farMtu", far_mtu.to_string()),
                ],
            ),
            SetupError::MtuNotSupported(port) => ("MTU_NOT_SUPPORTED", one("port", port)),
            SetupError::SpeedNotSupported(port) => ("SPEED_NOT_SUPPORTED", one("port", port)),
            SetupError::SpeedNeedsCableType { port, speed } => (
                "SPEED_NEEDS_CABLE_TYPE",
                vec![("port", port.to_string()), ("speed", speed.clone())],
            ),
            SetupError::UnknownSpeed { port, speed } => (
                "UNKNOWN_SPEED",
                vec![("port", port.to_string()), ("speed", speed.clone())],
            ),
            SetupError::SpeedNotOnPort { port, speed } => (
                "SPEED_NOT_ON_PORT",
                vec![("port", port.to_string()), ("speed", speed.clone())],
            ),
            SetupError::SpeedMismatch {
                port,
                speed,
                far_end,
                far_speed,
            } => (
                "SPEED_MISMATCH",
                vec![
                    ("port", port.to_string()),
                    ("speed", speed.clone()),
                    ("farEnd", far_end.to_string()),
                    (
                        "farSpeed",
                        far_speed.as_deref().unwrap_or_default().to_string(),
                    ),
                ],
            ),
        };
        info(code, params, error)
    }
}

fn info(
    code: &'static str,
    params: Vec<(&'static str, String)>,
    error: impl std::fmt::Display,
) -> ErrorInfo {
    ErrorInfo {
        code,
        params: params
            .into_iter()
            .map(|(name, value)| ErrorParam {
                name,
                value: value.into(),
            })
            .collect(),
        message: error.to_string().into(),
    }
}

/// What a resolver returns instead of [`Error`], so that the GraphQL error carries
/// [`ErrorInfo`]'s `code` and `params` in its extensions (async-graphql would turn an
/// `Error` into its message only).
pub struct ApiError(pub Error);

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        ApiError(error)
    }
}
impl From<SetupError> for ApiError {
    fn from(error: SetupError) -> Self {
        ApiError(error.into())
    }
}

impl From<ApiError> for async_graphql::Error {
    fn from(ApiError(error): ApiError) -> Self {
        let info = ErrorInfo::from(&error);
        async_graphql::Error::new(info.message.to_string()).extend_with(|_, extensions| {
            extensions.set("code", info.code);
            extensions.set(
                "params",
                Value::Object(
                    info.params
                        .iter()
                        .map(|param| (Name::new(param.name), Value::from(param.value.as_ref())))
                        .collect(),
                ),
            );
        })
    }
}

#[cfg(test)]
mod test {
    use super::{ApiError, ErrorInfo};
    use crate::device::bootstrap::BootstrapObstacle;
    use crate::{Error, device::ros::SetupError};
    use async_graphql::Value;

    /// The codes are strings here and in `i18n::error::server`, nothing else keeps them in
    /// line: every code the two `From` impls give must have a German text, not the
    /// English `message` the frontend falls back to.
    #[test]
    fn every_code_is_worded_in_german() {
        let source: &'static str = include_str!("error_info.rs");
        let start = source
            .find("impl From<&Error> for ErrorInfo")
            .expect("From<&Error>");
        let end = source.find("\nfn info(").expect("fn info");
        let codes = source[start..end]
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|literal| {
                literal.len() > 1 && literal.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert!(codes.len() > 100, "only {} codes found", codes.len());
        // worded by its `obstacle`, checked below
        let unworded = codes
            .into_iter()
            .filter(|&code| code != "NO_BOOTSTRAP_PATH")
            .filter(|&code| {
                let info = ErrorInfo {
                    code,
                    params: Box::default(),
                    message: "untranslated".into(),
                };
                i18n::error::server(&info) == "untranslated"
            })
            .collect::<Vec<_>>();
        assert!(
            unworded.is_empty(),
            "codes without German text: {unworded:?}"
        );
        for obstacle in [
            BootstrapObstacle::NoIpv4Port,
            BootstrapObstacle::NoReachableNeighbor,
        ] {
            let info = ErrorInfo::from(&Error::NoBootstrapPath("lab-ap1".into(), obstacle));
            let info = ErrorInfo {
                message: "untranslated".into(),
                ..info
            };
            assert_ne!(i18n::error::server(&info), "untranslated", "{obstacle:?}");
        }
    }

    #[test]
    fn setup_errors_keep_their_own_code() {
        let info = ErrorInfo::from(&Error::from(SetupError::MissingPackage("wifi-qcom")));
        assert_eq!(info.code, "MISSING_PACKAGE");
        assert_eq!(info.params[0].name, "package");
        assert_eq!(info.params[0].value.as_ref(), "wifi-qcom");
    }

    /// a GraphQL error carries code and params, not only the message
    #[test]
    fn graphql_error_has_code_and_params() {
        let error = async_graphql::Error::from(ApiError(Error::Busy("lab-ap1".into())));
        assert_eq!(error.message, "lab-ap1 runs a job already");
        let extensions = error.extensions.expect("extensions");
        assert_eq!(extensions.get("code"), Some(&Value::from("BUSY")));
        let Some(Value::Object(params)) = extensions.get("params") else {
            panic!("no params");
        };
        assert_eq!(params.get("device"), Some(&Value::from("lab-ap1")));
    }
}
