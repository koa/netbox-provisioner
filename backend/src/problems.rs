//! Scope: The open problems of the network, a site or a device as one list, from what is kept
//! (NetBox's findings, the devices' last state, the last condition read); not finding them
//! (`topology::findings`, `last_state`, `network_state::condition`).
//!
//! docs/concepts/ui.md (U2, „Probleme“): every view of a container shows its objects' open
//! problems in one table, the worst first, each with where to look at it. Nothing here asks a
//! device, so the list is there at once; each problem says how old the reading behind it is.
//! A device not reached when read last is a problem of its own (`NotReached`, from
//! `last_state`), so the condition's `Unreachable` is left out: it is the same fact, read less
//! often.
use crate::{
    graphql::scalars::ScalarDuration,
    last_state::Kept,
    lock::LockAnyway,
    network_state::condition::{ConditionFinding, ConditionKind},
    topology::{
        DeviceId, LocationId, SiteId, Topology,
        access::{AccessTopology, device::DeviceAccess},
        findings::{DeviceRef, Finding, Severity, device_ref},
    },
};
use async_graphql::{Enum, SimpleObject, Union};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod test;

/// Whose problems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Network,
    Site(SiteId),
    /// the devices at the location and at those in it
    Location(LocationId),
    Device(DeviceId),
}

/// Where a problem is looked at: the view of its device, else of the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Enum)]
pub enum ProblemView {
    /// the device's overview
    DeviceOverview,
    /// the device's ports, where its interfaces carry their findings
    DevicePorts,
    /// the network's problems: a finding about no device
    NetworkProblems,
}

/// The provisioner didn't reach the device when it read it last.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NotReached {
    /// how long ago it was reached last; none if never
    pub reached_age: Option<ScalarDuration>,
}

#[derive(Debug, Clone, PartialEq, Union)]
pub enum ProblemWhat {
    /// what NetBox says of itself (`topology::findings`)
    Finding(Finding),
    /// what the last „Zustand“ read found (`network_state::condition`)
    Condition(ConditionFinding),
    NotReached(NotReached),
}

#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct Problem {
    pub severity: Severity,
    /// the devices it concerns, the one to look at first; none for the network
    pub devices: Vec<DeviceRef>,
    pub view: ProblemView,
    pub what: ProblemWhat,
    /// how old the reading is it comes from; none for NetBox's findings (they are as of the
    /// topology)
    pub age: Option<ScalarDuration>,
    /// where its first device is: its site's name and its location's path, the outermost
    /// first; empty for the network
    pub place: Vec<String>,
}

/// How bad a finding of the condition is.
pub fn condition_severity(kind: ConditionKind) -> Severity {
    match kind {
        ConditionKind::Unreachable | ConditionKind::LinkDown | ConditionKind::NoDefaultRoute => {
            Severity::Error
        }
        ConditionKind::LinkIpv6Down
        | ConditionKind::UplinkLoss
        | ConditionKind::SignalBad
        | ConditionKind::PoeMismatch => Severity::Warning,
        ConditionKind::SignalWeak | ConditionKind::Rebooted | ConditionKind::PoeNoLoad => {
            Severity::Hint
        }
    }
}

/// Where a finding of the condition is looked at.
fn condition_view(kind: ConditionKind) -> ProblemView {
    match kind {
        ConditionKind::LinkDown
        | ConditionKind::LinkIpv6Down
        | ConditionKind::PoeMismatch
        | ConditionKind::PoeNoLoad => ProblemView::DevicePorts,
        ConditionKind::Unreachable
        | ConditionKind::NoDefaultRoute
        | ConditionKind::UplinkLoss
        | ConditionKind::SignalBad
        | ConditionKind::SignalWeak
        | ConditionKind::Rebooted => ProblemView::DeviceOverview,
    }
}

/// The findings of the last condition read of each device, with when that was (seconds since
/// the epoch); in memory only, the next read brings them back.
#[derive(Debug, Clone, Default)]
pub struct ConditionSnapshot {
    devices: BTreeMap<DeviceId, (u64, Vec<ConditionFinding>)>,
}

impl ConditionSnapshot {
    /// A read of `candidates` at `now` found `findings`: each candidate's findings are those,
    /// none if it has none.
    pub fn read(&mut self, candidates: &[DeviceId], findings: &[ConditionFinding], now: u64) {
        for device in candidates {
            self.devices.insert(*device, (now, Vec::new()));
        }
        for finding in findings {
            if let Some((_, own)) = self.devices.get_mut(&DeviceId(finding.device.id)) {
                own.push(finding.clone());
            }
        }
    }
}

static CONDITION: LazyLock<Mutex<ConditionSnapshot>> = LazyLock::new(Mutex::default);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Notes what a condition read of `candidates` found (`network_state::condition`).
pub fn note_condition(candidates: &[DeviceId], findings: &[ConditionFinding]) {
    CONDITION.lock_anyway().read(candidates, findings, now());
    // the problems shown live take the new findings
    crate::facts::announce(crate::facts::Change::Condition);
}

