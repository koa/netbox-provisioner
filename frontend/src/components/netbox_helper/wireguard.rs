//! Scope: The form of „WireGuard-Tunnel“; nothing else.
//!
//! „WireGuard-Tunnel“: the other device, who waits for whom (the stronger hub, between equals
//! chosen here), the name the waiting end is reached at, the port, the BGP groups the tunnel
//! carries and the MTU of both interfaces (`wireguardTunnelOptions`).
use super::{Choice, NetboxHelper, t};
use crate::{
    components::widgets::popup::Select,
    error::FrontendError,
    graphql::{
        authenticated::{
            helper_options::{WireguardPeer, WireguardTunnelOptions, WireguardTunnelOptionsQuery},
            types::DeviceVariables,
        },
        request,
    },
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Form, FormGroup, Spinner, SpinnerSize, Switch, TextInput};
use std::collections::BTreeSet;
use yew::{Context, Html, html, html::Scope, platform::spawn_local};

pub enum WireguardMsg {
    Options(Result<WireguardTunnelOptions, FrontendError>),
    Peer(u32),
    DeviceWaits(bool),
    Endpoint(String),
    Port(String),
    Group(String, bool),
    Mtu(String),
}

/// What „WireGuard-Tunnel“ is choosing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WireguardChoice {
    pub(super) peer: Option<u32>,
    pub(super) device_waits: bool,
    pub(super) endpoint: String,
    pub(super) port: String,
    pub(super) bgp_groups: BTreeSet<String>,
    pub(super) mtu: String,
}

/// Whether the device waits for `peer`: the stronger hub (none below any), between equals as
/// chosen (`wireguard_tunnel::waits`).
pub(super) fn device_waits(own: Option<i32>, peer: &WireguardPeer, chosen: bool) -> bool {
    if own == peer.hub {
        chosen
    } else {
        own > peer.hub
    }
}

impl NetboxHelper {
    pub(super) fn update_wireguard(&mut self, ctx: &Context<Self>, msg: WireguardMsg) -> bool {
        match msg {
            WireguardMsg::Options(options) => self.wireguard_options = Some(options),
            WireguardMsg::Peer(peer) => self.wireguard.peer = Some(peer),
            WireguardMsg::DeviceWaits(waits) => self.wireguard.device_waits = waits,
            WireguardMsg::Endpoint(name) => self.wireguard.endpoint = name,
            WireguardMsg::Port(port) => self.wireguard.port = port,
            WireguardMsg::Group(group, on) => {
                if on {
                    self.wireguard.bgp_groups.insert(group);
                } else {
                    self.wireguard.bgp_groups.remove(&group);
                }
            }
            WireguardMsg::Mtu(mtu) => self.wireguard.mtu = mtu,
        }
        self.choose(ctx);
        true
    }
    pub(super) fn wireguard_form(&self, ctx: &Context<Self>) -> Html {
        let options = match &self.wireguard_options {
            None => return html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(options)) => options,
        };
        let peers: Vec<Choice> = options
            .peers
            .iter()
            .map(|peer| Choice {
                id: peer.device.id as u32,
                text: peer.device.name.clone(),
            })
            .collect();
        let chosen = self.wireguard.peer.and_then(|id| {
            options
                .peers
                .iter()
                .find(|peer| peer.device.id as u32 == id)
        });
        let selected = peers
            .iter()
            .find(|c| Some(c.id) == self.wireguard.peer)
            .cloned();
        let who = chosen.map(|peer| {
            let waits = device_waits(options.hub, peer, self.wireguard.device_waits);
            let (waiting, connecting) = if waits {
                (t::THIS_DEVICE, peer.device.name.as_str())
            } else {
                (peer.device.name.as_str(), t::THIS_DEVICE)
            };
            let waiting_reachable = if waits {
                options.reachable
            } else {
                peer.reachable
            };
            let equal = options.hub == peer.hub;
            html! {<>
                if equal {
                    <Switch
                        label={t::WIREGUARD_WAITS_HERE}
                        checked={self.wireguard.device_waits}
                        onchange={ctx.link().callback(WireguardMsg::DeviceWaits)}
                    />
                } else {
                    <p>{t::wireguard_waiting(waiting, connecting)}</p>
                }
                if !waiting_reachable && self.wireguard.endpoint.trim().is_empty() {
                    <p class="pf-v6-u-text-color-status-warning">{t::WIREGUARD_ENDPOINT_NEEDED}</p>
                }
            </>}
        });
        let free_port = chosen
            .map(|peer| peer.free_port.to_string())
            .unwrap_or_default();
        html! {
            <Form>
                <FormGroup label={t::WIREGUARD_PEER}>
                    <Select<Choice>
                        placeholder={t::CHOOSE_GRE_PEER}
                        selected={selected}
                        entries={peers}
                        onselect={ctx.link().callback(|choice: Choice| WireguardMsg::Peer(choice.id))}
                    />
                </FormGroup>
                {who}
                <FormGroup label={t::WIREGUARD_ENDPOINT}>
                    <TextInput
                        value={self.wireguard.endpoint.clone()}
                        placeholder={t::WIREGUARD_ENDPOINT_OPTIONAL}
                        onchange={ctx.link().callback(WireguardMsg::Endpoint)}
                    />
                </FormGroup>
                <FormGroup label={t::WIREGUARD_PORT}>
                    <TextInput
                        value={self.wireguard.port.clone()}
                        placeholder={free_port}
                        onchange={ctx.link().callback(WireguardMsg::Port)}
                    />
                </FormGroup>
                <FormGroup label={t::GRE_BGP_GROUPS}>
                    if options.bgp_groups.is_empty() {
                        <p>{t::GRE_NO_BGP_GROUPS}</p>
                    }
                    { for options.bgp_groups.iter().map(|group| {
                        let name = group.clone();
                        html! {
                            <Switch
                                label={group.clone()}
                                checked={self.wireguard.bgp_groups.contains(group)}
                                onchange={ctx.link().callback(move |on| WireguardMsg::Group(name.clone(), on))}
                            />
                        }
                    }) }
                </FormGroup>
                <FormGroup label={t::WIREGUARD_MTU}>
                    <TextInput
                        value={self.wireguard.mtu.clone()}
                        placeholder={options.default_mtu.to_string()}
                        onchange={ctx.link().callback(WireguardMsg::Mtu)}
                    />
                </FormGroup>
            </Form>
        }
    }
}

pub(super) fn fetch_wireguard_options(scope: Scope<NetboxHelper>, id: u32) {
    spawn_local(async move {
        let query = WireguardTunnelOptionsQuery::build(DeviceVariables { id: id as i32 });
        let options = request(scope.clone(), query).await.and_then(|data| {
            data.topology
                .device_by_id
                .map(|device| device.wireguard_tunnel_options)
                .ok_or(FrontendError::MissingData)
        });
        scope.send_message(WireguardMsg::Options(options));
    });
}
