//! Scope: Which helper is shown, what it is opened with and its input; not a form.
//!
//! What a helper is opened with (`HelperPreset`), which one is shown (`HelperKind`), what it is
//! planned for (`HelperChoice`) and that as the input of a query (`helper`).
use super::{
    flags::{Flag, FlagChange},
    new_device::SeenPreset,
    t,
};
use crate::graphql::authenticated::helper as input;
use std::fmt::{self, Display, Formatter};

/// A helper opened in a view: its title and what it starts with, kept in the view's query
/// (`DeviceRoute::Object.draft`, Z76) as JSON, so a reload or a link keeps it open.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub title: String,
    pub preset: HelperPreset,
}

impl Draft {
    /// As it goes into the query.
    pub fn to_query(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    /// From the query; none for what isn't one (an old or changed link).
    pub fn from_query(query: &str) -> Option<Self> {
        serde_json::from_str(query).ok()
    }
}

/// The helper to open and what it starts with.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum HelperPreset {
    /// nothing chosen yet
    Kind(HelperKind),
    /// „Verbindung“ with these ends
    Link(LinkPreset),
    /// „Verbindung“ from this port, the other end to choose
    LinkFrom(u32),
    /// „Verbindung abräumen“ with this port
    Disconnect(u32),
    /// „Kunden-Netz“ on this port or VLAN
    CustomerNet(NetTarget),
    /// „Funkbrücke“ from a router port, for the bridge device cabled to it
    RadioFrom(RadioPreset),
    /// „Funkbrücke“ from a free router port: the bridge device is chosen first
    /// (`components::helper_flow`), then it is `RadioFrom`
    RadioChoose {
        router_device: u32,
        router_port: u32,
    },
    /// „PoE“ of this port
    Poe(u32),
    /// „PoE-Eintrag entfernen“: „PoE“ of this port with „Kein PoE“ chosen
    PoeRemove(u32),
    /// „Flags“ of this interface
    Flags(u32),
    /// „Richtfunk abräumen“ from this radio of the link
    RadioDisconnect(u32),
    /// „Kunden-Anschluss abräumen“ of this interface
    CustomerDisconnect(u32),
    /// „VLAN am Port“ with this port or VLAN, or both
    PortVlan {
        port: Option<u32>,
        vlan: Option<u32>,
    },
    /// „Kabel übernehmen“: the link from this port to the one the device sees there
    CableTakeover { port: u32, peer: u32 },
    /// „Aus Bridge lösen“ of this port
    BridgeLeave(u32),
    /// „Neues Gerät“ at this free port, with what the router sees there
    NewDevice { port: u32, seen: Option<SeenPreset> },
    /// „Adresse übernehmen“: this address, which only the device has, on this interface
    AddressTakeover { interface: u32, address: String },
    /// „Lease übernehmen“: this static lease, which only the device has, as a client device;
    /// the name is the one the client sent, if any
    LeaseTakeover {
        address: String,
        mac: String,
        name: Option<String>,
    },
    /// „Tunnel abräumen“: the GRE or WireGuard tunnel ending at this interface
    GreTunnelRemove(u32),
    /// „Tunnel-Interface“: the terminations hanging at this interface by mistake
    TunnelInterface(u32),
}

/// „Funkbrücke“ from a router port: the helper is the bridge device's, its router side set.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RadioPreset {
    pub bridge: u32,
    pub router_device: u32,
    pub router_port: u32,
}

impl HelperPreset {
    /// Whether it gives the port the helper starts from, which the form then doesn't offer.
    pub(super) fn fixes_port(&self) -> bool {
        match self {
            HelperPreset::Link(_)
            | HelperPreset::LinkFrom(_)
            | HelperPreset::Disconnect(_)
            | HelperPreset::CustomerNet(_)
            | HelperPreset::RadioFrom(_)
            | HelperPreset::RadioChoose { .. }
            | HelperPreset::Poe(_)
            | HelperPreset::PoeRemove(_)
            | HelperPreset::NewDevice { .. }
            | HelperPreset::PortVlan { port: Some(_), .. } => true,
            HelperPreset::Kind(_)
            | HelperPreset::PortVlan { port: None, .. }
            | HelperPreset::Flags(_)
            | HelperPreset::RadioDisconnect(_)
            | HelperPreset::CustomerDisconnect(_)
            | HelperPreset::CableTakeover { .. }
            | HelperPreset::BridgeLeave(_)
            | HelperPreset::AddressTakeover { .. }
            | HelperPreset::LeaseTakeover { .. }
            | HelperPreset::GreTunnelRemove(_)
            | HelperPreset::TunnelInterface(_) => false,
        }
    }
    /// The device whose helper it is, `page` where it isn't another one's.
    pub fn device(&self, page: u32) -> u32 {
        match self {
            HelperPreset::RadioFrom(preset) => preset.bridge,
            _ => page,
        }
    }
}

