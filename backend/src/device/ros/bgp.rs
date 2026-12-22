//! Scope: BGP over the tunnels NetBox has (C22, `docs/vpn.md`): the instance with the site's
//! ASN, a connection per tunnel end with BGP groups, and the filters of its groups; not the
//! tunnels themselves (`wireguard`) nor OSPF, which takes the routes BGP learns
//! (`ospf_redistribute`).
//!
//! A tunnel with BGP groups (custom field `bgp_groups`, a choice set) makes a session between
//! its ends per address family both tunnel interfaces have (not link-local): over their IPv4
//! one named after the interface (`afi=ip`), over their IPv6 one with `-v6` behind
//! (`afi=ipv6`), each carrying its family's prefixes, both through the one tunnel. A tunnel
//! with one termination (the other end outside NetBox, Z60) reaches the other address of the
//! interface's `/31` (or `/30`) and `/127`, whose ASN is the termination's `bgp_remote_asn`.
//! A router speaks with the ASN of its site (NetBox' ASN at the site), eBGP to another site,
//! iBGP within one.
//!
//! What a session carries are the prefixes of its tunnel's groups: a prefix is in the groups
//! NetBox gives it or a prefix holding it. Both ends filter the same way, in and out:
//!
//! - **out**: the prefixes of the own site in a group of the tunnel (with what they hold), and
//!   at a hub (custom field `vpn_hub` at the device) every prefix of the groups, so it passes
//!   on what it learned from the others; a router without `vpn_hub` passes nothing on, it is no
//!   way between two others. Nothing else, never a default.
//! - **in**: never a prefix of the own site, else what is in the groups; from a hub with the
//!   local preference `100 + vpn_hub`, so the stronger hub is taken while it answers.
//!
//! What goes out is whatever the router has of it (`output.redistribute` connected, static,
//! OSPF and BGP), not an aggregate: a prefix without a route stays unannounced.
//!
//! Only the instance `netbox`, the connections with the comment `netbox-provisioner: tunnel
//! <id>` and the filter rules with the comment `netbox-provisioner: …` are the provisioner's;
//! every other instance, connection and rule of the device stays, so BGP set up by hand runs
//! beside it until it is taken off.
use super::{BgpDataCurrent, BgpDataTarget, SetupError};
use crate::topology::{
    Topology, TunnelId,
    access::{AccessTopology, device::DeviceAccess},
};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        RoutingBgpConnectionAfi, RoutingBgpConnectionByName, RoutingBgpConnectionCfg,
        RoutingBgpConnectionLocalRole, RoutingBgpInstanceByName, RoutingBgpInstanceCfg,
        RoutingFilterRuleCfg, RoutingRedistribute,
    },
    value::IpOrInterface,
};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

#[cfg(test)]
mod test;

/// The instance the provisioner's connections are in.
pub const INSTANCE: &str = "netbox";
/// What the comment of an entry the provisioner wrote begins with.
const COMMENT_PREFIX: &str = "netbox-provisioner:";
/// The local preference of a route from a router that isn't a hub; a hub's is this plus its
/// `vpn_hub`.
const BASE_PREFERENCE: u32 = 100;

/// What NetBox gives a device of BGP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgpPlan {
    /// its site's ASN
    pub asn: u32,
    /// its primary IPv4
    pub router_id: Option<Ipv4Addr>,
    pub sessions: Vec<BgpSession>,
}

/// A session over a tunnel ([`BgpPlan`]), of one address family: a tunnel with IPv4 and IPv6
/// at both ends has one of each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgpSession {
    pub tunnel: TunnelId,
    /// the tunnel's interface here, with `-v6` behind for IPv6: names the connection and its
    /// filters
    pub name: AsciiString,
    pub disabled: bool,
    /// the address here; its family is the session's
    pub local: IpAddr,
    pub remote: IpAddr,
    pub remote_as: u32,
    /// the own site's prefixes in the tunnel's groups, the largest only, of the family
    pub announced: Vec<IpNet>,
    /// every prefix of the tunnel's groups, the largest only, of the family
    pub carried: Vec<IpNet>,
    /// the own site's prefixes, the largest only, of the family: never taken in
    pub own: Vec<IpNet>,
    /// the device is a hub: it passes on what it learned
    pub passes_on: bool,
    /// the local preference of what comes in, from a hub
    pub preference: Option<u32>,
}

