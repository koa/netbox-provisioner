//! Scope: CHR tests of the internal firewall; nothing else.
//!
//! The internal firewall (`docs/firewall.md#interne-firewall`) on a CHR router with four
//! networks: `outside` (the internet: `198.51.100.1` and `2001:db8:9900::1` behind it, in no
//! NetBox prefix or aggregate), `guest` (its prefix tagged `guest`), `protected` (tagged
//! `protected`, `protected_access` the admin network) and `admin`. A printer in the admin network
//! is a service with `guest` (its WebFig, `tcp/80`), the protected client's WebFig a service with
//! `protected`. Only the router is generated; the others are set up by hand, with routes to the
//! router's networks over it (their default route is the harness's management port).

use crate::chr_network::default_route::apply_directly;
use crate::chr_network::node::add_address;
use crate::chr_network::perimeter::{add_address_v6, add_route, add_route_v6, ping, reaches};
use crate::chr_network::scenario::boot_scenario;
use backend::device::access::Session;
use backend::device::ros::cfg::DeviceCfg;
use backend::device::ros::l2::KeepNameGenerator;
use backend::topology::access::device::DeviceAccess;
use backend::topology::builder::TopologyBuilder;
use backend::topology::{
    Cable, CablePort, Device, DeviceId, Interface, IpAddressData, IpPrefixData, PhysicalPortId,
    PrefixFirewall, ServiceData, ServiceTags, TopologyHolder,
};
use mikrotik_model::hwconfig::DeviceType;
use mikrotik_model::model::{IpFirewallFilter, Ipv6FirewallFilter};
use mikrotik_model::resource::{ResourceMutationOperation, collect_resource};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const INTERNET: &str = "198.51.100.1";
const INTERNET_V6: &str = "2001:db8:9900::1";
const GUEST: &str = "10.0.20.2";
const GUEST_V6: &str = "2001:db8:20::2";
const PROTECTED: &str = "10.0.30.2";
const PROTECTED_V6: &str = "2001:db8:30::2";
const ADMIN: &str = "10.0.40.2";
const ADMIN_V6: &str = "2001:db8:40::2";

struct Net {
    builder: TopologyBuilder,
    router: DeviceId,
    outside: DeviceId,
    guest: DeviceId,
    protected: DeviceId,
    admin: DeviceId,
}

fn build() -> Net {
    let mut builder = TopologyBuilder {
        aggregates: Box::new([
            "10.0.0.0/16".parse().unwrap(),
            "2001:db8::/40".parse().unwrap(),
        ]),
        ..Default::default()
    };
    let prefix = |builder: &mut TopologyBuilder, net: &str, firewall: PrefixFirewall| {
        let id = builder.ip_prefixes.next_id();
        builder.ip_prefixes.insert(
            id,
            IpPrefixData {
                prefix: net.parse().unwrap(),
                addresses: Box::new([]),
                children: Box::new([]),
                parent: None,
                ranges: Box::new([]),
                pool: None,
                scope: None,
                dhcp_lease_time: None,
                bgp_groups: Box::new([]),
                firewall,
            },
        );
        id
    };
    // both prefixes of the admin network: an access names prefixes, not networks
    let admin_nets = [
        prefix(&mut builder, "10.0.40.0/24", PrefixFirewall::default()),
        prefix(&mut builder, "2001:db8:40::/64", PrefixFirewall::default()),
    ];
    prefix(
        &mut builder,
        "10.0.20.0/24",
        PrefixFirewall {
            guest: true,
            ..Default::default()
        },
    );
    prefix(
        &mut builder,
        "10.0.30.0/24",
        PrefixFirewall {
            protected: true,
            protected_access: admin_nets.into(),
            ..Default::default()
        },
    );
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
    let router = device(&mut builder, "router");
    let outside = device(&mut builder, "outside");
    let guest = device(&mut builder, "guest");
    let protected = device(&mut builder, "protected");
    let admin = device(&mut builder, "admin");
    let service = |builder: &mut TopologyBuilder, ips: [&str; 2], tags: ServiceTags| {
        let addresses = ips.map(|ip| {
            let length = if ip.contains(':') { 64 } else { 24 };
            address(builder, &format!("{ip}/{length}"))
        });
        let id = builder.services.next_id();
        builder.services.insert(
            id,
            ServiceData {
                name: "webfig".into(),
                addresses: addresses.into(),
                ports: Box::new(["tcp/80".parse().unwrap()]),
                tags,
                ..Default::default()
            },
        );
    };
    service(
        &mut builder,
        [ADMIN, ADMIN_V6],
        ServiceTags {
            guest: true,
            ..Default::default()
        },
    );
    service(
        &mut builder,
        [PROTECTED, PROTECTED_V6],
        ServiceTags {
            protected: true,
            ..Default::default()
        },
    );
    let port = |builder: &mut TopologyBuilder, device, ether: u16, ips: &[&str]| {
        let ips = ips.iter().map(|ip| address(builder, ip)).collect();
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: format!("ether{ether}").into_boxed_str(),
                device,
                external: Some(PhysicalPortId::Ethernet(ether)),
                ips,
                ..Default::default()
            },
        );
        id
    };
    // only the router's addresses count, the others' ports are there for the cables
    let networks = [
        (outside, ["100.64.0.2/29", "2001:db8:6400::2/64"]),
        (guest, ["10.0.20.1/24", "2001:db8:20::1/64"]),
        (protected, ["10.0.30.1/24", "2001:db8:30::1/64"]),
        (admin, ["10.0.40.1/24", "2001:db8:40::1/64"]),
    ];
    for (ether, (other, ips)) in (2..).zip(networks) {
        let at_router = port(&mut builder, router, ether, &ips);
        let at_other = port(&mut builder, other, 2, &[]);
        let id = builder.cables.next_id();
        builder.cables.insert(
            id,
            Cable {
                port_a: Box::new([CablePort::Interface(at_router)]),
                port_b: Box::new([CablePort::Interface(at_other)]),
                kind: None,
            },
        );
    }
    Net {
        builder,
        router,
        outside,
        guest,
        protected,
        admin,
    }
}

