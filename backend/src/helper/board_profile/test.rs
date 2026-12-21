//! Scope: Tests of the plan step of „Board erfassen“ in NetBox's preview; reading a device is
//! tested with `hw_facts::capture`.
use super::*;
use crate::{device::ros::hw_facts::BoardProfile, topology::test::example_topology};

/// The step writes the profile to its device type, in the preview that every device of the type
/// has it, and a device of another type doesn't.
#[test]
fn the_preview_gives_every_device_of_the_type_the_profile() {
    let topology = example_topology();
    let device = topology
        .list_devices()
        .find(|device| device.has_routeros() && device.device_type_id().is_some())
        .expect("a RouterOS device");
    let profile = serde_json::json!({
        "schema": 1,
        "ethernet": [{
            "name": "ether", "count": 5, "l2mtu": 1598,
            "advertise": ["1G-baseT-full"]
        }],
        "chips": [{ "family": "qca8337", "ports": "all" }]
    });
    let mut plan = NetboxPlan::new(
        &device,
        Plan::BoardProfile {
            device_type: device.device_type().into(),
        },
    );
    plan.steps
        .push(PlanStep::UpdateBoardProfile(UpdateBoardProfile {
            device: plan_device(&device),
            device_type: device.device_type().into(),
            device_type_id: device.device_type_id().expect("its type"),
            profile: profile.to_string().into(),
            profile_before: None,
            unresolved: vec![],
        }));
    let after = plan.preview_topology().expect("preview");
    for other in after.list_devices() {
        let has = other.hw_profile().expect("valid").is_some();
        assert_eq!(
            has,
            other.device_type() == device.device_type(),
            "{}",
            other.name()
        );
    }
    let read = after
        .get_device_by_id(&device.id())
        .expect("the device")
        .hw_profile()
        .expect("valid")
        .expect("a profile");
    assert_eq!(read, BoardProfile::from_json(&profile).expect("valid"));
    // every RouterOS device of the type is one the plan changes the configuration of
    let configured: Vec<_> = plan.changed_devices(&[]).iter().map(|d| d.id()).collect();
    assert!(configured.contains(&device.id()));
}
