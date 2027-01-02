//! Scope: The list of every device (`/device`): the tree of sites and locations with the
//! filters in the query; not reading the devices (the server's last state).
//!
//! docs/concepts/ui.md („Listen“): one tree table without opening and closing, NetBox's order;
//! the filters thin it out, a site or location without a device left goes. The search, the
//! state and „nur mit Problemen“ are in the URL (`DeviceRoute::List`): typing replaces the
//! address, a choice pushes it.
use crate::{
    components::{findings, widgets::popup::Select},
    error::FrontendError,
    graphql::{
        authenticated::{
            device_list::{DeviceList, ListDevice, ListSite},
            last_state::LastState,
        },
        request,
    },
    i18n::device_list as t,
    routes::{AppRoute, DeviceRoute, LocationView},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, Color, ComposableTable, Label, Spinner, SpinnerSize, Switch, TableBody,
    TableData, TableGridMode, TableMode, TableRow, TextInput,
};
use std::fmt;
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};
use yew_nested_router::{components::Link, prelude::RouterContext};

#[cfg(test)]
mod test;

/// The filter of the state, as in the query (`state=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFilter {
    All,
    Reached,
    Unreached,
    Unread,
}

impl StateFilter {
    pub const ALL: [StateFilter; 4] = [Self::All, Self::Reached, Self::Unreached, Self::Unread];

    pub fn from_query(value: Option<&str>) -> Self {
        match value {
            Some("reached") => Self::Reached,
            Some("unreached") => Self::Unreached,
            Some("unread") => Self::Unread,
            _ => Self::All,
        }
    }
    pub fn to_query(self) -> Option<String> {
        match self {
            Self::All => None,
            Self::Reached => Some("reached".into()),
            Self::Unreached => Some("unreached".into()),
            Self::Unread => Some("unread".into()),
        }
    }
}

impl fmt::Display for StateFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => t::STATE_ALL,
            Self::Reached => t::STATE_REACHED,
            Self::Unreached => t::STATE_UNREACHED,
            Self::Unread => t::STATE_UNREAD,
        })
    }
}

/// What the filters ask.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    pub search: String,
    pub state: StateFilter,
    pub problems: bool,
}

/// Whether a device has problems: findings in NetBox, or not reached when read last.
pub fn has_problems(device: &ListDevice) -> bool {
    !device.findings.is_empty() || device.last_state.as_ref().is_some_and(|s| !s.reached)
}

