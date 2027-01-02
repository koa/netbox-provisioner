//! Scope: The pages of the VLANs, WLANs, their groups and the connections, lists and objects;
//! not reading them (`backend::topology::objects`).
//!
//! docs/concepts/ui.md (U7): each object with a head (its type, name, „In NetBox“) and its
//! views as tabs; the lists as trees of the groups, the search in the query. Everything comes
//! from NetBox in one query per view, no device is asked; a device or port is a link to its
//! page in the provisioner, NetBox only behind the explicit link.
use crate::{
    components::{
        device::link_check::LinkCheckModal,
        findings::external_link,
        frame::page_head::HeadCard,
        resident::network_devices::NetworkDevicesView,
        widgets::{facts::Facts, popup::Select, table::plain_head},
    },
    error::FrontendError,
    graphql::{
        authenticated::{
            network_map::MapEdgeState,
            objects::{
                ConnectionKind as Kind, ConnectionObject, ConnectionStates, Connections,
                VlanGroupObject, VlanGroups, VlanObject, WlanGroupObject, WlanGroups, WlanObject,
            },
            types::{DeviceRef, InterfaceRef, VlanRef},
        },
        request,
    },
    i18n::objects as t,
    routes::{
        AppRoute, ConnectionKind, ConnectionRoute, PortView, VlanGroupView, VlanRoute, VlanView,
        WlanGroupView, WlanRoute, WlanView,
    },
    target::chosen,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle, Color,
    ComposableTable, DescriptionGroup, Label, Spinner, SpinnerSize, Stack, Switch, TabRouterItem,
    TableBody, TableData, TableGridMode, TableMode, TableRow, TabsRouter, TextInput,
};
use std::{collections::HashMap, fmt};
use yew::{
    Callback, Component, Context, Html, Properties, html, html_nested, platform::spawn_local,
};
use yew_nested_router::{components::Link, prelude::RouterContext};

#[cfg(test)]
mod test;

/// Which page of the objects.
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectPage {
    Vlans {
        q: Option<String>,
    },
    Vlan {
        id: u32,
        view: VlanView,
    },
    VlanGroup {
        id: u32,
        view: VlanGroupView,
    },
    Wlans {
        q: Option<String>,
    },
    Wlan {
        id: u32,
        view: WlanView,
    },
    WlanGroup {
        id: u32,
        view: WlanGroupView,
    },
    Connections {
        kind: Option<String>,
        q: Option<String>,
        /// only those down in OSPF
        problems: bool,
    },
    Connection {
        kind: ConnectionKind,
        id: u32,
    },
    /// a device's views of the same data: its connections, its VLANs, its WLAN groups
    DeviceConnections {
        device: u32,
    },
    DeviceNets {
        device: u32,
    },
    DeviceWifi {
        device: u32,
    },
}

impl ObjectPage {
    /// The page of `route`, if it is one of these.
    pub fn of(route: &AppRoute) -> Option<Self> {
        Some(match route.clone() {
            AppRoute::Vlan(VlanRoute::List { q }) => Self::Vlans { q },
            AppRoute::Vlan(VlanRoute::Object { id, view }) => Self::Vlan { id: id.get(), view },
            AppRoute::VlanGroup { id, view } => Self::VlanGroup { id: id.get(), view },
            AppRoute::Wlan(WlanRoute::List { q }) => Self::Wlans { q },
            AppRoute::Wlan(WlanRoute::Object { id, view }) => Self::Wlan { id: id.get(), view },
            AppRoute::WlanGroup { id, view } => Self::WlanGroup { id: id.get(), view },
            AppRoute::Connection(ConnectionRoute::List { kind, q, problems }) => {
                Self::Connections {
                    kind,
                    q,
                    problems: problems.unwrap_or_default(),
                }
            }
            AppRoute::Connection(ConnectionRoute::Object { kind, id, .. }) => {
                Self::Connection { kind, id }
            }
            _ => return None,
        })
    }
}

/// What was read for the page.
#[derive(Debug, Clone)]
pub enum Data {
    Vlans(String, Vec<VlanGroupObject>),
    Wlans(String, Vec<WlanGroupObject>),
    Connections(String, Vec<ConnectionObject>),
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ObjectsProps {
    pub page: ObjectPage,
}

pub struct Objects {
    data: Option<Result<Data, FrontendError>>,
    /// each link's state in the LSDB by its ends' interface ids (the lower first), read on its
    /// own for the connections' list; none while read, or where the LSDB couldn't be read
    states: Option<Option<HashMap<(i32, i32), MapEdgeState>>>,
    /// „Strecke prüfen“ open for this end of a connection
    link_check: Option<InterfaceRef>,
}

pub enum ObjectsMsg {
    /// what was read for the page that needed it; one for another kind of page came late
    Data(Need, Result<Data, FrontendError>),
    /// „Strecke prüfen“ from this end, or closed
    LinkCheck(Option<InterfaceRef>),
    /// a list's filter changed: typing replaces the address, a choice pushes it
    Go(AppRoute, bool),
    /// the links' states in the LSDB (`Objects.states`)
    States(Option<HashMap<(i32, i32), MapEdgeState>>),
}

/// The query a page needs, by its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Vlans,
    Wlans,
    Connections,
}

fn need(page: &ObjectPage) -> Need {
    match page {
        ObjectPage::Vlans { .. }
        | ObjectPage::Vlan { .. }
        | ObjectPage::VlanGroup { .. }
        | ObjectPage::DeviceNets { .. } => Need::Vlans,
        ObjectPage::Wlans { .. }
        | ObjectPage::Wlan { .. }
        | ObjectPage::WlanGroup { .. }
        | ObjectPage::DeviceWifi { .. } => Need::Wlans,
        ObjectPage::Connections { .. }
        | ObjectPage::Connection { .. }
        | ObjectPage::DeviceConnections { .. } => Need::Connections,
    }
}

