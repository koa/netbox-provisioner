//! Scope: The head of every page, from its route alone: which head a route has, the sites the
//! heads of a site and a device share, and the card every head is; not the heads that read
//! their subject (`switch`, `device::head`, `condition_head`).
//!
//! `app` renders `PageHead` above every page with the route and nothing else; each head reads
//! what it shows on its own. Its title, its switches to siblings and its tabs follow from the
//! route (`routes`). The sites with their devices are watched here once, for the site's head and
//! the device's switch and facts.
use crate::{
    components::{
        device::head::DeviceHead,
        frame::{
            condition_head::ConditionHead,
            switch::{NetworkTabs, ResidentHead, SiteHead, Sites},
            vpn_head::VpnHead,
        },
        network_map::tools::MapTools,
    },
    error::FrontendError,
    graphql::{
        authenticated::list_devices::ListSites,
        live::{Subscription, watch_data},
    },
    i18n::{bench, geo_map, menu as t, network_map as map, rollout},
    routes::{AppRoute, DeviceRoute, NetworkView, SiteRoute, SiteView, TenantRoute},
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{Card, CardBody, Color, Label, Level, Title};
use yew::{AttrValue, Component, Context, Html, Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct PageHeadProps {
    pub route: AppRoute,
}

/// The head of the page of its route.
pub struct PageHead {
    sites: Sites,
    error: Option<FrontendError>,
    /// shown again when NetBox changed
    _subscription: Subscription,
}

pub enum PageHeadMsg {
    Sites(Result<Sites, FrontendError>),
}

impl Component for PageHead {
    type Message = PageHeadMsg;
    type Properties = PageHeadProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let subscription = watch_data(ctx.link(), ListSites::build(()), move |data| {
            let sites = data.map(|data| data.topology.all_sites.into());
            scope.send_message(PageHeadMsg::Sites(sites));
        });
        Self {
            sites: Sites::from([]),
            error: None,
            _subscription: subscription,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            PageHeadMsg::Sites(Ok(sites)) => {
                self.sites = sites;
                self.error = None;
            }
            PageHeadMsg::Sites(Err(error)) => self.error = Some(error),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let sites = self.sites.clone();
        let head = match &ctx.props().route {
            AppRoute::Site(SiteRoute::List) => html!(<HeadCard title={t::SITES}/>),
            AppRoute::Network {
                view: NetworkView::Map,
            } => html! {
                <HeadCard title={t::ALL_SITES_MAP} actions={html!(<MapTools/>)}
                    facts={html!(<span>{map::INTRO_ALL}</span>)}/>
            },
            AppRoute::Network {
                view: NetworkView::Geo,
            } => html! {
                <HeadCard title={t::GEO_MAP} facts={html!(<span>{geo_map::INTRO}</span>)}/>
            },
            AppRoute::Network {
                view: NetworkView::Problems,
            } => html!(<ConditionHead/>),
            AppRoute::Bench => html! {
                <HeadCard title={t::BENCH} facts={html!(<span>{bench::INTRO}</span>)}/>
            },
            AppRoute::Network {
                view: NetworkView::Software,
            } => html! {
                <HeadCard title={t::ROLLOUT} facts={html!(<span>{rollout::INTRO}</span>)}/>
            },
            AppRoute::Network {
                view: NetworkView::Vpn,
            } => html!(<VpnHead/>),
            AppRoute::Tenant(TenantRoute::List) => html!(<ResidentHead/>),
            AppRoute::Tenant(TenantRoute::Object { id, .. }) => {
                html!(<ResidentHead id={Some(*id)}/>)
            }
            AppRoute::Site(SiteRoute::Object {
                id,
                view:
                    view @ (SiteView::Devices
                    | SiteView::Problems
                    | SiteView::Map
                    | SiteView::Geo
                    | SiteView::Rollout
                    | SiteView::Bench
                    | SiteView::Netbox
                    | SiteView::Neighbors),
            }) => html!(<SiteHead site={id.get()} view={view.clone()} {sites}/>),
            AppRoute::Device(DeviceRoute::List { .. }) => {
                html!(<HeadCard title={crate::i18n::device_list::TITLE}/>)
            }
            AppRoute::Device(DeviceRoute::Object { id, view, draft }) => html! {
                <DeviceHead key={id.get()} id={id.get()} view={*view} draft={draft.clone()} {sites}/>
            },
            // led on to their new place (`AppRoute::canonical`)
            AppRoute::Site(SiteRoute::Object {
                view: SiteView::Device { .. },
                ..
            })
            | AppRoute::Sites
            | AppRoute::NetworkMap
            | AppRoute::GeoMap
            | AppRoute::Condition
            | AppRoute::Rollout
            | AppRoute::Vpn
            | AppRoute::Residents
            | AppRoute::Resident { .. }
            | AppRoute::NotFound => html!(),
            // their page has the head (`pages::objects`, `pages::location`)
            AppRoute::Location { .. }
            | AppRoute::Connection(_)
            | AppRoute::Vlan(_)
            | AppRoute::VlanGroup { .. }
            | AppRoute::Wlan(_)
            | AppRoute::WlanGroup { .. } => html!(),
        };
        // the network's views as tabs under each of its heads
        let tabs = match &ctx.props().route {
            AppRoute::Network { .. } => html!(<NetworkTabs/>),
            _ => html!(),
        };
        html! {<>
            if let Some(error) = &self.error {
                {error.to_html()}
            }
            {head}
            {tabs}
        </>}
    }
}

/// The label beside a head's title: the state of what the page shows.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadLabel {
    pub text: AttrValue,
    pub color: Color,
}

impl HeadLabel {
    pub fn new(text: impl Into<AttrValue>, color: Color) -> Self {
        Self {
            text: text.into(),
            color,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct HeadCardProps {
    pub title: AttrValue,
    /// beside the title: ▾ to the siblings
    #[prop_or_default]
    pub switch: Html,
    #[prop_or_default]
    pub label: Option<HeadLabel>,
    #[prop_or_default]
    pub actions: Html,
    /// a line below the title: what the page reads, how old it is
    #[prop_or_default]
    pub facts: Html,
    /// below the facts: warnings, a form
    #[prop_or_default]
    pub children: Html,
}

/// A head as a card: the title with its switch, a label, the actions, a line of facts and what
/// follows them. Every head is one.
#[function_component]
pub fn HeadCard(props: &HeadCardProps) -> Html {
    html! {
        <Card class="page-head">
            <CardBody>
                <div class="page-head-top">
                    <div class="page-title">
                        <Title level={Level::H1}>{props.title.clone()}</Title>
                        {props.switch.clone()}
                    </div>
                    if let Some(label) = &props.label {
                        <Label label={label.text.to_string()} color={label.color}/>
                    }
                    <div class="page-actions">{props.actions.clone()}</div>
                </div>
                if props.facts != Html::default() {
                    <div class="page-facts">{props.facts.clone()}</div>
                }
                {props.children.clone()}
            </CardBody>
        </Card>
    }
}
