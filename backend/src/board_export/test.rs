//! Scope: Tests of what the export does with each device type; nothing else.
use super::*;

fn device_type(id: u32, model: &str, profile: Value) -> Value {
    json!({ "id": id, "model": model, "custom_fields": { "hw_profile": profile } })
}

fn profile_of(board: &str) -> Value {
    profiles()
        .into_iter()
        .find(|(name, _)| name == board)
        .map(|(_, profile)| profile)
        .expect("a board of the table")
}

#[test]
fn every_profile_is_one_this_version_reads() {
    assert_eq!(all_valid(), Ok(()));
    assert_eq!(profiles().len(), BOARDS.len());
}

/// A device type of a board, also by the name MikroTik sells it with, gets the profile; one
/// that is no board of the table doesn't.
#[test]
fn a_device_type_of_a_board_gets_its_profile() {
    let entries = plan(&[
        device_type(1, "hAP ac", Value::Null),
        device_type(2, "RB962UiGS-5HacT2HnT", Value::Null),
        device_type(3, "Dual RJ 45 Connector Feller", Value::Null),
    ]);
    assert!(matches!(
        &entries[0],
        Entry::Write { id: 1, board, profile, .. }
            if board == "RB962UiGS-5HacT2HnT" && *profile == profile_of("RB962UiGS-5HacT2HnT")
    ));
    assert!(matches!(&entries[1], Entry::Write { id: 2, .. }));
    assert_eq!(
        entries[2],
        Entry::Skip {
            id: 3,
            model: "Dual RJ 45 Connector Feller".into(),
            reason: Skipped::NoBoard
        }
    );
}

/// What a device type has stays: the same profile is nothing to do, another one is the
/// operator's.
#[test]
fn a_profile_that_is_there_is_never_replaced() {
    let board = profile_of("RB750GL");
    let mut other = board.clone();
    other["ethernet"][0]["count"] = 4.into();
    let entries = plan(&[
        device_type(1, "RB750GL", board),
        device_type(2, "RB750GL", other),
    ]);
    assert!(matches!(
        &entries[0],
        Entry::Skip {
            reason: Skipped::Same,
            ..
        }
    ));
    assert!(matches!(
        &entries[1],
        Entry::Skip {
            reason: Skipped::HasOther,
            ..
        }
    ));
}

/// A name that stands for several boards is written only where their profiles are alike.
#[test]
fn a_name_for_boards_with_different_profiles_is_left_alone() {
    // both boards of "Wireless Wire" are one radio and one port: the same profile
    let entries = plan(&[device_type(1, "Wireless Wire", Value::Null)]);
    let same = profile_of("RBwAPG-60ad") == profile_of("RBwAPG-60ad-A");
    match &entries[0] {
        Entry::Write { .. } => assert!(same),
        Entry::Skip {
            reason: Skipped::Ambiguous(boards),
            ..
        } => {
            assert!(!same);
            assert_eq!(boards.len(), 2);
        }
        other => panic!("{other:?}"),
    }
}
