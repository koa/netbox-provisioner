//! Scope: CHR test of BGP over a tunnel from NetBox (`device::ros::bgp`), over WireGuard and over
//! GRE with IPsec (`device::ros::ipsec`); not WireGuard itself (`wireguard.rs`).
//!
//! A hub and a spoke on a cable with IPv4 and IPv6, each at a site with its ASN, a WireGuard
//! tunnel between them carrying the BGP group `intern`. Both ends have their IPv6 on the cable
//! as `outside_ip`: the tunnel runs over IPv6 and carries IPv4 and IPv6 inside, a BGP session
//! for each. Each loopback and an IPv6 address beside it lie in prefixes of the group, the
//! spoke has a network of each family that is no group's. After each applied its own config
//! both sessions are up, each learns the other's addresses of both families, the networks
//! outside the group don't cross, and a second diff is empty.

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
use mikrotik_model::model::{IpRoute, Ipv6Route};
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
                || mutation.resource.starts_with(b"interface/gre6")
                || mutation.resource.starts_with(b"ip/ipsec")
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

/// The routes `node` learned over BGP, IPv4 and IPv6, by destination.
async fn bgp_routes(node: &backend::device::access::Session) -> Vec<String> {
    let mut routes = collect_resource::<IpRoute>(node)
        .await
        .expect("routes")
        .iter()
        .filter(|route| route.status.bgp == Some(true))
        .map(|route| route.cfg.dst_address.to_string())
        .collect::<Vec<_>>();
    routes.extend(
        collect_resource::<Ipv6Route>(node)
            .await
            .expect("routes")
            .iter()
            .filter(|route| route.status.bgp == Some(true))
            .map(|route| route.cfg.dst_address.to_string()),
    );
    routes.sort();
    routes
}

#[tokio::test]
#[ignore]
async fn bgp_from_netbox_carries_the_groups_prefixes() {
    carries_the_groups_prefixes(Tunnel::Wireguard).await;
}

/// The same over GRE with IPsec between the two IPv6 addresses on the cable (`device::ros::ipsec`):
/// besides, each end's IPsec policy has its SAs.
#[tokio::test]
#[ignore]
async fn bgp_over_gre_with_ipsec_carries_the_groups_prefixes() {
    carries_the_groups_prefixes(Tunnel::GreIpsec).await;
}

/// What the tunnel between hub and spoke runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tunnel {
    Wireguard,
    GreIpsec,
}

