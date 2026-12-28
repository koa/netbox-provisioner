//! Scope: A job of the backend while it runs and after: its events and its state; not starting it
//! (the page).
//!
//! A job of the backend (an update, an apply, a setup): its events while it runs, subscribed to
//! (each answer brings the new ones), worded by `i18n::job`; with a button to cancel it.
use crate::{
    error::{FrontendError, ServerProblem},
    graphql::{
        authenticated::{
            job::{
                BootArch, CancelJob, CancelJobVariables, DeviceWait, Event, FallbackLeftReason,
                Job, JobEvents, JobEventsVariables, Logged, NetinstallReboot,
                NetinstallTransferState, RebootReason, RetryStep, ScriptProgress,
            },
            types::{ErrorInfo, JobKind, JobState, LeftoverAction, UpdateState},
        },
        live::{Subscription, watch_data},
        request,
    },
    i18n::{common::CANCEL, device, device_mode, job as t, job_phase},
};
use cynic::{MutationBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, CodeBlock, CodeBlockCode, Spinner, SpinnerSize,
};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};

pub struct JobView {
    job: Option<Job>,
    /// the last asking failed (the server is away, restarts); asked again until it answers
    error: Option<FrontendError>,
    /// the server doesn't know the job (anymore): it restarted meanwhile
    lost: bool,
    /// its events as they come; ends with the job, or once the component is gone
    subscription: Option<Subscription>,
    cancelling: bool,
}

#[derive(Properties, Clone, PartialEq)]
pub struct JobViewProps {
    pub id: i32,
    /// the job is over (done, failed or cancelled), `true` when it is done
    #[prop_or_default]
    pub on_finished: Callback<bool>,
}

pub enum JobMessage {
    Loaded(Job),
    Error(FrontendError),
    /// the server answered without the job
    Lost,
    Cancel,
}

