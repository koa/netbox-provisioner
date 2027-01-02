//! Scope: The page of a NetBox location (`/location/<id>/<view>`): its head and views; not the
//! tree of its devices (`pages::site::Devices`) nor its problems (`components::problems`).
//!
//! docs/concepts/ui.md („Standort“): a room, a flat, a floor; its devices and its problems are
//! those at it and at the locations in it.
use crate::{
    components::{
        findings::{device_ref, external_link},
        frame::page_head::HeadCard,
        problems::{ProblemsView, Shown},
    },
    error::FrontendError,
    graphql::{
        authenticated::locations::{LocationObject, Locations},
        request,
    },
    i18n::location as t,
    pages::site::Devices,
    routes::{AppRoute, LocationView, SiteView},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Alert, AlertType, Card, CardBody, CardHeader, CardTitle, List, ListItem, ListType, Spinner,
    SpinnerSize, Stack, TabRouterItem, TabsRouter,
};
use yew::{Component, Context, Html, Properties, html, html_nested, platform::spawn_local};
use yew_nested_router::components::Link;

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct LocationPageProps {
    pub id: u32,
    pub view: LocationView,
}

pub struct LocationPage {
    data: Option<Result<(String, Option<LocationObject>), FrontendError>>,
}

pub enum LocationMsg {
    Data(Result<(String, Option<LocationObject>), FrontendError>),
}

impl Component for LocationPage {
    type Message = LocationMsg;
    type Properties = LocationPageProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let id = ctx.props().id as i32;
        spawn_local(async move {
            let data = request(scope.clone(), Locations::build(()))
                .await
                .map(|data| {
                    let location = data.topology.locations.into_iter().find(|l| l.id == id);
                    (data.topology.netbox_url, location)
                });
            scope.send_message(LocationMsg::Data(data));
        });
        Self { data: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            LocationMsg::Data(data) => self.data = Some(data),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let (netbox, location) = match &self.data {
            None => return html!(<Spinner size={SpinnerSize::Lg} aria_label={t::LOADING}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok((_, None))) => {
                return html!(<Alert inline=true r#type={AlertType::Warning} title={t::NOT_FOUND}/>);
            }
            Some(Ok((netbox, Some(location)))) => (netbox, location),
        };
        let id = ctx.props().id;
        let title = location.path.last().cloned().unwrap_or_default();
        let site = location.site.as_ref().map(|site| {
            html! {
                <span>{t::SITE}{" "}
                    <Link<AppRoute> to={AppRoute::site(site.id as u32, SiteView::Devices)}>
                        {site.name.clone()}
                    </Link<AppRoute>>
                </span>
            }
        });
        let facts = html! {<>
            <span class="pf-v6-u-text-color-subtle">{t::KIND}</span>
            {site}
            if location.path.len() > 1 {
                <span>{t::PATH}{" "}{location.path.join(" › ")}</span>
            }
            if !location.residents.is_empty() {
                <span>{t::RESIDENTS}{" "}
                    { for location.residents.iter().enumerate().map(|(n, resident)| html! {<>
                        if n > 0 { {", "} }
                        <Link<AppRoute> to={AppRoute::tenant(resident.id as u32)}>
                            {resident.name.clone()}
                        </Link<AppRoute>>
                    </>}) }
                </span>
            }
        </>};
        let actions = external_link(
            format!("{netbox}dcim/locations/{id}/"),
            html!({ t::IN_NETBOX }),
        );
        let tabs = [
            (LocationView::Devices, html!({ t::TAB_DEVICES })),
            (
                LocationView::Problems,
                html!(<ProblemsView key={id} location={id} shown={Shown::Tab}/>),
            ),
        ]
        .into_iter()
        .map(|(view, title)| {
            html_nested!(<TabRouterItem<AppRoute> to={AppRoute::location(id, view)} {title}/>)
        });
        // the devices without RouterOS beside the tree of the RouterOS ones
        let others = (!location.other_devices.is_empty()).then(|| {
            html! {
                <Card>
                    <CardHeader><CardTitle>{t::OTHER_DEVICES}</CardTitle></CardHeader>
                    <CardBody>
                        <p class="pf-v6-u-text-color-subtle">{t::OTHER_DEVICES_INTRO}</p>
                        <List r#type={ListType::Plain}>
                            { for location.other_devices.iter().map(|device| html_nested! {
                                <ListItem>{device_ref(device)}</ListItem>
                            }) }
                        </List>
                    </CardBody>
                </Card>
            }
        });
        let body = match (ctx.props().view, &location.site) {
            (LocationView::Devices, Some(site)) => html! {<>
                <Devices key={id} site={site.id as u32} under={Some(location.path.clone().into_boxed_slice())}/>
                {others}
            </>},
            (LocationView::Devices, None) => html!(),
            (LocationView::Problems, _) => {
                html!(<ProblemsView key={id} location={id} shown={Shown::Table}/>)
            }
        };
        html! {
            <Stack gutter=true>
                <HeadCard {title} {actions} {facts}/>
                <div class="page-tabs"><TabsRouter<AppRoute>>{ for tabs }</TabsRouter<AppRoute>></div>
                {body}
            </Stack>
        }
    }
}
