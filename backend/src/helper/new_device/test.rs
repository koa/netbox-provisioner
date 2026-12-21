//! Scope: Tests of `helper::new_device`; nothing else.
use super::*;
use crate::helper::ObjectId;
use crate::topology::test::example_topology;

/// A router of the stored export with a free Ethernet port, and the router's tenant.
/// The same each run (the devices are in a hash map), and without PoE: at a PSE port the new
/// device gets a PD step too.
fn free_port(topology: &Arc<Topology>) -> (DeviceAccess, InterfaceAccess) {
    let mut devices: Vec<_> = topology
        .list_devices()
        .filter(|d| d.has_routeros() && d.credentials().is_some() && d.site().is_some())
        .collect();
    devices.sort_by_key(|d| d.id().0);
    devices
        .into_iter()
        .find_map(|d| {
            let port = d
                .interfaces()
                .into_vec()
                .into_iter()
                .find(|i| i.is_ethernet_port() && i.cable().is_none() && i.poe().is_none())?;
            Some((d, port))
        })
        .expect("a router with a free port")
}

fn input(port: &InterfaceAccess, name: &str) -> NewDeviceInput {
    NewDeviceInput {
        port: port.id().0,
        name: name.into(),
        device_type: 7,
        role: 1,
        far_port: "ether1".into(),
        wlan_group: None,
    }
}

fn facts(role_slug: &str) -> Facts {
    Facts {
        device_type: "hAP ac".into(),
        manufacturer: "mikrotik".into(),
        role: role_slug.into(),
        role_slug: role_slug.into(),
        platform_id: 1,
        platform: PLATFORM.into(),
        tenant_id: None,
    }
}

/// The preview has the device at the router's site, with the router's credentials and the port
/// the cable lands on; a router gets no cable yet, „Verbindung“ adds it.
#[test]
fn the_preview_has_the_device_with_its_port() {
    let topology = example_topology();
    let (router, port) = free_port(&topology);
    let plan = base(&topology, &input(&port, " ap-neu "), &facts("router")).expect("plan");
    assert!(
        matches!(&plan.steps[..], [PlanStep::CreateDevice(device), PlanStep::CreateInterface(port)]
            if &*device.name == "ap-neu" && port.device.id == ObjectId::Planned(0) && &*port.name == "ether1"),
        "{:?}",
        plan.steps
    );
    let after = plan.preview_topology().expect("preview");
    let device = after
        .get_device_by_id(&DeviceId(ObjectId::Planned(NEW_DEVICE_STEP).preview_id()))
        .expect("the new device");
    assert_eq!(device.name(), "ap-neu");
    assert!(device.has_routeros());
    assert_eq!(device.credentials(), router.credentials());
    assert_eq!(device.site().map(|s| s.id()), router.site().map(|s| s.id()));
    assert_eq!(device.role(), Some(DeviceRole::Router));
    assert!(device.primary_ip_v4().is_none());
    let names = device
        .interfaces()
        .iter()
        .map(|i| i.name().to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["ether1"]);
}

/// A bridge device gets its cable in the plan already: no link of its own, the radio link
/// comes from „Funkbrücke“.
#[test]
fn a_bridge_device_is_cabled() {
    let topology = example_topology();
    let (_, port) = free_port(&topology);
    let plan = base(
        &topology,
        &input(&port, "bridge-neu"),
        &facts("wireless-bridge"),
    )
    .expect("plan");
    let after = plan.preview_topology().expect("preview");
    let far = after
        .get_interface_by_id(InterfaceId(port.id().0))
        .expect("the port")
        .connected_interfaces()
        .first()
        .and_then(|far| Some((far.device()?.name().to_string(), far.name().to_string())));
    assert_eq!(far, Some(("bridge-neu".into(), "ether1".into())));
}

/// At a port with PoE on (`pse`, no device yet) the new device's port is the one fed.
#[test]
fn a_device_at_poe_is_fed() {
    let topology = example_topology();
    let (_, port) = free_port(&topology);
    let plan = base(&topology, &input(&port, "ap-neu"), &facts("router")).expect("plan");
    assert!(
        !plan
            .steps
            .iter()
            .any(|s| matches!(s, PlanStep::UpdateInterface(_)))
    );
    let on = crate::helper::poe::plan(
        &topology,
        &crate::helper::poe::PoeInput {
            device: port.device().unwrap().id().0,
            pse: port.id().0,
            pd: None,
        },
    )
    .expect("poe")
    .preview_topology()
    .expect("preview");
    let port = on.get_interface_by_id(port.id()).expect("the port");
    let plan = base(&on, &input(&port, "ap-neu"), &facts("router")).expect("plan");
    let after = plan.preview_topology().expect("preview");
    let device = after
        .get_device_by_id(&DeviceId(plan.created_by(NEW_DEVICE_STEP).preview_id()))
        .expect("the new device");
    assert_eq!(device.interfaces()[0].poe(), Some(PoeMode::Pd));
}

