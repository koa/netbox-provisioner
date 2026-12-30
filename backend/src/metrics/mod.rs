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
//! shares that reading (health, resources, PoE). Its costly tables (interfaces, Ethernet
//! monitor, leases, radios, clients) are read less often by a device whose CPU is high
//! ([`Throttle`], a weak switch spent its CPU on them, klr-sw-1): health and resources every
//! scrape, the rest at an interval that grows while the CPU is above the limit and shrinks
//! when it is below.

mod render;
#[cfg(test)]
mod test;

pub(crate) use render::{DeviceSample, LinkSample, Snapshot};

use crate::{
    config::{CONFIG, Throttling},
    device::{
        metrics::DeviceMetrics,
        uplink::{self, UplinkReading},
    },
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

/// The regulation of each device's reading (`Throttle`), by NetBox's name.
static THROTTLES: LazyLock<Mutex<HashMap<Box<str>, Throttle>>> = LazyLock::new(Default::default);

/// How long a throttled device waits for its first step, and the shortest it is held back to.
const FIRST_EVERY: Duration = Duration::from_secs(60);
/// A reading this often is no holding back: the interval goes to none (every scrape).
const UNTHROTTLED_UNDER: Duration = Duration::from_secs(30);

/// How often one device's costly tables are read (`config::Throttling`): each scrape reads its
/// health and resources, which give the CPU, and with the CPU above the limit the interval
/// doubles (from [`FIRST_EVERY`] to the longest the settings allow); once the CPU is well below
/// the limit (three quarters of it) it shrinks by a fifth at each reading, back to none. In
/// between the scrapes give the last reading of those tables.
#[derive(Default)]
pub(crate) struct Throttle {
    every: Duration,
    read: Option<(Instant, DeviceMetrics)>,
}

/// What a scrape does with a device's costly tables.
pub(crate) enum Step {
    /// read them now
    Read,
    /// take the last reading
    Reuse(Box<DeviceMetrics>),
}

impl Throttle {
    /// What the scrape begun at `now` does, the device's CPU being `cpu` (percent, if it
    /// answered).
    pub(crate) fn step(&mut self, cpu: Option<u32>, now: Instant, rule: &Throttling) -> Step {
        let limit = rule.cpu_above;
        if cpu.is_some_and(|cpu| cpu > limit) {
            self.every = (self.every * 2).max(FIRST_EVERY).min(rule.max_every);
        }
        let due = self
            .read
            .as_ref()
            .is_none_or(|(read, _)| now.saturating_duration_since(*read) >= self.every);
        match (&self.read, due) {
            (Some((_, metrics)), false) => Step::Reuse(Box::new(metrics.clone())),
            _ => {
                if cpu.is_some_and(|cpu| cpu * 4 < limit * 3) {
                    let lowered = self.every * 4 / 5;
                    self.every = if lowered < UNTHROTTLED_UNDER {
                        Duration::ZERO
                    } else {
                        lowered
                    };
                }
                Step::Read
            }
        }
    }

    /// Keeps what the scrape begun at `now` read.
    pub(crate) fn keep(&mut self, now: Instant, metrics: &DeviceMetrics) {
        self.read = Some((now, metrics.clone()));
    }

    /// How seldom the tables are read now; zero: at every scrape.
    pub(crate) fn every(&self) -> Duration {
        self.every
    }
}

/// One reading of every device that has RouterOS and credentials, begun after `since`; a
/// device not done by `deadline` is down.
async fn round(devices: &[DeviceAccess], since: Instant, deadline: Instant) -> Snapshot {
    let reads = devices
        .iter()
        .filter(|device| device.has_routeros() && device.credentials().is_some())
        .map(|device| async move {
            tokio::time::timeout_at(deadline, sample(device, since))
                .await
                .unwrap_or_else(|_| DeviceSample::down(device))
        });
    Snapshot {
        devices: join_all(reads).await.into(),
        links: Box::default(),
    }
}

/// NetBox's cables and wireless links between OSPF routers with their state in the link-state
/// database of the first router that answers (as the network map reads it); none if none does.
async fn links(devices: &[DeviceAccess]) -> Box<[LinkSample]> {
    let Ok(Some(read)) = read::read(devices, &read::readers(devices)).await else {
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

/// `change` on `device`'s regulation.
fn throttle<T>(device: &DeviceAccess, change: impl FnOnce(&mut Throttle) -> T) -> T {
    let mut all = THROTTLES.lock().unwrap_or_else(PoisonError::into_inner);
    change(all.entry(device.name().into()).or_default())
}

/// What `device` answers, over one login; down where it can't be reached or doesn't answer
/// the reading.
async fn sample(device: &DeviceAccess, since: Instant) -> DeviceSample {
    let accessible = match device.connect(DeviceTarget::default()).await {
        Ok(Some(accessible)) => accessible,
        _ => {
            crate::last_state::note(device.id(), crate::last_state::Reading::NotReached);
            return DeviceSample::down(device);
        }
    };
    let freshness = Freshness::Since(since);
    // health and resources first: they give the CPU, which holds the costly tables back
    let map = device_data::read_accessible(&accessible, freshness).await;
    let cpu = map
        .as_ref()
        .and_then(|map| map.resources.as_ref())
        .map(|resources| resources.cpu_load);
    let (metrics, poll_every) = match CONFIG.metrics_throttle() {
        None => (accessible.metrics(freshness).await.ok(), None),
        Some(rule) => {
            let step = throttle(device, |throttle| throttle.step(cpu, since, &rule));
            let metrics = match step {
                Step::Reuse(metrics) => Some(*metrics),
                Step::Read => {
                    let metrics = accessible.metrics(freshness).await.ok();
                    if let Some(metrics) = &metrics {
                        throttle(device, |throttle| throttle.keep(since, metrics));
                    }
                    metrics
                }
            };
            (metrics, Some(throttle(device, |throttle| throttle.every())))
        }
    };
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
        poll_every,
        ..DeviceSample::down(device)
    }
}
