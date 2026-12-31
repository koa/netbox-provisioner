//! Scope: The frame of every page: the login's settings, the OIDC session, the router and each
//! route's page; not a page itself (`pages`).
//!
//! The frame of every page: the login's settings from the backend, the OIDC session, the router,
//! and each route's page below the masthead.
use crate::{
    auth,
    components::{
        findings::FindingsList,
        frame::login::Login,
        frame::login_expired::LoginExpired,
        frame::masthead::AppMasthead,
        frame::page_head::PageHead,
        label_printer::PrinterStatusBar,
        problems::{ProblemsView, Shown},
        site::{auto_rollout::AutoRollout, site_diff::SiteDiff},
    },
    error::FrontendError,
    graphql::{
        anonymous::settings::{Authentication, Settings},
        request, request_anonymous,
        resident::residents::{RoleKind, WhoAmI},
    },
    i18n,
    pages::{
        bench::BenchPage,
        condition::ConditionPage,
        device_list::DeviceListPage,
        geo_map::GeoMapPage,
        location::LocationPage,
        network_map::AllSitesMap,
        objects::{ObjectPage, Objects},
        residents::ResidentsPage,
        rollout::Rollout,
        site::{Devices, SiteNeighbors, device::show::ShowDevice, map::SiteMap},
        sites::Sites,
        vpn::VpnPage,
    },
    routes::{AppRoute, DeviceRoute, DeviceView, NetworkView, SiteRoute, SiteView, TenantRoute},
};
use brady_web_sdk::BradyProvider;
use cynic::QueryBuilder;
use patternfly_yew::prelude::{BackdropViewer, Bullseye, PageSection, Spinner, Stack, ToastViewer};
use yew::{
    Component, Context, Html, Properties, function_component, html, platform::spawn_local,
    use_effect_with, use_memo,
};
use yew_nested_router::{
    Router,
    prelude::{Switch as RouterSwitch, use_router},
};
use yew_oauth2::{
    openid::{Config, OAuth2},
    prelude::Authenticated,
};

/// Where the provider for the login is, from the backend (`authentication`).
#[derive(Debug, Clone, PartialEq)]
pub struct AuthenticationData {
    client_id: Box<str>,
    issuer_url: Box<str>,
    scopes: Vec<String>,
}

#[derive(Debug)]
pub enum App {
    Pending,
    Loaded(AuthenticationData),
    Failed(FrontendError),
}
#[derive(Debug)]
pub enum AppMessage {
    AuthenticationData(AuthenticationData),
    Error(FrontendError),
}

impl Component for App {
    type Message = AppMessage;
    type Properties = ();
    fn create(_ctx: &Context<Self>) -> Self {
        App::Pending
    }
    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        *self = match msg {
            AppMessage::AuthenticationData(config) => App::Loaded(config),
            AppMessage::Error(e) => App::Failed(e),
        };
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        match self {
            App::Failed(error) => html!(<Bullseye>{error.to_html()}</Bullseye>),
            App::Loaded(config) => html!(<MainOAuth2 config={config.clone()}/>),
            App::Pending => html!(<Bullseye><Spinner/></Bullseye>),
        }
    }
    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            spawn_local(async move {
                scope.send_message(match request_anonymous(Settings::build(())).await {
                    Ok(Settings {
                        authentication:
                            Authentication {
                                client_id,
                                issuer_url,
                                scopes,
                            },
                    }) => AppMessage::AuthenticationData(AuthenticationData {
                        client_id: client_id.into(),
                        issuer_url: issuer_url.into(),
                        scopes,
                    }),
                    Err(error) => AppMessage::Error(error),
                });
            });
        }
    }
}
#[derive(Properties, Clone, PartialEq, Debug)]
pub struct MainOAuth2Props {
    config: AuthenticationData,
}
#[function_component(MainOAuth2)]
pub fn main_oauth2(props: &MainOAuth2Props) -> Html {
    let config = Config::new(
        props.config.client_id.clone(),
        props.config.issuer_url.clone(),
    );
    let scopes = props.config.scopes.clone();
    // once: new options would configure the login anew
    let login_options = use_memo((), |()| auth::login_options());
    html! {
     <OAuth2 {config} {scopes} login_options={(*login_options).clone()}>
        <Authenticated>
            <RoleGate/>
        </Authenticated>
        <Login/>
      </OAuth2>
    }
}

