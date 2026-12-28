//! Scope: Tests of `device::vpn`'s inventory from tables built by hand; nothing else.
use super::*;
use mikrotik_model::{
    model::{
        InterfaceGre6SeenStateBuilder, InterfaceOvpnClientStateBuilder,
        InterfaceWireguardSeenPeersStateBuilder, InterfaceWireguardSeenStateBuilder,
        IpIpsecSeenPeerStateBuilder, IpIpsecSeenPolicyStateBuilder, RoutingBgpSessionStateBuilder,
    },
    resource::{DeserializeRosBuilder, DeserializeRosResource},
};

/// A row as a device answers it.
fn row<B, R>(fields: &[(&str, &str)]) -> R
where
    B: DeserializeRosBuilder<R> + Default,
    B::Context: Default,
    R: DeserializeRosResource,
{
    let mut builder = B::init(&B::Context::default());
    for (key, value) in fields {
        builder.append_field(key.as_bytes(), Some(value.as_bytes()));
    }
    builder.build().unwrap()
}

/// A hub's WireGuard interface with a peer seen 31 s ago and one silent since the start, a
/// GRE6 tunnel with IPsec whose phase 2 is up, a disabled OpenVPN client, an IPsec peer
/// waiting, and an eBGP session (rows as a CHR 7.24.6 answered).
fn tables() -> VpnTables {
    VpnTables {
        wireguard: Box::new([row::<InterfaceWireguardSeenStateBuilder, _>(&[
            (".id", "*3"),
            ("name", "wg-spokes"),
            ("listen-port", "13231"),
            ("mtu", "1420"),
            ("disabled", "false"),
            ("running", "true"),
            ("private-key", "not shown"),
            ("public-key", "R1fpA1QffzUDevIECFy9k/nJmJNcJLbXiX7Ptl0ouVw="),
        ])]),
        wireguard_peers: Box::new([
            row::<InterfaceWireguardSeenPeersStateBuilder, _>(&[
                (".id", "*1"),
                ("interface", "wg-spokes"),
                ("name", "peer1"),
                ("endpoint-address", ""),
                ("endpoint-port", "0"),
                ("current-endpoint-address", "192.0.2.2"),
                ("current-endpoint-port", "51040"),
                ("last-handshake", "31s"),
                ("allowed-address", "0.0.0.0/0,::/0"),
                ("disabled", "false"),
            ]),
            row::<InterfaceWireguardSeenPeersStateBuilder, _>(&[
                (".id", "*2"),
                ("interface", "wg-spokes"),
                ("name", "peer2"),
                ("endpoint-address", "spoke.example.com"),
                ("endpoint-port", "13231"),
                ("persistent-keepalive", "25s"),
                ("preshared-key", "not shown"),
                ("disabled", "false"),
            ]),
        ]),
        gre6: Box::new([row::<InterfaceGre6SeenStateBuilder, _>(&[
            (".id", "*7"),
            ("name", "gre6-hub"),
            ("local-address", "2001:db8::2"),
            ("remote-address", "2001:db8::1"),
            ("ipsec-secret", "not shown"),
            ("disabled", "false"),
            ("running", "true"),
        ])]),
        ovpn_clients: Box::new([row::<InterfaceOvpnClientStateBuilder, _>(&[
            (".id", "*A"),
            ("name", "ovpn-colab"),
            ("connect-to", "192.0.2.4"),
            ("port", "1194"),
            ("password", "not shown"),
            ("disabled", "true"),
            ("running", "false"),
        ])]),
        ipsec_peers: Box::new([
            // the one the GRE6 tunnel's `ipsec-secret` makes, named after it
            row::<IpIpsecSeenPeerStateBuilder, _>(&[
                (".id", "*1"),
                ("name", "gre6-hub"),
                ("address", "2001:db8::1/128"),
                ("dynamic", "true"),
            ]),
            row::<IpIpsecSeenPeerStateBuilder, _>(&[
                (".id", "*2"),
                ("name", "office"),
                ("address", "198.51.100.7/32"),
                ("dynamic", "false"),
                ("disabled", "false"),
            ]),
        ]),
        ipsec_policies: Box::new([
            row::<IpIpsecSeenPolicyStateBuilder, _>(&[
                (".id", "*1000000"),
                ("peer", "gre6-hub"),
                ("ph2-state", "established"),
            ]),
            row::<IpIpsecSeenPolicyStateBuilder, _>(&[
                (".id", "*1000001"),
                ("peer", "office"),
                ("ph2-state", "no-phase2"),
            ]),
        ]),
        bgp_sessions: Box::new([row::<RoutingBgpSessionStateBuilder, _>(&[
            (".id", "*2800001"),
            ("name", "to-spoke-1"),
            ("established", "true"),
            ("uptime", "19s640ms"),
            ("prefix-count", "3"),
            ("local.as", "65001"),
            ("remote.address", "10.9.0.1"),
            ("remote.as", "65002"),
        ])]),
        ..Default::default()
    }
}

