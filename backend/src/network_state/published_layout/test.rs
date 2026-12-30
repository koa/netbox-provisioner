//! Scope: Tests of finding the last layout write in NetBox's changelog; nothing else.
use super::*;

fn change(id: u32, time: &str, message: &str, before: Option<(i32, i32)>) -> Value {
    let position = before.map(|(x, y)| json!({ "x": x, "y": y }));
    json!({
        "changed_object_id": id,
        "time": time,
        "message": message,
        "prechange_data": { "custom_fields": { "map_position": position } },
    })
}

#[test]
fn the_last_write_is_taken_back_and_nothing_older() {
    let published = message("publiziert", "Anna");
    let changes = [
        change(
            9,
            "2026-12-30T10:00:00+01:00",
            "Umbenannt: a → b",
            Some((1, 1)),
        ),
        change(2, "2026-12-30T09:30:05+01:00", &published, None),
        change(1, "2026-12-30T09:30:01+01:00", &published, Some((10, 20))),
        // the same message, but a write of its own an hour earlier
        change(3, "2026-12-30T08:30:00+01:00", &published, Some((5, 5))),
    ];
    assert_eq!(
        before_last_write(&changes),
        BTreeMap::from([(1, Some((10, 20))), (2, None)])
    );
}

#[test]
fn a_write_of_another_message_ends_the_last_one() {
    let changes = [
        change(
            1,
            "2026-12-30T09:30:02+01:00",
            &message("entfernt", "Anna"),
            Some((1, 2)),
        ),
        change(
            1,
            "2026-12-30T09:30:01+01:00",
            &message("publiziert", "Anna"),
            Some((3, 4)),
        ),
    ];
    assert_eq!(
        before_last_write(&changes),
        BTreeMap::from([(1, Some((1, 2)))])
    );
}

#[test]
fn without_a_layout_write_nothing_is_taken_back() {
    let changes = [change(1, "2026-12-30T09:30:00+01:00", "", Some((1, 2)))];
    assert!(before_last_write(&changes).is_empty());
}

/// Two writes by one user within a minute, from before the message held the time: the second
/// changes device 1 again, so it ends there.
#[test]
fn a_device_changed_again_belongs_to_an_older_write() {
    let published = format!("{PREFIX} publiziert (Anna)");
    let changes = [
        change(2, "2026-12-30T09:30:31+01:00", &published, Some((20, 20))),
        change(1, "2026-12-30T09:30:30+01:00", &published, Some((10, 10))),
        change(2, "2026-12-30T09:30:01+01:00", &published, None),
        change(1, "2026-12-30T09:30:00+01:00", &published, None),
    ];
    assert_eq!(
        before_last_write(&changes),
        BTreeMap::from([(1, Some((10, 10))), (2, Some((20, 20)))])
    );
}

#[test]
fn each_write_has_a_message_of_its_own() {
    let first = message("publiziert", "Anna");
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert_ne!(first, message("publiziert", "Anna"));
    assert!(first.starts_with("Netz-Karte, Layout publiziert (Anna, 20"));
}