/// The concept's profile between the hubs: IKEv2 with AES-256-CBC, SHA-256 and ECP256, ESP
/// with AES-256-GCM and PFS group 19.
fn hub_profile() -> backend::topology::IpsecProfileData {
    use backend::topology::{EspProposalData, IkeProposalData, IpsecProfileData};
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

async fn carries_the_groups_prefixes(kind: Tunnel) {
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
                scope: Some(backend::topology::Scope::Site(site)),
                dhcp_lease_time: None,
                firewall: Default::default(),
                bgp_groups: groups.iter().map(|group| (*group).into()).collect(),
            },
        );
    };
    let mut ends = Vec::new();
    let mut devices = Vec::new();
    for (name, asn, hub, loopback, home6, cable_ips, tunnel_ips, site_nets) in [
        (
            "hub",
            65001,
            Some(10),
            "10.1.0.1/32",
            "fd00:1::1/128",
            ["192.168.72.0/31", "fd00:72::/127"],
            ["10.255.98.0/31", "fd00:98::/127"],
            ["10.1.0.0/16", "fd00:1::/48"],
        ),
        (
            "spoke",
            65003,
            None,
            "10.3.0.1/32",
            "fd00:3::1/128",
            ["192.168.72.1/31", "fd00:72::1/127"],
            ["10.255.98.1/31", "fd00:98::1/127"],
            ["10.3.0.0/16", "fd00:3::/48"],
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
                regions: Box::new([]),
                groups: Box::new([]),
                position: None,
            },
        );
        for net in site_nets {
            prefix(&mut builder, net, site, &["intern"]);
        }
        let home = address(&mut builder, home6);
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: "home6".into(),
                device,
                ips: Box::new([home]),
                ..Default::default()
            },
        );
        if name == "spoke" {
            // networks of the site in no group: they stay at home
            prefix(&mut builder, "10.9.0.0/16", site, &[]);
            prefix(&mut builder, "fd00:9::/48", site, &[]);
            let spare = [
                address(&mut builder, "10.9.0.1/32"),
                address(&mut builder, "fd00:9::1/128"),
            ];
            let id = builder.interfaces.next_id();
            builder.interfaces.insert(
                id,
                Interface {
                    name: "spare".into(),
                    device,
                    ips: Box::new(spare),
                    ..Default::default()
                },
            );
        }
        let on_cable = cable_ips.map(|ip| address(&mut builder, ip));
        let port = builder.interfaces.next_id();
        builder.interfaces.insert(
            port,
            Interface {
                name: "ether2".into(),
                device,
                external: Some(PhysicalPortId::Ethernet(2)),
                ips: Box::new(on_cable),
                ..Default::default()
            },
        );
        let in_tunnel = tunnel_ips.map(|ip| address(&mut builder, ip));
        let tunnel = builder.interfaces.next_id();
        builder.interfaces.insert(
            tunnel,
            Interface {
                name: format!(
                    "{}-{}",
                    if kind == Tunnel::Wireguard {
                        "wg"
                    } else {
                        "gre"
                    },
                    if name == "hub" { "spoke" } else { "hub" }
                )
                .into(),
                device,
                ips: Box::new(in_tunnel),
                ..Default::default()
            },
        );
        // reached over IPv6: both ends have it
        ends.push((tunnel, port, on_cable[1], name));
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
            encapsulation: match kind {
                Tunnel::Wireguard => "wireguard",
                Tunnel::GreIpsec => "gre",
            }
            .into(),
            tunnel_id: Some(13300),
            ends: ends
                .iter()
                .map(|(interface, _, on_cable, role)| TunnelEnd {
                    interface: Some(*interface),
                    role: (*role).into(),
                    outside_ip: Some(*on_cable),
                    endpoint: None,
                    bgp_remote_asn: None,
                })
                .collect(),
            bgp_groups: Box::new(["intern".into()]),
            ipsec: (kind == Tunnel::GreIpsec).then(hub_profile),
            ..Default::default()
        },
    );
    let boards = devices
        .iter()
        .map(|device| (*device, DeviceType::RB750Gr3))
        .collect::<HashMap<_, _>>();
    let work_dir = Path::new("/tmp").join(format!("chr-network-bgp-{kind:?}"));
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
        if at_hub == ["10.3.0.1/32", "fd00:3::1/128"]
            && at_spoke == ["10.1.0.1/32", "fd00:1::1/128"]
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "routes learned: hub {at_hub:?}, spoke {at_spoke:?}"
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    // the sessions read too, with every field an established one reports
    let sessions = collect_resource::<mikrotik_model::model::RoutingBgpSessionState>(&hub)
        .await
        .expect("sessions");
    assert_eq!(
        sessions
            .iter()
            .filter(|session| session.established == Some(true))
            .count(),
        2,
        "{sessions:#?}"
    );
    if kind == Tunnel::GreIpsec {
        for node in [&hub, &spoke] {
            let policies = collect_resource::<mikrotik_model::model::IpIpsecSeenPolicyState>(node)
                .await
                .expect("policies");
            assert!(
                policies
                    .iter()
                    .any(|policy| policy.ph_2_state.as_deref() == Some(&b"established"[..])),
                "{policies:#?}"
            );
        }
    }
    assert!(answers_ping(&hub, "10.3.0.1".parse().unwrap(), 2).await);
    assert!(answers_ping(&hub, "fd00:3::1".parse().unwrap(), 2).await);
    for (device, node) in devices.iter().zip([&hub, &spoke]) {
        let access = holder.devices_by_id(*device).await.unwrap();
        let left = diff(node, &access).await;
        assert!(left.is_empty(), "{}: {left:#?}", access.name());
    }
}

