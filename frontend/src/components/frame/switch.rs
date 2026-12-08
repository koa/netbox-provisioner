//! Scope: The switches beside a page's name to its siblings (another site, another device of the
//! site, another resident) and the heads of a site's and a resident's pages; not the masthead
//! (`masthead`) nor which head a route has (`page_head`).
//!
//! What the breadcrumb did before the masthead: a site's head names the site, with ▾ to the
//! other sites and a link between its devices and its map; a device's ▾ leads to the other
//! devices of its site, to the site and to its map. The sites come from `PageHead`, which
//! watches them once for every head (`Sites`).
use crate::{
    components::{
        frame::page_head::{HeadCard, HeadLabel},
        network_map::tools::MapTools,
        site::figures::SiteFigures,
        widgets::popup::{MenuGroup, MenuLinkItem, PopupMenu},
    },
    error::FrontendError,
    graphql::{
        authenticated::list_devices::Site,
        request,
        resident::residents::{Resident, Residents},
    },
    i18n::{menu as t, network_map as map, resident},
    routes::{AppRoute, SiteView},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Button, ButtonVariant, Color, Icon, MenuToggleVariant};
use std::rc::Rc;
use yew::{
    Callback, Component, Context, Html, Properties, function_component, html,
    platform::spawn_local, use_context,
};
use yew_nested_router::{components::Link, prelude::RouterContext};

/// The sites with their devices, as `PageHead` watches them; empty while read.
pub type Sites = Rc<[Site]>;

/// The site with the device `device`.
fn site_of(sites: &[Site], device: u32) -> Option<&Site> {
    sites
        .iter()
        .find(|site| site.devices.iter().any(|d| d.id as u32 == device))
}

/// ▾ beside a page's name: `entries` under the `aria_label` the toggle has.
fn switch(aria_label: String, entries: Html) -> Html {
    html! {
        <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::AngleDown)} {aria_label}>
            {entries}
        </PopupMenu>
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct SiteHeadProps {
    pub site: u32,
    /// the page is the site's map, not its devices
    #[prop_or_default]
    pub map: bool,
    pub sites: Sites,
}

/// The head of a site's pages: its name with ▾ to the other sites, and the link to its map (or
/// back to its devices).
#[function_component]
pub fn SiteHead(props: &SiteHeadProps) -> Html {
    let site = props.sites.iter().find(|site| site.id as u32 == props.site);
    let name = site.map_or("", |site| site.name.as_str());
    let (title, other, other_label) = if props.map {
        (t::site_map(name), SiteView::Devices, t::SITE_DEVICES)
    } else {
        (name.to_string(), SiteView::Map, t::SITE_MAP)
    };
    let entries = props.sites.iter().map(|site| {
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
    let facts = match props.map {
        true => html!(<span>{map::INTRO}</span>),
        false => html!(),
    };
    // the site's figures above its devices; keyed: another site from ▾ reads anew
    let figures = site
        .filter(|_| !props.map)
        .map(|site| html!(<SiteFigures key={site.id} site={site.clone()}/>));
    html! {
        <HeadCard {title}
            switch={switch(t::OTHER_SITE.into(), html!(<MenuGroup>{for entries}</MenuGroup>))}
            actions={html! {<>
                <RouteButton {to} label={other_label}/>
                if props.map {
                    <MapTools/>
                }
            </>}}
            {facts}>
            {figures}
        </HeadCard>
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
struct RouteButtonProps {
    to: AppRoute,
    label: &'static str,
}

/// A link button to `to` within the UI.
#[function_component]
fn RouteButton(props: &RouteButtonProps) -> Html {
    let router = use_context::<RouterContext<AppRoute>>();
    let onclick = router
        .map(|router| {
            let to = props.to.clone();
            Callback::from(move |_| router.push(to.clone()))
        })
        .unwrap_or_default();
    html! {
        <Button variant={ButtonVariant::Secondary} label={props.label} {onclick}/>
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceSwitchProps {
    pub device: u32,
    pub sites: Sites,
}

/// ▾ beside a device's name: the other devices of its site, the site and its map.
#[function_component]
pub fn DeviceSwitch(props: &DeviceSwitchProps) -> Html {
    let device = props.device;
    let Some(site) = site_of(&props.sites, device) else {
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
    let entries = html! {<>
        <MenuGroup title={site.name.clone()}>{for devices}</MenuGroup>
        <MenuGroup divider=true>
            <MenuLinkItem to={AppRoute::Site { id: site_id, view: SiteView::Devices }}>
                {t::SITE_DEVICES}
            </MenuLinkItem>
            <MenuLinkItem to={AppRoute::Site { id: site_id, view: SiteView::Map }}>
                {t::SITE_MAP}
            </MenuLinkItem>
        </MenuGroup>
    </>};
    switch(t::other_device(&site.name), entries)
}

/// The site of a device, as a link to it (the head's facts).
#[function_component]
pub fn DeviceSite(props: &DeviceSwitchProps) -> Html {
    let Some(site) = site_of(&props.sites, props.device) else {
        return html!();
    };
    let to = AppRoute::Site {
        id: site.id as u32,
        view: SiteView::Devices,
    };
    html!(<Link<AppRoute> {to}>{site.name.clone()}</Link<AppRoute>>)
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ResidentHeadProps {
    /// the resident shown (`/resident/<owner>`)
    #[prop_or_default]
    pub id: Option<u32>,
}

/// The head of the residents' support view: the resident's name with ▾ to the others, and that
/// it is the support view. It reads the residents itself, as the page below does.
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
            <HeadCard {title}
                switch={switch(resident::PICK_RESIDENT.into(), html!(<MenuGroup>{for entries}</MenuGroup>))}
                label={HeadLabel::new(resident::SUPPORT_LABEL, Color::Orange)}
                facts={html!(<span>{resident::SUPPORT_HINT}</span>)}/>
        }
    }
}
