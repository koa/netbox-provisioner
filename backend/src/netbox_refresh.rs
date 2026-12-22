//! Scope: Reading NetBox again right after it changed (its webhook); not who asks for it
//! (`binary`), nor the automatic rollout's round (`auto_rollout`).
//!
//! What is kept of NetBox is the topology (read again when 10 s old, `TopologyHolder`; every 10 s
//! while a page is live, `graphql::live::watch_netbox`) and the owners of a user (30 s,
//! `role`). A call of the webhook drops both at once, so a change shows within a second or two
//! instead of after those. NetBox sends one call per changed object, an import hundreds, so they
//! are taken together: the reading begins when no call came for [`SETTLE`], at the latest after
//! [`LONGEST`] of them coming. The periodic reading stays, a webhook may be lost.
use crate::topology::TopologyHolder;
use log::{info, warn};
use std::{future::Future, time::Duration};
use tokio::{
    sync::Notify,
    time::{Instant, timeout},
};

#[cfg(test)]
mod test;

/// How long no call of the webhook may come before NetBox is read.
const SETTLE: Duration = Duration::from_secs(1);
/// How long calls coming one after the other may hold the reading back.
const LONGEST: Duration = Duration::from_secs(5);

static CHANGED: Notify = Notify::const_new();

/// NetBox says it changed: it is read again soon.
pub fn changed() {
    CHANGED.notify_one();
}

/// Starts the task that reads NetBox after each change reported with [`changed`].
pub fn start(topology: TopologyHolder) {
    tokio::spawn(run(move || {
        let topology = topology.clone();
        async move {
            // the owners first: a request meanwhile asks NetBox itself
            crate::role::forget_owners();
            if let Err(error) = topology.fetch_now().await {
                warn!("NetBox changed, but cannot be read: {error}");
            }
        }
    }));
}

/// Calls `refresh` once per burst of [`changed`], after it settled.
async fn run<F, Fut>(refresh: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = ()>,
{
    loop {
        CHANGED.notified().await;
        let first = Instant::now();
        while first.elapsed() < LONGEST && timeout(SETTLE, CHANGED.notified()).await.is_ok() {}
        info!("NetBox changed: reading it now");
        refresh().await;
    }
}
