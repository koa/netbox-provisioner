use super::{GreEnd, ends_at, esp_proposal, ike_profile, preshared_key};
use crate::device::ros::{IpsecDataCurrent, IpsecDataTarget, SetupError};
use crate::topology::{
    Device, EspProposalData, IkeProposalData, Interface, IpAddressData, IpsecProfileData,
    TunnelData, TunnelEnd, TunnelId, builder::TopologyBuilder,
};
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        InterfaceGre6ByName, InterfaceGre6Cfg, IpIpsecPeerByName, IpIpsecPeerCfg,
        IpIpsecPeerExchangeMode, IpIpsecProfileByName, IpIpsecProfileCfg, IpsecDhGroup,
        IpsecEncAlgorithm, IpsecHashAlgorithm, IpsecProfileEncAlgorithm,
    },
    value::{Auto, HasNone},
};
use std::{collections::BTreeSet, time::Duration};

/// Both ends compute the same key from the secret and the tunnel; another secret or tunnel
/// gives another.
#[test]
fn the_preshared_key_follows_from_the_secret() {
    let key = preshared_key("secret", TunnelId(1));
    assert_eq!(key, preshared_key("secret", TunnelId(1)));
    assert_ne!(key, preshared_key("other", TunnelId(1)));
    assert_ne!(key, preshared_key("secret", TunnelId(2)));
    assert_eq!(key.0.len(), 44);
}

/// The concept's profile: IKEv2 with AES-256-CBC, SHA-256 and ECP256, ESP with AES-256-GCM
/// and PFS group 19.
fn hub_profile() -> IpsecProfileData {
    IpsecProfileData {
        name: "hub-gre".into(),
        mode: "esp".into(),
        ike_version: 2,
        ike_mode: None,
        ike: Box::new([IkeProposalData {
            authentication_method: "preshared-keys".into(),
            encryption: "aes-256-cbc".into(),
            authentication: Some("hmac-sha256".into()),
            group: 19,
            lifetime: Some(28800),
        }]),
        pfs_group: Some(19),
        esp: Box::new([EspProposalData {
            encryption: Some("aes-256-gcm".into()),
            authentication: None,
            lifetime: Some(3600),
        }]),
    }
}

#[test]
fn the_profile_becomes_routeros_ike_and_esp() {
    let interface = AsciiString::from("gre-hub");
    let ike = ike_profile(&interface, "netbox-tunnel-1".into(), &hub_profile()).unwrap();
    assert_eq!(
        ike.enc_algorithm,
        BTreeSet::from([IpsecProfileEncAlgorithm::Aes256])
    );
    assert_eq!(ike.hash_algorithm, IpsecHashAlgorithm::Sha256);
    assert_eq!(ike.dh_group, BTreeSet::from([IpsecDhGroup::Ecp256]));
    assert_eq!(ike.lifetime, Duration::from_secs(8 * 3600));
    let esp = esp_proposal(
        &interface,
        "netbox-tunnel-1".into(),
        "c".into(),
        &hub_profile(),
    )
    .unwrap();
    assert_eq!(
        esp.enc_algorithms,
        BTreeSet::from([IpsecEncAlgorithm::Aes256Gcm])
    );
    // RouterOS refuses an authentication beside GCM
    assert_eq!(esp.auth_algorithms, Some(BTreeSet::new()));
    assert_eq!(esp.pfs_group, HasNone::Value(IpsecDhGroup::Ecp256));
    assert_eq!(esp.lifetime, Duration::from_secs(3600));
    let mut without_pfs = hub_profile();
    without_pfs.pfs_group = None;
    without_pfs.esp[0].lifetime = None;
    let esp = esp_proposal(&interface, "n".into(), "c".into(), &without_pfs).unwrap();
    assert_eq!(esp.pfs_group, HasNone::NoneValue);
    assert_eq!(esp.lifetime, Duration::from_secs(30 * 60));
}

