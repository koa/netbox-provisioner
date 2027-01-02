//! Scope: The helper „Verbindung abräumen“; nothing else.
//!
//! Helper „Verbindung abräumen“: takes a link NetBox has wrong out of NetBox, so „Verbindung“
//! can make the right one. For a port: its cable, its addresses from the transfer pool and those
//! of the other end in the same network, and each such network's prefix once nothing else is in
//! it. Other addresses (a customer network) and the pool's own prefixes stay. With the cable go
//! the ends' label where it names the other end (the port's name on the device comes from it)
//! and their `ospf`. Applying then takes the addresses off the devices: a device reached only over this link is cut off until the new
//! link is applied at both ends (`NetboxPlan.cut_off`).
use super::{
    DeleteAddress, DeleteCable, DeleteIpRange, DeletePrefix, NetboxPlan, PlanId, PlanStep,
    UpdateInterface, flags::InterfaceTag, plan_interface,
};
use crate::{
    Error,
    topology::{
        DeviceId, InterfaceId, PrefixPool, Topology,
        access::{AccessTopology, interface::InterfaceAccess, ip_addresses::IpAddressAccess},
    },
};
use async_graphql::InputObject;
use i18n::changelog::Plan;
use ipnet::IpNet;
use std::sync::Arc;

/// The port whose link goes, for the device whose page asks (its job writes it): the port may be
/// the other end's, a link NetBox has to one of the device's ports.
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct DisconnectInput {
    pub device: u32,
    pub interface: u32,
}

pub fn plan(topology: &Arc<Topology>, input: &DisconnectInput) -> Result<NetboxPlan, Error> {
    let device = topology
        .get_device_by_id(&DeviceId(input.device))
        .ok_or(Error::UnknownDevice(input.device))?;
    let port = topology
        .get_interface_by_id(InterfaceId(input.interface))
        .ok_or(Error::UnknownInterface(input.interface))?;
    let port_device = port
        .device()
        .ok_or(Error::UnknownInterface(input.interface))?;
    let far = port.connected_interfaces().first().cloned();
    let mut plan = NetboxPlan::new(
        &device,
        Plan::ConnectionCleared {
            port: super::changelog_port(&port_device, &port),
        },
    );

    if let Some(cable) = port.cable() {
        plan.steps.push(PlanStep::DeleteCable(DeleteCable {
            id: cable.plan_id(cable.id().0),
            port: plan_interface(&port),
            far: far.as_ref().map(plan_interface),
        }));
    }
    let pools = topology.pool_prefixes(PrefixPool::Transfer, false);
    let in_pool = |ip: &IpAddressAccess| {
        ip.net()
            .is_some_and(|net| pools.iter().any(|pool| pool.net.contains(&net.addr())))
    };
    let own: Vec<IpAddressAccess> = port.ips().into_iter().filter(in_pool).collect();
    let networks: Vec<IpNet> = own
        .iter()
        .filter_map(|ip| ip.net())
        .map(|net| net.trunc())
        .collect();
    let far_ips: Vec<IpAddressAccess> = far
        .iter()
        .flat_map(|far| far.ips().into_vec())
        .filter(in_pool)
        .filter(|ip| ip.net().is_some_and(|net| networks.contains(&net.trunc())))
        .collect();
    let freed: Vec<(&IpAddressAccess, &InterfaceAccess)> = own
        .iter()
        .map(|ip| (ip, &port))
        .chain(far_ips.iter().zip(far.iter().cycle()))
        .collect();
    for (ip, interface) in &freed {
        let owner = interface
            .device()
            .ok_or(Error::UnknownInterface(interface.id().0))?;
        let primary = [owner.primary_ip_v4(), owner.primary_ip_v6()];
        if primary
            .iter()
            .flatten()
            .any(|primary| primary.id() == ip.id())
        {
            return Err(Error::PrimaryAddress {
                address: address_text(ip),
                device: owner.name().into(),
            });
        }
        plan.steps.push(PlanStep::DeleteAddress(DeleteAddress {
            id: ip.plan_id(ip.id().0),
            address: address_text(ip),
            interface: plan_interface(interface),
        }));
    }
    delete_prefixes(&mut plan, freed.iter().map(|(ip, _)| *ip));
    if let (Some(_), Some(far)) = (port.cable(), &far) {
        for (end, other) in [(&port, far), (far, &port)] {
            let other_name = other.device().map(|device| device.name().to_string());
            // as „Verbindung“ sets it and `LabelNotFarEnd` judges it (`findings::names`)
            let label = end.label().filter(|label| {
                other_name
                    .as_deref()
                    .is_some_and(|name| crate::topology::findings::names(label, name))
            });
            // `ospf` stays where another IPv4 stays (a customer network beside the link)
            let ipv4_stays = end.ips().iter().any(|ip| {
                ip.net().is_some_and(|net| matches!(net, IpNet::V4(_)))
                    && !freed.iter().any(|(gone, _)| gone.id() == ip.id())
            });
            let ospf = end.use_ospf() && !ipv4_stays;
            if label.is_some() || ospf {
                plan.steps.push(PlanStep::UpdateInterface(UpdateInterface {
                    interface: plan_interface(end),
                    label: label.map(|_| "".into()),
                    label_before: end.label().map(Box::from),
                    mtu: None,
                    mtu_before: end.mtu(),
                    tags_added: Box::default(),
                    tags_removed: ospf.then_some(InterfaceTag::Ospf).into_iter().collect(),
                    poe: None,
                    poe_before: None,
                    poe_removed: false,
                }));
            }
        }
    }
    if plan.steps.is_empty() {
        return Err(Error::NothingToDisconnect(
            format!("{} {}", port_device.name(), port.name()).into(),
        ));
    }
    if !freed.is_empty() {
        let ends = std::iter::once(&port).chain(far.iter());
        for end in ends {
            if let Some(owner) = end.device()
                && !has_other_link(&owner, end)
                && !plan.cut_off.iter().any(|cut| cut.id == owner.id().0)
            {
                plan.cut_off
                    .push(crate::topology::findings::device_ref(&owner));
            }
        }
    }
    Ok(plan)
}

