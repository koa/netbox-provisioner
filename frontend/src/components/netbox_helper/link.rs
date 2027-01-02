//! Scope: The forms of „Verbindung“ and „Verbindung abräumen“; nothing else.
//!
//! „Verbindung“ and „Verbindung abräumen“: the ports of the device and of the routers
//! (`linkPorts`), the ends chosen, and a button to take a link in the way out of NetBox.
use super::{Choice, HelperKind, NetboxHelper, t};
use crate::{
    components::widgets::popup::Select,
    error::FrontendError,
    graphql::{
        authenticated::{
            helper_options::{LinkPort, LinkPorts},
            types::DeviceVariables,
        },
        request,
    },
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Button, ButtonVariant, Form, FormGroup, Spinner, SpinnerSize, TextInput,
};
use yew::{Context, Html, html, html::Scope, platform::spawn_local};

pub enum LinkMsg {
    Ports(Result<LinkPorts, FrontendError>),
    Port(Choice),
    PeerDevice(Choice),
    Peer(Choice),
    Mtu(String),
    /// „Verbindung abräumen“ with this port
    DisconnectPort(u32),
}

/// The ends of a link being chosen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkChoice {
    pub(super) port: Option<u32>,
    pub(super) peer_device: Option<u32>,
    pub(super) peer: Option<u32>,
    pub(super) mtu: String,
}

impl NetboxHelper {
    pub(super) fn update_link(&mut self, ctx: &Context<Self>, msg: LinkMsg) -> bool {
        match msg {
            LinkMsg::Ports(ports) => self.ports = Some(ports),
            LinkMsg::Port(port) => {
                self.link.port = Some(port.id);
                // a cable to a router: its other end
                let far = self
                    .port(port.id)
                    .and_then(|p| p.connected.first())
                    .map(|far| (far.device.id as u32, far.id as u32));
                if let Some((device, far)) = far {
                    self.link.peer_device = Some(device);
                    self.link.peer = Some(far);
                }
                self.choose(ctx);
            }
            LinkMsg::PeerDevice(device) => {
                if self.link.peer_device != Some(device.id) {
                    self.link.peer = None;
                }
                self.link.peer_device = Some(device.id);
                self.choose(ctx);
            }
            LinkMsg::Peer(port) => {
                self.link.peer = Some(port.id);
                self.choose(ctx);
            }
            LinkMsg::Mtu(mtu) => {
                self.link.mtu = mtu;
                self.choose(ctx);
            }
            LinkMsg::DisconnectPort(port) => {
                self.kind = HelperKind::Disconnect;
                self.disconnect = Some(port);
                self.choose(ctx);
            }
        }
        true
    }
    pub(super) fn ports(&self) -> Option<&LinkPorts> {
        self.ports.as_ref().and_then(|ports| ports.as_ref().ok())
    }
    pub(super) fn port(&self, id: u32) -> Option<&LinkPort> {
        self.ports()?
            .topology
            .device_by_id
            .as_ref()?
            .link_ports
            .iter()
            .find(|port| port.id as u32 == id)
    }
    /// A port of any router, with its device's name.
    pub(super) fn any_port(&self, id: u32) -> Option<PortOf<'_>> {
        self.ports()?
            .topology
            .all_devices
            .iter()
            .find_map(|device| {
                device
                    .link_ports
                    .iter()
                    .find(|port| port.id as u32 == id)
                    .map(|port| PortOf {
                        device: device.name.as_str(),
                        port,
                    })
            })
    }
    /// The chosen ends of „Verbindung“ whose link is in the way: a cable elsewhere, or an IPv4
    /// of the transfer pool not in a network with the other end. Another address (a customer
    /// network) „Verbindung abräumen“ doesn't take: the plan refuses the port with it.
    /// As buttons: the port's id, and what disconnecting it reads as.
    pub(super) fn in_the_way(&self) -> Vec<Choice> {
        let (Some(own), Some(peer)) = (self.link.port, self.link.peer) else {
            return Vec::new();
        };
        let ends = [(own, peer), (peer, own)];
        ends.iter()
            .filter_map(|&(end, other)| {
                let PortOf { device, port } = self.any_port(end).or_else(|| {
                    // the device's own port (the device may not be a router in the list)
                    let device = self.ports()?.topology.device_by_id.as_ref()?;
                    self.port(end).map(|port| PortOf {
                        device: device.name.as_str(),
                        port,
                    })
                })?;
                let other_port = self
                    .any_port(other)
                    .map(|of| of.port)
                    .or_else(|| self.port(other));
                let cabled_elsewhere =
                    port.cabled && !port.connected.iter().any(|far| far.id as u32 == other);
                let addressed_elsewhere = port.ipv4_in_transfer
                    && port.ipv4.as_deref().is_some_and(|own| {
                        !other_port
                            .and_then(|other| other.ipv4.as_deref())
                            .is_some_and(|other| same_network(own, other))
                    });
                (cabled_elsewhere || addressed_elsewhere).then(|| Choice {
                    id: end,
                    text: t::disconnect_port(device, &port.name),
                })
            })
            .collect()
    }
    pub(super) fn disconnect_form(&self, ctx: &Context<Self>) -> Html {
        // the port's row gave it: nothing to choose
        if self.fixed_port {
            return Html::default();
        }
        let ports = match &self.ports {
            None => return html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(ports)) => ports,
        };
        let mut entries: Vec<Choice> = ports
            .topology
            .device_by_id
            .iter()
            .flat_map(|device| &device.link_ports)
            .filter(|port| port.cabled || port.ipv4_in_transfer)
            .map(port_choice)
            .collect();
        // a port at the far end, from „Verbindung“
        if let Some(id) = self.disconnect
            && !entries.iter().any(|entry| entry.id == id)
            && let Some(PortOf { device, port }) = self.any_port(id)
        {
            entries.push(Choice {
                id,
                text: format!("{device} {}", port.name),
            });
        }
        let selected = self
            .disconnect
            .and_then(|id| entries.iter().find(|entry| entry.id == id).cloned());
        html! {
            <Form>
                <FormGroup label={t::PORT}>
                    <Select<Choice>
                        placeholder={t::CHOOSE_PORT}
                        selected={selected}
                        entries={entries}
                        onselect={ctx.link().callback(|port: Choice| LinkMsg::DisconnectPort(port.id))}
                    />
                </FormGroup>
            </Form>
        }
    }
    pub(super) fn link_form(&self, ctx: &Context<Self>) -> Html {
        let ports = match &self.ports {
            None => return html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(ports)) => ports,
        };
        let choices =
            |ports: &[LinkPort]| -> Vec<Choice> { ports.iter().map(port_choice).collect() };
        let own = ports
            .topology
            .device_by_id
            .as_ref()
            .map(|device| choices(&device.link_ports))
            .unwrap_or_default();
        let devices: Vec<Choice> = ports
            .topology
            .all_devices
            .iter()
            .filter(|device| device.id as u32 != ctx.props().id)
            .map(|device| Choice {
                id: device.id as u32,
                text: t::link_device(&device.name, device.site.as_ref().map(|s| s.name.as_str())),
            })
            .collect();
        let peer_ports = self
            .link
            .peer_device
            .and_then(|id| {
                ports
                    .topology
                    .all_devices
                    .iter()
                    .find(|d| d.id as u32 == id)
            })
            .map(|device| choices(&device.link_ports))
            .unwrap_or_default();
        let selected = |entries: &[Choice], id: Option<u32>| {
            id.and_then(|id| entries.iter().find(|entry| entry.id == id).cloned())
        };
        let mtu = self.link.mtu.clone();
        let in_the_way = self.in_the_way();
        html! {
            <Form>
                if !self.fixed_port {
                    <FormGroup label={t::PORT}>
                        <Select<Choice>
                            placeholder={t::CHOOSE_PORT}
                            selected={selected(&own, self.link.port)}
                            entries={own}
                            onselect={ctx.link().callback(LinkMsg::Port)}
                        />
                    </FormGroup>
                }
                <FormGroup label={t::PEER_DEVICE}>
                    <Select<Choice>
                        placeholder={t::CHOOSE_DEVICE}
                        selected={selected(&devices, self.link.peer_device)}
                        entries={devices}
                        onselect={ctx.link().callback(LinkMsg::PeerDevice)}
                    />
                </FormGroup>
                <FormGroup label={t::PEER_PORT}>
                    <Select<Choice>
                        placeholder={t::CHOOSE_PEER_PORT}
                        selected={selected(&peer_ports, self.link.peer)}
                        entries={peer_ports}
                        onselect={ctx.link().callback(LinkMsg::Peer)}
                    />
                </FormGroup>
                <FormGroup label={t::MTU}>
                    <TextInput
                        value={mtu}
                        placeholder={t::MTU_PLACEHOLDER}
                        onchange={ctx.link().callback(LinkMsg::Mtu)}
                    />
                </FormGroup>
                if !in_the_way.is_empty() {
                    <div class="helper-actions">
                        { for in_the_way.into_iter().map(|Choice { id, text }| html! {
                            <Button
                                variant={ButtonVariant::Secondary}
                                label={text}
                                onclick={ctx.link().callback(move |_| LinkMsg::DisconnectPort(id))}
                            />
                        })}
                    </div>
                }
            </Form>
        }
    }
}