/// A name NetBox has (in any case), an empty one and a port cabled to an interface are refused.
#[test]
fn a_taken_name_and_a_cabled_port_are_refused() {
    let topology = example_topology();
    let (router, port) = free_port(&topology);
    let taken = router.name().to_uppercase();
    assert!(matches!(
        base(&topology, &input(&port, &taken), &facts("router")),
        Err(Error::DeviceNameTaken(_))
    ));
    assert!(matches!(
        base(&topology, &input(&port, "  "), &facts("router")),
        Err(Error::NoDeviceName)
    ));
    let cabled = topology
        .list_devices()
        .filter(|d| d.has_routeros())
        .flat_map(|d| d.interfaces().into_vec())
        .find(|i| !i.connected_interfaces().is_empty())
        .expect("a port cabled to an interface");
    assert!(matches!(
        base(&topology, &input(&cabled, "neu"), &facts("router")),
        Err(Error::PortCabled { .. })
    ));
}

/// An access point gets the WLAN group chosen; one without controller is refused.
#[test]
fn an_access_point_gets_its_wlan_group() {
    let topology = example_topology();
    let (_, port) = free_port(&topology);
    let group = topology
        .list_wlan_groups()
        .find(|g| g.controller().is_some())
        .expect("a WLAN group");
    let mut input = input(&port, "ap-neu");
    input.wlan_group = Some(group.id().0);
    let plan = base(&topology, &input, &facts("router")).expect("plan");
    let after = plan.preview_topology().expect("preview");
    let device = after
        .get_device_by_id(&DeviceId(ObjectId::Planned(NEW_DEVICE_STEP).preview_id()))
        .expect("the new device");
    assert_eq!(device.wlan_ap_of().map(|g| g.id()), Some(group.id()));
    input.wlan_group = Some(u32::MAX);
    assert!(matches!(
        base(&topology, &input, &facts("router")),
        Err(Error::UnknownWlanGroup(_))
    ));
}

/// A router port whose cable ends open at a patch panel: the new cable starts there, for a
/// router too, and on the preview the port reaches the new device through the panels (so
/// „Verbindung“ adds no cable of its own). One patched through to an interface has none.
#[test]
fn an_open_patch_panel_gets_the_cable() {
    let topology = example_topology();
    let routers = || {
        topology
            .list_devices()
            .filter(|d| d.has_routeros() && d.site().is_some())
    };
    let port = routers()
        .flat_map(|d| d.interfaces().into_vec())
        .find(|i| i.is_ethernet_port() && matches!(landing(i), Some(Landing::Panel(..))))
        .expect("a port patched to an open end");
    let Some(Landing::Panel(end, panel)) = landing(&port) else {
        unreachable!()
    };
    let plan = base(&topology, &input(&port, "ap-neu"), &facts("router")).expect("plan");
    assert!(
        matches!(&plan.steps[2], PlanStep::CreateCable(cable)
            if cable.a == panel && cable.a_end == end && cable.b.id == ObjectId::Planned(NEW_PORT_STEP)),
        "{:?}",
        plan.steps
    );
    let after = plan.preview_topology().expect("preview");
    let reached = after
        .get_interface_by_id(port.id())
        .expect("the port")
        .connected_interfaces()
        .iter()
        .map(|far| far.id().0)
        .collect::<Vec<_>>();
    assert_eq!(reached, [ObjectId::Planned(NEW_PORT_STEP).preview_id()]);
    let through = routers()
        .flat_map(|d| d.interfaces().into_vec())
        .find(|i| {
            i.cable().is_some_and(|cable| {
                cable.port_a().chain(cable.port_b()).any(|end| {
                    !matches!(
                        end,
                        crate::topology::access::cable::CablePortAccess::Interface(_)
                    )
                })
            }) && !i.connected_interfaces().is_empty()
        })
        .expect("a port patched through to an interface");
    assert_eq!(landing(&through), None);
}

/// A device type that only has a board profile (no entry in the board table) gives the new
/// device the ports of its profile in the preview.
#[test]
fn a_device_type_with_a_profile_only_gives_its_profile_to_the_new_device() {
    let mut raw = crate::topology::test::example_response();
    let profile = serde_json::json!({
        "schema": 1,
        "ethernet": [{ "name": "ether", "count": 5, "l2mtu": 1598, "advertise": ["1G-baseT-full"] }]
    });
    let other = raw["data"]["device_list"]
        .as_array_mut()
        .and_then(|devices| devices.first_mut())
        .expect("a device");
    other["device_type"] = serde_json::json!({
        "id": "7",
        "model": "hAP ac",
        "manufacturer": { "slug": "mikrotik" },
        "custom_field_data": { "hw_profile": profile },
    });
    let topology = crate::topology::test::topology_from(raw);
    let (_, port) = free_port(&topology);
    let plan = base(&topology, &input(&port, "ap-neu"), &facts("router")).expect("plan");
    let after = plan.preview_topology().expect("preview");
    let device = after
        .get_device_by_id(&DeviceId(ObjectId::Planned(NEW_DEVICE_STEP).preview_id()))
        .expect("the new device");
    assert!(device.hw_profile().expect("valid").is_some());
}
