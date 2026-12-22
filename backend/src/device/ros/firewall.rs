//! Scope: The perimeter firewall's rules, the forwards from the internet and the internal
//! firewall's rules; not the routing (`ospf`) nor which networks have an internal firewall
//! (`topology::internal_firewall`).
//!
//! The perimeter firewall (`docs/firewall.md`): the rules on every device with an interface to
//! the internet (NetBox tag `internet`, or `nat`, which needs it), for IPv4 and IPv6 alike,
//! all on `input` and `forward` from the interface list `uplink`. Only what comes from there is
//! filtered: the rest of the network routes as before, without a rule.
//!
//! The rules come first, before those set up by hand; the drop that ends each chain comes after
//! them (`OWNED_LAST`), so what a hand-made rule lets in (router-faesigrund-keller's web servers
//! and VPNs) still gets in.
//!
//! The NetBox services with tag `forward` (`topology::forwards`) open ports through it: an
//! IPv4 one by a port forwarding on its site's router with `nat`, which `forward dstnat` lets
//! in, an IPv6 one by an accept on `forward` before its drop.
//!
//! The internal firewall (`docs/firewall.md#interne-firewall`) at the gateway interface of a
//! network tagged `guest` or `protected`: a guest network's packets in (`in-interface`), a
//! protected network's out (`out-interface`), so the other networks route without a rule.
use super::{
    BaseDeviceDataTarget, NameGenerator, firewall_comment,
    l2::{L2Setup, LogicalInterface},
};
use crate::topology::{
    ServicePort,
    access::{AccessTopology, device::DeviceAccess},
    forwards::PortForward,
    internal_firewall::{Allowed, NetworkFirewall},
};
use ipnet::IpNet;
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        InterfaceListByName, InterfaceListCfg, InterfaceListMemberCfg, IpFirewallFilterAction,
        IpFirewallFilterCfg, IpFirewallFilterCfgBuilder, IpFirewallNatAction, IpFirewallNatCfg,
        Ipv6FirewallFilterAction, Ipv6FirewallFilterCfg, Ipv6FirewallFilterCfgBuilder,
    },
    resource::{DeserializeRosBuilder, OWNED_LAST},
};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv6Addr},
    time::Duration,
};

/// The address lists of the SSH bruteforce protection, each stage adding the source to the
/// next (MikroTik's guide); what reaches the last is dropped.
const SSH_STAGES: [&str; 4] = ["ssh_stage1", "ssh_stage2", "ssh_stage3", "ssh_blacklist"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    V4,
    V6,
}
impl Family {
    fn has(self, address: IpAddr) -> bool {
        matches!(
            (self, address),
            (Family::V4, IpAddr::V4(_)) | (Family::V6, IpAddr::V6(_))
        )
    }
}

/// Where a rule takes its packets from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Through {
    /// in from the internet, the list `uplink` (the perimeter)
    #[default]
    Uplink,
    /// in at an interface (a guest network's gateway)
    In(AsciiString),
    /// out at an interface (a protected network's gateway)
    Out(AsciiString),
    /// wherever it comes from and goes (FastTrack)
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Accept,
    Drop,
    /// past the rules from the next packet on (FastTrack)
    Fasttrack,
    /// the source into the list, for that long; the packet goes on to the next rule
    AddSource(&'static str, Duration),
}

/// One rule of the perimeter or the internal firewall, the same for both families but where
/// it says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Rule {
    /// what it is, in its comment: unique in its chain
    name: Box<str>,
    chain: &'static str,
    /// the drop ending the chain, after the rules of others
    last: bool,
    through: Through,
    action: Option<Action>,
    protocol: Option<&'static str>,
    dst_port: Option<String>,
    connection_state: Option<&'static str>,
    connection_nat_state: Option<&'static str>,
    src_address: Option<IpNet>,
    src_address_list: Option<&'static str>,
    dst_address: Option<IpNet>,
}

