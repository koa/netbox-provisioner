//! Scope: The device page; not its cards (`components::device`).
use crate::{
    components::{
        device::last_state::LastStateCard,
        device::{
            adjust_target::AdjustTarget,
            batch_apply::{BatchJob, BatchJobs},
            changes::{Changes, GeneratedCfg},
            device_mode::DeviceMode,
            history::History,
            interfaces::Interfaces,
            leftovers::{Leftover, Leftovers},
            log::DeviceLog,
            open_steps::{Applied, OpenSteps},
            partitions::Partitions,
            routeros::{Routeros, UpdateRequest},
            setup::Setup,
            state_card::StateCard,
        },
        job::JobView,
        netbox_helper::Draft,
        problems::{ProblemsView, Shown},
    },
    error::{FrontendError, ServerProblem},
    graphql::{
        Response, ask_allow_apply,
        authenticated::{
            device::{
                BootPartition, BootPartitionVariables, BootstrapCandidates, BootstrapDevice,
                BootstrapPlan, BootstrapVariables, ChangeDeviceMode, ClearLeftover,
                ClearLeftoverVariables, ConfirmDeviceIdentity, ConfirmIdentityVariables,
                DeviceMode as Mode, DeviceOverview, Discovered, DowngradeRouteros,
                DowngradeVariables, Leftovers as Left, LogEntry, Partitions as Parts, PowerCycle,
                PowerSupply, RebootDevice, RefreshDevice, RepartitionDevice, Routeros as Ros,
                TargetVariables, UpdateRouteros, UpdateVariables, Watchdog, WwwCertificate,
            },
            types::{DeviceVariables, ErrorInfo, JobKind, JobState, LeftoverAction, Mac},
        },
        live::{Subscription, watch},
        path_segment, request,
    },
    i18n::{self, device as t},
    page_change::{self, Change, Watching},
    pages::{
        objects::{ObjectPage, Objects},
        port::PortPage,
        vpn::VpnPage,
    },
    reading_time::{read_at, same_reading},
    routes::{self, AppRoute, DeviceView},
    target::{SelectedTarget, choose, chosen},
};
use cynic::{MutationBuilder, QueryBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{Alert, AlertType, Spinner, SpinnerSize, Stack};
use yew::{Component, Context, Html, Properties, html, html::Scope, platform::spawn_local};

pub struct ShowDevice {
    id: u32,
    error: Option<FrontendError>,
    data: Option<ShowDeviceData>,
    /// the job shown (an update, an apply, a setup), started here or running when the page was opened
    job: Option<i32>,
    /// the device `job` works on when it isn't this one: a setup over this device as the neighbor
    job_through: Option<String>,
    job_running: bool,
    /// the jobs of a batch started here (this device first), shown side by side instead of `job`
    batch_jobs: Box<[BatchJob]>,
    /// how many of them are over
    batch_finished: usize,
    /// what the bootstrap neighbor sees on its port; `None` while it is asked
    candidates: Option<Result<Vec<Discovered>, String>>,
    /// the supplier's job switching the power off and on, next to this device's own
    power_job: Option<i32>,
    /// counts the jobs over (NetBox written, the device changed): the interfaces are read again
    jobs_finished: u32,
    /// the job running is an apply (alone or in a batch)
    applying: bool,
    /// counts the applies over: the interfaces written to are no longer changed
    applied: u32,
    /// the overview subscribed to (`graphql::live`): shown again whenever the device changed
    live: Option<Subscription>,
    /// writing to devices is allowed (`allow_apply`); else the buttons that write are disabled
    allow_apply: bool,
    /// the server answered whether writing is allowed: the hint that it's locked waits for it
    allow_apply_known: bool,
    /// another target chosen (`target::choose`), in the head or on this page
    _watching: Watching,
}

/// The job running on the device (also one started elsewhere).
#[derive(Debug, Clone)]
struct RunningJob {
    id: i32,
    /// the device it works on when that isn't this one: a setup over this device as the neighbor
    through: Option<String>,
    /// an apply (alone or in a batch): its end counts for the interfaces
    apply: bool,
}

/// What a device that answered reports.
#[derive(Debug)]
struct Reached {
    /// its planned changes (`None`: the generator failed)
    cfg: Option<GeneratedCfg>,
}

#[derive(Debug, Default)]
pub struct ShowDeviceData {
    /// NetBox has no device of this id (`/device/<id>` of a label for one deleted since)
    missing: bool,
    configured_name: Box<str>,
    /// its planned changes; `None` if the device couldn't be reached
    access: Option<Reached>,
    /// why it couldn't be reached
    access_problem: Option<Box<str>>,
    /// why the generator made no configuration (`generateCfg` failed), in „Änderungen“
    generate_problem: Option<Box<str>>,
    /// parts of it that couldn't be read (its newest RouterOS, its log), as lines in the tab
    /// „RouterOS“
    side_problems: Box<[Box<str>]>,
    /// it answered with another device's name (`WRONG_DEVICE`): the name, which an admin may
    /// confirm as this device's for now
    wrong_identity: Option<Box<str>>,
    routeros: Option<Ros>,
    /// what a job that didn't see its work to the end left on the device
    leftovers: Option<Left>,
    /// the newest entries of the device's log, oldest first
    log: Box<[LogEntry]>,
    /// `None` before RouterOS 7.17, or when it couldn't be read
    device_mode: Option<Mode>,
    /// `None` without partitions (16 MiB of flash), or when they couldn't be read
    partitions: Option<Parts>,
    bootstrap_plan: Option<BootstrapPlan>,
    bootstrap_problem: Option<ErrorInfo>,
    /// the watchdogs that may fire while this one updates, of the devices powering it and of
    /// those reaching the network through it
    watchdogs: Box<[Watchdog]>,
    /// the neighbors it stays reachable through after an update that cut it off from OSPF
    update_neighbors: Box<[String]>,
    /// the device feeding it over PoE and its port: a cold boot is possible
    power_supply: Option<PowerSupply>,
    running_job: Option<RunningJob>,
    /// the jobs of the device over, also those that ran elsewhere: when one more is, the
    /// history and the interfaces are read again
    jobs_over: Box<[i32]>,
}
#[derive(Debug, Properties, Clone, PartialEq)]
pub struct ShowDeviceProps {
    pub id: u32,
    /// a helper open in the view (the route's `draft`, Z76)
    #[prop_or_default]
    pub draft: Option<String>,
    /// the tab shown (its head, `components::device::head`, is above the page)
    pub view: DeviceView,
}

#[derive(Debug)]
pub enum ShowDeviceMessage {
    Error(FrontendError),
    Data {
        data: Box<ShowDeviceData>,
        error: Option<FrontendError>,
    },
    AdjustTarget(SelectedTarget),
    Candidates(Result<Vec<Discovered>, String>),
    /// set up the device with this MAC
    Bootstrap(String),
    /// update in a channel, or only the packages
    Update(UpdateRequest),
    /// take care of something a job left on the device
    ClearLeftover(Leftover),
    /// downgrade to the version (`channel` of the request is `None`)
    Downgrade(String, UpdateRequest),
    Reboot,
    PowerCycle,
    PowerCycleStarted(Result<i32, FrontendError>),
    ChangeDeviceMode,
    Repartition,
    BootPartition(String),
    JobStarted(Result<i32, FrontendError>),
    /// a job of another device running through this one (its id and that device)
    JobThrough(i32, String),
    JobFinished,
    /// read the device anew (`refreshDevice`): every page showing it does
    Reload,
    AllowApply(Result<bool, FrontendError>),
    /// „Anwenden“ of the interfaces: to the card „Änderungen“
    ShowChanges,
    BatchStarted(Vec<BatchJob>),
    BatchJobFinished,
    /// to another tab of the device
    Go(DeviceView),
    /// another target chosen
    Changed(Change),
    /// it is the right device, answering with this name
    ConfirmIdentity(Box<str>),
}

impl Component for ShowDevice {
    type Message = ShowDeviceMessage;
    type Properties = ShowDeviceProps;

    fn create(ctx: &Context<Self>) -> Self {
        Self {
            id: ctx.props().id,
            error: None,
            data: None,
            job: None,
            job_through: None,
            job_running: false,
            batch_jobs: Vec::new().into(),
            batch_finished: 0,
            candidates: None,
            power_job: None,
            jobs_finished: 0,
            applying: false,
            applied: 0,
            live: None,
            allow_apply: false,
            allow_apply_known: false,
            _watching: page_change::watch(ctx.link().callback(ShowDeviceMessage::Changed)),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ShowDeviceMessage::Error(e) => {
                self.error = Some(e);
                true
            }
            ShowDeviceMessage::Data { data, error } => {
                self.take_data(ctx, *data, error);
                true
            }
            ShowDeviceMessage::Reload => {
                let (scope, id) = (ctx.link().clone(), self.id);
                spawn_local(async move {
                    let refresh = RefreshDevice::build(DeviceVariables { id: id as i32 });
                    if let Err(error) = request(scope.clone(), refresh).await {
                        scope.send_message(ShowDeviceMessage::Error(error));
                    }
                });
                false
            }
            ShowDeviceMessage::ConfirmIdentity(identity) => {
                confirm_identity(ctx.link().clone(), self.id, identity);
                false
            }
            ShowDeviceMessage::Go(view) => {
                self.go(ctx, view);
                false
            }
            ShowDeviceMessage::Changed(Change::Target(device)) if device == self.id => {
                self.start_live(ctx);
                true
            }
            ShowDeviceMessage::Changed(_) => false,
            ShowDeviceMessage::AllowApply(Ok(allow)) => {
                self.allow_apply = allow;
                self.allow_apply_known = true;
                true
            }
            ShowDeviceMessage::AllowApply(Err(error)) => {
                self.error = Some(error);
                true
            }
            ShowDeviceMessage::Update(request) => {
                self.job_running = true;
                update(ctx.link().clone(), self.id, request, &chosen(self.id));
                true
            }
            ShowDeviceMessage::ClearLeftover(leftover) => {
                self.job_running = true;
                clear(ctx.link().clone(), self.id, leftover, &chosen(self.id));
                true
            }
            ShowDeviceMessage::Downgrade(version, request) => {
                self.job_running = true;
                downgrade(
                    ctx.link().clone(),
                    self.id,
                    version,
                    request,
                    &chosen(self.id),
                );
                true
            }
            ShowDeviceMessage::Reboot => {
                self.job_running = true;
                reboot(ctx.link().clone(), self.id, &chosen(self.id));
                true
            }
            ShowDeviceMessage::PowerCycle => {
                cut_power(ctx.link().clone(), self.id);
                true
            }
            ShowDeviceMessage::PowerCycleStarted(result) => {
                match result {
                    Ok(id) => self.power_job = Some(id),
                    Err(error) => self.error = Some(error),
                }
                true
            }
            ShowDeviceMessage::ChangeDeviceMode => {
                self.job_running = true;
                change_mode(ctx.link().clone(), self.id, &chosen(self.id));
                true
            }
            ShowDeviceMessage::Repartition => {
                self.job_running = true;
                repartition(ctx.link().clone(), self.id, &chosen(self.id));
                true
            }
            ShowDeviceMessage::BootPartition(partition) => {
                self.job_running = true;
                boot_from(ctx.link().clone(), self.id, partition, &chosen(self.id));
                true
            }
            ShowDeviceMessage::JobThrough(id, device) => {
                self.job = Some(id);
                self.job_through = Some(device);
                self.job_running = true;
                self.batch_jobs = Box::default();
                true
            }
            ShowDeviceMessage::JobStarted(result) => {
                match result {
                    Ok(id) => {
                        self.job = Some(id);
                        self.job_through = None;
                        self.job_running = true;
                        self.batch_jobs = Box::default();
                    }
                    Err(error) => {
                        self.job_running = false;
                        self.error = Some(error);
                    }
                }
                true
            }
            ShowDeviceMessage::BatchStarted(jobs) => {
                self.job = None;
                self.batch_jobs = jobs.into();
                self.batch_finished = 0;
                self.job_running = true;
                self.applying = true;
                true
            }
            ShowDeviceMessage::BatchJobFinished => {
                self.batch_finished += 1;
                if self.batch_finished >= self.batch_jobs.len() {
                    ctx.link().send_message(ShowDeviceMessage::JobFinished);
                }
                false
            }
            ShowDeviceMessage::JobFinished => {
                self.job_running = false;
                self.jobs_finished += 1;
                if self.applying {
                    self.applying = false;
                    self.applied += 1;
                }
                true
            }
            ShowDeviceMessage::ShowChanges => {
                self.go(ctx, DeviceView::Changes);
                true
            }
            ShowDeviceMessage::Candidates(candidates) => {
                self.candidates = Some(candidates);
                true
            }
            ShowDeviceMessage::Bootstrap(mac) => {
                self.job_running = true;
                bootstrap(ctx.link().clone(), self.id, mac);
                true
            }
            // the head and this page follow it (`Changed`)
            ShowDeviceMessage::AdjustTarget(target) => {
                choose(self.id, target);
                false
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let error = self.error.as_ref().map(|e| e.to_html());
        if self.data.as_ref().is_some_and(|data| data.missing) {
            return html! {
                <Alert inline=true r#type={AlertType::Warning} title={i18n::pages::DEVICE_NOT_FOUND}/>
            };
        }
        let job = self.job_view(ctx);
        let locked = (self.allow_apply_known && !self.allow_apply).then(|| {
            html! {
                <Alert inline=true title={t::LOCKED} r#type={AlertType::Info}>
                    <p>{t::LOCKED_BEFORE}<code>{"allow_apply: true"}</code>{t::LOCKED_AFTER}</p>
                </Alert>
            }
        });
        // only what needs the device waits for it (docs/concepts/ui.md)
        let device_part = match &self.data {
            Some(data) => self.data_view(ctx, data),
            None => html!(<Spinner size={SpinnerSize::Md} aria_label={t::READING_DEVICE}/>),
        };
        let id = ctx.props().id;
        let go = |view: DeviceView| ctx.link().callback(move |()| ShowDeviceMessage::Go(view));
        let content = match ctx.props().view {
            DeviceView::Overview => html! {
                <div class="device-overview-tab">
                    <Stack gutter=true>
                        // its own problems and the last state on top, from the server's
                        // snapshot: there before the device answers
                        <ProblemsView key={id} device={id} shown={Shown::Alert}/>
                        <LastStateCard key={id} {id}/>
                        {device_part}
                    </Stack>
                    <div>
                        <History {id} refresh={self.jobs_finished} limit={3}
                            on_more={go(DeviceView::History)}/>
                    </div>
                </div>
            },
            DeviceView::Ports => html! {
                <Interfaces
                    {id}
                    refresh={self.jobs_finished}
                    applied={self.applied}
                    target={chosen(self.id)}
                    on_written={ctx.link().callback(|()| ShowDeviceMessage::JobFinished)}
                    on_apply={ctx.link().callback(|()| ShowDeviceMessage::ShowChanges)}
                    allow_apply={self.allow_apply}
                    device={self.data.as_ref().map(|data| data.configured_name.to_string()).unwrap_or_default()}
                    draft={ctx.props().draft.as_deref().and_then(Draft::from_query)}
                />
            },
            DeviceView::History => html! {
                <Stack gutter=true>
                    <History {id} refresh={self.jobs_finished}/>
                    {device_part}
                </Stack>
            },
            DeviceView::Vpn => html! {
                <VpnPage
                    key={id}
                    device={Some(id)}
                    target={Some(chosen(self.id))}
                    draft={ctx.props().draft.as_deref().and_then(Draft::from_query)}
                    on_written={ctx.link().callback(|()| ShowDeviceMessage::JobFinished)}
                    on_apply={ctx.link().callback(|()| ShowDeviceMessage::ShowChanges)}
                />
            },
            DeviceView::Port { id: port, view } => html! {
                <PortPage key={port} device={id} {port} {view}/>
            },
            // from NetBox, at once
            DeviceView::Connections => html! {
                <Objects page={ObjectPage::DeviceConnections { device: id }}/>
            },
            DeviceView::Nets => html!(<Objects page={ObjectPage::DeviceNets { device: id }}/>),
            DeviceView::Wifi => html!(<Objects page={ObjectPage::DeviceWifi { device: id }}/>),
            DeviceView::Changes | DeviceView::Software => device_part,
        };
        html! {
            <Stack gutter=true>
                {error}
                {locked}
                {job}
                {content}
            </Stack>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            self.start_live(ctx);
            ask_allow_apply(ctx.link(), ShowDeviceMessage::AllowApply);
        }
    }
}

impl ShowDevice {
    /// Takes a new overview: the setup's candidates asked again where it is unreachable, a job
    /// running elsewhere shown.
    fn take_data(
        &mut self,
        ctx: &Context<Self>,
        data: ShowDeviceData,
        error: Option<FrontendError>,
    ) {
        if data.access.is_none() && data.bootstrap_plan.is_some() {
            self.candidates = None;
            fetch_candidates(ctx.link().clone(), self.id);
        }
        if self
            .data
            .as_ref()
            .is_some_and(|before| before.jobs_over != data.jobs_over)
        {
            self.jobs_finished += 1;
        }
        if let Some(running) = data.running_job.clone()
            && self.job != Some(running.id)
            && self.batch_jobs.is_empty()
        {
            self.job = Some(running.id);
            self.job_through = running.through;
            self.job_running = true;
            // one started in the head: its end counts for the interfaces
            self.applying = running.apply;
        }
        let mut data = data;
        let as_of = |data: &ShowDeviceData| {
            data.access
                .as_ref()
                .and_then(|reached| reached.cfg.as_ref())
                .map(|cfg| cfg.as_of)
        };
        let before = self.data.as_ref().and_then(as_of);
        if let Some(cfg) = data
            .access
            .as_mut()
            .and_then(|reached| reached.cfg.as_mut())
        {
            cfg.as_of = same_reading(before, cfg.as_of);
        }
        self.data = Some(data);
        self.error = error;
    }
    /// The job shown, or those of a batch side by side.
    fn job_view(&self, ctx: &Context<Self>) -> Option<Html> {
        if self.batch_jobs.is_empty() {
            return self.job.map(|id| html! {<>
                if let Some(device) = &self.job_through {
                    <p>{t::job_through(device)}</p>
                }
                <JobView key={id} id={id} on_finished={ctx.link().callback(|_| ShowDeviceMessage::JobFinished)}/>
            </>});
        }
        Some(html! {
            <BatchJobs
                jobs={self.batch_jobs.clone()}
                on_finished={ctx.link().callback(|()| ShowDeviceMessage::BatchJobFinished)}
            />
        })
    }
    /// The part of the view that needs the device, once it answered.
    fn data_view(&self, ctx: &Context<Self>, data: &ShowDeviceData) -> Html {
        // a job runs, or writing is locked
        let running = self.job_running || !self.allow_apply;
        let routeros = data.routeros.as_ref().map(|routeros| {
            html! {
                <Routeros
                    routeros={routeros.clone()}
                    watchdogs={data.watchdogs.clone()}
                    power_supply={data.power_supply.clone()}
                    no_way_back={no_way_back(data)}
                    disabled={running}
                    allow_apply={self.allow_apply}
                    power_job={self.power_job}
                    on_update={ctx.link().callback(ShowDeviceMessage::Update)}
                    on_downgrade={ctx.link().callback(|(version, request)| {
                        ShowDeviceMessage::Downgrade(version, request)
                    })}
                    on_reboot={ctx.link().callback(|()| ShowDeviceMessage::Reboot)}
                    on_power_cycle={ctx.link().callback(|()| ShowDeviceMessage::PowerCycle)}
                />
            }
        });
        let device_mode = data.device_mode.as_ref().map(|mode| {
            html! {
                <DeviceMode
                    mode={mode.clone()}
                    disabled={running}
                    on_change={ctx.link().callback(|()| ShowDeviceMessage::ChangeDeviceMode)}
                />
            }
        });
        let partitions = data.partitions.as_ref().map(|partitions| {
            html! {
                <Partitions
                    partitions={partitions.clone()}
                    disabled={running}
                    on_split={ctx.link().callback(|()| ShowDeviceMessage::Repartition)}
                    on_boot={ctx.link().callback(ShowDeviceMessage::BootPartition)}
                />
            }
        });
        let reachable = data.access.is_some();
        let changes = html! {
            <Changes
                id={self.id}
                {reachable}
                cfg={data.access.as_ref().and_then(|reached| reached.cfg.clone())}
                access_problem={data.access_problem.clone()}
                generate_problem={data.generate_problem.clone()}
                wrong_identity={data.wrong_identity.clone()}
                on_confirm_identity={ctx.link().callback(ShowDeviceMessage::ConfirmIdentity)}
                disabled={running}
                on_batch_started={ctx.link().callback(ShowDeviceMessage::BatchStarted)}
                setup={html! {
                    <Setup
                        name={data.configured_name.to_string()}
                        plan={data.bootstrap_plan.clone()}
                        problem={data.bootstrap_problem.clone()}
                        candidates={self.candidates.clone()}
                        disabled={running}
                        on_setup={ctx.link().callback(ShowDeviceMessage::Bootstrap)}
                    />
                }}
            >
                {self.target_form(ctx)}
            </Changes>
        };
        match ctx.props().view {
            DeviceView::Overview => html! {<>
                // why it isn't reached, the setup and another way in stay on the overview
                if !reachable {
                    {changes}
                }
                if let Some(left) = &data.leftovers {
                    <Leftovers
                        left={left.clone()}
                        disabled={running}
                        on_clear={ctx.link().callback(ShowDeviceMessage::ClearLeftover)}
                    />
                }
                <OpenSteps
                    id={self.id}
                    refresh={self.jobs_finished}
                    target={chosen(self.id)}
                    {reachable}
                    applied={applied(data)}
                    on_written={ctx.link().callback(|()| ShowDeviceMessage::JobFinished)}
                    on_changes={ctx.link().callback(|()| ShowDeviceMessage::ShowChanges)}
                />
            </>},
            DeviceView::Changes => changes,
            DeviceView::Software => html! {
                <Stack gutter=true>
                    { for data.side_problems.iter().map(|problem| html! {
                        <Alert inline=true plain=true r#type={AlertType::Warning} title={problem.to_string()}/>
                    })}
                    <StateCard {routeros} {device_mode} {partitions}/>
                </Stack>
            },
            DeviceView::History => html!(<DeviceLog log={data.log.clone()}/>),
            // they read on their own
            DeviceView::Ports
            | DeviceView::Port { .. }
            | DeviceView::Vpn
            | DeviceView::Connections
            | DeviceView::Nets
            | DeviceView::Wifi => html!(),
        }
    }
    /// The form for another address or other credentials.
    fn target_form(&self, ctx: &Context<Self>) -> Html {
        html! {
            <AdjustTarget onchange={ctx.link().callback(ShowDeviceMessage::AdjustTarget)} value={chosen(self.id)} />
        }
    }
    /// To the tab `view` of this device.
    fn go(&self, ctx: &Context<Self>, view: DeviceView) {
        let props = ctx.props();
        routes::go(ctx.link(), AppRoute::device_tab(props.id, view));
    }
    /// Subscribes to the overview with the target chosen, ending the subscription before.
    fn start_live(&mut self, ctx: &Context<Self>) {
        let (id, scope) = (self.id, ctx.link().clone());
        let variables = target_variables(id, &chosen(self.id));
        self.live = None;
        let overview = DeviceOverview::build(variables);
        self.live = Some(watch(ctx.link(), overview, move |response| {
            scope.send_message(match response {
                Ok(response) => overview_message(id, response),
                Err(error) => ShowDeviceMessage::Error(error),
            })
        }));
    }
}

/// Whether an update would leave the device without a way back: no second partition with
/// the running RouterOS to switch back to, and no neighbor reaching it (also when the
/// partitions couldn't be read, as the backend then finds none either).
fn no_way_back(data: &ShowDeviceData) -> bool {
    let partitions = data
        .partitions
        .as_ref()
        .map(|p| p.partitions.as_slice())
        .unwrap_or_default();
    let two = matches!(partitions, [a, b] if (a.running && a.active) || (b.running && b.active));
    !two && data.update_neighbors.is_empty()
}

/// How far the device's configuration is, for „Was fehlt noch“.
fn applied(data: &ShowDeviceData) -> Applied {
    match &data.access {
        None => Applied::Unknown,
        Some(Reached { cfg: None, .. }) => Applied::Failed,
        Some(Reached { cfg: Some(cfg), .. }) if cfg.nothing_to_do() => Applied::InLine,
        Some(_) => Applied::Pending,
    }
}

/// The variables of an operation on device `id` reached through `target`.
fn target_variables(id: u32, target: &SelectedTarget) -> TargetVariables {
    TargetVariables {
        id: id as i32,
        target: target.input(),
    }
}

/// What an answer of the overview shows.
fn overview_message(id: u32, response: Response<DeviceOverview>) -> ShowDeviceMessage {
    if let Some(data) = response.data {
        // why the device couldn't be reached goes with the warning, not the banner
        let (access_errors, errors): (Vec<_>, Vec<_>) = response
            .errors
            .unwrap_or_default()
            .into_iter()
            .partition(|e| {
                e.path.as_ref().is_some_and(|path| {
                    path.iter()
                        .map(path_segment)
                        .eq(["topology", "deviceById", "access"])
                })
            });
        let access_problem = access_errors.first().map(ServerProblem::of);
        let wrong_identity = access_problem
            .as_ref()
            .filter(|problem| &*problem.code == "WRONG_DEVICE")
            .map(|problem| problem.param("other").into());
        let access_problem = access_problem.map(|problem| problem.text().into_boxed_str());
        // a part of the device that couldn't be read (its newest RouterOS, its log) goes to a
        // line in the head; the banner keeps what concerns the page
        let (side_errors, errors): (Vec<_>, Vec<_>) = errors.into_iter().partition(|e| {
            e.path.as_ref().is_some_and(|path| {
                path.len() > 3
                    && path.iter().take(3).map(path_segment).eq([
                        "topology",
                        "deviceById",
                        "access",
                    ])
            })
        });
        // the generator's error goes with „Änderungen“, where the configuration is missing
        let (generate_errors, side_errors): (Vec<_>, Vec<_>) =
            side_errors.into_iter().partition(|e| {
                e.path
                    .as_ref()
                    .and_then(|path| path.get(3))
                    .map(path_segment)
                    == Some("generateCfg".to_string())
            });
        let generate_problem = generate_errors
            .first()
            .map(|e| ServerProblem::of(e).text().into_boxed_str());
        let side_problems = side_errors
            .iter()
            .map(|e| ServerProblem::of(e).text().into_boxed_str())
            .collect();
        let error = Some(errors)
            .filter(|e| !e.is_empty())
            .map(FrontendError::Graphql);
        let jobs = data
            .topology
            .device_by_id
            .as_ref()
            .map(|d| d.jobs.as_slice())
            .unwrap_or_default();
        let running_job = jobs
            .iter()
            .find(|job| job.state == JobState::Running)
            .map(|job| {
                let through = match (job.device_id, &job.device_name) {
                    (Some(device), Some(name)) if device != id as i32 => Some(name.clone()),
                    _ => None,
                };
                RunningJob {
                    id: job.id,
                    through,
                    apply: job.kind == JobKind::Apply,
                }
            });
        let jobs_over = jobs
            .iter()
            .filter(|job| job.state != JobState::Running)
            .map(|job| job.id)
            .collect();
        let device = data.topology.device_by_id;
        let data = device
            .map(|mut d| ShowDeviceData {
                configured_name: d.name.into_boxed_str(),
                access_problem,
                generate_problem,
                side_problems,
                wrong_identity,
                routeros: d.access.as_mut().and_then(|a| a.routeros.take()),
                log: d
                    .access
                    .as_mut()
                    .and_then(|a| a.log.take())
                    .unwrap_or_default()
                    .into(),
                leftovers: d.access.as_mut().and_then(|a| a.leftovers.take()),
                device_mode: d.access.as_mut().and_then(|a| a.device_mode.take()),
                partitions: d.access.as_mut().and_then(|a| a.partitions.take()),
                access: d.access.map(|a| Reached {
                    cfg: a.generate_cfg.map(|cfg| GeneratedCfg {
                        diff: cfg.diff,
                        warnings: cfg.warnings.into(),
                        previous_password: cfg.previous_password,
                        www_certificate_needed: cfg.www_certificate == WwwCertificate::Needed,
                        as_of: read_at(cfg.age),
                    }),
                }),
                bootstrap_plan: d.bootstrap_plan,
                bootstrap_problem: d.bootstrap_problem,
                watchdogs: d.watchdogs.into(),
                update_neighbors: d.update_neighbors.into(),
                power_supply: d.power_supply,
                running_job,
                jobs_over,
                missing: false,
            })
            .unwrap_or_else(|| ShowDeviceData {
                missing: true,
                ..ShowDeviceData::default()
            });
        ShowDeviceMessage::Data {
            data: Box::new(data),
            error,
        }
    } else if let Some(errors) = response.errors {
        ShowDeviceMessage::Error(FrontendError::Graphql(errors))
    } else {
        ShowDeviceMessage::Error(FrontendError::MissingData)
    }
}

fn fetch_candidates(scope: Scope<ShowDevice>, id: u32) {
    spawn_local(async move {
        let query = BootstrapCandidates::build(DeviceVariables { id: id as i32 });
        let result = request(scope.clone(), query)
            .await
            .map_err(|e| e.message())
            .map(|data| {
                data.topology
                    .device_by_id
                    .and_then(|d| d.bootstrap_plan)
                    .map(|plan| plan.discovered)
                    .unwrap_or_default()
            });
        scope.send_message(ShowDeviceMessage::Candidates(result));
    });
}

fn bootstrap(scope: Scope<ShowDevice>, id: u32, mac: String) {
    spawn_local(async move {
        let setup = BootstrapDevice::build(BootstrapVariables {
            id: id as i32,
            mac: Mac(mac),
        });
        let result = request(scope.clone(), setup)
            .await
            .map(|data| data.bootstrap.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Updates to the newest release of the request's channel, or without one only adjusts the
/// packages.
fn update(scope: Scope<ShowDevice>, id: u32, asked: UpdateRequest, target: &SelectedTarget) {
    let (id, target) = (id as i32, target.input());
    let update = UpdateRouteros::build(UpdateVariables {
        id,
        channel: asked.channel,
        target,
        suspend_watchdogs: asked.suspend_watchdogs.then_some(true),
        without_fallback: asked.without_fallback.then_some(true),
    });
    spawn_local(async move {
        let result = request(scope.clone(), update)
            .await
            .map(|data| data.update_routeros.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Takes RouterOS back to the older `version`, with the choices `asked` as for
/// [`update`].
fn downgrade(
    scope: Scope<ShowDevice>,
    id: u32,
    version: String,
    asked: UpdateRequest,
    target: &SelectedTarget,
) {
    let (id, target) = (id as i32, target.input());
    let downgrade = DowngradeRouteros::build(DowngradeVariables {
        id,
        version,
        target,
        suspend_watchdogs: asked.suspend_watchdogs.then_some(true),
        without_fallback: asked.without_fallback.then_some(true),
    });
    spawn_local(async move {
        let result = request(scope.clone(), downgrade)
            .await
            .map(|data| data.downgrade_routeros.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Takes care of something a job left on the device.
fn clear(scope: Scope<ShowDevice>, id: u32, leftover: Leftover, target: &SelectedTarget) {
    use LeftoverAction as A;
    let action = match leftover {
        Leftover::StopApplyFallback => A::StopApplyFallback,
        Leftover::ApplyFallbackNow => A::ApplyFallbackNow,
        Leftover::StopUpdateFallback => A::StopUpdateFallback,
        Leftover::RestoreWatchdogs => A::RestoreWatchdogs,
        Leftover::RemovePackages => A::RemovePackages,
        Leftover::TakeAwayNetinstall => A::TakeAwayNetinstall,
    };
    let (id, target) = (id as i32, target.input());
    let clear = ClearLeftover::build(ClearLeftoverVariables { id, action, target });
    spawn_local(async move {
        let result = request(scope.clone(), clear)
            .await
            .map(|data| data.clear_leftover.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Reboots the device and waits until it is back.
fn reboot(scope: Scope<ShowDevice>, id: u32, target: &SelectedTarget) {
    let reboot = RebootDevice::build(target_variables(id, target));
    spawn_local(async move {
        let result = request(scope.clone(), reboot)
            .await
            .map(|data| data.reboot_device.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Confirms the device answering as `identity` as this one (E43); its login is tried anew, and
/// the overview subscribed shows it.
fn confirm_identity(scope: Scope<ShowDevice>, id: u32, identity: Box<str>) {
    let confirm = ConfirmDeviceIdentity::build(ConfirmIdentityVariables {
        id: id as i32,
        identity: identity.into(),
    });
    spawn_local(async move {
        if let Err(error) = request(scope.clone(), confirm).await {
            scope.send_message(ShowDeviceMessage::Error(error));
        }
    });
}

/// Switches the PoE of the device feeding it off and on: a job of that device.
fn cut_power(scope: Scope<ShowDevice>, id: u32) {
    let cycle = PowerCycle::build(DeviceVariables { id: id as i32 });
    spawn_local(async move {
        let result = request(scope.clone(), cycle)
            .await
            .map(|data| data.power_cycle.id);
        scope.send_message(ShowDeviceMessage::PowerCycleStarted(result));
    });
}

/// Turns on the features of the device mode the provisioner needs; the device then waits for
/// the confirmation at the device.
fn change_mode(scope: Scope<ShowDevice>, id: u32, target: &SelectedTarget) {
    let change = ChangeDeviceMode::build(target_variables(id, target));
    spawn_local(async move {
        let result = request(scope.clone(), change)
            .await
            .map(|data| data.change_device_mode.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Splits the flash in two partitions; the device reformats it and reboots.
fn repartition(scope: Scope<ShowDevice>, id: u32, target: &SelectedTarget) {
    let split = RepartitionDevice::build(target_variables(id, target));
    spawn_local(async move {
        let result = request(scope.clone(), split)
            .await
            .map(|data| data.repartition_device.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}

/// Boots the device from `partition`.
fn boot_from(scope: Scope<ShowDevice>, id: u32, partition: String, target: &SelectedTarget) {
    let (id, target) = (id as i32, target.input());
    let boot = BootPartition::build(BootPartitionVariables {
        id,
        partition,
        target,
    });
    spawn_local(async move {
        let result = request(scope.clone(), boot)
            .await
            .map(|data| data.boot_partition.id);
        scope.send_message(ShowDeviceMessage::JobStarted(result));
    });
}
