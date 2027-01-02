//! Scope: The admins' page „VPNs“ (`/vpn`); nothing else.
//!
//! What VPNs and BGP sessions every router runs, as it reports them (`vpnInventory`, C22's
//! inventory, `docs/vpn.md`): a card per router with a tunnel or a session, the routers without
//! in one line, those not read with why. Read once on opening and on „Neu lesen“. As a device's
//! view it offers „WireGuard-Tunnel“ from that device, opened as a draft in the view (the
//! route's `draft`, Z76) like the helpers of the ports.
use crate::{
    components::widgets::table::plain_head,
    components::{
        device_link::DeviceLink,
        findings::netbox_link,
        helper_flow::HelperFlow,
        netbox_helper::{Draft, HelperKind, HelperPreset},
    },
    error::{FrontendError, ServerProblem},
    graphql::{
        authenticated::{
            types::DeviceRef,
            vpn::{
                BgpSessionSeen, DeviceVpn, OutsidePeer, TunnelInNetbox, TunnelKind, TunnelSeen,
                TunnelState, VpnInventory, VpnOverview, Vpns, VpnsVariables, WireguardPeerSeen,
            },
        },
        request,
    },
    i18n::{helper as helper_text, vpn as t},
    page_change::{self, Change, Watching},
    routes::{self, AppRoute, DeviceView},
    target::SelectedTarget,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle, CodeBlock,
    CodeBlockCode, Color, ComposableTable, ExpandableSection, Label, List, ListItem, ListType,
    Spinner, SpinnerSize, Stack, TableBody, TableData, TableGridMode, TableMode, TableRow,
};
use yew::{
    Callback, Component, Context, Html, html, html_nested, platform::spawn_local,
    virtual_dom::VChild,
};

pub struct VpnPage {
    /// the routers, with NetBox' web UI (ending in `/`)
    overview: Option<Result<(VpnOverview, String), FrontendError>>,
    /// „Neu lesen“ in the head (`page_change`)
    _watching: Watching,
}

#[derive(Debug, Clone, PartialEq, yew::Properties)]
pub struct VpnPageProps {
    /// one device's tunnels (its view „Tunnel“); none for every router
    #[prop_or_default]
    pub device: Option<u32>,
    /// the helper open in the device's view (the route's `draft`)
    #[prop_or_default]
    pub draft: Option<Draft>,
    /// how the device is reached for the helper's preview
    #[prop_or_default]
    pub target: Option<SelectedTarget>,
    /// NetBox was written to by the helper
    #[prop_or_default]
    pub on_written: Callback<()>,
    /// the helper's „Anwenden“: the device's changes
    #[prop_or_default]
    pub on_apply: Callback<()>,
}

pub enum VpnMsg {
    Load,
    /// the helper `kind` opened from the device as a draft, none: closed
    Open(Option<HelperKind>),
    Written,
    Loaded(Result<(VpnOverview, String), FrontendError>),
    Shared(Change),
}