/// What RouterOS can't take fails with the value NetBox has.
#[test]
fn what_routeros_cant_take_fails() {
    let interface = AsciiString::from("gre-hub");
    let value = |error: SetupError| match error {
        SetupError::IpsecUnsupported { value, .. } => value.to_string(),
        other => panic!("{other}"),
    };
    let mut gcm_ike = hub_profile();
    gcm_ike.ike[0].encryption = "aes-256-gcm".into();
    assert_eq!(
        value(ike_profile(&interface, "n".into(), &gcm_ike).unwrap_err()),
        "IKE aes-256-gcm"
    );
    let mut certificates = hub_profile();
    certificates.ike[0].authentication_method = "certificates".into();
    assert_eq!(
        value(ike_profile(&interface, "n".into(), &certificates).unwrap_err()),
        "certificates"
    );
    let mut unknown_group = hub_profile();
    unknown_group.ike[0].group = 22;
    assert_eq!(
        value(ike_profile(&interface, "n".into(), &unknown_group).unwrap_err()),
        "IKE DH-Gruppe 22"
    );
    let mut gcm_with_auth = hub_profile();
    gcm_with_auth.esp[0].authentication = Some("hmac-sha256".into());
    assert_eq!(
        value(esp_proposal(&interface, "n".into(), "c".into(), &gcm_with_auth).unwrap_err()),
        "ESP mit GCM und Authentisierung"
    );
    let mut sha384 = hub_profile();
    sha384.esp[0].encryption = Some("aes-256-cbc".into());
    sha384.esp[0].authentication = Some("hmac-sha384".into());
    assert_eq!(
        value(esp_proposal(&interface, "n".into(), "c".into(), &sha384).unwrap_err()),
        "ESP hmac-sha384"
    );
    let mut ah = hub_profile();
    ah.mode = "ah".into();
    assert_eq!(
        value(esp_proposal(&interface, "n".into(), "c".into(), &ah).unwrap_err()),
        "ah"
    );
}

/// Two hubs with a GRE tunnel with IPsec between their IPv6 loopbacks, the hub's end with an
/// inner address; `outside` false leaves the second hub without an `outside_ip`.
fn two_hubs(
    outside: bool,
) -> (
    crate::topology::TopologyHolder,
    crate::topology::DeviceId,
    crate::topology::DeviceId,
) {
    two_hubs_with(outside, "active", 2)
}

/// [`two_hubs`] with the tunnel's `status`, and with one termination (`terminations` 1) the
/// second hub outside NetBox as far as the tunnel goes.
fn two_hubs_with(
    outside: bool,
    status: &str,
    terminations: usize,
) -> (
    crate::topology::TopologyHolder,
    crate::topology::DeviceId,
    crate::topology::DeviceId,
) {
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
    let a = device(&mut builder, "hub-a");
    let b = device(&mut builder, "hub-b");
    let mut address = |ip: &str| {
        let id = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            id,
            IpAddressData {
                ip: ip.parse().unwrap(),
                interface: None,
                prefix: None,
            },
        );
        id
    };
    let inner = address("10.255.97.0/31");
    let outside_a = address("2001:db8:a::1/128");
    let outside_b = address("2001:db8:b::1/128");
    let mut interface = |device, name: &str, ips: &[crate::topology::IpAddressId]| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ips: ips.into(),
                mtu: (name == "gre-b").then_some(1380),
                ..Default::default()
            },
        );
        id
    };
    let at_a = interface(a, "gre-b", &[inner]);
    let at_b = interface(b, "gre-a", &[]);
    let id = builder.tunnels.next_id();
    builder.tunnels.insert(
        id,
        TunnelData {
            name: "hub-a – hub-b".into(),
            status: status.into(),
            encapsulation: "gre".into(),
            ends: [
                TunnelEnd {
                    interface: Some(at_a),
                    role: "peer".into(),
                    outside_ip: Some(outside_a),
                    ..Default::default()
                },
                TunnelEnd {
                    interface: Some(at_b),
                    role: "peer".into(),
                    outside_ip: outside.then_some(outside_b),
                    ..Default::default()
                },
            ]
            .into_iter()
            .take(terminations)
            .collect(),
            ipsec: Some(hub_profile()),
            ..Default::default()
        },
    );
    (builder.into(), a, b)
}

/// A GRE tunnel's interface is one of its own with its addresses, never a bridge.
#[tokio::test]
async fn a_gre_tunnel_is_an_interface_of_its_own() {
    use crate::device::ros::l2::{EndpointNameGenerator, L2Setup};
    let (topology, a, _) = two_hubs(true);
    let device = topology.devices_by_id(a).await.unwrap();
    let l2 = L2Setup::new(&device, EndpointNameGenerator).unwrap();
    assert!(l2.simple_bridges.is_empty() && l2.tagged_bridges.is_empty());
    assert_eq!(l2.tunnels.len(), 1);
    assert_eq!(l2.tunnels[0].name, AsciiString::from("gre-b"));
    assert_eq!(l2.tunnels[0].addresses.len(), 1);
}