impl BgpSession {
    fn input_chain(&self) -> AsciiString {
        AsciiString::from(format!("bgp-in-{}", self.name).as_str())
    }
    fn output_chain(&self) -> AsciiString {
        AsciiString::from(format!("bgp-out-{}", self.name).as_str())
    }
    /// What goes out: the own site's prefixes of the groups, at a hub every one of them.
    pub fn sent(&self) -> &[IpNet] {
        if self.passes_on {
            &self.carried
        } else {
            &self.announced
        }
    }
    /// The filter rules of its two chains, in their order.
    fn rules(&self) -> Vec<RoutingFilterRuleCfg> {
        let mut rules = Vec::new();
        let output = self.output_chain();
        for net in self.sent() {
            rules.push((output.clone(), within(net, "accept;")));
        }
        rules.push((output, "reject;".into()));
        let input = self.input_chain();
        for net in &self.own {
            rules.push((input.clone(), within(net, "reject;")));
        }
        let accept = match self.preference {
            Some(preference) => format!("set bgp-local-pref {preference}; accept;"),
            None => "accept;".into(),
        };
        for net in &self.carried {
            rules.push((input.clone(), within(net, &accept)));
        }
        rules.push((input, "reject;".into()));
        rules
            .into_iter()
            .enumerate()
            .map(|(index, (chain, rule))| RoutingFilterRuleCfg {
                comment: Some(AsciiString::from(
                    format!("{COMMENT_PREFIX} {chain} {}", index + 1).as_str(),
                )),
                chain,
                disabled: false,
                rule: Some(AsciiString::from(rule.as_str())),
            })
            .collect()
    }
}

/// A rule taking `action` for `net` and what it holds.
fn within(net: &IpNet, action: &str) -> String {
    format!(
        "if (dst in {net} && dst-len in {}-{}) {{ {action} }}",
        net.prefix_len(),
        net.max_prefix_len()
    )
}

/// The nets of `nets` in the family of `like` that no other of them holds, by address.
fn largest(like: IpAddr, nets: impl IntoIterator<Item = IpNet>) -> Vec<IpNet> {
    let nets = nets
        .into_iter()
        .filter(|net| net.addr().is_ipv4() == like.is_ipv4())
        .map(|net| net.trunc())
        .collect::<BTreeSet<_>>();
    nets.iter()
        .filter(|net| {
            !nets
                .iter()
                .any(|other| other != *net && other.contains(*net))
        })
        .copied()
        .collect()
}