/// Asks the user's role first (`graphql::resident`): an admin gets the admins' pages, a
/// resident its own page only, nobody a hint.
pub struct RoleGate {
    role: Option<Result<RoleKind, FrontendError>>,
}

impl Component for RoleGate {
    type Message = Result<RoleKind, FrontendError>;
    type Properties = ();
    fn create(_ctx: &Context<Self>) -> Self {
        Self { role: None }
    }
    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        self.role = Some(msg);
        true
    }
    fn view(&self, _ctx: &Context<Self>) -> Html {
        match &self.role {
            None => html!(<Bullseye><Spinner/></Bullseye>),
            Some(Ok(RoleKind::Admin)) => html! {
                <Router<AppRoute> default={AppRoute::default()}>
                    <BradyProvider>
                        <MainPage/>
                    </BradyProvider>
                </Router<AppRoute>>
            },
            Some(Ok(RoleKind::Resident)) => html! {
                <ToastViewer>
                    <LoginExpired/>
                    <div class="pf-v6-c-page pf-m-no-sidebar app-page">
                        <div class="pf-v6-c-page__main-container">
                            <main class="pf-v6-c-page__main" id="main-content" tabindex="-1">
                                <PageSection class="pf-m-secondary"><ResidentsPage/></PageSection>
                            </main>
                        </div>
                    </div>
                </ToastViewer>
            },
            Some(Ok(RoleKind::Nobody | RoleKind::Other(_))) => {
                // a gutter: on a phone the text kept to the screen's edge
                html!(<Bullseye><p class="app-notice">{i18n::resident::NOBODY}</p></Bullseye>)
            }
            Some(Err(error)) => html! {
                <>
                    <LoginExpired/>
                    <Bullseye><div class="app-notice">{error.to_html()}</div></Bullseye>
                </>
            },
        }
    }
    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            spawn_local(async move {
                let role = request(scope.clone(), WhoAmI::build(()))
                    .await
                    .map(|data| data.me.role);
                scope.send_message(role);
            });
        }
    }
}

#[function_component(MainPage)]
fn main_page() -> Html {
    html! {
        <BackdropViewer>
            <ToastViewer>
                    <LoginExpired/>
                    <RouterSwitch<AppRoute> render={content}/>
                    <PrinterStatusBar/>
            </ToastViewer>
        </BackdropViewer>
    }
}

