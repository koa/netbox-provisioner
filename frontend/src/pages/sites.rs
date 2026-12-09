//! Scope: The page of the sites; nothing else.
use crate::{
    components::{
        findings::{self, FindingsList},
        saved_jobs::SavedJobs,
        widgets::table::plain_head,
    },
    error::FrontendError,
    graphql::{
        authenticated::list_devices::{ListSites, Site},
        live::{Subscription, watch_data},
    },
    i18n::site_devices as t,
    routes::{AppRoute, SiteView},
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, CardHeader, CardTitle, ComposableTable, Spinner, Stack, TableBody, TableData,
    TableGridMode, TableMode, TableRow,
};
use yew::{Component, Context, Html, html};
use yew_nested_router::components::Link;

/// The sites with devices the provisioner manages, the first step to a device.
pub struct Sites {
    sites: Option<Result<Vec<Site>, FrontendError>>,
    /// shown again when NetBox changed
    _subscription: Subscription,
}

pub enum SitesMsg {
    Sites(Result<Vec<Site>, FrontendError>),
}

impl Component for Sites {
    type Message = SitesMsg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let subscription = watch_data(ctx.link(), ListSites::build(()), move |data| {
            scope.send_message(SitesMsg::Sites(data.map(|data| data.topology.all_sites)));
        });
        Self {
            sites: None,
            _subscription: subscription,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SitesMsg::Sites(sites) => self.sites = Some(sites),
        }
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let content = match &self.sites {
            None => html!(<Spinner/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(sites)) => html! {
                <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                    {plain_head(&[t::SITE, t::DEVICES, t::FINDINGS])}
                    <TableBody>
                        { for sites.iter().map(|site| {
                            let to = AppRoute::Site {
                                id: site.id as u32,
                                view: SiteView::Devices,
                            };
                            let findings = findings::count(site.findings.iter().map(|f| f.severity))
                                .unwrap_or_default();
                            html! {
                                <TableRow key={site.id}>
                                    <TableData data_label={t::SITE}>
                                        <Link<AppRoute> {to}>{site.name.clone()}</Link<AppRoute>>
                                    </TableData>
                                    <TableData data_label={t::DEVICES}>{site.devices.len()}</TableData>
                                    <TableData data_label={t::FINDINGS}>{findings}</TableData>
                                </TableRow>
                            }
                        }) }
                    </TableBody>
                </ComposableTable>
            },
        };
        html! {
            <Stack gutter=true>
                <SavedJobs/>
                <FindingsList site={None::<u32>}/>
                <Card class="site-list">
                    <CardHeader><CardTitle>{t::SITES_TITLE}</CardTitle></CardHeader>
                    <CardBody>{content}</CardBody>
                </Card>
            </Stack>
        }
    }
}
