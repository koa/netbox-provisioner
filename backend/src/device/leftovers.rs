//! Scope: What a job left on a device and clearing it; not the jobs that leave it.
//!
//! What a job left on a device when it didn't see its work to the end (cancelled, the
//! provisioner restarted or the device unreached): the scheduler entries of the apply fallback,
//! the update fallback, the watchdogs' safety net and a Netinstall's on its neighbor, the apply's
//! script still running and uploaded packages, which install at the next boot. The script itself stays after every
//! apply (the next one replaces it), so only a running one counts, and it ends by itself. The device page shows them, each with what the operator can
//! do about it (`docs/jobs.md`); nothing is cleared by itself.
//!
//! A device mode change waiting for its confirmation is no leftover: RouterOS cancels it when
//! the connection of its job closes.
use crate::{
    Error,
    device::{
        access::act,
        dependency::PowerChain,
        netinstall::neighbor,
        reboot::{self, REBOOT_TIMEOUT, Reboot, RebootReason},
        ros::{apply::APPLY_SCRIPT, fallback},
        update::{DeviceLink, read_state},
        update_fallback, watchdog,
    },
    device_state::CleanupState,
    job::Log,
};
use async_graphql::{Enum, SimpleObject};
use mikrotik_model::{
    action::Execute,
    command::Reads,
    model::{File, FileByName, SystemScheduler, SystemScriptJobState},
    resource::{ResourceMutation, apply_mutation, collect_resource},
};
use tokio::time::Instant;

/// What is left on the device; `None` fields aren't there.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct Leftovers {
    /// loads the config from before an apply and reboots
    pub apply_fallback: Option<ScheduledLeft>,
    /// boots the partition from before an update
    pub update_fallback: Option<ScheduledLeft>,
    /// restores the watchdogs suspended for an update or a radio change
    pub watchdogs: Option<WatchdogsLeft>,
    /// takes away the bridge and the VXLAN a Netinstall through this neighbor set up, an hour
    /// after its start: until then the port's frames go to the provisioner
    pub netinstall: Option<ScheduledLeft>,
    /// the script of an apply runs (`/system/script/job`); it ends by itself
    pub apply_script_running: bool,
    /// `.npk` files in the root, installed at the next boot (`installs_at_boot`)
    pub packages: Box<[PackageLeft]>,
}

impl Leftovers {
    /// What of it the journal follows (`crate::journal::observe`): the fallbacks, and the
    /// watchdogs' safety net unless a job of another device holds them.
    pub fn journal_left(&self) -> Vec<i18n::journal::Left> {
        use i18n::journal::Left;
        [
            (self.apply_fallback.is_some(), Left::ApplyFallback),
            (self.update_fallback.is_some(), Left::UpdateFallback),
            (
                self.watchdogs.as_ref().is_some_and(|w| w.held_by.is_none()),
                Left::WatchdogSafetyNet,
            ),
        ]
        .into_iter()
        .filter_map(|(is, left)| is.then_some(left))
        .collect()
    }
    pub fn is_empty(&self) -> bool {
        self.apply_fallback.is_none()
            && self.update_fallback.is_none()
            && self.watchdogs.is_none()
            && self.netinstall.is_none()
            && !self.apply_script_running
            && self.packages.is_empty()
    }
}

/// A scheduler entry of the provisioner.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct ScheduledLeft {
    /// `next-run` as the device reports it (by its clock, which may have jumped since); `None`
    /// for an entry run at startup
    pub next_run: Option<Box<str>>,
}

#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct WatchdogsLeft {
    pub next_run: Option<Box<str>>,
    pub watching: watchdog::Watching,
    /// a running job of another device suspended them and restores them at its end; they
    /// aren't a leftover then, and can't be restored meanwhile (`LEFTOVER_HELD`)
    pub held_by: Option<crate::job::WatchdogsHeld>,
}

#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct PackageLeft {
    pub file: Box<str>,
    /// bytes, as the device reports them
    pub size: Option<Box<str>>,
}

/// What the operator can do about a leftover.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
pub enum LeftoverAction {
    /// take the apply fallback away: the config as it is stays
    StopApplyFallback,
    /// load the config from before the apply now (the device reboots)
    ApplyFallbackNow,
    /// take the update fallback away: the RouterOS running stays
    StopUpdateFallback,
    /// set the watchdogs as the safety net would
    RestoreWatchdogs,
    /// remove the uploaded packages
    RemovePackages,
    /// take away what a Netinstall set up on the neighbor now, as its scheduler entry would
    TakeAwayNetinstall,
}

/// The leftover is taken care of.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct LeftoverCleared {
    pub action: LeftoverAction,
}

