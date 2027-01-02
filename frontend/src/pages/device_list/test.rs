//! Scope: Tests of the device list's filters (`device_list::keep`); nothing else.
use super::{Filter, StateFilter, has_problems, keep};
use crate::graphql::authenticated::{
    device_list::ListDevice, last_state::LastState, list_devices::FindingSeverity, types::Severity,
};

fn device(name: &str, reached: Option<bool>) -> ListDevice {
    ListDevice {
        id: 1,
        name: name.into(),
        location_path: vec!["Keller".into()],
        location_id: Some(3),
        serial: Some("HFK0A1B2C3".into()),
        has_routeros: true,
        last_state: reached.map(|reached| LastState {
            age: 0,
            reached,
            reached_age: None,
            routeros: Some("7.24.6 (long-term)".into()),
            board: Some("hEX".into()),
            uptime: None,
            cpu_load: None,
            free_memory: None,
            total_memory: None,
            free_hdd_space: None,
            total_hdd_space: None,
        }),
        findings: Vec::new(),
    }
}

fn filter(search: &str, state: StateFilter, problems: bool) -> Filter {
    Filter {
        search: search.into(),
        state,
        problems,
    }
}

#[test]
fn the_search_looks_at_name_serial_routeros_board_and_location() {
    let hex = device("lab-hex", Some(true));
    for needle in ["HEX", "hfk0a1", "7.24", "keller", " lab-h "] {
        assert!(
            keep(&hex, &filter(needle, StateFilter::All, false)),
            "{needle}"
        );
    }
    assert!(!keep(&hex, &filter("crs", StateFilter::All, false)));
}

#[test]
fn the_state_filter_takes_the_last_reading() {
    let reached = device("a", Some(true));
    let lost = device("b", Some(false));
    let unread = device("c", None);
    let only = |state| {
        [&reached, &lost, &unread]
            .into_iter()
            .filter(|d| keep(d, &filter("", state, false)))
            .map(|d| d.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(only(StateFilter::All), ["a", "b", "c"]);
    assert_eq!(only(StateFilter::Reached), ["a"]);
    assert_eq!(only(StateFilter::Unreached), ["b"]);
    assert_eq!(only(StateFilter::Unread), ["c"]);
}

#[test]
fn problems_are_findings_or_not_reached() {
    let mut finding = device("a", Some(true));
    finding.findings.push(FindingSeverity {
        severity: Severity::Warning,
    });
    assert!(has_problems(&finding));
    assert!(has_problems(&device("b", Some(false))));
    assert!(!has_problems(&device("c", Some(true))));
    assert!(!has_problems(&device("d", None)));
    assert!(!keep(
        &device("c", Some(true)),
        &filter("", StateFilter::All, true)
    ));
}

#[test]
fn the_state_filter_goes_through_the_query() {
    for state in StateFilter::ALL {
        assert_eq!(StateFilter::from_query(state.to_query().as_deref()), state);
    }
}