/// What the router's diff still changes of the firewall.
async fn firewall_left(router: &Session, device: &DeviceAccess) -> Vec<String> {
    let mut cfg = DeviceCfg::fetch_with_board_model(router, b"RB750Gr3", device)
        .await
        .expect("fetch");
    cfg.generate_from(device, KeepNameGenerator)
        .expect("generate");
    cfg.setup_services(None);
    let mutations = cfg.generate_mutations().expect("mutations");
    mutations
        .iter()
        .filter(|m| m.resource.windows(8).any(|w| w == b"firewall"))
        // the diff carries an update without fields for every entry
        .filter(|m| {
            !m.fields.is_empty()
                || !matches!(
                    m.operation,
                    ResourceMutationOperation::UpdateSingle
                        | ResourceMutationOperation::UpdateByKey(_)
                )
        })
        .map(|m| {
            format!(
                "{} {:?} {:?}",
                String::from_utf8_lossy(m.resource),
                m.operation,
                m.fields
            )
        })
        .collect()
}

/// The comments of the router's own rules of both families.
async fn comments(router: &Session) -> Vec<String> {
    let v4 = collect_resource::<IpFirewallFilter>(router)
        .await
        .expect("filter")
        .into_iter()
        .map(|rule| rule.cfg.comment);
    let v6 = collect_resource::<Ipv6FirewallFilter>(router)
        .await
        .expect("filter")
        .into_iter()
        .map(|rule| rule.cfg.comment);
    v4.chain(v6)
        .flatten()
        .map(|comment| comment.to_string())
        .collect()
}

