//! Scope: CHR test of BGP over a tunnel from NetBox (`device::ros::bgp`); not the tunnel
//! itself (`wireguard.rs`).
//!
//! A hub and a spoke on a cable, each at a site with its ASN, a WireGuard tunnel between them
//! carrying the BGP group `intern`. Each loopback lies in a prefix of the group, the spoke has
//! a network beside it that is no group's. After each applied its own config the session is
//! up, each learns the other's loopback, the network outside the group doesn't cross, and a
//! second diff is empty.

use crate::chr_network::default_route::apply_generated;
use crate::chr_network::node::answers_ping;
use crate::chr_network::scenario::boot_scenario;
use backend::device::ros::cfg::DeviceCfg;
use backend::device::ros::l2::KeepNameGenerator;
use backend::topology::access::device::DeviceAccess;
use backend::topology::builder::TopologyBuilder;
use backend::topology::{
    Cable, CablePort, Device, Interface, IpAddressData, IpPrefixData, PhysicalPortId, SiteData,
    TopologyHolder, TunnelData, TunnelEnd,
};
use ipnet::IpNet;
use mikrotik_model::hwconfig::DeviceType;
use mikrotik_model::model::IpRoute;
use mikrotik_model::resource::collect_resource;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const SECRET: &str = "bgp-test-secret";

/// The diff of `device` as the apply would write it, without the updates that change nothing,
/// of BGP, its filters and WireGuard.
async fn diff(node: &backend::device::access::Session, device: &DeviceAccess) -> Vec<String> {
    let mut cfg = DeviceCfg::fetch_with_board_model(node, b"RB750Gr3", device)
        .await
        .expect("fetch");
    cfg.set_wireguard_secret(SECRET);
    cfg.generate_from(device, KeepNameGenerator)
        .expect("generate");
    cfg.setup_services(None);
    cfg.generate_mutations()
        .expect("mutations")
        .iter()
        .filter(|mutation| {
            mutation.resource.starts_with(b"routing/bgp")
                || mutation.resource.starts_with(b"routing/filter")
                || mutation.resource.starts_with(b"interface/wireguard")
        })
        .filter(|mutation| {
            !mutation.fields.is_empty()
                || !matches!(
                    mutation.operation,
                    mikrotik_model::resource::ResourceMutationOperation::UpdateByKey(_)
                )
        })
        .map(|mutation| format!("{mutation:?}"))
        .collect()
}

/// The routes `node` learned over BGP, by destination.
async fn bgp_routes(node: &backend::device::access::Session) -> Vec<String> {
    let mut routes = collect_resource::<IpRoute>(node)
        .await
        .expect("routes")
        .iter()
        .filter(|route| route.status.bgp == Some(true))
        .map(|route| route.cfg.dst_address.to_string())
        .collect::<Vec<_>>();
    routes.sort();
    routes
}

