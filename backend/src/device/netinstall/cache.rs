//! Scope: What Netinstall jobs download, kept in memory for the next one: the boot kernels and
//! the packages of the version last installed; not the downloads of updates
//! (`update::DownloadCache`, only while a rollout runs).
//!
//! A second Netinstall right after the first (a device that didn't take it, the next device of
//! a batch) shouldn't wait for MikroTik again: the archive is about 30 MB and the packages come
//! after the device asked. Kept: the kernels of one version (some 25 MB) and the last
//! [`PACKAGES_KEPT`] packages; a pod restart empties it. Under it the store on disk
//! (`store`): what is there is read from it, only what isn't comes from MikroTik.
use super::{image::BootImages, store};
use crate::{
    Error,
    device::update::{self, Version},
    lock::LockAnyway,
};
use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex},
};
use tokio::sync::OnceCell;

const PACKAGES_KEPT: usize = 6;

type Cell<T> = Arc<OnceCell<T>>;
type Kept<T> = LazyLock<Mutex<T>>;
type Package = Cell<Arc<[u8]>>;

static IMAGES: Kept<Option<(Version, Cell<BootImages>)>> = LazyLock::new(Default::default);
/// by file name, which has the version in it
static PACKAGES: Kept<VecDeque<(Box<str>, Package)>> = LazyLock::new(Default::default);

/// The boot kernels of `version`, and whether they were there already.
pub async fn images(version: &Version) -> Result<(BootImages, bool), Error> {
    let cell = {
        let mut images = IMAGES.lock_anyway();
        match images.as_ref() {
            Some((kept, cell)) if kept == version => cell.clone(),
            _ => {
                let cell = Cell::default();
                *images = Some((version.clone(), cell.clone()));
                cell
            }
        }
    };
    let had = cell.initialized();
    let images = cell
        .get_or_try_init(|| async {
            let name = format!("netinstall-{version}.tar.gz");
            if let Some(archive) = store::file(version, &name).await {
                match BootImages::read(version, archive).await {
                    Ok(images) => return Ok(images),
                    Err(error) => log::warn!("Netinstall store, {name}: {error}"),
                }
            }
            BootImages::download(version).await
        })
        .await?;
    Ok((images.clone(), had))
}

/// The package file `name` of `version`, and whether it was there already.
pub async fn package(version: &Version, name: &str) -> Result<(Arc<[u8]>, bool), Error> {
    let cell = {
        let mut packages = PACKAGES.lock_anyway();
        let kept = packages
            .iter()
            .position(|(kept, _)| **kept == *name)
            .and_then(|at| packages.remove(at));
        match kept {
            Some(entry) => {
                // the last used last: what goes is the one used longest ago
                let cell = entry.1.clone();
                packages.push_back(entry);
                cell
            }
            None => {
                let cell = Cell::default();
                packages.push_back((name.into(), cell.clone()));
                while packages.len() > PACKAGES_KEPT {
                    packages.pop_front();
                }
                cell
            }
        }
    };
    let had = cell.initialized();
    let data = cell
        .get_or_try_init(|| async {
            match store::file(version, name).await {
                Some(data) => Ok(data),
                None => update::download(version, name).await,
            }
        })
        .await?;
    Ok((data.clone(), had))
}
