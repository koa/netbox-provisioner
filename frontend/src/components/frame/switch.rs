//! Scope: The switches beside a page's name to its siblings (another site, another device of the
//! site) and the head of a site's pages; not the masthead (`masthead`).
//!
//! What the breadcrumb did before the masthead: a site's head names the site, with ▾ to the
//! other sites and a link between its devices and its map; a device's ▾ leads to the other
//! devices of its site, to the site and to its map. Both read the sites once (`ListSites`).
use crate::{
    components::widgets::popup::{MenuGroup, MenuLinkItem, PopupMenu},
    error::FrontendError,
    graphql::{
        authenticated::list_devices::{ListSites, Site},
        request,
        resident::residents::{Resident, Residents},
    },
    i18n::{menu as t, network_map as map, resident},
    routes::{AppRoute, SiteView},
};
use cynic::{QueryBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, Color, Icon, Label, Level, MenuToggleVariant, Title,
};
use yew::{Component, Context, Html, Properties, html, platform::spawn_local};
use yew_nested_router::{components::Link, prelude::RouterContext};

/// The sites as `ListSites` gives them, asked once on creating `C`.
fn ask_sites<C: Component>(ctx: &Context<C>)
where
    C::Message: From<Result<Vec<Site>, FrontendError>>,
{
    let scope = ctx.link().clone();
    spawn_local(async move {
        let sites = request(scope.clone(), ListSites::build(()))
            .await
            .map(|data| data.topology.all_sites);
        scope.send_message(sites);
    });
}

pub struct SitesLoaded(Result<Vec<Site>, FrontendError>);

