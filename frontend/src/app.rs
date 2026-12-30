//! Scope: The frame of every page: the login's settings, the OIDC session, the router and each
//! route's page; not a page itself (`pages`).
//!
//! The frame of every page: the login's settings from the backend, the OIDC session, the router,
//! and each route's page below the masthead.
use crate::{
    components::{
        frame::login::Login, frame::login_expired::LoginExpired, frame::masthead::AppMasthead,
        frame::page_head::PageHead, label_printer::PrinterStatusBar,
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
        device_redirect::DeviceRedirect,
        geo_map::GeoMapPage,
        network_map::AllSitesMap,
        residents::ResidentsPage,
        rollout::Rollout,
        site::{Devices, device::show::ShowDevice, map::SiteMap},
        sites::Sites,
        vpn::VpnPage,
    },
    routes::{AppRoute, DeviceView, SiteView},
};
use brady_web_sdk::BradyProvider;
use cynic::QueryBuilder;
use patternfly_yew::prelude::{BackdropViewer, Bullseye, PageSection, Spinner, Stack, ToastViewer};
use yew::{Component, Context, Html, Properties, function_component, html, platform::spawn_local};
use yew_nested_router::{Router, prelude::Switch as RouterSwitch};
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
    html! {
     <OAuth2 {config} {scopes}>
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
    let head = html!(<PageHead route={route.clone()}/>);
    let content = match route {
        AppRoute::Sites => html! {<Sites/>},
        AppRoute::NetworkMap => html! {<AllSitesMap/>},
        AppRoute::GeoMap => html! {<GeoMapPage/>},
        AppRoute::Condition => html! {<ConditionPage/>},
        AppRoute::Bench => html! {<BenchPage/>},
        AppRoute::Vpn => html! {<VpnPage/>},
        AppRoute::Rollout => html! {<Rollout/>},
        AppRoute::Residents => html! {<ResidentsPage support=true/>},
        AppRoute::Resident { id } => html! {<ResidentsPage support=true picked={Some(id)}/>},
        AppRoute::Site { id, view } => site_content(view, id),
        AppRoute::Device { id } => html! {<DeviceRedirect key={id} {id}/>},
        AppRoute::NotFound => html! {<h1>{i18n::pages::NOT_FOUND}</h1>},
    };
    html! {
        <div class="pf-v6-c-page pf-m-no-sidebar app-page">
            <AppMasthead/>
            <div class="pf-v6-c-page__main-container">
                <main class="pf-v6-c-page__main" id="main-content" tabindex="-1">
                    <PageSection class="pf-m-secondary">
                        <Stack gutter=true>{head}{content}</Stack>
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
        SiteView::Map => html! {<SiteMap key={site} {site}/>},
        SiteView::Device { id, view } => device_content(site, id, view),
    }
}

/// A device's page, keyed by the device only: another tab keeps its readings.
fn device_content(site: u32, id: u32, view: DeviceView) -> Html {
    html! {<ShowDevice key={id} {site} {id} {view}/>}
}