fn current(gre: &[(&str, Option<&str>)], profiles: &[&str], peers: &[&str]) -> IpsecDataCurrent {
    IpsecDataCurrent {
        gre: gre
            .iter()
            .map(|(name, comment)| {
                InterfaceGre6ByName(InterfaceGre6Cfg {
                    name: (*name).into(),
                    clamp_tcp_mss: true,
                    comment: comment.map(AsciiString::from),
                    disabled: false,
                    dont_fragment: Some("no".into()),
                    dscp: None,
                    ipsec_secret: None,
                    keepalive: Some("10s,10".into()),
                    local_address: Some("2001:db8:a::1".parse().unwrap()),
                    mtu: Auto::Auto,
                    remote_address: "2001:db8:c::1".parse().unwrap(),
                })
            })
            .collect(),
        profile: profiles
            .iter()
            .map(|name| {
                IpIpsecProfileByName(IpIpsecProfileCfg {
                    name: (*name).into(),
                    dh_group: BTreeSet::from([IpsecDhGroup::Modp2048]),
                    dpd_interval: Some("8s".into()),
                    dpd_maximum_failures: Some(4),
                    enc_algorithm: BTreeSet::from([IpsecProfileEncAlgorithm::Aes128]),
                    hash_algorithm: IpsecHashAlgorithm::Sha1,
                    lifebytes: None,
                    lifetime: Duration::from_secs(86400),
                    nat_traversal: true,
                    ppk: Some("no".into()),
                    prf_algorithm: None,
                    proposal_check: Some("obey".into()),
                })
            })
            .collect(),
        proposal: Box::new([]),
        peer: peers
            .iter()
            .map(|name| {
                IpIpsecPeerByName(IpIpsecPeerCfg {
                    name: (*name).into(),
                    address: Some("2001:db8:c::1/128".parse().unwrap()),
                    comment: None,
                    disabled: false,
                    exchange_mode: IpIpsecPeerExchangeMode::Main,
                    local_address: None,
                    passive: false,
                    port: None,
                    ppk_secret: None,
                    profile: "default".into(),
                    send_initial_contact: true,
                })
            })
            .collect(),
        identity: Box::new([]),
        policy: Box::new([]),
    }
}

/// Each end gets its GRE6 interface between the two `outside_ip` and the IPsec for it, the
/// same pre-shared key at both; a hand-made interface, the default profile and a hand-made
/// peer stay, the interface and profile the provisioner wrote for a tunnel gone go.
#[tokio::test]
async fn each_end_gets_gre_and_ipsec() {
    let (topology, a, b) = two_hubs(true);
    let a = topology.devices_by_id(a).await.unwrap();
    let b = topology.devices_by_id(b).await.unwrap();
    let current = current(
        &[
            ("gre-hand", None),
            ("gre-old", Some("netbox-provisioner: tunnel 9")),
        ],
        &["default", "netbox-tunnel-9"],
        &["by-hand"],
    );
    let ends = ends_at(&a);
    assert_eq!(ends.len(), 1);
    let mut target = IpsecDataTarget::new(b"");
    target
        .generate_from(&current, &ends, Some("secret"))
        .unwrap();
    let names = |keys: Vec<&AsciiString>| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    assert_eq!(names(target.gre.keys().collect()), ["gre-b", "gre-hand"]);
    assert_eq!(
        names(target.profile.keys().collect()),
        ["default", "netbox-tunnel-0"]
    );
    assert_eq!(
        names(target.peer.keys().collect()),
        ["by-hand", "netbox-tunnel-0"]
    );
    let gre = &target.gre[&AsciiString::from("gre-b")].0;
    assert_eq!(gre.local_address, Some("2001:db8:a::1".parse().unwrap()));
    assert_eq!(
        gre.remote_address,
        "2001:db8:b::1".parse::<std::net::IpAddr>().unwrap()
    );
    assert_eq!(gre.mtu, Auto::Value(1380));
    let peer = &target.peer[&AsciiString::from("netbox-tunnel-0")].0;
    assert_eq!(peer.address, Some("2001:db8:b::1/128".parse().unwrap()));
    assert_eq!(peer.exchange_mode, IpIpsecPeerExchangeMode::Ike2);
    assert_eq!(peer.profile, AsciiString::from("netbox-tunnel-0"));
    let policy = target.policy.values().next().unwrap();
    assert_eq!(
        policy.src_address,
        Some("2001:db8:a::1/128".parse().unwrap())
    );
    assert_eq!(
        policy.dst_address,
        Some("2001:db8:b::1/128".parse().unwrap())
    );
    assert_eq!(policy.protocol, Some("gre".into()));
    assert_eq!(policy.tunnel, Some(false));
    let secret_at =
        |target: &IpsecDataTarget| target.identity.values().next().unwrap().secret.clone();
    let mut other = IpsecDataTarget::new(b"");
    let empty = IpsecDataCurrent {
        gre: Box::new([]),
        profile: Box::new([]),
        proposal: Box::new([]),
        peer: Box::new([]),
        identity: Box::new([]),
        policy: Box::new([]),
    };
    let at_b = ends_at(&b);
    other.generate_from(&empty, &at_b, Some("secret")).unwrap();
    assert_eq!(secret_at(&target), secret_at(&other));
    // the other end mirrors the addresses, RouterOS' MTU without one in NetBox
    let gre = &other.gre[&AsciiString::from("gre-a")].0;
    assert_eq!(
        gre.remote_address,
        "2001:db8:a::1".parse::<std::net::IpAddr>().unwrap()
    );
    assert_eq!(gre.mtu, Auto::Auto);
}

