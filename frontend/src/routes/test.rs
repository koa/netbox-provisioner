//! The routes there and back, and where the paths before lead.
use super::{AppRoute, DeviceView, NetworkView, SiteView};
use yew_nested_router::target::Target;

fn parse(path: &str) -> Option<AppRoute> {
    let segments = path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    AppRoute::parse_path(&segments, &[])
}

fn render(route: &AppRoute) -> String {
    format!("/{}", route.render_path().join("/"))
}

#[test]
fn every_route_comes_back_from_its_path() {
    let mut routes = vec![
        AppRoute::sites(),
        AppRoute::site(7u32, SiteView::Devices),
        AppRoute::site(7u32, SiteView::Problems),
        AppRoute::site(7u32, SiteView::Geo),
        AppRoute::site(7u32, SiteView::Rollout),
        AppRoute::site(7u32, SiteView::Bench),
        AppRoute::site(7u32, SiteView::Netbox),
        AppRoute::site(7u32, SiteView::Neighbors),
        AppRoute::site(7u32, SiteView::Map),
        AppRoute::Bench,
        AppRoute::Tenant(super::TenantRoute::List),
        AppRoute::tenant(3),
    ];
    routes.extend(
        [
            NetworkView::Problems,
            NetworkView::Map,
            NetworkView::Geo,
            NetworkView::Software,
            NetworkView::Vpn,
        ]
        .map(AppRoute::network),
    );
    routes.extend(DeviceView::ALL.map(|view| AppRoute::device_tab(42u32, view)));
    routes.push(AppRoute::devices());
    routes.extend([
        AppRoute::vlans(),
        AppRoute::vlan(5u32, super::VlanView::Overview),
        AppRoute::vlan(5u32, super::VlanView::Ports),
        AppRoute::vlan(5u32, super::VlanView::Clients),
        AppRoute::wlan_view(6u32, super::WlanView::Clients),
        AppRoute::VlanGroup {
            id: 2u32.into(),
            view: super::VlanGroupView::Vlans,
        },
        AppRoute::wlans(),
        AppRoute::wlan(6u32),
        AppRoute::WlanGroup {
            id: 3u32.into(),
            view: super::WlanGroupView::Aps,
        },
        AppRoute::connections(),
        AppRoute::port(42u32, 1202, super::PortView::Overview),
        AppRoute::port(42u32, 1202, super::PortView::Connection),
        AppRoute::location(8u32, super::LocationView::Devices),
        AppRoute::location(8u32, super::LocationView::Problems),
    ]);
    routes.extend(super::ConnectionKind::ALL.map(|kind| AppRoute::connection(kind, 12)));
    for route in routes {
        let path = render(&route);
        assert_eq!(parse(&path), Some(route), "{path}");
    }
}

#[test]
fn the_paths_are_type_id_view() {
    assert_eq!(render(&AppRoute::sites()), "/site");
    assert_eq!(render(&AppRoute::site(7u32, SiteView::Map)), "/site/7/map");
    assert_eq!(
        render(&AppRoute::device_tab(42u32, DeviceView::Software)),
        "/device/42/software"
    );
    assert_eq!(render(&AppRoute::network(NetworkView::Geo)), "/network/geo");
}

#[test]
fn an_object_without_a_view_opens_on_its_first() {
    assert_eq!(parse("/device/42"), Some(AppRoute::device(42u32)));
    assert_eq!(
        parse("/site/7"),
        Some(AppRoute::site(7u32, SiteView::Devices))
    );
    assert_eq!(
        parse("/network"),
        Some(AppRoute::network(NetworkView::Problems))
    );
}

#[test]
fn the_paths_before_lead_to_their_new_place() {
    let cases = [
        ("/sites", "/site"),
        ("/network-map", "/network/map"),
        ("/geo-map", "/network/geo"),
        ("/condition", "/network/problems"),
        ("/rollout", "/network/software"),
        ("/vpn", "/network/vpn"),
        ("/residents", "/tenant"),
        ("/resident/3", "/tenant/3/overview"),
        ("/site/7/device/42/show", "/device/42/overview"),
        ("/site/7/device/42/interfaces", "/device/42/ports"),
        ("/site/7/device/42/routeros", "/device/42/software"),
        ("/site/7/device/42/history", "/device/42/history"),
    ];
    for (before, now) in cases {
        let route = parse(before).unwrap_or_else(|| panic!("{before} parses"));
        let canonical = route
            .canonical()
            .unwrap_or_else(|| panic!("{before} leads on"));
        assert_eq!(render(&canonical), now, "{before}");
        assert_eq!(canonical.canonical(), None, "{now} is final");
    }
}

#[test]
fn a_list_keeps_its_filters_in_the_query() {
    let route = AppRoute::Device(super::DeviceRoute::List {
        q: Some("lab hex".into()),
        state: Some("unreached".into()),
        problems: Some(true),
    });
    let mut url = reqwest::Url::parse("http://provisioner.example/").unwrap();
    route.append_url(&mut url).unwrap();
    assert_eq!(
        url.as_str(),
        "http://provisioner.example/device?q=lab+hex&state=unreached&problems=true"
    );
    let query = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned().into(), v.into_owned().into()))
        .collect::<Vec<(std::borrow::Cow<str>, std::borrow::Cow<str>)>>();
    assert_eq!(AppRoute::parse_path(&["device"], &query), Some(route));
    assert_eq!(parse("/device"), Some(AppRoute::devices()));
}

#[test]
fn a_connection_has_its_kind_in_the_path() {
    assert_eq!(
        render(&AppRoute::connection(super::ConnectionKind::Cable, 12)),
        "/connection/cable/12/overview"
    );
    assert_eq!(
        parse("/connection/link/3"),
        Some(AppRoute::connection(super::ConnectionKind::Link, 3))
    );
    assert_eq!(parse("/connection/rope/3"), None);
    assert_eq!(
        parse("/vlan-group/2"),
        Some(AppRoute::VlanGroup {
            id: 2u32.into(),
            view: super::VlanGroupView::Vlans,
        })
    );
}

#[test]
fn ids_that_are_no_numbers_find_nothing() {
    assert_eq!(parse("/device/lab-sxt-a"), None);
    assert_eq!(parse("/site/lab/map"), None);
}
