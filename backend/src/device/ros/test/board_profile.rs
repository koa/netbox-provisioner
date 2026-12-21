//! Scope: A device with the board profile of its device type, in the base configuration; the
//! profile itself is tested with `hw_facts`.
use crate::device::ros::{BaseDeviceDataTarget, SetupError, hw_facts::BoardProfile};

fn rb750gr2() -> BoardProfile {
    BoardProfile::from_json(&serde_json::json!({
        "schema": 1,
        "ethernet": [{
            "name": "ether", "count": 5, "l2mtu": 1598,
            "advertise": ["1G-baseT-full"]
        }],
        "chips": [{ "family": "qca8337", "ports": "ether1-5" }]
    }))
    .expect("valid")
}

/// 1og-tv: a hEX (RB750Gr2) the table has no ports for.
#[test]
fn a_board_missing_from_the_table_works_with_its_profile() {
    assert!(matches!(
        BaseDeviceDataTarget::new(b"RB750Gr2"),
        Err(SetupError::NoPortsFound(_))
    ));
    let profile = rb750gr2();
    let target = BaseDeviceDataTarget::for_device(Some(&profile), b"RB750Gr2").expect("ports");
    assert_eq!(target.ethernet.len(), 5);
}

/// The profile of the device type goes before the table, also for a board the table has.
#[test]
fn the_profile_goes_before_the_table() {
    let profile = rb750gr2();
    let target =
        BaseDeviceDataTarget::for_device(Some(&profile), b"CRS326-24G-2S+").expect("ports");
    assert_eq!(target.ethernet.len(), 5);
}