/// Whether `device` passes `filter`: the search in its name, serial number, RouterOS, board
/// or location, case aside.
pub fn keep(device: &ListDevice, filter: &Filter) -> bool {
    let state = device.last_state.as_ref();
    let state_ok = match filter.state {
        StateFilter::All => true,
        StateFilter::Reached => state.is_some_and(|s| s.reached),
        StateFilter::Unreached => state.is_some_and(|s| !s.reached),
        StateFilter::Unread => state.is_none(),
    };
    let needle = filter.search.trim().to_lowercase();
    let found = needle.is_empty() || {
        let mut words = vec![device.name.as_str()];
        words.extend(device.serial.as_deref());
        words.extend(state.and_then(|s| s.routeros.as_deref()));
        words.extend(state.and_then(|s| s.board.as_deref()));
        words.extend(device.location_path.iter().map(String::as_str));
        words
            .iter()
            .any(|word| word.to_lowercase().contains(&needle))
    };
    state_ok && found && (!filter.problems || has_problems(device))
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceListProps {
    pub q: Option<String>,
    pub state: Option<String>,
    pub problems: Option<bool>,
}

/// The page; the sites with their devices read once, the filters from the route.
pub struct DeviceListPage {
    sites: Option<Result<Vec<ListSite>, FrontendError>>,
}

pub enum DeviceListMsg {
    Sites(Result<Vec<ListSite>, FrontendError>),
    /// the filter changed; pushed into the history (a choice) or replacing (typing)
    Filter(Filter, bool),
}

impl DeviceListPage {
    fn filter(props: &DeviceListProps) -> Filter {
        Filter {
            search: props.q.clone().unwrap_or_default(),
            state: StateFilter::from_query(props.state.as_deref()),
            problems: props.problems.unwrap_or_default(),
        }
    }
}

impl Component for DeviceListPage {
    type Message = DeviceListMsg;
    type Properties = DeviceListProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        spawn_local(async move {
            let sites = request(scope.clone(), DeviceList::build(()))
                .await
                .map(|data| data.topology.all_sites);
            scope.send_message(DeviceListMsg::Sites(sites));
        });
        Self { sites: None }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            DeviceListMsg::Sites(sites) => {
                self.sites = Some(sites);
                true
            }
            DeviceListMsg::Filter(filter, push) => {
                let route = AppRoute::Device(DeviceRoute::List {
                    q: Some(filter.search).filter(|q| !q.is_empty()),
                    state: filter.state.to_query(),
                    problems: filter.problems.then_some(true),
                });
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
        let filter = Self::filter(ctx.props());
        let link = ctx.link();
        let on_search = {
            let filter = filter.clone();
            link.callback(move |search: String| {
                DeviceListMsg::Filter(
                    Filter {
                        search,
                        ..filter.clone()
                    },
                    false,
                )
            })
        };
        let on_state = {
            let filter = filter.clone();
            link.callback(move |state: StateFilter| {
                DeviceListMsg::Filter(
                    Filter {
                        state,
                        ..filter.clone()
                    },
                    true,
                )
            })
        };
        let on_problems = {
            let filter = filter.clone();
            link.callback(move |problems: bool| {
                DeviceListMsg::Filter(
                    Filter {
                        problems,
                        ..filter.clone()
                    },
                    true,
                )
            })
        };
        let body = match &self.sites {
            None => html!(<Spinner size={SpinnerSize::Md} aria_label={t::LOADING}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(sites)) => table(sites, &filter),
        };
        html! {
            <Card>
                <CardBody>
                    <p class="pf-v6-u-text-color-subtle">{t::INTRO}</p>
                    <div class="row-buttons">
                        <TextInput value={filter.search.clone()} placeholder={t::SEARCH}
                            onchange={on_search}/>
                        <Select<StateFilter> entries={StateFilter::ALL.to_vec()}
                            selected={Some(filter.state)} onselect={on_state}/>
                        <Switch label={t::ONLY_PROBLEMS} checked={filter.problems}
                            onchange={on_problems}/>
                    </div>
                    {body}
                </CardBody>
            </Card>
        }
    }
}

/// The columns of a device's row ([`device_row`]), here and in a site's or location's devices.
pub const COLUMNS: [&str; 5] = [
    t::COL_NAME,
    t::COL_STATE,
    t::COL_ROUTEROS,
    t::COL_BOARD,
    t::COL_FINDINGS,
];

/// A device as a row, from its last state alone (docs/ui.md: no view waits for devices): name,
/// state, RouterOS, board, findings.
pub fn device_row(
    id: u32,
    name: &str,
    state: Option<&LastState>,
    findings: Option<String>,
) -> Html {
    html! {
        <TableRow key={id}>
            <TableData data_label={t::COL_NAME}>
                <Link<AppRoute> to={AppRoute::device(id)}>{name.to_string()}</Link<AppRoute>>
            </TableData>
            <TableData data_label={t::COL_STATE}>{state_label(state)}</TableData>
            <TableData data_label={t::COL_ROUTEROS}>
                {state.and_then(|s| s.routeros.clone()).unwrap_or_default()}
            </TableData>
            <TableData data_label={t::COL_BOARD}>
                {state.and_then(|s| s.board.clone()).unwrap_or_default()}
            </TableData>
            <TableData data_label={t::COL_FINDINGS}>{findings.unwrap_or_default()}</TableData>
        </TableRow>
    }
}

/// The state of the last reading in the fixed words (docs/concepts/ui.md).
fn state_label(state: Option<&LastState>) -> Html {
    let (word, color) = match state {
        Some(state) if state.reached => (t::STATE_REACHED, Color::Green),
        Some(_) => (t::STATE_UNREACHED, Color::Red),
        None => (t::STATE_UNREAD, Color::Grey),
    };
    html!(<Label compact=true {color} label={word}/>)
}

fn table(sites: &[ListSite], filter: &Filter) -> Html {
    let total = sites.iter().map(|site| site.devices.len()).sum::<usize>();
    let mut rows = Vec::new();
    let mut shown = 0;
    for site in sites {
        let mut kept = site
            .devices
            .iter()
            .filter(|device| keep(device, filter))
            .collect::<Vec<_>>();
        if kept.is_empty() {
            continue;
        }
        shown += kept.len();
        rows.push(html! {
            <TableRow key={format!("site {}", site.id)}>
                <TableData colspan={5}>
                    <Link<AppRoute> to={AppRoute::site(site.id as u32, Default::default())}>
                        <strong>{site.name.clone()}</strong>
                    </Link<AppRoute>>
                </TableData>
            </TableRow>
        });
        kept.sort_by(|a, b| a.location_path.cmp(&b.location_path));
        let mut last: Option<&[String]> = None;
        for device in kept {
            if last != Some(&device.location_path[..]) {
                let key = format!("location {} {}", site.id, device.location_path.join(" › "));
                // a location as a link to its page, as everywhere it is named
                let place = match (device.location_path.is_empty(), device.location_id) {
                    (true, _) => html!({ t::NO_LOCATION }),
                    (false, Some(id)) => html! {
                        <Link<AppRoute> to={AppRoute::location(id as u32, LocationView::Devices)}>
                            {device.location_path.join(" › ")}
                        </Link<AppRoute>>
                    },
                    (false, None) => html!({ device.location_path.join(" › ") }),
                };
                rows.push(html! {
                    <TableRow {key}>
                        <TableData colspan={5}>{place}</TableData>
                    </TableRow>
                });
                last = Some(&device.location_path[..]);
            }
            rows.push(device_row(
                device.id as u32,
                &device.name,
                device.last_state.as_ref(),
                findings::count(device.findings.iter().map(|f| f.severity)),
            ));
        }
    }
    html! {<>
        <p>{t::hits(shown, total)}</p>
        if shown == 0 {
            <p>{t::NONE}</p>
        } else {
            <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                {crate::components::widgets::table::plain_head(&COLUMNS)}
                <TableBody>{ for rows }</TableBody>
            </ComposableTable>
        }
    </>}
}