/// A rule as `/ip/firewall/filter` or `/ipv6/firewall/filter` takes it, alike but for the
/// types.
macro_rules! filter {
    ($rule:expr, $action:ident, $builder:ident) => {{
        let rule = $rule;
        let (action, address_list, timeout) = match rule.action.unwrap_or(Action::Accept) {
            Action::Accept => ($action::Accept, None, None),
            Action::Drop => ($action::Drop, None, None),
            Action::Fasttrack => ($action::FasttrackConnection, None, None),
            Action::AddSource(list, timeout) => (
                $action::AddSrcToAddressList,
                Some(list.into()),
                Some(timeout),
            ),
        };
        $builder {
            action: Some(action),
            address_list,
            address_list_timeout: timeout,
            chain: Some(rule.chain.into()),
            comment: Some(rule.comment()),
            connection_nat_state: rule.connection_nat_state.map(Into::into),
            connection_state: rule.connection_state.map(Into::into),
            dst_address: rule.dst_address.map(ros_address),
            dst_port: rule.dst_port.as_deref().map(Into::into),
            in_interface: match &rule.through {
                Through::In(interface) => Some(interface.clone()),
                _ => None,
            },
            in_interface_list: (rule.through == Through::Uplink)
                .then(|| UPLINK_LIST.as_slice().into()),
            out_interface: match &rule.through {
                Through::Out(interface) => Some(interface.clone()),
                _ => None,
            },
            protocol: rule.protocol.map(Into::into),
            src_address: rule.src_address.map(ros_address),
            src_address_list: rule.src_address_list.map(Into::into),
            ..Default::default()
        }
        .build()
        .expect("a rule has its chain and action")
    }};
}

impl Rule {
    fn new(chain: &'static str, name: &str, action: Action) -> Self {
        Rule {
            name: name.into(),
            chain,
            action: Some(action),
            ..Default::default()
        }
    }
    fn comment(&self) -> AsciiString {
        let last = String::from_utf8_lossy(OWNED_LAST);
        let last = last.trim_end();
        if self.last {
            firewall_comment(&[last, self.chain, &self.name])
        } else {
            firewall_comment(&[self.chain, &self.name])
        }
    }
    fn v4(&self) -> IpFirewallFilterCfg {
        filter!(self, IpFirewallFilterAction, IpFirewallFilterCfgBuilder)
    }
    fn v6(&self) -> Ipv6FirewallFilterCfg {
        filter!(self, Ipv6FirewallFilterAction, Ipv6FirewallFilterCfgBuilder)
    }
}

/// A network as RouterOS reports it in a rule: an IPv4 host without `/32` (CHR 7.24.5; an
/// IPv6 host keeps its `/128`), in the firewall and in `/ip/socks/access` alike.
pub(super) fn ros_address(net: IpNet) -> AsciiString {
    match net {
        IpNet::V4(v4) if v4.prefix_len() == 32 => v4.addr().to_string(),
        net => net.to_string(),
    }
    .as_str()
    .into()
}

/// The rules of `family` in their order, the SSH stages lasting `stage`, the blacklist
/// `blacklist`.
fn perimeter(family: Family, stage: Duration, blacklist: Duration) -> Vec<Rule> {
    let mut rules = Vec::new();
    for chain in ["input", "forward"] {
        rules.push(Rule {
            connection_state: Some("established,related"),
            ..Rule::new(chain, "established", Action::Accept)
        });
        rules.push(Rule {
            connection_state: Some("invalid"),
            ..Rule::new(chain, "invalid", Action::Drop)
        });
        if chain == "input" {
            let [.., blacklisted] = SSH_STAGES;
            rules.push(Rule {
                src_address_list: Some(blacklisted),
                ..Rule::new(chain, "ssh blacklisted", Action::Drop)
            });
            rules.push(match family {
                Family::V4 => Rule {
                    protocol: Some("icmp"),
                    ..Rule::new(chain, "icmp", Action::Accept)
                },
                // ND and path MTU need it
                Family::V6 => Rule {
                    protocol: Some("icmpv6"),
                    ..Rule::new(chain, "icmpv6", Action::Accept)
                },
            });
            if family == Family::V6 {
                // the answers to the DHCPv6 client of the uplink (prefix delegation)
                rules.push(Rule {
                    protocol: Some("udp"),
                    dst_port: Some("546".into()),
                    src_address: "fe80::/10".parse().ok(),
                    ..Rule::new(chain, "dhcpv6 client", Action::Accept)
                });
            }
            // each new connection puts its source a stage further, the last one on the
            // blacklist: the stages from the end, so one connection takes one step
            for (index, list) in SSH_STAGES.iter().enumerate().rev() {
                let time = if index + 1 == SSH_STAGES.len() {
                    blacklist
                } else {
                    stage
                };
                rules.push(Rule {
                    protocol: Some("tcp"),
                    dst_port: Some("22".into()),
                    connection_state: Some("new"),
                    src_address_list: index.checked_sub(1).map(|before| SSH_STAGES[before]),
                    // the list without `ssh_`: RouterOS's script escapes `_` in a comment
                    ..Rule::new(
                        chain,
                        &format!("ssh {}", list.trim_start_matches("ssh_")),
                        Action::AddSource(list, time),
                    )
                });
            }
            rules.push(Rule {
                protocol: Some("tcp"),
                dst_port: Some("22".into()),
                ..Rule::new(chain, "ssh", Action::Accept)
            });
        }
        if chain == "forward" && family == Family::V4 {
            // what a port forwarding lets in
            rules.push(Rule {
                connection_nat_state: Some("dstnat"),
                ..Rule::new(chain, "dstnat", Action::Accept)
            });
        }
        rules.push(Rule {
            last: true,
            ..Rule::new(chain, "drop", Action::Drop)
        });
    }
    rules
}

