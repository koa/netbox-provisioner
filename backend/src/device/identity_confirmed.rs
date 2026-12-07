//! Scope: The identities an admin confirmed for a device named like another one in NetBox, kept
//! in `state_dir`; not the check of a login that takes them (`device::wrong_device`).
//!
//! After two names are swapped in NetBox (`helper::rename`), a device answers with the other's
//! name until it is applied. With a serial number in NetBox its board tells it apart; without
//! one an admin confirms on the device page that it is the right one (E43). The confirmation
//! holds for that identity: a login seeing any other one (the apply set the new name) drops
//! it. The automatic rollout holds a device with a confirmation back
//! (`HoldReason::IdentityConfirmed`): an admin applies it. Either way the rollout is woken: a
//! confirmed device is reached now, one applied by hand holds nothing back anymore.
use crate::{lock::LockAnyway, saved_job::state_file, topology::DeviceId};
use log::warn;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

/// The confirmed identity of each device, as `state_dir/confirmed_identities.json` has it.
static CONFIRMED: LazyLock<Mutex<BTreeMap<DeviceId, Box<str>>>> =
    LazyLock::new(|| Mutex::new(load().unwrap_or_default()));

fn file() -> Option<PathBuf> {
    state_file("confirmed_identities.json")
}

fn load() -> Option<BTreeMap<DeviceId, Box<str>>> {
    let path = file()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| warn!("{} not read: {error}", path.display()))
        .ok()
}

/// Writes `confirmed` (a temporary file, then renamed); a failure only goes to the log: the
/// confirmation then holds until a restart.
fn save(confirmed: &BTreeMap<DeviceId, Box<str>>) {
    let Some(path) = file() else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    let written = std::fs::File::create(&temporary).and_then(|file| {
        serde_json::to_writer_pretty(&file, confirmed)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    });
    if let Err(error) = written {
        warn!("Cannot save the confirmed identities: {error}");
    }
}

/// The identity an admin confirmed for `device`, if any.
pub fn confirmed(device: DeviceId) -> Option<Box<str>> {
    CONFIRMED.lock_anyway().get(&device).cloned()
}

/// An admin confirmed that `device` answering as `identity` is the right one.
pub fn confirm(device: DeviceId, identity: &str) {
    let mut confirmed = CONFIRMED.lock_anyway();
    confirmed.insert(device, identity.into());
    save(&confirmed);
    crate::auto_rollout::wake();
}

/// A login to `device` saw `identity`: whether it is the confirmed one. A confirmation for
/// another identity goes.
pub fn seen(device: DeviceId, identity: &str) -> bool {
    let mut confirmed = CONFIRMED.lock_anyway();
    match confirmed.get(&device) {
        Some(kept) if **kept == *identity => true,
        Some(_) => {
            confirmed.remove(&device);
            save(&confirmed);
            crate::auto_rollout::wake();
            false
        }
        None => false,
    }
}

#[cfg(test)]
mod test;
