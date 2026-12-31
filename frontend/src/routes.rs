//! Scope: The routes of the UI and where the old ones lead now; not what they show (`app`,
//! `pages`).
//!
//! A route is `/<type>/<id>/<view>` (docs/concepts/ui.md): the object by its NetBox id, then the
//! view of it. `/<type>` alone is the list of that type. The network has no id
//! (`/network/<view>`). Some pages have no object yet (`/bench`, `/vpn`, `/residents`); they
//! move when their object's views are built. The paths before (`/sites`, `/network-map`,
//! `/site/<id>/device/<id>/show`, …) lead on to their new place (`AppRoute::canonical`), so
//! bookmarks and links in NetBox stay valid.
use crate::ids::{DeviceId, SiteId};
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
    /// `/device/<id>/<view>`; `/device/<id>` is a label's QR code, which stays valid when the
    /// device is renamed or moves to another site
    Device(#[target(nested)] DeviceRoute),
    /// where devices are prepared for the field (`device::bench`); to be a site's view (Z74)
    Bench,
    /// → `/network/vpn`
    Vpn,
    Residents,
    /// the support view of one resident (`/resident/<owner>`, a NetBox owner's id)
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
        #[target(nested, default)]
        view: DeviceView,
    },
}

/// The views of a device, each a tab of its head (`device::head`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Target)]
pub enum DeviceView {
    /// what is open: the changes, what is missing, the latest history
    #[default]
    Overview,
    /// its interfaces
    Ports,
    /// its tunnels and BGP sessions as it reports them (`pages::vpn` for this device)
    Vpn,
    /// what an apply would change, with „Anwenden“ (`components::device::changes`)
    Changes,
    /// RouterOS, its device mode and partitions, with update and reboot
    Software,
    /// the device's history in NetBox and its log
    History,
}

impl DeviceView {
    /// The tabs in their order.
    pub const ALL: [DeviceView; 6] = [
        DeviceView::Overview,
        DeviceView::Ports,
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
