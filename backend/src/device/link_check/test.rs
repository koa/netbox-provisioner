//! Scope: Tests of `device::link_check`; nothing else.
use super::*;
use crate::topology::interfaces::test::Net;
use std::sync::Arc;

/// The ends as `device port`, the targets as `device address`.
fn described(layout: &Layout) -> (Vec<String>, Vec<String>) {
    (
        layout
            .ends
            .iter()
            .map(|end| format!("{} {}", end.device().unwrap().name(), end.name()))
            .collect(),
        layout
            .targets
            .iter()
            .map(|(device, address)| format!("{} {address}", device.name()))
            .collect(),
    )
}

/// A direct link: r1's port and r2's, r2 pinged at its address on the link.
#[test]
fn a_direct_link_goes_to_the_far_router() {
    let net = Net::new();
    let (r1, link) = (net.r1, net.link);
    let topology = Arc::new(net.builder.build());
    let device = topology.get_device_by_id(&r1).unwrap();
    let layout = layout(&device, link.0).unwrap();
    assert_eq!(
        described(&layout),
        (
            vec!["r1 ether1".to_string(), "r2 ether1".to_string()],
            vec!["r2 172.17.1.1".to_string()]
        )
    );
}

/// A radio link from r1's port: every port and radio along it, the far router pinged on the
/// segment (the bridge devices have no primary IPv4 here).
#[test]
fn a_radio_link_goes_over_both_bridges() {
    let net = Net::new();
    let r1 = net.r1;
    let port = net.interface(r1, "ether3");
    let topology = Arc::new(net.builder.build());
    let device = topology.get_device_by_id(&r1).unwrap();
    let (ends, targets) = described(&layout(&device, port.0).unwrap());
    assert_eq!(ends.first().map(String::as_str), Some("r1 ether3"));
    assert_eq!(ends.last().map(String::as_str), Some("r2 ether2"));
    assert_eq!(ends.len(), 6, "{ends:?}");
    assert_eq!(targets, ["r2 172.17.1.10"]);
}

/// A row that is no link is refused.
#[test]
fn a_customer_port_is_no_link() {
    let net = Net::new();
    let r1 = net.r1;
    let topology = Arc::new(net.builder.build());
    let device = topology.get_device_by_id(&r1).unwrap();
    let customer = device
        .interface_view()
        .rows
        .iter()
        .find(|row| row.task == InterfaceTask::Customer)
        .map(|row| row.interface.id)
        .unwrap();
    assert!(matches!(layout(&device, customer), Err(Error::NotALink(_))));
}
