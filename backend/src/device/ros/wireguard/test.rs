use super::{encoded, private_key, public_key};
use crate::topology::{InterfaceId, TunnelId};

/// RFC 7748's test vector: the public key follows from the private one as `wg pubkey` has it.
#[test]
fn the_public_key_is_x25519s() {
    let private: [u8; 32] = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    assert_eq!(
        public_key(&private),
        hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
    );
}

/// Both ends compute the same keys from the secret, the tunnel and the interface; another
/// secret, tunnel or interface gives another key, clamped as X25519 takes it.
#[test]
fn the_keys_follow_from_the_secret() {
    let key = private_key("secret", TunnelId(1), InterfaceId(46));
    assert_eq!(key, private_key("secret", TunnelId(1), InterfaceId(46)));
    assert_ne!(key, private_key("other", TunnelId(1), InterfaceId(46)));
    assert_ne!(key, private_key("secret", TunnelId(2), InterfaceId(46)));
    assert_ne!(key, private_key("secret", TunnelId(1), InterfaceId(47)));
    assert_eq!(key[0] & 7, 0);
    assert_eq!(key[31] & 192, 64);
    assert_eq!(encoded(&key).0.len(), 44);
}

fn hex(text: &str) -> [u8; 32] {
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).expect("hex");
    }
    bytes
}

/// hub and spoke with a WireGuard tunnel between them (the hub's end with an address and its
/// DDNS name), and a tunnel of the hub to outside NetBox
fn hub_and_spoke() -> (
    crate::topology::TopologyHolder,
    crate::topology::DeviceId,
    crate::topology::DeviceId,
) {
    use crate::topology::{
        Device, Interface, IpAddressData, TunnelData, TunnelEnd, builder::TopologyBuilder,
    };
    let mut builder = TopologyBuilder::default();
    let device = |builder: &mut TopologyBuilder, name: &str| {
        let id = builder.devices.next_id();
        builder.devices.insert(
            id,
            Device {
                name: name.into(),
                has_routeros: true,
                ..Default::default()
            },
        );
        id
    };
    let hub = device(&mut builder, "hub");
    let spoke = device(&mut builder, "spoke");
    let address = builder.ip_addresses.next_id();
    builder.ip_addresses.insert(
        address,
        IpAddressData {
            ip: "10.255.99.0/31".parse().unwrap(),
            interface: None,
            prefix: None,
        },
    );
    let mut interface = |device, name: &str, ips: &[crate::topology::IpAddressId]| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ips: ips.into(),
                mtu: (name == "wg-outside").then_some(1380),
                ..Default::default()
            },
        );
        id
    };
    let at_hub = interface(hub, "wg-spoke", &[address]);
    let at_spoke = interface(spoke, "wg-hub", &[]);
    let outside = interface(hub, "wg-outside", &[]);
    let end = |interface, role: &str, endpoint: Option<&str>| TunnelEnd {
        interface: Some(interface),
        role: role.into(),
        endpoint: endpoint.map(Into::into),
        ..Default::default()
    };
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "hub – spoke".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            tunnel_id: Some(13300),
            ends: Box::new([
                end(at_hub, "hub", Some("hub.example.net")),
                end(at_spoke, "spoke", None),
            ]),
            ..Default::default()
        },
    );
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "office".into(),
            status: "disabled".into(),
            encapsulation: "wireguard".into(),
            tunnel_id: Some(13301),
            description: "office router, not ours".into(),
            ends: Box::new([end(outside, "peer", None)]),
            bgp_groups: Box::new([]),
            ipsec: None,
        },
    );
    (builder.into(), hub, spoke)
}