/// The page of `route` in PatternFly's page layout below the masthead (`AppMasthead`), without
/// a sidebar; the document scrolls instead of the main container (`.app-page` in `local.css`).
fn content(route: AppRoute) -> Html {
    if let Some(to) = route.canonical() {
        return html!(<LeadOn {to}/>);
    }
    // the objects of U7 carry their head on their page: it shows what they read
    if let Some(page) = ObjectPage::of(&route) {
        return frame(html!(<Objects {page}/>));
    }
    if let AppRoute::Location { id, view } = &route {
        return frame(html!(<LocationPage key={id.get()} id={id.get()} view={*view}/>));
    }
    let head = html!(<PageHead route={route.clone()}/>);
    let content = match route {
        AppRoute::Network { view } => match view {
            // the snapshot's problems at once, below the condition read live
            NetworkView::Problems => html! {
                <Stack gutter=true>
                    <ProblemsView shown={Shown::Table}/>
                    <ConditionPage/>
                </Stack>
            },
            NetworkView::Map => html! {<AllSitesMap/>},
            NetworkView::Geo => html! {<GeoMapPage site={None::<u32>}/>},
            NetworkView::Software => html! {<Rollout/>},
            NetworkView::Vpn => html! {<VpnPage/>},
        },
        AppRoute::Site(SiteRoute::List) => html! {<Sites/>},
        AppRoute::Site(SiteRoute::Object { id, view }) => site_content(view, id.get()),
        AppRoute::Device(DeviceRoute::Object { id, view, draft }) => {
            device_content(id.get(), view, draft)
        }
        // its page has the head: it shows what it reads
        AppRoute::Location { .. } => html!(),
        AppRoute::Device(DeviceRoute::List { q, state, problems }) => {
            html! {<DeviceListPage {q} {state} {problems}/>}
        }
        AppRoute::Bench => html! {<BenchPage site={None::<u32>}/>},
        AppRoute::Tenant(TenantRoute::List) => html! {<ResidentsPage support=true/>},
        AppRoute::Tenant(TenantRoute::Object { id, .. }) => {
            html! {<ResidentsPage support=true picked={Some(id)}/>}
        }
        // led on above (`AppRoute::canonical`)
        AppRoute::Sites
        | AppRoute::NetworkMap
        | AppRoute::GeoMap
        | AppRoute::Condition
        | AppRoute::Rollout
        | AppRoute::Vpn
        | AppRoute::Residents
        | AppRoute::Resident { .. }
        | AppRoute::NotFound => html! {<h1>{i18n::pages::NOT_FOUND}</h1>},
        // on a page of their own above (`ObjectPage`)
        AppRoute::Connection(_)
        | AppRoute::Vlan(_)
        | AppRoute::VlanGroup { .. }
        | AppRoute::Wlan(_)
        | AppRoute::WlanGroup { .. } => html!(),
    };
    frame(html! {<Stack gutter=true>{head}{content}</Stack>})
}

/// A page below the masthead in PatternFly's layout without a sidebar; the document scrolls
/// instead of the main container (`.app-page` in `local.css`).
fn frame(page: Html) -> Html {
    html! {
        <div class="pf-v6-c-page pf-m-no-sidebar app-page">
            <AppMasthead/>
            <div class="pf-v6-c-page__main-container">
                <main class="pf-v6-c-page__main" id="main-content" tabindex="-1">
                    <PageSection class="pf-m-secondary">
                        {page}
                    </PageSection>
                </main>
            </div>
        </div>
    }
}

fn site_content(view: SiteView, site: u32) -> Html {
    match view {
        // keyed: another site or device from a ▾ loads the page anew
        SiteView::Devices => html! {<Devices key={site} {site}/>},
        SiteView::Problems => html! {<ProblemsView key={site} site={site} shown={Shown::Table}/>},
        SiteView::Map => html! {<SiteMap key={site} {site}/>},
        SiteView::Geo => html! {<GeoMapPage key={site} site={Some(site)}/>},
        SiteView::Rollout => html! {
            <Stack gutter=true>
                <AutoRollout key={site} {site}/>
                <SiteDiff key={site} {site}/>
            </Stack>
        },
        SiteView::Bench => html! {<BenchPage key={site} site={Some(site)}/>},
        SiteView::Netbox => html! {<FindingsList key={site} site={Some(site)}/>},
        SiteView::Neighbors => html! {<SiteNeighbors key={site} {site}/>},
        // led on (`AppRoute::canonical`)
        SiteView::Device { .. } => html!(),
    }
}

/// A device's page, keyed by the device only: another tab keeps its readings.
fn device_content(id: u32, view: DeviceView, draft: Option<String>) -> Html {
    html! {<ShowDevice key={id} {id} {view} {draft}/>}
}

#[derive(Debug, Clone, PartialEq, Properties)]
struct LeadOnProps {
    to: AppRoute,
}

/// A path before, replaced by its new place (`AppRoute::canonical`): going back doesn't land
/// here again.
#[function_component]
fn LeadOn(props: &LeadOnProps) -> Html {
    let router = use_router::<AppRoute>();
    use_effect_with(props.to.clone(), move |to| {
        if let Some(router) = router {
            router.replace(to.clone());
        }
    });
    html!(<Bullseye><Spinner/></Bullseye>)
}