/// Reads what is left on the device.
pub async fn read(device: &impl Reads) -> Result<Leftovers, Error> {
    let files = collect_resource::<File>(device).await?;
    let schedulers = collect_resource::<SystemScheduler>(device).await?;
    let scheduled = |name: &str| {
        schedulers
            .iter()
            .find(|entry| *entry.cfg.name.0 == *name.as_bytes())
            .map(|entry| ScheduledLeft {
                next_run: entry
                    .status
                    .next_run
                    .as_ref()
                    .map(ToString::to_string)
                    .filter(|run| !run.is_empty())
                    .map(Box::from),
            })
    };
    let watchdogs = scheduled(watchdog::NAME).and_then(|entry| {
        watchdog::pending_in(&schedulers).map(|watching| WatchdogsLeft {
            next_run: entry.next_run,
            watching,
            held_by: None,
        })
    });
    let apply_script_running = collect_resource::<SystemScriptJobState>(device)
        .await?
        .iter()
        .any(|job| {
            job.script
                .as_ref()
                .is_some_and(|script| *script.0 == *APPLY_SCRIPT.as_bytes())
        });
    let packages = files
        .iter()
        .filter(|file| installs_at_boot(&file.cfg.name.to_string()))
        .map(|file| PackageLeft {
            file: file.cfg.name.to_string().into(),
            size: file.status.size.map(|size| size.to_string().into()),
        })
        .collect();
    Ok(Leftovers {
        apply_fallback: scheduled(fallback::NAME),
        update_fallback: scheduled(update_fallback::NAME),
        watchdogs,
        netinstall: scheduled(neighbor::SCHEDULER),
        apply_script_running,
        packages,
    })
}

/// The `.npk` files on the device that install at the next boot.
async fn packages(device: &impl Reads) -> Result<Vec<File>, Error> {
    Ok(collect_resource::<File>(device)
        .await?
        .into_iter()
        .filter(|file| installs_at_boot(&file.cfg.name.to_string()))
        .collect())
}

/// Whether RouterOS installs the file at the next boot: a package in the root, where an update
/// uploads it. One in a directory stays: a CAPsMAN router keeps the packages of its CAPs there
/// (`sd1-part1/upgrade/…`, its `upgrade-policy`), on purpose.
fn installs_at_boot(name: &str) -> bool {
    name.ends_with(".npk") && !name.contains('/')
}

/// Does `action` on the device `link` reaches (`name` for the errors). Loading the fallback now
/// reboots the device, so it waits as a reboot does for the devices it powers (`power`).
pub async fn clear(
    link: &impl DeviceLink,
    name: &str,
    action: LeftoverAction,
    power: &PowerChain,
    log: &Log,
) -> Result<(), Error> {
    log.enter(CleanupState::Clearing);
    let device = link.api().await?;
    let gone = || Error::LeftoverGone(name.into());
    match action {
        LeftoverAction::StopApplyFallback => fallback::disarm(&device).await?,
        LeftoverAction::ApplyFallbackNow => {
            // what the scheduler would run: remove itself, load the backup (which reboots)
            let on_event = collect_resource::<SystemScheduler>(&device)
                .await?
                .iter()
                .find(|entry| *entry.cfg.name.0 == *fallback::NAME.as_bytes())
                .and_then(|entry| entry.cfg.on_event.as_ref().map(ToString::to_string))
                .ok_or_else(gone)?;
            // what the device powers goes down with it
            log.enter(CleanupState::WaitingForChain);
            let _rebooting = log.unless_cancelled(power.rebooting(log)).await?;
            let before = read_state(&device).await?.uptime;
            let sent = Instant::now();
            act(&device, &Execute { script: &on_event }).await?;
            drop(device);
            log.enter(CleanupState::Rebooting);
            log.emit(Reboot {
                reason: RebootReason::ApplyFallback,
                timeout: REBOOT_TIMEOUT.into(),
            });
            reboot::wait_until_back(link, log, before, sent, REBOOT_TIMEOUT, |_| Some(())).await?;
        }
        LeftoverAction::StopUpdateFallback => update_fallback::remove_scheduler(&device).await?,
        LeftoverAction::RestoreWatchdogs => {
            let watching = watchdog::pending(&device).await?.ok_or_else(gone)?;
            watchdog::restore(&device, &watching).await?;
        }
        LeftoverAction::RemovePackages => {
            for file in packages(&device).await? {
                let remove = ResourceMutation::remove::<FileByName>(&file.cfg.name);
                apply_mutation(&device, &remove).await?;
            }
        }
        LeftoverAction::TakeAwayNetinstall => {
            // a Netinstall is a job of this device, so none runs now
            let script = neighbor::leftover(&device).await?.ok_or_else(gone)?;
            neighbor::run_take_away(&device, &script).await?;
        }
    }
    log.emit(LeftoverCleared { action });
    Ok(())
}

#[cfg(test)]
mod test {
    use super::installs_at_boot;

    #[test]
    fn only_a_package_in_the_root_installs() {
        assert!(installs_at_boot("routeros-7.23.8-arm.npk"));
        // the packages a CAPsMAN router keeps for its CAPs
        assert!(!installs_at_boot(
            "sd1-part1/upgrade/routeros-7.23.7-arm.npk"
        ));
        assert!(!installs_at_boot("routeros-7.23.8-arm.npk.txt"));
    }
}
