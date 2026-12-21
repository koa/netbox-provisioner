//! Scope: Tests of the addresses on the interfaces; not the DHCP pool (`dhcp`).
use crate::device::ros::BaseDeviceDataTarget;
use ipnet::{IpNet, Ipv6Net};

/// RouterOS rejects `auto-link-local=no` on anything but a link-local address.
#[test]
pub fn test_auto_link_local_only_off_for_link_local() {
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    let global: Ipv6Net = "2a02:16a:fe00:102::1/64".parse().unwrap();
    let link_local: Ipv6Net = "fe80::1/64".parse().unwrap();
    target.set_ip_address(IpNet::V6(global), "ether2");
    target.set_ip_address(IpNet::V6(link_local), "ether2");
    assert!(target.ipv_6_address[&global].0.auto_link_local);
    assert!(!target.ipv_6_address[&link_local].0.auto_link_local);
}

/// An address or DHCP client NetBox has, disabled by hand, is enabled again: `disabled` was
/// read only in mikrotik-model, so the diff never saw it and such an address stayed off.
#[test]
fn disabled_by_hand_is_enabled_again() {
    use super::empty_current;
    use mikrotik_model::model::{IpAddressByAddress, IpDhcpClientById};
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    let address: IpNet = "192.168.9.1/24".parse().unwrap();
    target.set_ip_address(address, "ether2");
    target.enable_dhcp_client("ether1".into(), false);
    let mut current = empty_current(&target);
    let IpNet::V4(v4) = address else {
        unreachable!()
    };
    let mut disabled_address = target.ipv_4_address[&v4].clone();
    // the target has the address and the client's interface in the key only
    disabled_address.0.address = v4;
    disabled_address.0.disabled = true;
    current.ipv_4_address = Box::new([IpAddressByAddress(disabled_address.0)]);
    let mut client = target.dhcp_v_4_client.values().next().unwrap().clone();
    client.interface = "ether1".into();
    client.disabled = true;
    current.dhcp_v_4_client = Box::new([IpDhcpClientById {
        id: "*1".into(),
        data: client,
    }]);
    let changes = target
        .generate_mutations(&current)
        .unwrap()
        .iter()
        .filter(|m| m.resource == b"ip/address" || m.resource == b"ip/dhcp-client")
        .map(|m| {
            let fields = m
                .fields
                .iter()
                .map(|field| {
                    format!(
                        "{}={}",
                        String::from_utf8_lossy(field.key),
                        String::from_utf8_lossy(&field.value)
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            format!("{} {fields}", String::from_utf8_lossy(m.resource))
        })
        .collect::<Vec<_>>();
    // two resources that don't depend on each other: mikrotik-model builds them in no fixed
    // order (its generator walks hash maps), so the order is not what is asserted
    let mut changes = changes;
    changes.sort();
    assert_eq!(
        changes,
        ["ip/address disabled=no", "ip/dhcp-client disabled=no"]
    );
}
