//! Scope: Applying the generated config to one device and watching it go through; not generating it
//! (`cfg`) nor several devices at once (`batch`).
//!
//! Applying the generated config (`AccessibleDevice::apply`): the script on the device, its
//! fallback, the checks after it, and the job events of all that.
use super::{
    cfg::{CertificateSeen, DeviceCfg, in_script, render_script},
    script::Script,
};
use crate::device::device_mode::DeviceModeName;
use crate::{
    Error,
    config::CONFIG,
    device::{
        AccessibleDevice, Password,
        access::{act, answering, remove_if_present},
        ospf_auth, partitions,
        radio_hold::RadioHold,
        ros::{
            fallback::{self, Disarmed, Pending, Rearmed},
            hw_facts::RadioPackage,
            needed_radio_package,
            progress::{self, Instrument, Progress},
        },
        watchdog::Watching,
        www_certificate::{self, WwwCertificate},
    },
    device_state::ApplyState,
    error_info::ErrorInfo,
    lock::LockAnyway,
    topology::access::AccessTopology,
};
use crate::{
    graphql::scalars::ScalarDuration,
    job::Log,
    saved_job::{self, SavedApply, SavedJob, SavedWork, ScriptRun},
};
use async_graphql::{Enum, SimpleObject};
use log::{info, warn};
use mikrotik_model::{
    action::{self, Execute, RadioProvision, RadioTable},
    ascii::AsciiString,
    command::{Reads, Writes},
    model::{
        CapsManManagerCfg, CapsManRadioState, InterfaceWifiRadioState, SystemRouterboardState,
        SystemScriptByName, SystemScriptCfg, SystemScriptJobState,
    },
    resource::{
        Creatable, KeyedResource, ResourceMutation, SingleResource, apply_mutation,
        collect_resource,
    },
    value::RosValue,
};
use rand::{RngExt, distr::Alphanumeric};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    net::IpAddr,
    sync::atomic::Ordering,
    time::{Duration, Instant, SystemTime},
};

/// The script the apply runs on the device; empty if there is nothing to do.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ApplyPlanned {
    /// for an admin only, with the secrets
    pub script: Script,
    /// what it changes, by table (for the journal entry)
    pub tables: Box<[crate::device::site_diff::TableChanges]>,
}

/// The device saved a backup it loads after `delay`, unless the provisioner reaches it again
/// (`fallback`); once the script is through, `window` after its end instead.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FallbackArmed {
    pub delay: ScalarDuration,
    pub window: Option<ScalarDuration>,
    /// the part of `delay` for a radio to come back ([`RADIO_RESTART`]), when the apply
    /// changes one
    pub radio_wait: Option<ScalarDuration>,
}

/// No fallback: the device mode `device_mode` has the scheduler off (Device-Mode on the device
/// page). The apply goes on; should it cut the device off, nothing brings the old config back.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FallbackUnavailable {
    pub device_mode: DeviceModeName,
}

/// The script runs on the device; once it is through, the provisioner has `timeout` to reach
/// the device before the fallback fires. `error` where it couldn't be started (nothing
/// applied).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ApplyRunning {
    pub timeout: ScalarDuration,
    pub error: Option<ErrorInfo>,
}

/// The script is on the device, waiting for the other devices of the batch; once started, it
/// applies after `lead`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ApplyWritten {
    pub lead: ScalarDuration,
}

/// The script is started and applies in `starts_in`; `error` if it couldn't be started or
/// wasn't seen running (the check after the batch tells whether it applied).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ApplyStarted {
    pub starts_in: ScalarDuration,
    pub error: Option<ErrorInfo>,
}

/// What the device still lacks after the apply (empty when everything was applied), or why it
/// couldn't be checked.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ApplyChecked {
    /// for an admin only, with the secrets
    pub remaining: Script,
    pub error: Option<ErrorInfo>,
}

/// The fallback is taken away: the device is reachable with the new config.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FallbackStopped {
    pub after: ScalarDuration,
}

/// The device loaded the backup from before the apply (its fallback fired) and reboots, or has
/// rebooted, with the config from before.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FallbackFired {
    /// how long after the backup was saved the device was seen without it
    pub after: ScalarDuration,
}

/// How far the script got, from the marks it leaves on the device (`progress`): read once it is
/// through, or after the fallback, when the device is back. Lines count as in `ApplyPlanned`.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ScriptProgress {
    /// the lines of the script
    pub lines: u32,
    /// the line of the last table begun
    pub section: Option<u32>,
    pub done: bool,
    /// the line it stopped at
    pub error_line: Option<u32>,
    /// RouterOS' reason
    pub error: Option<Box<str>>,
    /// the provisioner's address, as the device pinged it after each line
    pub probe: Option<Box<str>>,
    /// it answered before the script changed anything; without, the losses say nothing
    pub probe_answered: bool,
    /// the lines after which the ping stopped answering (about one line late)
    pub lost: Box<[u32]>,
    /// the lines after which it answered again
    pub back: Box<[u32]>,
    /// the fallback's delay from the script's end, once brought forward
    pub rearmed: Option<ScalarDuration>,
    /// read after the fallback fired, from the device back with the config from before
    pub after_fallback: bool,
    /// the file as it is, each mark with the device's time; for a script RouterOS refused, its
    /// log entries
    pub marks: Box<str>,
    /// RouterOS refused the script before its first line (E25): nothing of it ran, `error`
    /// says why and `error_line` where, in the generated script (none in the marks before it)
    pub rejected: bool,
}

impl ScriptProgress {
    pub(crate) fn of(progress: &Progress, after_fallback: bool) -> ScriptProgress {
        let reach = |lost: bool| {
            progress
                .reach
                .iter()
                .filter(|(_, l)| *l == lost)
                .map(|(line, _)| *line)
                .collect()
        };
        ScriptProgress {
            lines: progress.lines,
            section: progress.section,
            done: progress.done,
            error_line: progress
                .error
                .as_ref()
                .map(|(line, _)| *line)
                .filter(|line| *line > 0),
            error: progress.error.as_ref().map(|(_, message)| message.clone()),
            probe: progress.probe.as_ref().map(|(address, _)| address.clone()),
            probe_answered: progress
                .probe
                .as_ref()
                .is_some_and(|(_, answered)| *answered),
            lost: reach(true),
            back: reach(false),
            rearmed: progress.rearmed.map(|s| Duration::from_secs(s).into()),
            after_fallback,
            marks: progress.text.clone(),
            rejected: progress.rejected,
        }
    }
}

