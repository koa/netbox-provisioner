//! Scope: One port of the bench on the page „Werkbank“: what hangs there, what it becomes, and
//! the steps preparing it (`device::bench`); not the page around it (`pages::bench`).
//!
//! The steps are the jobs there are: the device goes onto the bench (`benchAssign`); one that
//! the bench sees is set back to factory settings (`bootstrap(reset:)`), one that isn't seen or
//! doesn't know any of the passwords is installed anew (`netinstall`, the port's PoE switching
//! it off and on, else by hand); then the configuration from NetBox (`applyCfg`), and it goes
//! off the bench again (`benchRelease`): its original, if it is a spare, is reached at its
//! place again.
use crate::{
    components::{
        job::JobView,
        widgets::{facts::Facts, popup::Select, steps::Steps},
    },
    error::FrontendError,
    graphql::{
        authenticated::{
            bench::{
                BenchApply, BenchAssign, BenchAssignVariables, BenchCheck, BenchCheckQuery,
                BenchCheckVariables, BenchDeviceVariables, BenchPort, BenchRelease, BenchReset,
                BenchResetVariables, BenchTarget, Seen,
            },
            netinstall::{
                Config, NetinstallInput, Packages, Reboot, StartNetinstall,
                StartNetinstallVariables,
            },
            types::Channel,
        },
        request,
    },
    i18n::bench as t,
};
use cynic::{MutationBuilder, QueryBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle,
    DescriptionGroup,
};
use std::{
    fmt::{self, Display},
    rc::Rc,
};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Clone, PartialEq, Properties)]
pub struct BenchPortCardProps {
    pub port: BenchPort,
    /// what the bench sees at the port, `None` until read
    pub seen: Option<Vec<Seen>>,
    pub targets: Rc<Vec<BenchTarget>>,
    pub allow_apply: bool,
    /// the ports changed (a device went onto the bench or off it): the page reads them anew
    pub on_changed: Callback<()>,
}

/// A device to choose, with its site and type.
#[derive(Clone, PartialEq)]
pub struct TargetChoice(BenchTarget);

impl Display for TargetChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let target = &self.0;
        f.write_str(&t::target(&target.device.name, &target.device_type))
    }
}

/// A site to choose the device from (`BenchTarget.site`).
#[derive(Clone, PartialEq)]
pub struct SiteChoice(String);

impl Display for SiteChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A step that runs as a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Reset,
    Netinstall,
    Apply,
}

/// Where the preparation is.
#[derive(Debug, Clone, PartialEq)]
enum Flow {
    Idle,
    Assigning,
    /// a step's job, `None` while it starts
    Running(Stage, Option<i32>),
    Failed(Stage),
    /// prepared: the device's name
    Done(String),
}

pub struct BenchPortCard {
    /// the site the device is chosen from: first the site, then its device
    site: Option<SiteChoice>,
    target: Option<TargetChoice>,
    check: Option<BenchCheck>,
    flow: Flow,
    /// the reset didn't go: the steps go over Netinstall
    netinstall: bool,
    reset_failed: bool,
    error: Option<FrontendError>,
}

pub enum BenchPortMsg {
    Site(SiteChoice),
    Target(TargetChoice),
    Checked(Result<Option<BenchCheck>, FrontendError>),
    Start,
    Assigned(Result<(), FrontendError>),
    Started(Stage, Result<i32, FrontendError>),
    Finished(Stage, bool),
    Released(Result<String, FrontendError>),
    /// the device hanging there from before: its configuration again
    ApplyAgain,
    Netinstall,
    Release,
    Again,
}

impl Component for BenchPortCard {
    type Message = BenchPortMsg;
    type Properties = BenchPortCardProps;

