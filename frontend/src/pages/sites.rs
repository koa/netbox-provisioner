//! Scope: The page of the sites; nothing else.
use crate::{
    components::{
        findings::{self, FindingsList},
        saved_jobs::SavedJobs,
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
use patternfly_yew::prelude::{Card, CardBody, CardHeader, CardTitle, Spinner};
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
                <table class="pf-v6-c-table pf-m-grid-md pf-m-compact" role="grid">
                    <thead class="pf-v6-c-table__thead">
                        <tr class="pf-v6-c-table__tr" role="row">
                            <th class="pf-v6-c-table__th" role="columnheader" scope="col">{t::SITE}</th>
                            <th class="pf-v6-c-table__th" role="columnheader" scope="col">{t::DEVICES}</th>
                            <th class="pf-v6-c-table__th" role="columnheader" scope="col">{t::FINDINGS}</th>
                        </tr>
                    </thead>
                    <tbody class="pf-v6-c-table__tbody" role="rowgroup">
                        { for sites.iter().map(|site| {
                            let to = AppRoute::Site {
                                id: site.id as u32,
                                view: SiteView::Devices,
                            };
                            let findings = findings::count(site.findings.iter().map(|f| f.severity))
                                .unwrap_or_default();
                            html! {
                                <tr class="pf-v6-c-table__tr" role="row" key={site.id}>
                                    <td class="pf-v6-c-table__td" role="cell" data-label={t::SITE}>
                                        <Link<AppRoute> {to}>{site.name.clone()}</Link<AppRoute>>
                                    </td>
                                    <td class="pf-v6-c-table__td" role="cell" data-label={t::DEVICES}>
                                        {site.devices.len()}
                                    </td>
                                    <td class="pf-v6-c-table__td" role="cell" data-label={t::FINDINGS}>
                                        {findings}
                                    </td>
                                </tr>
                            }
                        }) }
                    </tbody>
                </table>
            },
        };
        html! {
            <div class="card-stack">
                <SavedJobs/>
                <FindingsList site={None::<u32>}/>
                <Card class="site-list">
                    <CardHeader><CardTitle>{t::SITES_TITLE}</CardTitle></CardHeader>
                    <CardBody>{content}</CardBody>
                </Card>
            </div>
        }
    }
}
