//! Scope: The findings about NetBox for a site or the whole network; not their words
//! (`i18n::findings`).
//!
//! What NetBox lacks or what doesn't fit together, for a site or the whole network
//! (`TopologyHolder.findings`): devices, ports, VLANs and tunnels link to their views in the
//! provisioner, what it has no page for (addresses, prefixes, services, pools) into NetBox.
use crate::{
    components::device_link::DeviceLink,
    error::FrontendError,
    graphql::{
        authenticated::{
            findings::{
                CpuRoute, Finding, FindingKind as Kind, Findings, FindingsVariables, PrefixPool,
                RadioPathPart, ScopeKind, ScopeRef, TunnelRef,
            },
            types::{
                AddressRef, DeviceRef, InterfaceRef, IpVersion, PrefixRef, ServiceRef, Severity,
                VlanRef,
            },
        },
        live::{Subscription, watch_data},
    },
    i18n::findings as t,
    routes::{AppRoute, ConnectionKind, PortView, VlanView},
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, CardHeader, CardTitle, Color, ExpandableSection, Icon, Label, List, ListItem,
    ListType, Spinner,
};
use yew::{Component, Context, Html, Properties, html, html_nested};
use yew_nested_router::components::Link;

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct FindingsProps {
    /// the site whose devices' findings are shown; without, those about the whole network,
    /// and nothing when there are none
    pub site: Option<u32>,
}

pub struct FindingsList {
    data: Option<Result<(String, Vec<Finding>), FrontendError>>,
    /// shown again when NetBox changed
    _subscription: Subscription,
}

pub enum FindingsMsg {
    Data(Result<(String, Vec<Finding>), FrontendError>),
}

impl Component for FindingsList {
    type Message = FindingsMsg;
    type Properties = FindingsProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let variables = FindingsVariables {
            site: ctx.props().site.map(|site| site as i32),
            device: None,
            after: None,
        };
        let subscription = watch_data(ctx.link(), Findings::build(variables), move |data| {
            let data = data.map(|data| (data.topology.netbox_url, data.topology.findings));
            scope.send_message(FindingsMsg::Data(data));
        });
        Self {
            data: None,
            _subscription: subscription,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            FindingsMsg::Data(data) => self.data = Some(data),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let site = ctx.props().site;
        let body = match &self.data {
            None if site.is_none() => return Html::default(),
            None => html!(<Spinner/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok((_, findings))) if findings.is_empty() => match site {
                Some(_) => html!(<p>{t::NONE}</p>),
                None => return Html::default(),
            },
            Some(Ok((netbox, findings))) => grouped(netbox, findings),
        };
        let title = if site.is_some() {
            t::TITLE
        } else {
            t::NETWORK_TITLE
        };
        let counts = match &self.data {
            Some(Ok((_, findings))) if !findings.is_empty() => {
                let hints = findings.iter().filter(|f| is_hint(f.severity)).count();
                Some(t::counts(findings.len() - hints, hints))
            }
            _ => None,
        };
        html! {
            <Card class="findings">
                <CardHeader>
                    <CardTitle>
                        {title}
                        if let Some(counts) = counts {
                            <span class="card-title-aside">{counts}</span>
                        }
                    </CardTitle>
                </CardHeader>
                <CardBody>{body}</CardBody>
            </Card>
        }
    }
}

fn is_hint(severity: Severity) -> bool {
    matches!(severity, Severity::Hint | Severity::Other)
}

/// The errors and warnings open, the hints folded below them.
fn grouped(netbox: &str, findings: &[Finding]) -> Html {
    let (hints, open): (Vec<Finding>, Vec<Finding>) = findings
        .iter()
        .cloned()
        .partition(|finding| is_hint(finding.severity));
    let toggle = t::hints(hints.len());
    html! {<>
        if !open.is_empty() {
            {finding_list(netbox, &open)}
        }
        if !hints.is_empty() {
            <ExpandableSection toggle_text_hidden={toggle.clone()} toggle_text_expanded={toggle}>
                {finding_list(netbox, &hints)}
            </ExpandableSection>
        }
    </>}
}

/// The findings, each object a link into NetBox at `netbox` (ending in `/`).
pub fn finding_list(netbox: &str, findings: &[Finding]) -> Html {
    let links = Links { netbox };
    html! {
        <List r#type={ListType::Bordered}>
            { for findings.iter().map(|finding| html_nested! {
                <ListItem>
                    <div class="finding">
                        {severity_label(finding.severity)}
                        <span>{links.describe(&finding.kind)}</span>
                    </div>
                </ListItem>
            }) }
        </List>
    }
}