impl Component for JobView {
    type Message = JobMessage;
    type Properties = JobViewProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let variables = JobEventsVariables {
            id: ctx.props().id,
            after: Some(0),
        };
        let subscription = watch_data(ctx.link(), JobEvents::build(variables), move |answer| {
            scope.send_message(match answer {
                Ok(JobEvents { job: Some(job) }) => JobMessage::Loaded(job),
                // the backend restarted and forgot it
                Ok(JobEvents { job: None }) => JobMessage::Lost,
                Err(error) => JobMessage::Error(error),
            })
        });
        JobView {
            job: None,
            error: None,
            lost: false,
            subscription: Some(subscription),
            cancelling: false,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            JobMessage::Loaded(mut loaded) => {
                if let Some(job) = self.job.take() {
                    // after the connection came back the subscription starts over: only the new
                    let next = job.events.last().map_or(0, |last| last.index + 1);
                    let mut events = job.events;
                    events.extend(
                        loaded
                            .events
                            .into_iter()
                            .filter(|event| event.index >= next),
                    );
                    loaded.events = events;
                }
                if loaded.state != JobState::Running {
                    self.subscription = None;
                    ctx.props().on_finished.emit(loaded.state == JobState::Done);
                }
                self.job = Some(loaded);
                self.error = None;
            }
            JobMessage::Error(error) => self.error = Some(error),
            JobMessage::Lost => {
                self.subscription = None;
                self.lost = true;
                self.error = None;
                ctx.props().on_finished.emit(false);
            }
            JobMessage::Cancel => {
                self.cancelling = true;
                let scope = ctx.link().clone();
                let id = ctx.props().id;
                spawn_local(async move {
                    let cancel = CancelJob::build(CancelJobVariables { id });
                    if let Err(error) = request(scope.clone(), cancel).await {
                        scope.send_message(JobMessage::Error(error));
                    }
                });
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        // one line while the server is away or refuses the token (the note on top of the page
        // offers to log in again, `login_expired`), it is asked again
        let error = self.error.as_ref().map(|e| match e {
            FrontendError::Server {
                status: 401 | 403, ..
            } => html!(<p class="job-unreachable">{t::login_refused(&e.message())}</p>),
            e => html!(<p class="job-unreachable">{t::server_away(&e.message())}</p>),
        });
        let Some(job) = &self.job else {
            if self.lost {
                return html! {
                    <Alert inline=true title={t::LOST} r#type={AlertType::Warning}>
                        <p>{t::LOST_TEXT}{t::LOST_FALLBACK}</p>
                    </Alert>
                };
            }
            return html!(<>{error}<Spinner size={SpinnerSize::Md}/></>);
        };
        let fallback = matches!(job.kind, JobKind::Apply | JobKind::Update);
        let lost = self
            .lost
            .then(|| html!(<p>{t::LOST_TEXT}{if fallback { t::LOST_FALLBACK } else { "" }}</p>));
        let running = job.state == JobState::Running && !self.lost;
        let Title { text: title, kind } = if self.lost {
            Title::new(t::LOST, AlertType::Warning)
        } else {
            title(job)
        };
        html! {
            <Alert inline=true title={title} r#type={kind}>
                {error}
                {lost}
                if let Some(error) = &job.error { <p>{ problem(error) }</p> }
                if let Some(phase) = phase_line(job, running) { <p class="job-phase">{phase}</p> }
                <ul class="plain-list job-events">
                    { for items(&job.events) }
                </ul>
                if running {
                    <p>
                        <Spinner size={SpinnerSize::Md}/>{" "}
                        <Button
                            variant={ButtonVariant::Secondary}
                            label={if self.cancelling { t::CANCELLING } else { CANCEL }}
                            disabled={self.cancelling}
                            onclick={ctx.link().callback(|_| JobMessage::Cancel)}
                        />
                    </p>
                }
            </Alert>
        }
    }
}

/// A job's alert: its headline and how it reads.
struct Title {
    text: String,
    kind: AlertType,
}

impl Title {
    fn new(text: impl Into<String>, kind: AlertType) -> Self {
        Title {
            text: text.into(),
            kind,
        }
    }
}

fn title(job: &Job) -> Title {
    let what = match &job.kind {
        JobKind::Update => t::UPDATE,
        JobKind::Downgrade => t::DOWNGRADE,
        JobKind::Cleanup => t::CLEANUP,
        JobKind::Apply => t::APPLY,
        JobKind::Bootstrap => t::BOOTSTRAP,
        JobKind::Reboot => t::REBOOT,
        JobKind::PowerCycle => t::POWER_CYCLE,
        JobKind::Netinstall => t::NETINSTALL,
        JobKind::DeviceMode => t::DEVICE_MODE,
        JobKind::Repartition => t::REPARTITION,
        JobKind::BootPartition => t::BOOT_PARTITION,
        JobKind::NetboxWrite => t::NETBOX_WRITE,
        JobKind::NetboxUndo => t::NETBOX_UNDO,
        JobKind::SiteDiff => t::SITE_DIFF,
        JobKind::Rollout => t::ROLLOUT,
        JobKind::Other(other) => other,
    };
    let events = || job.events.iter().map(|event| &event.event);
    if job.state == JobState::Done {
        let nothing = |e: &Event| matches!(e, Event::ApplyPlanned(p) if p.script.trim().is_empty());
        if events().any(nothing) {
            return Title::new(t::NOTHING_TO_APPLY, AlertType::Success);
        }
        let incomplete = events().any(|e| match e {
            Event::ApplyRunning(running) => running.error.is_some(),
            Event::ApplyStarted(started) => started.error.is_some(),
            Event::ApplyChecked(checked) => {
                checked.error.is_some() || !checked.remaining.trim().is_empty()
            }
            Event::FallbackLeft(_) | Event::FallbackFired(_) => true,
            Event::ScriptProgress(progress) => progress.error.is_some() || !progress.done,
            _ => false,
        });
        if incomplete {
            return Title::new(t::NOT_ALL_APPLIED, AlertType::Warning);
        }
        if events().any(|e| matches!(e, Event::WwwCertificateStale(_))) {
            return Title::new(t::APPLIED_WEBFIG_NEEDS_REBOOT, AlertType::Warning);
        }
        if events().any(|e| matches!(e, Event::ApplyChecked(_))) {
            return Title::new(t::APPLIED, AlertType::Success);
        }
        if let Some(address) = events().find_map(|e| match e {
            Event::SetupDone(done) => Some(&done.address),
            _ => None,
        }) {
            return Title::new(t::set_up(address), AlertType::Success);
        }
    }
    match &job.state {
        JobState::Running => Title::new(t::running(what), AlertType::Info),
        JobState::Done => {
            let update = events().find_map(|event| match event {
                Event::UpdateDone(done) => Some(t::Versions {
                    from: &done.from,
                    to: &done.to,
                }),
                Event::Downgraded(done) => Some(t::Versions {
                    from: &done.from,
                    to: &done.to,
                }),
                _ => None,
            });
            Title::new(t::done(what, update), AlertType::Success)
        }
        JobState::Failed => Title::new(t::failed(what), AlertType::Danger),
        JobState::Cancelled => Title::new(t::cancelled(what), AlertType::Warning),
        JobState::Other(other) => Title::new(t::other_state(what, other), AlertType::Warning),
    }
}

/// Whether a device whose update is in `state` is offline: it reboots.
pub fn reboots(state: &UpdateState) -> bool {
    matches!(
        state,
        UpdateState::Rebooting | UpdateState::RebootingFirmware
    )
}

/// The state the job is in while it runs, or ended in when it didn't get through; nothing
/// once done (its last state says nothing then).
fn phase_line(job: &Job, running: bool) -> Option<String> {
    use t::phase as p;
    if job.state == JobState::Done {
        return None;
    }
    let state = job_phase::phase(job.phase.as_ref()?)?;
    Some(if running {
        p::running(&state)
    } else {
        p::ended(&state)
    })
}

/// `m:ss` since the start of the job.
fn elapsed(nanos: u64) -> String {
    let seconds = nanos / 1_000_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// An error the job or one of its events reports.
fn problem(problem: &ErrorInfo) -> String {
    ServerProblem::from(problem).text()
}

/// whole seconds
fn seconds(nanos: u64) -> u64 {
    nanos / 1_000_000_000
}

fn script(title: &str, script: &str) -> Html {
    html! {<>
        { title.to_string() }
        <CodeBlock><CodeBlockCode>{ script.to_string() }</CodeBlockCode></CodeBlock>
    </>}
}

/// One entry per event, consecutive console output in one.
fn items(events: &[Logged]) -> Vec<Html> {
    // the lines the marks of the script count
    let planned = events.iter().rev().find_map(|event| match &event.event {
        Event::ApplyPlanned(planned) => Some(planned.script.as_str()),
        _ => None,
    });
    let mut items = Vec::new();
    let mut at = 0;
    while at < events.len() {
        let event = &events[at];
        let content = if let Event::ConsoleOutput(_) = event.event {
            let mut text = String::new();
            while let Some(Event::ConsoleOutput(output)) = events.get(at).map(|e| &e.event) {
                text.push_str(&output.text);
                at += 1;
            }
            console(&text)
        } else {
            at += 1;
            match &event.event {
                Event::ScriptProgress(progress) => script_progress(progress, planned),
                _ => describe(event),
            }
        };
        items.push(html!(<li>
            <span class="job-time">{ elapsed(event.at) }</span>
            <div>{ content }</div>
        </li>));
    }
    items
}

/// How far the script got: what it says, the lines it stopped at or lost the provisioner
/// after (with the two before, from `planned`), and the marks as the device has them.
fn script_progress(progress: &ScriptProgress, planned: Option<&str>) -> Html {
    let line_numbers = |lines: &[i32]| lines.iter().map(|&line| line as u32).collect::<Vec<_>>();
    let (lost, back) = (line_numbers(&progress.lost), line_numbers(&progress.back));
    let lines = t::event::script_progress(t::event::Progress {
        lines: progress.lines as u32,
        section: progress.section.map(|s| s as u32),
        done: progress.done,
        error: progress
            .error_line
            .zip(progress.error.as_deref())
            .filter(|_| !progress.rejected)
            .map(|(line, error)| t::event::ScriptError {
                line: line as u32,
                error,
            }),
        rejected: progress
            .error
            .as_deref()
            .filter(|_| progress.rejected)
            .map(|error| t::event::Rejected {
                line: progress.error_line.map(|line| line as u32),
                error,
            }),
        probe: progress.probe.as_deref().map(|address| t::event::Probe {
            address,
            answered_before: progress.probe_answered,
        }),
        lost: &lost,
        back: &back,
        rearmed: progress.rearmed.map(seconds),
        after_fallback: progress.after_fallback,
    });
    let at: Vec<i32> = progress
        .error_line
        .iter()
        .chain(&progress.lost)
        .copied()
        .collect();
    let shown = planned.map(|planned| {
        let script: Vec<&str> = planned.lines().collect();
        at.iter()
            .map(|&line| {
                let from = (line - 2).max(1);
                (from..=line)
                    .filter_map(|n| {
                        script
                            .get(n as usize - 1)
                            .map(|text| format!("{n:>4}  {text}"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n…\n")
    });
    html! {<>
        { for lines.into_iter().map(|line| html!(<p>{ line }</p>)) }
        if let Some(shown) = shown.filter(|shown| !shown.is_empty()) {
            <CodeBlock><CodeBlockCode>{ shown }</CodeBlockCode></CodeBlock>
        }
        <details>
            <summary>{ t::event::MARKS }</summary>
            <pre>{ progress.marks.clone() }</pre>
        </details>
    </>}
}

/// Scrolled to its end, where new output comes (`column-reverse` in `local.css`).
fn console(text: &str) -> Html {
    html!(<div class="job-console"><pre>{ text.to_string() }</pre></div>)
}

/// The words for what a watchdog watches; each event has its own type for it.
macro_rules! watching {
    ($watching:expr) => {{
        let ports = $watching
            .poe_pings
            .iter()
            .map(|ping| e::PingedPort {
                port: &ping.port,
                address: &ping.address,
            })
            .collect::<Vec<_>>();
        e::watching($watching.watch_address.as_deref(), &ports)
    }};
}

fn describe(event: &Logged) -> Html {
    use t::event as e;
    let text = match &event.event {
        // one this page doesn't know yet; a site's job (`components::site::site_diff`) is never on
        // a device's page
        Event::Unknown => e::UNKNOWN.into(),
        Event::ApplyPlanned(planned) if planned.script.trim().is_empty() => e::NOTHING_TO_DO.into(),
        Event::ApplyPlanned(planned) => return script(t::SCRIPT, &planned.script),
        Event::FallbackArmed(armed) => e::fallback_armed(
            seconds(armed.delay),
            armed.window.map(seconds),
            armed.radio_wait.map(seconds),
        ),
        Event::FallbackUnavailable(unavailable) => {
            e::fallback_unavailable(device_mode::name(&unavailable.device_mode))
        }
        Event::ApplyRunning(running) => match &running.error {
            Some(error) => e::script_not_started(&problem(error)),
            None => e::script_running(seconds(running.timeout)),
        },
        Event::FallbackFired(fired) => e::fallback_fired(seconds(fired.after)),
        // with the script's lines, in `items`
        Event::ScriptProgress(_) => String::new(),
        Event::ApplyChecked(checked) => match &checked.error {
            Some(error) => e::not_checked(&problem(error)),
            None if checked.remaining.trim().is_empty() => e::IN_LINE.into(),
            None => return script(t::REMAINING, &checked.remaining),
        },
        Event::FallbackStopped(_) => e::FALLBACK_STOPPED.into(),
        Event::FallbackLeft(left) => e::fallback_left(
            match &left.reason {
                FallbackLeftReason::Cancelled => e::FallbackLeft::Cancelled,
                FallbackLeftReason::NotReached => e::FallbackLeft::NotReached,
                FallbackLeftReason::NotStopped => {
                    e::FallbackLeft::NotStopped(left.error.as_ref().map(problem))
                }
                FallbackLeftReason::NotApplied => e::FallbackLeft::NotApplied,
                FallbackLeftReason::Due => e::FallbackLeft::Due,
                FallbackLeftReason::BatchIncomplete => e::FallbackLeft::BatchIncomplete,
                FallbackLeftReason::NoInternet => e::FallbackLeft::NoInternet,
                FallbackLeftReason::OspfMissing => e::FallbackLeft::OspfMissing,
                FallbackLeftReason::BgpMissing => e::FallbackLeft::BgpMissing,
                FallbackLeftReason::Other(other) => e::FallbackLeft::Other(other),
            },
            seconds(left.fires_in),
        ),
        Event::SetupStarted(setup) => {
            e::setup_started(&setup.neighbor, &setup.neighbor_port, &setup.macs)
        }
        Event::ConsoleOutput(output) => return console(&output.text),
        Event::WaitingForApi(wait) => e::waiting_for_api(seconds(wait.timeout), &wait.address),
        Event::SetupDone(done) => e::setup_done(&done.address),
        Event::BatchApply(batch) => e::batch_apply(&batch.devices),
        Event::BatchStopped(stopped) => e::batch_stopped(&stopped.device),
        Event::BatchIncomplete(incomplete) => e::batch_incomplete(
            &incomplete.devices,
            &incomplete.not_applied,
            &incomplete.no_internet,
            &incomplete.ospf_missing,
            &incomplete.bgp_missing,
            &incomplete.cut_off,
        ),
        Event::BystandersWatched(watched) => {
            e::bystanders_watched(&watched.watched, &watched.not_answering)
        }
        Event::InternetChecked(checked) => {
            e::internet_checked(checked.v4, checked.v6, checked.after_script)
        }
        Event::ApplyWritten(written) => e::apply_written(seconds(written.lead)),
        Event::ApplyStarted(started) => match &started.error {
            Some(error) => e::apply_not_started(&problem(error)),
            None => e::apply_started(seconds(started.starts_in)),
        },
        Event::RadiosReprovisioned(radios) => match &radios.error {
            None => e::radios_reprovisioned(radios.count.into(), radios.table.table()),
            Some(error) => e::radios_not_reprovisioned(radios.table.table(), &problem(error)),
        },
        Event::WwwCertificateInstalled(installed) => match (&installed.error, &installed.name) {
            (Some(error), _) => e::www_certificate_not_installed(&problem(error)),
            (None, name) => e::www_certificate_installed(
                name.as_deref().unwrap_or_default(),
                installed.days.into(),
            ),
        },
        Event::WwwCertificateStale(stale) => e::www_certificate_stale(&stale.certificate),
        Event::PasswordSet(set) => match &set.error {
            None => e::password_set(&set.user),
            Some(error) => e::password_not_set(&set.user, &problem(error)),
        },
        Event::Connecting(connecting) => e::connecting(&connecting.device),
        Event::ConnectionRetried(retried) => e::connection_retried(
            match retried.step {
                RetryStep::Connect => e::RETRY_CONNECT,
                RetryStep::Session => e::RETRY_SESSION,
                RetryStep::ReadState => e::RETRY_READ_STATE,
                RetryStep::Upload => e::RETRY_UPLOAD,
                RetryStep::Other => e::RETRY_OTHER,
            },
            retried.attempt,
            retried.tries,
            &retried.cause,
        ),
        Event::Connected(connected) => e::connected(
            &connected.device,
            &connected.address,
            connected.neighbor.as_deref(),
            &connected.identity,
            connected.same_name,
        ),
        Event::UpdateTarget(target) => e::update_target(&target.version, target.channel.as_deref()),
        Event::WatchdogNotSet(not_set) => e::watchdog_not_set(&not_set.device),
        Event::PoeChain(chain) => e::poe_chain(&chain.suppliers, &chain.consumers),
        Event::WaitingForDevice(wait) => match &wait.reason {
            DeviceWait::SupplierRebooting => e::waiting_for_supplier(&wait.device),
            DeviceWait::ConsumerUpdating => e::waiting_for_consumer(&wait.device),
            DeviceWait::BehindRebooting => e::waiting_behind_rebooting(&wait.device),
            DeviceWait::BehindUpdating => e::waiting_for_behind(&wait.device),
            DeviceWait::Other(other) => e::waiting_for(&wait.device, other),
        },
        Event::UpdateStart(start) => {
            e::update_start(&start.version, &start.architecture, &start.packages)
        }
        Event::UpdateStepPlanned(step) => {
            e::update_step(&step.version, &step.files, &step.uninstall)
        }
        Event::SshPasswordLogin(ssh) if ssh.restored => e::ssh_restored(&ssh.setting, &ssh.value),
        Event::SshPasswordLogin(ssh) => e::ssh_for_upload(&ssh.setting, &ssh.value),
        Event::PackageDownloaded(package) => e::downloaded(&package.file, package.bytes.0),
        Event::PackageUploading(package) => {
            e::uploading(&package.file, package.bytes.0, package.total.0)
        }
        Event::PackageUploaded(package) => e::uploaded(&package.file),
        Event::Reboot(reboot) => e::reboot(
            match &reboot.reason {
                RebootReason::Packages => e::Reboot::Packages,
                RebootReason::Firmware => e::Reboot::Firmware,
                RebootReason::Requested => e::Reboot::Requested,
                RebootReason::DeviceMode => e::Reboot::DeviceMode,
                RebootReason::Repartition => e::Reboot::Repartition,
                RebootReason::Partition => e::Reboot::Partition,
                RebootReason::Downgrade => e::Reboot::Downgrade,
                RebootReason::ApplyFallback => e::Reboot::ApplyFallback,
                RebootReason::Other(other) => e::Reboot::Other(other),
            },
            reboot.timeout / 60_000_000_000,
        ),
        Event::RouterOsRunning(running) => e::routeros_running(&running.version),
        Event::FirmwareUpgrade(firmware) if firmware.running => {
            e::firmware_running(&firmware.upgrade)
        }
        Event::FirmwareUpgrade(firmware) => {
            e::firmware_upgrade(&firmware.current, &firmware.upgrade)
        }
        Event::UpdateDone(done) => e::update_done(&done.from, &done.to),
        Event::Downgraded(done) => e::downgraded(&done.from, &done.to),
        Event::LeftoverCleared(cleared) => e::leftover_cleared({
            use LeftoverAction as A;
            match &cleared.action {
                A::StopApplyFallback => e::Cleared::StopApplyFallback,
                A::ApplyFallbackNow => e::Cleared::ApplyFallbackNow,
                A::StopUpdateFallback => e::Cleared::StopUpdateFallback,
                A::RestoreWatchdogs => e::Cleared::RestoreWatchdogs,
                A::RemovePackages => e::Cleared::RemovePackages,
                A::TakeAwayNetinstall => e::Cleared::TakeAwayNetinstall,
                A::Other(other) => e::Cleared::Other(other),
            }
        }),
        Event::DeviceModeConfirm(confirm) => e::device_mode_confirm(
            &device_mode::features(confirm.changes.iter().map(|c| (&c.feature, &c.reason))),
            confirm.timeout / 60_000_000_000,
        ),
        Event::PowerCycled(cycled) => e::power_cycled(
            &cycled.supplier,
            &cycled.port,
            &cycled.device,
            cycled.seconds.into(),
        ),
        Event::NetinstallPrepared(prepared) => e::netinstall_prepared(
            &prepared.neighbor,
            &prepared.port,
            prepared.vni,
            &prepared.local,
            &prepared.remote,
            &prepared.version,
            prepared.poe_ping_off,
        ),
        Event::NetinstallRebooting(rebooting) => e::netinstall_rebooting(
            rebooting.method == NetinstallReboot::PowerCycle,
            seconds(rebooting.wait) / 60,
        ),
        Event::NetinstallHeard(heard) => e::netinstall_heard(&heard.mac, &heard.kind),
        Event::NetinstallBooting(booting) => e::netinstall_booting(
            &booting.mac,
            booting.vendor_class.as_deref(),
            booting.architecture.map(|arch| match arch {
                BootArch::Mipsbe => "mipsbe",
                BootArch::Mmips => "mmips",
                BootArch::Arm => "arm",
                BootArch::Arm64 => "arm64",
                BootArch::Tile => "tile",
                BootArch::Other => "?",
            }),
            booting.answered,
        ),
        Event::NetinstallTransfer(transfer) => e::netinstall_transfer(
            &transfer.file,
            transfer.tftp,
            match transfer.state {
                NetinstallTransferState::Started => e::Transfer::Started,
                NetinstallTransferState::Running => e::Transfer::Running,
                NetinstallTransferState::Done => e::Transfer::Done,
                NetinstallTransferState::GaveUp => e::Transfer::GaveUp,
                NetinstallTransferState::Refused => e::Transfer::Refused,
                NetinstallTransferState::Other => e::Transfer::Other,
            },
            transfer.bytes.0,
            transfer.size.0,
            transfer.block_size,
            transfer.resent,
        ),
        Event::NetinstallDiscovered(found) => e::netinstall_discovered(
            &found.mac,
            &found.board,
            &found.architecture,
            &found.kernel,
            &found.software_id,
            found.storage.map(|storage| storage.0),
        ),
        Event::NetinstallUnexpected(unexpected) => e::netinstall_unexpected(&unexpected.what),
        Event::NetinstallOffline(offline) => {
            e::netinstall_offline(&offline.version, &offline.reason)
        }
        Event::NetinstallTraffic(traffic) => e::netinstall_traffic(
            traffic.received.0,
            traffic.sent.0,
            traffic.foreign.0,
            traffic.after_install,
            traffic.captured,
        ),
        Event::NetinstallDone(done) => e::netinstall_done(&done.mac, &done.files),
        Event::NetinstallTornDown(torn) => {
            e::netinstall_torn_down(&torn.left, torn.error.as_ref().map(problem).as_deref())
        }
        Event::PartitionRunning(running) => e::partition_running(&running.name, &running.version),
        Event::PartitionSynced(synced) => match &synced.error {
            None => e::partition_synced(
                synced.partition.as_deref().unwrap_or_default(),
                synced.config_only,
            ),
            Some(error) => e::partition_not_synced(synced.partition.as_deref(), &problem(error)),
        },
        Event::UpdateFallbackArmed(armed) => {
            e::update_fallback_armed(&armed.partition, &armed.version, seconds(armed.delay) / 60)
        }
        Event::UpdateFallbackDisarmed(disarmed) => e::update_fallback_disarmed(&disarmed.partition),
        Event::UpdateWithoutFallback(without) => {
            e::update_without_fallback(without.partitions.into(), &without.neighbors)
        }
        Event::OspfNeighborsBack(back) => e::ospf_neighbors_back(&back.neighbors),
        Event::WatchdogSuspended(suspended) => e::watchdog_suspended(
            &suspended.device,
            &watching!(suspended.watching),
            seconds(suspended.safety_net) / 60,
        ),
        Event::WatchdogRestored(restored) => {
            e::watchdog_restored(&restored.device, &watching!(restored.watching))
        }
        Event::WatchdogNotRestored(failed) => e::watchdog_not_restored(
            &failed.device,
            &watching!(failed.watching),
            &problem(&failed.error),
        ),
        Event::WatchdogLeft(left) => e::watchdog_left(&left.device, &problem(&left.error)),
        Event::JournalNotWritten(failed) => e::journal_not_written(&problem(&failed.error)),
        Event::WatchdogKept(kept) => e::watchdog_kept(
            &kept.device,
            &watching!(kept.watching),
            seconds(kept.safety_net) / 60,
        ),
        Event::WatchdogStillHeld(held) => e::watchdog_still_held(&held.device, held.others),
        Event::Resumed(resumed) => e::resumed(seconds(resumed.after)),
        Event::NetboxWritten(written) if written.deleted => e::netbox_deleted(&written.display),
        Event::NetboxWritten(written) if written.changes.is_empty() => {
            e::netbox_created(&written.display, &written.path)
        }
        Event::NetboxWritten(written) => e::netbox_changed(
            &written.display,
            written
                .changes
                .iter()
                .map(|c| (c.field.as_str(), c.value.as_deref(), c.previous.as_deref())),
        ),
        Event::NetboxUndone(undone) if undone.deleted => e::netbox_deleted(&undone.display),
        Event::NetboxUndone(undone) if undone.recreated => {
            e::netbox_recreated(&undone.display, &undone.path)
        }
        Event::NetboxUndone(undone) => e::netbox_restored(&undone.display),
        Event::RepartitionStarted(started) => {
            e::repartition_started(started.count.into(), started.files.into())
        }
        Event::Repartitioned(done) => e::repartitioned(
            &done
                .partitions
                .iter()
                .map(|p| device::partition(&p.name, &p.version, p.size_mib, false, p.running))
                .collect::<Vec<_>>(),
            &done.missing_files,
        ),
        Event::DeviceModeChanged(changed) => e::device_mode_changed(&device_mode::features(
            changed.changes.iter().map(|c| (&c.feature, &c.reason)),
        )),
    };
    html!({ text })
}