/// The IPv6 rules opening `port` of `address` from the internet (a service with `forward`),
/// each once.
fn openings(openings: &BTreeSet<(Ipv6Addr, ServicePort)>) -> Vec<Rule> {
    openings
        .iter()
        .map(|(address, port)| Rule {
            protocol: Some(port.protocol.name()),
            dst_port: Some(port.port.to_string()),
            dst_address: Some(IpNet::from(std::net::IpAddr::V6(*address))),
            ..Rule::new("forward", &format!("{address} {port}"), Action::Accept)
        })
        .collect()
}

/// The rules of the internal firewall of `family` at `interface`, the gateway of a network with
/// `firewall`. A guest reaches the `dns` servers too and nothing `inside` but what is let
/// through; of the router only DHCP, DNS and ICMP.
fn internal(
    family: Family,
    interface: &AsciiString,
    firewall: &NetworkFirewall,
    dns: &[IpAddr],
    inside: &[IpNet],
) -> Vec<Rule> {
    // RouterOS's script escapes `_` in a comment
    let name = interface.to_string().replace('_', "-");
    let of_family = |net: &&IpNet| family.has(net.addr());
    let mut rules = Vec::new();
    if let Some(guest) = &firewall.guest {
        let through = Through::In(interface.clone());
        let input = |what: &str, action| Rule {
            through: through.clone(),
            ..Rule::new("input", &format!("guest {name} {what}"), action)
        };
        rules.push(Rule {
            connection_state: Some("established,related"),
            ..input("established", Action::Accept)
        });
        if family == Family::V4 {
            rules.push(Rule {
                protocol: Some("udp"),
                dst_port: Some("67".into()),
                ..input("dhcp", Action::Accept)
            });
        }
        for protocol in ["udp", "tcp"] {
            rules.push(Rule {
                protocol: Some(protocol),
                dst_port: Some("53".into()),
                ..input(&format!("dns {protocol}"), Action::Accept)
            });
        }
        let icmp = match family {
            Family::V4 => "icmp",
            Family::V6 => "icmpv6",
        };
        rules.push(Rule {
            protocol: Some(icmp),
            ..input(icmp, Action::Accept)
        });
        rules.push(input("drop", Action::Drop));
        let dns = dns
            .iter()
            .flat_map(|&address| {
                ["udp/53", "tcp/53"].map(|port| (address, port.parse().expect("a port")))
            })
            .collect::<Vec<_>>();
        rules.extend(accepted(
            family,
            &format!("guest {name}"),
            &through,
            guest,
            &dns,
        ));
        for net in inside.iter().filter(of_family) {
            rules.push(Rule {
                dst_address: Some(*net),
                through: through.clone(),
                ..Rule::new(
                    "forward",
                    &format!("guest {name} inside {net}"),
                    Action::Drop,
                )
            });
        }
    }
    if let Some(protected) = &firewall.protected {
        let through = Through::Out(interface.clone());
        let side = format!("protected {name}");
        rules.extend(accepted(family, &side, &through, protected, &[]));
        rules.push(Rule {
            through,
            ..Rule::new("forward", &format!("protected {name} drop"), Action::Drop)
        });
    }
    rules
}

