//! Scope: The views of a site that list its devices: the devices as a tree of their locations
//! and the neighbors check; not the other views (`components::site`, `components::problems`).
use crate::{
    components::{findings, site::neighbor_check::NeighborCheck, widgets::table::plain_head},
    error::FrontendError,
    graphql::{
        authenticated::{
            last_state::LastState,
            list_devices::{SiteDevices, SiteDevicesVariables},
        },
        live::{Subscription, watch_data},
    },
    i18n::site_devices as t,
    pages::device_list::{COLUMNS, device_row},
    routes::{AppRoute, LocationView},
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, CardHeader, CardTitle, ComposableTable, Spinner, TableBody, TableData,
    TableGridMode, TableMode, TableRow,
};
use yew::{Component, Context, Html, Properties, function_component, html};
use yew_nested_router::components::Link;
pub mod device;
pub mod map;
/// A device of the site as its view lists it: from NetBox and its last state, no device asked.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    /// its NetBox location and the ones it is in, the outermost first
    pub location: Box<[String]>,
    pub location_id: Option<u32>,
    pub id: u32,
    pub name: Box<str>,
    pub last_state: Option<LastState>,
    /// how many findings it has, `None` without
    pub findings: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DevicesProps {
    pub site: u32,
    /// the neighbors check of its devices instead of the devices
    #[prop_or_default]
    pub neighbors: bool,
    /// only the devices at the location with this path and at those in it
    #[prop_or_default]
    pub under: Option<Box<[String]>>,
}
/// The devices of a site, each under its location (docs/concepts/ui.md: one tree, nothing to
/// open or close, NetBox's order).
pub struct Devices {
    state: DeviceState,
    error_state: Option<FrontendError>,
    /// shown again when NetBox changed
    _subscription: Subscription,
}
enum DeviceState {
    Loading,
    Data(Box<[DeviceRow]>),
}
#[derive(Debug)]
pub enum DevicesMsg {
    Data(Box<[DeviceRow]>),
    Error(FrontendError),
}
impl Component for Devices {
    type Message = DevicesMsg;
    type Properties = DevicesProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let site = ctx.props().site;
        let devices = SiteDevices::build(SiteDevicesVariables { site: site as i32 });
        let subscription = watch_data(ctx.link(), devices, move |data| {
            scope.send_message(match data {
                Ok(data) => DevicesMsg::Data(
                    data.topology
                        .site_by_id
                        .map(|site| site.devices)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|device| DeviceRow {
                            location: device.location_path.into(),
                            location_id: device.location_id.map(|id| id as u32),
                            id: device.id as u32,
                            name: device.name.into_boxed_str(),
                            last_state: device.last_state,
                            findings: findings::count(device.findings.iter().map(|f| f.severity)),
                        })
                        .collect(),
                ),
                Err(error) => DevicesMsg::Error(error),
            })
        });
        Self {
            state: DeviceState::Loading,
            error_state: None,
            _subscription: subscription,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            DevicesMsg::Data(data) => {
                self.state = DeviceState::Data(data);
                self.error_state = None;
                true
            }
            DevicesMsg::Error(error) => {
                self.error_state = Some(error);
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let error_msg = self.error_state.as_ref().map(FrontendError::to_html);
        let DeviceState::Data(rows) = &self.state else {
            return html! {<>{error_msg}<Spinner/></>};
        };
        if ctx.props().neighbors {
            let devices = rows
                .iter()
                .map(|row| (row.id, row.name.clone()))
                .collect::<Box<[_]>>();
            return html! {<>{error_msg}<NeighborCheck {devices}/></>};
        }
        let under = ctx.props().under.as_deref();
        let any = rows
            .iter()
            .any(|row| under.is_none_or(|path| row.location.starts_with(path)));
        html! {
            <Card class="device-list">
                <CardHeader><CardTitle>{t::TITLE}</CardTitle></CardHeader>
                <CardBody>
                    {error_msg}
                    if any {
                        <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                            {plain_head(&COLUMNS)}
                            <TableBody>{tree(rows, under)}</TableBody>
                        </ComposableTable>
                    } else {
                        <p>{t::NO_DEVICES}</p>
                    }
                </CardBody>
            </Card>
        }
    }
}

/// The rows under their locations: a location's row before its first device, the devices in
/// NetBox's order within (sorted by location, a stable sort).
fn tree(rows: &[DeviceRow], under: Option<&[String]>) -> Html {
    let mut sorted = rows
        .iter()
        .filter(|row| under.is_none_or(|path| row.location.starts_with(path)))
        .collect::<Vec<_>>();
    sorted.sort_by(|a, b| a.location.cmp(&b.location));
    let mut out = Vec::new();
    let mut last: Option<&[String]> = None;
    for row in sorted {
        if last != Some(&row.location[..]) {
            let place = match row.location.is_empty() {
                true => t::NO_LOCATION.to_string(),
                false => row.location.join(" › "),
            };
            let key = format!("location {place}");
            let place = match row.location_id {
                Some(id) => html! {
                    <Link<AppRoute> to={AppRoute::location(id, LocationView::Devices)}>
                        <strong>{place}</strong>
                    </Link<AppRoute>>
                },
                None => html!(<strong>{place}</strong>),
            };
            out.push(html! {
                <TableRow {key}>
                    <TableData colspan={COLUMNS.len()}>{place}</TableData>
                </TableRow>
            });
            last = Some(&row.location[..]);
        }
        out.push(device_row(
            row.id,
            &row.name,
            row.last_state.as_ref(),
            row.findings.clone(),
        ));
    }
    html!({ for out })
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct SiteNeighborsProps {
    pub site: u32,
}

/// What the devices of a site see at their ports against NetBox's cables.
#[function_component]
pub fn SiteNeighbors(props: &SiteNeighborsProps) -> Html {
    html!(<Devices site={props.site} neighbors=true/>)
}