/// The open problems of `scope`, the worst first, then by device name.
pub fn problems(topology: &Arc<Topology>, scope: Scope) -> Vec<Problem> {
    crate::facts::note_condition_read();
    let condition = CONDITION.lock_anyway().clone();
    let devices = scoped_devices(topology, scope);
    let last = devices
        .iter()
        .filter_map(|device| Some((device.id(), crate::last_state::of(device.id())?)))
        .collect();
    collect(topology, scope, &devices, &condition, &last, now())
}

/// The devices of `scope`.
fn scoped_devices(topology: &Arc<Topology>, scope: Scope) -> Vec<DeviceAccess> {
    match scope {
        Scope::Network => topology.list_devices().collect(),
        Scope::Site(site) => topology
            .list_devices()
            .filter(|device| device.data().and_then(|data| data.site) == Some(site))
            .collect(),
        Scope::Location(location) => topology
            .list_devices()
            .filter(|device| in_location(topology, device, location))
            .collect(),
        Scope::Device(id) => topology.get_device_by_id(&id).into_iter().collect(),
    }
}

/// Whether `device` is at `location` or at one in it: at the same site, its location's path
/// starting with that location's.
pub(crate) fn in_location(
    topology: &Arc<Topology>,
    device: &DeviceAccess,
    location: LocationId,
) -> bool {
    let Some(wanted) = topology.locations().get(&location) else {
        return false;
    };
    let Some(own) = device
        .location_id()
        .and_then(|id| topology.locations().get(&id))
    else {
        return false;
    };
    own.site == wanted.site && own.path.starts_with(&wanted.path)
}

/// Where `device` is: its site's name, then its location's path.
fn place_of(topology: &Arc<Topology>, device: DeviceId) -> Vec<String> {
    let Some(device) = topology.get_device_by_id(&device) else {
        return Vec::new();
    };
    device
        .site()
        .map(|site| site.name().to_string())
        .filter(|name| !name.is_empty())
        .into_iter()
        .chain(device.location().iter().map(ToString::to_string))
        .collect()
}

/// The pure part of [`problems`]: testable with a hand-built topology and readings.
pub(crate) fn collect(
    topology: &Arc<Topology>,
    scope: Scope,
    devices: &[DeviceAccess],
    condition: &ConditionSnapshot,
    last: &BTreeMap<DeviceId, Kept>,
    now: u64,
) -> Vec<Problem> {
    let age = |at: u64| {
        Some(ScalarDuration::from(Duration::from_secs(
            now.saturating_sub(at),
        )))
    };
    let in_scope = |id: &DeviceId| devices.iter().any(|device| device.id() == *id);
    let reference = |id: &DeviceId| topology.get_device_by_id(id).map(|d| device_ref(&d));
    let mut problems = Vec::new();
    // hints may be intended and stay in the site's view of NetBox's findings
    for finding in topology
        .findings()
        .iter()
        .filter(|finding| finding.severity != Severity::Hint)
    {
        let concerns = match scope {
            Scope::Network => true,
            _ => finding.devices.iter().any(in_scope),
        };
        if !concerns {
            continue;
        }
        let view = if finding.devices.is_empty() {
            ProblemView::NetworkProblems
        } else {
            ProblemView::DevicePorts
        };
        problems.push(Problem {
            severity: finding.severity,
            devices: finding.devices.iter().filter_map(reference).collect(),
            view,
            what: ProblemWhat::Finding(finding.clone()),
            age: None,
            place: Vec::new(),
        });
    }
    for device in devices {
        let id = device.id();
        if let Some(kept) = last.get(&id).filter(|kept| !kept.reached) {
            problems.push(Problem {
                severity: Severity::Error,
                devices: vec![device_ref(device)],
                view: ProblemView::DeviceOverview,
                what: ProblemWhat::NotReached(NotReached {
                    reached_age: kept.reached_at.and_then(age),
                }),
                age: age(kept.read_at),
                place: Vec::new(),
            });
        }
        let Some((read_at, findings)) = condition.devices.get(&id) else {
            continue;
        };
        for finding in findings {
            if finding.kind == ConditionKind::Unreachable {
                continue;
            }
            let mut concerned = vec![finding.device.clone()];
            if let Some(link) = &finding.link
                && link.b.device.id != finding.device.id
            {
                concerned.push(link.b.device.clone());
            }
            problems.push(Problem {
                severity: condition_severity(finding.kind),
                devices: concerned,
                view: condition_view(finding.kind),
                what: ProblemWhat::Condition(finding.clone()),
                age: age(*read_at),
                place: Vec::new(),
            });
        }
    }
    for problem in &mut problems {
        problem.place = problem
            .devices
            .first()
            .map(|device| place_of(topology, DeviceId(device.id)))
            .unwrap_or_default();
    }
    problems.sort_by(|a, b| {
        let name = |p: &Problem| {
            p.devices
                .first()
                .map(|d| d.name.clone())
                .unwrap_or_default()
        };
        a.severity.cmp(&b.severity).then_with(|| {
            crate::topology::natural::naturalize(&name(a))
                .cmp(&crate::topology::natural::naturalize(&name(b)))
        })
    });
    problems
}