/// The ends of a link to choose at the start: the device's port and the other end.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LinkPreset {
    pub port: u32,
    pub peer_device: u32,
    pub peer: u32,
}

/// What „Board erfassen“ is given besides the device's report: none (`None`) leaves what the
/// device type's profile has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardProfileEntries {
    /// ports, mA, mA above 30 V
    pub poe_groups: Option<Vec<(String, u32, Option<u32>)>>,
    pub antenna_gain: Option<u32>,
    pub runs_wireless: Option<bool>,
    /// what a switch chip the code has no name for offloads (the names of the profile)
    pub chip_features: Option<Vec<String>>,
}

/// The helper chosen, with what it needs.
#[derive(Debug, Clone, PartialEq)]
pub enum HelperChoice {
    Loopback,
    /// the board profile of the device's device type, read from the device, with what the
    /// operator adds
    BoardProfile(BoardProfileEntries),
    Connection {
        interface: u32,
        peer: u32,
        mtu: Option<u16>,
    },
    /// the link of this port, on the device or at the far end of one of its links
    Disconnect(u32),
    /// the tags switched: interface, tag, set
    Flags(Vec<FlagChange>),
    CustomerNet {
        target: NetTarget,
        parent: Option<u32>,
        length: Option<u8>,
        parent_v6: Option<u32>,
        dhcp: bool,
        dhcp_range: Option<NetRange>,
    },
    Poe {
        pse: u32,
        /// none: PoE on at `pse` alone, the other end not known yet
        pd: Option<u32>,
    },
    PoeRemove {
        port: u32,
    },
    RadioBridge {
        ap: u32,
        station: u32,
        ap_router_port: Option<u32>,
        station_router_port: Option<u32>,
        ap_address: Option<String>,
        station_address: Option<String>,
        ssid: Option<String>,
    },
    RadioDisconnect {
        radio: u32,
        wireless_link: bool,
    },
    CustomerDisconnect(u32),
    PortVlan {
        port: u32,
        vlan: u32,
    },
    CableTakeover {
        port: u32,
        peer: u32,
    },
    BridgeLeave(u32),
    NewDevice {
        port: u32,
        name: String,
        device_type: u32,
        role: u32,
        far_port: String,
        wlan_group: Option<u32>,
    },
    AddressTakeover {
        interface: u32,
        address: String,
    },
    LeaseTakeover {
        address: String,
        mac: String,
        name: String,
        device_type: u32,
        role: u32,
    },
    /// devices and their new names, the page's first
    Rename(Vec<(u32, String)>),
    TunnelEndpoint,
    GreTunnel {
        peer: u32,
        ipsec_profile: Option<u32>,
        bgp_groups: Vec<String>,
        mtu: Option<u16>,
    },
    /// the GRE tunnel ending at this interface
    GreTunnelRemove(u32),
    WireguardTunnel {
        peer: u32,
        device_waits: bool,
        endpoint: Option<String>,
        port: Option<u32>,
        bgp_groups: Vec<String>,
        mtu: Option<u16>,
    },
    /// the terminations hanging at this interface by mistake
    TunnelInterface(u32),
}

/// Where „Kunden-Netz“ puts the network.
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum NetTarget {
    Interface(u32),
    Vlan(u32),
}

/// The DHCP range of „Kunden-Netz“: first and last address as numbers in the network, none for
/// the upper half's.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct NetRange {
    pub first: Option<u32>,
    pub last: Option<u32>,
}

/// A port, VLAN or prefix in a select of „Kunden-Netz“.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetEntry<T> {
    pub(super) value: T,
    pub(super) text: String,
}