/// What `kind` says, its objects linked into NetBox at `netbox` (ending in `/`).
pub fn describe(netbox: &str, kind: &Kind) -> Html {
    Links { netbox }.describe(kind)
}

/// How bad a finding is, as a colored label.
pub fn severity_label(severity: Severity) -> Html {
    let (label, color) = match severity {
        Severity::Error => (t::ERROR, Color::Red),
        Severity::Warning => (t::WARNING, Color::Orange),
        Severity::Hint | Severity::Other => (t::HINT, Color::Blue),
    };
    html!(<Label compact=true {color} label={label}/>)
}

/// A link to `path` in NetBox' web UI at `netbox` (ending in `/`).
pub fn netbox_link(netbox: &str, path: &str, text: &str) -> Html {
    external_link(format!("{netbox}{path}"), html!({ text.to_string() }))
}

/// A link out of the provisioner into NetBox: a new tab, the external icon after it, so it is
/// never taken for a page of the provisioner (docs/concepts/ui.md, „Links und Referenzen“).
pub fn external_link(href: String, content: Html) -> Html {
    html! {
        <a {href} target="_blank" rel="noopener" title={crate::i18n::common::OPENS_NETBOX}>
            {content}{"\u{a0}"}{Icon::ExternalLinkAlt}
        </a>
    }
}

/// A device of a finding, linking to its page; one without a site isn't the provisioner's and
/// stands alone (`DeviceLink`).
pub fn device_ref(device: &DeviceRef) -> Html {
    html!(<DeviceLink site={device.site.map(|s| s as u32)} id={device.id as u32} name={device.name.clone()}/>)
}

/// A port's name as a link to its page in the provisioner; a port of a device without a site
/// (not the provisioner's) stands alone.
pub fn port_link(interface: &InterfaceRef) -> Html {
    let device = &interface.device;
    match device.site {
        Some(_) => {
            let to = AppRoute::port(device.id as u32, interface.id as u32, PortView::Overview);
            html!(<Link<AppRoute> {to}>{interface.name.clone()}</Link<AppRoute>>)
        }
        None => html!({ interface.name.clone() }),
    }
}

/// A port of a finding: its device and its name, each linking to its page in the provisioner.
pub fn interface_ref(interface: &InterfaceRef) -> Html {
    html!(<>{device_ref(&interface.device)}{" "}{port_link(interface)}</>)
}

/// Links to the objects of a finding: in the provisioner where it has a page, else in NetBox'
/// web UI.
struct Links<'a> {
    /// ends in `/`
    netbox: &'a str,
}