/// The rules of `family` accepting what one side of a network's firewall lets through
/// (`allowed`, and the ports `extra`), at `through`, their comments starting with `side`.
fn accepted(
    family: Family,
    side: &str,
    through: &Through,
    allowed: &Allowed,
    extra: &[(IpAddr, ServicePort)],
) -> Vec<Rule> {
    let mut rules = vec![Rule {
        connection_state: Some("established,related"),
        through: through.clone(),
        ..Rule::new("forward", &format!("{side} established"), Action::Accept)
    }];
    for net in allowed.networks.iter().filter(|net| family.has(net.addr())) {
        let (src_address, dst_address) = match through {
            Through::Out(_) => (Some(*net), None),
            _ => (None, Some(*net)),
        };
        rules.push(Rule {
            src_address,
            dst_address,
            through: through.clone(),
            ..Rule::new("forward", &format!("{side} {net}"), Action::Accept)
        });
    }
    let ports = allowed
        .ports
        .iter()
        .map(|open| (open.address, open.port))
        .chain(extra.iter().copied())
        .filter(|(address, _)| family.has(*address))
        .collect::<BTreeSet<_>>();
    for (address, port) in ports {
        rules.push(Rule {
            protocol: Some(port.protocol.name()),
            dst_port: Some(port.port.to_string()),
            dst_address: Some(IpNet::from(address)),
            through: through.clone(),
            ..Rule::new(
                "forward",
                &format!("{side} {address} {port}"),
                Action::Accept,
            )
        });
    }
    rules
}

/// The port forwarding of `forward`: the same port outside as inside (Z3).
fn dstnat(forward: &PortForward) -> IpFirewallNatCfg {
    IpFirewallNatCfg {
        action: IpFirewallNatAction::DstNat,
        chain: b"dstnat".into(),
        comment: Some(firewall_comment(&[
            "dstnat",
            &forward.address.to_string(),
            &forward.port.to_string(),
        ])),
        disabled: false,
        dst_address: None,
        dst_port: Some(forward.port.port.to_string().as_str().into()),
        in_interface: None,
        in_interface_list: Some(UPLINK_LIST.as_slice().into()),
        jump_target: None,
        out_interface: None,
        out_interface_list: None,
        protocol: Some(forward.port.protocol.name().into()),
        src_address: None,
        to_addresses: Some(forward.address.to_string().as_str().into()),
        to_ports: None,
    }
}

/// The rules letting the WireGuard tunnels of `device` in from the internet (C22, E51): UDP
/// at each `tunnel_id` it listens at, once per port, for IPv4 and IPv6 alike. Every end gets
/// it, not only one the other connects to: WireGuard answers nothing without the peer's key,
/// and either end may start a handshake. A `disabled` tunnel's interface is off, its port
/// stays closed.
fn wireguard_ports(device: &DeviceAccess) -> Vec<Rule> {
    super::wireguard::ends_at(device)
        .iter()
        .filter(|end| !end.disabled)
        .filter_map(|end| end.port)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|port| Rule {
            protocol: Some("udp"),
            dst_port: Some(port.to_string()),
            ..Rule::new("input", &format!("wireguard {port}"), Action::Accept)
        })
        .collect()
}

