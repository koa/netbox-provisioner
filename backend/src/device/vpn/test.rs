//! Scope: Tests of `device::vpn`'s inventory from tables built by hand; nothing else.
use super::*;
use mikrotik_model::{
    model::{
        InterfaceGre6StateBuilder, InterfaceOvpnClientStateBuilder,
        InterfaceWireguardPeersStateBuilder, InterfaceWireguardStateBuilder,
        IpIpsecPeerStateBuilder, IpIpsecPolicyStateBuilder, RoutingBgpSessionStateBuilder,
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
        wireguard: Box::new([row::<InterfaceWireguardStateBuilder, _>(&[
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
            row::<InterfaceWireguardPeersStateBuilder, _>(&[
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
            row::<InterfaceWireguardPeersStateBuilder, _>(&[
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
        gre6: Box::new([row::<InterfaceGre6StateBuilder, _>(&[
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
            row::<IpIpsecPeerStateBuilder, _>(&[
                (".id", "*1"),
                ("name", "gre6-hub"),
                ("address", "2001:db8::1/128"),
                ("dynamic", "true"),
            ]),
            row::<IpIpsecPeerStateBuilder, _>(&[
                (".id", "*2"),
                ("name", "office"),
                ("address", "198.51.100.7/32"),
                ("dynamic", "false"),
                ("disabled", "false"),
            ]),
        ]),
        ipsec_policies: Box::new([
            row::<IpIpsecPolicyStateBuilder, _>(&[
                (".id", "*1000000"),
                ("peer", "gre6-hub"),
                ("ph2-state", "established"),
            ]),
            row::<IpIpsecPolicyStateBuilder, _>(&[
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
