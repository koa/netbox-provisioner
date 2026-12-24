//! Scope: Applying several devices together with one fallback for all; not applying one device
//! (`ros::apply`).
//!
//! Applying the config to several devices together, with one fallback for all of them: the
//! two ends of a radio link only work again with both changed, and the far one is often only
//! reached across the link. A single apply would take the far end's fallback away once it is
//! reached, or leave the near end changed while the far end goes back.
//!
//! Step by step, each step on all devices at once, the next only once all are through:
//! planning, then the fallback and the script on each device ([`fallback_delay`]: all firing
//! at one moment), then starting the scripts. Each script first waits [`LEAD`], time enough
//! to start all the others before the first changes cut a connection (started one after the
//! other without waiting, the first end of the 60 GHz link cut the way to the second before
//! its script could start); one that doesn't start leaves its device not in line, so all go
//! back (started scripts aren't stopped). Only once every device is
//! reached again and in line are the fallbacks taken away; if one isn't, none is, and all go
//! back to the config from before together (the operator asked for that: a half changed link
//! can't be repaired from afar; reached over another way but not in line counts as not
//! through, lab-w60-b was). A problem before the scripts start stops the batch with nothing
//! applied; cancelling any of its jobs cancels all.
//!
//! Devices outside the batch that may be cut off by it (`Bystander`: in the automatic rollout
//! every other device of its sites, by hand those behind the members in the management tree)
//! are looked at before the scripts; those answering then have to answer again once every
//! member is in line, or all go back (`BatchIncomplete.cut_off`): a change on the way to a
//! device without changes of its own was seen as a success before, and the device stayed away.
//!
//! A device whose plan changes a radio suspends its ping watchdog and those depending on it
//! before the fallbacks (`radio_hold`), and restores them once all are through or nothing is
//! applied; while the fallbacks may still fire they stay suspended.
use crate::{
    Error,
    config::CONFIG,
    device::connect_for_job,
    device::ospf_auth::{self, Decision, ExpectedNeighbors, MemberRead},
    device::ros::apply::PlanRead,
    device::{
        AccessibleDevice,
        access::Session,
        bootstrap,
        internet::{self, InternetChecked, InternetReached},
        radio_hold::RadioHold,
        ros::{
            apply::{
                APPLY_TIMEOUT, ApplyStarted, FALLBACK_MARGIN, FallbackLeftReason, PlannedApply,
                SCRIPT_LIMIT, ScriptProgress, WrittenScript, arm_fallback_on, emit_checked,
                fallback_left, fallback_window, look_on, remove_script, script_running,
                start_script, write_script,
            },
            fallback::{Pending, Rearmed},
            progress::Progress,
            script::Script,
        },
    },
    device_state::{ApplyState, JobPhase},
    error_info::ErrorInfo,
    job::Log,
    lock::LockAnyway,
    saved_job::{self, SavedApply, SavedBatch, SavedJob, SavedWork, ScriptRun},
    topology::{
        DeviceId,
        access::{AccessTopology, DeviceTarget, device::DeviceAccess},
    },
};
use async_graphql::{SimpleObject, futures_util::future::join_all};
use log::info;
use std::time::Instant;
use std::{
    collections::{BTreeSet, HashMap},
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tokio::time::sleep;

/// The devices of the batch.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct BatchApply {
    pub devices: Box<[Box<str>]>,
}

/// The batch stopped before any script started: `device` failed (its own job says why); the
/// fallbacks and scripts set by then are taken away.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct BatchStopped {
    pub device: Box<str>,
}

/// After the scripts, `devices` weren't reached, `not_applied` not in line, `no_internet`
/// didn't reach the internet over IPv4 and IPv6 (where the batch needs it), `ospf_missing`
/// didn't see a neighbor of a segment whose OSPF credentials the batch moved and `bgp_missing`
/// a BGP session it had before (`device::bgp_back`): no fallback is taken away, every device
/// of the batch loads its config from before.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct BatchIncomplete {
    pub devices: Box<[Box<str>]>,
    pub not_applied: Box<[Box<str>]>,
    pub no_internet: Box<[Box<str>]>,
    pub ospf_missing: Box<[Box<str>]>,
    pub bgp_missing: Box<[Box<str>]>,
    /// devices outside the batch answering before it and not after
    pub cut_off: Box<[Box<str>]>,
}

/// The devices outside the batch it looks at after the scripts (`watched`: they answered
/// before), and those it leaves out, not answering before.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct BystandersWatched {
    pub watched: Box<[Box<str>]>,
    pub not_answering: Box<[Box<str>]>,
}

/// How many bystanders are looked at at once: they share the way through the management proxy.
const BYSTANDERS_AT_ONCE: usize = 4;
/// How long a look at a bystander may take.
const BYSTANDER_TIMEOUT: Duration = Duration::from_secs(25);

/// A device outside the batch that has to answer after the scripts as it did before them.
pub(crate) trait Bystander: Send + Sync {
    fn name(&self) -> &str;
    /// Whether the provisioner logs in to it anew, within [`BYSTANDER_TIMEOUT`].
    fn answers(&self) -> impl Future<Output = bool> + Send;
}

impl Bystander for DeviceAccess {
    fn name(&self) -> &str {
        DeviceAccess::name(self)
    }
    async fn answers(&self) -> bool {
        tokio::time::timeout(BYSTANDER_TIMEOUT, async {
            let link = self.connect(DeviceTarget::default()).await.ok()??;
            link.connect_again().await.ok()
        })
        .await
        .ok()
        .flatten()
        .is_some()
    }
}

/// Which of `bystanders` answer, [`BYSTANDERS_AT_ONCE`] at a time.
async fn answering<B: Bystander>(bystanders: &[&B]) -> Vec<bool> {
    let permits = tokio::sync::Semaphore::new(BYSTANDERS_AT_ONCE);
    join_all(bystanders.iter().map(|bystander| async {
        let _permit = permits.acquire().await;
        bystander.answers().await
    }))
    .await
}

/// How long setting up the fallback and leaving the script on a device may take.
const PREPARE_TIME: Duration = Duration::from_secs(40);
/// How long each script waits once started, before it applies: starting all and seeing them
/// run takes less.
const LEAD: Duration = Duration::from_secs(15);
/// How long starting a script and seeing it run may take, within [`LEAD`].
const START_TIME: Duration = Duration::from_secs(10);

/// The fallback delay of a batch: the single apply's after the scripts start; longer by the
/// time a radio takes to come back when one of them changes one. Each script brings its
/// fallback forward to the window at its end.
fn fallback_delay() -> Duration {
    SCRIPT_LIMIT + CONFIG.apply_fallback() + PREPARE_TIME + LEAD
}

