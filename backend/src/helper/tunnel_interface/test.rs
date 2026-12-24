use super::{TunnelInterfaceInput, plan};
use crate::helper::PlanStep;
use crate::topology::{
    Device, DeviceId, Interface, InterfaceId, IpAddressData, IpAddressId, IpPrefixData,
    TopologyHolder, TunnelData, TunnelEnd, builder::TopologyBuilder, interfaces::ActionHelper,
};

/// Devices `a` and `b`, `a`'s loopback `10.0.0.1/32` at `lo`, `b`'s `gre-a` with
/// `10.255.97.1/31`, and a GRE tunnel from `a`'s `lo` to `b`'s `gre-a`; with `peer_in_netbox`
/// false its only termination is `a`'s, named as the operator's „gre-faesigrund-colab“; with
/// `free_gre_b` `a` has a `gre-b` without a termination, with `10.255.97.0/31`.
fn misplaced(peer_in_netbox: bool, free_gre_b: bool) -> (TopologyHolder, DeviceId, InterfaceId) {
    let mut builder = TopologyBuilder::default();
    let mut device = |name: &str| {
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
    let (a, b) = (device("a"), device("b"));
    let prefix = builder.ip_prefixes.next_id();
    builder.ip_prefixes.insert(
        prefix,
        IpPrefixData {
            prefix: "10.255.97.0/31".parse().unwrap(),
            addresses: Box::new([]),
            children: Box::new([]),
            parent: None,
            ranges: Box::new([]),
            pool: None,
            scope: None,
            dhcp_lease_time: None,
            firewall: Default::default(),
            bgp_groups: Box::new([]),
        },
    );
    let mut address = |ip: &str, prefix: Option<_>| {
        let id = builder.ip_addresses.next_id();
        builder.ip_addresses.insert(
            id,
            IpAddressData {
                ip: ip.parse().unwrap(),
                interface: None,
                prefix,
            },
        );
        id
    };
    let loopback = address("10.0.0.1/32", None);
    let inner = address("10.255.97.1/31", Some(prefix));
    let mut interface = |device, name: &str, ips: Box<[IpAddressId]>| {
        let id = builder.interfaces.next_id();
        builder.interfaces.insert(
            id,
            Interface {
                name: name.into(),
                device,
                ips,
                ..Default::default()
            },
        );
        id
    };
    let lo = interface(a, "lo", Box::new([loopback]));
    let gre_a = interface(b, "gre-a", Box::new([inner]));
    if free_gre_b {
        let own = address("10.255.97.0/31", Some(prefix));
        interface(a, "gre-b", Box::new([own]));
    }
    let end = |interface| TunnelEnd {
        interface: Some(interface),
        role: "peer".into(),
        ..Default::default()
    };
    let (name, ends) = match peer_in_netbox {
        true => ("a – b", vec![end(lo), end(gre_a)]),
        false => ("gre-faesigrund-colab", vec![end(lo)]),
    };
    let tunnel = builder.tunnels.next_id();
    builder.tunnels.insert(
        tunnel,
        TunnelData {
            name: name.into(),
            status: "active".into(),
            encapsulation: "gre".into(),
            ends: ends.into(),
            ..Default::default()
        },
    );
    (builder.into(), a, lo)
}

/// „Tunnel-Interface“ is offered at `lo` with the finding, and moves the termination to a new
/// `gre-b` with the other address of `b`'s `/31`.
#[tokio::test]
async fn the_termination_at_lo_moves_to_its_own_interface() {
    let (holder, a, lo) = misplaced(true, false);
    let topology = holder.current().await.unwrap();
    let device = topology.get_device_by_id(&a).unwrap();
    let view = device.interface_view();
    assert!(
        view.loopback_actions
            .iter()
            .any(|action| action.helper == ActionHelper::TunnelInterface
                && action.interface == Some(lo.0)),
        "{:?}",
        view.loopback_actions
    );
    assert!(crate::device::ros::tunnel::misplaced(&device).is_some());
    let plan = plan(
        &topology,
        &TunnelInterfaceInput {
            device: a.0,
            interface: lo.0,
        },
    )
    .await
    .expect("a plan");
    let steps = plan
        .steps
        .iter()
        .map(|step| match step {
            PlanStep::CreateInterface(create) => format!("interface {}", create.name),
            PlanStep::UpdateInterface(update) => format!("mtu {:?}", update.mtu),
            PlanStep::UpdateTunnelTermination(update) => {
                format!("move {} to {}", update.from.name, update.to.name)
            }
            PlanStep::CreateAddress(create) => {
                format!("address {} at {}", create.address, create.interface)
            }
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        steps,
        [
            "interface gre-b",
            "mtu Some(1380)",
            "move lo to gre-b",
            "address 10.255.97.0/31 at gre-b",
        ]
    );
}

/// The other end outside NetBox: the interface takes the tunnel's name, which starts with
/// `gre-` already, and gets no addresses (the other end's are unknown).
#[tokio::test]
async fn a_tunnel_to_outside_netbox_takes_its_name() {
    let (holder, a, lo) = misplaced(false, false);
    let topology = holder.current().await.unwrap();
    let plan = plan(
        &topology,
        &TunnelInterfaceInput {
            device: a.0,
            interface: lo.0,
        },
    )
    .await
    .expect("a plan");
    let created = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::CreateInterface(create) => Some(&*create.name),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(created, ["gre-faesigrund-colab"]);
    assert!(
        !plan
            .steps
            .iter()
            .any(|step| matches!(step, PlanStep::CreateAddress(_)))
    );
}

/// At an interface a tunnel may end at, or one without a termination, there is nothing to move.
#[tokio::test]
async fn nothing_to_move_elsewhere() {
    let (holder, _, _) = misplaced(true, false);
    let topology = holder.current().await.unwrap();
    let b = topology.list_devices().find(|d| d.name() == "b").unwrap();
    let gre_a = b
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "gre-a")
        .map(|interface| interface.id().0)
        .unwrap();
    let result = plan(
        &topology,
        &TunnelInterfaceInput {
            device: b.id().0,
            interface: gre_a,
        },
    )
    .await;
    assert!(matches!(result, Err(crate::Error::NoMisplacedTunnel(id)) if id == gre_a));
}

/// What „Tunnel-Interface“ writes, its preview has: the termination at the new interface, none
/// at `lo`, which keeps its addresses, and the device generates again (cynic takes the JSON the
/// preview makes of the step).
#[tokio::test]
async fn the_preview_has_the_termination_moved() {
    use crate::topology::test::{example_response, example_topology, topology_from};
    let example = example_topology();
    let (device, lo) = example
        .list_devices()
        .filter(|device| device.has_routeros())
        .find_map(|device| {
            let lo = device
                .interfaces()
                .iter()
                .find(|interface| interface.name() == "lo" && !interface.ips().is_empty())
                .map(|interface| interface.id())?;
            Some((device.id(), lo))
        })
        .expect("a router with a loopback");
    let mut raw = example_response();
    raw["data"]["tunnel_list"] = serde_json::json!([{
        "id": "7",
        "name": "GRE Test Colab",
        "status": "active",
        "encapsulation": "gre",
        "tunnel_id": null,
        "description": "",
        "custom_field_data": {},
        "ipsec_profile": null,
        "terminations": [{
            "id": "9",
            "role": "peer",
            "termination_type": {"app_label": "dcim", "model": "interface"},
            "termination_id": lo.0 as i64,
            "outside_ip": null,
            "custom_field_data": {},
        }],
    }]);
    let topology = topology_from(raw);
    let before = topology.get_device_by_id(&device).unwrap();
    assert!(crate::device::ros::tunnel::misplaced(&before).is_some());
    let addresses = |device: &crate::topology::access::device::DeviceAccess| {
        device
            .interfaces()
            .iter()
            .find(|interface| interface.id() == lo)
            .map(|interface| {
                interface
                    .ips()
                    .iter()
                    .filter_map(|address| address.net())
                    .map(|net| net.to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    let plan = plan(
        &topology,
        &TunnelInterfaceInput {
            device: device.0,
            interface: lo.0,
        },
    )
    .await
    .expect("a plan");
    let after = plan.preview_topology().expect("a preview");
    let moved = after.get_device_by_id(&device).unwrap();
    let own = moved
        .interfaces()
        .iter()
        .find(|interface| interface.name() == "gre-test-colab")
        .map(|interface| interface.id())
        .expect("the tunnel's interface");
    let tunnel = &after.tunnels()[&crate::topology::TunnelId(7)];
    assert_eq!(
        tunnel
            .ends
            .iter()
            .map(|end| end.interface)
            .collect::<Vec<_>>(),
        [Some(own)]
    );
    assert!(crate::device::ros::tunnel::misplaced(&moved).is_none());
    assert_eq!(addresses(&moved), addresses(&before));
}

/// An interface `gre-b` at `a` without a termination is the tunnel's own already: the
/// termination moves there, nothing is created, and its address stays as it is.
#[tokio::test]
async fn a_free_interface_of_the_name_takes_the_termination() {
    let (holder, a, lo) = misplaced(true, true);
    let topology = holder.current().await.unwrap();
    let plan = plan(
        &topology,
        &TunnelInterfaceInput {
            device: a.0,
            interface: lo.0,
        },
    )
    .await
    .expect("a plan");
    assert!(
        matches!(
            &plan.steps[..],
            [PlanStep::UpdateTunnelTermination(update)]
                if &*update.to.name == "gre-b" && !update.to.id.is_planned()
        ),
        "{:?}",
        plan.steps
    );
}