/// The rules letting the GRE tunnels of `device` in from the internet (C22), IPv6 only like
/// GRE6: GRE from the other end's `outside_ip`, with IPsec also IKE (UDP 500, 4500) and ESP
/// from there. Decrypted, GRE comes in from the same address; the policy (`level=require`)
/// drops GRE from there that came in the clear. A `disabled` tunnel stays closed.
fn gre_rules(device: &DeviceAccess) -> Vec<Rule> {
    let mut rules = Vec::new();
    for end in super::ipsec::ends_at(device)
        .iter()
        .filter(|end| !end.disabled)
    {
        let Some(remote) = end.remote else {
            continue;
        };
        let from = Some(IpNet::from(IpAddr::V6(remote)));
        if end.ipsec.is_some() {
            rules.push(Rule {
                protocol: Some("udp"),
                dst_port: Some("500,4500".into()),
                src_address: from,
                ..Rule::new("input", &format!("ike {remote}"), Action::Accept)
            });
            rules.push(Rule {
                protocol: Some("ipsec-esp"),
                src_address: from,
                ..Rule::new("input", &format!("esp {remote}"), Action::Accept)
            });
        }
        rules.push(Rule {
            protocol: Some("gre"),
            src_address: from,
            ..Rule::new("input", &format!("gre {remote}"), Action::Accept)
        });
    }
    // two tunnels to the same address need its rules once
    let mut seen = BTreeSet::new();
    rules.retain(|rule| seen.insert(rule.name.clone()));
    rules
}

/// The rules letting the provisioner in from `networks` (its `api_networks`), each of
/// `family`'s.
fn provisioner(family: Family, networks: &[IpNet]) -> Vec<Rule> {
    networks
        .iter()
        .filter(|net| family.has(net.addr()))
        .map(|net| Rule {
            src_address: Some(*net),
            ..Rule::new("input", &format!("provisioner {net}"), Action::Accept)
        })
        .collect()
}

impl BaseDeviceDataTarget {
    /// The perimeter firewall, where the device has an interface to the internet (the list
    /// `uplink`, `add_to_uplinks`).
    pub(super) fn setup_perimeter(&mut self, device: &DeviceAccess) {
        if !self.has_uplinks() {
            return;
        }
        let (stage, blacklist) = (device.ssh_stage_time(), device.ssh_blacklist_time());
        let forwards = device.topology().forwards();
        let tunnels = wireguard_ports(device);
        // before the drop ending `input`, the first chain
        let before_drop = |rules: &mut Vec<Rule>| {
            let drop = rules
                .iter()
                .position(|rule| rule.last)
                .unwrap_or(rules.len());
            rules.splice(drop..drop, tunnels.iter().cloned());
        };
        let mut v4 = perimeter(Family::V4, stage, blacklist);
        before_drop(&mut v4);
        self.ip_firewall_filter.extend(v4.iter().map(Rule::v4));
        let mut v6 = perimeter(Family::V6, stage, blacklist);
        before_drop(&mut v6);
        let drop = v6.iter().position(|rule| rule.last).unwrap_or(v6.len());
        v6.splice(drop..drop, gre_rules(device));
        let open = forwards
            .openings
            .iter()
            .map(|opening| (opening.address, opening.port))
            .collect();
        let drop = v6.iter().rposition(|rule| rule.last).unwrap_or(v6.len());
        v6.splice(drop..drop, openings(&open));
        self.ipv_6_firewall_filter.extend(v6.iter().map(Rule::v6));
        if let Some(on_device) = forwards.dstnat.get(&device.id()) {
            self.ip_firewall_nat.extend(on_device.iter().map(dstnat));
        }
    }
    /// The internal firewall at each gateway of a network tagged `guest` or `protected`, but
    /// one with `ospf`: a router is reached there, which the rules would cut off (finding
    /// `InternalFirewallOnOspf`). Such a device fasttracks what is established, first of all:
    /// the rules let it through anyway, and they doubled a hEX's load without (lab-hex, about
    /// 230 Mbit/s: 19 % CPU without rules, 48 % with, 20 % with FastTrack). FastTrack passes
    /// the rules, mangle and queues set up by hand on the device too.
    pub(super) fn setup_internal_firewall<N: NameGenerator>(
        &mut self,
        device: &DeviceAccess,
        l2: &L2Setup<N>,
    ) {
        let topology = device.topology();
        let mut inside = None;
        for logical in l2.logical_interfaces() {
            let Some(firewall) = gateway_firewall(device, &logical) else {
                continue;
            };
            let inside = inside.get_or_insert_with(|| topology.inside());
            // what the guests are told, backup included, is let through
            let dns = device.client_dns_servers();
            let dns = &dns[..];
            self.ip_firewall_filter.extend(
                internal(Family::V4, logical.if_name, &firewall, dns, inside)
                    .iter()
                    .map(Rule::v4),
            );
            self.ipv_6_firewall_filter.extend(
                internal(Family::V6, logical.if_name, &firewall, dns, inside)
                    .iter()
                    .map(Rule::v6),
            );
        }
        if inside.is_some() {
            let fasttrack = Rule {
                connection_state: Some("established,related"),
                through: Through::Any,
                ..Rule::new("forward", "fasttrack", Action::Fasttrack)
            };
            self.ip_firewall_filter.insert(0, fasttrack.v4());
            self.ipv_6_firewall_filter.insert(0, fasttrack.v6());
        }
    }
    /// Lets the provisioner in from `networks` (`api_networks`) through the perimeter, before
    /// the SSH stages: its uploads and logins never count there. Without them it reaches a
    /// device from the internet only by SSH, and an apply would cut its API off, which the
    /// fallback takes back.
    pub fn allow_provisioner(&mut self, networks: &[IpNet]) {
        if !self.has_uplinks() {
            return;
        }
        let invalid = Some(Rule::new("input", "invalid", Action::Drop).comment());
        if let Some(at) = self
            .ip_firewall_filter
            .iter()
            .position(|rule| rule.comment == invalid)
        {
            let rules = provisioner(Family::V4, networks);
            self.ip_firewall_filter
                .splice(at + 1..at + 1, rules.iter().map(Rule::v4));
        }
        if let Some(at) = self
            .ipv_6_firewall_filter
            .iter()
            .position(|rule| rule.comment == invalid)
        {
            let rules = provisioner(Family::V6, networks);
            self.ipv_6_firewall_filter
                .splice(at + 1..at + 1, rules.iter().map(Rule::v6));
        }
    }
    fn has_uplinks(&self) -> bool {
        self.interface_list_member
            .keys()
            .any(|(_, list)| *list.0 == *UPLINK_LIST)
    }
}