    fn create(ctx: &Context<Self>) -> Self {
        let props = ctx.props();
        // the device hanging there from before
        let target = props.port.device.as_ref().and_then(|device| {
            props
                .targets
                .iter()
                .find(|target| target.device.id == device.id)
                .cloned()
                .map(TargetChoice)
        });
        Self {
            site: target
                .as_ref()
                .map(|target| SiteChoice(target.0.site.clone())),
            target,
            check: None,
            flow: Flow::Idle,
            netinstall: false,
            reset_failed: false,
            error: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let scope = ctx.link().clone();
        match msg {
            BenchPortMsg::Site(site) => {
                if self.site.as_ref() != Some(&site) {
                    self.target = None;
                    self.check = None;
                }
                self.site = Some(site);
            }
            BenchPortMsg::Target(choice) => {
                let variables = BenchCheckVariables {
                    id: choice.0.device.id,
                    board: self.seen(ctx).map(|seen| seen.board.clone()),
                };
                self.target = Some(choice);
                self.check = None;
                spawn_local(async move {
                    let checked = request(scope.clone(), BenchCheckQuery::build(variables))
                        .await
                        .map(|data| data.topology.device_by_id.map(|device| device.bench_check));
                    scope.send_message(BenchPortMsg::Checked(checked));
                });
            }
            BenchPortMsg::Checked(checked) => match checked {
                Ok(check) => self.check = check,
                Err(error) => self.error = Some(error),
            },
            BenchPortMsg::Start => {
                let Some(target) = &self.target else {
                    return false;
                };
                self.error = None;
                self.netinstall = false;
                self.reset_failed = false;
                self.flow = Flow::Assigning;
                let variables = BenchAssignVariables {
                    id: target.0.device.id,
                    interface: ctx.props().port.interface.id,
                };
                spawn_local(async move {
                    let assigned = request(scope.clone(), BenchAssign::build(variables))
                        .await
                        .map(|_| ());
                    scope.send_message(BenchPortMsg::Assigned(assigned));
                });
            }
            BenchPortMsg::Assigned(assigned) => match assigned {
                Ok(()) => {
                    ctx.props().on_changed.emit(());
                    match self.seen(ctx).map(|seen| seen.mac.clone()) {
                        Some(mac) => self.start(ctx, Stage::Reset, Some(mac)),
                        None => {
                            self.netinstall = true;
                            self.start(ctx, Stage::Netinstall, None);
                        }
                    }
                }
                Err(error) => {
                    self.error = Some(error);
                    self.flow = Flow::Idle;
                }
            },
            BenchPortMsg::Started(stage, started) => match started {
                Ok(job) => self.flow = Flow::Running(stage, Some(job)),
                Err(error) => {
                    self.error = Some(error);
                    self.flow = Flow::Failed(stage);
                }
            },
            BenchPortMsg::Finished(stage, done) => match (stage, done) {
                (Stage::Reset | Stage::Netinstall, true) => self.start(ctx, Stage::Apply, None),
                (Stage::Reset, false) => {
                    self.reset_failed = true;
                    self.netinstall = true;
                    self.start(ctx, Stage::Netinstall, None);
                }
                (Stage::Apply, true) => self.release(ctx),
                (stage, false) => self.flow = Flow::Failed(stage),
            },
            BenchPortMsg::Released(released) => match released {
                Ok(device) => {
                    // after the apply: prepared; else only taken off
                    self.flow = match self.flow {
                        Flow::Running(Stage::Apply, _) => Flow::Done(device),
                        _ => Flow::Idle,
                    };
                    ctx.props().on_changed.emit(());
                }
                Err(error) => self.error = Some(error),
            },
            BenchPortMsg::ApplyAgain => {
                self.error = None;
                self.start(ctx, Stage::Apply, None);
            }
            BenchPortMsg::Netinstall => {
                self.error = None;
                self.netinstall = true;
                self.start(ctx, Stage::Netinstall, None);
            }
            BenchPortMsg::Release => self.release(ctx),
            BenchPortMsg::Again => {
                self.flow = Flow::Idle;
                self.site = None;
                self.target = None;
                self.check = None;
                self.error = None;
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let port = &props.port;
        let error = self.error.as_ref().map(FrontendError::to_html);
        let seen = match &props.seen {
            None => t::SEEN_UNREAD.to_string(),
            Some(seen) => seen.first().map_or_else(
                || t::NOTHING_SEEN.to_string(),
                |seen| t::seen(&seen.board, &seen.version, &seen.mac.0, &seen.identity),
            ),
        };
        let idle = self.flow == Flow::Idle;
        html! {
            <Card>
                <CardHeader>
                    <CardTitle>{t::port_title(
                        &port.interface.name,
                        &port.bench.name,
                        port.socket.as_ref().map(|socket| (socket.name.as_str(), socket.panel.as_str())),
                    )}</CardTitle>
                </CardHeader>
                <CardBody>
                    <div class="stack-sm">
                        {error}
                        <Facts stacked_on_phone=true>
                            <DescriptionGroup term={t::PLUGGED}>{seen}</DescriptionGroup>
                            <DescriptionGroup term={t::POE}>
                                {if port.poe { t::POE_YES } else { t::POE_NO }}
                            </DescriptionGroup>
                            if idle {
                                <DescriptionGroup term={t::SITE}>
                                    <Select<SiteChoice>
                                        placeholder={t::CHOOSE_SITE}
                                        entries={self.sites(ctx)}
                                        selected={self.site.clone()}
                                        onselect={ctx.link().callback(BenchPortMsg::Site)}
                                    />
                                </DescriptionGroup>
                                if let Some(site) = &self.site {
                                    <DescriptionGroup term={t::TARGET}>
                                        <Select<TargetChoice>
                                            placeholder={t::CHOOSE_TARGET}
                                            entries={props.targets.iter()
                                                .filter(|target| target.site == site.0)
                                                .cloned().map(TargetChoice).collect::<Vec<_>>()}
                                            selected={self.target.clone()}
                                            onselect={ctx.link().callback(BenchPortMsg::Target)}
                                        />
                                    </DescriptionGroup>
                                }
                            } else if let Some(target) = &self.target {
                                <DescriptionGroup term={t::TARGET}>
                                    {format!("{} · {}", target.0.site, target)}
                                </DescriptionGroup>
                            }
                        </Facts>
                        {self.warnings(ctx)}
                        {self.body(ctx)}
                    </div>
                </CardBody>
            </Card>
        }
    }
}

impl BenchPortCard {
    /// The sites with a device to choose, in the order of the devices (by site).
    fn sites(&self, ctx: &Context<Self>) -> Vec<SiteChoice> {
        let mut sites: Vec<SiteChoice> = Vec::new();
        for target in ctx.props().targets.iter() {
            if sites.last().is_none_or(|site| site.0 != target.site) {
                sites.push(SiteChoice(target.site.clone()));
            }
        }
        sites
    }

    /// The device the bench sees at the port, the first if several.
    fn seen<'a>(&self, ctx: &'a Context<Self>) -> Option<&'a Seen> {
        ctx.props().seen.as_ref().and_then(|seen| seen.first())
    }

    /// Starts `stage`'s job; a reset needs the MAC seen at the port.
    fn start(
        &mut self,
        ctx: &Context<Self>,
        stage: Stage,
        mac: Option<crate::graphql::authenticated::types::Mac>,
    ) {
        let Some(target) = &self.target else {
            return;
        };
        let id = target.0.device.id;
        let port = ctx.props().port.clone();
        self.flow = Flow::Running(stage, None);
        let scope = ctx.link().clone();
        spawn_local(async move {
            let started = match (stage, mac) {
                (Stage::Reset, Some(mac)) => request(
                    scope.clone(),
                    BenchReset::build(BenchResetVariables { id, mac }),
                )
                .await
                .map(|data| data.bootstrap.id),
                (Stage::Netinstall, _) | (Stage::Reset, None) => {
                    let variables = StartNetinstallVariables {
                        id: port.bench.id,
                        interface: port.interface.id,
                        input: NetinstallInput {
                            channel: Channel::LongTerm,
                            packages: Packages::Automatic,
                            config: Config::Netbox,
                            reboot: if port.poe {
                                Reboot::PowerCycle
                            } else {
                                Reboot::Manual
                            },
                        },
                    };
                    request(scope.clone(), StartNetinstall::build(variables))
                        .await
                        .map(|data| data.netinstall.id)
                }
                (Stage::Apply, _) => request(
                    scope.clone(),
                    BenchApply::build(BenchDeviceVariables { id }),
                )
                .await
                .map(|data| data.apply_cfg.id),
            };
            scope.send_message(BenchPortMsg::Started(stage, started));
        });
    }

    /// Takes the device off the bench: prepared.
    fn release(&mut self, ctx: &Context<Self>) {
        let Some(target) = &self.target else {
            return;
        };
        let (id, name) = (target.0.device.id, target.0.device.name.clone());
        let scope = ctx.link().clone();
        spawn_local(async move {
            let released = request(
                scope.clone(),
                BenchRelease::build(BenchDeviceVariables { id }),
            )
            .await
            .map(|_| name);
            scope.send_message(BenchPortMsg::Released(released));
        });
    }

    /// What to know about the choice before starting.
    fn warnings(&self, ctx: &Context<Self>) -> Html {
        let (Some(target), Some(check)) = (&self.target, &self.check) else {
            return html! {};
        };
        let seen = self.seen(ctx);
        html! {<>
            if !check.routeros {
                <Alert inline=true r#type={AlertType::Danger} title={t::NOT_ROUTEROS}/>
            }
            if check.in_operation {
                <Alert inline=true r#type={AlertType::Warning} title={t::in_operation(&target.0.device.name)}/>
            }
            if let (Some(false), Some(seen)) = (check.board_matches, seen) {
                <Alert inline=true r#type={AlertType::Warning}
                    title={t::board_differs(&seen.board, &check.device_type)}/>
            }
        </>}
    }

    /// The steps and what to do at the one it is at.
    fn body(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let labels = if self.netinstall {
            t::STEPS_NETINSTALL
        } else {
            t::STEPS_RESET
        };
        let index = |stage: Stage| match stage {
            Stage::Reset | Stage::Netinstall => 1,
            Stage::Apply => 2,
        };
        let job = |stage: Stage, job: i32| {
            html! {
                <JobView key={job} id={job}
                    on_finished={ctx.link().callback(move |done| BenchPortMsg::Finished(stage, done))}/>
            }
        };
        match &self.flow {
            Flow::Idle => {
                let ready = self.check.as_ref().is_some_and(|check| check.routeros);
                html! {<>
                    if let Some(device) = &props.port.device {
                        <p>{t::hangs_here(&device.name)}</p>
                        <div class="row-buttons">
                            <Button variant={ButtonVariant::Secondary} label={t::APPLY}
                                disabled={!props.allow_apply}
                                onclick={ctx.link().callback(|_| BenchPortMsg::ApplyAgain)}/>
                            <Button variant={ButtonVariant::Link} label={t::RELEASE}
                                onclick={ctx.link().callback(|_| BenchPortMsg::Release)}/>
                        </div>
                    }
                    <div class="row-buttons">
                        <Button variant={ButtonVariant::Primary} label={t::START}
                            disabled={!ready || !props.allow_apply}
                            onclick={ctx.link().callback(|_| BenchPortMsg::Start)}/>
                    </div>
                    if !props.allow_apply {
                        <p class="pf-v6-u-text-color-subtle">{t::NOT_ALLOWED}</p>
                    }
                </>}
            }
            Flow::Assigning => html! {<Steps {labels} current=0/>},
            Flow::Running(stage, running) => html! {<>
                <Steps {labels} current={index(*stage)}/>
                if self.reset_failed && *stage == Stage::Netinstall {
                    <Alert inline=true r#type={AlertType::Info} title={t::RESET_FAILED}/>
                }
                if *stage == Stage::Netinstall && !props.port.poe {
                    <Alert inline=true r#type={AlertType::Warning} title={t::MANUAL_BOOT}/>
                }
                if let Some(id) = running {
                    {job(*stage, *id)}
                }
            </>},
            Flow::Failed(stage) => html! {<>
                <Steps {labels} current={index(*stage)} failed=true/>
                <div class="row-buttons">
                    if *stage == Stage::Apply {
                        <Button variant={ButtonVariant::Primary} label={t::RETRY_APPLY}
                            onclick={ctx.link().callback(|_| BenchPortMsg::ApplyAgain)}/>
                    }
                    <Button variant={ButtonVariant::Secondary} label={t::RETRY_NETINSTALL}
                        onclick={ctx.link().callback(|_| BenchPortMsg::Netinstall)}/>
                    <Button variant={ButtonVariant::Link} label={t::RELEASE}
                        onclick={ctx.link().callback(|_| BenchPortMsg::Release)}/>
                </div>
            </>},
            Flow::Done(device) => html! {<>
                <Steps {labels} current=3 done=true/>
                <Alert inline=true r#type={AlertType::Success} title={t::done(device)}/>
                <p class="pf-v6-u-text-color-subtle">{t::LABEL_LATER}</p>
                <div class="row-buttons">
                    <Button variant={ButtonVariant::Secondary} label={t::AGAIN}
                        onclick={ctx.link().callback(|_| BenchPortMsg::Again)}/>
                </div>
            </>},
        }
    }
}
