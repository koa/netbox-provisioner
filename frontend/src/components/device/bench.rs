//! Scope: The card „Werkbank“ on the device page: where the device hangs on the bench, putting
//! it there and taking it off (`device::bench`); not the setup, Netinstall or apply over it.
use crate::{
    components::widgets::{facts::Facts, popup::Select},
    error::FrontendError,
    graphql::{
        authenticated::bench::{
            BenchAssign, BenchAssignVariables, BenchCandidate, BenchPort, BenchQuery, BenchRelease,
            BenchReleaseVariables, BenchSlot, BenchVariables,
        },
        request,
    },
    i18n::bench as t,
};
use cynic::{MutationBuilder, QueryBuilder};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle, DescriptionGroup, List, ListItem,
    ListOrder, ListType,
};
use std::fmt::{self, Display};
use yew::{
    Callback, Component, Context, Html, Properties, html, html_nested, platform::spawn_local,
};

#[derive(Clone, PartialEq, Properties)]
pub struct BenchProps {
    pub id: u32,
    /// the device answers: the card shows only while it is on the bench
    pub reachable: bool,
    pub disabled: bool,
    /// the bench changed: the page reads the device anew
    pub on_changed: Callback<()>,
}

/// A bench device to choose.
#[derive(Clone, PartialEq)]
pub struct Choice(BenchCandidate);

impl Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.device.name)
    }
}

/// A port of the chosen bench.
#[derive(Clone, PartialEq)]
pub struct PortChoice(BenchPort);

impl Display for PortChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let port = &self.0;
        f.write_str(&t::port_label(
            &port.name,
            port.poe,
            port.taken_by.as_deref(),
        ))
    }
}

pub struct Bench {
    slot: Option<BenchSlot>,
    candidates: Vec<BenchCandidate>,
    bench: Option<Choice>,
    port: Option<PortChoice>,
    busy: bool,
    error: Option<FrontendError>,
}

pub enum BenchMsg {
    Read,
    Got(Result<(Option<BenchSlot>, Vec<BenchCandidate>), FrontendError>),
    Bench(Choice),
    Port(PortChoice),
    Assign,
    Release,
    Done(Result<(), FrontendError>),
}

impl Component for Bench {
    type Message = BenchMsg;
    type Properties = BenchProps;

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(BenchMsg::Read);
        Self {
            slot: None,
            candidates: Vec::new(),
            bench: None,
            port: None,
            busy: false,
            error: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let id = ctx.props().id as i32;
        let scope = ctx.link().clone();
        match msg {
            BenchMsg::Read => spawn_local(async move {
                let read = request(
                    scope.clone(),
                    BenchQuery::build(BenchVariables { device: id }),
                )
                .await
                .map(|data| {
                    data.topology
                        .device_by_id
                        .map(|device| (device.bench, device.bench_candidates))
                        .unwrap_or_default()
                });
                scope.send_message(BenchMsg::Got(read));
            }),
            BenchMsg::Got(read) => match read {
                Ok((slot, candidates)) => {
                    self.slot = slot;
                    self.candidates = candidates;
                }
                Err(error) => self.error = Some(error),
            },
            BenchMsg::Bench(choice) => {
                self.bench = Some(choice);
                self.port = None;
            }
            BenchMsg::Port(choice) => self.port = Some(choice),
            BenchMsg::Assign => {
                let (Some(bench), Some(port)) = (&self.bench, &self.port) else {
                    return false;
                };
                let variables = BenchAssignVariables {
                    id,
                    bench: bench.0.device.id,
                    port: port.0.name.clone(),
                };
                self.busy = true;
                spawn_local(async move {
                    let done = request(scope.clone(), BenchAssign::build(variables))
                        .await
                        .map(|_| ());
                    scope.send_message(BenchMsg::Done(done));
                });
            }
            BenchMsg::Release => {
                self.busy = true;
                spawn_local(async move {
                    let done = request(
                        scope.clone(),
                        BenchRelease::build(BenchReleaseVariables { id }),
                    )
                    .await
                    .map(|_| ());
                    scope.send_message(BenchMsg::Done(done));
                });
            }
            BenchMsg::Done(done) => {
                self.busy = false;
                match done {
                    Ok(()) => {
                        self.error = None;
                        ctx.props().on_changed.emit(());
                        ctx.link().send_message(BenchMsg::Read);
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        if props.reachable && self.slot.is_none() {
            return html! {};
        }
        let error = self.error.as_ref().map(FrontendError::to_html);
        let disabled = props.disabled || self.busy;
        let body = match &self.slot {
            Some(slot) => html! {<div class="stack-sm">
                <p>{t::on_bench(&slot.bench.name, &slot.port, &slot.device_address)}</p>
                <List r#type={ListType::Ordered(ListOrder::Number)}>
                    { for t::steps(&slot.bench.name, &slot.port).into_iter().map(|step| html_nested! {
                        <ListItem>{step}</ListItem>
                    })}
                </List>
                <div class="row-buttons">
                    <Button variant={ButtonVariant::Secondary} label={t::RELEASE} {disabled}
                        onclick={ctx.link().callback(|_| BenchMsg::Release)}/>
                </div>
            </div>},
            None if self.candidates.is_empty() => html! {<>
                <p>{t::INTRO}</p>
                <p>{t::NO_CANDIDATES}</p>
            </>},
            None => {
                let ports: Vec<PortChoice> = self
                    .bench
                    .as_ref()
                    .map(|bench| bench.0.ports.iter().cloned().map(PortChoice).collect())
                    .unwrap_or_default();
                let free = self
                    .port
                    .as_ref()
                    .is_some_and(|port| port.0.taken_by.is_none());
                html! {<>
                    <p>{t::INTRO}</p>
                    <Facts stacked_on_phone=true>
                        <DescriptionGroup term={t::BENCH}>
                            <Select<Choice>
                                placeholder={t::CHOOSE_BENCH}
                                entries={self.candidates.iter().cloned().map(Choice).collect::<Vec<_>>()}
                                selected={self.bench.clone()}
                                onselect={ctx.link().callback(BenchMsg::Bench)}
                            />
                        </DescriptionGroup>
                        if self.bench.is_some() {
                            <DescriptionGroup term={t::PORT}>
                                <Select<PortChoice>
                                    placeholder={t::CHOOSE_PORT}
                                    entries={ports}
                                    selected={self.port.clone()}
                                    onselect={ctx.link().callback(BenchMsg::Port)}
                                />
                            </DescriptionGroup>
                        }
                    </Facts>
                    <div class="row-buttons">
                        <Button variant={ButtonVariant::Primary} label={t::ASSIGN}
                            disabled={disabled || !free}
                            onclick={ctx.link().callback(|_| BenchMsg::Assign)}/>
                    </div>
                </>}
            }
        };
        html! {
            <Card>
                <CardHeader><CardTitle>{t::TITLE}</CardTitle></CardHeader>
                <CardBody>
                    {error}
                    {body}
                </CardBody>
            </Card>
        }
    }
}
