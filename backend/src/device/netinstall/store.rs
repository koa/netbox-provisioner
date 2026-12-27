//! Scope: The files of a Netinstall for every architecture it boots, of the newest long-term
//! release, kept on disk ahead of need (`netinstall.store_dir`); not the memory cache
//! (`cache`) nor using them (`super::run`).
//!
//! A Netinstall is the way back for a device that doesn't boot anymore, and that may be the one
//! that brings the internet. So the provisioner keeps, before anyone asks: the `netinstall`
//! archive with the boot kernels and, for each architecture there is a kernel for (smips with
//! mipsbe's), `routeros` and the radio packages it installs (`wireless`, `wifi-qcom`,
//! `wifi-qcom-ac`, where MikroTik has them). It asks MikroTik every [`CHECK_EVERY`] for the
//! newest long-term release and downloads what is missing; a release becomes the stored one
//! (`<dir>/long-term`) only once all its files are there, then the older ones go. Each file is
//! written under a temporary name and renamed, checked before: the archive must hold all
//! kernels, a package must start like one (`1e f1 d0 ba`, the length of the rest).
//!
//! Layout: `<dir>/<version>/<file>` as MikroTik names it, `<file>.absent` where MikroTik has
//! none (404, or an empty answer), `<dir>/long-term` the version stored in full.
use super::image::{BootArch, BootImages};
use crate::{
    Error,
    config::CONFIG,
    device::update::{self, Channel, Version},
    lock::LockAnyway,
};
use async_graphql::SimpleObject;
use log::{info, warn};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

/// The architectures of the packages kept: those a boot kernel exists for, smips booted with
/// mipsbe's.
pub const ARCHS: [&str; 6] = ["mipsbe", "smips", "mmips", "arm", "arm64", "tile"];
/// `routeros` and the radio packages a Netinstall installs (`hw_facts::RadioPackage`).
pub const PACKAGES: [&str; 4] = ["routeros", "wireless", "wifi-qcom", "wifi-qcom-ac"];
const CHANNEL: Channel = Channel::LongTerm;
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// after a refresh that failed (no internet)
const RETRY_AFTER: Duration = Duration::from_secs(15 * 60);
const NPK_MAGIC: [u8; 4] = [0x1e, 0xf1, 0xd0, 0xba];

/// What the store holds, for the Netinstall dialog: is the way back ready?
#[derive(Debug, Clone, Default, SimpleObject)]
pub struct NetinstallStore {
    /// `netinstall.store_dir` is set
    pub enabled: bool,
    /// the long-term release whose files are all there
    pub version: Option<String>,
    pub files: u32,
    pub bytes: crate::graphql::scalars::ScalarU64,
    /// seconds since MikroTik was last asked successfully
    pub checked_age: Option<u32>,
    /// the release being downloaded
    pub downloading: Option<String>,
    /// why the last refresh failed
    pub error: Option<String>,
}

#[derive(Default)]
struct Status {
    checked: Option<Instant>,
    downloading: Option<String>,
    error: Option<String>,
}

static STATUS: LazyLock<Mutex<Status>> = LazyLock::new(Default::default);

fn dir() -> Option<&'static Path> {
    CONFIG.netinstall.store_dir.as_deref()
}

/// Keeps the store up to date, if there is one.
pub fn start() {
    let Some(dir) = dir() else {
        return;
    };
    // says whether the volume is there and what it holds from before
    match stored_version(dir) {
        Some(version) => info!(
            "Netinstall store {}: holds long-term {version}",
            dir.display()
        ),
        None => info!("Netinstall store {}: nothing stored yet", dir.display()),
    }
    tokio::spawn(async move {
        loop {
            let wait = match refresh(dir).await {
                Ok(()) => CHECK_EVERY,
                Err(error) => {
                    warn!("Netinstall store {}: {error}", dir.display());
                    STATUS.lock_anyway().error = Some(error.to_string());
                    RETRY_AFTER
                }
            };
            tokio::time::sleep(wait).await;
        }
    });
}

/// Asks MikroTik for the newest long-term release and stores what is missing of it.
async fn refresh(dir: &Path) -> Result<(), Error> {
    let version = update::newest(7, CHANNEL).await?;
    STATUS.lock_anyway().downloading = Some(version.to_string());
    let filled = fill(dir, &version, |name| {
        let version = version.clone();
        async move { fetch(&version, &name).await }
    })
    .await;
    let mut status = STATUS.lock_anyway();
    status.downloading = None;
    filled?;
    status.checked = Some(Instant::now());
    status.error = None;
    Ok(())
}