impl Objects {
    fn read(ctx: &Context<Self>) {
        let scope = ctx.link().clone();
        let need = need(&ctx.props().page);
        spawn_local(async move {
            let data = match need {
                Need::Vlans => request(scope.clone(), VlanGroups::build(()))
                    .await
                    .map(|d| Data::Vlans(d.topology.netbox_url, d.topology.vlan_groups)),
                Need::Wlans => request(scope.clone(), WlanGroups::build(()))
                    .await
                    .map(|d| Data::Wlans(d.topology.netbox_url, d.topology.wlan_groups)),
                Need::Connections => request(scope.clone(), Connections::build(()))
                    .await
                    .map(|d| Data::Connections(d.topology.netbox_url, d.topology.connections)),
            };
            scope.send_message(ObjectsMsg::Data(need, data));
        });
    }
    /// The links' states for the connections' list, which shows without them first.
    fn read_states(ctx: &Context<Self>) {
        if !matches!(ctx.props().page, ObjectPage::Connections { .. }) {
            return;
        }
        let scope = ctx.link().clone();
        spawn_local(async move {
            let states = request(scope.clone(), ConnectionStates::build(()))
                .await
                .ok()
                .map(|data| {
                    data.topology
                        .network_state
                        .edges
                        .into_iter()
                        .map(|edge| (link_key(edge.a.id, edge.b.id), edge.state))
                        .collect()
                });
            scope.send_message(ObjectsMsg::States(states));
        });
    }
}

/// A link by its ends' interface ids, the lower first.
fn link_key(a: i32, b: i32) -> (i32, i32) {
    (a.min(b), a.max(b))
}

impl Component for Objects {
    type Message = ObjectsMsg;
    type Properties = ObjectsProps;