/// Each tunnel by kind with its state: WireGuard up by its fresh handshake, GRE6 up with its
/// phase 2, the client disabled, the IPsec peer down; the peer GRE6's secret made isn't a
/// tunnel of its own.
#[test]
fn the_tunnels_with_their_state() {
    let inventory = inventory(&tables());
    let seen = inventory
        .tunnels
        .iter()
        .map(|tunnel| {
            (
                tunnel.kind,
                &*tunnel.name,
                tunnel.state,
                tunnel.local.as_deref(),
                tunnel.remote.as_deref(),
                tunnel.ipsec,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        [
            (
                TunnelKind::Wireguard,
                "wg-spokes",
                TunnelState::Up,
                Some("Port 13231"),
                None,
                false
            ),
            (
                TunnelKind::Gre6,
                "gre6-hub",
                TunnelState::Up,
                Some("2001:db8::2"),
                Some("2001:db8::1"),
                true
            ),
            (
                TunnelKind::OpenvpnClient,
                "ovpn-colab",
                TunnelState::Disabled,
                None,
                Some("192.0.2.4:1194"),
                false
            ),
            (
                TunnelKind::Ipsec,
                "office",
                TunnelState::Down,
                None,
                Some("198.51.100.7/32"),
                true
            ),
        ]
    );
}

/// A peer that waits has no endpoint, one that reaches out its name and port; only the one
/// with a handshake in the last 3 min is up.
#[test]
fn wireguard_peers_with_their_endpoints() {
    let inventory = inventory(&tables());
    let peers = inventory.tunnels[0]
        .peers
        .iter()
        .map(|peer| {
            (
                peer.name.as_deref(),
                peer.endpoint.as_deref(),
                peer.current_endpoint.as_deref(),
                peer.up,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        peers,
        [
            (Some("peer1"), None, Some("192.0.2.2:51040"), true),
            (Some("peer2"), Some("spoke.example.com:13231"), None, false),
        ]
    );
}

/// The session with its peer and what it took; no secret anywhere in what is shown.
#[test]
fn bgp_sessions_and_no_secrets() {
    let inventory = inventory(&tables());
    assert_eq!(
        inventory.bgp_sessions.as_ref(),
        [BgpSessionSeen {
            name: "to-spoke-1".into(),
            remote_address: Some("10.9.0.1".into()),
            remote_as: Some(65002.into()),
            local_as: Some(65001.into()),
            established: true,
            uptime: Some("19s640ms".into()),
            prefix_count: Some(3),
        }]
    );
    assert!(!format!("{inventory:?}").contains("not shown"));
}

/// A hub and a spoke with a WireGuard tunnel in NetBox (the hub's end `wg-spoke`, the spoke's
/// `wg-hub`), and at the hub a GRE tunnel to a network outside NetBox, one termination with
/// the other end in its description.
fn netbox() -> (crate::topology::TopologyHolder, crate::topology::DeviceId) {
    use crate::topology::{
        Device, Interface, InterfaceId, TunnelData, TunnelEnd, builder::TopologyBuilder,
    };
    let mut builder = TopologyBuilder::default();
    let interface = |builder: &mut TopologyBuilder, device, name: &str| -> InterfaceId {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ..Default::default()
            },
        );
        id
    };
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
    let at_hub = interface(&mut builder, hub, "wg-spoke");
    let at_spoke = interface(&mut builder, spoke, "wg-hub");
    let gre = interface(&mut builder, hub, "gre-office");
    let end = |interface, role: &str| TunnelEnd {
        interface: Some(interface),
        role: role.into(),
        ..Default::default()
    };
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "hub – spoke".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            ends: Box::new([end(at_hub, "hub"), end(at_spoke, "spoke")]),
            ..Default::default()
        },
    );
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "office".into(),
            status: "active".into(),
            encapsulation: "gre".into(),
            description: "office router, not ours".into(),
            ends: Box::new([end(gre, "peer")]),
            ..Default::default()
        },
    );
    (builder.into(), hub)
}

