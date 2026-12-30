use super::{Kept, KeptResources, LastState, Reading, SAVE_EVERY, after, save_due};
use crate::network_state::device_data::Resources;
use std::time::Duration;

fn resources(version: &str) -> Resources {
    Resources {
        uptime: Duration::from_secs(3600),
        cpu_load: 7,
        version: version.into(),
        board_name: "hAP ax^2".into(),
        ..Resources::default()
    }
}

#[test]
fn a_reading_that_reaches_keeps_its_figures() {
    let kept = after(None, Reading::Reached(Some(&resources("7.24.6"))), 100);
    assert!(kept.reached);
    assert_eq!(kept.read_at, 100);
    assert_eq!(kept.reached_at, Some(100));
    let figures = kept.resources.expect("resources");
    assert_eq!(&*figures.routeros, "7.24.6");
    assert_eq!(&*figures.board, "hAP ax^2");
    assert_eq!(figures.uptime, 3600);
}

#[test]
fn a_device_not_reached_keeps_what_was_read_when_it_was() {
    let reached = after(None, Reading::Reached(Some(&resources("7.24.6"))), 100);
    let lost = after(Some(&reached), Reading::NotReached, 160);
    assert!(!lost.reached);
    assert_eq!(lost.read_at, 160);
    assert_eq!(lost.reached_at, Some(100));
    assert_eq!(lost.resources, reached.resources);
}

#[test]
fn reached_without_resources_keeps_the_ones_before() {
    let reached = after(None, Reading::Reached(Some(&resources("7.24.6"))), 100);
    let again = after(Some(&reached), Reading::Reached(None), 130);
    assert_eq!(again.reached_at, Some(130));
    assert_eq!(again.resources, reached.resources);
}

#[test]
fn never_reached_has_nothing_but_the_time() {
    let kept = after(None, Reading::NotReached, 100);
    assert_eq!(
        kept,
        Kept {
            read_at: 100,
            reached: false,
            reached_at: None,
            resources: None,
        }
    );
}

#[test]
fn the_file_is_written_on_a_flip_else_once_a_minute() {
    let every = SAVE_EVERY.as_secs();
    assert!(save_due(None, false, 10));
    assert!(!save_due(Some(10), false, 10 + every - 1));
    assert!(save_due(Some(10), false, 10 + every));
    assert!(save_due(Some(10), true, 11));
}

#[test]
fn ages_count_from_now() {
    let kept = Kept {
        read_at: 100,
        reached: false,
        reached_at: Some(40),
        resources: Some(KeptResources {
            routeros: "7.24.6".into(),
            ..KeptResources::default()
        }),
    };
    let state = LastState::at(&kept, 130);
    assert_eq!(Duration::from(state.age), Duration::from_secs(30));
    assert_eq!(
        state.reached_age.map(Duration::from),
        Some(Duration::from_secs(90))
    );
    assert_eq!(state.routeros.as_deref(), Some("7.24.6"));
}

#[test]
fn the_file_reads_back() {
    let kept = after(None, Reading::Reached(Some(&resources("7.24.6"))), 100);
    let map = std::collections::BTreeMap::from([(crate::topology::DeviceId(3), kept)]);
    let json = serde_json::to_string(&map).expect("json");
    let back: std::collections::BTreeMap<crate::topology::DeviceId, Kept> =
        serde_json::from_str(&json).expect("back");
    assert_eq!(back, map);
}
