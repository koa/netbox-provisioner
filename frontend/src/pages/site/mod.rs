//! Scope: The views of a site that list its devices: the devices as a tree of their locations
//! and the neighbors check; not the other views (`components::site`, `components::problems`).
use crate::{
    components::{
        findings,
        site::device_row::{DeviceEntryRow, DeviceRow},
        site::neighbor_check::NeighborCheck,
        widgets::table::plain_head,
    },
    error::FrontendError,
    graphql::{
        authenticated::list_devices::{SiteDevices, SiteDevicesVariables},
        live::{Subscription, watch_data},
    },
    i18n::site_devices as t,
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, CardHeader, CardTitle, ComposableTable, Spinner, TableBody, TableData,
    TableGridMode, TableMode, TableRow,
};
use std::{net::IpAddr, str::FromStr};
use yew::{Component, Context, Html, Properties, function_component, html};
pub mod device;
pub mod map;
#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DevicesProps {
    pub site: u32,
    /// the neighbors check of its devices instead of the devices
    #[prop_or_default]
    pub neighbors: bool,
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
                            site,
                            location: device.location_path.into(),
                            id: device.id as u32,
                            name: device.name.into_boxed_str(),
                            address: device
                                .management_address
                                .and_then(|ip| ip.address)
                                .and_then(|a| IpAddr::from_str(a.ip.as_str()).ok()),
                            serial: device.serial.map(|s| s.into_boxed_str()),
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
        html! {
            <Card class="device-list">
                <CardHeader><CardTitle>{t::TITLE}</CardTitle></CardHeader>
                <CardBody>
                    {error_msg}
                    <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                        {plain_head(&[t::NAME, t::ADDRESS, t::REACHED, t::BOARD, t::SERIAL, t::FINDINGS])}
                        <TableBody>{tree(rows)}</TableBody>
                    </ComposableTable>
                </CardBody>
            </Card>
        }
    }
}

/// The rows under their locations: a location's row before its first device, the devices in
/// NetBox's order within (sorted by location, a stable sort).
fn tree(rows: &[DeviceRow]) -> Html {
    let mut sorted = rows.iter().collect::<Vec<_>>();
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
            out.push(html! {
                <TableRow {key}>
                    <TableData colspan={6}><strong>{place}</strong></TableData>
                </TableRow>
            });
            last = Some(&row.location[..]);
        }
        out.push(html!(<DeviceEntryRow key={row.id} device={row.clone()}/>));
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