/// The internal firewall `logical` is the gateway of, none at one with `ospf`: a router is
/// reached there, which the rules would cut off (finding `InternalFirewallOnOspf`).
pub(super) fn gateway_firewall(
    device: &DeviceAccess,
    logical: &LogicalInterface,
) -> Option<NetworkFirewall> {
    if logical.use_ospf {
        return None;
    }
    let prefixes = logical
        .addresses
        .iter()
        .filter_map(|address| Some(address.prefix()?.id()))
        .collect::<Vec<_>>();
    device.topology().network_firewall(&prefixes)
}

/// The interface list of the `nat` uplinks: firewall rules set up by hand refer to it
/// (router-faesigrund-keller's IPv6 filter rejects what comes in there).
pub(super) const UPLINK_LIST: &[u8; 6] = b"uplink";

impl BaseDeviceDataTarget {
    /// Puts the uplink `if_name` (NetBox tag `internet` or `nat`) in the list `uplink`, which
    /// the perimeter firewall guards.
    pub(super) fn add_to_uplinks(&mut self, if_name: &AsciiString) {
        let list = AsciiString::from(UPLINK_LIST);
        self.interface_list.entry(list.clone()).or_insert_with(|| {
            InterfaceListByName(InterfaceListCfg {
                comment: Some(b"interfaces to the internet: perimeter firewall".into()),
                exclude: Default::default(),
                include: Default::default(),
                name: list.clone(),
            })
        });
        self.interface_list_member.insert(
            (if_name.clone(), list.clone()),
            InterfaceListMemberCfg {
                comment: None,
                disabled: false,
                interface: if_name.clone(),
                list,
            },
        );
    }
    /// Masquerades what leaves through the uplink `if_name` (NetBox tag `nat`).
    pub(super) fn masquerade(&mut self, if_name: &AsciiString) {
        self.ip_firewall_nat.push(IpFirewallNatCfg {
            action: IpFirewallNatAction::Masquerade,
            chain: b"srcnat".into(),
            comment: Some(firewall_comment(&["masquerade", &if_name.to_string()])),
            disabled: false,
            dst_address: None,
            dst_port: None,
            in_interface: None,
            in_interface_list: None,
            jump_target: None,
            out_interface: Some(if_name.clone()),
            out_interface_list: None,
            protocol: None,
            src_address: None,
            to_addresses: None,
            to_ports: None,
        });
    }
}
