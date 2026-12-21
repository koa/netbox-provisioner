//! Scope: Tests of `journal`; nothing else.
use super::{
    Entry, Expected, JournalLeft, JournalOutcome, Observation, Started, expected, fallback_run,
    interrupted, observation, outcome, parse, phase_name, script_lines,
};
use crate::{
    device::{batch::BatchApply, ros::apply, update::UpdateDone},
    device_state::{ApplyState, UpdateState},
    error_info::{ErrorInfo, ErrorParam},
    job::{Event, JobKind, JobState},
};
use i18n::journal::{Left, Outcome};
use std::time::Duration;

fn armed() -> Event {
    Event::FallbackArmed(apply::FallbackArmed {
        delay: Duration::from_secs(210).into(),
        window: None,
        radio_wait: None,
    })
}
fn stopped() -> Event {
    Event::FallbackStopped(apply::FallbackStopped {
        after: Duration::from_secs(40).into(),
    })
}
fn checked(remaining: &str) -> Event {
    Event::ApplyChecked(apply::ApplyChecked {
        remaining: remaining.into(),
        error: None,
    })
}

fn entry(kind: JobKind, outcome: Outcome, events: Vec<Event>) -> Entry {
    Entry {
        kind,
        started: Started::By("koa".into()),
        outcome,
        phase: None,
        error: None,
        took: None,
        events: events.into(),
        device: "lab-core".into(),
        run: None,
    }
}

#[test]
fn phase_names_are_graphqls() {
    assert_eq!(
        phase_name(ApplyState::ScriptRunning.into()),
        "SCRIPT_RUNNING"
    );
    assert_eq!(
        phase_name(UpdateState::WaitingToRebootFirmware.into()),
        "WAITING_TO_REBOOT_FIRMWARE"
    );
    assert_eq!(phase_name(ApplyState::Planning.into()), "PLANNING");
}

#[test]
fn a_fallback_stopped_leaves_nothing() {
    let events = vec![armed(), stopped(), checked("")];
    assert!(super::left(&events).is_empty());
    assert_eq!(outcome(JobState::Done, &events), Outcome::Done);
}

#[test]
fn a_fallback_not_stopped_is_left() {
    let events = vec![armed(), checked("")];
    assert_eq!(super::left(&events), vec![Left::ApplyFallback]);
    assert_eq!(outcome(JobState::Done, &events), Outcome::Incomplete);
    assert_eq!(outcome(JobState::Cancelled, &events), Outcome::Cancelled);
}

#[test]
fn a_part_left_in_the_diff_is_incomplete() {
    let events = vec![armed(), stopped(), checked("/ip address add …")];
    assert_eq!(outcome(JobState::Done, &events), Outcome::Incomplete);
}

#[test]
fn a_running_entry_says_its_state() {
    let mut running = entry(JobKind::Apply, Outcome::Running, vec![armed()]);
    running.phase = Some(ApplyState::ScriptRunning.into());
    assert_eq!(
        running.comments(),
        "**Anwenden** läuft\n\n\
         Gestartet von koa\n\n\
         Stand: Skript läuft\n\n\
         Bleibt auf dem Gerät: der Fallback des Anwendens (lädt die Konfiguration von vorher)"
    );
    let record = running.record();
    assert_eq!(record["job"], "Apply");
    assert_eq!(record["outcome"], "Running");
    assert_eq!(record["state"], "SCRIPT_RUNNING");
    assert_eq!(record["left"], serde_json::json!(["ApplyFallback"]));
}

#[test]
fn a_finished_entry_has_its_results() {
    let mut done = entry(
        JobKind::Apply,
        Outcome::Done,
        vec![
            Event::BatchApply(BatchApply {
                devices: vec!["lab-core".into(), "lab-np1".into()].into(),
            }),
            armed(),
            stopped(),
            checked(""),
        ],
    );
    done.started = Started::Resumed { entry: Some(7) };
    done.phase = Some(ApplyState::Finishing.into());
    done.took = Some(75);
    assert_eq!(
        done.comments(),
        "**Anwenden** abgeschlossen\n\n\
         Nach einem Neustart des Provisioners weitergeführt\n\n\
         Gemeinsam angewendet mit lab-np1\n\n\
         Angewendet, das Gerät entspricht jetzt NetBox\n\n\
         Dauer: 1 min 15 s"
    );
}