/// The fallback stays: the device loads the backup from before the apply in about `fires_in`
/// and reboots.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FallbackLeft {
    pub fires_in: ScalarDuration,
    pub reason: FallbackLeftReason,
    /// why taking it away failed (`NotStopped`)
    pub error: Option<ErrorInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum FallbackLeftReason {
    /// the apply was cancelled
    Cancelled,
    /// the check after the apply didn't reach the device (`ApplyChecked.error` says why)
    NotReached,
    /// reached, but taking the fallback away failed until shortly before it fires
    NotStopped,
    /// reached, but the fallback fires within seconds: taking it away then could leave the
    /// device half loaded ([`fallback::DUE`])
    Due,
    /// reached, but not in line after a batch's script: all of the batch go back
    NotApplied,
    /// another device of the batch wasn't reached or isn't in line (`BatchIncomplete`): all
    /// go back
    BatchIncomplete,
    /// reached and in line, but it doesn't reach the internet over IPv4 and IPv6 anymore, in
    /// a batch that needs it: all go back
    NoInternet,
    /// reached and in line, but a neighbor of an OSPF segment whose credentials the batch
    /// moved isn't back (`OspfNeighborsMissing`): all go back, to the credentials before
    OspfMissing,
    /// reached and in line, but a BGP session it had before, of a connection it keeps, isn't
    /// up again: alone it goes back (`ScriptRun.bgp_expected`), in a batch all go back
    /// (`BatchIncomplete.bgp_missing`)
    BgpMissing,
}

/// The radios of a CAPsMAN, which [`provision_radios`] provisions again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, Serialize, Deserialize)]
pub enum CapsmanRadios {
    /// `/interface/wifi/radio`
    Wifi,
    /// `/caps-man/radio`, the legacy CAPsMAN's
    Legacy,
}

impl CapsmanRadios {
    fn table(self) -> RadioTable {
        match self {
            CapsmanRadios::Wifi => RadioTable::Wifi,
            CapsmanRadios::Legacy => RadioTable::CapsMan,
        }
    }
}

/// A controller provisioned `count` CAP radios of `table` again, since the WLANs changed (their
/// clients reconnect); or couldn't (`error`).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct RadiosReprovisioned {
    pub table: CapsmanRadios,
    pub count: u32,
    pub error: Option<ErrorInfo>,
}

/// The login went with the previous password: the current one is set over the API (`user`), or
/// couldn't be (`error`). Never in the script, which the device page and the job show (A9).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct PasswordSet {
    pub user: Box<str>,
    pub error: Option<ErrorInfo>,
}

/// The `radio` tables of the CAPsMANs whose WLANs `mutations` change: a CAP only takes a new
/// WLAN (a slave configuration) when its radios are provisioned again.
pub(super) fn reprovisioned_tables(mutations: &[ResourceMutation]) -> Vec<CapsmanRadios> {
    let touches = |table: &str| {
        mutations
            .iter()
            .filter(|mutation| in_script(mutation))
            .any(|mutation| {
                let path = mutation
                    .resource
                    .strip_prefix(b"/")
                    .unwrap_or(mutation.resource);
                ["configuration", "provisioning", "datapath", "security"]
                    .iter()
                    .any(|entry| path == format!("{table}/{entry}").as_bytes())
            })
    };
    [
        ("interface/wifi", CapsmanRadios::Wifi),
        ("caps-man", CapsmanRadios::Legacy),
    ]
    .into_iter()
    .filter(|(table, _)| touches(table))
    .map(|(_, radios)| radios)
    .collect()
}

/// Provisions the radios of `table` again, the CAPs' and, of `/interface/wifi`, the controller's
/// own it runs as local ones (`runs_own_radios`): left out, their virtual interfaces kept a
/// configuration the apply had removed, „SSID not set“ (chateau-11, 7.24.8). How many there are.
async fn provision_radios(raw: &impl Writes, table: CapsmanRadios) -> Result<usize, Error> {
    // `/caps-man/radio` names the CAP in `remote-cap-identity`, `/interface/wifi/radio` in `cap`
    let ids = match table {
        CapsmanRadios::Wifi => collect_resource::<InterfaceWifiRadioState>(raw)
            .await?
            .iter()
            .filter(|radio| {
                radio.local == Some(true) || radio.cap.as_ref().is_some_and(|cap| !cap.0.is_empty())
            })
            .map(|radio| String::from_utf8_lossy(&radio.id.encode_ros()).into_owned())
            .collect::<Vec<_>>(),
        CapsmanRadios::Legacy => collect_resource::<CapsManRadioState>(raw)
            .await?
            .iter()
            .filter(|radio| *radio.local.0 != *b"true")
            .filter(|radio| !radio.remote_cap_identity.0.is_empty())
            .map(|radio| String::from_utf8_lossy(&radio.id.encode_ros()).into_owned())
            .collect::<Vec<_>>(),
    };
    if ids.is_empty() {
        return Ok(0);
    }
    let numbers = ids.join(",");
    let provision = RadioProvision {
        table: table.table(),
        numbers: &numbers,
    };
    act(raw, &provision).await?;
    Ok(ids.len())
}

/// The name of the `/system/script` entry the config is applied with.
pub(crate) const APPLY_SCRIPT: &str = "netbox-provisioner-apply";
/// How long a batch's device may take to be in line once its script is through; reachable
/// but not in line after that, the script stopped at an error.
pub(crate) const APPLY_TIMEOUT: Duration = Duration::from_secs(90);
/// Before the fallback fires, the provisioner stops trying to reach the device: taking the
/// fallback away just as it loads the backup would leave it half done.
pub(crate) const FALLBACK_MARGIN: Duration = Duration::from_secs(30);
/// How long a script may run: the fallback fires this long plus its window after it is saved,
/// should the script never come to its end (its end brings the fallback forward to the
/// window, `progress`).
pub(crate) const SCRIPT_LIMIT: Duration = Duration::from_secs(120);
/// How long a single apply's script waits before it changes anything: time to see it run.
const SINGLE_LEAD: Duration = Duration::from_secs(1);
/// How long the diff of a device reached after its script may take to get empty (dynamic
/// entries, a DHCP client's address).
const SETTLE: Duration = Duration::from_secs(30);
/// How long after its fallback fires at the latest the apply waits for the device to be back,
/// to read the marks of its script.
pub(crate) const COME_BACK: Duration = Duration::from_secs(4 * 60);

