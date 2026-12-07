//! Scope: Tests of `helper::rename`; nothing else.
use super::*;
use crate::topology::{access::device::DeviceAccess, interfaces::test::Net};

fn rename(net: Net, renames: &[(DeviceId, &str)]) -> Result<NetboxPlan, Error> {
    let topology = Arc::new(net.builder.build());
    plan(
        &topology,
        &RenameInput {
            renames: renames
                .iter()
                .map(|(device, name)| RenameEntry {
                    device: device.0,
                    name: (*name).into(),
                })
                .collect(),
        },
    )
}

/// The names each step gives, in order.
fn names(plan: &NetboxPlan) -> Vec<(&str, &str)> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::UpdateDeviceName(update) => Some((&*update.name_before, &*update.name)),
            _ => None,
        })
        .collect()
}

/// The labels the plan sets: port, label before and after.
fn labels(plan: &NetboxPlan) -> Vec<(String, &str, &str)> {
    let mut labels = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::UpdateInterface(update) => Some((
                format!("{} {}", update.interface.device.name, update.interface.name),
                update.label_before.as_deref()?,
                update.label.as_deref()?,
            )),
            _ => None,
        })
        .collect::<Vec<_>>();
    labels.sort();
    labels
}

/// r1 becomes r3: its name, and the labels of the ports cabled to it naming it (r2's link and
/// the radio bridge b1's port); the devices whose configuration changes are r1 and those cabled
/// to it.
#[test]
fn a_rename_takes_the_labels_naming_the_device_along() {
    let net = Net::new();
    let (r1, r2, b1) = (net.r1, net.r2, net.b1);
    let plan = rename(net, &[(r1, "r3")]).unwrap();
    assert_eq!(names(&plan), [("r1", "r3")]);
    assert_eq!(
        labels(&plan),
        [
            ("b1 ether1".to_string(), "r1", "r3"),
            ("r2 ether1".to_string(), "r1", "r3"),
        ]
    );
    let touched = plan
        .touched_devices()
        .iter()
        .map(|device| device.id())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        [r1, r2, b1].iter().all(|id| touched.contains(id)),
        "{touched:?}"
    );
}

/// r1 and r2 swap their names: r1 steps aside first, NetBox keeps a name unique at each step.
#[test]
fn a_swap_goes_through_a_name_for_the_moment() {
    let net = Net::new();
    let (r1, r2) = (net.r1, net.r2);
    let plan = rename(net, &[(r1, "r2"), (r2, "r1")]).unwrap();
    assert_eq!(
        names(&plan),
        [
            ("r1", "r1-umbenennen"),
            ("r2", "r1"),
            ("r1-umbenennen", "r2")
        ]
    );
}

/// The preview of the stored export: two devices swapped have each other's name.
#[test]
fn the_preview_has_the_new_names() {
    let topology = crate::topology::test::example_topology();
    let mut devices = topology
        .list_devices()
        .filter(DeviceAccess::has_routeros)
        .collect::<Vec<_>>();
    devices.sort_by(|a, b| a.name().cmp(b.name()));
    let (a, b) = (&devices[0], &devices[1]);
    let plan = plan(
        &topology,
        &RenameInput {
            renames: vec![
                RenameEntry {
                    device: a.id().0,
                    name: b.name().into(),
                },
                RenameEntry {
                    device: b.id().0,
                    name: a.name().into(),
                },
            ],
        },
    )
    .unwrap();
    let preview = plan.preview_topology().unwrap();
    assert_eq!(preview.get_device_by_id(&a.id()).unwrap().name(), b.name());
    assert_eq!(preview.get_device_by_id(&b.id()).unwrap().name(), a.name());
}

/// A name another device keeps is refused, as is none; the same name is nothing to do.
#[test]
fn a_taken_or_missing_name_is_refused() {
    let net = Net::new();
    let r1 = net.r1;
    assert!(matches!(
        rename(net, &[(r1, "r2")]),
        Err(Error::DeviceNameTaken(name)) if &*name == "r2"
    ));
    let net = Net::new();
    assert!(matches!(
        rename(net, &[(r1, " ")]),
        Err(Error::NameMissing(device)) if &*device == "r1"
    ));
    let net = Net::new();
    assert!(matches!(
        rename(net, &[(r1, "r1")]),
        Err(Error::NothingToChange)
    ));
}
