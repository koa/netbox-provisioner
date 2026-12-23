//! Scope: The form of „GRE-Tunnel“; nothing else.
//!
//! „GRE-Tunnel“: the other device, NetBox's IPsec profile (or none), the BGP groups the tunnel
//! carries and the MTU of both interfaces (`greTunnelOptions`).
use super::{Choice, NetboxHelper, t};
use crate::{
    components::widgets::popup::Select,
    error::FrontendError,
    graphql::{
        authenticated::{
            helper_options::{GreTunnelOptions, GreTunnelOptionsQuery},
            types::DeviceVariables,
        },
        request,
    },
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Form, FormGroup, Spinner, SpinnerSize, Switch, TextInput};
use std::collections::BTreeSet;
use yew::{Context, Html, html, html::Scope, platform::spawn_local};

pub enum GreMsg {
    Options(Result<GreTunnelOptions, FrontendError>),
    Peer(u32),
    /// none: GRE without IPsec
    Profile(Option<u32>),
    Group(String, bool),
    Mtu(String),
}

/// What „GRE-Tunnel“ is choosing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GreChoice {
    pub(super) peer: Option<u32>,
    pub(super) ipsec_profile: Option<u32>,
    pub(super) bgp_groups: BTreeSet<String>,
    pub(super) mtu: String,
}

/// The entry for GRE without IPsec in the select of profiles.
const NO_PROFILE: u32 = 0;

impl NetboxHelper {
    pub(super) fn update_gre(&mut self, ctx: &Context<Self>, msg: GreMsg) -> bool {
        match msg {
            GreMsg::Options(options) => {
                // with one profile, that one
                if let Ok(options) = &options
                    && self.gre.ipsec_profile.is_none()
                    && let [profile] = options.ipsec_profiles.as_slice()
                {
                    self.gre.ipsec_profile = Some(profile.id as u32);
                    self.choose(ctx);
                }
                self.gre_options = Some(options);
            }
            GreMsg::Peer(peer) => {
                self.gre.peer = Some(peer);
                self.choose(ctx);
            }
            GreMsg::Profile(profile) => {
                self.gre.ipsec_profile = profile;
                self.choose(ctx);
            }
            GreMsg::Group(group, on) => {
                if on {
                    self.gre.bgp_groups.insert(group);
                } else {
                    self.gre.bgp_groups.remove(&group);
                }
                self.choose(ctx);
            }
            GreMsg::Mtu(mtu) => {
                self.gre.mtu = mtu;
                self.choose(ctx);
            }
        }
        true
    }
    pub(super) fn gre_form(&self, ctx: &Context<Self>) -> Html {
        let options = match &self.gre_options {
            None => return html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(options)) => options,
        };
        let peers: Vec<Choice> = options
            .peers
            .iter()
            .map(|peer| Choice {
                id: peer.id as u32,
                text: peer.name.clone(),
            })
            .collect();
        let profiles: Vec<Choice> = std::iter::once(Choice {
            id: NO_PROFILE,
            text: t::GRE_NO_IPSEC.into(),
        })
        .chain(options.ipsec_profiles.iter().map(|profile| Choice {
            id: profile.id as u32,
            text: profile.name.clone(),
        }))
        .collect();
        let peer = peers.iter().find(|c| Some(c.id) == self.gre.peer).cloned();
        let profile = profiles
            .iter()
            .find(|c| c.id == self.gre.ipsec_profile.unwrap_or(NO_PROFILE))
            .cloned();
        html! {
            <Form>
                <FormGroup label={t::GRE_PEER}>
                    <Select<Choice>
                        placeholder={t::CHOOSE_GRE_PEER}
                        selected={peer}
                        entries={peers}
                        onselect={ctx.link().callback(|choice: Choice| GreMsg::Peer(choice.id))}
                    />
                </FormGroup>
                <FormGroup label={t::GRE_IPSEC_PROFILE}>
                    <Select<Choice>
                        placeholder={t::GRE_NO_IPSEC}
                        selected={profile}
                        entries={profiles}
                        onselect={ctx.link().callback(|choice: Choice| {
                            GreMsg::Profile((choice.id != NO_PROFILE).then_some(choice.id))
                        })}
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
                                checked={self.gre.bgp_groups.contains(group)}
                                onchange={ctx.link().callback(move |on| GreMsg::Group(name.clone(), on))}
                            />
                        }
                    }) }
                </FormGroup>
                <FormGroup label={t::GRE_MTU}>
                    <TextInput
                        value={self.gre.mtu.clone()}
                        placeholder={options.default_mtu.to_string()}
                        onchange={ctx.link().callback(GreMsg::Mtu)}
                    />
                </FormGroup>
                if !options.endpoint_pool {
                    <p>{t::GRE_NO_ENDPOINT_POOL}</p>
                }
            </Form>
        }
    }
}

pub(super) fn fetch_gre_options(scope: Scope<NetboxHelper>, id: u32) {
    spawn_local(async move {
        let query = GreTunnelOptionsQuery::build(DeviceVariables { id: id as i32 });
        let options = request(scope.clone(), query).await.and_then(|data| {
            data.topology
                .device_by_id
                .map(|device| device.gre_tunnel_options)
                .ok_or(FrontendError::MissingData)
        });
        scope.send_message(GreMsg::Options(options));
    });
}
