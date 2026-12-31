//! Scope: The page of a port (`/device/<id>/port/<interface-id>/<view>`) below its device's
//! head; not the ports' table with their helpers (`components::device::interfaces`).
//!
//! docs/concepts/ui.md („Port“): a port is an object of its own with an overview (what NetBox
//! says of it) and its connection (to the device at the other end, with „Strecke prüfen“).
//! Its helpers stay in its row of the ports' table until they become drafts (U8).
use crate::{
    components::{
        device::link_check::LinkCheckModal, findings::external_link, widgets::facts::Facts,
    },
    error::FrontendError,
    graphql::{
        authenticated::objects::{ConnectionKind as Kind, PortObject, PortQuery, PortVariables},
        request,
    },
    i18n::objects as t,
    routes::{AppRoute, ConnectionKind, DeviceView, PortView, VlanView},
    target::chosen,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardHeader, CardHeaderActionsObject,
    CardTitle, DescriptionGroup, Spinner, SpinnerSize, Stack, TabRouterItem, TabsRouter,
};
use yew::{
    Classes, Component, Context, Html, Properties, html, html_nested, platform::spawn_local,
};
use yew_nested_router::components::Link;

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct PortPageProps {
    pub device: u32,
    pub port: u32,
    pub view: PortView,
}

/// NetBox' web UI and the port, none where NetBox hasn't it.
type Read = Result<(String, Option<Box<PortObject>>), FrontendError>;

pub struct PortPage {
    data: Option<Read>,
    checking: bool,
}

pub enum PortMsg {
    Data(Read),
    Check(bool),
}

impl Component for PortPage {
    type Message = PortMsg;
    type Properties = PortPageProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let id = ctx.props().port as i32;
        spawn_local(async move {
            let data = request(scope.clone(), PortQuery::build(PortVariables { id }))
                .await
                .map(|data| {
                    let port = data.topology.port_by_id.map(Box::new);
                    (data.topology.netbox_url, port)
                });
            scope.send_message(PortMsg::Data(data));
        });
        Self {
            data: None,
            checking: false,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            PortMsg::Data(data) => self.data = Some(data),
            PortMsg::Check(on) => self.checking = on,
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let (netbox, port) = match &self.data {
            None => return html!(<Spinner size={SpinnerSize::Md} aria_label={t::LOADING}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok((_, None))) => {
                return html!(<Alert inline=true r#type={AlertType::Warning} title={t::NOT_FOUND}/>);
            }
            Some(Ok((netbox, Some(port)))) => (netbox, port),
        };
        let name = port.interface.name.clone();
        let tabs = [
            (PortView::Overview, t::TAB_OVERVIEW),
            (PortView::Connection, t::TAB_CONNECTION),
        ]
        .into_iter()
        .map(|(view, title)| {
            html_nested! {
                <TabRouterItem<AppRoute> to={AppRoute::port(props.device, props.port, view)} {title}/>
            }
        });
        let body = match props.view {
            PortView::Overview => overview(port),
            PortView::Connection => self.connection(ctx, port),
        };
        let modal = self.checking.then(|| {
            html! {
                <LinkCheckModal id={props.device} target={chosen(props.device)}
                    interface={props.port} name={name.clone()}
                    onclose={ctx.link().callback(|()| PortMsg::Check(false))}/>
            }
        });
        let in_netbox = external_link(
            format!("{netbox}dcim/interfaces/{}/", props.port),
            html!({ t::IN_NETBOX }),
        );
        html! {
            <Stack gutter=true>
                <Card>
                    <CardHeader actions={Some(CardHeaderActionsObject {
                        actions: in_netbox,
                        has_no_offset: false,
                        class: Classes::new(),
                    })}>
                        <CardTitle>{format!("{} {}", t::PORT, name)}</CardTitle>
                    </CardHeader>
                    <CardBody>
                        <div class="page-tabs"><TabsRouter<AppRoute>>{ for tabs }</TabsRouter<AppRoute>></div>
                        {body}
                    </CardBody>
                </Card>
                {modal}
            </Stack>
        }
    }
}

impl PortPage {
    fn connection(&self, ctx: &Context<Self>, port: &PortObject) -> Html {
        let props = ctx.props();
        let Some(connection) = &port.connection else {
            return html!(<p>{t::NOTHING_CONNECTED}</p>);
        };
        let far = match &connection.b {
            Some(b) if b.id as u32 != props.port => Some(b),
            _ if connection.a.id as u32 != props.port => Some(&connection.a),
            _ => None,
        };
        let kind = match connection.kind {
            Kind::Cable => Some(ConnectionKind::Cable),
            Kind::Link => Some(ConnectionKind::Link),
            Kind::Tunnel => Some(ConnectionKind::Tunnel),
            Kind::Other => None,
        };
        html! {<>
            <Facts>
                if let Some(kind) = kind {
                    <DescriptionGroup term={t::COL_KIND}>
                        <Link<AppRoute> to={AppRoute::connection(kind, connection.id as u32)}>
                            {match kind {
                                ConnectionKind::Cable => t::KIND_CABLE,
                                ConnectionKind::Link => t::KIND_LINK,
                                ConnectionKind::Tunnel => t::KIND_TUNNEL,
                            }}
                        </Link<AppRoute>>
                    </DescriptionGroup>
                }
                <DescriptionGroup term={t::END_B}>
                    {far.map(port_link).unwrap_or_else(|| html!({ t::OUTSIDE }))}
                </DescriptionGroup>
                if let Some(detail) = &connection.detail {
                    <DescriptionGroup term={t::DETAIL}>{detail.clone()}</DescriptionGroup>
                }
            </Facts>
            <div class="row-buttons">
                <Button variant={ButtonVariant::Secondary} label={t::CHECK_LINK}
                    onclick={ctx.link().callback(|_| PortMsg::Check(true))}/>
            </div>
        </>}
    }
}

fn port_link(port: &crate::graphql::authenticated::types::InterfaceRef) -> Html {
    let to = AppRoute::port(port.device.id as u32, port.id as u32, PortView::Overview);
    html! {
        <Link<AppRoute> {to}>{t::port_title(&port.device.name, &port.name)}</Link<AppRoute>>
    }
}

fn vlan_link(vlan: &crate::graphql::authenticated::objects::ObjectRef) -> Html {
    html! {
        <Link<AppRoute> to={AppRoute::vlan(vlan.id as u32, VlanView::Overview)}>{vlan.name.clone()}</Link<AppRoute>>
    }
}

fn joined(items: Vec<Html>) -> Html {
    let mut out = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            out.push(html!({ ", " }));
        }
        out.push(item);
    }
    html!({ for out })
}