/// A port to pick for a link, with its far end, cable, IPv4 and bridge.
pub(super) fn port_choice(port: &LinkPort) -> Choice {
    Choice {
        id: port.id as u32,
        text: t::link_port(
            &port.name,
            port.label.as_deref(),
            port.connected.first().map(|far| t::Port {
                device: &far.device.name,
                name: &far.name,
            }),
            port.cabled,
            port.ipv4.as_deref(),
            port.bridge.as_deref(),
        ),
    }
}

pub(super) fn fetch_ports(scope: Scope<NetboxHelper>, id: u32) {
    spawn_local(async move {
        let query = LinkPorts::build(DeviceVariables { id: id as i32 });
        let ports = request(scope.clone(), query).await;
        scope.send_message(LinkMsg::Ports(ports));
    });
}

/// Whether two IPv4 addresses with their length (`172.17.1.41/30`) are in one network.
pub(super) fn same_network(a: &str, b: &str) -> bool {
    let parse = |text: &str| -> Option<(u32, u32)> {
        let (address, len) = text.split_once('/')?;
        let address: std::net::Ipv4Addr = address.parse().ok()?;
        let len: u32 = len.parse().ok()?;
        let mask = u32::MAX.checked_shl(32 - len).unwrap_or(0);
        Some((u32::from(address) & mask, len))
    };
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a == b)
}

/// A router's port, with its device's name ([`NetboxHelper::any_port`]).
pub(super) struct PortOf<'a> {
    device: &'a str,
    port: &'a LinkPort,
}
