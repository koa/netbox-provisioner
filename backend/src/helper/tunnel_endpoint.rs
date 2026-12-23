//! Scope: The helper „Tunnel-Endpunkt“; not the tunnels running from it (`gre_tunnel`).
//!
//! Helper „Tunnel-Endpunkt“: the device gets at `lo` the next free `/128` of the pool tagged
//! `tunnel-endpoint` of its site, the address its tunnels run from (`device::ros::tunnel`). That
//! pool lies in no BGP group, so the other end of a tunnel never learns the way to it through
//! the tunnel itself, which would make the tunnel flap (finding `TunnelEndpointCarried`). A
//! device with such an address keeps it; one without `lo` gets it as with „Loopback“.
use super::{
    CreateAddress, CreateInterface, NetboxPlan, ObjectId, PlanId, PlanStep, plan_device,
    routes::Routes,
};
use crate::{
    Error,
    device::ros::tunnel,
    netbox::rest::NetboxRest,
    topology::{
        PrefixPool,
        access::{AccessTopology, device::DeviceAccess},
    },
};
use i18n::changelog::Plan;
use ipnet::IpNet;

pub async fn plan(device: &DeviceAccess) -> Result<NetboxPlan, Error> {
    let mut plan = NetboxPlan::new(
        device,
        Plan::TunnelEndpoint {
            device: device.name().into(),
        },
    );
    let mut routes = None;
    add_to(&mut plan, device, &mut routes).await?;
    Ok(plan)
}

/// The endpoint of `device` in `plan`: the address it has, else one added to `plan`, which may
/// have addresses for other devices already (they aren't handed out twice); with the address
/// as `2001:db8::1/128`. `routes` is read once an address is needed.
pub(crate) async fn add_to(
    plan: &mut NetboxPlan,
    device: &DeviceAccess,
    routes: &mut Option<Routes>,
) -> Result<(ObjectId, Box<str>), Error> {
    if let Some(address) = tunnel::endpoint(device) {
        let text = address.net().map(|net| net.to_string()).unwrap_or_default();
        return Ok((address.plan_id(address.id().0), text.into()));
    }
    let lo = device
        .interfaces()
        .iter()
        .find(|i| i.name() == "lo")
        .cloned();
    let on = match &lo {
        Some(lo) => lo.plan_id(lo.id().0),
        None => {
            plan.steps.push(PlanStep::CreateInterface(CreateInterface {
                device: plan_device(device),
                name: "lo".into(),
                kind: "virtual".into(),
                vlan: None,
                tags: Box::default(),
                mac: None,
            }));
            plan.last_created()
        }
    };
    if routes.is_none() {
        let read = Routes::read(device.topology()).await?;
        plan.checked_with = Some(read.router.clone());
        *routes = Some(read);
    }
    let routes = routes.as_ref().expect("read above");
    let rest = NetboxRest::reader()?;
    let super::loopback::FreeAddress { prefix, host } = super::loopback::next_free(
        device,
        &rest,
        routes,
        plan,
        PrefixPool::TunnelEndpoint,
        true,
    )
    .await?;
    let address: Box<str> = IpNet::new(host, 128)
        .map_err(|error| Error::Preview(error.to_string().into()))?
        .to_string()
        .into();
    plan.steps.push(PlanStep::CreateAddress(CreateAddress {
        address: address.clone(),
        device: plan_device(device),
        interface: "lo".into(),
        prefix: prefix.to_string().into(),
        on,
    }));
    Ok((plan.last_created(), address))
}
