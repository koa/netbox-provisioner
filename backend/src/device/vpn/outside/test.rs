use super::outside_peer;
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpPrefixData, SiteData, TopologyHolder, TunnelData,
    TunnelEnd, TunnelId, builder::TopologyBuilder,
};

/// A router at a site with its ASN and a WireGuard tunnel to a partner outside NetBox: this end
/// a hub with a fixed IPv4 and a DDNS name, IPv4 and IPv6 in the tunnel, carrying the group
/// `partner`, which holds a prefix of the site.
fn partner(groups: &[&str], role: &str) -> (TopologyHolder, DeviceId, TunnelId) {
    let mut builder = TopologyBuilder::default();
    let site = builder.sites.next_id();
    let device = builder.devices.next_id();
    builder.devices.insert(
        device,
        Device {
            name: "hub".into(),
            site: Some(site),
            has_routeros: true,
            ..Default::default()
        },
    );
    builder.sites.insert(
        site,
        SiteData {
            name: "hub".into(),
            devices: Box::new([device]),
            auto_rollout: false,
            asn: Some(65001),
            regions: Box::new([]),
            groups: Box::new([]),
            position: None,
        },
    );
    let prefix = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        prefix,
        IpPrefixData {
            prefix: "10.1.0.0/16".parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool: None,
            scope: Some(crate::topology::Scope::Site(site)),
            dhcp_lease_time: None,
            firewall: Default::default(),
            bgp_groups: Box::new(["partner".into()]),
        },
    );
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
    let inner = [address("10.255.1.0/31"), address("fd00:255:1::/127")];
    let outside = address("192.0.2.1/32");
    let interface = builder.interfaces.next_id();
    builder.interfaces.insert(
        interface,
        Interface {
            name: "wg-partner".into(),
            device,
            ips: Box::new(inner),
            ..Default::default()
        },
    );
    let tunnel = builder.tunnels.next_id();
    builder.tunnels.insert(
        tunnel,
        TunnelData {
            name: "partner".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            tunnel_id: Some(13301),
            ends: Box::new([TunnelEnd {
                interface: Some(interface),
                role: role.into(),
                outside_ip: Some(outside),
                endpoint: Some("hub.example.net".into()),
                bgp_remote_asn: Some(65100),
            }]),
            bgp_groups: groups.iter().map(|group| (*group).into()).collect(),
            ..Default::default()
        },
    );
    (builder.into(), device, tunnel)
}

/// The partner gets its addresses in the tunnel, the port, this end's key, its fixed IPv4 to
/// reach it, what it sends (its addresses and the site's prefix of the group) and a keepalive,
/// since a hub doesn't connect out; beside it both ASNs and this end's addresses as
/// neighbors.
#[tokio::test]
async fn the_partner_gets_this_end_as_its_peer() {
    let (topology, device, tunnel) = partner(&["partner"], "hub");
    let device = topology.devices_by_id(device).await.unwrap();
    let data = device.topology().tunnels()[&tunnel].clone();
    let peer = outside_peer(&device, tunnel, &data, &data.ends[0], Some("secret")).unwrap();
    let key = crate::device::ros::wireguard::encoded(&crate::device::ros::wireguard::public_key(
        &crate::device::ros::wireguard::private_key(
            "secret",
            tunnel,
            data.ends[0].interface.unwrap(),
        ),
    ));
    assert_eq!(
        peer.config.as_deref(),
        Some(
            format!(
                "[Interface]\n\
                 Address = 10.255.1.1/31, fd00:255:1::1/127\n\
                 ListenPort = 13301\n\
                 \n\
                 [Peer]\n\
                 PublicKey = {key}\n\
                 Endpoint = 192.0.2.1:13301\n\
                 AllowedIPs = 10.255.1.0/32, fd00:255:1::/128, 10.1.0.0/16\n\
                 PersistentKeepalive = 25"
            )
            .as_str()
        )
    );
    assert_eq!(
        (peer.local_as, peer.remote_as),
        (Some(65001_u64.into()), Some(65100_u64.into()))
    );
    let neighbors = peer
        .neighbors
        .iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>();
    assert_eq!(neighbors, ["10.255.1.0", "fd00:255:1::"]);
}

/// Without BGP groups no ASNs and only this end's addresses allowed; a spoke connects out
/// itself, so no keepalive; without the secret no config, the key being unknown.
#[tokio::test]
async fn without_bgp_or_secret() {
    let (topology, device, tunnel) = partner(&[], "spoke");
    let device = topology.devices_by_id(device).await.unwrap();
    let data = device.topology().tunnels()[&tunnel].clone();
    let peer = outside_peer(&device, tunnel, &data, &data.ends[0], Some("secret")).unwrap();
    let config = peer.config.unwrap();
    assert!(
        config.ends_with("AllowedIPs = 10.255.1.0/32, fd00:255:1::/128"),
        "{config}"
    );
    assert!(!config.contains("PersistentKeepalive"), "{config}");
    assert_eq!((peer.local_as, peer.remote_as), (None, None));
    let none = outside_peer(&device, tunnel, &data, &data.ends[0], None).unwrap();
    assert_eq!(none.config, None);
}

/// A planned tunnel isn't generated yet, nor its BGP: nothing to show.
#[tokio::test]
async fn not_for_a_planned_tunnel() {
    let (topology, device, tunnel) = partner(&["partner"], "hub");
    let device = topology.devices_by_id(device).await.unwrap();
    let mut data = device.topology().tunnels()[&tunnel].clone();
    data.status = "planned".into();
    assert_eq!(
        outside_peer(&device, tunnel, &data, &data.ends[0], Some("secret")),
        None
    );
}
