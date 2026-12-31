//! Scope: The page „Werkbank“ (`/bench`): the ports of the bench, each with its card
//! (`components::bench`); nothing else.
//!
//! The ports are those NetBox tags `bench` (`TopologyHolder.bench`), the devices to choose the
//! RouterOS ones (`benchTargets`). What hangs at each port is read every 10 s
//! (`BenchPort.seen`, the bench's `/ip/neighbor`): a device plugged in shows up within a minute.
use crate::{
    components::bench::BenchPortCard,
    error::FrontendError,
    graphql::{
        authenticated::bench::{BenchPort, BenchQuery, BenchSeenQuery, BenchTarget, Seen},
        request,
    },
    i18n::bench as t,
};
use cynic::QueryBuilder;
use gloo::timers::callback::Interval;
use patternfly_yew::prelude::{Alert, AlertType, Spinner, SpinnerSize, Stack};
use std::{collections::HashMap, rc::Rc};
use yew::{Component, Context, Html, html, platform::spawn_local};

/// How often what hangs at the ports is read.
const SEEN_EVERY: u32 = 10_000;

pub struct BenchPage {
    ports: Option<Vec<BenchPort>>,
    targets: Rc<Vec<BenchTarget>>,
    allow_apply: bool,
    /// what the bench sees, by port (interface id)
    seen: HashMap<i32, Vec<Seen>>,
    error: Option<FrontendError>,
    _every: Interval,
}

#[derive(Debug, Clone, PartialEq, yew::Properties)]
pub struct BenchPageProps {
    /// the site whose bench is shown (the bench device's site); none for every bench
    pub site: Option<u32>,
}

pub enum BenchPageMsg {
    Read,
    Loaded(Result<BenchQuery, FrontendError>),
    ReadSeen,
    Seen(Result<HashMap<i32, Vec<Seen>>, FrontendError>),
}

impl Component for BenchPage {
    type Message = BenchPageMsg;
    type Properties = BenchPageProps;

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(BenchPageMsg::Read);
        ctx.link().send_message(BenchPageMsg::ReadSeen);
        let link = ctx.link().clone();
        Self {
            ports: None,
            targets: Rc::default(),
            allow_apply: false,
            seen: HashMap::new(),
            error: None,
            _every: Interval::new(SEEN_EVERY, move || {
                link.send_message(BenchPageMsg::ReadSeen)
            }),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let scope = ctx.link().clone();
        match msg {
            BenchPageMsg::Read => spawn_local(async move {
                let loaded = request(scope.clone(), BenchQuery::build(())).await;
                scope.send_message(BenchPageMsg::Loaded(loaded));
            }),
            BenchPageMsg::Loaded(loaded) => match loaded {
                Ok(data) => {
                    self.allow_apply = data.allow_apply;
                    self.targets = Rc::new(data.topology.bench_targets);
                    self.ports = Some(data.topology.bench);
                }
                Err(error) => self.error = Some(error),
            },
            BenchPageMsg::ReadSeen => {
                spawn_local(async move {
                    let seen =
                        request(scope.clone(), BenchSeenQuery::build(()))
                            .await
                            .map(|data| {
                                data.topology
                                    .bench
                                    .into_iter()
                                    .map(|port| (port.interface.id, port.seen))
                                    .collect()
                            });
                    scope.send_message(BenchPageMsg::Seen(seen));
                });
                return false;
            }
            BenchPageMsg::Seen(seen) => match seen {
                Ok(seen) => self.seen = seen,
                // shown as „wird gelesen“ until the next read goes
                Err(_) => return false,
            },
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let error = self.error.as_ref().map(FrontendError::to_html);
        let Some(ports) = &self.ports else {
            return html! {<>{error}<Spinner size={SpinnerSize::Lg}/></>};
        };
        let site = ctx.props().site;
        let ports = ports
            .iter()
            .filter(|port| site.is_none_or(|site| port.bench.site == Some(site as i32)))
            .collect::<Vec<_>>();
        html! {
            <Stack gutter=true>
                {error}
                if ports.is_empty() {
                    <Alert inline=true r#type={AlertType::Info} title={t::NO_PORTS}/>
                }
                { for ports.iter().map(|port| html! {
                    <BenchPortCard
                        key={port.interface.id}
                        port={(*port).clone()}
                        seen={self.seen.get(&port.interface.id).cloned()}
                        targets={self.targets.clone()}
                        allow_apply={self.allow_apply}
                        on_changed={ctx.link().callback(|()| BenchPageMsg::Read)}
                    />
                })}
            </Stack>
        }
    }
}
