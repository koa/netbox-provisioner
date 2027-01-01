//! Scope: Tests of the session's choice of access; nothing else.
use super::*;

#[test]
fn the_extension_gives_each_device_its_choice() {
    let value = serde_json::json!([
        { "device": 3, "address": "192.168.88.1" },
        { "device": 5, "credentialName": "lab", "adhocCredentials": null },
        { "device": 7, "adhocCredentials": { "username": "admin", "password": "hunter2" } },
    ]);
    let access = SessionAccess::from_extension(&value).expect("read");
    assert_eq!(access.0.len(), 3);
    let shown = format!("{:?}", access.0[&DeviceId(7)]);
    assert!(!shown.contains("hunter2"), "no password in a log: {shown}");
    assert!(SessionAccess::from_extension(&serde_json::json!({"device": 3})).is_none());
}

#[tokio::test]
async fn a_device_is_reached_the_sessions_way_within_it_and_netbox_s_outside() {
    let access = Arc::new(
        SessionAccess::from_extension(&serde_json::json!([
            { "device": 3, "address": "192.168.88.1" },
        ]))
        .unwrap(),
    );
    let inside = within(Some(access.clone()), async {
        // a task spawned for the session takes it along
        let carried = current();
        tokio::spawn(within(carried, async { target_for(DeviceId(3)) }))
            .await
            .unwrap()
    })
    .await;
    assert_eq!(
        format!("{inside:?}"),
        format!("{:?}", access.0[&DeviceId(3)])
    );
    let other = within(Some(access), async { target_for(DeviceId(4)) }).await;
    assert_eq!(
        format!("{other:?}"),
        format!("{:?}", DeviceTarget::default())
    );
    let outside = target_for(DeviceId(3));
    assert_eq!(
        format!("{outside:?}"),
        format!("{:?}", DeviceTarget::default())
    );
}