/// What NetBox gives `device` of BGP: none without a tunnel with BGP groups at it.
pub fn plan(device: &DeviceAccess) -> Result<Option<BgpPlan>, SetupError> {
    let topology = device.topology();
    let site = device.site();
    let mut sessions = Vec::new();
    let mut tunnels = topology.tunnels().iter().collect::<Vec<_>>();
    tunnels.sort_by_key(|(id, _)| **id);
    let prefixes = topology.bgp_prefixes();
    for (id, tunnel) in tunnels {
        if tunnel.bgp_groups.is_empty() || &*tunnel.status == "planned" {
            continue;
        }
        for (index, end) in tunnel.ends.iter().enumerate() {
            let Some(interface) = end
                .interface
                .and_then(|interface| topology.get_interface_by_id(interface))
                .filter(|interface| {
                    interface
                        .device()
                        .is_some_and(|owner| owner.id() == device.id())
                })
            else {
                continue;
            };
            let missing_address = || SetupError::BgpWithoutAddress {
                interface: interface.name().into(),
            };
            let other = tunnel
                .ends
                .iter()
                .enumerate()
                .find(|(other, _)| *other != index)
                .map(|(_, other)| other);
            let other_interface = other
                .and_then(|other| other.interface)
                .and_then(|interface| topology.get_interface_by_id(interface));
            let (remote_as, remote_hub) = match &other_interface {
                Some(at) => {
                    let owner = at.device();
                    let remote_as = owner
                        .as_ref()
                        .and_then(DeviceAccess::site)
                        .and_then(|site| site.asn())
                        .ok_or_else(|| SetupError::BgpWithoutAsn {
                            interface: at.name().into(),
                        })?;
                    (remote_as, owner.as_ref().and_then(DeviceAccess::vpn_hub))
                }
                // the one termination names the ASN of the end outside
                None => (
                    end.bgp_remote_asn
                        .ok_or_else(|| SetupError::BgpWithoutAsn {
                            interface: interface.name().into(),
                        })?,
                    None,
                ),
            };
            // a session per family the interface has an address of (not link-local)
            let locals = [true, false].map(|v4| {
                interface.ips().iter().find_map(|address| {
                    address.net().filter(|net| {
                        net.addr().is_ipv4() == v4
                            && !matches!(net, IpNet::V6(net) if net.addr().is_unicast_link_local())
                    })
                })
            });
            if locals.iter().all(Option::is_none) {
                return Err(missing_address());
            }
            for local in locals.into_iter().flatten() {
                let remote = match &other_interface {
                    Some(at) => at.ips().iter().find_map(|address| {
                        address
                            .net()
                            .filter(|net| net.trunc() == local.trunc())
                            .map(|net| net.addr())
                    }),
                    None => other_host(local),
                }
                .ok_or_else(missing_address)?;
                let name = match local {
                    IpNet::V4(_) => AsciiString::from(interface.name()),
                    IpNet::V6(_) => AsciiString::from(format!("{}-v6", interface.name()).as_str()),
                };
                let in_groups = |prefix: &&crate::topology::BgpPrefix| {
                    prefix
                        .groups
                        .iter()
                        .any(|group| tunnel.bgp_groups.contains(group))
                };
                let own_site = |net: &IpNet| {
                    site.as_ref()
                        .is_some_and(|site| prefix_of_site(topology, site.id(), net))
                };
                let family = local.addr();
                sessions.push(BgpSession {
                    tunnel: *id,
                    name,
                    disabled: &*tunnel.status == "disabled",
                    local: local.addr(),
                    remote,
                    remote_as,
                    announced: largest(
                        family,
                        prefixes
                            .iter()
                            .filter(in_groups)
                            .filter(|prefix| own_site(&prefix.net))
                            .map(|prefix| prefix.net),
                    ),
                    carried: largest(
                        family,
                        prefixes
                            .iter()
                            .filter(in_groups)
                            .filter(|prefix| prefix.own_groups)
                            .map(|prefix| prefix.net),
                    ),
                    own: largest(
                        family,
                        site.as_ref()
                            .map(|site| topology.site_prefixes(site.id()))
                            .unwrap_or_default(),
                    ),
                    passes_on: device.vpn_hub().is_some(),
                    preference: remote_hub.map(|hub| BASE_PREFERENCE.saturating_add(hub)),
                });
            }
        }
    }
    let Some(first) = sessions.first() else {
        return Ok(None);
    };
    let asn = site
        .and_then(|site| site.asn())
        .ok_or_else(|| SetupError::BgpWithoutAsn {
            interface: first.name.to_string().into(),
        })?;
    let router_id = device
        .primary_ip_v4()
        .and_then(|address| address.addr())
        .and_then(|address| match address {
            std::net::IpAddr::V4(address) => Some(address),
            std::net::IpAddr::V6(_) => None,
        });
    Ok(Some(BgpPlan {
        asn,
        router_id,
        sessions,
    }))
}

/// Whether `net` lies in a prefix scoped to `site`.
fn prefix_of_site(topology: &Topology, site: crate::topology::SiteId, net: &IpNet) -> bool {
    topology
        .site_prefixes(site)
        .iter()
        .any(|prefix| prefix.contains(net))
}

/// The other host of the `/31` or `/30` (IPv4) or the `/127` (IPv6) `local` is in.
pub(crate) fn other_host(local: IpNet) -> Option<IpAddr> {
    match local {
        IpNet::V4(local) => other_host_v4(local).map(IpAddr::V4),
        IpNet::V6(local) => other_host_v6(local).map(IpAddr::V6),
    }
}

fn other_host_v6(local: Ipv6Net) -> Option<Ipv6Addr> {
    (local.prefix_len() == 127).then(|| Ipv6Addr::from(u128::from(local.addr()) ^ 1))
}

fn other_host_v4(local: Ipv4Net) -> Option<Ipv4Addr> {
    let base = u32::from(local.network());
    let own = u32::from(local.addr());
    match local.prefix_len() {
        31 => Some(Ipv4Addr::from(base + (1 - (own - base)))),
        30 => match own - base {
            1 => Some(Ipv4Addr::from(base + 2)),
            2 => Some(Ipv4Addr::from(base + 1)),
            _ => None,
        },
        _ => None,
    }
}

fn is_own(comment: Option<&AsciiString>) -> bool {
    comment.is_some_and(|comment| comment.0.starts_with(COMMENT_PREFIX.as_bytes()))
}

impl BgpDataTarget {
    pub(in crate::device::ros) fn new(_model: &[u8]) -> Self {
        Self {
            instance: Default::default(),
            connection: Default::default(),
            filter_rule: Default::default(),
        }
    }