impl Component for VpnPage {
    type Message = VpnMsg;
    type Properties = VpnPageProps;

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(VpnMsg::Load);
        Self {
            overview: None,
            _watching: page_change::watch(ctx.link().callback(VpnMsg::Shared)),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            VpnMsg::Load => {
                self.overview = None;
                let scope = ctx.link().clone();
                let device = ctx.props().device.map(|device| device as i32);
                spawn_local(async move {
                    let data = request(scope.clone(), Vpns::build(VpnsVariables { device })).await;
                    scope.send_message(VpnMsg::Loaded(
                        data.map(|data| (data.topology.vpn_inventory, data.topology.netbox_url)),
                    ));
                });
            }
            VpnMsg::Loaded(overview) => self.overview = Some(overview),
            VpnMsg::Open(kind) => {
                if let Some(device) = ctx.props().device {
                    let route = match kind {
                        Some(kind) => AppRoute::device_draft(
                            device,
                            DeviceView::Vpn,
                            Draft {
                                title: kind.to_string(),
                                preset: HelperPreset::Kind(kind),
                            }
                            .to_query(),
                        ),
                        None => AppRoute::device_tab(device, DeviceView::Vpn),
                    };
                    routes::go(ctx.link(), route);
                }
                return false;
            }
            VpnMsg::Written => {
                ctx.props().on_written.emit(());
                ctx.link().send_message(VpnMsg::Load);
                return false;
            }
            VpnMsg::Shared(Change::ReloadVpn) => {
                ctx.link().send_message(VpnMsg::Load);
                return false;
            }
            VpnMsg::Shared(_) => return false,
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let body = match &self.overview {
            None => html!(<Spinner size={SpinnerSize::Lg} aria_label={t::LOADING}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok((overview, netbox))) => view_overview(overview, netbox),
        };
        // a device's view: its helpers for new tunnels, one open as a card above; only at a
        // RouterOS device, the only ones the answer lists (the helper plans between those)
        let routeros = |device: u32| {
            matches!(&self.overview, Some(Ok((overview, _)))
                if overview.devices.iter().any(|d| d.device.id as u32 == device))
        };
        let helpers = props
            .device
            .zip(props.target.clone())
            .filter(|(device, _)| props.draft.is_some() || routeros(*device))
            .map(|(device, target)| {
                let flow = props.draft.as_ref().map(|draft| {
                    html! {
                        <HelperFlow
                            key={draft.to_query()}
                            inline=true
                            id={device}
                            {target}
                            preset={draft.preset.clone()}
                            title={draft.title.clone()}
                            onclose={ctx.link().callback(|()| VpnMsg::Open(None))}
                            on_written={ctx.link().callback(|()| VpnMsg::Written)}
                            on_apply={props.on_apply.clone()}
                        />
                    }
                });
                html! {<>
                    if flow.is_none() {
                        <div class="row-buttons">
                            <Button
                                variant={ButtonVariant::Secondary}
                                onclick={ctx.link().callback(|_| {
                                    VpnMsg::Open(Some(HelperKind::WireguardTunnel))
                                })}
                            >
                                {helper_text::WIREGUARD_TUNNEL}
                            </Button>
                        </div>
                    }
                    {flow}
                </>}
            });
        html!(<Stack gutter=true>{helpers}{body}</Stack>)
    }
}

fn view_overview(overview: &VpnOverview, netbox: &str) -> Html {
    let with = overview
        .devices
        .iter()
        .filter(|device| device.has_any())
        .collect::<Vec<_>>();
    let without = overview
        .devices
        .iter()
        .filter(|device| device.inventory.is_some() && !device.has_any())
        .collect::<Vec<_>>();
    let unread = overview
        .devices
        .iter()
        .filter(|device| device.error.is_some())
        .collect::<Vec<_>>();
    html! {
        <>
            if with.is_empty() {
                <Alert inline=true r#type={AlertType::Info} title={t::NOTHING}/>
            }
            { for with.into_iter().map(|device| view_device(device, netbox)) }
            if !unread.is_empty() {
                <Card>
                    <CardHeader><CardTitle>{t::UNREACHED}</CardTitle></CardHeader>
                    <CardBody>
                        <List r#type={ListType::Plain}>
                            { for unread.into_iter().map(html_unread) }
                        </List>
                    </CardBody>
                </Card>
            }
            if !without.is_empty() {
                <Card>
                    <CardHeader><CardTitle>{t::WITHOUT}</CardTitle></CardHeader>
                    <CardBody>
                        { for without.iter().enumerate().map(|(index, device)| html! {
                            <>
                                if index > 0 {{", "}}
                                {device_link(&device.device)}
                            </>
                        }) }
                    </CardBody>
                </Card>
            }
        </>
    }
}

fn html_unread(device: &DeviceVpn) -> VChild<ListItem> {
    let why = device
        .error
        .as_ref()
        .map(|error| ServerProblem::from(error).text())
        .unwrap_or_default();
    html_nested!(<ListItem>{device_link(&device.device)}{": "}{why}</ListItem>)
}

fn device_link(device: &DeviceRef) -> Html {
    html! {
        <DeviceLink
            site={device.site.map(|site| site as u32)}
            id={device.id as u32}
            name={device.name.clone()}
        />
    }
}

fn view_device(device: &DeviceVpn, netbox: &str) -> Html {
    let Some(inventory) = &device.inventory else {
        return Html::default();
    };
    html! {
        <Card>
            <CardHeader><CardTitle>{device_link(&device.device)}</CardTitle></CardHeader>
            <CardBody>
                <Stack gutter=true>
                    {tunnels(inventory, netbox)}
                    {sessions(inventory)}
                </Stack>
            </CardBody>
        </Card>
    }
}