/// GRE needs both addresses; IPsec needs the secret.
#[tokio::test]
async fn gre_needs_both_outside_ips_and_ipsec_the_secret() {
    let (topology, a, _) = two_hubs(false);
    let a = topology.devices_by_id(a).await.unwrap();
    let ends: Vec<GreEnd> = ends_at(&a);
    let empty = current(&[], &[], &[]);
    let mut target = IpsecDataTarget::new(b"");
    assert!(matches!(
        target.generate_from(&empty, &ends, Some("secret")),
        Err(SetupError::GreWithoutOutsideIp { .. })
    ));
    let (topology, a, _) = two_hubs(true);
    let a = topology.devices_by_id(a).await.unwrap();
    let mut target = IpsecDataTarget::new(b"");
    assert!(matches!(
        target.generate_from(&empty, &ends_at(&a), None),
        Err(SetupError::NoIpsecSecret { .. })
    ));
}

/// With the other end outside NetBox (one termination), the device's GRE6 interface of the
/// name stays as set up by hand, with its addresses and its IPsec; NetBox gives the MTU and
/// `disabled`. Without such an interface, the generation fails naming it.
#[tokio::test]
async fn an_end_outside_netbox_keeps_the_gre_set_up_by_hand() {
    let (topology, a, _) = two_hubs_with(true, "disabled", 1);
    let a = topology.devices_by_id(a).await.unwrap();
    let ends = ends_at(&a);
    assert_eq!(ends.len(), 1);
    assert!(ends[0].outside_netbox && ends[0].remote.is_none());
    let by_hand = current(&[("gre-b", None)], &["by-hand"], &["by-hand"]);
    let mut target = IpsecDataTarget::new(b"");
    target.generate_from(&by_hand, &ends, None).unwrap();
    let gre = &target.gre[&AsciiString::from("gre-b")].0;
    assert_eq!(
        gre.remote_address,
        "2001:db8:c::1".parse::<std::net::IpAddr>().unwrap()
    );
    assert_eq!(gre.comment, None);
    assert_eq!(gre.mtu, Auto::Value(1380));
    assert!(gre.disabled);
    assert_eq!(target.profile.len(), 1);
    assert_eq!(target.peer.len(), 1);
    assert!(target.identity.is_empty() && target.policy.is_empty());
    let mut target = IpsecDataTarget::new(b"");
    assert!(matches!(
        target.generate_from(&current(&[("gre-x", None)], &[], &[]), &ends, None),
        Err(SetupError::GreOutsideWithoutInterface { .. })
    ));
}

/// The whole base config generates with the tunnel's interface having an MTU in NetBox: the
/// tunnel sets it, no port does. A planned tunnel's interface waits: neither its address nor
/// an interface of it yet.
#[tokio::test]
async fn the_base_config_leaves_the_tunnel_to_the_tunnel() {
    use crate::device::ros::{BaseDeviceDataTarget, l2::KeepNameGenerator};
    let addresses = |target: &BaseDeviceDataTarget| {
        target
            .ipv_4_address
            .keys()
            .map(|address| address.to_string())
            .collect::<Vec<_>>()
    };
    let (topology, a, _) = two_hubs(true);
    let device = topology.devices_by_id(a).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    target
        .generate_from(&device, KeepNameGenerator)
        .expect("generates with the tunnel's MTU");
    assert!(addresses(&target).contains(&"10.255.97.0/31".to_string()));
    let (topology, a, _) = two_hubs_with(true, "planned", 2);
    let device = topology.devices_by_id(a).await.unwrap();
    let mut target = BaseDeviceDataTarget::new(b"CRS326-24G-2S+").unwrap();
    target
        .generate_from(&device, KeepNameGenerator)
        .expect("generates with the planned tunnel's MTU");
    assert!(!addresses(&target).contains(&"10.255.97.0/31".to_string()));
}