/// A tunnel's interface is one of its own with its addresses, never a bridge.
#[tokio::test]
async fn a_tunnel_is_an_interface_of_its_own() {
    use crate::device::ros::l2::{EndpointNameGenerator, L2Setup};
    let (topology, hub, _) = hub_and_spoke();
    let device = topology.devices_by_id(hub).await.unwrap();
    let l2 = L2Setup::new(&device, EndpointNameGenerator).unwrap();
    assert!(l2.simple_bridges.is_empty() && l2.tagged_bridges.is_empty());
    let tunnels = l2
        .logical_interfaces()
        .map(|logical| {
            (
                logical.if_name.to_string(),
                logical
                    .addresses
                    .iter()
                    .filter_map(|address| address.net())
                    .map(|net| net.to_string())
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        tunnels.into_iter().collect::<Vec<_>>(),
        [
            ("wg-outside".into(), vec![]),
            ("wg-spoke".into(), vec!["10.255.99.0/31".to_string()])
        ]
    );
}

/// Each end gets its interface and the other end's key as its peer, the spoke the hub's name
/// to connect to and a keepalive; a hand-made interface stays with its peer, as does the peer
/// of a tunnel to outside NetBox, and one the provisioner wrote for a tunnel gone goes.
#[tokio::test]
async fn each_end_gets_the_other_as_its_peer() {
    use super::{KEEPALIVE, ends_at};
    use crate::device::ros::{WireguardDataCurrent, WireguardDataTarget};
    use mikrotik_model::{
        ascii::AsciiString,
        model::{
            InterfaceWireguardByName, InterfaceWireguardCfg, InterfaceWireguardPeersById,
            InterfaceWireguardPeersCfg,
        },
    };
    let (topology, hub, spoke) = hub_and_spoke();
    let hub = topology.devices_by_id(hub).await.unwrap();
    let spoke = topology.devices_by_id(spoke).await.unwrap();
    let interface = |name: &str, comment: Option<&str>| {
        InterfaceWireguardByName(InterfaceWireguardCfg {
            comment: comment.map(AsciiString::from),
            disabled: false,
            listen_port: 13231,
            mtu: 1420,
            name: name.into(),
            private_key: "cHJpdmF0ZS1rZXktb2YtYS10ZXN0LW5vdC11c2VkLTA=".into(),
        })
    };
    let peer = |interface: &str, key: &str| InterfaceWireguardPeersById {
        id: mikrotik_model::value::Id(1),
        data: InterfaceWireguardPeersCfg {
            allowed_address: Default::default(),
            comment: None,
            disabled: false,
            endpoint_address: None,
            endpoint_port: None,
            interface: interface.into(),
            persistent_keepalive: None,
            preshared_key: None,
            public_key: key.into(),
        },
    };
    let current = WireguardDataCurrent {
        wireguard: Box::new([
            interface("wg-hand", None),
            interface("wg-old", Some("netbox-provisioner: tunnel 9")),
            interface("wg-spoke", None),
        ]),
        peers: Box::new([
            peer("wg-hand", "hand"),
            peer("wg-old", "old"),
            peer("wg-spoke", "before"),
            peer("wg-outside", "office"),
        ]),
    };
    let mut at_hub = WireguardDataTarget::new(b"");
    at_hub
        .generate_from(&current, &ends_at(&hub), "secret")
        .unwrap();
    let mut at_spoke = WireguardDataTarget::new(b"");
    at_spoke
        .generate_from(
            &WireguardDataCurrent {
                wireguard: Box::new([]),
                peers: Box::new([]),
            },
            &ends_at(&spoke),
            "secret",
        )
        .unwrap();

    let names = |target: &WireguardDataTarget| {
        target
            .wireguard
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&at_hub), ["wg-hand", "wg-outside", "wg-spoke"]);
    assert_eq!(names(&at_spoke), ["wg-hub"]);
    let outside = &at_hub.wireguard[&AsciiString::from("wg-outside")].0;
    assert!(outside.disabled);
    assert_eq!((outside.listen_port, outside.mtu), (13301, 1380));
    let peers = |target: &WireguardDataTarget| {
        target
            .peers
            .keys()
            .map(|(interface, key)| (interface.to_string(), key.to_string()))
            .collect::<Vec<_>>()
    };
    let public = |target: &WireguardDataTarget, name: &str| {
        let private = &target.wireguard[&AsciiString::from(name)].0.private_key;
        let mut bytes = [0; 32];
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode_slice(&private.0, &mut bytes)
            .unwrap();
        super::encoded(&super::public_key(&bytes)).to_string()
    };
    let mut expected_at_hub = vec![
        ("wg-hand".to_string(), "hand".to_string()),
        ("wg-outside".to_string(), "office".to_string()),
        ("wg-spoke".to_string(), public(&at_spoke, "wg-hub")),
    ];
    expected_at_hub.sort();
    assert_eq!(peers(&at_hub), expected_at_hub);
    assert_eq!(
        peers(&at_spoke),
        [("wg-hub".to_string(), public(&at_hub, "wg-spoke"))]
    );
    let to_hub = at_spoke.peers.values().next().unwrap();
    assert_eq!(
        (
            to_hub.endpoint_address.as_ref().map(ToString::to_string),
            to_hub.endpoint_port,
            to_hub.persistent_keepalive
        ),
        (Some("hub.example.net".into()), Some(13300), Some(KEEPALIVE))
    );
    let to_spoke = &at_hub.peers[&(
        AsciiString::from("wg-spoke"),
        AsciiString::from(public(&at_spoke, "wg-hub").as_str()),
    )];
    assert_eq!(
        (
            &to_spoke.endpoint_address,
            to_spoke.endpoint_port,
            to_spoke.persistent_keepalive
        ),
        (&None, Some(0), None)
    );
    assert_eq!(to_spoke.allowed_address.len(), 2);
}

/// Who connects out follows the devices' `vpn_hub`, NetBox's role only between equals.
#[test]
fn the_weaker_hub_connects_out() {
    use super::{OtherEnd, WireguardEnd};
    use mikrotik_model::ascii::AsciiString;
    let end = |role: &str, hub: Option<u32>, other: Option<u32>| WireguardEnd {
        tunnel: TunnelId(1),
        port: Some(13300),
        disabled: false,
        interface: InterfaceId(1),
        name: AsciiString::from("wg"),
        mtu: None,
        role: role.into(),
        hub,
        other: Some(OtherEnd {
            interface: InterfaceId(2),
            endpoint: None,
            hub: other,
        }),
    };
    assert!(end("hub", None, Some(10)).connects_out());
    assert!(end("peer", Some(5), Some(10)).connects_out());
    assert!(!end("spoke", Some(10), None).connects_out());
    assert!(end("spoke", None, None).connects_out());
    assert!(!end("peer", None, None).connects_out());
}

/// Over IPv6 where both ends have one as `outside_ip`, else over IPv4: the other's IPv4, its
/// name, and its IPv6 only where it has nothing else.
#[test]
fn ipv6_where_both_ends_have_it() {
    use super::endpoint;
    let v6 = |ip: &str| Some(std::net::IpAddr::V6(ip.parse().unwrap()));
    let v4 = |ip: &str| Some(std::net::IpAddr::V4(ip.parse().unwrap()));
    let name = Some("hub.example.net");
    let at = |own, other, name| endpoint(own, other, name).map(String::from);
    assert_eq!(
        at(v6("2001:db8::1"), v6("2001:db8:1::1"), name),
        Some("2001:db8:1::1".into())
    );
    assert_eq!(
        at(None, v6("2001:db8:1::1"), name),
        Some("hub.example.net".into())
    );
    assert_eq!(
        at(v4("192.0.2.1"), v6("2001:db8:1::1"), name),
        Some("hub.example.net".into())
    );
    assert_eq!(
        at(None, v6("2001:db8:1::1"), None),
        Some("2001:db8:1::1".into())
    );
    assert_eq!(
        at(v6("2001:db8::1"), v4("198.51.100.1"), name),
        Some("198.51.100.1".into())
    );
    assert_eq!(at(None, None, name), Some("hub.example.net".into()));
    assert_eq!(at(v6("2001:db8::1"), None, None), None);
}
