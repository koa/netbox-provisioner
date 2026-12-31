//! Scope: A device of a site as a row of the site page's table; not the table (`pages::site`).
//!
//! A device of a site as a row on the site page: its name linking to the device page, its
//! address, whether it answers a ping (and then its board and serial number as it reports them),
//! and how many findings it has.
use crate::{
    components::device_link::DeviceLink,
    error::FrontendError,
    graphql::{
        authenticated::list_devices::{PingDevice, PingDeviceVariables, PingResult as Pinged},
        request_response,
    },
    i18n::{self, site_devices as t},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Color, Label, Spinner, SpinnerSize, TableData, TableRow};
use std::net::IpAddr;
use yew::{Component, Context, Html, Properties, html, platform::spawn_local};

/// A device as the site page lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    pub site: u32,
    /// its NetBox location and the ones it is in, the outermost first
    pub location: Box<[String]>,
    pub location_id: Option<u32>,
    pub id: u32,
    pub name: Box<str>,
    pub address: Option<IpAddr>,
    pub serial: Option<Box<str>>,
    /// how many findings it has, `None` without
    pub findings: Option<String>,
}

#[derive(Debug)]
pub struct DeviceEntryRow {
    device: DeviceRow,
    ping_result: PingResult,
}
#[derive(Debug)]
enum PingResult {
    Pending,
    None,
    Success {
        ping_result: Pinged,
        device_type: Box<str>,
        serial: Box<str>,
    },
    Failed(FrontendError),
}
#[derive(Debug, Clone, Properties, PartialEq)]
pub struct DeviceEntryRowProps {
    pub device: DeviceRow,
}
pub enum DeviceEntryRowMsg {
    PingResult {
        ping_result: Pinged,
        device_type: Box<str>,
        serial: Box<str>,
    },
    NoPing,
    PingError(FrontendError),
}

impl Component for DeviceEntryRow {
    type Message = DeviceEntryRowMsg;
    type Properties = DeviceEntryRowProps;

    fn create(ctx: &Context<Self>) -> Self {
        Self {
            device: ctx.props().device.clone(),
            ping_result: PingResult::Pending,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            DeviceEntryRowMsg::PingResult {
                ping_result,
                device_type,
                serial,
            } => {
                self.ping_result = PingResult::Success {
                    ping_result,
                    device_type,
                    serial,
                };
                true
            }
            DeviceEntryRowMsg::NoPing => {
                self.ping_result = PingResult::None;
                true
            }
            DeviceEntryRowMsg::PingError(e) => {
                self.ping_result = PingResult::Failed(e);
                true
            }
        }
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let device = &self.device;
        let address = device
            .address
            .as_ref()
            .map(|a| a.to_string())
            .unwrap_or_default();
        let (reached, board, serial) = match &self.ping_result {
            PingResult::Pending => (html! {<Spinner size={SpinnerSize::Sm}/>}, None, None),
            PingResult::Success {
                ping_result,
                device_type,
                serial,
            } => (
                html!(<Label compact=true color={Color::Green}
                    label={t::reached(&i18n::pages::ping(ping_result.duration))}/>),
                Some(device_type.to_string()),
                Some(serial.to_string()),
            ),
            PingResult::None => (
                html!(<Label compact=true color={Color::Red} label={t::NOT_REACHED}/>),
                None,
                None,
            ),
            // the provisioner couldn't ping (no ICMP where it runs): a word, not a banner
            PingResult::Failed(error) => (
                html!(<span title={error.message()}>
                    <Label compact=true color={Color::Grey} label={t::NOT_PINGED}/>
                </span>),
                None,
                None,
            ),
        };
        let serial = serial.or_else(|| device.serial.as_deref().map(str::to_string));
        html! {
            <TableRow>
                <TableData data_label={t::NAME}>
                    <DeviceLink site={Some(device.site)} id={device.id} name={device.name.to_string()}/>
                </TableData>
                <TableData data_label={t::ADDRESS}>{address}</TableData>
                <TableData data_label={t::REACHED}>{reached}</TableData>
                <TableData data_label={t::BOARD}>{board.unwrap_or_default()}</TableData>
                <TableData data_label={t::SERIAL}>{serial.unwrap_or_default()}</TableData>
                <TableData data_label={t::FINDINGS}>
                    {device.findings.clone().unwrap_or_default()}
                </TableData>
            </TableRow>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            let id = self.device.id as i32;
            spawn_local(async move {
                let ping = PingDevice::build(PingDeviceVariables { id });
                match request_response(scope.clone(), ping).await {
                    Ok(result) => {
                        let msg =
                            result
                                .data
                                .and_then(|data| {
                                    data.topology.device_by_id.and_then(|d| d.access).and_then(
                                        |d| {
                                            d.ping.into_iter().next().map(|pr| {
                                                DeviceEntryRowMsg::PingResult {
                                                    ping_result: pr,
                                                    device_type: d
                                                        .device_stats
                                                        .routerboard
                                                        .device_type
                                                        .into_boxed_str(),
                                                    serial: d
                                                        .device_stats
                                                        .routerboard
                                                        .serial_number
                                                        .into_boxed_str(),
                                                }
                                            })
                                        },
                                    )
                                })
                                .or(result.errors.filter(|e| !e.is_empty()).map(|e| {
                                    DeviceEntryRowMsg::PingError(FrontendError::Graphql(e))
                                }))
                                .unwrap_or(DeviceEntryRowMsg::NoPing);
                        scope.send_message(msg);
                    }
                    Err(e) => scope.send_message(DeviceEntryRowMsg::PingError(e)),
                }
            });
        }
    }
}
