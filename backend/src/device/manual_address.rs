//! Scope: The addresses an admin typed in for a device NetBox has no way to yet, kept in
//! `state_dir`; not finding a way to a device (`DeviceAccess::connect`).
//!
//! A router running a configuration by hand, without the loopback NetBox gives it, answers only
//! at an address of that configuration (442 to 444, 2026-12-20). An admin types it in on the
//! device page; once a login there went, every other access takes it too (`find_way` adds it to
//! the ways, the one that went lately first), not only that page's. It goes when the primary IP
//! answers (the device runs NetBox's configuration now): while connections take the address,
//! the primary IP is tried in the background now and then ([`probe_due`]). Or an admin forgets
//! it on the device page.
use crate::{lock::LockAnyway, saved_job::state_file, topology::DeviceId};
use log::{info, warn};
use std::{
    collections::{BTreeMap, HashMap},
    net::IpAddr,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::time::Instant;

/// The address kept for each device, as `state_dir/manual_addresses.json` has it.
static KEPT: LazyLock<Mutex<BTreeMap<DeviceId, IpAddr>>> =
    LazyLock::new(|| Mutex::new(load().unwrap_or_default()));

/// When the primary IP of each device was tried last while its address was kept.
static PROBED: LazyLock<Mutex<HashMap<DeviceId, Instant>>> = LazyLock::new(Default::default);

/// How often the primary IP of a device with a kept address is tried, at most.
pub const PROBE_EVERY: Duration = Duration::from_secs(300);

fn file() -> Option<PathBuf> {
    state_file("manual_addresses.json")
}

fn load() -> Option<BTreeMap<DeviceId, IpAddr>> {
    let path = file()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| warn!("{} not read: {error}", path.display()))
        .ok()
}

/// Writes `kept` (a temporary file, then renamed); a failure only goes to the log: the address
/// then holds until a restart.
fn save(kept: &BTreeMap<DeviceId, IpAddr>) {
    let Some(path) = file() else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    let written = std::fs::File::create(&temporary).and_then(|file| {
        serde_json::to_writer_pretty(&file, kept)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    });
    if let Err(error) = written {
        warn!("Cannot save the manual addresses: {error}");
    }
}

/// The address kept for `device`, if any.
pub fn kept(device: DeviceId) -> Option<IpAddr> {
    KEPT.lock_anyway().get(&device).copied()
}

/// A login to `device` at `address`, typed in and none of NetBox's, went: every access takes it
/// from now on.
pub fn went(device: DeviceId, name: &str, address: IpAddr) {
    let mut kept = KEPT.lock_anyway();
    if kept.insert(device, address) != Some(address) {
        info!("{name}: {address} kept as its address, NetBox has no way to it");
        save(&kept);
    }
}

/// `device`'s kept address goes: the primary IP answered, or an admin forgot it.
pub fn forget(device: DeviceId, name: &str) {
    let mut kept = KEPT.lock_anyway();
    if let Some(address) = kept.remove(&device) {
        info!("{name}: {address} no longer kept as its address");
        save(&kept);
    }
    PROBED.lock_anyway().remove(&device);
}

/// Whether the primary IP of `device` is to be tried now, [`PROBE_EVERY`] at most; noted as
/// tried when it is.
pub fn probe_due(device: DeviceId) -> bool {
    let mut probed = PROBED.lock_anyway();
    let now = Instant::now();
    match probed.get(&device) {
        Some(last) if now.duration_since(*last) < PROBE_EVERY => false,
        _ => {
            probed.insert(device, now);
            true
        }
    }
}