/// BGP set up by hand reads. An instance, connections and a filter rule added with only what
/// they need: RouterOS leaves out what such an entry has at its default (router-schmidrueti:
/// `Undefined field connect`), which mikrotik-model takes for it. And an instance, a
/// connection and a rule with every field set away from its default (router-schmidrueti:
/// `afi: ip,ipv6`): each reads back as written.
#[tokio::test]
#[ignore]
async fn bgp_set_up_by_hand_is_read() {
    use crate::chr_network::golden_image::ensure_golden_image;
    use crate::chr_network::qemu::nix_unavailable;
    use crate::chr_network::vm::boot_node;
    use mikrotik_model::model::{RoutingBgpConnection, RoutingBgpInstance, RoutingFilterRule};
    use mikrotik_model::resource::run_script;
    if nix_unavailable() {
        eprintln!("skipping: `nix` is not available in this environment");
        return;
    }
    let golden = ensure_golden_image(&crate::cache_dir(), crate::TEST_PASSWORD)
        .await
        .expect("golden image build failed");
    let work_dir = std::env::temp_dir().join("chr-network-bgp-by-hand");
    let node = boot_node(&golden, &work_dir, "by-hand", &[], crate::TEST_PASSWORD)
        .await
        .expect("node boot failed");
    let api = node.connect_api(crate::TEST_PASSWORD).await.expect("api");
    run_script(
        &api,
        "/routing/bgp/instance/add name=by-hand as=65001\n\
         /routing/bgp/connection/add name=by-hand instance=by-hand \
         remote.address=192.0.2.1 remote.as=65002 local.role=ebgp\n\
         /routing/bgp/connection/add name=by-hand-v6 instance=by-hand afi=ipv6 \
         remote.address=2001:db8::1 remote.as=65002 local.role=ebgp\n\
         /routing/filter/rule/add chain=by-hand rule=\"accept\"",
        "bgp-by-hand",
    )
    .await
    .expect("BGP by hand");
    let instances = collect_resource::<RoutingBgpInstance>(&api).await;
    let connections = collect_resource::<RoutingBgpConnection>(&api).await;
    let rules = collect_resource::<RoutingFilterRule>(&api).await;
    assert!(instances.is_ok(), "instances: {:?}", instances.err());
    assert!(rules.is_ok(), "rules: {:?}", rules.err());
    let connections = connections.expect("connections");
    let by_hand = connections
        .iter()
        .find(|connection| connection.cfg.name == "by-hand".into())
        .expect("by-hand");
    // what RouterOS has without them
    assert!(by_hand.cfg.connect && by_hand.cfg.listen && !by_hand.cfg.disabled);
    assert!(!by_hand.cfg.multihop && !by_hand.cfg.use_bfd);
    // no `afi` is RouterOS' `ip`
    assert!(by_hand.cfg.afi.is_empty());
    every_field_reads(&api).await;
}