#[tokio::test]
#[ignore]
async fn guests_reach_the_internet_and_what_is_let_through_only() {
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
    let Net {
        builder,
        router,
        outside,
        guest,
        protected,
        admin,
    } = build();
    let boards = [router, outside, guest, protected, admin]
        .into_iter()
        .map(|device| (device, DeviceType::RB750Gr3))
        .collect::<HashMap<_, _>>();
    let work_dir = Path::new("/tmp").join("chr-network-internal-firewall-test");
    let nodes = boot_scenario(&golden, &builder, &boards, &work_dir, crate::TEST_PASSWORD)
        .await
        .expect("scenario boot failed");
    let holder: TopologyHolder = builder.into();
    let router_access = holder
        .devices_by_id(router)
        .await
        .expect("router in the topology");
    let api = |device: DeviceId| nodes[&device].connect_api(crate::TEST_PASSWORD);
    let router_api = api(router).await.expect("router api");
    let outside_api = api(outside).await.expect("outside api");
    let guest_api = api(guest).await.expect("guest api");
    let protected_api = api(protected).await.expect("protected api");
    let admin_api = api(admin).await.expect("admin api");

    // by hand: the internet behind `outside`, each client with its address and routes over
    // the router
    add_address(&outside_api, "100.64.0.1/29", "ether2").await;
    add_address(&outside_api, &format!("{INTERNET}/32"), "ether2").await;
    add_address_v6(&outside_api, "2001:db8:6400::1/64", "ether2").await;
    add_address_v6(&outside_api, &format!("{INTERNET_V6}/128"), "ether2").await;
    add_route(&outside_api, "10.0.0.0/16", "100.64.0.2").await;
    add_route_v6(&outside_api, "2001:db8::/40", "2001:db8:6400::2").await;
    for (client, v4, v6, gateway, gateway_v6) in [
        (&guest_api, GUEST, GUEST_V6, "10.0.20.1", "2001:db8:20::1"),
        (
            &protected_api,
            PROTECTED,
            PROTECTED_V6,
            "10.0.30.1",
            "2001:db8:30::1",
        ),
        (&admin_api, ADMIN, ADMIN_V6, "10.0.40.1", "2001:db8:40::1"),
    ] {
        add_address(client, &format!("{v4}/24"), "ether2").await;
        add_address_v6(client, &format!("{v6}/64"), "ether2").await;
        for dst in ["10.0.0.0/16", "100.64.0.0/29", "198.51.100.0/24"] {
            add_route(client, dst, gateway).await;
        }
        for dst in ["2001:db8::/32"] {
            add_route_v6(client, dst, gateway_v6).await;
        }
    }

    apply_directly(&nodes[&router], &router_access).await;
    // the router's way to the internet, by hand as on lab-np2 (the provisioner leaves routes)
    add_route(&router_api, "198.51.100.0/24", "100.64.0.1").await;
    add_route_v6(&router_api, "2001:db8:9900::/48", "2001:db8:6400::1").await;
    let left = firewall_left(&router_api, &router_access).await;
    assert!(
        left.is_empty(),
        "the firewall's diff after the apply: {left:#?}"
    );
    let rules = comments(&router_api).await;
    eprintln!("rules: {rules:#?}");
    // what is established goes past the rules, first of all (FastTrack), in both families
    let fasttrack = rules
        .iter()
        .filter(|comment| comment.starts_with("netbox-provisioner:"))
        .filter(|comment| comment.ends_with("forward fasttrack"))
        .count();
    assert_eq!(fasttrack, 2, "a FastTrack rule in each family");

    // the guest: the internet, the router's ICMP and the printer's WebFig; not the router's
    // API, nor anything else inside
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !ping(&guest_api, INTERNET).await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the guest never reached the internet"
        );
    }
    // IPv6 takes a moment longer after the apply (DAD, ND): the admin network, without rules,
    // shows when the way is there
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !ping(&admin_api, INTERNET_V6).await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the admin network never reached the internet (IPv6)"
        );
    }
    assert!(
        ping(&guest_api, INTERNET_V6).await,
        "guest to the internet (IPv6)"
    );
    assert!(ping(&guest_api, "10.0.20.1").await, "guest to its gateway");
    assert!(!ping(&guest_api, ADMIN).await, "guest pings inside");
    assert!(
        !ping(&guest_api, ADMIN_V6).await,
        "guest pings inside (IPv6)"
    );
    assert!(
        reaches(&guest_api, &format!("http://{ADMIN}/"), GUEST).await,
        "guest to the printer"
    );
    assert!(
        reaches(&guest_api, &format!("http://[{ADMIN_V6}]/"), GUEST_V6).await,
        "guest to the printer (IPv6)"
    );
    assert!(
        !reaches(&guest_api, &format!("http://{ADMIN}:8728/"), GUEST).await,
        "guest to the printer's API"
    );
    assert!(
        !reaches(&guest_api, "http://10.0.20.1:8728/", GUEST).await,
        "guest to the router's API"
    );
    assert!(
        !reaches(&guest_api, &format!("http://{PROTECTED}/"), GUEST).await,
        "guest to the protected network"
    );
    // inside reaches the guest, the answers come back
    assert!(ping(&admin_api, GUEST).await, "admin to the guest");

    // the protected network: the admin network reaches it, the internet only at its WebFig;
    // it reaches the internet itself
    assert!(ping(&admin_api, PROTECTED).await, "admin to protected");
    assert!(
        ping(&admin_api, PROTECTED_V6).await,
        "admin to protected (IPv6)"
    );
    assert!(
        !ping(&outside_api, PROTECTED).await,
        "the internet pings the protected network"
    );
    assert!(
        reaches(&outside_api, &format!("http://{PROTECTED}/"), INTERNET).await,
        "the internet to the protected WebFig"
    );
    assert!(
        reaches(
            &outside_api,
            &format!("http://[{PROTECTED_V6}]/"),
            INTERNET_V6
        )
        .await,
        "the internet to the protected WebFig (IPv6)"
    );
    assert!(
        !reaches(&outside_api, &format!("http://{PROTECTED}:8728/"), INTERNET).await,
        "the internet to the protected API"
    );
    assert!(
        ping(&protected_api, INTERNET).await,
        "protected to the internet"
    );
}
