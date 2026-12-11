use super::{BgpPlan, plan};
use crate::topology::{
    Device, DeviceId, Interface, IpAddressData, IpPrefixData, SiteData, TopologyHolder, TunnelData,
    TunnelEnd, builder::TopologyBuilder,
};
use ipnet::Ipv4Net;

/// Three sites with their ASNs: two hubs (`hub-a` the stronger) and a spoke with a WireGuard
/// tunnel to each, carrying the group `intern`; `hub-a` also has a tunnel to a partner
/// outside NetBox, carrying `partner`.
struct Net {
    topology: TopologyHolder,
    hub_a: DeviceId,
    spoke: DeviceId,
}

fn net() -> Net {
    net_with(Some(65100))
}

fn net_with(partner_asn: Option<u32>) -> Net {
    let mut builder = TopologyBuilder::default();
    let mut devices = Vec::new();
    for (name, asn, hub) in [
        ("hub-a", 65001, Some(20)),
        ("hub-b", 65002, Some(10)),
        ("spoke", 65003, None),
    ] {
        let site = builder.sites.next_id();
        let device = builder.devices.next_id();
        builder.devices.insert(
            device,
            Device {
                name: name.into(),
                site: Some(site),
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
        devices.push((device, site));
    }
    let prefix = |builder: &mut TopologyBuilder, net: &str, site, groups: &[&str]| {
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
                site,
                dhcp_lease_time: None,
                firewall: Default::default(),
                bgp_groups: groups.iter().map(|group| (*group).into()).collect(),
            },
        );
    };
    let (a, b, c) = (devices[0].1, devices[1].1, devices[2].1);
    prefix(&mut builder, "10.1.0.0/16", Some(a), &["intern"]);
    prefix(&mut builder, "10.2.0.0/16", Some(b), &["intern"]);
    prefix(&mut builder, "10.3.0.0/16", Some(c), &["intern"]);
    prefix(&mut builder, "10.3.5.0/24", Some(c), &[]);
    prefix(&mut builder, "10.9.0.0/16", Some(c), &[]);
    prefix(&mut builder, "172.16.0.0/12", None, &["partner"]);
    let interface = |builder: &mut TopologyBuilder, device, name: &str, ip: &str| {
        let address = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            address,
            IpAddressData {
                ip: ip.parse().unwrap(),
                interface: None,
                prefix: None,
            },
        );
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ips: Box::new([address]),
                ..Default::default()
            },
        );
        id
    };
    let (hub_a, hub_b, spoke) = (devices[0].0, devices[1].0, devices[2].0);
    let tunnels = [
        (
            interface(&mut builder, hub_a, "wg-spoke", "10.255.0.0/31"),
            Some(interface(&mut builder, spoke, "wg-a", "10.255.0.1/31")),
            "intern",
        ),
        (
            interface(&mut builder, hub_b, "wg-spoke", "10.255.0.2/31"),
            Some(interface(&mut builder, spoke, "wg-b", "10.255.0.3/31")),
            "intern",
        ),
        (
            interface(&mut builder, hub_a, "wg-partner", "10.255.1.0/31"),
            None,
            "partner",
        ),
    ];
    for (here, there, group) in tunnels {
        let end = |interface| TunnelEnd {
            interface: Some(interface),
            role: "peer".into(),
            bgp_remote_asn: partner_asn,
            ..Default::default()
        };
        let id = builder.tunnels.next_id();
        builder.tunnels.insert(
            id,
            TunnelData {
                name: format!("tunnel {}", id.0).into(),
                status: "active".into(),
                encapsulation: "wireguard".into(),
                ends: [Some(here), there].into_iter().flatten().map(end).collect(),
                bgp_groups: Box::new([group.into()]),
                ..Default::default()
            },
        );
    }
    Net {
        topology: builder.into(),
        hub_a,
        spoke,
    }
}

async fn plan_of(net: &Net, device: DeviceId) -> BgpPlan {
    let device = net.topology.devices_by_id(device).await.unwrap();
    plan(&device).unwrap().expect("a plan")
}

