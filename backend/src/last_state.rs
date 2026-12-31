//! Scope: The last state read of each device, kept in `state_dir` over restarts; not the
//! reading (`network_state::device_data`) nor what is kept for a while only (`facts`).
//!
//! A list or a head shows a device at once, without asking it (docs/concepts/ui.md, „Schnell:
//! keine View wartet auf Geräte“, U2): whether it was reached when read last, its RouterOS,
//! board and figures, and when that was. Every reading of health and resources notes its
//! outcome here (the map, „Zustand“, `/metrics`); a device not reached keeps what was read when
//! it was. Kept in memory and in `state_dir/last_state.json`, written at most every
//! [`SAVE_EVERY`] and whenever a device is reached or lost, so a restart starts with it.
//!
//! Times are wall-clock seconds since the epoch, as they outlive the process; only ages go to
//! the frontend.
use crate::{
    graphql::scalars::{ScalarDuration, ScalarU64},
    lock::LockAnyway,
    network_state::device_data::Resources,
    saved_job::state_file,
    topology::DeviceId,
};
use async_graphql::SimpleObject;
use log::warn;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod test;

/// How often the file is written at most while nothing is reached or lost.
pub const SAVE_EVERY: Duration = Duration::from_secs(60);

/// What was read of a device last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// when it was read last, reached or not
    pub read_at: u64,
    /// whether that reading reached it
    pub reached: bool,
    /// when it was reached last; none if never
    pub reached_at: Option<u64>,
    /// as of `reached_at`
    pub resources: Option<KeptResources>,
}

/// The figures of `/system/resource` as of the last reading that reached the device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptResources {
    pub routeros: Box<str>,
    pub board: Box<str>,
    pub uptime: u64,
    pub cpu_load: u32,
    pub free_memory: u64,
    pub total_memory: u64,
    pub free_hdd_space: u64,
    pub total_hdd_space: u64,
}

impl From<&Resources> for KeptResources {
    fn from(resources: &Resources) -> Self {
        Self {
            routeros: resources.version.clone(),
            board: resources.board_name.clone(),
            uptime: resources.uptime.as_secs(),
            cpu_load: resources.cpu_load,
            free_memory: resources.free_memory,
            total_memory: resources.total_memory,
            free_hdd_space: resources.free_hdd_space,
            total_hdd_space: resources.total_hdd_space,
        }
    }
}

/// The outcome of one reading.
#[derive(Debug, Clone)]
pub enum Reading<'a> {
    /// reached; the resources where `/system/resource` answered
    Reached(Option<&'a Resources>),
    NotReached,
}

/// `kept` after `reading` at `now`: a reading not reaching the device keeps what was read
/// when it was.
pub fn after(kept: Option<&Kept>, reading: Reading<'_>, now: u64) -> Kept {
    let mut next = kept.cloned().unwrap_or_default();
    next.read_at = now;
    match reading {
        Reading::Reached(resources) => {
            next.reached = true;
            next.reached_at = Some(now);
            if let Some(resources) = resources {
                next.resources = Some(resources.into());
            }
        }
        Reading::NotReached => next.reached = false,
    }
    next
}

struct Store {
    devices: BTreeMap<DeviceId, Kept>,
    /// when the file was written last
    saved_at: Option<u64>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| {
    Mutex::new(Store {
        devices: load().unwrap_or_default(),
        saved_at: None,
    })
});

/// Whether the file is written after a change at `now`: when a device was reached or lost,
/// else at most every [`SAVE_EVERY`].
pub fn save_due(saved_at: Option<u64>, flipped: bool, now: u64) -> bool {
    flipped || saved_at.is_none_or(|saved| now.saturating_sub(saved) >= SAVE_EVERY.as_secs())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Notes the outcome of reading `device`.
pub fn note(device: DeviceId, reading: Reading<'_>) {
    let now = now();
    let mut store = STORE.lock_anyway();
    let before = store.devices.get(&device);
    let was_reached = before.map(|kept| kept.reached);
    let next = after(before, reading, now);
    let flipped = was_reached != Some(next.reached);
    store.devices.insert(device, next);
    if save_due(store.saved_at, flipped, now) {
        store.saved_at = Some(now);
        save(&store.devices);
    }
}

/// What was read of `device` last; none if it never was.
pub fn of(device: DeviceId) -> Option<Kept> {
    STORE.lock_anyway().devices.get(&device).cloned()
}

fn file() -> Option<PathBuf> {
    state_file("last_state.json")
}

fn load() -> Option<BTreeMap<DeviceId, Kept>> {
    let path = file()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| warn!("{} not read: {error}", path.display()))
        .ok()
}

/// Writes `devices` (a temporary file, then renamed); a failure only goes to the log: a
/// restart then starts with less.
fn save(devices: &BTreeMap<DeviceId, Kept>) {
    let Some(path) = file() else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    let written = std::fs::File::create(&temporary).and_then(|file| {
        serde_json::to_writer(&file, devices)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    });
    if let Err(error) = written {
        warn!("Cannot save the last states: {error}");
    }
}

/// What was read of a device last, for GraphQL (`DeviceAccess.lastState`): no device is asked.
#[derive(Debug, Clone, SimpleObject)]
pub struct LastState {
    /// how long ago it was read last
    age: ScalarDuration,
    /// whether that reading reached it
    reached: bool,
    /// how long ago it was reached last; none if never
    reached_age: Option<ScalarDuration>,
    /// RouterOS as of the last reading that reached it
    routeros: Option<String>,
    /// `board-name` as of then
    board: Option<String>,
    /// the uptime then
    uptime: Option<ScalarDuration>,
    cpu_load: Option<u32>,
    free_memory: Option<ScalarU64>,
    total_memory: Option<ScalarU64>,
    free_hdd_space: Option<ScalarU64>,
    total_hdd_space: Option<ScalarU64>,
}

impl LastState {
    /// `kept` as seen at `now`.
    pub fn at(kept: &Kept, now: u64) -> Self {
        let age = |at: u64| ScalarDuration::from(Duration::from_secs(now.saturating_sub(at)));
        let resources = kept.resources.as_ref();
        Self {
            age: age(kept.read_at),
            reached: kept.reached,
            reached_age: kept.reached_at.map(age),
            routeros: resources.map(|r| r.routeros.to_string()),
            board: resources.map(|r| r.board.to_string()),
            uptime: resources.map(|r| Duration::from_secs(r.uptime).into()),
            cpu_load: resources.map(|r| r.cpu_load),
            free_memory: resources.map(|r| r.free_memory.into()),
            total_memory: resources.map(|r| r.total_memory.into()),
            free_hdd_space: resources.map(|r| r.free_hdd_space.into()),
            total_hdd_space: resources.map(|r| r.total_hdd_space.into()),
        }
    }

    /// What was read of `device` last, now.
    pub fn of(device: DeviceId) -> Option<Self> {
        of(device).map(|kept| Self::at(&kept, now()))
    }
}