/// The hub's ends in NetBox, each with its other end: the spoke's interface, or the
/// description of a tunnel to outside NetBox.
#[tokio::test]
async fn netbox_names_the_ends_at_the_device() {
    let (topology, hub) = netbox();
    let device = topology.devices_by_id(hub).await.unwrap();
    let mut ends = netbox_ends(&device, None)
        .into_iter()
        .map(|end| {
            (
                end.interface.to_string(),
                end.encapsulation.to_string(),
                end.role.to_string(),
                end.other_end.map(|other| other.to_string()),
            )
        })
        .collect::<Vec<_>>();
    ends.sort();
    assert_eq!(
        ends,
        [
            (
                "gre-office".into(),
                "gre".into(),
                "peer".into(),
                Some("office router, not ours".into())
            ),
            (
                "wg-spoke".into(),
                "wireguard".into(),
                "hub".into(),
                Some("spoke wg-hub".into())
            ),
        ]
    );
}

/// A tunnel of the device with NetBox's of the same name beside it; one whose kind doesn't fit
/// NetBox's encapsulation marked; one only NetBox has listed apart.
#[test]
fn the_device_beside_netbox() {
    let netbox_end = |interface: &str, encapsulation: &str| TunnelInNetbox {
        id: 1,
        name: "t".into(),
        encapsulation: encapsulation.into(),
        status: "active".into(),
        role: "peer".into(),
        interface: interface.into(),
        other_end: None,
        outside_peer: None,
    };
    let compared = compare(
        inventory(&tables()),
        &[
            netbox_end("wg-spokes", "wireguard"),
            netbox_end("gre6-hub", "wireguard"),
            netbox_end("wg-missing", "wireguard"),
        ],
    );
    let beside = compared
        .tunnels
        .iter()
        .map(|tunnel| (&*tunnel.name, tunnel.netbox.is_some(), tunnel.kind_differs))
        .collect::<Vec<_>>();
    assert_eq!(
        beside,
        [
            ("wg-spokes", true, false),
            ("gre6-hub", true, true),
            ("ovpn-colab", false, false),
            ("office", false, false),
        ]
    );
    assert_eq!(
        compared
            .netbox_only
            .iter()
            .map(|end| &*end.interface)
            .collect::<Vec<_>>(),
        ["wg-missing"]
    );
    assert!(fits(TunnelKind::Ipsec, "ipsec-transport"));
    assert!(fits(TunnelKind::Eoip, "gre"));
    assert!(!fits(TunnelKind::Ipip, "gre"));
}

