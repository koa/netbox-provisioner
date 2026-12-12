//! Scope: The devices in one of a resident's networks, read from the devices on a click: their
//! names, addresses and WLAN; not the network card around it (`components::resident`).
use super::network_device::NetworkDeviceTable;
use crate::{
    error::FrontendError,
    graphql::{
        request,
        resident::live::{NetworkDevices, NetworkDevicesQuery, NetworkDevicesVariables},
    },
    i18n::resident as t,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, DescriptionGroup, DescriptionList,
};
use yew::{Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct NetworkDevicesProps {
    pub resident: i32,
    /// the network (VLAN)
    pub vlan: i32,
}

pub enum NetworkDevicesView {
    Closed,
    Reading,
    Read(NetworkDevices),
    Failed(FrontendError),
}

pub enum NetworkDevicesMsg {
    Read,
    Close,
    Answer(Result<NetworkDevices, FrontendError>),
}

impl Component for NetworkDevicesView {
    type Message = NetworkDevicesMsg;
    type Properties = NetworkDevicesProps;

    fn create(_ctx: &Context<Self>) -> Self {
        NetworkDevicesView::Closed
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        *self = match msg {
            NetworkDevicesMsg::Read => {
                let scope = ctx.link().clone();
                let variables = NetworkDevicesVariables {
                    resident: ctx.props().resident,
                    vlan: ctx.props().vlan,
                };
                spawn_local(async move {
                    let answer = request(scope.clone(), NetworkDevicesQuery::build(variables))
                        .await
                        .map(|data| data.network_devices);
                    scope.send_message(NetworkDevicesMsg::Answer(answer));
                });
                NetworkDevicesView::Reading
            }
            NetworkDevicesMsg::Close => NetworkDevicesView::Closed,
            NetworkDevicesMsg::Answer(Ok(devices)) => NetworkDevicesView::Read(devices),
            NetworkDevicesMsg::Answer(Err(error)) => NetworkDevicesView::Failed(error),
        };
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let again = html! {
            <Button
                variant={ButtonVariant::Link}
                label={t::READ_AGAIN}
                onclick={link.callback(|_| NetworkDevicesMsg::Read)}
            />
        };
        match self {
            NetworkDevicesView::Closed => html! {
                <Button
                    variant={ButtonVariant::Link}
                    label={t::SHOW_DEVICES}
                    onclick={link.callback(|_| NetworkDevicesMsg::Read)}
                />
            },
            NetworkDevicesView::Reading => html!(<p>{t::READING_DEVICES}</p>),
            NetworkDevicesView::Failed(error) => html!(<>{error.to_html()}{again}</>),
            NetworkDevicesView::Read(read) => {
                let unreachable = (!read.unreachable.is_empty()).then(|| {
                    let names = read
                        .unreachable
                        .iter()
                        .map(|device| device.name.as_str())
                        .collect::<Vec<_>>();
                    html! {
                        <Alert
                            inline=true
                            r#type={AlertType::Warning}
                            title={t::devices_unreachable(&names)}
                        />
                    }
                });
                let list = if read.devices.is_empty() {
                    html!(<p>{t::NO_DEVICES}</p>)
                } else {
                    html! {
                        <DescriptionList compact=true>
                            <DescriptionGroup term={t::SHOW_DEVICES}>
                                <NetworkDeviceTable devices={read.devices.clone()}/>
                            </DescriptionGroup>
                        </DescriptionList>
                    }
                };
                html! {
                    <div class="stack-sm">
                        {unreachable}
                        {list}
                        <div class="row-buttons">
                            {again}
                            <Button
                                variant={ButtonVariant::Link}
                                label={t::CLOSE}
                                onclick={link.callback(|_| NetworkDevicesMsg::Close)}
                            />
                        </div>
                    </div>
                }
            }
        }
    }
}