/// The prefixes of the addresses `freed` that are a link's own, not a pool's: gone once these
/// addresses were all they had.
pub(super) fn delete_prefixes<'a>(
    plan: &mut NetboxPlan,
    freed: impl IntoIterator<Item = &'a IpAddressAccess> + Clone,
) {
    let mut prefixes = Vec::new();
    for ip in freed.clone() {
        let Some(prefix) = ip.prefix() else { continue };
        let (Some(net), Some(data)) = (prefix.prefix(), prefix.data()) else {
            continue;
        };
        let only_freed = data
            .addresses
            .iter()
            .all(|id| freed.clone().into_iter().any(|ip| ip.id() == *id));
        if data.pool.is_none()
            && Some(net) == ip.net().map(|net| net.trunc())
            && data.children.is_empty()
            && only_freed
            && !prefixes.contains(&prefix.id().0)
        {
            prefixes.push(prefix.id().0);
            // its IP ranges first („Kunden-Netz“'s DHCP range): nothing but this network uses them
            for range in prefix.ranges().iter() {
                let (Some(start), Some(end), Some(range_net)) =
                    (range.start(), range.end(), range.net())
                else {
                    continue;
                };
                let length = range_net.prefix_len();
                plan.steps.push(PlanStep::DeleteIpRange(DeleteIpRange {
                    id: range.plan_id(range.id().0),
                    start: format!("{start}/{length}").into(),
                    end: format!("{end}/{length}").into(),
                }));
            }
            plan.steps.push(PlanStep::DeletePrefix(DeletePrefix {
                id: prefix.plan_id(prefix.id().0),
                prefix: net.to_string().into(),
            }));
        }
    }
}

/// Whether `device` has a link to a router besides `end`: a port cabled to one, with an IPv4
/// address in a network with it.
pub(super) fn has_other_link(
    device: &crate::topology::access::device::DeviceAccess,
    end: &InterfaceAccess,
) -> bool {
    device
        .interfaces()
        .iter()
        .filter(|i| i.id() != end.id())
        .any(|interface| {
            interface.connected_interfaces().iter().any(|far| {
                far.device().is_some_and(|d| d.has_routeros())
                    && interface.ips().iter().filter_map(|ip| ip.net()).any(|own| {
                        far.ips()
                            .iter()
                            .filter_map(|ip| ip.net())
                            .any(|other| own.trunc() == other.trunc())
                    })
            })
        })
}

