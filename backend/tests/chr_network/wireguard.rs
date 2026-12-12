//! Scope: CHR test of the WireGuard tunnels the apply sets up from NetBox
//! (`device::ros::wireguard`); not the VPN inventory nor BGP.
//!
//! Two routers on a cable, a WireGuard tunnel between them in NetBox: the hub reached at its
//! address on the cable (`outside_ip`), the spoke connecting with a keepalive. The hub's cable
//! is its uplink (`internet`), so the spoke's handshakes come in through the perimeter
//! firewall, which lets the tunnel's port in (E51); the hub knows no endpoint of the spoke and
//! can't start the tunnel itself. Each applies its
//! own config, with keys from the same secret: the tunnel comes up (a handshake, the other
//! end's tunnel address answers), and a second diff is empty, so RouterOS reports every field
//! as the target has it.

use crate::chr_network::default_route::apply_generated;
use crate::chr_network::node::answers_ping;
use crate::chr_network::scenario::boot_scenario;
use backend::device::ros::cfg::DeviceCfg;
use backend::device::ros::l2::KeepNameGenerator;
use backend::topology::access::device::DeviceAccess;
use backend::topology::builder::TopologyBuilder;
use backend::topology::{
    Cable, CablePort, Device, Interface, IpAddressData, PhysicalPortId, TopologyHolder, TunnelData,
    TunnelEnd,
};
use mikrotik_model::hwconfig::DeviceType;
use mikrotik_model::model::InterfaceWireguardSeenPeersState;
use mikrotik_model::resource::collect_resource;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const SECRET: &str = "wireguard-test-secret";

/// The diff of `device` as the apply would write it, without the updates that change nothing.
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
        .filter(|mutation| mutation.resource.starts_with(b"interface/wireguard"))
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

#[tokio::test]
#[ignore]
async fn a_wireguard_tunnel_from_netbox_comes_up() {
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
    let mut ends = Vec::new();
    let mut devices = Vec::new();
    for (name, cable_ip, tunnel_ip) in [
        ("hub", "192.168.71.0/31", "10.255.99.0/31"),
        ("spoke", "192.168.71.1/31", "10.255.99.1/31"),
    ] {
        let device = builder.devices.next_id();
        builder.devices.insert(
            device,
            Device {
                name: name.into(),
                has_routeros: true,
                ..Default::default()
            },
        );
        let on_cable = address(&mut builder, cable_ip);
        let port = builder.interfaces.next_id();
        builder.interfaces.insert(
            port,
            Interface {
                name: "ether2".into(),
                device,
                external: Some(PhysicalPortId::Ethernet(2)),
                ips: Box::new([on_cable]),
                internet: name == "hub",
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
            ..Default::default()
        },
    );
    let boards = devices
        .iter()
        .map(|device| (*device, DeviceType::RB750Gr3))
        .collect::<HashMap<_, _>>();
    let work_dir = Path::new("/tmp").join("chr-network-wireguard");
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !answers_ping(&hub, "10.255.99.1".parse().unwrap(), 2).await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the spoke's end of the tunnel doesn't answer"
        );
    }
    for node in [&hub, &spoke] {
        let peers = collect_resource::<InterfaceWireguardSeenPeersState>(node)
            .await
            .expect("peers");
        assert!(
            peers.iter().all(|peer| peer.last_handshake.is_some()),
            "{peers:?}"
        );
    }
    for (device, node) in devices.iter().zip([&hub, &spoke]) {
        let access = holder.devices_by_id(*device).await.unwrap();
        let left = diff(node, &access).await;
        assert!(left.is_empty(), "{}: {left:#?}", access.name());
    }
}
