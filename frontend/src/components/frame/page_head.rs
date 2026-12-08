//! Scope: The head of every page, from its route alone: which head a route has, and the plain
//! one of an area's page; not the heads that read their subject (`switch::SiteHead`,
//! `device::head`, `condition_head`).
//!
//! `app` renders `PageHead` above every page with the route and nothing else; each head reads
//! what it shows on its own. Its title, its switches to siblings and its tabs follow from the
//! route (`routes`).
use crate::{
    components::{
        device::head::DeviceHead,
        frame::{
            condition_head::ConditionHead,
            switch::{ResidentHead, SiteHead},
        },
    },
    i18n::{menu as t, network_map as map, rollout},
    routes::{AppRoute, SiteView},
};
use patternfly_yew::prelude::{Card, CardBody, Color, Label, Level, Title};
use yew::{AttrValue, Html, Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct PageHeadProps {
    pub route: AppRoute,
}

/// The head of the page of `route`.
#[function_component]
pub fn PageHead(props: &PageHeadProps) -> Html {
    match &props.route {
        AppRoute::Sites => html!(<HeadCard title={t::SITES}/>),
        AppRoute::NetworkMap => html! {
            <HeadCard title={t::ALL_SITES_MAP} facts={html!(<span>{map::INTRO_ALL}</span>)}/>
        },
        AppRoute::Condition => html!(<ConditionHead/>),
        AppRoute::Rollout => html! {
            <HeadCard title={t::ROLLOUT} facts={html!(<span>{rollout::INTRO}</span>)}/>
        },
        AppRoute::Residents => html!(<ResidentHead/>),
        AppRoute::Resident { id } => html!(<ResidentHead id={Some(*id)}/>),
        AppRoute::Site {
            id,
            view: SiteView::Devices,
        } => html!(<SiteHead site={*id}/>),
        AppRoute::Site {
            id,
            view: SiteView::Map,
        } => html!(<SiteHead site={*id} map=true/>),
        AppRoute::Site {
            id: site,
            view: SiteView::Device { id, .. },
        } => html!(<DeviceHead key={*id} site={*site} id={*id}/>),
        AppRoute::NotFound => html!(),
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct HeadCardProps {
    pub title: AttrValue,
    /// the state of what the page shows, as a label
    #[prop_or_default]
    pub label: Option<(AttrValue, Color)>,
    #[prop_or_default]
    pub actions: Html,
    /// a line below the title: what the page reads, how old it is
    #[prop_or_default]
    pub facts: Html,
}

/// A head as a card: the title, a label, the actions and a line of facts.
#[function_component]
pub fn HeadCard(props: &HeadCardProps) -> Html {
    html! {
        <Card class="page-head">
            <CardBody>
                <div class="page-head-top">
                    <div class="page-title">
                        <Title level={Level::H1}>{props.title.clone()}</Title>
                    </div>
                    if let Some((label, color)) = &props.label {
                        <Label label={label.to_string()} color={*color}/>
                    }
                    <div class="page-actions">{props.actions.clone()}</div>
                </div>
                if props.facts != Html::default() {
                    <div class="page-facts">{props.facts.clone()}</div>
                }
            </CardBody>
        </Card>
    }
}