pub(super) fn address_text(ip: &IpAddressAccess) -> Box<str> {
    ip.net()
        .map(|net| net.to_string())
        .unwrap_or_default()
        .into()
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::helper::ObjectId;
    use crate::topology::test::example_topology;

    /// A link between routers in a network of the transfer pool: the plan deletes the cable,
    /// the addresses at both ends and the link's prefix if it has one, and the preview has the
    /// port without them; from either end it is the same.
    #[test]
    fn a_link_goes_with_its_addresses() {
        let topology = example_topology();
        let pools = topology.pool_prefixes(PrefixPool::Transfer, false);
        let in_pool = |ip: &IpAddressAccess| {
            ip.net()
                .is_some_and(|net| pools.iter().any(|pool| pool.net.contains(&net.addr())))
        };
        let (port, far) = topology
            .list_devices()
            .filter(|d| d.has_routeros())
            .flat_map(|d| d.interfaces().into_vec())
            .find_map(|port| {
                let far = port.connected_interfaces().first()?.clone();
                let own = port.ips().iter().find(|ip| in_pool(ip))?.net()?;
                let common = far
                    .ips()
                    .iter()
                    .filter(|ip| in_pool(ip))
                    .any(|ip| ip.net().is_some_and(|net| net.trunc() == own.trunc()));
                (common && port.cable().is_some()).then_some((port, far))
            })
            .expect("a link in the transfer pool");
        let device = port.device().unwrap();
        let input = DisconnectInput {
            device: device.id().0,
            interface: port.id().0,
        };
        let plan = plan(&topology, &input).expect("plan");
        assert!(
            matches!(plan.steps.first(), Some(PlanStep::DeleteCable(_))),
            "{:?}",
            plan.steps
        );
        let deleted_at = |id: InterfaceId| {
            plan.steps.iter().any(|step| {
                matches!(step, PlanStep::DeleteAddress(delete) if delete.interface.id == ObjectId::Netbox(id.0))
            })
        };
        assert!(
            deleted_at(port.id()) && deleted_at(far.id()),
            "{:?}",
            plan.steps
        );

        let after = plan.preview_topology().expect("preview");
        let port_after = after.get_interface_by_id(port.id()).unwrap();
        assert!(port_after.cable().is_none());
        assert!(!port_after.ips().iter().any(in_pool));

        let reverse = DisconnectInput {
            device: device.id().0,
            interface: far.id().0,
        };
        assert_eq!(
            super::plan(&topology, &reverse).expect("plan").steps.len(),
            plan.steps.len()
        );
    }

    /// A port with nothing to take out of NetBox is refused.
    #[test]
    fn a_free_port_has_nothing_to_disconnect() {
        let topology = example_topology();
        let port = topology
            .list_devices()
            .flat_map(|d| d.interfaces().into_vec())
            .find(|i| i.is_ethernet_port() && i.cable().is_none() && i.ips().is_empty())
            .expect("a free port");
        let input = DisconnectInput {
            device: port.device().unwrap().id().0,
            interface: port.id().0,
        };
        assert!(matches!(
            plan(&topology, &input),
            Err(Error::NothingToDisconnect(_))
        ));
    }

    /// A label naming the far device loosely („R2 Keller“ for r2) goes, as „Verbindung“ keeps
    /// it and `LabelNotFarEnd` accepts it; `ospf` stays at an end that keeps another IPv4 (a
    /// customer network beside the link) and goes at the other.
    #[test]
    fn a_loose_label_goes_and_ospf_stays_beside_another_network() {
        use crate::topology::interfaces::test::{Net, address};
        let mut net = Net::new();
        let (r1, link) = (net.r1, net.link);
        let customer = address(&mut net.builder, "10.30.0.1/24");
        let port = net.builder.interfaces.get_mut(&link).unwrap();
        port.label = "R2 Keller".into();
        port.ips = port.ips.iter().copied().chain([customer]).collect();
        let topology = Arc::new(net.builder.build());
        let plan = plan(
            &topology,
            &DisconnectInput {
                device: r1.0,
                interface: link.0,
            },
        )
        .expect("a plan");
        let updates = plan
            .steps
            .iter()
            .filter_map(|step| match step {
                PlanStep::UpdateInterface(update) => Some((
                    update.interface.device.name.to_string(),
                    update.label.clone(),
                    update.tags_removed.clone(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            updates,
            [
                ("r1".to_string(), Some("".into()), vec![]),
                ("r2".to_string(), Some("".into()), vec![InterfaceTag::Ospf]),
            ]
        );
    }
}
