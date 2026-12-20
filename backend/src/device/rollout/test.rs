//! Scope: Tests of `device::rollout`; nothing else.
use super::{Candidate, choose_pilots, order, proposed_pilots, run::test::device};

fn candidate(name: &str, architecture: &str, depth: u32, leaf: bool) -> Candidate {
    Candidate {
        name: name.into(),
        architecture: architecture.into(),
        depth: Some(depth),
        leaf,
        update: true,
        ..Default::default()
    }
}

/// The order with the pilots proposed, by name, each with whether it is a pilot.
fn names(candidates: &[Candidate]) -> Vec<(&str, bool)> {
    let pilots = proposed_pilots(candidates);
    order(candidates, &pilots)
        .into_iter()
        .map(|index| (&*candidates[index].name, pilots.contains(&index)))
        .collect()
}

#[test]
fn a_pilot_per_architecture_then_from_the_outside_in() {
    let candidates = [
        candidate("core", "arm64", 0, false),
        candidate("switch", "arm", 1, false),
        candidate("ap-1", "arm", 2, true),
        candidate("ap-2", "arm", 2, true),
        candidate("edge", "mipsbe", 1, false),
        candidate("cap", "mipsbe", 3, true),
    ];
    assert_eq!(
        names(&candidates),
        [
            ("cap", true),
            ("ap-1", true),
            ("core", true),
            ("ap-2", false),
            ("switch", false),
            ("edge", false),
        ]
    );
}

#[test]
fn a_controller_comes_after_its_access_points() {
    let mut controller = candidate("controller", "arm", 3, true);
    controller.caps = ["ap-near".into(), "ap-far".into()].into();
    let candidates = [
        candidate("pilot", "arm", 4, true),
        controller,
        candidate("ap-near", "arm", 1, true),
        candidate("ap-far", "arm", 2, true),
        candidate("other", "arm", 1, true),
    ];
    assert_eq!(
        names(&candidates),
        [
            ("pilot", true),
            ("ap-far", false),
            ("ap-near", false),
            ("controller", false),
            ("other", false),
        ]
    );
}

#[test]
fn devices_left_out_have_no_place() {
    let mut up_to_date = candidate("done", "arm", 5, true);
    up_to_date.update = false;
    let candidates = [up_to_date, candidate("todo", "arm", 1, false)];
    assert_eq!(names(&candidates), [("todo", true)]);
}

/// An architecture a device runs the target on already gets no pilot: a rollout before proved
/// it.
#[test]
fn a_proven_architecture_gets_no_pilot() {
    let mut done = candidate("done", "arm", 2, true);
    done.update = false;
    done.proven = true;
    let candidates = [
        done,
        candidate("ap", "arm", 2, true),
        candidate("cap", "mipsbe", 3, true),
    ];
    assert_eq!(names(&candidates), [("cap", true), ("ap", false)]);
}

/// The provisioner's own way comes last, never as a pilot, even the farthest out of its
/// architecture.
#[test]
fn the_provisioners_way_comes_last_and_is_no_pilot() {
    let mut server_switch = candidate("server-switch", "arm64", 5, true);
    server_switch.provisioner_way = true;
    let candidates = [
        server_switch,
        candidate("core", "arm64", 0, false),
        candidate("ap", "arm64", 2, true),
    ];
    assert_eq!(
        names(&candidates),
        [("ap", true), ("core", false), ("server-switch", false)]
    );
}

/// A pilot taken off goes back to its place without pilots, not to the front.
#[test]
fn a_pilot_taken_off_goes_back_to_its_place() {
    let mut plan =
        super::run::test::plan(vec![device(1, true), device(2, false), device(3, false)]);
    for (rank, id) in [(2, 1), (0, 2), (1, 3)] {
        plan.devices.iter_mut().find(|d| d.id == id).unwrap().rank = rank;
    }
    choose_pilots(&mut plan, &[]);
    let ids = plan.devices.iter().map(|d| d.id).collect::<Vec<_>>();
    assert_eq!(ids, [2, 3, 1]);
    choose_pilots(&mut plan, &[3]);
    let ids = plan
        .devices
        .iter()
        .map(|d| (d.id, d.pilot))
        .collect::<Vec<_>>();
    assert_eq!(ids, [(3, true), (2, false), (1, false)]);
}
