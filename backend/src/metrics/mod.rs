//! Scope: The devices' metrics at `/metrics`: each scrape reading every device and rendering
//! that with the registry's own metrics; not the reading itself (`device::metrics`,
//! `network_state::device_data`) nor the provisioner's own metrics (`facts`, HTTP).
//!
//! What the mikrotik-metrik-exporter served (C14, `docs/device-metrics.md`), with `device` and
//! `site` from NetBox: each scrape reads every device with RouterOS and credentials, all at
//! once, each within [`DEVICE_TIMEOUT`] (`device_metrics: false` reads none). The readings are
//! facts begun after the scrape began (`Freshness::Since`): nothing older is served, and a
//! reading of the same device and tables begun since (a second scrape, the network map) is
//! joined, so each scrape asks each device once. It only reads, as the network map does, and
//! shares that reading (health, resources, PoE). A device named in `device_metrics_every` is
//! read at most that often (a weak switch spent its CPU on the readings, klr-sw-1): the
//! scrapes between give its last answer, which is up to that old.

mod render;
#[cfg(test)]
mod test;

pub(crate) use render::{DeviceSample, LinkSample, Snapshot};

use crate::{
    config::CONFIG,
    device::uplink::{self, UplinkReading},
    facts::Freshness,
    network_state::{
        device_data,
        edges::{self, EdgeKind, EdgeState},
        read,
    },
    topology::{
        TopologyHolder,
        access::{DeviceTarget, device::DeviceAccess},
    },
};
use async_graphql::futures_util::future::join_all;
use prometheus::{Encoder, Registry, TextEncoder};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};
use tokio::time::Instant;

/// How long the devices may take in a scrape at most; one that takes longer counts as down.
pub const DEVICE_TIMEOUT: Duration = Duration::from_secs(20);

/// What a scrape keeps of the time Prometheus gives it for rendering and sending.
const SCRAPE_MARGIN: Duration = Duration::from_secs(1);