impl<T> Display for NetEntry<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The input naming the helper of `choice` on device `id`.
pub(crate) fn helper(choice: HelperChoice, id: u32) -> input::Helper {
    use input::*;
    let device = id as i32;
    match choice {
        HelperChoice::Loopback => Helper::Loopback(device),
        HelperChoice::TunnelEndpoint => Helper::TunnelEndpoint(device),
        HelperChoice::GreTunnel {
            peer,
            ipsec_profile,
            bgp_groups,
            mtu,
        } => Helper::GreTunnel(GreTunnelInput {
            device,
            peer: peer as i32,
            ipsec_profile: ipsec_profile.map(|id| id as i32),
            bgp_groups,
            mtu: mtu.map(i32::from),
        }),
        HelperChoice::WireguardTunnel {
            peer,
            device_waits,
            endpoint,
            port,
            bgp_groups,
            mtu,
        } => Helper::WireguardTunnel(WireguardTunnelInput {
            device,
            peer: peer as i32,
            bgp_groups,
            mtu: mtu.map(i32::from),
            port: port.map(|port| port as i32),
            endpoint,
            device_waits: Some(device_waits),
        }),
        HelperChoice::GreTunnelRemove(interface) => Helper::GreTunnelRemove(GreTunnelRemoveInput {
            device,
            interface: interface as i32,
        }),
        HelperChoice::TunnelInterface(interface) => Helper::TunnelInterface(TunnelInterfaceInput {
            device,
            interface: interface as i32,
        }),
        HelperChoice::BoardProfile(entries) => Helper::BoardProfile(BoardProfileInput {
            device,
            poe_groups: entries.poe_groups.map(|groups| {
                groups
                    .into_iter()
                    .map(|(ports, low, high)| PoeGroupInput {
                        ports,
                        low: low as i32,
                        high: high.map(|high| high as i32),
                    })
                    .collect()
            }),
            antenna_gain: entries.antenna_gain.map(|gain| gain as i32),
            runs_wireless: entries.runs_wireless,
            chip_features: entries.chip_features,
        }),
        HelperChoice::Connection {
            interface,
            peer,
            mtu,
        } => Helper::Connection(ConnectionInput {
            interface: interface as i32,
            peer: peer as i32,
            mtu: mtu.map(i32::from),
        }),
        HelperChoice::Disconnect(interface) => Helper::Disconnect(DisconnectInput {
            device,
            interface: interface as i32,
        }),
        HelperChoice::Flags(changes) => Helper::Flags(FlagsInput {
            device,
            changes: changes
                .into_iter()
                .map(
                    |FlagChange {
                         interface,
                         flag,
                         set,
                     }| TagChange {
                        interface: interface as i32,
                        tag: match flag {
                            Flag::Ospf => InterfaceTag::Ospf,
                            Flag::Dhcp => InterfaceTag::Dhcp,
                            Flag::DhcpClient => InterfaceTag::DhcpClient,
                            Flag::Nat => InterfaceTag::Nat,
                            Flag::Internet => InterfaceTag::Internet,
                        },
                        set,
                    },
                )
                .collect(),
        }),
        HelperChoice::CustomerNet {
            target,
            parent,
            length,
            parent_v6,
            dhcp,
            dhcp_range,
        } => Helper::CustomerNet(CustomerNetInput {
            device,
            target: match target {
                NetTarget::Interface(id) => CustomerNetTarget::Interface(id as i32),
                NetTarget::Vlan(id) => CustomerNetTarget::Vlan(id as i32),
            },
            parent: parent.map(|id| id as i32),
            length: length.map(i32::from),
            parent_v6: parent_v6.map(|id| id as i32),
            dhcp,
            dhcp_range: dhcp_range.map(|range| DhcpRangeInput {
                first: range.first.map(|n| n as i32),
                last: range.last.map(|n| n as i32),
            }),
        }),
        HelperChoice::Poe { pse, pd } => Helper::Poe(PoeInput {
            device,
            pse: pse as i32,
            pd: pd.map(|pd| pd as i32),
        }),
        HelperChoice::PoeRemove { port } => Helper::PoeRemove(PoeRemoveInput {
            device,
            port: port as i32,
        }),
        HelperChoice::RadioBridge {
            ap,
            station,
            ap_router_port,
            station_router_port,
            ap_address,
            station_address,
            ssid,
        } => Helper::RadioBridge(RadioBridgeInput {
            ap: ap as i32,
            station: station as i32,
            ap_router_port: ap_router_port.map(|port| port as i32),
            station_router_port: station_router_port.map(|port| port as i32),
            ap_address,
            station_address,
            ssid,
        }),
        HelperChoice::RadioDisconnect {
            radio,
            wireless_link,
        } => {
            let radio = radio as i32;
            Helper::RadioDisconnect(RadioDisconnectInput {
                device,
                radio,
                wireless_link,
            })
        }
        HelperChoice::CustomerDisconnect(interface) => {
            Helper::CustomerDisconnect(CustomerDisconnectInput {
                device,
                interface: interface as i32,
            })
        }
        HelperChoice::PortVlan { port, vlan } => Helper::PortVlan(PortVlanInput {
            device,
            port: port as i32,
            vlan: vlan as i32,
        }),
        HelperChoice::CableTakeover { port, peer } => Helper::CableTakeover(CableTakeoverInput {
            port: port as i32,
            peer: peer as i32,
        }),
        HelperChoice::BridgeLeave(port) => Helper::BridgeLeave(BridgeLeaveInput {
            device,
            port: port as i32,
        }),
        HelperChoice::NewDevice {
            port,
            name,
            device_type,
            role,
            far_port,
            wlan_group,
        } => Helper::NewDevice(NewDeviceInput {
            port: port as i32,
            name,
            device_type: device_type as i32,
            role: role as i32,
            far_port,
            wlan_group: wlan_group.map(|group| group as i32),
        }),
        HelperChoice::LeaseTakeover {
            address,
            mac,
            name,
            device_type,
            role,
        } => Helper::LeaseTakeover(LeaseTakeoverInput {
            device,
            address,
            mac,
            name,
            device_type: device_type as i32,
            role: role as i32,
        }),
        HelperChoice::Rename(renames) => Helper::Rename(RenameInput {
            renames: renames
                .into_iter()
                .map(|(device, name)| RenameEntry {
                    device: device as i32,
                    name,
                })
                .collect(),
        }),
        HelperChoice::AddressTakeover { interface, address } => {
            let interface = interface as i32;
            Helper::AddressTakeover(AddressTakeoverInput {
                device,
                interface,
                address,
            })
        }
    }
}