/// An automatic apply names what it changed, by table, as last planned.
#[test]
fn an_entry_names_the_changes_by_table() {
    use crate::device::site_diff::TableChanges;
    let planned = |tables: Vec<TableChanges>| {
        Event::ApplyPlanned(apply::ApplyPlanned {
            script: "/ip address\nadd address=192.168.1.1/24 interface=e02\n".into(),
            tables: tables.into(),
        })
    };
    let table = |table: &str, added, changed, removed| TableChanges {
        table: table.into(),
        added,
        changed,
        removed,
    };
    let mut done = entry(
        JobKind::Apply,
        Outcome::Done,
        vec![
            Event::BatchApply(BatchApply {
                devices: vec!["lab-core".into()].into(),
            }),
            planned(vec![table("ip/address", 1, 0, 0)]),
            planned(vec![
                table("interface/ethernet", 0, 2, 0),
                table("ip/address", 1, 0, 1),
            ]),
            checked(""),
        ],
    );
    done.started = Started::Automatic;
    assert_eq!(
        done.comments(),
        "**Anwenden** abgeschlossen\n\n\
         Vom automatischen Rollout gestartet\n\n\
         Geändert: /interface/ethernet ~2, /ip/address +1 −1\n\n\
         Angewendet, das Gerät entspricht jetzt NetBox"
    );
}

#[test]
fn a_failed_entry_words_its_error() {
    let mut failed = entry(
        JobKind::Update,
        Outcome::Failed,
        vec![Event::UpdateDone(UpdateDone {
            from: "7.23.8".into(),
            to: "7.24.5".into(),
        })],
    );
    failed.phase = Some(UpdateState::WaitingForNeighbors.into());
    failed.error = Some(ErrorInfo {
        code: "TIMEOUT",
        params: vec![ErrorParam {
            name: "address",
            value: "192.168.100.3".into(),
        }]
        .into(),
        message: "timeout".into(),
    });
    assert_eq!(
        failed.comments(),
        "**RouterOS-Update** fehlgeschlagen\n\n\
         Gestartet von koa\n\n\
         Endete in: Wartet auf die OSPF-Nachbarn\n\n\
         Fehler: Keine Antwort von 192.168.100.3\n\n\
         RouterOS 7.23.8 → 7.24.5"
    );
}

#[test]
fn an_interrupted_entry_keeps_its_state() {
    let mut running = entry(JobKind::Apply, Outcome::Running, vec![armed()]);
    running.phase = Some(ApplyState::ScriptRunning.into());
    let record = running.record().as_object().unwrap().clone();
    let fields = interrupted(&running.comments(), record);
    assert_eq!(fields["kind"], "warning");
    assert_eq!(
        fields["comments"],
        "**Anwenden** unterbrochen: der Provisioner wurde neu gestartet\n\n\
         Gestartet von koa\n\n\
         Stand: Skript läuft\n\n\
         Bleibt auf dem Gerät: der Fallback des Anwendens (lädt die Konfiguration von vorher)"
    );
    let record = &fields["custom_fields"]["provisioner_job"];
    assert_eq!(record["outcome"], "Interrupted");
    assert_eq!(record["state"], "SCRIPT_RUNNING");
    assert_eq!(record["left"], serde_json::json!(["ApplyFallback"]));
}

#[test]
fn an_entry_is_read_from_its_record() {
    let entry = serde_json::json!({
        "id": 3,
        "created": "2026-10-25T13:04:30.123456+00:00",
        "kind": { "value": "warning", "label": "Warning" },
        "custom_fields": { "provisioner_job": {
            "job": "Reboot", "outcome": "Interrupted", "state": "REBOOTING",
            "left": ["UpdateFallback", "Unknown"], "by": "Lab Admin", "at": 1792938293
        }}
    });
    let read = parse(&entry, "https://netbox/").unwrap();
    assert_eq!(read.url, "https://netbox/extras/journal-entries/3/".into());
    assert_eq!(read.id, 3);
    assert_eq!(read.kind, Some(JobKind::Reboot));
    assert_eq!(read.observation, None);
    assert_eq!(read.outcome, JournalOutcome::Interrupted);
    assert_eq!(read.state.as_deref(), Some("REBOOTING"));
    assert_eq!(read.left, vec![JournalLeft::UpdateFallback].into());
    assert_eq!(read.by.as_deref(), Some("Lab Admin"));
    // an entry with the tag but no record (written by hand) is left out
    assert_eq!(
        parse(
            &serde_json::json!({ "id": 4, "created": "x", "custom_fields": {} }),
            "https://netbox/"
        ),
        None
    );
}

fn record(outcome: &str, left: &[&str], touched: &[&str], at: u64) -> serde_json::Value {
    serde_json::json!({ "job": "Apply", "outcome": outcome, "left": left, "touched": touched, "at": at })
}

