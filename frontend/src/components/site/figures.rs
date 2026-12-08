//! Scope: The figures in the head of a site's page: its devices, how many OSPF reaches, how many
//! differ from NetBox, its errors and warnings; not the cards below (`components::site`).
//!
//! Read on their own (`SiteFigures`, live), from what the provisioner has without asking a
//! device: the OSPF database as the map reads it, the diffs stored. The devices and findings
//! come with the sites `PageHead` watches.
use crate::{
    graphql::{
        authenticated::{
            list_devices::Site,
            network_map::NodeState,
            site_figures::{SiteFigures as Query, SiteFiguresVariables},
            types::Severity,
        },
        live::{Subscription, watch_data},
    },
    i18n::site_devices as t,
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{DescriptionGroup, DescriptionList};
use yew::{Component, Context, Html, Properties, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct SiteFiguresProps {
    /// the site, as `PageHead` watches it
    pub site: Site,
}

/// How many of the site's devices OSPF reaches, and how many differ of those read.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Counted {
    reached: usize,
    on_map: usize,
    differ: usize,
    read: usize,
}

pub struct SiteFigures {
    /// `None` until the first answer
    counted: Option<Counted>,
    _subscription: Subscription,
}

impl Component for SiteFigures {
    type Message = Option<Counted>;
    type Properties = SiteFiguresProps;

    fn create(ctx: &Context<Self>) -> Self {
        let site = ctx.props().site.id;
        let scope = ctx.link().clone();
        let query = Query::build(SiteFiguresVariables { site });
        let subscription = watch_data(ctx.link(), query, move |data| {
            scope.send_message(data.ok().map(count));
        });
        Self {
            counted: None,
            _subscription: subscription,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, counted: Self::Message) -> bool {
        let changed = self.counted != counted;
        self.counted = counted;
        changed
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let site = &ctx.props().site;
        let findings = site
            .findings
            .iter()
            .filter(|finding| matches!(finding.severity, Severity::Error | Severity::Warning))
            .count();
        let counted =
            |text: fn(&Counted) -> String| self.counted.as_ref().map(text).unwrap_or_default();
        html! {
            <DescriptionList compact=true auto_fit=true>
                <DescriptionGroup term={t::DEVICES}>{site.devices.len()}</DescriptionGroup>
                <DescriptionGroup term={t::FIGURE_REACHED}>
                    {counted(|c| t::reached_of(c.reached, c.on_map))}
                </DescriptionGroup>
                <DescriptionGroup term={t::FIGURE_DIFFERS}>
                    {counted(|c| t::differ_of(c.differ, c.read))}
                </DescriptionGroup>
                <DescriptionGroup term={t::FIGURE_FINDINGS}>{findings}</DescriptionGroup>
            </DescriptionList>
        }
    }
}

/// The counts of an answer: a stored diff with a script differs, one that failed isn't read.
fn count(data: Query) -> Counted {
    let nodes = &data.topology.network_state.nodes;
    let diffs = data
        .topology
        .site_by_id
        .map(|site| site.devices)
        .unwrap_or_default()
        .into_iter()
        .filter(|device| device.known_diff.error.is_none())
        .filter_map(|device| device.known_diff.diff)
        .collect::<Vec<_>>();
    Counted {
        reached: nodes
            .iter()
            .filter(|n| n.state == NodeState::Reached)
            .count(),
        on_map: nodes.len(),
        differ: diffs.iter().filter(|d| !d.script.trim().is_empty()).count(),
        read: diffs.len(),
    }
}