/// The fallback's window: how long after the end of the script the provisioner has to reach
/// the device, longer by `radio_wait` for a radio to come back.
pub(crate) fn fallback_window(radio_wait: Option<Duration>) -> Duration {
    CONFIG.apply_fallback() + radio_wait.unwrap_or_default()
}

/// The apply script left on the device: the name of its run, which its marks carry, and the
/// newest entry of the device's log before it, after which a refusal of the script would be.
#[derive(Debug, Clone)]
pub(crate) struct WrittenScript {
    pub run: Box<str>,
    pub log_after: Option<u32>,
}

/// Leaves `planned` on the device as a script that waits `lead` before it applies, with the
/// marks of `progress` (pinging the provisioner, the fallback brought forward to `rearm` at
/// its end), until [`start_script`] starts it; the name of the run, to read its marks. The
/// batch writes all its devices' scripts first and then starts them at once (`ApplyWritten`
/// to `log`), the wait is for starting all of them before the first changes cut a connection.
pub(crate) async fn write_script(
    raw: &impl Writes,
    planned: &PlannedApply,
    lead: Duration,
    rearm: Option<Duration>,
    log: Option<&Log>,
) -> Result<WrittenScript, Error> {
    let _ = remove_script(raw).await;
    let log_after = progress::last_log_id(raw).await?;
    let run = rand::rng()
        .sample_iter(Alphanumeric)
        .take(8)
        .map(char::from)
        .collect::<String>();
    // without the address, the marks go without pings
    let probe = progress::provisioner_address(raw).await.ok().flatten();
    let file = progress::file_path(raw).await?;
    let sources = progress::instrument_parts(
        &planned.script,
        &Instrument {
            file: &file,
            run: &run,
            lead,
            probe,
            rearm,
            fallback: fallback::NAME,
        },
        APPLY_SCRIPT,
    );
    // the parts before the script running them, which goes last
    for (index, source) in sources.iter().enumerate().rev() {
        let name = match index {
            0 => APPLY_SCRIPT.to_string(),
            part => format!("{APPLY_SCRIPT}-{part}"),
        };
        let mut script = SystemScriptCfg::new(name.as_str().into());
        script.source = Some(source.as_str().into());
        apply_mutation(raw, &script.calculate_create()).await?;
    }
    if let Some(log) = log {
        log.emit(ApplyWritten { lead: lead.into() });
    }
    Ok(WrittenScript {
        run: run.into(),
        log_after,
    })
}

/// Saves the backup the device loads in `delay` unless the fallback is taken away
/// (`FallbackArmed`, with the part of it for a radio to come back and the `window` its script
/// brings it forward to), over `raw`; `false` where the device mode doesn't allow it
/// (`FallbackUnavailable`), a warning only.
pub(crate) async fn arm_fallback_on(
    raw: &impl Writes,
    delay: Duration,
    window: Duration,
    radio_wait: Option<Duration>,
    log: &Log,
) -> Result<bool, Error> {
    if let Some(device_mode) = fallback::arm(raw, delay).await? {
        log.emit(FallbackUnavailable { device_mode });
        return Ok(false);
    }
    log.emit(FallbackArmed {
        delay: delay.into(),
        window: Some(window.into()),
        radio_wait: radio_wait.map(Into::into),
    });
    Ok(true)
}

/// What a look at a device after its script found: its marks (of the run), and where its
/// fallback stands.
pub(crate) struct Look {
    pub progress: Option<Progress>,
    pub pending: Pending,
}

/// The marks of `run` and the fallback on the device, over `raw`; without marks, RouterOS'
/// refusal of the script in the log after `log_after` (E25) as its progress.
pub(crate) async fn look_on(
    raw: &impl Reads,
    run: &str,
    log_after: Option<u32>,
) -> Result<Look, Error> {
    let mut progress = progress::read(raw, run).await?;
    if progress.is_none()
        && let Some(after) = log_after
    {
        progress = progress::read_rejection(raw, APPLY_SCRIPT, after).await?;
    }
    let rearmed = progress.as_ref().and_then(Progress::rearm);
    Ok(Look {
        progress,
        pending: fallback::pending(raw, rearmed).await?,
    })
}

/// Starts the script [`write_script`] left, in the background (`:execute`,
/// nothing waits on the connection), and makes sure it runs; `false` when it doesn't (yet).
pub(crate) async fn start_script(raw: &impl Writes) -> Result<bool, Error> {
    let run = format!("/system script run \"{APPLY_SCRIPT}\"");
    act(raw, &Execute { script: &run }).await?;
    script_running(raw).await
}

/// Whether the apply script runs on the device.
pub(crate) async fn script_running(raw: &impl Reads) -> Result<bool, Error> {
    Ok(collect_resource::<SystemScriptJobState>(raw)
        .await?
        .iter()
        .any(|job| {
            job.script
                .as_ref()
                .is_some_and(|script| *script.0 == *APPLY_SCRIPT.as_bytes())
        }))
}

/// Takes the apply script away, before it is started, with its parts (`<name>-<n>`, numbered
/// from 1 without a gap) a long one had; nothing to do for one never written.
pub(crate) async fn remove_script(raw: &impl Writes) -> Result<(), Error> {
    remove_if_present::<SystemScriptByName>(raw, &AsciiString::from(APPLY_SCRIPT)).await?;
    for part in 1.. {
        let name = AsciiString::from(format!("{APPLY_SCRIPT}-{part}").as_str());
        if SystemScriptByName::fetch(raw, &name).await?.is_none() {
            break;
        }
        apply_mutation(raw, &ResourceMutation::remove::<SystemScriptByName>(&name)).await?;
    }
    Ok(())
}