fn nets(nets: &[&str]) -> Vec<Ipv4Net> {
    nets.iter().map(|net| net.parse().unwrap()).collect()
}

/// The spoke announces its own prefixes of the group only, takes the others' but never its
/// own, and prefers what the stronger hub sends; it passes nothing on.
#[tokio::test]
async fn a_spoke_announces_its_own_and_prefers_the_stronger_hub() {
    let net = net();
    let plan = plan_of(&net, net.spoke).await;
    assert_eq!(plan.asn, 65003);
    let sessions = plan
        .sessions
        .iter()
        .map(|session| {
            (
                session.name.to_string(),
                session.remote.to_string(),
                session.remote_as,
                session.preference,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        sessions,
        [
            ("wg-a".into(), "10.255.0.0".into(), 65001, Some(120)),
            ("wg-b".into(), "10.255.0.2".into(), 65002, Some(110)),
        ]
    );
    let session = &plan.sessions[0];
    assert_eq!(session.announced, nets(&["10.3.0.0/16"]));
    assert_eq!(
        session.carried,
        nets(&["10.1.0.0/16", "10.2.0.0/16", "10.3.0.0/16"])
    );
    assert_eq!(session.own, nets(&["10.3.0.0/16", "10.9.0.0/16"]));
    assert!(!session.passes_on);
    let rules = session
        .rules()
        .into_iter()
        .map(|rule| (rule.chain.to_string(), rule.rule.unwrap().to_string()))
        .collect::<Vec<_>>();
    let rule = |chain: &str, text: &str| (chain.to_string(), text.to_string());
    assert_eq!(
        rules,
        [
            rule(
                "bgp-out-wg-a",
                "if (dst in 10.3.0.0/16 && dst-len in 16-32) { accept; }"
            ),
            rule("bgp-out-wg-a", "reject;"),
            rule(
                "bgp-in-wg-a",
                "if (dst in 10.3.0.0/16 && dst-len in 16-32) { reject; }"
            ),
            rule(
                "bgp-in-wg-a",
                "if (dst in 10.9.0.0/16 && dst-len in 16-32) { reject; }"
            ),
            rule(
                "bgp-in-wg-a",
                "if (dst in 10.1.0.0/16 && dst-len in 16-32) { set bgp-local-pref 120; accept; }"
            ),
            rule(
                "bgp-in-wg-a",
                "if (dst in 10.2.0.0/16 && dst-len in 16-32) { set bgp-local-pref 120; accept; }"
            ),
            rule(
                "bgp-in-wg-a",
                "if (dst in 10.3.0.0/16 && dst-len in 16-32) { set bgp-local-pref 120; accept; }"
            ),
            rule("bgp-in-wg-a", "reject;"),
        ]
    );
}

/// A hub passes on what its groups carry; the partner outside NetBox is reached at the other
/// address of the `/31`, with the termination's ASN, and carries its own group only.
#[tokio::test]
async fn a_hub_passes_on_and_reaches_a_partner_outside() {
    let net = net();
    let plan = plan_of(&net, net.hub_a).await;
    assert_eq!(plan.asn, 65001);
    let to_spoke = &plan.sessions[0];
    assert!(to_spoke.passes_on);
    assert_eq!(to_spoke.preference, None);
    let partner = &plan.sessions[1];
    assert_eq!(partner.name.to_string(), "wg-partner");
    assert_eq!(partner.remote.to_string(), "10.255.1.1");
    assert_eq!(partner.remote_as, 65100);
    assert_eq!(partner.carried, nets(&["172.16.0.0/12"]));
    assert!(partner.announced.is_empty());
}

/// Without the other end's ASN a session can't be set up: the device doesn't generate.
#[tokio::test]
async fn a_session_needs_the_asn() {
    let net = net_with(None);
    let hub = net.topology.devices_by_id(net.hub_a).await.unwrap();
    assert!(matches!(
        plan(&hub),
        Err(crate::device::ros::SetupError::BgpWithoutAsn { .. })
    ));
}