/// `name` of `version` from MikroTik; `None` where MikroTik has no such file.
async fn fetch(version: &Version, name: &str) -> Result<Option<Arc<[u8]>>, Error> {
    match update::download(version, name).await {
        Ok(data) => Ok(Some(data)),
        Err(Error::Download(_, error))
            if error.status() == Some(reqwest::StatusCode::NOT_FOUND) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The files of a release: the archive first, the packages of each architecture.
pub fn file_names(version: &Version) -> Vec<String> {
    let mut names = vec![archive_name(version)];
    for arch in ARCHS {
        for package in PACKAGES {
            names.push(format!("{package}-{version}-{arch}.npk"));
        }
    }
    names
}

fn archive_name(version: &Version) -> String {
    format!("netinstall-{version}.tar.gz")
}

/// Stores each file of `version` that isn't there, from `fetch`; once all are, makes it the
/// stored release and removes the others.
pub(crate) async fn fill<F, R>(dir: &Path, version: &Version, fetch: F) -> Result<(), Error>
where
    F: Fn(String) -> R,
    R: Future<Output = Result<Option<Arc<[u8]>>, Error>>,
{
    let release = dir.join(version.to_string());
    io(&release, std::fs::create_dir_all(&release))?;
    // what a write cut short left (a restart mid-download), here and in the release
    remove_parts(dir);
    remove_parts(&release);
    let mut fetched = 0;
    for name in file_names(version) {
        let path = release.join(&name);
        let absent = release.join(format!("{name}.absent"));
        if path.exists() || absent.exists() {
            continue;
        }
        // MikroTik answers a package it doesn't build for the architecture with an empty 200
        // (wifi-qcom-ac for arm64, 7.24.8), not a 404
        let data = fetch(name.clone()).await?.filter(|data| !data.is_empty());
        match data {
            Some(data) => {
                check(&name, &data)?;
                write(&path, &data)?;
                fetched += 1;
            }
            None if name.ends_with(".npk") => write(&absent, &[])?,
            None => {
                return Err(Error::NetinstallImage(
                    format!("MikroTik has no {name}").into(),
                ));
            }
        }
    }
    if stored_version(dir).as_ref() != Some(version) {
        write(&dir.join(CHANNEL.name()), version.to_string().as_bytes())?;
        info!("Netinstall store: long-term {version} complete ({fetched} files downloaded)");
    } else {
        info!("Netinstall store: long-term {version} up to date ({fetched} files downloaded)");
    }
    // the releases before (not `lost+found` of a volume)
    for entry in io(dir, std::fs::read_dir(dir))?.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let release = Version::parse(&name).is_some();
        if path.is_dir() && release && *name != *version.to_string() {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
    Ok(())
}

/// Removes the `*.part` files in `dir`: only `fill` writes, one at a time.
fn remove_parts(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().ends_with(".part") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `data` is what `name` should be.
fn check(name: &str, data: &[u8]) -> Result<(), Error> {
    let broken = |why: &str| Error::NetinstallImage(format!("{name}: {why}").into());
    if name.ends_with(".npk") {
        let length = data
            .get(4..8)
            .map(|length| u32::from_le_bytes([length[0], length[1], length[2], length[3]]));
        if !data.starts_with(&NPK_MAGIC) {
            return Err(broken("not a package"));
        }
        if length.map(|length| length as usize + 8) != Some(data.len()) {
            return Err(broken("cut short"));
        }
    } else {
        let images = BootImages::from_archive("", data)?;
        if let Some(missing) = BootArch::ALL
            .into_iter()
            .find(|arch| images.image(*arch).is_none())
        {
            return Err(broken(&format!("no kernel for {}", missing.package_name())));
        }
    }
    Ok(())
}

/// Writes `data` to `path` in full or not at all.
fn write(path: &Path, data: &[u8]) -> Result<(), Error> {
    let part = PathBuf::from(format!("{}.part", path.display()));
    io(path, std::fs::write(&part, data))?;
    io(path, std::fs::rename(&part, path))
}

fn io<T>(path: &Path, result: std::io::Result<T>) -> Result<T, Error> {
    result.map_err(|error| Error::NetinstallImage(format!("{}: {error}", path.display()).into()))
}

fn stored_version(dir: &Path) -> Option<Version> {
    let text = std::fs::read_to_string(dir.join(CHANNEL.name())).ok()?;
    Version::parse(&text)
}

/// The release of `channel` stored in full, to install without the internet.
pub fn version(channel: Channel) -> Option<Version> {
    (channel == CHANNEL)
        .then(dir)
        .flatten()
        .and_then(stored_version)
}

/// File `name` of `version` from the store, if it is there.
pub async fn file(version: &Version, name: &str) -> Option<Arc<[u8]>> {
    let path = dir()?.join(version.to_string()).join(name);
    let data = tokio::task::spawn_blocking(move || std::fs::read(path))
        .await
        .ok()?
        .ok()?;
    Some(Arc::from(data))
}

/// What the store holds now.
pub fn status() -> NetinstallStore {
    let Some(dir) = dir() else {
        return NetinstallStore::default();
    };
    let version = stored_version(dir);
    let (files, bytes) = version
        .as_ref()
        .and_then(|version| std::fs::read_dir(dir.join(version.to_string())).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|metadata| metadata.is_file() && metadata.len() > 0)
        .fold((0, 0), |(files, bytes), metadata| {
            (files + 1, bytes + metadata.len())
        });
    let status = STATUS.lock_anyway();
    NetinstallStore {
        enabled: true,
        version: version.map(|version| version.to_string()),
        files,
        bytes: bytes.into(),
        checked_age: status
            .checked
            .map(|at| u32::try_from(at.elapsed().as_secs()).unwrap_or(u32::MAX)),
        downloading: status.downloading.clone(),
        error: status.error.clone(),
    }
}

#[cfg(test)]
mod test;
