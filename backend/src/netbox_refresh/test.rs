//! Scope: That calls of the webhook are taken together and none is lost.
use super::{LONGEST, SETTLE, changed, run};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::time::sleep;

/// The notification is one for the process, so the cases run one after the other.
#[tokio::test(start_paused = true)]
async fn calls_are_taken_together_and_none_is_lost() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let task = tokio::spawn(run(move || {
        let counted = counted.clone();
        async move {
            counted.fetch_add(1, Ordering::SeqCst);
        }
    }));
    sleep(Duration::from_millis(10)).await;
    assert_eq!(reads.load(Ordering::SeqCst), 0, "nothing without a call");

    // an import: many calls close together are one reading, after they stopped
    for _ in 0..12 {
        changed();
        sleep(SETTLE / 4).await;
    }
    assert_eq!(reads.load(Ordering::SeqCst), 0, "still coming");
    sleep(SETTLE * 2).await;
    assert_eq!(reads.load(Ordering::SeqCst), 1);

    // a later change is read again
    changed();
    sleep(SETTLE * 2).await;
    assert_eq!(reads.load(Ordering::SeqCst), 2);

    // calls that never stop don't hold the reading back for good
    let before = reads.load(Ordering::SeqCst);
    for _ in 0..(LONGEST.as_millis() / (SETTLE / 2).as_millis() + 4) {
        changed();
        sleep(SETTLE / 2).await;
    }
    assert!(reads.load(Ordering::SeqCst) > before, "read within LONGEST");
    task.abort();
}