    /// The instance, connections and filters of `plan` beside the device's others
    /// (`current`), which stay; the provisioner's of a session NetBox has no more go.
    pub(super) fn generate_from(&mut self, current: &BgpDataCurrent, plan: Option<&BgpPlan>) {
        for instance in current
            .instance
            .iter()
            .filter(|instance| *instance.0.name != *INSTANCE.as_bytes())
        {
            self.instance
                .insert(instance.0.name.clone(), instance.clone());
        }
        let names = plan
            .iter()
            .flat_map(|plan| plan.sessions.iter().map(|session| &session.name))
            .collect::<BTreeSet<_>>();
        for connection in current.connection.iter().filter(|connection| {
            !is_own(connection.0.comment.as_ref()) && !names.contains(&connection.0.name)
        }) {
            self.connection
                .insert(connection.0.name.clone(), connection.clone());
        }
        let Some(plan) = plan else {
            return;
        };
        self.instance.insert(
            AsciiString::from(INSTANCE),
            RoutingBgpInstanceByName(RoutingBgpInstanceCfg {
                _as: plan.asn,
                cluster_id: None,
                comment: None,
                disabled: false,
                ignore_as_path_len: None,
                multipath: None,
                name: AsciiString::from(INSTANCE),
                router_id: plan.router_id.map(|id| id.to_string().as_str().into()),
                routing_table: None,
                vrf: AsciiString::from("main"),
            }),
        );
        for session in &plan.sessions {
            self.connection.insert(
                session.name.clone(),
                RoutingBgpConnectionByName(connection(session, plan.asn)),
            );
            self.filter_rule.extend(session.rules());
        }
    }
}

fn connection(session: &BgpSession, asn: u32) -> RoutingBgpConnectionCfg {
    RoutingBgpConnectionCfg {
        afi: BTreeSet::from([match session.local {
            IpAddr::V4(_) => RoutingBgpConnectionAfi::Ip,
            IpAddr::V6(_) => RoutingBgpConnectionAfi::Ipv6,
        }]),
        // RouterOS reports the instance's AS and VRF at the connection too (CHR 7.24.6)
        _as: Some(asn),
        cisco_vpls_nlri_len_fmt: None,
        comment: Some(AsciiString::from(
            format!("{COMMENT_PREFIX} tunnel {}", session.tunnel.0).as_str(),
        )),
        connect: true,
        disabled: session.disabled,
        hold_time: None,
        input_accept_communities: None,
        input_accept_ext_communities: None,
        input_accept_large_communities: None,
        input_accept_nlri: None,
        input_add_path: None,
        input_affinity: None,
        input_allow_as: None,
        input_attr_error_handling: None,
        input_filter: Some(session.input_chain()),
        input_filter_communities: None,
        input_filter_ext_communities: None,
        input_filter_large_communities: None,
        input_filter_nlri: None,
        input_filter_unknown: None,
        input_limit_process_routes_ipv_4: None,
        input_limit_process_routes_ipv_6: None,
        instance: AsciiString::from(INSTANCE),
        keepalive_time: None,
        listen: true,
        local_address: Some(IpOrInterface::Ip(session.local)),
        local_port: None,
        local_role: if session.remote_as == asn {
            RoutingBgpConnectionLocalRole::Ibgp
        } else {
            RoutingBgpConnectionLocalRole::Ebgp
        },
        local_ttl: None,
        multihop: false,
        name: session.name.clone(),
        nexthop_choice: None,
        output_add_path: None,
        output_affinity: None,
        output_as_override: None,
        output_default_originate: None,
        output_default_prepend: None,
        output_filter_chain: Some(session.output_chain()),
        output_filter_select: None,
        output_keep_sent_attributes: None,
        output_network: None,
        output_network_blackhole: None,
        output_no_client_to_client_reflection: None,
        output_no_early_cut: None,
        output_redistribute: [
            RoutingRedistribute::Connected,
            RoutingRedistribute::Static,
            RoutingRedistribute::Ospf,
            RoutingRedistribute::Bgp,
        ]
        .into(),
        output_remove_private_as: None,
        remote_address: IpOrInterface::Ip(session.remote),
        remote_allowed_as: None,
        remote_as: Some(session.remote_as),
        remote_port: None,
        remote_ttl: None,
        routing_table: AsciiString::from("main"),
        save_to: None,
        tcp_md_5_key: None,
        templates: BTreeSet::new(),
        use_bfd: false,
        vrf: Some(AsciiString::from("main")),
    }
}
