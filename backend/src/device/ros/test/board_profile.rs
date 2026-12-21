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

/// An access point of a device type that has a profile only: the package of its radios is the
/// profile's, for a board the table doesn't know.
#[test]
fn the_radio_package_of_an_access_point_is_the_one_of_its_profile() {
    use crate::{
        device::ros::{RadioPackage, needed_radio_package},
        topology::{
            DeviceId,
            test::{example_response, example_topology, topology_from},
        },
    };
    let ap_id = example_topology()
        .list_devices()
        .find(|device| device.has_routeros() && device.wlan_ap_of().is_some())
        .map(|device| device.id().0)
        .expect("an access point");
    let mut raw = example_response();
    let entry = raw["data"]["device_list"]
        .as_array_mut()
        .and_then(|devices| {
            devices
                .iter_mut()
                .find(|entry| entry["id"] == ap_id.to_string().as_str())
        })
        .expect("its entry");
    entry["device_type"]["custom_field_data"] = serde_json::json!({
        "hw_profile": {
            "schema": 1,
            "ethernet": [{ "name": "ether", "count": 1, "l2mtu": 1600, "advertise": ["1G-baseT-full"] }],
            "radio_package": "wifi-qcom"
        }
    });
    let topology = topology_from(raw);
    let device = topology.get_device_by_id(&DeviceId(ap_id)).expect("the AP");
    assert_eq!(
        needed_radio_package(&device, b"Unknown-Board"),
        Some(RadioPackage::WifiQcom)
    );
}
