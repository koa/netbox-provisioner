//! Scope: The routes of the UI; not what they show (`app`, `pages`).
//!
//! The routes of the UI: what the masthead and the links lead to (`app` renders each one's
//! page).
use yew::{Callback, Component, html::Scope};
use yew_nested_router::{Target, prelude::RouterContext};

/// `/sites`, `/network-map` (every site), `/geo-map` (the sites at their places), `/condition` (what to check or maintain), `/bench`
/// (devices prepared for the field), `/vpn`, `/rollout`
/// (updates across sites), `/residents` and `/resident/<owner>` (the admins' support view of a
/// resident), `/site/<site>`
/// (its devices), `/site/<site>/map`, `/site/<site>/device/<device>/show` and its other tabs
/// (`interfaces`, `routeros`, `history`), `/device/<device>` (a label's QR code: goes on to the
/// device's page at its site)
#[derive(Debug, Clone, Default, PartialEq, Eq, Target)]
pub enum AppRoute {
    NotFound,
    #[default]
    Sites,
    #[target(rename = "network-map")]
    NetworkMap,
    /// the sites at their places (`components::geo_map`)
    #[target(rename = "geo-map")]
    GeoMap,
    Condition,
    /// where devices are prepared for the field (`device::bench`)
    Bench,
    /// what VPNs and BGP sessions the routers run (C22's inventory)
    Vpn,
    Rollout,
    Residents,
    /// the support view of one resident (`/resident/<owner>`)
    Resident {
        id: u32,
    },
    Site {
        id: u32,
        #[target(nested)]
        view: SiteView,
    },
    /// a device by its NetBox id alone (`/device/<id>`, a label's QR code), which stays valid
    /// when the device is renamed or moves to another site: its page at its site
    /// (`pages::device_redirect`)
    Device {
        id: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum SiteView {
    #[target(index)]
    Devices,
    Map,
    Device {
        id: u32,
        #[target(nested)]
        view: DeviceView,
    },
}
/// The tabs of a device's page, each a route of its own (the head renders them, `PageHead`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Target)]
pub enum DeviceView {
    /// what is open: the changes, what is missing, the latest history
    Show,
    Interfaces,
    /// RouterOS, its device mode and partitions, with update and reboot
    Routeros,
    /// the device's history in NetBox and its log
    History,
}

impl DeviceView {
    /// The tabs in their order.
    pub const ALL: [DeviceView; 4] = [
        DeviceView::Show,
        DeviceView::Interfaces,
        DeviceView::Routeros,
        DeviceView::History,
    ];
}

impl AppRoute {
    pub fn device(site: u32, device: u32) -> Self {
        Self::device_tab(site, device, DeviceView::Show)
    }
    /// The tab `view` of a device's page.
    pub fn device_tab(site: u32, device: u32, view: DeviceView) -> Self {
        Self::Site {
            id: site,
            view: SiteView::Device { id: device, view },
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