/// Sets every field of a BGP instance, connection and filter rule away from its default and
/// compares what mikrotik-model reads with what was written.
async fn every_field_reads(api: &backend::device::access::Session) {
    use mikrotik_model::ascii::AsciiString;
    use mikrotik_model::model::{
        RoutingBgpConnection, RoutingBgpConnectionAfi, RoutingBgpConnectionCfg,
        RoutingBgpConnectionCiscoVplsNlriLenFmt, RoutingBgpConnectionInputAttrErrorHandling,
        RoutingBgpConnectionLocalRole, RoutingBgpConnectionNexthopChoice, RoutingBgpInstance,
        RoutingBgpInstanceCfg, RoutingFilterRule, RoutingFilterRuleCfg, RoutingOriginateDefault,
        RoutingRedistribute,
    };
    use mikrotik_model::resource::run_script;
    use mikrotik_model::value::IpOrInterface;
    use std::collections::BTreeSet;
    run_script(
        api,
        "/routing/table/add name=full fib\n\
         /routing/filter/rule/add chain=full-in rule=\"accept\" comment=full disabled=yes\n\
         /routing/filter/rule/add chain=full-out rule=\"accept\"\n\
         /routing/bgp/instance/add name=full as=65001 cluster-id=1.2.3.4 comment=full \
         disabled=yes ignore-as-path-len=yes multipath=2 router-id=main routing-table=full \
         vrf=main\n\
         /routing/bgp/template/add name=full as=65009\n\
         /routing/bgp/connection/add name=full instance=full \
         afi=ip,ipv6,l2vpn,l2vpn-cisco,vpnv4,vpnv6,evpn as=65001 cisco-vpls-nlri-len-fmt=bits \
         comment=full connect=no disabled=yes hold-time=1m input.accept-communities=a \
         input.accept-ext-communities=b input.accept-large-communities=c \
         input.accept-nlri=d input.add-path=ip,ipv6 input.affinity=alone input.allow-as=3 \
         input.attr-error-handling=revised input.filter=full-in input.filter-communities=e \
         input.filter-ext-communities=f input.filter-large-communities=g \
         input.filter-nlri=h input.filter-unknown=i input.limit-process-routes-ipv4=1000 \
         input.limit-process-routes-ipv6=100 keepalive-time=20s listen=no \
         local.address=192.0.2.2 local.port=1179 local.role=ibgp local.ttl=5 multihop=yes \
         nexthop-choice=force-self output.add-path=ipv6 output.affinity=input \
         output.as-override=yes output.default-originate=if-installed \
         output.default-prepend=2 output.filter-chain=full-out output.filter-select=j \
         output.keep-sent-attributes=yes output.network=k output.network-blackhole=yes \
         output.no-client-to-client-reflection=yes output.no-early-cut=yes \
         output.redistribute=connected,static,rip,ospf,isis,bgp,vpn,dhcp,fantasy,modem,\
         bgp-mpls-vpn,slaac output.remove-private-as=yes remote.address=192.0.2.1 \
         remote.allowed-as=l remote.as=65002 remote.port=1180 remote.ttl=6 \
         routing-table=full save-to=m tcp-md5-key=n templates=full,default use-bfd=yes \
         vrf=main",
        "bgp-every-field",
    )
    .await
    .expect("BGP with every field");
    let text = |text: &str| Some(AsciiString::from(text));
    let instance = collect_resource::<RoutingBgpInstance>(api)
        .await
        .expect("instances")
        .into_iter()
        .find(|instance| instance.cfg.name == "full".into())
        .expect("full instance");
    assert_eq!(
        instance.cfg,
        RoutingBgpInstanceCfg {
            _as: 65001,
            cluster_id: text("1.2.3.4"),
            comment: text("full"),
            disabled: true,
            ignore_as_path_len: Some(true),
            multipath: Some(2),
            name: "full".into(),
            router_id: text("main"),
            routing_table: text("full"),
            vrf: "main".into(),
        }
    );
    let connection = collect_resource::<RoutingBgpConnection>(api)
        .await
        .expect("connections")
        .into_iter()
        .find(|connection| connection.cfg.name == "full".into())
        .expect("full connection");
    use RoutingRedistribute::*;
    assert_eq!(
        connection.cfg,
        RoutingBgpConnectionCfg {
            afi: BTreeSet::from([
                RoutingBgpConnectionAfi::Ip,
                RoutingBgpConnectionAfi::Ipv6,
                RoutingBgpConnectionAfi::L2Vpn,
                RoutingBgpConnectionAfi::L2VpnCisco,
                RoutingBgpConnectionAfi::Vpnv4,
                RoutingBgpConnectionAfi::Vpnv6,
                RoutingBgpConnectionAfi::Evpn,
            ]),
            _as: Some(65001),
            cisco_vpls_nlri_len_fmt: Some(RoutingBgpConnectionCiscoVplsNlriLenFmt::Bits),
            comment: text("full"),
            connect: false,
            disabled: true,
            hold_time: text("1m"),
            input_accept_communities: text("a"),
            input_accept_ext_communities: text("b"),
            input_accept_large_communities: text("c"),
            input_accept_nlri: text("d"),
            input_add_path: text("ip,ipv6"),
            input_affinity: text("alone"),
            input_allow_as: Some(3),
            input_attr_error_handling: Some(RoutingBgpConnectionInputAttrErrorHandling::Revised),
            input_filter: text("full-in"),
            input_filter_communities: text("e"),
            input_filter_ext_communities: text("f"),
            input_filter_large_communities: text("g"),
            input_filter_nlri: text("h"),
            input_filter_unknown: text("i"),
            input_limit_process_routes_ipv_4: Some(1000),
            input_limit_process_routes_ipv_6: Some(100),
            instance: "full".into(),
            keepalive_time: text("20s"),
            listen: false,
            local_address: Some(IpOrInterface::Ip("192.0.2.2".parse().unwrap())),
            local_port: Some(1179),
            local_role: RoutingBgpConnectionLocalRole::Ibgp,
            local_ttl: Some(5),
            multihop: true,
            name: "full".into(),
            nexthop_choice: Some(RoutingBgpConnectionNexthopChoice::ForceSelf),
            output_add_path: text("ipv6"),
            output_affinity: text("input"),
            output_as_override: Some(true),
            output_default_originate: Some(RoutingOriginateDefault::IfInstalled),
            output_default_prepend: Some(2),
            output_filter_chain: text("full-out"),
            output_filter_select: text("j"),
            output_keep_sent_attributes: Some(true),
            output_network: text("k"),
            output_network_blackhole: Some(true),
            output_no_client_to_client_reflection: Some(true),
            output_no_early_cut: Some(true),
            output_redistribute: BTreeSet::from([
                Connected, Static, Rip, Ospf, Isis, Bgp, Vpn, Dhcp, Fantasy, Modem, BgpMplsVpn,
                Slaac,
            ]),
            output_remove_private_as: Some(true),
            remote_address: IpOrInterface::Ip("192.0.2.1".parse().unwrap()),
            remote_allowed_as: text("l"),
            remote_as: Some(65002),
            remote_port: Some(1180),
            remote_ttl: Some(6),
            routing_table: "full".into(),
            save_to: text("m"),
            // the API reports it, unlike the console's print
            tcp_md_5_key: text("n"),
            templates: BTreeSet::from(["full".into(), "default".into()]),
            use_bfd: true,
            vrf: text("main"),
        }
    );
    let rule = collect_resource::<RoutingFilterRule>(api)
        .await
        .expect("rules")
        .into_iter()
        .find(|rule| rule.cfg.chain == "full-in".into())
        .expect("full rule");
    assert_eq!(
        rule.cfg,
        RoutingFilterRuleCfg {
            chain: "full-in".into(),
            comment: text("full"),
            disabled: true,
            rule: text("accept"),
        }
    );
}