/// A tunnel in NetBox's answer reaches the topology: its termination at an interface of a
/// device of the stored export, with the custom field `endpoint`.
#[tokio::test]
async fn netbox_answers_a_tunnel() {
    use crate::topology::test::{example_response, topology_from};
    let mut raw = example_response();
    let device = raw["data"]["device_list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| !device["interfaces"].as_array().unwrap().is_empty())
        .unwrap()
        .clone();
    let interface = &device["interfaces"][0];
    let interface_id: i64 = interface["id"].as_str().unwrap().parse().unwrap();
    raw["data"]["tunnel_list"] = serde_json::json!([{
        "id": "7",
        "name": "to the office",
        "status": "active",
        "encapsulation": "wireguard",
        "tunnel_id": null,
        "description": "office router",
        "custom_field_data": {},
        "ipsec_profile": null,
        "terminations": [{
            "id": "9",
            "role": "hub",
            "termination_type": {"app_label": "dcim", "model": "interface"},
            "termination_id": interface_id,
            "outside_ip": null,
            "custom_field_data": {"endpoint": "hub.example.net"},
        }],
    }]);
    let topology = topology_from(raw);
    let tunnel = &topology.tunnels()[&crate::topology::TunnelId(7)];
    assert_eq!(tunnel.ends[0].endpoint.as_deref(), Some("hub.example.net"));
    let device_id = crate::topology::DeviceId(device["id"].as_str().unwrap().parse().unwrap());
    let device = topology.get_device_by_id(&device_id).unwrap();
    let ends = netbox_ends(&device, None);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert_eq!(ends[0].other_end.as_deref(), Some("office router"));
    // what a device without tunnels reads: NetBox's tunnel only NetBox has
    let read = of_device(&device, &VpnTables::default(), None);
    assert_eq!(read.netbox_only.len(), 1, "{read:?}");
}

/// The provisioner's GRE tunnel (`device::ros::ipsec`): its IPsec peer `netbox-tunnel-<id>`,
/// with the comment of the GRE6 interface, is that tunnel's IPsec (router-loch showed it as an
/// IPsec of its own, "nicht in NetBox"): the GRE6 row has IPsec and is up only with its phase 2.
#[test]
fn the_provisioners_ipsec_belongs_to_its_gre_tunnel() {
    let comment = "netbox-provisioner: tunnel 35";
    let tables = |ph2: &str| VpnTables {
        gre6: Box::new([row::<InterfaceGre6SeenStateBuilder, _>(&[
            (".id", "*7"),
            ("name", "gre-router-schmidrueti"),
            ("comment", comment),
            ("local-address", "2001:db8::2"),
            ("remote-address", "2001:db8::1"),
            ("disabled", "false"),
            ("running", "true"),
        ])]),
        ipsec_peers: Box::new([row::<IpIpsecSeenPeerStateBuilder, _>(&[
            (".id", "*3"),
            ("name", "netbox-tunnel-35"),
            ("comment", comment),
            ("address", "2001:db8::1/128"),
            ("dynamic", "false"),
            ("disabled", "false"),
        ])]),
        ipsec_policies: Box::new([row::<IpIpsecSeenPolicyStateBuilder, _>(&[
            (".id", "*1000002"),
            ("peer", "netbox-tunnel-35"),
            ("ph2-state", ph2),
        ])]),
        ..Default::default()
    };
    let seen = |ph2| {
        inventory(&tables(ph2))
            .tunnels
            .iter()
            .map(|tunnel| {
                (
                    tunnel.kind,
                    tunnel.name.to_string(),
                    tunnel.state,
                    tunnel.ipsec,
                )
            })
            .collect::<Vec<_>>()
    };
    let gre = |state| {
        vec![(
            TunnelKind::Gre6,
            "gre-router-schmidrueti".to_string(),
            state,
            true,
        )]
    };
    assert_eq!(seen("established"), gre(TunnelState::Up));
    assert_eq!(seen("no-phase2"), gre(TunnelState::Down));
}