/// When to stop trying to reach a device whose fallback `fires` then.
pub(crate) fn give_up(fires: Instant) -> Instant {
    fires.checked_sub(FALLBACK_MARGIN).unwrap_or(fires)
}

pub(crate) fn fallback_left(
    log: &Log,
    fires: Instant,
    reason: FallbackLeftReason,
    error: Option<&Error>,
) {
    log.emit(FallbackLeft {
        fires_in: fires.saturating_duration_since(Instant::now()).into(),
        reason,
        error: error.map(ErrorInfo::from),
    });
}

pub(crate) fn emit_checked(log: &Log, remaining: &Result<Script, Error>) {
    log.emit(match remaining {
        Ok(script) => ApplyChecked {
            remaining: script.clone(),
            error: None,
        },
        Err(error) => ApplyChecked {
            remaining: Script::default(),
            error: Some(ErrorInfo::from(error)),
        },
    });
}

/// Where an apply's script left the device ([`AccessibleDevice::watch_script`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Back {
    /// not reached, or its fallback fired or may still fire
    Fallback,
    /// reached and the fallback taken away (or none), with a part left or not checked
    Reached,
    /// reached, the fallback taken away (or none), and nothing of the diff left
    InLine,
}

/// A device's diff, read and generated for an apply.
/// What the plan of an apply read ([`AccessibleDevice::read_plan`]).
pub(crate) struct PlanRead {
    cfg: DeviceCfg,
    /// what the decision on the device's OSPF segments needs (none from a stand-in of a test)
    pub(crate) ospf: Option<ospf_auth::MemberRead>,
}

pub(crate) struct PlannedApply {
    cfg: DeviceCfg,
    script: Script,
    /// it changes a radio (`/interface/wireless`, `/interface/wifi`)
    restarts_radio: bool,
}

impl PlannedApply {
    /// Leaves the watch address as the device has it (`radio_hold`), planned again
    /// (`ApplyPlanned`) where that changes the script.
    pub(crate) fn hold_watchdog(&mut self, log: &Log) -> Result<(), Error> {
        self.cfg.base_target.watchdog.watch_address =
            self.cfg.base_current.watchdog.watch_address.clone();
        let mutations = self.cfg.sorted_mutations()?;
        let script = render_script(&mutations)?;
        if script != self.script {
            log.emit(ApplyPlanned {
                script: script.clone(),
                tables: crate::device::site_diff::table_changes(&mutations).into(),
            });
            self.script = script;
        }
        Ok(())
    }
    /// The BGP connections of the device after it: those it keeps and adds
    /// (`device::bgp_back`).
    pub(crate) fn bgp_connections(&self) -> std::collections::BTreeSet<Box<str>> {
        self.cfg.bgp_connections()
    }
    /// The radios to provision again after it (`reprovisioned_tables`).
    pub(crate) fn reprovisioned(&self) -> Vec<CapsmanRadios> {
        self.cfg
            .sorted_mutations()
            .map(|mutations| reprovisioned_tables(&mutations))
            .unwrap_or_default()
    }
    /// The device is in line already.
    pub(crate) fn is_empty(&self) -> bool {
        self.script.trim().is_empty()
    }
    /// The longer fallback for a radio it changes, if it does ([`RADIO_RESTART`]).
    pub(crate) fn radio_wait(&self) -> Option<Duration> {
        self.restarts_radio.then_some(RADIO_RESTART)
    }
}

/// How long a radio may stay off after a change: a 5 GHz AP with `frequency=auto` picks its
/// channel again, and on a DFS channel listens for radar before it sends, 10 min where the
/// channel touches the weather radar band (5600–5650 MHz; lab-sxt-a took 10 min on 5680 MHz
/// at 80 MHz after a new SSID and key). Radar while it runs moves it to another channel that
/// listens again (berghof-haus-stall: radar on 5680 MHz 5 min after the apply, then 5560 MHz),
/// so the time covers two of them, plus the scans and the station finding it. Switzerland's
/// outdoor channels are all DFS, and the high ones are kept for their higher power.
pub(crate) const RADIO_RESTART: Duration = Duration::from_secs(24 * 60);

/// How long one check of a device after its apply may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(25);