impl Links<'_> {
    fn link(&self, path: &str, text: &str) -> Html {
        netbox_link(self.netbox, path, text)
    }
    fn device(&self, device: &DeviceRef) -> Html {
        device_ref(device)
    }
    fn interface(&self, interface: &InterfaceRef) -> Html {
        interface_ref(interface)
    }
    fn address(&self, address: &AddressRef) -> Html {
        self.link(
            &format!("ipam/ip-addresses/{}/", address.id),
            &address.address,
        )
    }
    fn prefix(&self, prefix: &PrefixRef) -> Html {
        self.link(&format!("ipam/prefixes/{}/", prefix.id), &prefix.prefix)
    }
    fn service(&self, service: &ServiceRef) -> Html {
        self.link(&format!("ipam/services/{}/", service.id), &service.name)
    }
    fn tunnel(&self, tunnel: &TunnelRef) -> Html {
        let to = AppRoute::connection(ConnectionKind::Tunnel, tunnel.id as u32);
        html!(<Link<AppRoute> {to}>{tunnel.name.clone()}</Link<AppRoute>>)
    }
    fn vlan(&self, vlan: &VlanRef) -> Html {
        let to = AppRoute::vlan(vlan.id as u32, VlanView::Overview);
        html!(<Link<AppRoute> {to}>{t::vlan_name(vlan.vid, &vlan.name)}</Link<AppRoute>>)
    }
    fn interfaces(&self, interfaces: &[InterfaceRef]) -> Html {
        t::list(interfaces.iter().map(|i| self.interface(i)).collect())
    }
    fn pool(&self, pool: &PrefixPool) -> Html {
        let tag = t::pool(matches!(pool, PrefixPool::Loopback));
        self.link(&format!("ipam/prefixes/?tag={tag}"), &format!("„{tag}“"))
    }

    /// the site, location, region or site group a pool is scoped to
    fn scope(&self, scope: &ScopeRef) -> Html {
        let kind = match scope.kind {
            ScopeKind::Site => "sites",
            ScopeKind::Location => "locations",
            ScopeKind::Region => "regions",
            ScopeKind::SiteGroup => "site-groups",
            ScopeKind::Other => return html!(&scope.name),
        };
        let path = format!("dcim/{kind}/{}/", scope.id);
        t::scope(scope.kind, self.link(&path, &scope.name))
    }

    fn describe(&self, kind: &Kind) -> Html {
        let version = |v: &IpVersion| t::version(matches!(v, IpVersion::V6));
        match kind {
            Kind::PoolMissing(f) => t::pool_missing(self.pool(&f.pool), version(&f.version)),
            Kind::PoolNearlyFull(f) => t::pool_nearly_full(
                self.pool(&f.pool),
                version(&f.version),
                f.scope.as_ref().map(|scope| self.scope(scope)),
                f.free.0,
                f.size.0,
            ),
            Kind::NoLoopback(f) => t::no_loopback(self.device(&f.device)),
            Kind::NoPrimaryIpv4(f) => t::no_primary_ipv4(self.device(&f.device)),
            Kind::NoCountry(f) => t::no_country(
                self.device(&f.device),
                f.site
                    .as_ref()
                    .map(|site| self.link(&format!("dcim/sites/{}/", site.id), &site.name)),
                f.region.as_deref(),
            ),
            Kind::PrimaryIpv4NotOnLoopback(f) => t::primary_not_on_loopback(
                self.device(&f.device),
                self.address(&f.address),
                f.interface.as_ref().map(|i| self.interface(i)),
            ),
            Kind::AddressWithoutPrefix(f) => t::address_without_prefix(
                self.interface(&f.interface),
                self.address(&f.address),
                f.dhcp,
            ),
            Kind::DhcpPoolEmpty(f) => t::dhcp_pool_empty(
                self.interface(&f.interface),
                self.address(&f.address),
                f.prefix.as_ref().map(|prefix| self.prefix(prefix)),
            ),
            Kind::LeaseMacNotPrimary(f) => t::lease_mac_not_primary(
                self.interface(&f.interface),
                self.address(&f.address),
                &f.macs,
                self.interface(&f.server),
            ),
            Kind::PortLikeName(f) => t::port_like_name(self.interface(&f.interface)),
            Kind::RadioWithoutRole(f) => t::radio_without_role(self.interface(&f.interface)),
            Kind::DeviceTypeWithoutProfile(f) => {
                t::device_type_without_profile(self.device(&f.device), &f.device_type)
            }
            Kind::BoardProfileInvalid(f) => {
                t::board_profile_invalid(self.device(&f.device), &f.device_type, &f.error)
            }
            Kind::WlanPortOnWifiBoard(f) => {
                t::wlan_port_on_wifi_board(self.interface(&f.interface), &f.device_type)
            }
            Kind::NatWithoutInternet(f) => t::nat_without_internet(self.interface(&f.interface)),
            Kind::InternalFirewallOnOspf(f) => {
                t::internal_firewall_on_ospf(self.interface(&f.interface), self.prefix(&f.prefix))
            }
            Kind::InternalFirewallTagsDiffer(f) => t::internal_firewall_tags_differ(
                self.interface(&f.interface),
                self.prefix(&f.prefix),
                self.prefix(&f.other),
            ),
            Kind::InternalFirewallWithoutGateway(f) => {
                t::internal_firewall_without_gateway(self.prefix(&f.prefix))
            }
            Kind::RoutedByCpu(f) => t::routed_by_cpu(
                self.interface(&f.interface),
                matches!(f.reason, CpuRoute::Uplink),
            ),
            Kind::TunnelEndUnreachable(f) => {
                t::tunnel_end_unreachable(self.interface(&f.interface), self.tunnel(&f.tunnel))
            }
            Kind::TunnelEndpointCarried(f) => t::tunnel_endpoint_carried(
                self.interface(&f.interface),
                self.tunnel(&f.tunnel),
                &f.address,
                &f.prefix,
            ),
            Kind::TunnelAtWrongInterface(f) => {
                t::tunnel_at_wrong_interface(self.interface(&f.interface), self.tunnel(&f.tunnel))
            }
            Kind::HubRoleContradicts(f) => t::hub_role_contradicts(
                self.interface(&f.interface),
                self.tunnel(&f.tunnel),
                &f.role,
                f.hub,
                f.other.as_ref().map(|other| self.interface(other)),
                f.other_hub,
            ),
            Kind::NoWayToRoot(f) => t::no_way_to_root(self.device(&f.device)),
            Kind::DeviceNameTaken(f) => t::device_name_taken(
                self.device(&f.device),
                f.others.iter().map(|other| self.device(other)).collect(),
            ),
            Kind::WatchdogTargetInvalid(f) => {
                t::watchdog_target_invalid(self.device(&f.device), &f.value)
            }
            Kind::LoopbackWithoutOspf(f) => {
                t::loopback_without_ospf(self.device(&f.device), self.address(&f.address))
            }
            Kind::VlanWithoutGroup(f) => t::vlan_without_group(
                self.interface(&f.interface),
                self.link(&format!("ipam/vlans/{}/", f.vlan), &t::vlan(f.vlan)),
            ),
            Kind::MtuMismatch(f) => t::mtu_mismatch(
                self.interface(&f.interface),
                f.mtu,
                self.interface(&f.far_end),
                f.far_mtu,
            ),
            Kind::OspfOnOneEnd(f) => {
                t::ospf_on_one_end(self.interface(&f.interface), self.interface(&f.far_end))
            }
            Kind::NoCommonSubnet(f) => {
                t::no_common_subnet(self.interface(&f.interface), self.interface(&f.far_end))
            }
            Kind::AddressWithoutOspf(f) => {
                t::address_without_ospf(self.interface(&f.interface), self.interface(&f.far_end))
            }
            Kind::WlanWithoutVlan(f) => t::wlan_without_vlan(
                self.link(&format!("wireless/wireless-lans/{}/", f.id), &f.ssid),
                self.link(
                    &format!("wireless/wireless-lan-groups/{}/", f.group.id),
                    &f.group.name,
                ),
            ),
            Kind::WlanGroupWithoutController(f) => t::wlan_group_without_controller(self.link(
                &format!("wireless/wireless-lan-groups/{}/", f.group.id),
                &f.group.name,
            )),
            Kind::VlanWithSeveralGateways(f) => {
                t::vlan_with_several_gateways(self.vlan(&f.vlan), self.interfaces(&f.interfaces))
            }
            Kind::VlanWithoutGateway(f) => t::vlan_without_gateway(
                self.vlan(&f.vlan),
                (!f.interfaces.is_empty()).then(|| self.interfaces(&f.interfaces)),
            ),
            Kind::TaggedVlanOnPort(f) => t::tagged_vlan_on_port(
                self.interface(&f.interface),
                t::list(f.vlans.iter().map(|v| self.vlan(v)).collect()),
            ),
            Kind::RadioPathIncomplete(f) => t::radio_path_incomplete(
                self.interface(&f.radio),
                f.missing
                    .iter()
                    .filter_map(|part| match part {
                        RadioPathPart::RouterCable => Some(t::RADIO_ROUTER_CABLE),
                        RadioPathPart::WirelessLink => Some(t::RADIO_WIRELESS_LINK),
                        RadioPathPart::Ssid => Some(t::RADIO_SSID),
                        RadioPathPart::PeerRouterCable => Some(t::RADIO_PEER_ROUTER_CABLE),
                        RadioPathPart::Other => None,
                    })
                    .collect(),
            ),
            Kind::LabelNotFarEnd(f) => t::label_not_far_end(
                self.interface(&f.interface),
                f.label.as_deref(),
                self.device(&f.far_end.device),
            ),
            Kind::VlanWithoutPort(f) => {
                t::vlan_without_port(self.interface(&f.interface), self.vlan(&f.vlan))
            }
            Kind::ForwardWithoutRouter(f) => t::forward_without_router(
                self.service(&f.service),
                self.address(&f.address),
                self.link(&format!("dcim/sites/{}/", f.site.id), &f.site.name),
            ),
            Kind::ForwardWithoutSite(f) => {
                t::forward_without_site(self.service(&f.service), self.address(&f.address))
            }
            Kind::ForwardPortTaken(f) => t::forward_port_taken(
                self.service(&f.service),
                &f.port,
                self.device(&f.router),
                self.service(&f.by),
            ),
            Kind::ForwardIncomplete(f) => t::forward_incomplete(self.service(&f.service)),
            Kind::Unknown => t::UNKNOWN.into(),
        }
    }
}

/// The text for a card of a list: how many findings, how many errors.
pub fn count(severities: impl IntoIterator<Item = Severity>) -> Option<String> {
    let (mut all, mut error_count) = (0, 0);
    for severity in severities {
        all += 1;
        error_count += usize::from(severity == Severity::Error);
    }
    t::count(all, error_count)
}
