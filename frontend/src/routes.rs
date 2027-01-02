//! Scope: The routes of the UI and where the old ones lead now; not what they show (`app`,
//! `pages`).
//!
//! A route is `/<type>/<id>/<view>` (docs/concepts/ui.md): the object by its NetBox id, then the
//! view of it. `/<type>` alone is the list of that type. The network has no id
//! (`/network/<view>`). Some pages have no object yet (`/bench`, `/vpn`, `/residents`); they
//! move when their object's views are built. The paths before (`/sites`, `/network-map`,
//! `/site/<id>/device/<id>/show`, …) lead on to their new place (`AppRoute::canonical`), so
//! bookmarks and links in NetBox stay valid.
use crate::ids::{DeviceId, LocationId, SiteId, VlanGroupId, VlanId, WlanGroupId, WlanId};
use std::{fmt, str::FromStr};
use yew::{Callback, Component, html::Scope};
use yew_nested_router::{Target, prelude::RouterContext};

#[derive(Debug, Clone, PartialEq, Eq, Target)]
pub enum AppRoute {
    NotFound,
    /// the whole network (`/network/<view>`)
    Network {
        #[target(nested, default)]
        view: NetworkView,
    },
    /// `/site` (the list) and `/site/<id>/<view>`
    Site(#[target(nested)] SiteRoute),
    /// `/location/<id>/<view>`: a room, a flat, a floor with the devices in it
    Location {
        id: LocationId,
        #[target(nested, default)]
        view: LocationView,
    },
    /// `/device/<id>/<view>`; `/device/<id>` is a label's QR code, which stays valid when the
    /// device is renamed or moves to another site
    Device(#[target(nested)] DeviceRoute),
    /// `/connection` (the list) and `/connection/<kind>/<id>`: a cable, a wireless link or a
    /// tunnel
    Connection(#[target(nested)] ConnectionRoute),
    /// `/vlan` (the list of the groups with their VLANs) and `/vlan/<id>/<view>`
    Vlan(#[target(nested)] VlanRoute),
    #[target(rename = "vlan-group")]
    VlanGroup {
        id: VlanGroupId,
        #[target(nested, default)]
        view: VlanGroupView,
    },
    /// `/wlan` (the list of the groups with their WLANs) and `/wlan/<id>/<view>`
    Wlan(#[target(nested)] WlanRoute),
    #[target(rename = "wlan-group")]
    WlanGroup {
        id: WlanGroupId,
        #[target(nested, default)]
        view: WlanGroupView,
    },
    /// where devices are prepared for the field (`device::bench`); to be a site's view (Z74)
    Bench,
    /// → `/network/vpn`
    Vpn,
    /// `/tenant` and `/tenant/<owner>`: the residents, each a NetBox owner (the admins'
    /// support view of `pages::residents`)
    Tenant(#[target(nested)] TenantRoute),
    /// → `/tenant`
    Residents,
    /// → `/tenant/<owner>`
    Resident {
        id: u32,
    },
    // the paths before, each leading on to its new place (`canonical`)
    /// → `/site`
    Sites,
    /// → `/network/map`
    #[target(rename = "network-map")]
    NetworkMap,
    /// → `/network/geo`
    #[target(rename = "geo-map")]
    GeoMap,
    /// → `/network/problems`
    Condition,
    /// → `/network/software`
    Rollout,
}

impl Default for AppRoute {
    /// The start page: is the network running?
    fn default() -> Self {
        Self::network(NetworkView::Problems)
    }
}

/// The views of the network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum NetworkView {
    /// every open finding (today the condition of every device)
    #[default]
    Problems,
    /// every device with its links (`components::network_map`)
    Map,
    /// the sites at their places (`components::geo_map`)
    Geo,
    /// RouterOS of every device against its target (today the updates across sites)
    Software,
    /// the tunnels and BGP sessions of every router (`pages::vpn`)
    Vpn,
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum SiteRoute {
    /// `/site`
    #[target(index)]
    List,
    /// `/site/<id>/<view>`
    #[target(index)]
    Object {
        id: SiteId,
        #[target(nested, default)]
        view: SiteView,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum TenantRoute {
    /// `/tenant`: the support view with the first resident
    #[target(index)]
    List,
    /// `/tenant/<owner>`
    #[target(index)]
    Object {
        id: u32,
        #[target(nested, default)]
        view: TenantView,
    },
}

/// The views of a resident.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum TenantView {
    /// its sockets, devices and networks as the resident sees them, with their drafts
    #[default]
    Overview,
}

/// The views of a location.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum LocationView {
    /// the tree of the devices from here down
    #[default]
    Devices,
    /// the open problems of those devices
    Problems,
}

/// The views of a site.
#[derive(Clone, Debug, Default, PartialEq, Eq, Target)]
pub enum SiteView {
    #[default]
    Devices,
    /// the open problems of the site and its devices (`components::problems`)
    Problems,
    /// the map of its devices with OSPF (`components::network_map`)
    Map,
    /// the site at its place, with its links to other sites (`components::geo_map`)
    Geo,
    /// the automatic rollout and what an apply of each device would change
    Rollout,
    /// the bench's ports at the site (`components::bench`, Z74)
    Bench,
    /// the findings in NetBox's data of the site (`components::findings`)
    Netbox,
    /// what the devices see at their ports against NetBox's cables
    Neighbors,
    /// a device's page before, `/site/<site>/device/<id>/<tab>` → `/device/<id>/<view>`
    Device {
        id: DeviceId,
        #[target(nested)]
        view: OldDeviceTab,
    },
}

/// The tabs of a device's page before (`/site/<site>/device/<id>/<tab>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Target)]
pub enum OldDeviceTab {
    Show,
    Interfaces,
    Routeros,
    History,
}

impl From<OldDeviceTab> for DeviceView {
    fn from(tab: OldDeviceTab) -> Self {
        match tab {
            OldDeviceTab::Show => DeviceView::Overview,
            OldDeviceTab::Interfaces => DeviceView::Ports,
            OldDeviceTab::Routeros => DeviceView::Software,
            OldDeviceTab::History => DeviceView::History,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum DeviceRoute {
    /// `/device`: every device as a tree of sites and locations, filtered by the query
    #[target(index)]
    List {
        /// the search: a name, an address, a serial number
        #[target(query = "q")]
        q: Option<String>,
        /// `reached`, `unreached` or `unread` (`pages::device_list::StateFilter`)
        #[target(query = "state")]
        state: Option<String>,
        /// only those with problems
        #[target(query = "problems")]
        problems: Option<bool>,
    },
    /// `/device/<id>/<view>`
    #[target(index)]
    Object {
        id: DeviceId,
        /// a helper opened in the view, as `netbox_helper::Draft` in JSON (Z76): a reload or
        /// a link keeps it open
        #[target(query = "draft")]
        draft: Option<String>,
        #[target(nested, default)]
        view: DeviceView,
    },
}

/// What kind a connection is, as in its path (`/connection/cable/12`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConnectionKind {
    Cable,
    Link,
    Tunnel,
}

impl ConnectionKind {
    pub const ALL: [ConnectionKind; 3] = [Self::Cable, Self::Link, Self::Tunnel];
}

impl fmt::Display for ConnectionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cable => "cable",
            Self::Link => "link",
            Self::Tunnel => "tunnel",
        })
    }
}

impl FromStr for ConnectionKind {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "cable" => Ok(Self::Cable),
            "link" => Ok(Self::Link),
            "tunnel" => Ok(Self::Tunnel),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum ConnectionRoute {
    /// `/connection`, filtered by kind and search
    #[target(index)]
    List {
        /// `cable`, `link` or `tunnel`
        #[target(query = "kind")]
        kind: Option<String>,
        #[target(query = "q")]
        q: Option<String>,
        /// only those with problems (down in OSPF)
        #[target(query = "problems")]
        problems: Option<bool>,
    },
    /// `/connection/<kind>/<id>`
    #[target(index)]
    Object {
        kind: ConnectionKind,
        id: u32,
        #[target(nested, default)]
        view: ConnectionView,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum ConnectionView {
    /// both ends, the way, what NetBox says of it
    #[default]
    Overview,
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum VlanRoute {
    /// `/vlan`: the groups with their VLANs, filtered by the search
    #[target(index)]
    List {
        #[target(query = "q")]
        q: Option<String>,
    },
    /// `/vlan/<id>/<view>`
    #[target(index)]
    Object {
        id: VlanId,
        #[target(nested, default)]
        view: VlanView,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum VlanView {
    /// VID, networks, gateways, WLANs on it
    #[default]
    Overview,
    /// where it is, untagged or tagged
    Ports,
    /// who is in it now: leases and WLAN clients, read live
    Clients,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum VlanGroupView {
    #[default]
    Vlans,
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum WlanRoute {
    /// `/wlan`: the groups with their WLANs, filtered by the search
    #[target(index)]
    List {
        #[target(query = "q")]
        q: Option<String>,
    },
    /// `/wlan/<id>/<view>`
    #[target(index)]
    Object {
        id: WlanId,
        #[target(nested, default)]
        view: WlanView,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum WlanView {
    /// SSID, its VLAN, its group and the access points sending it
    #[default]
    Overview,
    /// who is connected now, at which access point, with which signal
    Clients,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum WlanGroupView {
    #[default]
    Wlans,
    /// the controller and the access points
    Aps,
}

/// The views of a device, each a tab of its head (`device::head`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum DeviceView {
    /// what is open: the changes, what is missing, the latest history
    #[default]
    Overview,
    /// its interfaces
    Ports,
    /// its cables, wireless links and tunnels (`pages::objects`)
    Connections,
    /// its VLANs, at which ports, as gateway with which networks
    Nets,
    /// the WLAN groups it is controller or access point of
    Wifi,
    /// its tunnels and BGP sessions as it reports them (`pages::vpn` for this device)
    Vpn,
    /// what an apply would change, with „Anwenden“ (`components::device::changes`)
    Changes,
    /// RouterOS, its device mode and partitions, with update and reboot
    Software,
    /// the device's history in NetBox and its log
    History,
    /// one of its ports as an object of its own (`/device/<id>/port/<interface-id>/<view>`)
    Port {
        id: u32,
        #[target(nested, default)]
        view: PortView,
    },
}

/// The views of a port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum PortView {
    /// what NetBox says of it: kind, VLANs, addresses, MTU, PoE, bridge, tags
    #[default]
    Overview,
    /// what hangs at it, to the device at the other end, with „Strecke prüfen“
    Connection,
}

impl DeviceView {
    /// The tabs in their order.
    pub const ALL: [DeviceView; 9] = [
        DeviceView::Overview,
        DeviceView::Ports,
        DeviceView::Connections,
        DeviceView::Nets,
        DeviceView::Wifi,
        DeviceView::Vpn,
        DeviceView::Changes,
        DeviceView::Software,
        DeviceView::History,
    ];
}

impl AppRoute {
    /// The list of the sites.
    pub const fn sites() -> Self {
        Self::Site(SiteRoute::List)
    }
    /// The view `view` of the site `id`.
    pub fn site(id: impl Into<SiteId>, view: SiteView) -> Self {
        Self::Site(SiteRoute::Object {
            id: id.into(),
            view,
        })
    }
    /// A device's page as it opens.
    pub fn device(device: impl Into<DeviceId>) -> Self {
        Self::device_tab(device, DeviceView::Overview)
    }
    /// The view `view` of a device's page.
    pub fn device_tab(device: impl Into<DeviceId>, view: DeviceView) -> Self {
        Self::Device(DeviceRoute::Object {
            id: device.into(),
            draft: None,
            view,
        })
    }
    /// The list of the devices, unfiltered.
    pub const fn devices() -> Self {
        Self::Device(DeviceRoute::List {
            q: None,
            state: None,
            problems: None,
        })
    }
    /// The location `id`'s view `view`.
    pub fn location(id: impl Into<LocationId>, view: LocationView) -> Self {
        Self::Location {
            id: id.into(),
            view,
        }
    }
    /// The resident (NetBox owner) `id`.
    pub fn tenant(id: u32) -> Self {
        Self::Tenant(TenantRoute::Object {
            id,
            view: TenantView::Overview,
        })
    }
    /// The list of the VLANs.
    pub const fn vlans() -> Self {
        Self::Vlan(VlanRoute::List { q: None })
    }
    /// The VLAN `id`'s view `view`.
    pub fn vlan(id: impl Into<VlanId>, view: VlanView) -> Self {
        Self::Vlan(VlanRoute::Object {
            id: id.into(),
            view,
        })
    }
    /// The list of the WLANs.
    pub const fn wlans() -> Self {
        Self::Wlan(WlanRoute::List { q: None })
    }
    /// The WLAN `id`.
    pub fn wlan(id: impl Into<WlanId>) -> Self {
        Self::wlan_view(id, WlanView::Overview)
    }
    /// The WLAN `id`'s view `view`.
    pub fn wlan_view(id: impl Into<WlanId>, view: WlanView) -> Self {
        Self::Wlan(WlanRoute::Object {
            id: id.into(),
            view,
        })
    }
    /// The list of the connections.
    pub const fn connections() -> Self {
        Self::Connection(ConnectionRoute::List {
            kind: None,
            q: None,
            problems: None,
        })
    }
    /// The connection `id` of `kind`.
    pub fn connection(kind: ConnectionKind, id: u32) -> Self {
        Self::Connection(ConnectionRoute::Object {
            kind,
            id,
            view: ConnectionView::Overview,
        })
    }
    /// The port `port` of the device `device`, its view `view`.
    pub fn port(device: impl Into<DeviceId>, port: u32, view: PortView) -> Self {
        Self::device_tab(device, DeviceView::Port { id: port, view })
    }
    /// The view `view` of a device with the helper `draft` open in it.
    pub fn device_draft(device: impl Into<DeviceId>, view: DeviceView, draft: String) -> Self {
        Self::Device(DeviceRoute::Object {
            id: device.into(),
            draft: Some(draft),
            view,
        })
    }
    /// The network's view `view`.
    pub const fn network(view: NetworkView) -> Self {
        Self::Network { view }
    }

    /// Where a path before leads now; none for a route of today.
    pub fn canonical(&self) -> Option<Self> {
        match self {
            Self::Sites => Some(Self::sites()),
            Self::NetworkMap => Some(Self::network(NetworkView::Map)),
            Self::GeoMap => Some(Self::network(NetworkView::Geo)),
            Self::Condition => Some(Self::network(NetworkView::Problems)),
            Self::Rollout => Some(Self::network(NetworkView::Software)),
            Self::Vpn => Some(Self::network(NetworkView::Vpn)),
            Self::Residents => Some(Self::Tenant(TenantRoute::List)),
            Self::Resident { id } => Some(Self::tenant(*id)),
            Self::Site(SiteRoute::Object {
                view: SiteView::Device { id, view },
                ..
            }) => Some(Self::device_tab(*id, (*view).into())),
            _ => None,
        }
    }
}

/// Goes to `route` from a struct component (a function component takes
/// `use_context::<RouterContext<AppRoute>>`).
pub fn go<C: Component>(link: &Scope<C>, route: AppRoute) {
    if let Some((router, _)) = link.context::<RouterContext<AppRoute>>(Callback::noop()) {
        router.push(route);
    }
}

#[cfg(test)]
mod test;