fn kind(kind: TunnelKind) -> &'static str {
    match kind {
        TunnelKind::Wireguard => t::WIREGUARD,
        TunnelKind::Gre => t::GRE,
        TunnelKind::Gre6 => t::GRE6,
        TunnelKind::Ipip => t::IPIP,
        TunnelKind::Eoip => t::EOIP,
        TunnelKind::OpenvpnClient => t::OPENVPN_CLIENT,
        TunnelKind::OpenvpnServer => t::OPENVPN_SERVER,
        TunnelKind::Ipsec => t::IPSEC,
        TunnelKind::Other => t::UNKNOWN_KIND,
    }
}

fn state_label(state: TunnelState) -> Html {
    let (text, color) = match state {
        TunnelState::Up => (t::UP, Color::Green),
        TunnelState::Down => (t::DOWN, Color::Red),
        TunnelState::Disabled | TunnelState::Other => (t::DISABLED, Color::Grey),
    };
    html!(<Label compact=true {color} label={text}/>)
}

fn or_dash(value: &Option<String>) -> String {
    value.clone().unwrap_or_else(|| "–".into())
}

fn tunnels(inventory: &VpnInventory, netbox: &str) -> Html {
    if inventory.tunnels.is_empty() && inventory.netbox_only.is_empty() {
        return Html::default();
    }
    html! {
        <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
            {plain_head(&[
                t::COL_KIND,
                t::COL_NAME,
                t::COL_STATE,
                t::COL_LOCAL,
                t::COL_REMOTE,
                t::COL_NETBOX,
            ])}
            <TableBody>
                { for inventory.tunnels.iter().map(|tunnel| tunnel_row(tunnel, netbox)) }
                { for inventory.netbox_only.iter().map(|end| netbox_only_row(end, netbox)) }
            </TableBody>
        </ComposableTable>
    }
}

/// NetBox's tunnel, linked, with its kind, this end's role and the other end.
fn in_netbox(end: &TunnelInNetbox, netbox: &str) -> Html {
    let text = t::in_netbox(&end.name, &end.encapsulation, &end.role);
    html! {
        <>
            {netbox_link(netbox, &format!("vpn/tunnels/{}/", end.id), &text)}
            if let Some(other) = &end.other_end {
                {" "}{t::other_end(other)}
            }
            if let Some(peer) = &end.outside_peer {
                {outside_peer(peer)}
            }
        </>
    }
}

/// What the other end of a tunnel to outside NetBox needs of this one: its WireGuard config and
/// the BGP between them.
fn outside_peer(peer: &OutsidePeer) -> Html {
    html! {
        <div class="vpn-outside-peer">
            <ExpandableSection
                toggle_text_hidden={t::FOR_THE_OTHER_END}
                toggle_text_expanded={t::FOR_THE_OTHER_END}
            >
                if let Some(local_as) = &peer.local_as {
                    <p>{t::other_end_bgp(
                        local_as.0,
                        peer.remote_as.as_ref().map(|asn| asn.0),
                        &peer.neighbors,
                    )}</p>
                }
                if let Some(config) = &peer.config {
                    <p>{t::OTHER_END_CONFIG}</p>
                    <CodeBlock><CodeBlockCode>{config.clone()}</CodeBlockCode></CodeBlock>
                } else {
                    <p class="pf-v6-u-text-color-subtle">{t::NO_WIREGUARD_SECRET}</p>
                }
            </ExpandableSection>
        </div>
    }
}

/// A tunnel NetBox has at the device, which the device hasn't.
fn netbox_only_row(end: &TunnelInNetbox, netbox: &str) -> Html {
    html! {
        <TableRow>
            <TableData data_label={t::COL_KIND}>{end.encapsulation.clone()}</TableData>
            <TableData data_label={t::COL_NAME}><code>{end.interface.clone()}</code></TableData>
            <TableData data_label={t::COL_STATE}>
                <Label compact=true color={Color::Orange} label={t::NOT_ON_DEVICE}/>
            </TableData>
            <TableData data_label={t::COL_LOCAL}>{"–"}</TableData>
            <TableData data_label={t::COL_REMOTE}>{"–"}</TableData>
            <TableData data_label={t::COL_NETBOX}>{in_netbox(end, netbox)}</TableData>
        </TableRow>
    }
}