    fn create(ctx: &Context<Self>) -> Self {
        Self::read(ctx);
        Self::read_states(ctx);
        Self {
            data: None,
            states: None,
            link_check: None,
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        // „Strecke prüfen“ belongs to the page it was opened on
        if old.page != ctx.props().page {
            self.link_check = None;
        }
        // another kind of object needs another query; within one, the data stays
        if need(&old.page) != need(&ctx.props().page) {
            self.data = None;
            Self::read(ctx);
        }
        let list = |page: &ObjectPage| matches!(page, ObjectPage::Connections { .. });
        if list(&ctx.props().page) && !list(&old.page) {
            self.states = None;
            Self::read_states(ctx);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ObjectsMsg::LinkCheck(end) => {
                self.link_check = end;
                true
            }
            // an answer for the page before: the read for this one is on its way
            ObjectsMsg::Data(read_for, _) if read_for != need(&ctx.props().page) => false,
            ObjectsMsg::Data(_, data) => {
                self.data = Some(data);
                true
            }
            ObjectsMsg::States(states) => {
                self.states = Some(states);
                true
            }
            ObjectsMsg::Go(route, push) => {
                if let Some((router, _)) = ctx
                    .link()
                    .context::<RouterContext<AppRoute>>(Callback::noop())
                {
                    match push {
                        true => router.push(route),
                        false => router.replace(route),
                    }
                }
                false
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let page = &ctx.props().page;
        let data = match &self.data {
            None => return html!(<Spinner size={SpinnerSize::Lg} aria_label={t::LOADING}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(data)) => data,
        };
        let link = ctx.link();
        match (page, data) {
            (ObjectPage::Vlans { q }, Data::Vlans(_, groups)) => {
                let search = link.callback(|q: String| {
                    ObjectsMsg::Go(
                        AppRoute::Vlan(VlanRoute::List {
                            q: Some(q).filter(|q| !q.is_empty()),
                        }),
                        false,
                    )
                });
                vlan_list(groups, q.as_deref().unwrap_or_default(), search)
            }
            (ObjectPage::Vlan { id, view }, Data::Vlans(netbox, groups)) => groups
                .iter()
                .flat_map(|group| &group.vlans)
                .find(|vlan| vlan.id as u32 == *id)
                .map_or_else(not_found, |vlan| vlan_page(netbox, vlan, *view)),
            (ObjectPage::VlanGroup { id, .. }, Data::Vlans(netbox, groups)) => groups
                .iter()
                .find(|group| group.id as u32 == *id)
                .map_or_else(not_found, |group| vlan_group_page(netbox, group)),
            (ObjectPage::Wlans { q }, Data::Wlans(_, groups)) => {
                let search = link.callback(|q: String| {
                    ObjectsMsg::Go(
                        AppRoute::Wlan(WlanRoute::List {
                            q: Some(q).filter(|q| !q.is_empty()),
                        }),
                        false,
                    )
                });
                wlan_list(groups, q.as_deref().unwrap_or_default(), search)
            }
            (ObjectPage::Wlan { id, view }, Data::Wlans(netbox, groups)) => groups
                .iter()
                .flat_map(|group| group.wlans.iter().map(move |wlan| (group, wlan)))
                .find(|(_, wlan)| wlan.id as u32 == *id)
                .map_or_else(not_found, |(group, wlan)| {
                    wlan_page(netbox, group, wlan, *view)
                }),
            (ObjectPage::WlanGroup { id, view }, Data::Wlans(netbox, groups)) => groups
                .iter()
                .find(|group| group.id as u32 == *id)
                .map_or_else(not_found, |group| wlan_group_page(netbox, group, *view)),
            (ObjectPage::Connections { kind, q, problems }, Data::Connections(_, connections)) => {
                let filter = ConnectionFilter {
                    kind: kind.as_deref().and_then(|kind| kind.parse().ok()),
                    q: q.clone().unwrap_or_default(),
                    problems: *problems,
                };
                let on_kind = {
                    let filter = filter.clone();
                    link.callback(move |kind: KindChoice| {
                        let filter = ConnectionFilter {
                            kind: kind.0,
                            ..filter.clone()
                        };
                        ObjectsMsg::Go(connection_list_route(&filter), true)
                    })
                };
                let on_search = {
                    let filter = filter.clone();
                    link.callback(move |q: String| {
                        let filter = ConnectionFilter {
                            q,
                            ..filter.clone()
                        };
                        ObjectsMsg::Go(connection_list_route(&filter), false)
                    })
                };
                let on_problems = {
                    let filter = filter.clone();
                    link.callback(move |problems: bool| {
                        let filter = ConnectionFilter {
                            problems,
                            ..filter.clone()
                        };
                        ObjectsMsg::Go(connection_list_route(&filter), true)
                    })
                };
                connection_list(
                    connections,
                    self.states.as_ref(),
                    &filter,
                    ListCallbacks {
                        on_kind,
                        on_search,
                        on_problems,
                    },
                )
            }
            (ObjectPage::Connection { kind, id }, Data::Connections(netbox, connections)) => {
                connections
                    .iter()
                    .find(|c| same_kind(c.kind, *kind) && c.id as u32 == *id)
                    .map_or_else(not_found, |c| {
                        let check = link.callback(|end| ObjectsMsg::LinkCheck(Some(end)));
                        let modal = self.link_check.as_ref().map(|end| {
                            let device = end.device.id as u32;
                            html! {
                                <LinkCheckModal id={device} target={chosen(device)}
                                    interface={end.id as u32} name={end.name.clone()}
                                    onclose={link.callback(|()| ObjectsMsg::LinkCheck(None))}/>
                            }
                        });
                        html!(<>{connection_page(netbox, c, check)}{modal}</>)
                    })
            }
            (ObjectPage::DeviceConnections { device }, Data::Connections(_, connections)) => {
                device_connections(connections, *device)
            }
            (ObjectPage::DeviceNets { device }, Data::Vlans(_, groups)) => {
                device_nets(groups, *device)
            }
            (ObjectPage::DeviceWifi { device }, Data::Wlans(_, groups)) => {
                device_wifi(groups, *device)
            }
            // the data of the page before while the new one is read
            _ => html!(<Spinner size={SpinnerSize::Lg} aria_label={t::LOADING}/>),
        }
    }
}

fn not_found() -> Html {
    html!(<Alert inline=true r#type={AlertType::Warning} title={t::NOT_FOUND}/>)
}

fn same_kind(kind: Kind, route: ConnectionKind) -> bool {
    matches!(
        (kind, route),
        (Kind::Cable, ConnectionKind::Cable)
            | (Kind::Link, ConnectionKind::Link)
            | (Kind::Tunnel, ConnectionKind::Tunnel)
    )
}

pub(crate) fn route_kind(kind: Kind) -> Option<ConnectionKind> {
    match kind {
        Kind::Cable => Some(ConnectionKind::Cable),
        Kind::Link => Some(ConnectionKind::Link),
        Kind::Tunnel => Some(ConnectionKind::Tunnel),
        Kind::Other => None,
    }
}

pub(crate) fn kind_word(kind: Option<ConnectionKind>) -> &'static str {
    match kind {
        None => t::KIND_ALL,
        Some(ConnectionKind::Cable) => t::KIND_CABLE,
        Some(ConnectionKind::Link) => t::KIND_LINK,
        Some(ConnectionKind::Tunnel) => t::KIND_TUNNEL,
    }
}

/// The choice of the kind in the list's filter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct KindChoice(Option<ConnectionKind>);

impl fmt::Display for KindChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(kind_word(self.0))
    }
}

fn connection_list_route(filter: &ConnectionFilter) -> AppRoute {
    AppRoute::Connection(ConnectionRoute::List {
        kind: filter.kind.map(|kind| kind.to_string()),
        q: Some(filter.q.clone()).filter(|q| !q.is_empty()),
        problems: filter.problems.then_some(true),
    })
}

/// A VLAN as a link to its page, by VID and name.
pub(crate) fn vlan_link(vlan: &VlanRef) -> Html {
    let to = AppRoute::vlan(vlan.id as u32, VlanView::Overview);
    html!(<Link<AppRoute> {to}>{t::vlan(vlan.vid, &vlan.name)}</Link<AppRoute>>)
}

/// What NetBox says of a connection besides its ends: a cable's type, a tunnel's name,
/// encapsulation and status.
pub(crate) fn connection_detail(connection: &ConnectionObject) -> Option<String> {
    let parts = connection
        .name
        .iter()
        .chain(&connection.cable_type)
        .chain(&connection.encapsulation)
        .chain(&connection.status)
        .cloned()
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A device as a link to its page.
fn device_link(device: &DeviceRef) -> Html {
    html! {
        <Link<AppRoute> to={AppRoute::device(device.id as u32)}>{device.name.clone()}</Link<AppRoute>>
    }
}

/// A port as a link to its page.
pub(crate) fn port_link(port: &InterfaceRef) -> Html {
    let to = AppRoute::port(port.device.id as u32, port.id as u32, PortView::Overview);
    html! {
        <Link<AppRoute> {to}>{format!("{} {}", port.device.name, port.name)}</Link<AppRoute>>
    }
}

/// The head of an object: its type above, its name, „In NetBox“, its views as tabs.
fn head(kind: &'static str, name: &str, netbox: String, tabs: Html) -> Html {
    let actions = external_link(netbox, html!({ t::IN_NETBOX }));
    html! {<>
        <HeadCard title={name.to_string()} {actions}
            facts={html!(<span class="pf-v6-u-text-color-subtle">{kind}</span>)}/>
        {tabs}
    </>}
}

fn tabs(items: Vec<(AppRoute, &'static str)>) -> Html {
    let items = items
        .into_iter()
        .map(|(to, title)| html_nested!(<TabRouterItem<AppRoute> {to} {title}/>));
    html! {
        <div class="page-tabs"><TabsRouter<AppRoute>>{ for items }</TabsRouter<AppRoute>></div>
    }
}

fn card(title: &'static str, body: Html) -> Html {
    html! {
        <Card>
            <CardHeader><CardTitle>{title}</CardTitle></CardHeader>
            <CardBody>{body}</CardBody>
        </Card>
    }
}

pub(crate) fn joined(items: Vec<Html>) -> Html {
    if items.is_empty() {
        return html!({ t::NONE_HERE });
    }
    let mut out = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            out.push(html!({ ", " }));
        }
        out.push(item);
    }
    html!({ for out })
}

/// Whether `needle` is in any of `words`, case aside; an empty one is in all.
pub fn matches(needle: &str, words: &[&str]) -> bool {
    let needle = needle.trim().to_lowercase();
    needle.is_empty() || words.iter().any(|w| w.to_lowercase().contains(&needle))
}

fn vlan_matches(vlan: &VlanObject, needle: &str) -> bool {
    let vid = vlan.vid.to_string();
    let mut words = vec![vlan.name.as_str(), vid.as_str(), vlan.group.name.as_str()];
    words.extend(vlan.prefixes.iter().map(String::as_str));
    words.extend(vlan.gateways.iter().map(|d| d.name.as_str()));
    words.extend(vlan.ports.iter().map(|p| p.interface.device.name.as_str()));
    matches(needle, &words)
}

fn search_bar(placeholder: &'static str, value: &str, on: Callback<String>) -> Html {
    html! {
        <div class="row-buttons">
            <TextInput value={value.to_string()} {placeholder} onchange={on}/>
        </div>
    }
}

fn vlan_list(groups: &[VlanGroupObject], q: &str, on_search: Callback<String>) -> Html {
    let total = groups.iter().map(|g| g.vlans.len()).sum::<usize>();
    let mut rows = Vec::new();
    let mut shown = 0;
    for group in groups {
        let kept = group
            .vlans
            .iter()
            .filter(|vlan| vlan_matches(vlan, q))
            .collect::<Vec<_>>();
        if kept.is_empty() {
            continue;
        }
        shown += kept.len();
        let to = AppRoute::VlanGroup {
            id: (group.id as u32).into(),
            view: VlanGroupView::Vlans,
        };
        rows.push(html! {
            <TableRow key={format!("group {}", group.id)}>
                <TableData colspan={4}>
                    <Link<AppRoute> {to}><strong>{group.name.clone()}</strong></Link<AppRoute>>
                </TableData>
            </TableRow>
        });
        rows.extend(kept.into_iter().map(vlan_row));
    }
    list_card(
        t::VLANS,
        search_bar(t::SEARCH, q, on_search),
        shown,
        total,
        &[t::VLAN, t::NETWORKS, t::GATEWAYS, t::TAB_WLANS],
        rows,
    )
}

fn vlan_row(vlan: &VlanObject) -> Html {
    let to = AppRoute::vlan(vlan.id as u32, VlanView::Overview);
    html! {
        <TableRow key={vlan.id}>
            <TableData data_label={t::VLAN}>
                <Link<AppRoute> {to}>{t::vlan(vlan.vid, &vlan.name)}</Link<AppRoute>>
            </TableData>
            <TableData data_label={t::NETWORKS}>{vlan.prefixes.join(", ")}</TableData>
            <TableData data_label={t::GATEWAYS}>
                {joined(vlan.gateways.iter().map(device_link).collect())}
            </TableData>
            <TableData data_label={t::TAB_WLANS}>
                {joined(vlan.wlans.iter().map(|w| html! {
                    <Link<AppRoute> to={AppRoute::wlan(w.id as u32)}>{w.name.clone()}</Link<AppRoute>>
                }).collect())}
            </TableData>
        </TableRow>
    }
}

fn list_card(
    title: &'static str,
    toolbar: Html,
    shown: usize,
    total: usize,
    columns: &[&'static str],
    rows: Vec<Html>,
) -> Html {
    html! {<>
        <HeadCard title={title}/>
        <Card>
            <CardBody>
                {toolbar}
                <p>{t::hits(shown, total)}</p>
                if rows.is_empty() {
                    <p>{t::NONE}</p>
                } else {
                    <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                        {plain_head(columns)}
                        <TableBody>{ for rows }</TableBody>
                    </ComposableTable>
                }
            </CardBody>
        </Card>
    </>}
}

fn vlan_page(netbox: &str, vlan: &VlanObject, view: VlanView) -> Html {
    let id = vlan.id as u32;
    let tabs = tabs(vec![
        (AppRoute::vlan(id, VlanView::Overview), t::TAB_OVERVIEW),
        (AppRoute::vlan(id, VlanView::Ports), t::TAB_PORTS),
        (AppRoute::vlan(id, VlanView::Clients), t::TAB_CLIENTS),
    ]);
    let group = AppRoute::VlanGroup {
        id: (vlan.group.id as u32).into(),
        view: VlanGroupView::Vlans,
    };
    let body = match view {
        VlanView::Overview => card(
            t::TAB_OVERVIEW,
            html! {
                <Facts>
                    <DescriptionGroup term={t::VID}>{vlan.vid.to_string()}</DescriptionGroup>
                    <DescriptionGroup term={t::GROUP}>
                        <Link<AppRoute> to={group}>{vlan.group.name.clone()}</Link<AppRoute>>
                    </DescriptionGroup>
                    if let Some(vni) = vlan.vni {
                        <DescriptionGroup term={t::VNI}>{vni.to_string()}</DescriptionGroup>
                    }
                    <DescriptionGroup term={t::NETWORKS}>{joined(vlan.prefixes.iter().map(|p| html!({ p.clone() })).collect())}</DescriptionGroup>
                    <DescriptionGroup term={t::GATEWAYS}>
                        if vlan.gateways.is_empty() {
                            {t::NO_GATEWAY}
                        } else {
                            {joined(vlan.gateways.iter().map(device_link).collect())}
                        }
                    </DescriptionGroup>
                    <DescriptionGroup term={t::TAB_WLANS}>
                        {joined(vlan.wlans.iter().map(|w| html! {
                            <Link<AppRoute> to={AppRoute::wlan(w.id as u32)}>{w.name.clone()}</Link<AppRoute>>
                        }).collect())}
                    </DescriptionGroup>
                </Facts>
            },
        ),
        VlanView::Clients => card(
            t::TAB_CLIENTS,
            html!(<NetworkDevicesView key={id} resident={None::<i32>} vlan={id as i32}/>),
        ),
        VlanView::Ports => {
            let rows = vlan.ports.iter().map(|port| {
                html_nested! {
                    <TableRow>
                        <TableData data_label={t::COL_DEVICE}>{device_link(&port.interface.device)}</TableData>
                        <TableData data_label={t::COL_PORT}>{port_link(&port.interface)}</TableData>
                        <TableData data_label={t::COL_MODE}>
                            {if port.tagged { t::TAGGED } else { t::UNTAGGED }}
                        </TableData>
                    </TableRow>
                }
            });
            card(
                t::TAB_PORTS,
                html! {
                    <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                        {plain_head(&[t::COL_DEVICE, t::COL_PORT, t::COL_MODE])}
                        <TableBody>{ for rows }</TableBody>
                    </ComposableTable>
                },
            )
        }
    };
    html! {
        <Stack gutter=true>
            {head(t::VLAN, &t::vlan(vlan.vid, &vlan.name), format!("{netbox}ipam/vlans/{id}/"), tabs)}
            {body}
        </Stack>
    }
}

fn vlan_group_page(netbox: &str, group: &VlanGroupObject) -> Html {
    let id = group.id as u32;
    let tabs = tabs(vec![(
        AppRoute::VlanGroup {
            id: id.into(),
            view: VlanGroupView::Vlans,
        },
        t::TAB_VLANS,
    )]);
    let rows = group.vlans.iter().map(vlan_row).collect::<Vec<_>>();
    html! {
        <Stack gutter=true>
            {head(t::VLAN_GROUP, &group.name, format!("{netbox}ipam/vlan-groups/{id}/"), tabs)}
            <Card>
                <CardBody>
                    <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                        {plain_head(&[t::VLAN, t::NETWORKS, t::GATEWAYS, t::TAB_WLANS])}
                        <TableBody>{ for rows }</TableBody>
                    </ComposableTable>
                </CardBody>
            </Card>
        </Stack>
    }
}

fn wlan_matches(group: &WlanGroupObject, wlan: &WlanObject, needle: &str) -> bool {
    let vid = wlan.vlan.as_ref().map(|v| v.vid.to_string());
    let mut words = vec![wlan.ssid.as_str(), group.name.as_str()];
    words.extend(wlan.vlan.as_ref().map(|v| v.name.as_str()));
    words.extend(vid.as_deref());
    words.extend(group.aps.iter().map(|d| d.name.as_str()));
    words.extend(group.controller.as_ref().map(|d| d.name.as_str()));
    matches(needle, &words)
}

fn enabled_label(enabled: bool) -> Html {
    match enabled {
        true => {
            html!(<Label compact=true color={patternfly_yew::prelude::Color::Green} label={t::ENABLED}/>)
        }
        false => html!(<Label compact=true label={t::DISABLED}/>),
    }
}

fn wlan_row(wlan: &WlanObject) -> Html {
    html! {
        <TableRow key={wlan.id}>
            <TableData data_label={t::SSID}>
                <Link<AppRoute> to={AppRoute::wlan(wlan.id as u32)}>{wlan.ssid.clone()}</Link<AppRoute>>
            </TableData>
            <TableData data_label={t::STATE}>{enabled_label(wlan.enabled)}</TableData>
            <TableData data_label={t::ON_VLAN}>
                if let Some(vlan) = &wlan.vlan {
                    {vlan_link(vlan)}
                }
            </TableData>
        </TableRow>
    }
}

fn wlan_list(groups: &[WlanGroupObject], q: &str, on_search: Callback<String>) -> Html {
    let total = groups.iter().map(|g| g.wlans.len()).sum::<usize>();
    let mut rows = Vec::new();
    let mut shown = 0;
    for group in groups {
        let kept = group
            .wlans
            .iter()
            .filter(|wlan| wlan_matches(group, wlan, q))
            .collect::<Vec<_>>();
        if kept.is_empty() {
            continue;
        }
        shown += kept.len();
        let to = AppRoute::WlanGroup {
            id: (group.id as u32).into(),
            view: WlanGroupView::Wlans,
        };
        rows.push(html! {
            <TableRow key={format!("group {}", group.id)}>
                <TableData colspan={3}>
                    <Link<AppRoute> {to}><strong>{group.name.clone()}</strong></Link<AppRoute>>
                </TableData>
            </TableRow>
        });
        rows.extend(kept.into_iter().map(wlan_row));
    }
    list_card(
        t::WLANS,
        search_bar(t::SEARCH, q, on_search),
        shown,
        total,
        &[t::SSID, t::STATE, t::ON_VLAN],
        rows,
    )
}

fn wlan_page(netbox: &str, group: &WlanGroupObject, wlan: &WlanObject, view: WlanView) -> Html {
    let id = wlan.id as u32;
    let group_route = AppRoute::WlanGroup {
        id: (group.id as u32).into(),
        view: WlanGroupView::Wlans,
    };
    let tabs = tabs(vec![
        (AppRoute::wlan_view(id, WlanView::Overview), t::TAB_OVERVIEW),
        (AppRoute::wlan_view(id, WlanView::Clients), t::TAB_CLIENTS),
    ]);
    let aps = group.aps.iter().map(device_link).collect::<Vec<_>>();
    let body = match view {
        WlanView::Overview => card(
            t::TAB_OVERVIEW,
            html! {
                <Facts>
                    <DescriptionGroup term={t::STATE}>{enabled_label(wlan.enabled)}</DescriptionGroup>
                    <DescriptionGroup term={t::ON_VLAN}>
                        if let Some(vlan) = &wlan.vlan {
                            {vlan_link(vlan)}
                        } else {
                            {t::NONE_HERE}
                        }
                    </DescriptionGroup>
                    <DescriptionGroup term={t::GROUP}>
                        <Link<AppRoute> to={group_route}>{group.name.clone()}</Link<AppRoute>>
                    </DescriptionGroup>
                    <DescriptionGroup term={t::CONTROLLER}>
                        {group.controller.as_ref().map(device_link).unwrap_or_else(|| html!({ t::NONE_HERE }))}
                    </DescriptionGroup>
                    <DescriptionGroup term={t::TAB_APS}>{joined(aps)}</DescriptionGroup>
                </Facts>
            },
        ),
        // the clients are read through its VLAN, those of this SSID
        WlanView::Clients => card(
            t::TAB_CLIENTS,
            match &wlan.vlan {
                Some(vlan) => html! {
                    <NetworkDevicesView key={id} resident={None::<i32>} vlan={vlan.id}
                        ssid={Some(wlan.ssid.clone())}/>
                },
                None => html!(<p>{t::NO_VLAN_NO_CLIENTS}</p>),
            },
        ),
    };
    html! {
        <Stack gutter=true>
            {head(t::WLAN, &wlan.ssid, format!("{netbox}wireless/wireless-lans/{id}/"), tabs)}
            {body}
        </Stack>
    }
}

fn wlan_group_page(netbox: &str, group: &WlanGroupObject, view: WlanGroupView) -> Html {
    let id = group.id as u32;
    let route = |view| AppRoute::WlanGroup {
        id: id.into(),
        view,
    };
    let tabs = tabs(vec![
        (route(WlanGroupView::Wlans), t::TAB_WLANS),
        (route(WlanGroupView::Aps), t::TAB_APS),
    ]);
    let body = match view {
        WlanGroupView::Wlans => html! {
            <Card><CardBody>
                <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                    {plain_head(&[t::SSID, t::STATE, t::ON_VLAN])}
                    <TableBody>{ for group.wlans.iter().map(wlan_row) }</TableBody>
                </ComposableTable>
            </CardBody></Card>
        },
        WlanGroupView::Aps => card(
            t::TAB_APS,
            html! {
                <Facts>
                    <DescriptionGroup term={t::CONTROLLER}>
                        {group.controller.as_ref().map(device_link).unwrap_or_else(|| html!({ t::NONE_HERE }))}
                    </DescriptionGroup>
                    if let Some(vlan) = &group.management_vlan {
                        <DescriptionGroup term={t::MANAGEMENT_VLAN}>
                            {vlan_link(vlan)}
                        </DescriptionGroup>
                    }
                    <DescriptionGroup term={t::TAB_APS}>
                        {joined(group.aps.iter().map(device_link).collect())}
                    </DescriptionGroup>
                </Facts>
            },
        ),
    };
    html! {
        <Stack gutter=true>
            {head(t::WLAN_GROUP, &group.name, format!("{netbox}wireless/wireless-lan-groups/{id}/"), tabs)}
            {body}
        </Stack>
    }
}

/// What the list of the connections is filtered by.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionFilter {
    pub kind: Option<ConnectionKind>,
    pub q: String,
    /// only those down in OSPF (`is_problem`)
    pub problems: bool,
}

/// Whether `connection` passes `filter`: the kind, and the search in its name, its ends'
/// devices and ports, its details.
pub fn keep_connection(connection: &ConnectionObject, filter: &ConnectionFilter) -> bool {
    let kind_ok = filter
        .kind
        .is_none_or(|kind| route_kind(connection.kind) == Some(kind));
    let mut words = vec![
        connection.a.device.name.as_str(),
        connection.a.name.as_str(),
    ];
    words.extend(connection.name.as_deref());
    words.extend(connection.cable_type.as_deref());
    words.extend(connection.encapsulation.as_deref());
    words.extend(connection.status.as_deref());
    if let Some(b) = &connection.b {
        words.extend([b.device.name.as_str(), b.name.as_str()]);
    }
    kind_ok && matches(&filter.q, &words)
}

fn connection_title(connection: &ConnectionObject) -> String {
    let a = format!("{} {}", connection.a.device.name, connection.a.name);
    let b = connection
        .b
        .as_ref()
        .map(|b| format!("{} {}", b.device.name, b.name))
        .unwrap_or_else(|| t::OUTSIDE.to_string());
    match &connection.name {
        Some(name) => format!("{name}: {a} – {b}"),
        None => format!("{a} – {b}"),
    }
}

/// What the connections' list reports back.
struct ListCallbacks {
    on_kind: Callback<KindChoice>,
    on_search: Callback<String>,
    on_problems: Callback<bool>,
}

/// A connection's state in the LSDB: none without both ends, or where the map has no edge for
/// it (a device without OSPF at an end).
fn connection_state(
    connection: &ConnectionObject,
    states: &HashMap<(i32, i32), MapEdgeState>,
) -> Option<MapEdgeState> {
    let b = connection.b.as_ref()?;
    states.get(&link_key(connection.a.id, b.id)).copied()
}

/// Down in OSPF, over both versions or v3 alone.
fn is_problem(state: Option<MapEdgeState>) -> bool {
    matches!(state, Some(MapEdgeState::Down | MapEdgeState::V3Down))
}

/// The state as a label in the fixed words; a spinner while read, nothing where unknown.
fn state_cell(
    states: Option<&Option<HashMap<(i32, i32), MapEdgeState>>>,
    c: &ConnectionObject,
) -> Html {
    let Some(states) = states else {
        return html!(<Spinner size={SpinnerSize::Sm} aria_label={t::STATE_READING}/>);
    };
    let (word, color) = match states.as_ref().and_then(|s| connection_state(c, s)) {
        Some(MapEdgeState::Up) => (t::STATE_UP, Color::Green),
        Some(MapEdgeState::Down) => (t::STATE_DOWN, Color::Red),
        Some(MapEdgeState::V3Down) => (t::STATE_V3_DOWN, Color::Orange),
        Some(MapEdgeState::NotOspf) => (t::STATE_NOT_OSPF, Color::Grey),
        _ => return html!({ t::NONE_SHORT }),
    };
    html!(<Label compact=true {color} label={word}/>)
}

fn connection_list(
    connections: &[ConnectionObject],
    states: Option<&Option<HashMap<(i32, i32), MapEdgeState>>>,
    filter: &ConnectionFilter,
    callbacks: ListCallbacks,
) -> Html {
    let known = states.and_then(Option::as_ref);
    let kept = connections
        .iter()
        .filter(|c| keep_connection(c, filter))
        .filter(|c| !filter.problems || is_problem(known.and_then(|s| connection_state(c, s))))
        .collect::<Vec<_>>();
    // a column without anything in it goes
    let details = kept.iter().any(|c| connection_detail(c).is_some());
    let rows = kept
        .iter()
        .filter_map(|c| {
            let kind = route_kind(c.kind)?;
            let to = AppRoute::connection(kind, c.id as u32);
            Some(html! {
                <TableRow key={format!("{kind} {}", c.id)}>
                    <TableData data_label={t::COL_KIND}>
                        <Link<AppRoute> {to}>{kind_word(Some(kind))}</Link<AppRoute>>
                    </TableData>
                    <TableData data_label={t::COL_A}>{port_link(&c.a)}</TableData>
                    <TableData data_label={t::COL_B}>
                        {c.b.as_ref().map(port_link).unwrap_or_else(|| html!({ t::OUTSIDE }))}
                    </TableData>
                    <TableData data_label={t::COL_STATE}>{state_cell(states, c)}</TableData>
                    if details {
                        <TableData data_label={t::COL_DETAIL}>
                            {connection_detail(c).unwrap_or_default()}
                        </TableData>
                    }
                </TableRow>
            })
        })
        .collect::<Vec<_>>();
    let mut choices = vec![KindChoice(None)];
    choices.extend(ConnectionKind::ALL.map(|kind| KindChoice(Some(kind))));
    let toolbar = html! {
        <div class="row-buttons">
            <TextInput value={filter.q.clone()} placeholder={t::SEARCH_CONNECTIONS}
                onchange={callbacks.on_search}/>
            <Select<KindChoice> entries={choices} selected={Some(KindChoice(filter.kind))}
                onselect={callbacks.on_kind}/>
            <Switch label={t::ONLY_PROBLEMS} checked={filter.problems}
                onchange={callbacks.on_problems}/>
        </div>
    };
    let mut columns = vec![t::COL_KIND, t::COL_A, t::COL_B, t::COL_STATE];
    if details {
        columns.push(t::COL_DETAIL);
    }
    list_card(
        t::CONNECTIONS,
        toolbar,
        kept.len(),
        connections.len(),
        &columns,
        rows,
    )
}

fn connection_page(
    netbox: &str,
    connection: &ConnectionObject,
    on_check: Callback<InterfaceRef>,
) -> Html {
    let id = connection.id;
    let path = match connection.kind {
        Kind::Cable => format!("dcim/cables/{id}/"),
        Kind::Link => format!("wireless/wireless-links/{id}/"),
        Kind::Tunnel | Kind::Other => format!("vpn/tunnels/{id}/"),
    };
    let kind = route_kind(connection.kind);
    html! {
        <Stack gutter=true>
            {head(kind_word(kind), &connection_title(connection), format!("{netbox}{path}"), html!())}
            // a cable or radio link read live from its first end (`device::link_check`)
            if matches!(connection.kind, Kind::Cable | Kind::Link) {
                <div class="row-buttons">
                    <Button variant={ButtonVariant::Secondary} label={t::CHECK_LINK}
                        onclick={
                            let a = connection.a.clone();
                            Callback::from(move |_| on_check.emit(a.clone()))
                        }/>
                </div>
            }
            {card(t::TAB_OVERVIEW, html! {
                <Facts>
                    <DescriptionGroup term={t::END_A}>{port_link(&connection.a)}</DescriptionGroup>
                    <DescriptionGroup term={t::END_B}>
                        {connection.b.as_ref().map(port_link).unwrap_or_else(|| html!({ t::OUTSIDE }))}
                    </DescriptionGroup>
                    if let Some(detail) = connection_detail(connection) {
                        <DescriptionGroup term={t::DETAIL}>{detail}</DescriptionGroup>
                    }
                </Facts>
            })}
        </Stack>
    }
}

/// A device's connections: each with its kind, its port here and the other end.
fn device_connections(connections: &[ConnectionObject], device: u32) -> Html {
    let rows = connections
        .iter()
        .filter_map(|c| {
            let kind = route_kind(c.kind)?;
            let (here, there) = if c.a.device.id as u32 == device {
                (&c.a, c.b.as_ref())
            } else if c.b.as_ref().is_some_and(|b| b.device.id as u32 == device) {
                (c.b.as_ref()?, Some(&c.a))
            } else {
                return None;
            };
            let to = AppRoute::connection(kind, c.id as u32);
            Some(html! {
                <TableRow key={format!("{kind} {}", c.id)}>
                    <TableData data_label={t::COL_PORT}>
                        {crate::components::findings::port_link(here)}
                    </TableData>
                    <TableData data_label={t::COL_KIND}>
                        <Link<AppRoute> {to}>{kind_word(Some(kind))}</Link<AppRoute>>
                    </TableData>
                    <TableData data_label={t::COL_B}>
                        {there.map(port_link).unwrap_or_else(|| html!({ t::OUTSIDE }))}
                    </TableData>
                    <TableData data_label={t::COL_DETAIL}>
                        {connection_detail(c).unwrap_or_default()}
                    </TableData>
                </TableRow>
            })
        })
        .collect::<Vec<_>>();
    device_table(
        t::CONNECTIONS,
        &[t::COL_PORT, t::COL_KIND, t::COL_B, t::COL_DETAIL],
        rows,
    )
}

/// A device's VLANs: each with its ports here, untagged or tagged, and the networks where it
/// is their gateway.
fn device_nets(groups: &[VlanGroupObject], device: u32) -> Html {
    let rows = groups
        .iter()
        .flat_map(|group| &group.vlans)
        .filter_map(|vlan| {
            let ports = vlan
                .ports
                .iter()
                .filter(|p| p.interface.device.id as u32 == device)
                .map(|p| match p.tagged {
                    true => format!("{} ({})", p.interface.name, t::TAGGED),
                    false => p.interface.name.clone(),
                })
                .collect::<Vec<_>>();
            if ports.is_empty() {
                return None;
            }
            let gateway = vlan.gateways.iter().any(|g| g.id as u32 == device);
            let to = AppRoute::vlan(vlan.id as u32, VlanView::Overview);
            Some(html! {
                <TableRow key={vlan.id}>
                    <TableData data_label={t::VLAN}>
                        <Link<AppRoute> {to}>{t::vlan(vlan.vid, &vlan.name)}</Link<AppRoute>>
                    </TableData>
                    <TableData data_label={t::COL_PORT}>{ports.join(", ")}</TableData>
                    <TableData data_label={t::NETWORKS}>
                        if gateway {
                            {vlan.prefixes.join(", ")}
                        }
                    </TableData>
                </TableRow>
            })
        })
        .collect::<Vec<_>>();
    device_table(t::VLANS, &[t::VLAN, t::COL_PORT, t::NETWORKS], rows)
}

/// The WLAN groups the device is controller or access point of, with their WLANs.
fn device_wifi(groups: &[WlanGroupObject], device: u32) -> Html {
    let rows = groups
        .iter()
        .filter_map(|group| {
            let controller = group.controller.as_ref().is_some_and(|c| c.id as u32 == device);
            let ap = group.aps.iter().any(|a| a.id as u32 == device);
            if !controller && !ap {
                return None;
            }
            let to = AppRoute::WlanGroup {
                id: (group.id as u32).into(),
                view: WlanGroupView::Wlans,
            };
            let role = match (controller, ap) {
                (true, true) => format!("{}, {}", t::CONTROLLER, t::ACCESS_POINT),
                (true, false) => t::CONTROLLER.to_string(),
                _ => t::ACCESS_POINT.to_string(),
            };
            Some(html! {
                <TableRow key={group.id}>
                    <TableData data_label={t::WLAN_GROUP}>
                        <Link<AppRoute> {to}>{group.name.clone()}</Link<AppRoute>>
                    </TableData>
                    <TableData data_label={t::ROLE}>{role}</TableData>
                    <TableData data_label={t::TAB_WLANS}>
                        {joined(group.wlans.iter().map(|w| html! {
                            <Link<AppRoute> to={AppRoute::wlan(w.id as u32)}>{w.ssid.clone()}</Link<AppRoute>>
                        }).collect())}
                    </TableData>
                </TableRow>
            })
        })
        .collect::<Vec<_>>();
    device_table(t::WLANS, &[t::WLAN_GROUP, t::ROLE, t::TAB_WLANS], rows)
}

fn device_table(title: &'static str, columns: &[&'static str], rows: Vec<Html>) -> Html {
    card(
        title,
        html! {
            if rows.is_empty() {
                <p>{t::NONE_HERE}</p>
            } else {
                <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                    {plain_head(columns)}
                    <TableBody>{ for rows }</TableBody>
                </ComposableTable>
            }
        },
    )
}