/// The text of `/metrics`: `registry`'s metrics and every device's, read now. `scrape_timeout`
/// is how long Prometheus waits (`X-Prometheus-Scrape-Timeout-Seconds`): the devices not done
/// [`SCRAPE_MARGIN`] before count as down, so one slow device doesn't fail the whole scrape
/// (Prometheus would take all its series as gone).
pub async fn scrape(
    registry: &Registry,
    topology: &TopologyHolder,
    scrape_timeout: Option<Duration>,
) -> prometheus::Result<String> {
    let since = Instant::now();
    let mut families = registry.gather();
    if CONFIG.device_metrics() {
        let budget = device_budget(scrape_timeout);
        let devices = topology.devices().await;
        let deadline = since + budget;
        // the LSDB first: its router is read in the round too, one device's reads stay
        // sequential
        let links = tokio::time::timeout_at(deadline, links(&devices))
            .await
            .unwrap_or_default();
        families.extend(render::families(&Snapshot {
            links,
            ..round(&devices, since, deadline).await
        }));
    }
    let mut text = Vec::new();
    TextEncoder::new().encode(&families, &mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// How long the devices may take in a scrape Prometheus waits `scrape_timeout` for.
pub(crate) fn device_budget(scrape_timeout: Option<Duration>) -> Duration {
    scrape_timeout
        .map(|timeout| timeout.saturating_sub(SCRAPE_MARGIN))
        .map_or(DEVICE_TIMEOUT, |budget| budget.min(DEVICE_TIMEOUT))
}

/// What the devices of `device_metrics_every` answered last, by NetBox's name, and the scrape
/// that read it.
static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Default::default);

/// The answers a slow device's scrapes in between give (`device_metrics_every`): the last one
/// that came, up, for as long as the device's interval; a device that didn't answer is read
/// again at the next scrape.
#[derive(Default)]
pub(crate) struct Kept(HashMap<Box<str>, (Instant, DeviceSample)>);

impl Kept {
    /// What `device` answered in a scrape begun less than `every` before `now`.
    pub(crate) fn fresh(
        &self,
        device: &str,
        every: Duration,
        now: Instant,
    ) -> Option<DeviceSample> {
        let (read, sample) = self.0.get(device)?;
        (now.saturating_duration_since(*read) < every).then(|| sample.clone())
    }

    /// Keeps `sample`, read in the scrape begun at `read`; none for one that is down.
    pub(crate) fn keep(&mut self, sample: &DeviceSample, read: Instant) {
        if sample.up {
            self.0.insert(sample.device.clone(), (read, sample.clone()));
        } else {
            self.0.remove(&sample.device);
        }
    }
}

/// One reading of every device that has RouterOS and credentials, begun after `since`; a
/// device not done by `deadline` is down. A device with `device_metrics_every` is read only
/// when its last answer is that old, else that answer is taken.
async fn round(devices: &[DeviceAccess], since: Instant, deadline: Instant) -> Snapshot {
    let reads = devices
        .iter()
        .filter(|device| device.has_routeros() && device.credentials().is_some())
        .map(|device| async move {
            let every = CONFIG.device_metrics_every(device.name());
            if let Some(kept) = every.and_then(|every| {
                KEPT.lock().unwrap_or_else(PoisonError::into_inner).fresh(
                    device.name(),
                    every,
                    since,
                )
            }) {
                return kept;
            }
            let read = tokio::time::timeout_at(deadline, sample(device, since))
                .await
                .unwrap_or_else(|_| DeviceSample::down(device));
            if every.is_some() {
                KEPT.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .keep(&read, since);
            }
            read
        });
    Snapshot {
        devices: join_all(reads).await.into(),
        links: Box::default(),
    }
}

/// NetBox's cables and wireless links between OSPF routers with their state in the link-state
/// database of the first router that answers (as the network map reads it); none if none does.
async fn links(devices: &[DeviceAccess]) -> Box<[LinkSample]> {
    let Ok(Some(read)) = read::read(&read::readers(devices)).await else {
        return Box::default();
    };
    let topology = read.device.topology().clone();
    edges::edges(devices, &read.lsdb)
        .into_iter()
        .filter_map(|edge| {
            if edge.state == EdgeState::NotOspf {
                return None;
            }
            let a = topology.get_interface_by_id(edge.a)?;
            let b = topology.get_interface_by_id(edge.b)?;
            let device = a.device()?;
            let peer = b.device()?;
            Some(LinkSample {
                site: device
                    .site()
                    .map(|site| site.name().into())
                    .unwrap_or_default(),
                device: device.name().into(),
                interface: a.name().into(),
                peer_device: peer.name().into(),
                peer_interface: b.name().into(),
                kind: match edge.kind {
                    EdgeKind::Cable => "cable",
                    EdgeKind::Radio => "radio",
                },
                up: matches!(edge.state, EdgeState::Up | EdgeState::V3Down),
                ipv6_up: edge.state == EdgeState::Up,
            })
        })
        .collect()
}

/// What `device` answers, over one login; down where it can't be reached or doesn't answer
/// the reading.
async fn sample(device: &DeviceAccess, since: Instant) -> DeviceSample {
    let accessible = match device.connect(DeviceTarget::default()).await {
        Ok(Some(accessible)) => accessible,
        _ => return DeviceSample::down(device),
    };
    let freshness = Freshness::Since(since);
    let metrics = accessible.metrics(freshness).await.ok();
    let map = device_data::read_accessible(&accessible, freshness).await;
    // a router with an uplink; after the readings, one device's reads stay sequential
    let uplink = match uplink::has_uplink(device) && metrics.is_some() {
        true => match uplink::ping(&accessible.reader().at(freshness)).await {
            Ok(UplinkReading::Pinged(ping)) => Some(ping),
            _ => None,
        },
        false => None,
    };
    DeviceSample {
        up: metrics.is_some(),
        map,
        metrics,
        uplink,
        ..DeviceSample::down(device)
    }
}