fn tunnel_row(tunnel: &TunnelSeen, netbox: &str) -> Html {
    let in_netbox = match &tunnel.netbox {
        Some(end) => html! {
            <>
                if tunnel.kind_differs {
                    <Label compact=true color={Color::Red}
                        label={t::kind_differs(&end.encapsulation)}/>{" "}
                }
                {in_netbox(end, netbox)}
            </>
        },
        None => html!(<Label compact=true color={Color::Orange} label={t::NOT_IN_NETBOX}/>),
    };
    html! {
        <TableRow>
            <TableData data_label={t::COL_KIND}>
                {kind(tunnel.kind)}
                if tunnel.ipsec && tunnel.kind != TunnelKind::Ipsec {
                    {" "}<span class="pf-v6-u-text-color-subtle">{t::WITH_IPSEC}</span>
                }
            </TableData>
            <TableData data_label={t::COL_NAME}>
                <code>{tunnel.name.clone()}</code>
                if let Some(comment) = &tunnel.comment {
                    {" "}<span class="pf-v6-u-text-color-subtle">{comment.clone()}</span>
                }
            </TableData>
            <TableData data_label={t::COL_STATE}>{state_label(tunnel.state)}</TableData>
            <TableData data_label={t::COL_LOCAL}>{or_dash(&tunnel.local)}</TableData>
            <TableData data_label={t::COL_REMOTE}>
                if tunnel.peers.is_empty() {
                    {or_dash(&tunnel.remote)}
                } else {
                    <List r#type={ListType::Plain}>
                        { for tunnel.peers.iter().map(|p| peer(p, tunnel.state == TunnelState::Disabled)) }
                    </List>
                }
            </TableData>
            <TableData data_label={t::COL_NETBOX}>{in_netbox}</TableData>
        </TableRow>
    }
}

/// A WireGuard peer: how it reaches the other end, where that was seen, its handshake; off
/// with its interface (`off`), not down.
fn peer(peer: &WireguardPeerSeen, off: bool) -> VChild<ListItem> {
    let seconds = |nanos: u64| nanos / 1_000_000_000;
    let mut parts = vec![match &peer.endpoint {
        Some(endpoint) => t::endpoint(endpoint),
        None => t::WAITS.to_string(),
    }];
    if let Some(current) = &peer.current_endpoint {
        parts.push(t::seen_at(current));
    }
    parts.push(match peer.last_handshake {
        Some(nanos) => t::handshake(&t::ago(seconds(nanos))),
        None => t::NO_HANDSHAKE.to_string(),
    });
    if let Some(keepalive) = peer.persistent_keepalive {
        parts.push(t::keepalive(seconds(keepalive)));
    }
    let state = match (peer.disabled || off, peer.up) {
        (true, _) => TunnelState::Disabled,
        (false, true) => TunnelState::Up,
        (false, false) => TunnelState::Down,
    };
    html_nested! {
        <ListItem>
            {state_label(state)}{" "}
            <strong>{t::peer(peer.name.as_deref())}</strong>
            if let Some(comment) = &peer.comment {
                {" "}<span class="pf-v6-u-text-color-subtle">{comment.clone()}</span>
            }
            {": "}{parts.join(", ")}
        </ListItem>
    }
}

fn sessions(inventory: &VpnInventory) -> Html {
    if inventory.bgp_sessions.is_empty() {
        return Html::default();
    }
    html! {
        <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
            {plain_head(&[t::COL_SESSION, t::COL_PEER, t::COL_STATE, t::COL_UPTIME, t::COL_PREFIXES])}
            <TableBody>{ for inventory.bgp_sessions.iter().map(session_row) }</TableBody>
        </ComposableTable>
    }
}

fn session_row(session: &BgpSessionSeen) -> Html {
    let peer = [
        session.remote_address.clone(),
        session.remote_as.map(|number| t::as_number(number.0)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let (text, color) = match session.established {
        true => (t::ESTABLISHED, Color::Green),
        false => (t::NOT_ESTABLISHED, Color::Red),
    };
    html! {
        <TableRow>
            <TableData data_label={t::COL_SESSION}><code>{session.name.clone()}</code></TableData>
            <TableData data_label={t::COL_PEER}>{peer}</TableData>
            <TableData data_label={t::COL_STATE}>
                <Label compact=true {color} label={text}/>
            </TableData>
            <TableData data_label={t::COL_UPTIME}>{or_dash(&session.uptime)}</TableData>
            <TableData data_label={t::COL_PREFIXES}>
                {session.prefix_count.map(|count| count.to_string()).unwrap_or_else(|| "–".into())}
            </TableData>
        </TableRow>
    }
}