impl From<Result<Vec<Site>, FrontendError>> for SitesLoaded {
    fn from(sites: Result<Vec<Site>, FrontendError>) -> Self {
        Self(sites)
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct SiteHeadProps {
    pub site: u32,
    /// the page is the site's map, not its devices
    #[prop_or_default]
    pub map: bool,
}

/// The head of a site's pages: its name with ▾ to the other sites, and the link to its map (or
/// back to its devices).
pub struct SiteHead {
    sites: Option<Result<Vec<Site>, FrontendError>>,
}

impl Component for SiteHead {
    type Message = SitesLoaded;
    type Properties = SiteHeadProps;

    fn create(ctx: &Context<Self>) -> Self {
        ask_sites(ctx);
        Self { sites: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, SitesLoaded(sites): Self::Message) -> bool {
        self.sites = Some(sites);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let sites = match &self.sites {
            Some(Ok(sites)) => sites.as_slice(),
            Some(Err(error)) => return error.to_html(),
            None => &[],
        };
        let name = sites
            .iter()
            .find(|site| site.id as u32 == props.site)
            .map_or(if self.sites.is_some() { t::UNKNOWN } else { "" }, |site| {
                site.name.as_str()
            });
        let (title, other, other_label) = if props.map {
            (t::site_map(name), SiteView::Devices, t::SITE_DEVICES)
        } else {
            (name.to_string(), SiteView::Map, t::SITE_MAP)
        };
        let entries = sites.iter().map(|site| {
            html! {
                <MenuLinkItem key={site.id} to={AppRoute::Site { id: site.id as u32, view: SiteView::Devices }}
                    selected={site.id as u32 == props.site}>
                    {site.name.clone()}
                </MenuLinkItem>
            }
        });
        let to = AppRoute::Site {
            id: props.site,
            view: other,
        };
        html! {
            <Card class="page-head">
                <CardBody>
                    <div class="page-head-top">
                        <div class="page-title">
                            <Title level={Level::H1}>{title}</Title>
                            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::AngleDown)}
                                aria_label={t::OTHER_SITE}>
                                <MenuGroup>{for entries}</MenuGroup>
                            </PopupMenu>
                        </div>
                        <div class="page-actions">
                            <RouteButton {to} label={other_label}/>
                        </div>
                    </div>
                    if props.map {
                        <div class="page-facts"><span>{map::INTRO}</span></div>
                    }
                </CardBody>
            </Card>
        }
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
struct RouteButtonProps {
    to: AppRoute,
    label: &'static str,
}

/// A link button to `to` within the UI.
struct RouteButton {
    router: Option<RouterContext<AppRoute>>,
}

impl Component for RouteButton {
    type Message = ();
    type Properties = RouteButtonProps;

    fn create(ctx: &Context<Self>) -> Self {
        let router = ctx
            .link()
            .context::<RouterContext<AppRoute>>(Default::default())
            .map(|(router, _)| router);
        Self { router }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let onclick = self
            .router
            .clone()
            .map(|router| {
                let to = props.to.clone();
                yew::Callback::from(move |_| router.push(to.clone()))
            })
            .unwrap_or_default();
        html! {
            <Button variant={ButtonVariant::Secondary} label={props.label} {onclick}/>
        }
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceSwitchProps {
    pub device: u32,
}

/// ▾ beside a device's name: the other devices of its site, the site and its map.
pub struct DeviceSwitch {
    sites: Option<Result<Vec<Site>, FrontendError>>,
}

impl Component for DeviceSwitch {
    type Message = SitesLoaded;
    type Properties = DeviceSwitchProps;

    fn create(ctx: &Context<Self>) -> Self {
        ask_sites(ctx);
        Self { sites: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, SitesLoaded(sites): Self::Message) -> bool {
        self.sites = Some(sites);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let device = ctx.props().device;
        let site = self
            .sites
            .as_ref()
            .and_then(|sites| sites.as_ref().ok())
            .and_then(|sites| {
                sites
                    .iter()
                    .find(|site| site.devices.iter().any(|d| d.id as u32 == device))
            });
        let Some(site) = site else {
            return html!();
        };
        let site_id = site.id as u32;
        let devices = site.devices.iter().map(|entry| {
            html! {
                <MenuLinkItem key={entry.id} to={AppRoute::device(site_id, entry.id as u32)}
                    selected={entry.id as u32 == device}>
                    {entry.name.clone()}
                </MenuLinkItem>
            }
        });
        html! {
            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::AngleDown)}
                aria_label={t::other_device(&site.name)}>
                <MenuGroup title={site.name.clone()}>{for devices}</MenuGroup>
                <MenuGroup divider=true>
                    <MenuLinkItem to={AppRoute::Site { id: site_id, view: SiteView::Devices }}>
                        {t::SITE_DEVICES}
                    </MenuLinkItem>
                    <MenuLinkItem to={AppRoute::Site { id: site_id, view: SiteView::Map }}>
                        {t::SITE_MAP}
                    </MenuLinkItem>
                </MenuGroup>
            </PopupMenu>
        }
    }
}

/// The site of a device, as a link to it (the head's facts).
pub struct DeviceSite {
    sites: Option<Result<Vec<Site>, FrontendError>>,
}

impl Component for DeviceSite {
    type Message = SitesLoaded;
    type Properties = DeviceSwitchProps;

    fn create(ctx: &Context<Self>) -> Self {
        ask_sites(ctx);
        Self { sites: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, SitesLoaded(sites): Self::Message) -> bool {
        self.sites = Some(sites);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let device = ctx.props().device;
        let site = self
            .sites
            .as_ref()
            .and_then(|sites| sites.as_ref().ok())
            .and_then(|sites| {
                sites
                    .iter()
                    .find(|site| site.devices.iter().any(|d| d.id as u32 == device))
            });
        let Some(site) = site else {
            return html!();
        };
        let to = AppRoute::Site {
            id: site.id as u32,
            view: SiteView::Devices,
        };
        html!(<Link<AppRoute> {to}>{site.name.clone()}</Link<AppRoute>>)
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ResidentHeadProps {
    /// the resident shown (`/resident/<owner>`)
    #[prop_or_default]
    pub id: Option<u32>,
}

/// The head of the residents' support view: the resident's name with ▾ to the others, and that
/// it is the support view.
pub struct ResidentHead {
    residents: Option<Result<Vec<Resident>, FrontendError>>,
}

impl Component for ResidentHead {
    type Message = Result<Vec<Resident>, FrontendError>;
    type Properties = ResidentHeadProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        spawn_local(async move {
            let residents = request(scope.clone(), Residents::build(()))
                .await
                .map(|data| data.residents);
            scope.send_message(residents);
        });
        Self { residents: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, residents: Self::Message) -> bool {
        self.residents = Some(residents);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let id = ctx.props().id;
        let residents = match &self.residents {
            Some(Ok(residents)) => residents.as_slice(),
            Some(Err(error)) => return error.to_html(),
            None => &[],
        };
        let title = residents
            .iter()
            .find(|resident| Some(resident.id as u32) == id)
            .map_or(t::RESIDENTS.to_string(), |resident| resident.name.clone());
        let entries = residents.iter().map(|resident| {
            html! {
                <MenuLinkItem key={resident.id} to={AppRoute::Resident { id: resident.id as u32 }}>
                    {resident.name.clone()}
                </MenuLinkItem>
            }
        });
        html! {
            <Card class="page-head">
                <CardBody>
                    <div class="page-head-top">
                        <div class="page-title">
                            <Title level={Level::H1}>{title}</Title>
                            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::AngleDown)}
                                aria_label={resident::PICK_RESIDENT}>
                                <MenuGroup>{for entries}</MenuGroup>
                            </PopupMenu>
                        </div>
                        <Label label={resident::SUPPORT_LABEL} color={Color::Orange}/>
                    </div>
                    <div class="page-facts"><span>{resident::SUPPORT_HINT}</span></div>
                </CardBody>
            </Card>
        }
    }
}
