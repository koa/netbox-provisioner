//! Scope: Which networks have an internal firewall and what it lets through; not the rules
//! (`device::ros::firewall`) nor the findings about it (`topology::findings`).
//!
//! The internal firewall (`docs/firewall.md#interne-firewall`, C3): a prefix tagged `guest` or
//! `protected` puts rules on the interface of its gateway, the one with an address in it. A
//! network is its gateway interface's prefixes, IPv4 and IPv6: it is `guest` or `protected`
//! once one of them has the tag, the stricter side wins. The tag isn't inherited by the
//! prefixes below. A guest network reaches the internet, inside only the networks of its
//! prefixes' `guest_access`, the services with `guest` and the device's DNS servers. A
//! protected one is reached from inside only by the networks of its prefixes'
//! `protected_access` and at the ports of the services with `protected` in it.
use crate::topology::{
    IpPrefixId, ServicePort, Topology,
    access::{AccessTopology, device::DeviceAccess, ip_addresses::IpAddressAccess},
    natural::naturalize_interface,
};
use ipnet::IpNet;
use std::{collections::BTreeSet, net::IpAddr};

/// A port of an address a network's firewall lets through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OpenPort {
    pub address: IpAddr,
    pub port: ServicePort,
}

/// What one side of a network's firewall lets through.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Allowed {
    /// the networks: those a guest reaches, or those reaching a protected network
    pub networks: Box<[IpNet]>,
    /// single ports of services
    pub ports: Box<[OpenPort]>,
}

/// The internal firewall at the gateway of one network.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkFirewall {
    /// a guest network: what it reaches inside
    pub guest: Option<Allowed>,
    /// a protected network: what reaches it from inside
    pub protected: Option<Allowed>,
}

impl Topology {
    /// The internal firewall of the network of `prefixes` (those of a gateway interface's
    /// addresses), none where no prefix has `guest` or `protected`.
    pub fn network_firewall(&self, prefixes: &[IpPrefixId]) -> Option<NetworkFirewall> {
        let data = prefixes
            .iter()
            .filter_map(|id| self.ip_prefixes.get(id))
            .collect::<Vec<_>>();
        let guest = data.iter().any(|d| d.firewall.guest).then(|| Allowed {
            networks: self.prefix_nets(data.iter().flat_map(|d| d.firewall.guest_access.iter())),
            ports: self.service_ports(|tags| tags.guest, |_| true),
        });
        let own = data.iter().map(|d| d.prefix).collect::<Vec<_>>();
        let protected = data.iter().any(|d| d.firewall.protected).then(|| Allowed {
            networks: self
                .prefix_nets(data.iter().flat_map(|d| d.firewall.protected_access.iter())),
            ports: self.service_ports(
                |tags| tags.protected,
                |address| own.iter().any(|net| net.contains(&address)),
            ),
        });
        (guest.is_some() || protected.is_some()).then_some(NetworkFirewall { guest, protected })
    }

    /// The networks of the prefixes `ids`, each once.
    fn prefix_nets<'a>(&self, ids: impl Iterator<Item = &'a IpPrefixId>) -> Box<[IpNet]> {
        ids.filter_map(|id| Some(self.ip_prefixes.get(id)?.prefix.trunc()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// The ports of the services `tagged`, at their addresses `within`.
    fn service_ports(
        &self,
        tagged: impl Fn(&super::ServiceTags) -> bool,
        within: impl Fn(IpAddr) -> bool,
    ) -> Box<[OpenPort]> {
        self.services
            .values()
            .filter(|service| tagged(&service.tags))
            .flat_map(|service| {
                service
                    .addresses
                    .iter()
                    .filter_map(|id| Some(self.ip_addresses.get(id)?.ip.addr()))
                    .filter(|address| within(*address))
                    .flat_map(|address| {
                        service
                            .ports
                            .iter()
                            .map(move |&port| OpenPort { address, port })
                    })
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// What is inside, which a guest network doesn't reach: NetBox's aggregates and every
    /// prefix, joined where they touch.
    pub fn inside(&self) -> Box<[IpNet]> {
        let nets = self
            .aggregates
            .iter()
            .copied()
            .chain(
                self.ip_prefixes
                    .values()
                    .map(|prefix| prefix.prefix.trunc()),
            )
            .collect::<Vec<_>>();
        IpNet::aggregate(&nets).into()
    }
}

/// A network whose gateway is an interface of the device and has an internal firewall there,
/// as the device page's head shows it.
#[derive(Debug, Clone, PartialEq, Eq, async_graphql::SimpleObject)]
pub struct GatewayFirewall {
    /// the gateway interface, its NetBox name
    pub interface: Box<str>,
    pub guest: bool,
    pub protected: bool,
}

impl DeviceAccess {
    /// The networks the device is the gateway of with an internal firewall, in NetBox's order
    /// of its interfaces; none at an interface with `ospf`, which gets no rules
    /// (`setup_internal_firewall`).
    pub fn gateway_firewalls(&self) -> Vec<GatewayFirewall> {
        let topology = self.topology();
        let mut firewalls = self
            .interfaces()
            .iter()
            .filter(|interface| !interface.use_ospf())
            .filter_map(|interface| {
                let prefixes = interface
                    .ips()
                    .iter()
                    .filter_map(IpAddressAccess::prefix)
                    .map(|prefix| prefix.id())
                    .collect::<Vec<_>>();
                let firewall = topology.network_firewall(&prefixes)?;
                Some(GatewayFirewall {
                    interface: interface.name().into(),
                    guest: firewall.guest.is_some(),
                    protected: firewall.protected.is_some(),
                })
            })
            .collect::<Vec<_>>();
        firewalls.sort_by_cached_key(|firewall| naturalize_interface(&firewall.interface));
        firewalls
    }
}
