//! Scope: The helper „Adresse übernehmen“; nothing else.
//!
//! Helper „Adresse übernehmen“: an address only the device has (the interface view's live
//! check, `LiveRow.device_only_addresses`) on its NetBox interface, so the next apply keeps it
//! instead of removing it (`docs/interface-view.md`). Its network becomes a prefix
//! when NetBox has none of it and nothing in it, within the smallest one holding it; a host
//! length (`/32`, `/128`) stays in that one. An address NetBox takes on no interface (its
//! network's ID, an IPv4 broadcast; RouterOS has `2a02:…::/64` where it was set without a host)
//! is written as the first host of its network NetBox has nowhere, which the next apply puts on
//! the device instead (`NetboxPlan.replaced_address`).
use super::{CreateAddress, CreatePrefix, NetboxPlan, PlanId, PlanStep, plan_device};
use crate::{
    Error,
    topology::{DeviceId, InterfaceId, Topology},
};
use async_graphql::{InputObject, SimpleObject};
use i18n::changelog::Plan;
use ipnet::IpNet;
use std::sync::Arc;

/// The address with its length (`192.168.1.1/24`) for the device's interface, for the device
/// whose page asks (its job writes it).
#[derive(Debug, Clone, PartialEq, Eq, InputObject)]
pub struct AddressTakeoverInput {
    pub device: u32,
    pub interface: u32,
    pub address: String,
}

/// An address of the device NetBox takes on no interface, and the one written instead.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ReplacedAddress {
    /// as the device has it, `2a02:16a:fe01:1::/64`
    pub on_device: Box<str>,
    /// as NetBox gets it, `2a02:16a:fe01:1::1/64`
    pub in_netbox: Box<str>,
}

/// Whether NetBox takes `address` on an interface: not its network's ID (but for IPv4 `/31` and
/// `/32`, IPv6 `/127` and `/128`), not an IPv4 broadcast (but for `/31` and `/32`), as NetBox'
/// `IPAddress.clean` (4.7).
pub fn netbox_takes(address: IpNet) -> bool {
    let point_to_point = address.max_prefix_len() - address.prefix_len() <= 1;
    let broadcast = matches!(address, IpNet::V4(_)) && address.addr() == address.broadcast();
    point_to_point || (address.addr() != address.network() && !broadcast)
}

/// The first host of `address`' network NetBox takes on an interface and has nowhere.
fn stand_in(topology: &Topology, address: IpNet) -> Option<IpNet> {
    address
        .hosts()
        .take(1 << 16)
        .filter_map(|host| IpNet::new(host, address.prefix_len()).ok())
        .find(|host| netbox_takes(*host) && topology.ip_address_with_host(host.addr()).is_none())
}

pub fn plan(topology: &Arc<Topology>, input: &AddressTakeoverInput) -> Result<NetboxPlan, Error> {
    let device = topology
        .get_device_by_id(&DeviceId(input.device))
        .ok_or(Error::UnknownDevice(input.device))?;
    let interface = topology
        .get_interface_by_id(InterfaceId(input.interface))
        .filter(|interface| interface.device().is_some_and(|d| d.id() == device.id()))
        .ok_or(Error::UnknownInterface(input.interface))?;
    let address = input
        .address
        .parse::<IpNet>()
        .map_err(|_| Error::InvalidAddress(input.address.as_str().into()))?;
    if topology.ip_address_with_host(address.addr()).is_some() {
        return Err(Error::AddressInNetbox(address.to_string().into()));
    }
    let on_device = address;
    let address = if netbox_takes(address) {
        address
    } else {
        stand_in(topology, address).ok_or_else(|| Error::NoHostFree(address.to_string().into()))?
    };
    let network = address.trunc();
    let holder = topology.smallest_prefix_holding(network);
    let mut plan = NetboxPlan::new(
        &device,
        Plan::AddressTakeover {
            address: address.to_string().into(),
            port: super::changelog_port(&device, &interface),
        },
    );
    let new_prefix = holder.is_none_or(|holder| holder.prefix != network)
        && network.prefix_len() < network.max_prefix_len()
        && topology.addresses_in(network).is_empty();
    let prefix = if new_prefix {
        plan.steps.push(PlanStep::CreatePrefix(CreatePrefix {
            prefix: network.to_string().into(),
            pool: holder
                .map(|holder| holder.prefix.to_string())
                .unwrap_or_default()
                .into(),
            description: i18n::changelog::address_taken_over(&super::changelog_port(
                &device, &interface,
            ))
            .into(),
            // a pool's prefixes are no site's, as those of the other helpers
            site: holder
                .is_none_or(|holder| holder.pool.is_none())
                .then(|| crate::topology::findings::device_ref(&device).site)
                .flatten(),
            vlan: None,
            dhcp_lease_time: None,
            holding: Box::default(),
        }));
        network
    } else {
        holder.map_or(network, |holder| holder.prefix)
    };
    if address != on_device {
        plan.replaced_address = Some(ReplacedAddress {
            on_device: on_device.to_string().into(),
            in_netbox: address.to_string().into(),
        });
    }
    plan.steps.push(PlanStep::CreateAddress(CreateAddress {
        address: address.to_string().into(),
        device: plan_device(&device),
        interface: interface.name().into(),
        prefix: prefix.to_string().into(),
        on: interface.plan_id(interface.id().0),
    }));
    Ok(plan)
}

#[cfg(test)]
mod test;