fn overview(port: &PortObject) -> Html {
    let device = port.interface.device.id as u32;
    html! {<>
        <Facts>
            if !port.label.is_empty() {
                <DescriptionGroup term={t::LABEL}>{port.label.clone()}</DescriptionGroup>
            }
            if let Some(kind) = &port.kind {
                <DescriptionGroup term={t::PORT_KIND}>{kind.clone()}</DescriptionGroup>
            }
            if let Some(vlan) = &port.vlan {
                <DescriptionGroup term={t::UNTAGGED_VLAN}>{vlan_link(vlan)}</DescriptionGroup>
            }
            if !port.tagged_vlans.is_empty() {
                <DescriptionGroup term={t::TAGGED_VLANS}>
                    {joined(port.tagged_vlans.iter().map(vlan_link).collect())}
                </DescriptionGroup>
            }
            if !port.addresses.is_empty() {
                <DescriptionGroup term={t::ADDRESSES}>{port.addresses.join(", ")}</DescriptionGroup>
            }
            if let Some(mtu) = port.mtu {
                <DescriptionGroup term={t::MTU}>{mtu.to_string()}</DescriptionGroup>
            }
            if let Some(poe) = &port.poe {
                <DescriptionGroup term={t::POE}>{poe.clone()}</DescriptionGroup>
            }
            if let Some(bridge) = &port.bridge {
                <DescriptionGroup term={t::BRIDGE}>{port_link(bridge)}</DescriptionGroup>
            }
            if !port.bridge_ports.is_empty() {
                <DescriptionGroup term={t::BRIDGE_PORTS}>
                    {joined(port.bridge_ports.iter().map(port_link).collect())}
                </DescriptionGroup>
            }
            if !port.tags.is_empty() {
                <DescriptionGroup term={t::TAGS}>{port.tags.join(", ")}</DescriptionGroup>
            }
        </Facts>
        <p class="pf-v6-u-text-color-subtle">
            {t::ACTIONS_AT_PORTS}{" "}
            <Link<AppRoute> to={AppRoute::device_tab(device, DeviceView::Ports)}>{t::TO_PORTS}</Link<AppRoute>>
        </p>
    </>}
}