/// Which helper the card shows.
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HelperKind {
    Loopback,
    /// from the device page's head: its board read into the device type
    BoardProfile,
    Connection,
    Disconnect,
    Flags,
    CustomerNet,
    Poe,
    RadioBridge,
    /// only from a radio link's row: it needs the radio
    RadioDisconnect,
    /// only from a customer row: it needs the row's interface
    CustomerDisconnect,
    PortVlan,
    /// only from a live finding: it needs the port the device sees
    CableTakeover,
    /// only from a bridge's port: it needs the port
    BridgeLeave,
    /// only from a free port: it needs the port
    NewDevice,
    /// only from a live check: it needs the address the device has
    AddressTakeover,
    /// only from a live check: it needs the lease the device has
    LeaseTakeover,
    /// from the device page's head: new names for it and others
    Rename,
    /// from the loopback row of a hub
    TunnelEndpoint,
    /// from the loopback row of a hub
    GreTunnel,
    /// only from a tunnel's row: it needs the tunnel's interface
    GreTunnelRemove,
    /// from the device's view of its tunnels
    WireguardTunnel,
    /// only from the row of the interface a termination hangs at by mistake
    TunnelInterface,
}

impl HelperKind {
    /// whether it chooses among the ports of `linkPorts`
    pub(super) fn needs_ports(self) -> bool {
        matches!(
            self,
            HelperKind::Connection | HelperKind::Disconnect | HelperKind::RadioBridge
        )
    }
}

impl Display for HelperKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HelperKind::Loopback => t::LOOPBACK,
            HelperKind::BoardProfile => t::BOARD_PROFILE,
            HelperKind::Connection => t::CONNECTION,
            HelperKind::Disconnect => t::DISCONNECT,
            HelperKind::Flags => t::FLAGS,
            HelperKind::CustomerNet => t::CUSTOMER_NET,
            HelperKind::Poe => t::POE,
            HelperKind::RadioBridge => t::RADIO_BRIDGE,
            HelperKind::RadioDisconnect => t::RADIO_DISCONNECT,
            HelperKind::CustomerDisconnect => t::CUSTOMER_DISCONNECT,
            HelperKind::PortVlan => t::PORT_VLAN,
            HelperKind::CableTakeover => t::CABLE_TAKEOVER,
            HelperKind::BridgeLeave => t::BRIDGE_LEAVE,
            HelperKind::NewDevice => t::NEW_DEVICE,
            HelperKind::AddressTakeover => t::ADDRESS_TAKEOVER,
            HelperKind::LeaseTakeover => t::LEASE_TAKEOVER,
            HelperKind::Rename => t::RENAME,
            HelperKind::TunnelEndpoint => t::TUNNEL_ENDPOINT,
            HelperKind::GreTunnel => t::GRE_TUNNEL,
            HelperKind::GreTunnelRemove => t::GRE_TUNNEL_REMOVE,
            HelperKind::WireguardTunnel => t::WIREGUARD_TUNNEL,
            HelperKind::TunnelInterface => t::TUNNEL_INTERFACE,
        })
    }
}

/// A port or device in a select: its id and how it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub(super) id: u32,
    pub(super) text: String,
}

impl Display for Choice {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod draft_test {
    use super::{Draft, HelperKind, HelperPreset, LinkPreset};

    #[test]
    fn a_draft_comes_back_from_the_query() {
        for preset in [
            HelperPreset::Kind(HelperKind::Rename),
            HelperPreset::Link(LinkPreset {
                port: 3,
                peer_device: 9,
                peer: 40,
            }),
            HelperPreset::PortVlan {
                port: Some(3),
                vlan: None,
            },
            HelperPreset::LeaseTakeover {
                address: "192.168.10.20".into(),
                mac: "4C:5E:0C:19:33:08".into(),
                name: Some("drucker".into()),
            },
        ] {
            let draft = Draft {
                title: "Verbindung: ether5".into(),
                preset,
            };
            assert_eq!(Draft::from_query(&draft.to_query()), Some(draft));
        }
        assert_eq!(Draft::from_query("nonsense"), None);
    }
}