/// Whether `mutations` change a radio, which then may stay off for [`RADIO_RESTART`]; only
/// what the script has counts (an apply of lab-core, the controller, changing its firewall
/// only, waited for a radio and provisioned the CAPs again for the empty updates).
pub(super) fn restarts_radio(mutations: &[ResourceMutation<'_>]) -> bool {
    mutations.iter().filter(|m| in_script(m)).any(|m| {
        m.resource.starts_with(b"interface/wireless") || m.resource.starts_with(b"interface/wifi")
    })
}

impl AccessibleDevice {
    /// Applies the generated config: the diff runs as a script on the device itself, so it
    /// completes even when it changes the path this connection takes. Then the diff is built
    /// again over a new connection; whatever is left wasn't applied (RouterOS stops a script
    /// at its first error). Before, the device saves a backup it loads unless the provisioner
    /// reaches it again (`fallback`): reachable, even with a part left, it stays as it is.
    /// Cancelled once the script runs, the apply leaves the fallback, which brings back the
    /// config from before. Writes without asking for `allow_apply`, that is up to the caller
    /// (`WritesAllowed`).
    pub async fn apply(&self, log: &Log) -> Result<(), Error> {
        log.enter(ApplyState::Planning);
        self.prepare_certificate(log).await?;
        let mut planned = self.plan_apply(log).await?;
        if planned.is_empty() {
            if self.password() == Password::Previous {
                log.enter(ApplyState::Finishing);
                self.set_current_password(log).await;
            }
            return Ok(());
        }
        log.check()?;
        let hold = match planned.radio_wait() {
            Some(_) => {
                log.enter(ApplyState::SuspendingWatchdogs);
                let applied = BTreeSet::from([self.device_config.id()]);
                Some(RadioHold::take(self, &mut planned, &applied, &Default::default(), log).await?)
            }
            None => None,
        };
        let keep = |script: &ScriptRun| {
            // without credentials by name (ad hoc ones) it can't connect again after a restart
            let Some(credentials) = self.credentials_name() else {
                return;
            };
            log.keep(SavedJob {
                device: self.device_config.id(),
                device_name: self.device_config.name().into(),
                site: self.device_config.site().map(|site| site.id()),
                saved_at: SystemTime::now(),
                journal_entry: None,
                work: SavedWork::Apply {
                    state: ApplyState::ScriptRunning,
                    apply: Box::new(SavedApply {
                        credentials: Some(credentials.into()),
                        script: script.clone(),
                        hold: hold.as_ref().map(RadioHold::saved),
                        batch: None,
                    }),
                },
            });
        };
        let (applied, back) = self.apply_planned(&planned, keep, log).await;
        self.after_back(applied, back, hold, log).await
    }
    /// Restores what `hold` suspended where the device is back, else leaves it; in line, the
    /// other partition follows ([`partitions::sync_other`]), after the hold, so it doesn't keep
    /// what the hold changed.
    async fn after_back(
        &self,
        applied: Result<(), Error>,
        back: Back,
        hold: Option<RadioHold>,
        log: &Log,
    ) -> Result<(), Error> {
        match hold {
            Some(hold) if back != Back::Fallback => hold.release(self, log).await,
            Some(hold) => hold.leave(log),
            None => {}
        }
        if applied.is_ok() && back == Back::InLine {
            self.sync_partition(log).await;
        }
        applied
    }
    /// [`partitions::sync_other`] over a new connection.
    pub(crate) async fn sync_partition(&self, log: &Log) {
        match self.connect_again().await {
            Ok(raw) => partitions::sync_other(&raw, log).await,
            Err(error) => log.emit(partitions::PartitionSynced {
                partition: None,
                config_only: false,
                error: Some(ErrorInfo::from(&error)),
            }),
        }
    }
    /// The credentials it was reached with, by name; `None` for ad hoc ones.
    pub(crate) fn credentials_name(&self) -> Option<&str> {
        self.credentials.name()
    }
    /// Goes on with an apply saved before a restart of the provisioner (`saved_job`), once the
    /// device answers again: both states it may be saved in watch the script
    /// ([`Self::watch_script`]), which takes the fallback away once through and reached. The
    /// watchdogs it held are held again.
    pub(crate) async fn resume_apply(&self, saved: &SavedApply, log: &Log) -> Result<(), Error> {
        let hold = match &saved.hold {
            Some(hold) => Some(RadioHold::resumed(self, hold, log).await),
            None => None,
        };
        let (applied, back) = self.watch_script(&saved.script, log).await;
        self.after_back(applied, back, hold, log).await
    }
    /// [`Self::apply`] once planned, and where it left the device: not [`Back::Fallback`] where
    /// the fallback won't fire (nothing applied, or the device reached again and the fallback
    /// taken away).
    ///
    /// The script runs in the background and leaves its marks on the device (`progress`); the
    /// apply looks at them every few seconds. Once the script is through and the device
    /// reached, it takes the fallback away and diffs. Not reached, it waits for the fallback
    /// to fire and the device to come back, and shows the marks then: they say where the
    /// script cut the device off.
    ///
    /// `keep` gets what the apply needs to go on after a restart once the script runs, before
    /// it enters `ScriptRunning` ([`Log::keep`]).
    async fn apply_planned(
        &self,
        planned: &PlannedApply,
        keep: impl FnOnce(&ScriptRun),
        log: &Log,
    ) -> (Result<(), Error>, Back) {
        let radio_wait = planned.radio_wait();
        let window = fallback_window(radio_wait);
        let delay = SCRIPT_LIMIT + window;
        let armed_at = Instant::now();
        let fires = armed_at + delay;
        let raw = match self.connect_again().await {
            Ok(raw) => raw,
            Err(error) => return (Err(error), Back::Reached),
        };
        // the sessions up now that the plan keeps must be up again before the fallback goes
        let bgp_expected = match crate::device::bgp_back::established(&raw).await {
            Ok(before) => crate::device::bgp_back::expected(&before, &planned.bgp_connections()),
            Err(error) => return (Err(error), Back::Reached),
        };
        log.enter(ApplyState::ArmingFallback);
        let armed = match arm_fallback_on(&raw, delay, window, radio_wait, log).await {
            Ok(armed) => armed,
            Err(error) => return (Err(error), Back::Reached),
        };
        let started = async {
            log.enter(ApplyState::WritingScript);
            let written =
                write_script(&raw, planned, SINGLE_LEAD, armed.then_some(window), None).await?;
            log.wrote_script(&written.run);
            log.enter(ApplyState::StartingScript);
            let mut runs = start_script(&raw).await?;
            let seen = Instant::now() + SINGLE_LEAD;
            while !runs && Instant::now() < seen {
                tokio::time::sleep(Duration::from_millis(300)).await;
                runs = script_running(&raw).await?;
            }
            Ok::<_, Error>(written)
        }
        .await;
        drop(raw);
        let written = match started {
            Ok(written) => written,
            Err(error) => {
                // nothing applied: the fallback has nothing to bring back
                log.enter(ApplyState::TakingBack);
                if armed && let Ok(raw) = self.connect_again().await {
                    let _ = fallback::disarm(&raw).await;
                }
                log.emit(ApplyRunning {
                    timeout: window.into(),
                    error: Some(ErrorInfo::from(&error)),
                });
                return (Err(error), Back::Reached);
            }
        };
        log.emit(ApplyRunning {
            timeout: window.into(),
            error: None,
        });
        let script = ScriptRun {
            run: written.run,
            log_after: written.log_after,
            armed,
            armed_at: saved_job::system_time(armed_at),
            fires: saved_job::system_time(fires),
            // a device without the marks (a file it couldn't write) counts as through after
            // this, as before them
            unmarked: SystemTime::now() + APPLY_TIMEOUT,
            reprovision: planned.reprovisioned().into(),
            bgp_expected,
        };
        keep(&script);
        log.enter(ApplyState::ScriptRunning);
        self.watch_script(&script, log).await
    }
    /// [`Self::apply_planned`] once the script runs, also after a restart of the provisioner
    /// (`saved_job`): looks at the marks until the script is through and the device reached,
    /// takes the fallback away and diffs, or waits for the fallback to fire; with where it left
    /// the device ([`Back`]).
    pub(crate) async fn watch_script(
        &self,
        script: &ScriptRun,
        log: &Log,
    ) -> (Result<(), Error>, Back) {
        let armed = script.armed;
        let armed_at = saved_job::instant(script.armed_at);
        let fires = saved_job::instant(script.fires);
        let run = &script.run;
        // cancelled from here on, the fallback stays
        let mut left = false;
        let wait = async |time, left: bool| {
            let waited = log.unless_cancelled(tokio::time::sleep(time)).await;
            if waited.is_err() && armed && !left {
                fallback_left(log, fires, FallbackLeftReason::Cancelled, None);
            }
            waited
        };
        let give_up = give_up(fires);
        let come_back = fires + COME_BACK;
        let unmarked = saved_job::instant(script.unmarked);
        let mut seen: Option<Progress> = None;
        // the BGP sessions from before are up again, or none is expected
        let mut bgp_back = script.bgp_expected.is_empty();
        let mut bgp_waiting = false;
        loop {
            if let Err(error) = wait(Duration::from_secs(3), left).await {
                return (Err(error), Back::Fallback);
            }
            let look = tokio::time::timeout(CHECK_TIMEOUT, async {
                look_on(&self.connect_again().await?, run, script.log_after).await
            })
            .await
            .unwrap_or(Err(Error::Timeout(self.address)));
            let look = match look {
                Ok(look) => look,
                Err(error) => {
                    let now = Instant::now();
                    if !left && now >= give_up {
                        log.enter(ApplyState::NotReached);
                        emit_checked(log, &Err(error));
                        if armed {
                            fallback_left(log, fires, FallbackLeftReason::NotReached, None);
                        }
                        left = true;
                    }
                    if now >= come_back || (left && !armed) {
                        // not back after the fallback: the marks stay on the device
                        if let Some(progress) = &seen {
                            log.emit(ScriptProgress::of(progress, false));
                        }
                        return (Ok(()), Back::Fallback);
                    }
                    info!("{}: not reached yet", self.device_config.name());
                    continue;
                }
            };
            if look.progress.is_some() {
                seen = look.progress;
            }
            if armed && look.pending == Pending::Gone {
                if let Some(progress) = &seen {
                    log.emit(ScriptProgress::of(progress, true));
                }
                log.emit(FallbackFired {
                    after: armed_at.elapsed().into(),
                });
                return (Ok(()), Back::Fallback);
            }
            let through = match &seen {
                Some(progress) => progress.finished(),
                None => Instant::now() >= unmarked,
            };
            if left || !through {
                info!("{}: script not through yet", self.device_config.name());
                continue;
            }
            // through and reached: a BGP session from before has to be back first, or the
            // fallback stays and brings the config before back (a new ASN at one end only)
            if armed && !bgp_back {
                if !bgp_waiting {
                    log.enter(ApplyState::WaitingForBgp);
                    bgp_waiting = true;
                }
                let raw = self.connect_again().await.ok();
                let up = match &raw {
                    Some(raw) => crate::device::bgp_back::established(raw).await.ok(),
                    None => None,
                };
                if up.is_some_and(|up| crate::device::bgp_back::back(&script.bgp_expected, &up)) {
                    bgp_back = true;
                } else {
                    // when the fallback fires: the script brought it forward to `window` after
                    // its end, before the provisioner's count (`fires`)
                    let rearmed = seen.as_ref().and_then(Progress::rearm);
                    let fires_at = match &raw {
                        Some(raw) => match fallback::pending(raw, rearmed).await {
                            Ok(Pending::Armed(Some(fires_in))) => {
                                (Instant::now() + fires_in).min(fires)
                            }
                            _ => fires,
                        },
                        None => fires,
                    };
                    if Instant::now() >= self::give_up(fires_at) {
                        log.enter(ApplyState::NotReached);
                        fallback_left(log, fires_at, FallbackLeftReason::BgpMissing, None);
                        left = true;
                    }
                    info!("{}: BGP sessions not back yet", self.device_config.name());
                    continue;
                }
            }
            // through and reached: the fallback goes first, the diff may take a while
            if armed {
                let raw = match self.connect_again().await {
                    Ok(raw) => raw,
                    Err(_) => continue,
                };
                log.enter(ApplyState::StoppingFallback);
                match fallback::disarm_unless_due(&raw, seen.as_ref().and_then(Progress::rearm))
                    .await
                {
                    Ok(Disarmed::Stopped) => log.emit(FallbackStopped {
                        after: armed_at.elapsed().into(),
                    }),
                    Ok(Disarmed::Due(fires_in)) => {
                        log.enter(ApplyState::NotReached);
                        fallback_left(
                            log,
                            Instant::now() + fires_in,
                            FallbackLeftReason::Due,
                            None,
                        );
                        left = true;
                        continue;
                    }
                    // it fired: the next look finds the device without it, or back
                    Ok(Disarmed::Gone) => {
                        log.enter(ApplyState::ScriptRunning);
                        continue;
                    }
                    Err(error) if Instant::now() >= give_up => {
                        log.enter(ApplyState::NotReached);
                        fallback_left(log, fires, FallbackLeftReason::NotStopped, Some(&error));
                        left = true;
                        continue;
                    }
                    Err(error) => {
                        info!(
                            "{}: fallback not stopped yet: {error}",
                            self.device_config.name()
                        );
                        log.enter(ApplyState::ScriptRunning);
                        continue;
                    }
                }
            }
            if let Some(progress) = &seen {
                log.emit(ScriptProgress::of(progress, false));
            }
            log.enter(ApplyState::Checking);
            let settled = Instant::now() + SETTLE;
            let remaining = loop {
                match self.check_applied(settled).await {
                    Some(remaining) => break remaining,
                    None if Instant::now() >= settled => break self.remaining().await,
                    None => {}
                }
                if let Err(error) = wait(Duration::from_secs(3), true).await {
                    return (Err(error), Back::Reached);
                }
            };
            emit_checked(log, &remaining);
            let back = match &remaining {
                Ok(left) if left.trim().is_empty() => Back::InLine,
                _ => Back::Reached,
            };
            log.enter(ApplyState::Finishing);
            return (self.after_script(&script.reprovision, log).await, back);
        }
    }
    /// Installs WebFig's certificate where the device needs one (A7, `InstallingCertificate`,
    /// then `Planning` again): before the plan, which turns `www-ssl` on only with it attached.
    /// Outside the fallback's reach, which is harmless: an unused certificate, or one attached
    /// to a `www-ssl` that is off or had a valid one. Nothing without a CA in the config.
    /// A certificate attached to a `www-ssl` that is on is checked over TLS 1.2: a device
    /// sending another certificate than its key's (`www_certificate::signs_tls12_right`, E52) gets
    /// `WwwCertificateStale`, as it needs a reboot. Only over IP: through a neighbor's tunnel
    /// nothing is checked.
    pub(crate) async fn prepare_certificate(&self, log: &Log) -> Result<(), Error> {
        if CONFIG.www_ca.is_none() {
            return Ok(());
        }
        let raw = self.connect_again().await?;
        let found = www_certificate::read(&raw, &self.device_config).await?;
        if found.state() == WwwCertificate::Needed {
            log.enter(ApplyState::InstallingCertificate);
            let attached = www_certificate::install(&raw, &self.device_config, &found, log).await;
            if let Some(certificate) = attached
                && matches!(self.path, crate::device::Path::Routed)
                && www_certificate::www_ssl_on(&raw).await
            {
                tokio::time::sleep(www_certificate::STALE_CHECK_AFTER).await;
                if www_certificate::webfig_signs_tls12_right(self.address).await == Some(false) {
                    log::warn!(
                        "{}: www-ssl sends another certificate than {certificate}, signing with its key",
                        self.device_config.name()
                    );
                    log.emit(www_certificate::WwwCertificateStale { certificate });
                }
            }
            log.enter(ApplyState::Planning);
        }
        Ok(())
    }
    /// The diff to apply, planned (`ApplyPlanned`), for this device alone: no OSPF segment with
    /// another end moves (`ospf_auth`); an empty one is nothing to do.
    pub(crate) async fn plan_apply(&self, log: &Log) -> Result<PlannedApply, Error> {
        let read = self.read_plan(&BTreeSet::new()).await?;
        let decision = ospf_auth::decide_alone(read.ospf.as_ref());
        self.plan_from(read, decision, log)
    }
    /// What the plan reads from the device: the config, generated, and what the decision on its
    /// OSPF segments needs; [`Self::plan_from`] then plans with the decision. `batch`: the
    /// addresses of the other members of its batch (`DeviceCfg::generate_live`).
    pub(crate) async fn read_plan(&self, batch: &BTreeSet<IpAddr>) -> Result<PlanRead, Error> {
        let mut cfg = DeviceCfg::fetch(&self.login.client, &self.device_config).await?;
        cfg.generate_live(
            &self.device_config,
            &self.login.client,
            batch,
            CertificateSeen::AsRead,
        )
        .await?;
        let ospf = cfg
            .read_ospf(&self.device_config, &self.login.client)
            .await?;
        Ok(PlanRead {
            cfg,
            ospf: Some(ospf),
        })
    }
    /// The diff to apply from what [`Self::read_plan`] read, with `decision` on the OSPF
    /// segments, planned (`ApplyPlanned`); the checks after it keep the decision.
    pub(crate) fn plan_from(
        &self,
        read: PlanRead,
        decision: ospf_auth::Decision,
        log: &Log,
    ) -> Result<PlannedApply, Error> {
        let mut cfg = read.cfg;
        cfg.take_ospf_decision(&decision);
        *self.ospf_decision.lock_anyway() = decision;
        let mutations = cfg.sorted_mutations()?;
        let script = render_script(&mutations)?;
        let restarts_radio = restarts_radio(&mutations);
        let tables = crate::device::site_diff::table_changes(&mutations).into();
        drop(mutations);
        log.emit(ApplyPlanned {
            script: script.clone(),
            tables,
        });
        Ok(PlannedApply {
            cfg,
            script,
            restarts_radio,
        })
    }
    /// What is left of the diff once the device is in line, or `settled` has passed: `None`
    /// while it isn't, or can't be reached.
    pub(crate) async fn check_applied(&self, settled: Instant) -> Option<Result<Script, Error>> {
        match self.remaining().await {
            Ok(script) if script.is_empty() || Instant::now() >= settled => Some(Ok(script)),
            _ => None,
        }
    }
    /// Takes the fallback away (`FallbackStopped`), trying until shortly before it `fires`
    /// (`FallbackLeft`), unless it fires within seconds (`FallbackLeft` `Due`) or has fired
    /// (`FallbackFired`); when it fires is known where the script brought it forward
    /// (`rearmed`). Cancelled between the tries, the fallback stays.
    pub(crate) async fn stop_fallback(
        &self,
        fires: Instant,
        delay: Duration,
        rearmed: Option<Rearmed>,
        log: &Log,
    ) -> Result<(), Error> {
        let give_up = give_up(fires);
        loop {
            let disarmed = match self.connect_again().await {
                Ok(raw) => fallback::disarm_unless_due(&raw, rearmed).await,
                Err(error) => Err(error),
            };
            let after = || delay.saturating_sub(fires.saturating_duration_since(Instant::now()));
            match disarmed {
                Ok(Disarmed::Due(fires_in)) => {
                    fallback_left(
                        log,
                        Instant::now() + fires_in,
                        FallbackLeftReason::Due,
                        None,
                    );
                    return Ok(());
                }
                Ok(Disarmed::Gone) => {
                    log.emit(FallbackFired {
                        after: after().into(),
                    });
                    return Ok(());
                }
                Ok(Disarmed::Stopped) => {
                    log.emit(FallbackStopped {
                        after: after().into(),
                    });
                    return Ok(());
                }
                Err(error) if Instant::now() >= give_up => {
                    fallback_left(log, fires, FallbackLeftReason::NotStopped, Some(&error));
                    return Ok(());
                }
                Err(error) => info!(
                    "{}: fallback not stopped yet: {error}",
                    self.device_config.name()
                ),
            }
            if log
                .unless_cancelled(tokio::time::sleep(Duration::from_secs(3)))
                .await
                .is_err()
            {
                fallback_left(log, fires, FallbackLeftReason::Cancelled, None);
                return Err(Error::Cancelled);
            }
        }
    }
    /// What follows an apply: a controller provisions its CAPs' radios again.
    pub(crate) async fn after_apply(&self, planned: &PlannedApply, log: &Log) -> Result<(), Error> {
        self.after_script(&planned.reprovisioned(), log).await
    }
    /// [`Self::after_apply`] with the radios to provision again (`reprovisioned_tables`); a
    /// device logged in with the previous password gets the current one
    /// ([`Self::set_current_password`]), before the other partition copies the config.
    pub(crate) async fn after_script(
        &self,
        reprovision: &[CapsmanRadios],
        log: &Log,
    ) -> Result<(), Error> {
        if self.device_config.wlan_controller_of().is_some() {
            log.check()?;
            self.reprovision(reprovision, log).await;
        }
        self.set_current_password(log).await;
        Ok(())
    }
    /// Sets the credentials' current password where the login went with the previous one
    /// (`PasswordSet`), over the API: the password stays out of the script. Only after the
    /// fallback is gone, whose backup would bring the previous one back. The connections of
    /// this handle log in with the previous one still; the job's end drops the login facts.
    pub(crate) async fn set_current_password(&self, log: &Log) {
        if self.password() != Password::Previous {
            return;
        }
        let set = async {
            let crate::device::UserPassword { user, password } =
                crate::device::resolve(&self.credentials, Password::Current)?;
            let raw = self.connect_again().await?;
            let set = action::UserPassword {
                user,
                password: password.unwrap_or_default(),
            };
            act(&raw, &set).await?;
            Ok::<_, Error>(user)
        };
        let user = self.credentials_user();
        match set.await {
            Ok(_) => log.emit(PasswordSet { user, error: None }),
            Err(error) => {
                warn!("password of {} not set: {error}", self.device_config.name());
                log.emit(PasswordSet {
                    user,
                    error: Some(ErrorInfo::from(&error)),
                })
            }
        }
    }
    /// Provisions the radios of `tables` (`reprovisioned_tables`) again, which reconnects the
    /// CAPs' clients.
    async fn reprovision(&self, tables: &[CapsmanRadios], log: &Log) {
        if tables.is_empty() {
            return;
        }
        let failed = |table: CapsmanRadios, error: Error| RadiosReprovisioned {
            table,
            count: 0,
            error: Some(ErrorInfo::from(&error)),
        };
        let raw = match self.connect_again().await {
            Ok(raw) => raw,
            Err(error) => return log.emit(failed(tables[0], error)),
        };
        for &table in tables {
            match provision_radios(&raw, table).await {
                Ok(0) => {}
                Ok(count) => log.emit(RadiosReprovisioned {
                    table,
                    count: count as u32,
                    error: None,
                }),
                Err(error) => log.emit(failed(table, error)),
            }
        }
    }
    /// The packages besides `routeros` the device needs (`needed_radio_package`), read with
    /// `raw`; none on a CHR, which has no RouterBOARD.
    pub async fn wanted_packages(&self, raw: &impl Reads) -> Result<Box<[Box<str>]>, Error> {
        let model = <SystemRouterboardState as SingleResource>::fetch(raw)
            .await
            .ok()
            .flatten()
            .map(|routerboard| routerboard.model.0);
        let needed = model
            .as_deref()
            .and_then(|model| needed_radio_package(&self.device_config, model));
        // a legacy CAPsMAN NetBox doesn't know of (its CAPs' radios aren't in NetBox) stays
        // as it is (`DeviceCfg::fetch`), so does the package it runs in
        let needed = match needed {
            None if runs_legacy_capsman(raw).await => Some(RadioPackage::Wireless),
            needed => needed,
        };
        Ok(needed
            .map(|package| package.name().into())
            .into_iter()
            .collect())
    }
    /// Whether the checks keep the watch address as the device has it (`radio_hold`).
    pub(crate) fn hold_watchdog(&self, held: bool) {
        self.watchdog_held.store(held, Ordering::Relaxed);
    }
    /// What the watch address is to be after `radio_hold`: as NetBox has it where that answers
    /// (none, where it has none), else `old`, as the device had it.
    pub(crate) async fn watch_after_hold(
        &self,
        raw: &impl Reads,
        old: &Watching,
    ) -> Result<Watching, Error> {
        let mut cfg = DeviceCfg::fetch(raw, &self.device_config).await?;
        cfg.generate_for(&self.device_config)?;
        Ok(
            match cfg.base_target.watchdog.watch_address.value().copied() {
                None => Watching::default(),
                Some(address) if answering(raw, &[address]).await.contains(&address) => Watching {
                    watch_address: Some(address.to_string().into()),
                    poe_pings: Vec::new(),
                },
                Some(_) => old.clone(),
            },
        )
    }
    /// The diff of a fresh look at the device.
    pub(crate) async fn remaining_diff(&self) -> Result<Script, Error> {
        self.remaining().await
    }
    /// The diff left, over a new connection, within [`CHECK_TIMEOUT`]: the apply checks
    /// every few seconds, and a device reached again only for a short while must be caught.
    async fn remaining(&self) -> Result<Script, Error> {
        tokio::time::timeout(CHECK_TIMEOUT, async {
            let client = self.connect_again().await?;
            let mut cfg = DeviceCfg::fetch(&client, &self.device_config).await?;
            // the plan set what the batch's addresses gave, which answer by now or stay
            cfg.generate_live(
                &self.device_config,
                &client,
                &BTreeSet::new(),
                CertificateSeen::AsRead,
            )
            .await?;
            cfg.take_ospf_decision(&self.ospf_decision.lock_anyway());
            if self.watchdog_held.load(Ordering::Relaxed) {
                cfg.base_target.watchdog.watch_address =
                    cfg.base_current.watchdog.watch_address.clone();
            }
            cfg.script()
        })
        .await
        .unwrap_or(Err(Error::Timeout(self.address)))
    }
}

/// Whether `/caps-man/manager` is on (it fails without `wireless`).
async fn runs_legacy_capsman(raw: &impl Reads) -> bool {
    <CapsManManagerCfg as SingleResource>::fetch(raw)
        .await
        .ok()
        .flatten()
        .is_some_and(|manager| manager.enabled)
}
