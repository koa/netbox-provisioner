//! Scope: Tests of `device::ros::diff_view`; nothing else.
use super::*;

fn pair(key: &'static [u8], value: &'static [u8]) -> KeyValuePair<'static> {
    KeyValuePair {
        key,
        value: Cow::Borrowed(value),
    }
}

fn mutation(
    resource: &'static [u8],
    operation: ResourceMutationOperation<'static>,
    fields: &[KeyValuePair<'static>],
    before: &[KeyValuePair<'static>],
) -> ResourceMutation<'static> {
    ResourceMutation {
        resource,
        operation,
        fields: fields.into(),
        before: before.into(),
        depends: Box::new([]),
        provides: Box::new([]),
        ordering: Default::default(),
    }
}

fn plain(value: &str) -> FieldValue {
    FieldValue::Plain(value.into())
}

/// A rename, an unset field, a removal and an add, as the script runs them.
fn mutations() -> [ResourceMutation<'static>; 4] {
    [
        mutation(
            b"interface/ethernet",
            ResourceMutationOperation::UpdateByKey(pair(b"name", b"e05")),
            &[pair(b"name", b"e05-test"), pair(b"!comment", b"")],
            &[pair(b"name", b"e05"), pair(b"comment", b"by hand")],
        ),
        mutation(
            b"ip/address",
            ResourceMutationOperation::RemoveByKey(pair(b"address", b"10.0.0.1/24")),
            &[],
            &[pair(b"address", b"10.0.0.1/24"), pair(b"interface", b"e05")],
        ),
        mutation(
            b"interface/bridge/port",
            ResourceMutationOperation::Add,
            &[pair(b"bridge", b"bridge"), pair(b"interface", b"e05-test")],
            &[],
        ),
        mutation(
            b"system/identity",
            ResourceMutationOperation::UpdateSingle,
            &[pair(b"name", b"new")],
            &[pair(b"name", b"old")],
        ),
    ]
}

/// Each entry with its fields before and after; an unset field has no value.
#[test]
fn entries_name_the_values_before_and_after() {
    let entries = entry_changes(&mutations());
    let ethernet = &entries[0];
    assert_eq!(ethernet.kind, EntryChangeKind::Set);
    assert_eq!(ethernet.entry.as_deref(), Some("name=e05"));
    assert_eq!(
        ethernet.fields.as_ref(),
        [
            DiffField {
                field: "name".into(),
                before: Some(plain("e05")),
                after: Some(plain("e05-test")),
            },
            DiffField {
                field: "comment".into(),
                before: Some(plain("by hand")),
                after: None,
            },
        ]
    );
    assert_eq!(entries[1].kind, EntryChangeKind::Remove);
    assert_eq!(entries[1].fields[1].before, Some(plain("e05")));
    assert_eq!(entries[2].kind, EntryChangeKind::Add);
    assert_eq!(entries[2].entry, None);
    assert_eq!(entries[3].fields[0].before, Some(plain("old")));
}

/// A secret (an OSPF key) is a value of its own kind: an admin gets it, marked as a secret,
/// anyone else a masked value without it; its neighbor field is plain, and `Debug` leaves it
/// out.
#[test]
fn a_secret_is_shown_to_an_admin_only() {
    let entries = entry_changes(&[mutation(
        b"routing/ospf/interface-template",
        ResourceMutationOperation::UpdateByKey(pair(b"comment", b"ospf 10.0.0.0/31")),
        &[pair(b"auth", b"sha256"), pair(b"auth-key", b"0123abcd")],
        &[pair(b"auth-key", b"4567ef01")],
    )]);
    let fields = &entries[0].fields;
    assert_eq!(fields[0].after, Some(plain("sha256")));
    let key = &fields[1];
    assert_eq!(key.before, Some(FieldValue::Secret("4567ef01".into())));
    assert_eq!(
        key.after.as_ref().map(|value| value.shown(true)),
        Some(DiffValue::Shown(ShownValue {
            value: "0123abcd".into(),
            secret: true,
        }))
    );
    assert_eq!(
        key.after.as_ref().map(|value| value.shown(false)),
        Some(DiffValue::Masked(MaskedValue {
            reason: MaskReason::NotAdmin,
        }))
    );
    assert_eq!(
        fields[0].after.as_ref().map(|value| value.shown(false)),
        Some(DiffValue::Shown(ShownValue {
            value: "sha256".into(),
            secret: false,
        }))
    );
    let logged = format!("{entries:?}");
    assert!(
        !logged.contains("0123abcd") && !logged.contains("4567ef01"),
        "{logged}"
    );
}

/// The removed address and the bridge port need a closer look; the renamed port and the
/// identity don't (E13).
#[test]
fn removed_addresses_and_bridge_ports_are_concerns() {
    let concerns = entry_changes(&mutations())
        .iter()
        .map(|entry| entry.concern)
        .collect::<Vec<_>>();
    assert_eq!(
        concerns,
        [
            None,
            Some(DiffConcern::RemovesAddress),
            Some(DiffConcern::BridgePort),
            None
        ]
    );
    assert_eq!(
        DiffConcern::of("routing/ospf/interface-template", EntryChangeKind::Set),
        Some(DiffConcern::Ospf)
    );
    // an address added cuts nothing
    assert_eq!(DiffConcern::of("ip/address", EntryChangeKind::Add), None);
}

/// The way back runs the other way: the add removed, the removal added again, the renamed
/// port found by its new name and given its old name and comment back.
#[test]
fn the_script_back_undoes_each_in_reverse() {
    let script = revert_script(&mutations()).unwrap();
    assert_eq!(
        &*script,
        "/system/identity\n\
         set name=old \n\
         /interface/bridge/port\n\
         remove [find bridge=bridge interface=e05-test dynamic!=yes]\n\
         /ip/address\n\
         add address=\"10.0.0.1/24\" interface=e05 \n\
         /interface/ethernet\n\
         set [ find name=e05-test] name=e05 comment=\"by hand\" \n"
    );
}