#[test]
fn what_the_entries_left_counts_until_a_job_touches_it() {
    let apply = record("Incomplete", &["ApplyFallback"], &["ApplyFallback"], 100);
    let update = record("Done", &[], &["UpdateFallback", "WatchdogSafetyNet"], 200);
    assert_eq!(
        expected(&[&apply, &update]),
        Some(vec![Expected {
            left: Left::ApplyFallback,
            since: 100
        }])
    );
    let cleanup = record("Done", &[], &["ApplyFallback"], 300);
    assert_eq!(expected(&[&apply, &update, &cleanup]), Some(vec![]));
    // nothing to compare while a job runs
    let running = record("Running", &[], &[], 400);
    assert_eq!(expected(&[&apply, &running]), None);
}

#[test]
fn a_fallback_gone_after_a_reboot_fired() {
    let expected = [Expected {
        left: Left::ApplyFallback,
        since: 1000,
    }];
    let seen = observation(&expected, &[], Some(Duration::from_secs(60)), 1300).unwrap();
    assert_eq!(
        seen,
        Observation {
            fired: vec![Left::ApplyFallback],
            ..Default::default()
        }
    );
    // up longer than since the entry: taken away by hand
    let seen = observation(&expected, &[], Some(Duration::from_secs(600)), 1300).unwrap();
    assert_eq!(
        seen,
        Observation {
            removed: vec![Left::ApplyFallback],
            ..Default::default()
        }
    );
    // still there: nothing to say
    assert_eq!(
        observation(&expected, &[Left::ApplyFallback], None, 1300),
        None
    );
}

/// The marks of the script whose fallback fired are those of the run the entry leaving the
/// fallback names; a later entry touching it without leaving it doesn't name one.
#[test]
fn a_fired_apply_fallback_names_the_marks_of_its_run() {
    let mut apply = record("Incomplete", &["ApplyFallback"], &["ApplyFallback"], 100);
    apply["run"] = "r1".into();
    let update = record("Done", &[], &["UpdateFallback"], 200);
    assert_eq!(fallback_run(&[&apply, &update]), Some("r1"));
    assert_eq!(fallback_run(&[&update]), None);

    let marks =
        "10:00:01 start 5 r1\n10:00:01 ping 10.0.2.2\n10:00:02 section 4\n10:00:03 lost 5\n";
    let script = script_lines(&crate::device::ros::progress::Progress::parse(marks, "r1").unwrap());
    let fired = Observation {
        fired: vec![Left::ApplyFallback],
        ..Default::default()
    };
    let comments = fired.comments(&[], &script);
    assert!(
        comments.contains("zuletzt begonnen ab Zeile 4 von 5"),
        "{comments}"
    );
    assert!(comments.contains("ohne Antwort nach Zeile 5"), "{comments}");
    assert!(comments.contains("10:00:03 lost 5"), "{comments}");
    // an update fallback has no script
    let fired = Observation {
        fired: vec![Left::UpdateFallback],
        ..Default::default()
    };
    assert!(!fired.comments(&[], &script).contains("Zeile"));
}

#[test]
fn a_leftover_no_entry_names_is_found() {
    let seen = observation(&[], &[Left::UpdateFallback], None, 1300).unwrap();
    assert_eq!(
        seen,
        Observation {
            found: vec![Left::UpdateFallback],
            ..Default::default()
        }
    );
}

/// Every state of every job has its words in the journal, not its GraphQL name.
#[test]
fn every_state_is_worded() {
    use crate::device_state::{
        ApplyState, BootstrapState, CleanupState, DeviceModeState, NetboxState, NetinstallState,
        PowerCycleState, RebootState, UpdateState,
    };
    use async_graphql::resolver_utils::EnumType;
    fn missing<E: EnumType>() -> Vec<&'static str> {
        E::items()
            .iter()
            .map(|item| item.name)
            .filter(|name| i18n::job::phase::of(name).is_none())
            .collect()
    }
    let missing: Vec<_> = [
        missing::<ApplyState>(),
        missing::<UpdateState>(),
        missing::<RebootState>(),
        missing::<PowerCycleState>(),
        missing::<DeviceModeState>(),
        missing::<BootstrapState>(),
        missing::<CleanupState>(),
        missing::<NetboxState>(),
        missing::<NetinstallState>(),
    ]
    .concat();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn a_change_for_a_resident_names_both() {
    let mut entry = entry(JobKind::NetboxWrite, Outcome::Done, Vec::new());
    entry.started = Started::ForResident {
        user: "Hans Meier".into(),
        resident: "Familie Meier".into(),
    };
    assert!(
        entry
            .comments()
            .contains("Gestartet von Hans Meier für Familie Meier")
    );
    assert_eq!(entry.record()["by"], "Hans Meier");
}