#[tokio::test]
#[ignore]
async fn bgp_from_netbox_carries_the_groups_prefixes() {
    if crate::chr_network::qemu::nix_unavailable() {
        eprintln!("skipping: `nix` is not available in this environment");
        return;
    }
    let golden = crate::chr_network::golden_image::ensure_golden_image(
        &crate::cache_dir(),
        crate::TEST_PASSWORD,
    )
    .await
    .expect("golden image build failed");
    let mut builder = TopologyBuilder::default();
    let address = |builder: &mut TopologyBuilder, ip: &str| {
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
    let prefix = |builder: &mut TopologyBuilder, net: &str, site, groups: &[&str]| {
        let id = builder.ip_prefixes.next_id();
        builder.ip_prefixes.insert(
            id,
            IpPrefixData {
                prefix: net.parse::<IpNet>().unwrap(),
                addresses: Box::new([]),
                children: Box::new([]),
                parent: None,
                ranges: Box::new([]),
                pool: None,
                site: Some(site),
                dhcp_lease_time: None,
                firewall: Default::default(),
                bgp_groups: groups.iter().map(|group| (*group).into()).collect(),
            },
        );
    };
    let mut ends = Vec::new();
    let mut devices = Vec::new();
    for (name, asn, hub, loopback, cable_ip, tunnel_ip, site_net) in [
        (
            "hub",
            65001,
            Some(10),
            "10.1.0.1/32",
            "192.168.72.0/31",
            "10.255.98.0/31",
            "10.1.0.0/16",
        ),
        (
            "spoke",
            65003,
            None,
            "10.3.0.1/32",
            "192.168.72.1/31",
            "10.255.98.1/31",
            "10.3.0.0/16",
        ),
    ] {
        let site = builder.sites.next_id();
        let device = builder.devices.next_id();
        let loopback = address(&mut builder, loopback);
        builder.devices.insert(
            device,
            Device {
                name: name.into(),
                site: Some(site),
                primary_ip_v4: Some(loopback),
                loopback_ip: Some(loopback),
                has_routeros: true,
                vpn_hub: hub,
                ..Default::default()
            },
        );
        builder.sites.insert(
            site,
            SiteData {
                name: name.into(),
                devices: Box::new([device]),
                auto_rollout: false,
                asn: Some(asn),
            },
        );
        prefix(&mut builder, site_net, site, &["intern"]);
        if name == "spoke" {
            // a network of the site in no group: it stays at home
            prefix(&mut builder, "10.9.0.0/16", site, &[]);
            let spare = address(&mut builder, "10.9.0.1/32");
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: "spare".into(),
                    device,
                    ips: Box::new([spare]),
                    ..Default::default()
                },
            );
        }
        let on_cable = address(&mut builder, cable_ip);
        let port = builder.interfaces.next_id();
        builder.interfaces.insert(
            port,
            Interface {
                name: "ether2".into(),
                device,
                external: Some(PhysicalPortId::Ethernet(2)),
                ips: Box::new([on_cable]),
                ..Default::default()
            },
        );
        let in_tunnel = address(&mut builder, tunnel_ip);
        let tunnel = builder.interfaces.next_id();
        builder.interfaces.insert(
            tunnel,
            Interface {
                name: format!("wg-{}", if name == "hub" { "spoke" } else { "hub" }).into(),
                device,
                ips: Box::new([in_tunnel]),
                ..Default::default()
            },
        );
        ends.push((tunnel, port, on_cable, name));
        devices.push(device);
    }
    let cable = builder.cables.next_id();
    builder.cables.insert(
        cable,
        Cable {
            port_a: Box::new([CablePort::Interface(ends[0].1)]),
            port_b: Box::new([CablePort::Interface(ends[1].1)]),
            kind: None,
        },
    );
    let tunnel = builder.tunnels.next_id();
    builder.tunnels.insert(
        tunnel,
        TunnelData {
            name: "hub – spoke".into(),
            status: "active".into(),
            encapsulation: "wireguard".into(),
            tunnel_id: Some(13300),
            ends: ends
                .iter()
                .map(|(interface, _, on_cable, role)| TunnelEnd {
                    interface: Some(*interface),
                    role: (*role).into(),
                    outside_ip: (*role == "hub").then_some(*on_cable),
                    endpoint: None,
                    bgp_remote_asn: None,
                })
                .collect(),
            bgp_groups: Box::new(["intern".into()]),
            ..Default::default()
        },
    );
    let boards = devices
        .iter()
        .map(|device| (*device, DeviceType::RB750Gr3))
        .collect::<HashMap<_, _>>();
    let work_dir = Path::new("/tmp").join("chr-network-bgp");
    let nodes = boot_scenario(&golden, &builder, &boards, &work_dir, crate::TEST_PASSWORD)
        .await
        .expect("scenario boot failed");
    let holder: TopologyHolder = builder.into();

    for device in &devices {
        let node = &nodes[device];
        let access = holder.devices_by_id(*device).await.unwrap();
        let client = node.connect_api(crate::TEST_PASSWORD).await.expect("api");
        let mut cfg = DeviceCfg::fetch_with_board_model(&client, b"RB750Gr3", &access)
            .await
            .expect("fetch");
        cfg.set_wireguard_secret(SECRET);
        cfg.generate_from(&access, KeepNameGenerator)
            .expect("generate");
        apply_generated(node, &client, cfg).await;
    }

    let hub = nodes[&devices[0]]
        .connect_api(crate::TEST_PASSWORD)
        .await
        .expect("api");
    let spoke = nodes[&devices[1]]
        .connect_api(crate::TEST_PASSWORD)
        .await
        .expect("api");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        let (at_hub, at_spoke) = (bgp_routes(&hub).await, bgp_routes(&spoke).await);
        if at_hub == ["10.3.0.1/32"] && at_spoke == ["10.1.0.1/32"] {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "routes learned: hub {at_hub:?}, spoke {at_spoke:?}"
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    assert!(answers_ping(&hub, "10.3.0.1".parse().unwrap(), 2).await);
    for (device, node) in devices.iter().zip([&hub, &spoke]) {
        let access = holder.devices_by_id(*device).await.unwrap();
        let left = diff(node, &access).await;
        assert!(left.is_empty(), "{}: {left:#?}", access.name());
    }
}