/// What the batch does with a device once its script runs ([`watch`]): one it started
/// ([`Linked`]), one going on after a restart ([`Rejoined`]) or, in the tests, a stand-in.
pub(crate) trait Watched: Send + Sync {
    /// Restores what [`Applying::hold`] suspended once the fallback won't fire (`back`), else
    /// leaves it to the scheduler entries.
    fn release(&self, back: bool, log: &Log) -> impl Future<Output = ()> + Send;
    /// What is left once the script is through (`ScriptProgress`) and the device in line, or
    /// once `settled` passed; `None` while not, or not reached.
    fn check(&self, settled: Instant)
    -> impl Future<Output = Option<Result<Script, Error>>> + Send;
    /// Where the fallback stood at the last check that reached the device, and when that was.
    fn pending(&self) -> Option<PendingSeen>;
    /// A last look at a device [`Self::check`] never found in line.
    fn last_look(&self) -> impl Future<Output = Result<Script, Error>> + Send;
    /// What of the internet the device reaches after its script; `None` not reached.
    fn internet_after(&self) -> impl Future<Output = Option<InternetReached>> + Send;
    /// Whether the neighbors of the OSPF segments the plan moved are back after its script
    /// (`Full` or `2-Way`, v2 and v3); `None` not reached. Without such a segment, `true`.
    fn ospf_back(&self) -> impl Future<Output = Option<bool>> + Send {
        std::future::ready(Some(true))
    }
    /// Whether the BGP sessions it had before, of connections it keeps, are up again
    /// (`device::bgp_back`); `None` not reached. Without one, `true`.
    fn bgp_back(&self) -> impl Future<Output = Option<bool>> + Send {
        std::future::ready(Some(true))
    }
    /// Takes the fallback away (`FallbackStopped`, or `FallbackLeft`).
    fn stop(
        &self,
        fires: Instant,
        delay: Duration,
        log: &Log,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    /// What follows the apply (a controller provisions its CAPs' radios again).
    fn after(&self, log: &Log) -> impl Future<Output = Result<(), Error>> + Send;
    /// The other partition follows (`PartitionSynced`), once all are in line and released.
    fn sync_partition(&self, _log: &Log) -> impl Future<Output = ()> + Send {
        std::future::ready(())
    }
}

/// A device of the batch before its plan ([`run`]): one reached over the provisioner's
/// connection ([`Linked`]) or, in the tests, a stand-in.
pub(crate) trait Planning {
    type Read: Reading;
    /// Connects and reads what the plan needs, the OSPF segments' neighbors too.
    fn read(self, log: &Log) -> impl Future<Output = Result<Self::Read, Error>> + Send;
}

/// A device of the batch once read: what the decision over the batch's OSPF segments needs
/// (`ospf_auth::decide`), then its plan with the decision.
pub(crate) trait Reading: Send {
    type Planned: Applying;
    /// None without `ospf_auth`, or in the tests.
    fn ospf(&self) -> Option<&MemberRead>;
    /// Plans the diff with the batch's decision on the device's segments (`ApplyPlanned`);
    /// `None` when there is nothing to do.
    fn plan(self, ospf: Decision, log: &Log) -> Result<Option<Self::Planned>, Error>;
}

/// The steps of one device's apply after its plan, as the batch runs them ([`run`]).
pub(crate) trait Applying: Watched {
    /// How much longer the fallback waits for a radio the plan changes, if it does.
    fn radio_wait(&self) -> Option<Duration>;
    /// What of the internet the device reaches before anything is applied.
    fn internet_before(&self) -> impl Future<Output = InternetReached> + Send;
    /// Suspends the watchdogs a radio the plan changes may set off (`radio_hold`); nothing
    /// without one.
    fn hold(&mut self, log: &Log) -> impl Future<Output = Result<(), Error>> + Send;
    /// Sets up the fallback, firing in `delay`, `radio_wait` of it for a radio, or `window`
    /// after the script's end (`FallbackArmed`); `false` where the device mode doesn't allow
    /// one (`FallbackUnavailable`).
    fn arm(
        &self,
        delay: Duration,
        window: Duration,
        radio_wait: Option<Duration>,
        log: &Log,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Leaves the script on the device, applying `lead` after it starts and bringing the
    /// fallback forward to `rearm` at its end (`ApplyWritten`).
    fn write(
        &self,
        lead: Duration,
        rearm: Option<Duration>,
        log: &Log,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    /// Starts the script; `true` once it runs.
    fn start(&self) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Whether the started script runs (by now).
    fn running(&self) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Takes the script away before it is started (also one never written).
    fn remove(&self) -> impl Future<Output = Result<(), Error>> + Send;
    /// Hands what going on after a restart needs to `log` ([`Log::keep`]), once the script
    /// is started: with its fallback (`fallback`) firing at `fires`, in `batch`.
    fn keep(&self, _fallback: bool, _fires: Instant, _batch: &SavedBatch, _log: &Log) {}
}

/// A device of the batch, reached the way every job reaches it.
pub(crate) struct Linked {
    device: DeviceAccess,
    /// the devices of the batch, which hold their own watchdogs
    batch: Arc<BTreeSet<DeviceId>>,
    /// the devices whose watchdogs a member holds already
    claimed: Arc<Mutex<BTreeSet<DeviceId>>>,
}

/// A planned device of the batch: its connection, the plan, and a second connection for the
/// steps up to starting the script, opened with the first (no login between the steps).
pub(crate) struct Reached {
    device: DeviceAccess,
    batch: Arc<BTreeSet<DeviceId>>,
    claimed: Arc<Mutex<BTreeSet<DeviceId>>>,
    link: AccessibleDevice,
    planned: PlannedApply,
    control: Session,
    /// the neighbors of the OSPF segments the plan moved, to be back after the script
    expected: Box<[ExpectedNeighbors]>,
    /// the BGP connections with a session up before that the plan keeps, to be up after
    bgp_expected: Box<[Box<str>]>,
    hold: Mutex<Option<RadioHold>>,
    /// the run of the script, to read its marks
    run: Mutex<Option<WrittenScript>>,
    /// what the last check found
    seen: Mutex<Seen>,
    /// the device's job, for the marks found by a check
    log: Log,
}

/// Where a member's fallback stood ([`Planning::pending`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingSeen {
    pub pending: Pending,
    /// when the check that saw it reached the device
    pub at: Instant,
}

#[derive(Default)]
struct Seen {
    pending: Option<PendingSeen>,
    /// where the script brought the fallback forward
    rearmed: Option<Rearmed>,
    /// `ScriptProgress` emitted
    shown: bool,
}

/// A device of the batch read, its connections open (no login between the steps).
pub(crate) struct LinkedRead {
    linked: Linked,
    link: AccessibleDevice,
    read: PlanRead,
    control: Session,
    /// the BGP connections with a session up before the plan
    bgp_before: Box<[Box<str>]>,
}

impl Planning for Linked {
    type Read = LinkedRead;
    async fn read(self, log: &Log) -> Result<LinkedRead, Error> {
        let link = connect_for_job(&self.device, DeviceTarget::default(), log).await?;
        link.prepare_certificate(log).await?;
        let others = self
            .batch
            .iter()
            .filter(|id| **id != self.device.id())
            .filter_map(|id| self.device.topology().get_device_by_id(id))
            .flat_map(|member| crate::device::watchdog::addresses(&member))
            .collect();
        let read = link.read_plan(&others).await?;
        let control = link.connect_again().await?;
        let bgp_before = crate::device::bgp_back::established(&control).await?;
        Ok(LinkedRead {
            linked: self,
            link,
            read,
            control,
            bgp_before,
        })
    }
}

impl Reading for LinkedRead {
    type Planned = Reached;
    fn ospf(&self) -> Option<&MemberRead> {
        self.read.ospf.as_ref()
    }
    fn plan(self, ospf: Decision, log: &Log) -> Result<Option<Reached>, Error> {
        let expected = ospf.expected.clone();
        let planned = self.link.plan_from(self.read, ospf, log)?;
        if planned.is_empty() {
            return Ok(None);
        }
        let bgp_expected =
            crate::device::bgp_back::expected(&self.bgp_before, &planned.bgp_connections());
        Ok(Some(Reached {
            device: self.linked.device,
            batch: self.linked.batch,
            claimed: self.linked.claimed,
            link: self.link,
            planned,
            control: self.control,
            expected,
            bgp_expected,
            hold: Mutex::new(None),
            run: Mutex::new(None),
            seen: Mutex::new(Seen::default()),
            log: log.clone(),
        }))
    }
}

impl Applying for Reached {
    fn radio_wait(&self) -> Option<Duration> {
        self.planned.radio_wait()
    }
    async fn internet_before(&self) -> InternetReached {
        internet::reached(&self.control).await
    }
    async fn hold(&mut self, log: &Log) -> Result<(), Error> {
        if self.planned.radio_wait().is_some() {
            let (batch, claimed) = (&self.batch, &self.claimed);
            let hold = RadioHold::take(&self.link, &mut self.planned, batch, claimed, log).await?;
            *self.hold.lock_anyway() = Some(hold);
        }
        Ok(())
    }
    async fn arm(
        &self,
        delay: Duration,
        window: Duration,
        radio_wait: Option<Duration>,
        log: &Log,
    ) -> Result<bool, Error> {
        arm_fallback_on(&self.control, delay, window, radio_wait, log).await
    }
    async fn write(&self, lead: Duration, rearm: Option<Duration>, log: &Log) -> Result<(), Error> {
        let written = write_script(&self.control, &self.planned, lead, rearm, Some(log)).await?;
        log.wrote_script(&written.run);
        *self.run.lock_anyway() = Some(written);
        Ok(())
    }
    async fn start(&self) -> Result<bool, Error> {
        start_script(&self.control).await
    }
    async fn running(&self) -> Result<bool, Error> {
        script_running(&self.control).await
    }
    async fn remove(&self) -> Result<(), Error> {
        remove_script(&self.control).await
    }
    fn keep(&self, fallback: bool, fires: Instant, batch: &SavedBatch, log: &Log) {
        let (Some(written), Some(credentials)) =
            (self.run.lock_anyway().clone(), self.link.credentials_name())
        else {
            return;
        };
        let now = SystemTime::now();
        log.keep(SavedJob {
            device: self.device.id(),
            device_name: self.device.name().into(),
            site: self.device.site().map(|site| site.id()),
            saved_at: now,
            journal_entry: None,
            work: SavedWork::Apply {
                state: ApplyState::ScriptRunning,
                apply: Box::new(SavedApply {
                    credentials: Some(credentials.into()),
                    script: ScriptRun {
                        run: written.run,
                        log_after: written.log_after,
                        armed: fallback,
                        armed_at: saved_job::system_time(
                            fires.checked_sub(batch.delay).unwrap_or(fires),
                        ),
                        fires: saved_job::system_time(fires),
                        unmarked: now + APPLY_TIMEOUT,
                        reprovision: self.planned.reprovisioned().into(),
                        // the batch checks the sessions itself (`bgp_missing`)
                        bgp_expected: Box::default(),
                    },
                    hold: self.hold.lock_anyway().as_ref().map(RadioHold::saved),
                    batch: Some(batch.clone()),
                }),
            },
        });
    }
}

impl Watched for Reached {
    async fn release(&self, back: bool, log: &Log) {
        let hold = self.hold.lock_anyway().take();
        match hold {
            Some(hold) if back => hold.release(&self.link, log).await,
            Some(hold) => hold.leave(log),
            None => {}
        }
    }
    async fn check(&self, settled: Instant) -> Option<Result<Script, Error>> {
        let written = self.run.lock_anyway().clone()?;
        check_on(
            &self.link,
            &written.run,
            written.log_after,
            &self.seen,
            &self.log,
            settled,
        )
        .await
    }
    fn pending(&self) -> Option<PendingSeen> {
        self.seen.lock_anyway().pending
    }
    async fn last_look(&self) -> Result<Script, Error> {
        let written = self.run.lock_anyway().clone();
        last_look_on(&self.link, written.as_ref(), &self.seen, &self.log).await
    }
    async fn internet_after(&self) -> Option<InternetReached> {
        internet_on(&self.link).await
    }
    async fn ospf_back(&self) -> Option<bool> {
        if self.expected.is_empty() {
            return Some(true);
        }
        tokio::time::timeout(Duration::from_secs(25), async {
            let session = self.link.connect_again().await.ok()?;
            let neighbors = ospf_auth::read_neighbors(&session).await.ok()?;
            Some(ospf_auth::back(&self.expected, &neighbors))
        })
        .await
        .ok()
        .flatten()
    }
    async fn bgp_back(&self) -> Option<bool> {
        if self.bgp_expected.is_empty() {
            return Some(true);
        }
        tokio::time::timeout(Duration::from_secs(25), async {
            let session = self.link.connect_again().await.ok()?;
            let up = crate::device::bgp_back::established(&session).await.ok()?;
            Some(crate::device::bgp_back::back(&self.bgp_expected, &up))
        })
        .await
        .ok()
        .flatten()
    }
    async fn stop(&self, fires: Instant, delay: Duration, log: &Log) -> Result<(), Error> {
        let rearmed = self.seen.lock_anyway().rearmed;
        self.link.stop_fallback(fires, delay, rearmed, log).await
    }
    async fn after(&self, log: &Log) -> Result<(), Error> {
        self.link.after_apply(&self.planned, log).await
    }
    async fn sync_partition(&self, log: &Log) {
        self.link.sync_partition(log).await
    }
}

/// [`Watched::check`] of a device reached at `link`, its script's marks under `run`.
async fn check_on(
    link: &AccessibleDevice,
    run: &str,
    log_after: Option<u32>,
    seen: &Mutex<Seen>,
    log: &Log,
    settled: Instant,
) -> Option<Result<Script, Error>> {
    let look = tokio::time::timeout(Duration::from_secs(25), async {
        look_on(&link.connect_again().await?, run, log_after).await
    })
    .await
    .ok()?
    .ok()?;
    {
        let mut seen = seen.lock_anyway();
        seen.pending = Some(PendingSeen {
            pending: look.pending,
            at: Instant::now(),
        });
        if let Some(rearmed) = look.progress.as_ref().and_then(Progress::rearm) {
            seen.rearmed = Some(rearmed);
        }
    }
    // without marks (a file the device couldn't write) through once settled, as before them
    let through = match &look.progress {
        Some(progress) => progress.finished(),
        None => Instant::now() >= settled,
    };
    if !through {
        return None;
    }
    show(seen, log, look.progress.as_ref(), false);
    link.check_applied(settled).await
}

/// [`Watched::internet_after`] of a device reached at `link`: `None` when it can't be reached,
/// or the pings take longer than [`INTERNET_TIMEOUT`].
async fn internet_on(link: &AccessibleDevice) -> Option<InternetReached> {
    tokio::time::timeout(INTERNET_TIMEOUT, async {
        let session = link.connect_again().await.ok()?;
        Some(internet::reached(&session).await)
    })
    .await
    .ok()
    .flatten()
}

/// How long the pings to the internet may take after a script: each target has 10 s.
const INTERNET_TIMEOUT: Duration = Duration::from_secs(70);

/// [`Watched::last_look`] of a device reached at `link`.
async fn last_look_on(
    link: &AccessibleDevice,
    written: Option<&WrittenScript>,
    seen: &Mutex<Seen>,
    log: &Log,
) -> Result<Script, Error> {
    if let Some(written) = written
        && let Ok(raw) = link.connect_again().await
        && let Ok(look) = look_on(&raw, &written.run, written.log_after).await
    {
        show(
            seen,
            log,
            look.progress.as_ref(),
            look.pending == Pending::Gone,
        );
    }
    link.remaining_diff().await
}

/// The marks of the script (`ScriptProgress`), once.
fn show(seen: &Mutex<Seen>, log: &Log, progress: Option<&Progress>, after_fallback: bool) {
    let mut seen = seen.lock_anyway();
    if let Some(progress) = progress
        && !seen.shown
    {
        seen.shown = true;
        log.emit(ScriptProgress::of(progress, after_fallback));
    }
}

/// A device of a batch saved before a restart (`saved_job`): reached again once it answers,
/// its watchdogs held again then.
pub(crate) struct Rejoined {
    device: DeviceAccess,
    saved: SavedApply,
    link: tokio::sync::Mutex<Option<Arc<AccessibleDevice>>>,
    hold: Mutex<Option<RadioHold>>,
    seen: Mutex<Seen>,
    log: Log,
}

impl Rejoined {
    /// The connection, made now if there is none yet; quiet while the device doesn't answer
    /// (a batch looks every few seconds).
    async fn link(&self) -> Option<Arc<AccessibleDevice>> {
        let mut link = self.link.lock().await;
        if link.is_none() {
            let reached = self
                .device
                .connect(DeviceTarget::named(self.saved.credentials.clone()))
                .await
                .ok()
                .flatten()?;
            self.log.emit(reached.connected_device());
            if let Some(saved) = &self.saved.hold {
                *self.hold.lock_anyway() =
                    Some(RadioHold::resumed(&reached, saved, &self.log).await);
            }
            *link = Some(Arc::new(reached));
        }
        link.clone()
    }
}

impl Watched for Rejoined {
    async fn release(&self, back: bool, log: &Log) {
        let link = self.link.lock().await.clone();
        let hold = self.hold.lock_anyway().take();
        match (hold, link) {
            (Some(hold), Some(link)) if back => hold.release(&link, log).await,
            (Some(hold), _) => hold.leave(log),
            // never reached: what it held stays for the scheduler entries
            (None, None) => {
                if let Some(saved) = &self.saved.hold {
                    RadioHold::leave_saved(self.device.name(), saved, log);
                }
            }
            (None, Some(_)) => {}
        }
    }
    async fn check(&self, settled: Instant) -> Option<Result<Script, Error>> {
        let link = self.link().await?;
        check_on(
            &link,
            &self.saved.script.run,
            self.saved.script.log_after,
            &self.seen,
            &self.log,
            settled,
        )
        .await
    }
    fn pending(&self) -> Option<PendingSeen> {
        self.seen.lock_anyway().pending
    }
    async fn last_look(&self) -> Result<Script, Error> {
        match self.link().await {
            Some(link) => {
                let written = WrittenScript {
                    run: self.saved.script.run.clone(),
                    log_after: self.saved.script.log_after,
                };
                last_look_on(&link, Some(&written), &self.seen, &self.log).await
            }
            None => Err(Error::Timeout(
                bootstrap::reachable_address(&self.device).unwrap_or(IpAddr::from([0u8; 4])),
            )),
        }
    }
    async fn internet_after(&self) -> Option<InternetReached> {
        internet_on(&*self.link().await?).await
    }
    async fn stop(&self, fires: Instant, delay: Duration, log: &Log) -> Result<(), Error> {
        let rearmed = self.seen.lock_anyway().rearmed;
        match self.link().await {
            Some(link) => link.stop_fallback(fires, delay, rearmed, log).await,
            None => {
                fallback_left(log, fires, FallbackLeftReason::NotReached, None);
                Ok(())
            }
        }
    }
    async fn after(&self, log: &Log) -> Result<(), Error> {
        match self.link().await {
            Some(link) => link.after_script(&self.saved.script.reprovision, log).await,
            None => Ok(()),
        }
    }
    async fn sync_partition(&self, log: &Log) {
        if let Some(link) = self.link().await {
            link.sync_partition(log).await
        }
    }
}

/// The times of a batch: the fallback's delay and its window after a script's end, how long a
/// script waits once started and how long starting it may take, how often and how long it
/// looks for the devices, and how long before the fallback fires it stops.
pub(crate) struct Timing {
    pub delay: Duration,
    pub window: Duration,
    pub lead: Duration,
    pub start: Duration,
    pub poll: Duration,
    pub settle: Duration,
    pub margin: Duration,
}

/// Applies the config to `devices` together, each emitting to its log in `logs`; each job's
/// outcome, in the order of `devices`. With `needs_internet` (the automatic rollout) every
/// device has to reach the internet over IPv4 and IPv6 before, or nothing is applied, and
/// after its script, or all go back. Each of `bystanders` (outside the batch) answering before
/// has to answer after the scripts too, or all go back.
pub async fn apply(
    devices: Vec<DeviceAccess>,
    logs: Vec<Log>,
    needs_internet: bool,
    bystanders: Vec<DeviceAccess>,
) -> Vec<Result<(), Error>> {
    let names: Vec<Box<str>> = devices.iter().map(|d| d.name().into()).collect();
    let ids: Vec<DeviceId> = devices.iter().map(DeviceAccess::id).collect();
    let batch = Arc::new(ids.iter().copied().collect::<BTreeSet<_>>());
    let claimed = Arc::new(Mutex::new(BTreeSet::new()));
    let members = devices
        .into_iter()
        .map(|device| Linked {
            device,
            batch: batch.clone(),
            claimed: claimed.clone(),
        })
        .collect();
    run(
        members,
        ids,
        names,
        logs,
        batch_timing(),
        needs_internet,
        bystanders,
    )
    .await
}

/// The devices behind `members` in the management tree, without the members: what a batch by
/// hand may cut off.
pub fn behind(members: &[DeviceAccess]) -> Vec<DeviceAccess> {
    let Some(first) = members.first() else {
        return Vec::new();
    };
    let topology = first.topology();
    let tree = crate::topology::management::ManagementTree::of_device(first);
    let ids: BTreeSet<DeviceId> = members.iter().map(DeviceAccess::id).collect();
    let mut found = BTreeSet::new();
    let mut todo: Vec<DeviceId> = ids.iter().copied().collect();
    while let Some(device) = todo.pop() {
        for child in tree.children(device) {
            if found.insert(child) {
                todo.push(child);
            }
        }
    }
    found
        .difference(&ids)
        .filter_map(|id| topology.get_device_by_id(id))
        .collect()
}

fn batch_timing() -> Timing {
    Timing {
        delay: fallback_delay(),
        window: fallback_window(None),
        lead: LEAD,
        start: START_TIME,
        poll: Duration::from_secs(3),
        settle: APPLY_TIMEOUT,
        margin: FALLBACK_MARGIN,
    }
}

/// One member while the batch runs.
pub(crate) struct Running<M> {
    index: usize,
    name: Box<str>,
    log: Log,
    member: M,
    /// whether it has a fallback: not where the device mode has the scheduler off
    fallback: bool,
    /// what the check after the scripts found: `None` while the device isn't in line, or
    /// can't be reached
    checked: Option<Result<Script, Error>>,
    /// what it reached of the internet after its script, last seen (a batch needing it)
    internet: Option<InternetReached>,
    /// whether the neighbors of the OSPF segments its plan moved are back, last seen
    ospf: Option<bool>,
    /// whether the BGP sessions it had before are back, last seen
    bgp: Option<bool>,
}

/// A member that failed and how.
struct Failure {
    /// its place in the batch
    member: usize,
    error: Error,
}

/// The first failure of `results` (by member), if any.
fn first_failure(results: Vec<Result<(), Error>>) -> Option<Failure> {
    results
        .into_iter()
        .enumerate()
        .find_map(|(member, r)| r.err().map(|error| Failure { member, error }))
}

/// The batch over `members` (named `names`, logging to `logs`), looking at `bystanders` after
/// the scripts.
pub(crate) async fn run<M: Planning, B: Bystander>(
    members: Vec<M>,
    devices: Vec<DeviceId>,
    names: Vec<Box<str>>,
    logs: Vec<Log>,
    timing: Timing,
    needs_internet: bool,
    bystanders: Vec<B>,
) -> Vec<Result<(), Error>> {
    let count = members.len();
    let event = BatchApply {
        devices: names.clone().into(),
    };
    logs.iter().for_each(|log| log.emit(event.clone()));
    let mut results: Vec<Option<Result<(), Error>>> = (0..count).map(|_| None).collect();
    // what stopped the batch before the scripts: the device's own error, the others' reason
    let stop = |results: &mut Vec<Option<Result<(), Error>>>, failed: usize, error: Error| {
        for (i, log) in logs.iter().enumerate() {
            if i != failed {
                log.emit(BatchStopped {
                    device: names[failed].clone(),
                });
            }
        }
        cancel_all(&logs, &error);
        let cancelled = matches!(error, Error::Cancelled);
        results[failed] = Some(Err(error));
        for (i, result) in results.iter_mut().enumerate() {
            if i != failed && result.is_none() {
                *result = Some(Err(if cancelled {
                    Error::Cancelled
                } else {
                    Error::BatchStopped(names[failed].clone())
                }));
            }
        }
    };
    let finish = |results: Vec<Option<Result<(), Error>>>| {
        results
            .into_iter()
            .map(|r| r.unwrap_or(Ok(())))
            .collect::<Vec<_>>()
    };

    // connect and read, all at once; then decide on the OSPF segments over all of them, and
    // plan each with that
    let read = join_all(
        members
            .into_iter()
            .zip(&logs)
            .map(|(member, log)| async move {
                log.check()?;
                log.enter(ApplyState::Planning);
                member.read(log).await
            }),
    )
    .await;
    // the first failed (its index and error) stops all; a later one keeps its own reason
    let mut first_failed = None;
    let mut fine = Vec::new();
    for (index, read) in read.into_iter().enumerate() {
        match read {
            Ok(read) => fine.push(read),
            Err(error) if first_failed.is_none() => first_failed = Some((index, error)),
            Err(error) => results[index] = Some(Err(error)),
        }
    }
    if let Some((first, error)) = first_failed {
        stop(&mut results, first, error);
        return finish(results);
    }
    let read = fine;
    let mut decisions = {
        let members = read.iter().filter_map(Reading::ospf).collect::<Vec<_>>();
        ospf_auth::decide_together(&members)
    };
    let planned = read
        .into_iter()
        .zip(&logs)
        .map(|(read, log)| {
            let decision = read
                .ospf()
                .and_then(|member| decisions.remove(&member.device.id()))
                .unwrap_or_default();
            read.plan(decision, log)
        })
        .collect::<Vec<_>>();
    let mut running = Vec::new();
    let mut failure = None;
    let mut failed_too = Vec::new();
    for (index, planned) in planned.into_iter().enumerate() {
        match planned {
            Ok(None) => results[index] = Some(Ok(())),
            Ok(Some(member)) => running.push(Running {
                index,
                name: names[index].clone(),
                log: logs[index].clone(),
                member,
                fallback: true,
                checked: None,
                internet: None,
                ospf: None,
                bgp: None,
            }),
            Err(error) if failure.is_none() => failure = Some((index, error)),
            // its own reason, not the first one's
            Err(error) => failed_too.push((index, error)),
        }
    }
    if let Some((index, error)) = failure {
        for (index, error) in failed_too {
            results[index] = Some(Err(error));
        }
        stop(&mut results, index, error);
        return finish(results);
    }
    if running.is_empty() {
        return finish(results);
    }

    // the internet, from each device, before anything is applied
    if needs_internet {
        let reached = join_all(running.iter().map(|m| async {
            m.log.enter(ApplyState::CheckingInternet);
            let reached = m.member.internet_before().await;
            m.log.emit(InternetChecked::of(reached, false));
            reached
        }))
        .await;
        if let Some(failed) = running
            .iter()
            .zip(&reached)
            .find_map(|(m, reached)| (!reached.both()).then_some(m))
        {
            let (index, name) = (failed.index, failed.name.clone());
            stop(&mut results, index, Error::NoInternet(name));
            return finish(results);
        }
    }

    // the devices outside the batch that answer now, to look at after the scripts
    let bystanders: Vec<&B> = bystanders
        .iter()
        .filter(|bystander| !names.iter().any(|name| **name == *bystander.name()))
        .collect();
    let bystanders = if bystanders.is_empty() {
        Vec::new()
    } else {
        let answers = answering(&bystanders).await;
        let (watched, not_answering): (Vec<_>, Vec<_>) = bystanders
            .into_iter()
            .zip(answers)
            .partition(|(_, answers)| *answers);
        let watched: Vec<&B> = watched.into_iter().map(|(b, _)| b).collect();
        let event = BystandersWatched {
            watched: watched.iter().map(|b| b.name().into()).collect(),
            not_answering: not_answering.iter().map(|(b, _)| b.name().into()).collect(),
        };
        running.iter().for_each(|m| m.log.emit(event.clone()));
        watched
    };

    // the watchdogs a changed radio may set off, one device after the other
    for index in 0..running.len() {
        let m = &mut running[index];
        let held = match cancelled(&logs) {
            Ok(()) => {
                if m.member.radio_wait().is_some() {
                    m.log.enter(ApplyState::SuspendingWatchdogs);
                }
                m.member.hold(&m.log).await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = held {
            let failed = m.index;
            release_all(&running, true).await;
            stop(&mut results, failed, error);
            return finish(results);
        }
    }

    // on each a fallback, all firing together, and the script; a radio changed on one of
    // them may keep the others off as long
    let radio_wait = running.iter().filter_map(|m| m.member.radio_wait()).max();
    let delay = timing.delay + radio_wait.unwrap_or_default();
    let window = timing.window + radio_wait.unwrap_or_default();
    let fires = Instant::now() + delay;
    let prepared = join_all(running.iter().map(|m| async {
        let armed = async {
            cancelled(&logs)?;
            m.log.enter(ApplyState::ArmingFallback);
            m.member
                .arm(
                    fires.saturating_duration_since(Instant::now()),
                    window,
                    radio_wait,
                    &m.log,
                )
                .await
        }
        .await;
        match armed {
            Ok(fallback) => {
                let rearm = fallback.then_some(window);
                m.log.enter(ApplyState::WritingScript);
                (
                    Some(fallback),
                    m.member.write(timing.lead, rearm, &m.log).await,
                )
            }
            Err(error) => (None, Err(error)),
        }
    }))
    .await;
    for (m, (fallback, _)) in running.iter_mut().zip(&prepared) {
        m.fallback = fallback.unwrap_or(false);
    }
    let armed: Vec<bool> = running.iter().map(|m| m.fallback).collect();
    if let Some(Failure {
        member: failed,
        error,
    }) = first_failure(prepared.into_iter().map(|(_, r)| r).collect())
    {
        // nothing applied yet: taking it away is all there is to do
        take_back(&running, &armed, fires, delay).await;
        release_all(&running, true).await;
        stop(&mut results, running[failed].index, error);
        return finish(results);
    }

    // start them all at once; each waits `lead` before it applies, one not started stays as
    // it is and the check below sends all back
    if let Err(error) = cancelled(&logs) {
        take_back(&running, &armed, fires, delay).await;
        release_all(&running, true).await;
        stop(&mut results, running[0].index, error);
        return finish(results);
    }
    let start = Instant::now();
    let saved_batch = SavedBatch {
        devices: devices.clone().into(),
        delay,
        needs_internet,
    };
    let saved_batch = &saved_batch;
    join_all(running.iter().map(|m| async move {
        m.log.enter(ApplyState::StartingScript);
        let started = tokio::time::timeout(timing.start, async {
            let mut runs = m.member.start().await?;
            while !runs {
                sleep(Duration::from_millis(500)).await;
                runs = m.member.running().await?;
            }
            Ok::<_, Error>(())
        })
        .await
        .unwrap_or(Err(Error::ScriptNotStarted(timing.start)));
        m.log.emit(ApplyStarted {
            starts_in: timing.lead.saturating_sub(start.elapsed()).into(),
            error: started.err().map(|error| ErrorInfo::from(&error)),
        });
        m.member.keep(m.fallback, fires, saved_batch, &m.log);
        m.log.enter(ApplyState::ScriptRunning);
    }))
    .await;
    // from here on the scripts apply without the provisioner: cancelled, the fallbacks stay
    sleep(timing.lead.saturating_sub(start.elapsed())).await;
    watch(
        running,
        &logs,
        &timing,
        fires,
        delay,
        results,
        needs_internet,
        &bystanders,
    )
    .await
}

/// A member of a batch saved before a restart of the provisioner, with its saved apply.
pub struct SavedMember {
    pub device: DeviceAccess,
    pub apply: SavedApply,
}

/// Goes on with a batch saved before a restart of the provisioner (`saved_job`): each of
/// `members` with its job's log, the fallbacks firing at `fires` after
/// `delay`. As after the start of the scripts: all through and in line, the fallbacks go,
/// else all go back.
pub async fn resume(
    members: Vec<SavedMember>,
    logs: Vec<Log>,
    fires: Instant,
    delay: Duration,
    needs_internet: bool,
) -> Vec<Result<(), Error>> {
    let running = members
        .into_iter()
        .zip(&logs)
        .enumerate()
        .map(
            |(
                index,
                (
                    SavedMember {
                        device,
                        apply: saved,
                    },
                    log,
                ),
            )| Running {
                index,
                name: device.name().into(),
                log: log.clone(),
                fallback: saved.script.armed,
                member: Rejoined {
                    device,
                    saved,
                    link: Default::default(),
                    hold: Mutex::new(None),
                    seen: Mutex::new(Seen::default()),
                    log: log.clone(),
                },
                checked: None,
                internet: None,
                ospf: None,
                bgp: None,
            },
        )
        .collect();
    let results = logs.iter().map(|_| None).collect();
    let timing = batch_timing();
    // which devices outside it answered before isn't saved
    let bystanders: [&DeviceAccess; 0] = [];
    watch(
        running,
        &logs,
        &timing,
        fires,
        delay,
        results,
        needs_internet,
        &bystanders,
    )
    .await
}

/// The batch once its scripts run: waits until every device is reached and checked and every
/// one of `bystanders` answers again, then takes all fallbacks away, or leaves all.
#[expect(
    clippy::too_many_arguments,
    reason = "the state of the batch at its scripts' start"
)]
pub(crate) async fn watch<M: Watched, B: Bystander>(
    mut running: Vec<Running<M>>,
    logs: &[Log],
    timing: &Timing,
    fires: Instant,
    delay: Duration,
    mut results: Vec<Option<Result<(), Error>>>,
    needs_internet: bool,
    bystanders: &[&B],
) -> Vec<Result<(), Error>> {
    let mut answered = vec![false; bystanders.len()];
    // asked at all: only once every member is in line, so with one never in line none is,
    // and one not asked isn't cut off
    let mut asked = vec![false; bystanders.len()];
    let finish = |results: Vec<Option<Result<(), Error>>>| {
        results
            .into_iter()
            .map(|r| r.unwrap_or(Ok(())))
            .collect::<Vec<_>>()
    };
    // until every device is reached and checked, or the fallbacks are about to fire: the
    // latest, or the earliest a device reached said, as each script brings its own forward
    let settled = Instant::now() + timing.settle;
    let latest = fires.checked_sub(timing.margin).unwrap_or(fires);
    fn in_line<M>(m: &Running<M>) -> bool {
        matches!(&m.checked, Some(Ok(left)) if left.trim().is_empty())
    }
    loop {
        sleep(timing.poll).await;
        if cancelled(logs).is_err() {
            release_all(&running, false).await;
            return left_cancelled(&running, fires, results, finish);
        }
        let checks = join_all(
            running
                .iter()
                .filter(|m| m.checked.is_none())
                .map(|m| async move { (m.index, m.member.check(settled).await) }),
        )
        .await;
        for (index, checked) in checks {
            if let Some(member) = running.iter_mut().find(|m| m.index == index) {
                member.checked = checked;
            }
        }
        // in line, the internet from it, until both families answer (OSPF takes a while)
        if needs_internet {
            let looks = join_all(
                running
                    .iter()
                    .filter(|m| in_line(m) && !m.internet.is_some_and(|i| i.both()))
                    .map(|m| async move { (m.index, m.member.internet_after().await) }),
            )
            .await;
            for (index, reached) in looks {
                if let Some(member) = running.iter_mut().find(|m| m.index == index) {
                    member.internet = reached.or(member.internet);
                }
            }
        }
        // in line, the neighbors of the segments whose OSPF credentials it moved
        let looks = join_all(
            running
                .iter()
                .filter(|m| in_line(m) && m.ospf != Some(true))
                .map(|m| async move { (m.index, m.member.ospf_back().await) }),
        )
        .await;
        for (index, back) in looks {
            if let Some(member) = running.iter_mut().find(|m| m.index == index) {
                member.ospf = back.or(member.ospf);
            }
        }
        // and the BGP sessions it had before
        let looks = join_all(
            running
                .iter()
                .filter(|m| in_line(m) && m.bgp != Some(true))
                .map(|m| async move { (m.index, m.member.bgp_back().await) }),
        )
        .await;
        for (index, back) in looks {
            if let Some(member) = running.iter_mut().find(|m| m.index == index) {
                member.bgp = back.or(member.bgp);
            }
        }
        let online = |m: &Running<M>| {
            (!needs_internet || m.internet.is_some_and(|i| i.both()))
                && m.ospf == Some(true)
                && m.bgp == Some(true)
        };
        // the devices outside once every member is in line: before, the change cutting one
        // off may not have come yet
        if running.iter().all(|m| in_line(m) && online(m)) {
            let open: Vec<usize> = (0..bystanders.len()).filter(|i| !answered[*i]).collect();
            let looked = open.iter().map(|i| bystanders[*i]).collect::<Vec<_>>();
            for (i, answers) in open.into_iter().zip(answering(&looked).await) {
                answered[i] = answers;
                asked[i] = true;
            }
        }
        let pending: Vec<_> = running.iter().filter_map(|m| m.member.pending()).collect();
        // one that fired takes the batch back, waiting on the others is for nothing
        let fired = pending.iter().any(|seen| seen.pending == Pending::Gone);
        let give_up = pending
            .iter()
            .filter_map(|seen| match seen.pending {
                Pending::Armed(Some(fires_in)) => {
                    let at = seen.at + fires_in;
                    Some(at.checked_sub(timing.margin).unwrap_or(at))
                }
                _ => None,
            })
            .chain([latest])
            .min()
            .unwrap_or(latest);
        let all_back = answered.iter().all(|answered| *answered);
        let done = running
            .iter()
            .all(|m| m.checked.is_some() && (!in_line(m) || online(m)))
            && (all_back || !running.iter().all(in_line));
        if done || fired || Instant::now() >= give_up {
            break;
        }
        let waiting: Vec<_> = running
            .iter()
            .filter(|m| m.checked.is_none() || (in_line(m) && !online(m)))
            .map(|m| m.name.as_ref())
            .chain(
                bystanders
                    .iter()
                    .zip(&answered)
                    .filter(|(_, answered)| !**answered)
                    .map(|(b, _)| b.name()),
            )
            .collect();
        info!("batch: waiting for {}", waiting.join(", "));
    }
    // reached, even with a part left, is reached (as after a single apply); else the last look
    // says why not
    for member in &mut running {
        match member.checked.take() {
            Some(checked) => {
                emit_checked(&member.log, &checked);
                member.checked = Some(checked);
            }
            None => {
                let remaining = member.member.last_look().await;
                emit_checked(&member.log, &remaining);
                member.checked = remaining.is_ok().then_some(remaining);
            }
        }
    }
    let unreached: Vec<Box<str>> = running
        .iter()
        .filter(|m| m.checked.is_none())
        .map(|m| m.name.clone())
        .collect();
    let not_applied: Vec<Box<str>> = running
        .iter()
        .filter(|m| m.checked.is_some() && !in_line(m))
        .map(|m| m.name.clone())
        .collect();
    let no_internet: Vec<Box<str>> = running
        .iter()
        .filter(|m| needs_internet && in_line(m))
        .inspect(|m| {
            let reached = m.internet.unwrap_or_default();
            m.log.emit(InternetChecked::of(reached, true));
        })
        .filter(|m| !m.internet.is_some_and(|i| i.both()))
        .map(|m| m.name.clone())
        .collect();
    let ospf_missing: Vec<Box<str>> = running
        .iter()
        .filter(|m| in_line(m) && m.ospf != Some(true))
        .map(|m| m.name.clone())
        .collect();
    let bgp_missing: Vec<Box<str>> = running
        .iter()
        .filter(|m| in_line(m) && m.bgp != Some(true))
        .map(|m| m.name.clone())
        .collect();
    let cut_off: Vec<Box<str>> = bystanders
        .iter()
        .zip(answered.iter().zip(&asked))
        .filter(|(_, (answered, asked))| **asked && !**answered)
        .map(|(b, _)| b.name().into())
        .collect();
    if unreached.is_empty()
        && not_applied.is_empty()
        && no_internet.is_empty()
        && ospf_missing.is_empty()
        && bgp_missing.is_empty()
        && cut_off.is_empty()
    {
        let stopped = join_all(running.iter().map(|m| async {
            let stopped = match m.fallback {
                true => {
                    m.log.enter(ApplyState::StoppingFallback);
                    m.member.stop(fires, delay, &m.log).await
                }
                false => Ok(()),
            };
            match stopped {
                Ok(()) => {
                    m.log.enter(ApplyState::Finishing);
                    m.member.after(&m.log).await
                }
                Err(error) => Err(error),
            }
        }))
        .await;
        release_all(&running, true).await;
        // the other partitions follow once all are through and released (E14)
        join_all(
            running
                .iter()
                .zip(&stopped)
                .filter(|(_, stopped)| stopped.is_ok())
                .map(|(m, _)| m.member.sync_partition(&m.log)),
        )
        .await;
        for (member, stopped) in running.iter().zip(stopped) {
            results[member.index] = Some(stopped);
        }
    } else {
        let event = BatchIncomplete {
            devices: unreached.clone().into(),
            not_applied: not_applied.clone().into(),
            no_internet: no_internet.clone().into(),
            ospf_missing: ospf_missing.clone().into(),
            bgp_missing: bgp_missing.clone().into(),
            cut_off: cut_off.clone().into(),
        };
        let list: Box<str> = unreached
            .iter()
            .chain(&not_applied)
            .chain(&no_internet)
            .chain(&ospf_missing)
            .chain(&bgp_missing)
            .chain(&cut_off)
            .map(AsRef::as_ref)
            .collect::<Vec<&str>>()
            .join(", ")
            .into();
        release_all(&running, false).await;
        for member in &running {
            member.log.enter(ApplyState::NotReached);
            member.log.emit(event.clone());
            let reason = if member.checked.is_none() {
                FallbackLeftReason::NotReached
            } else if !in_line(member) {
                FallbackLeftReason::NotApplied
            } else if no_internet.contains(&member.name) {
                FallbackLeftReason::NoInternet
            } else if ospf_missing.contains(&member.name) {
                FallbackLeftReason::OspfMissing
            } else if bgp_missing.contains(&member.name) {
                FallbackLeftReason::BgpMissing
            } else {
                FallbackLeftReason::BatchIncomplete
            };
            if member.fallback {
                fallback_left(&member.log, fires, reason, None);
            }
            results[member.index] = Some(Err(Error::BatchIncomplete(list.clone())));
        }
    }
    finish(results)
}

/// Before any script is started: takes the scripts and the fallbacks (of the `armed` ones)
/// away, on all at once.
async fn take_back<M: Applying>(
    running: &[Running<M>],
    armed: &[bool],
    fires: Instant,
    delay: Duration,
) {
    join_all(running.iter().zip(armed).map(|(m, &armed)| async move {
        // one cancelled before it armed has nothing on the device yet
        if !matches!(
            m.log.phase(),
            Some(JobPhase::Apply(
                ApplyState::Planning
                    | ApplyState::InstallingCertificate
                    | ApplyState::CheckingInternet
                    | ApplyState::SuspendingWatchdogs
            ))
        ) {
            m.log.enter(ApplyState::TakingBack);
        }
        if let Err(error) = m.member.remove().await {
            info!("{}: script not taken away: {error}", m.name);
        }
        if armed {
            let _ = m.member.stop(fires, delay, &m.log).await;
        }
    }))
    .await;
}

/// [`Applying::release`] on all, at once.
async fn release_all<M: Watched>(running: &[Running<M>], back: bool) {
    join_all(running.iter().map(|m| m.member.release(back, &m.log))).await;
}

/// Cancelled once the scripts may run: the fallbacks stay, as after a single apply's script.
fn left_cancelled<M>(
    running: &[Running<M>],
    fires: Instant,
    mut results: Vec<Option<Result<(), Error>>>,
    finish: impl FnOnce(Vec<Option<Result<(), Error>>>) -> Vec<Result<(), Error>>,
) -> Vec<Result<(), Error>> {
    for member in running {
        if member.fallback {
            fallback_left(&member.log, fires, FallbackLeftReason::Cancelled, None);
        }
        results[member.index] = Some(Err(Error::Cancelled));
    }
    finish(results)
}

/// [`Error::Cancelled`] once any job of the batch is cancelled.
fn cancelled(logs: &[Log]) -> Result<(), Error> {
    logs.iter().try_for_each(Log::check)
}

/// A cancel of one job is one of all of them.
fn cancel_all(logs: &[Log], error: &Error) {
    if matches!(error, Error::Cancelled) {
        logs.iter().for_each(Log::cancel);
    }
}

/// The devices at the other end of `device`'s wireless links.
pub fn wireless_partners(device: &DeviceAccess) -> Vec<DeviceAccess> {
    let mut found: HashMap<DeviceId, DeviceAccess> = HashMap::new();
    for port in device.interfaces() {
        if let Some(other) = port
            .wireless_peer()
            .and_then(|far| far.device())
            .filter(|other| other.id() != device.id())
        {
            found.insert(other.id(), other);
        }
    }
    found.into_values().collect()
}

/// The RouterOS devices at the other end of the WireGuard and GRE tunnels NetBox ends at
/// `device`: a tunnel is set up at both ends (keys or IPsec, peers, BGP session), so one end
/// alone leaves it down and the apply goes back.
pub fn tunnel_partners(device: &DeviceAccess) -> Vec<DeviceAccess> {
    let topology = device.topology();
    let wireguard = crate::device::ros::wireguard::ends_at(device)
        .into_iter()
        .filter_map(|end| end.other.map(|other| other.interface));
    // GRE: the tunnel's other termination than this end's
    let gre = crate::device::ros::ipsec::ends_at(device)
        .into_iter()
        .filter_map(|end| {
            topology
                .tunnels()
                .get(&end.tunnel)?
                .ends
                .iter()
                .filter_map(|other| other.interface)
                .find(|other| *other != end.interface)
        });
    let mut found: HashMap<DeviceId, DeviceAccess> = HashMap::new();
    for other in wireguard
        .chain(gre)
        .filter_map(|interface| topology.get_interface_by_id(interface))
        .filter_map(|interface| interface.device())
        .filter(|other| other.id() != device.id() && other.has_routeros())
    {
        found.insert(other.id(), other);
    }
    found.into_values().collect()
}

#[cfg(test)]
mod test;
