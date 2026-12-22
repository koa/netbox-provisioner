//! Scope: What the device offers and asks: `/ip/service`, the management proxy's SOCKS and DNS; not
//! the firewall in front (`firewall`).
//!
//! What the device offers and asks: `/ip/service`, the management proxy's `/ip socks` and
//! DNS.
use super::{BaseDeviceDataTarget, firewall, firewall_comment};
use crate::{
    device::ros::warning::{ApiClientsOutside, ApplyWarning},
    topology::access::device::DeviceAccess,
};
use ipnet::IpNet;
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        IpServiceByName, IpServiceCfg, IpSocksAccessAction, IpSocksAccessCfg, IpSocksAuthMethod,
        IpSocksUsersByName, IpSocksUsersCfg, Ipv6NdByInterface, Ipv6NdCfg,
    },
    resource::OWNED_LAST,
};
use std::{
    collections::{BTreeSet, HashSet},
    net::IpAddr,
};

impl BaseDeviceDataTarget {
    /// Makes this device the provisioner's way into the network: `/ip socks` as SOCKS5, only
    /// for this user, since the proxy is reachable from wherever the device is, and with
    /// `api_networks` only from there (A3): an allow for each, then a deny for every other
    /// source, after the rules set up by hand (`OWNED_LAST`). RouterOS lets in a source no
    /// rule names, and judges the rules at the CONNECT, not at the greeting (CHR 7.24.5).
    /// Without `api_networks`, the proxy takes every source, as the API does.
    pub fn setup_management_proxy(&mut self, user: &str, password: &str, api_networks: &[IpNet]) {
        if !api_networks.is_empty() {
            let rule = |action, src_address: Option<&IpNet>, comment: &[&str]| IpSocksAccessCfg {
                action,
                comment: Some(firewall_comment(comment)),
                disabled: false,
                dst_address: None,
                dst_port: None,
                src_address: src_address.map(|net| firewall::ros_address(net.trunc())),
                src_port: None,
            };
            let last = String::from_utf8_lossy(OWNED_LAST);
            self.socks_access = api_networks
                .iter()
                .map(|net| {
                    rule(
                        IpSocksAccessAction::Allow,
                        Some(net),
                        &["provisioner", &net.trunc().to_string()],
                    )
                })
                .chain([rule(
                    IpSocksAccessAction::Deny,
                    None,
                    &[last.trim_end(), "rest"],
                )])
                .collect();
        }
        self.socks.enabled = true;
        self.socks.version = 5;
        self.socks.auth_method = IpSocksAuthMethod::Password;
        self.socks_users.insert(
            user.into(),
            IpSocksUsersByName(IpSocksUsersCfg {
                name: user.into(),
                password: password.into(),
                only_one: false,
                disabled: false,
            }),
        );
    }

    /// `/ip/service`: RouterOS's services as the device has them (`current`), with telnet and ftp
    /// off (A2), www (WebFig) on and, with `api_networks`, the plain API and www only from those. Written as
    /// `address`, which RouterOS 7.24 still takes for `available-from`, unless the device
    /// reports `available-from` already: an open service reports neither.
    pub fn setup_services(&mut self, current: &[IpServiceByName], api_networks: Option<&[IpNet]>) {
        let api_networks = network_list(api_networks);
        self.ip_service = current
            .iter()
            .map(|service| (service.name.clone(), service.data.clone()))
            .collect();
        for (name, service) in &mut self.ip_service {
            let restrict = |service: &mut IpServiceCfg| {
                if let Some(networks) = &api_networks {
                    if service.available_from.is_some() {
                        service.available_from = Some(networks.clone());
                    } else {
                        service.address = Some(networks.clone());
                    }
                }
            };
            match &**name {
                b"telnet" | b"ftp" => service.disabled = true,
                // WebFig over plain HTTP: what's left in the field where Winbox isn't at hand,
                // so on, from the same networks as the API, until the device has a certificate
                // for www-ssl (`use_www_ssl`)
                b"www" => {
                    service.disabled = false;
                    restrict(service);
                }
                b"api" => restrict(service),
                _ => {}
            }
        }
    }

    /// WebFig over HTTPS only (A7), once the device has a certificate of the CA attached to
    /// `www-ssl` (`device::www_certificate`): `www-ssl` on, from `api_networks` like `www` was,
    /// and `www` off. The certificate itself isn't in the model, the diff leaves it.
    pub fn use_www_ssl(&mut self, current: &[IpServiceByName], api_networks: Option<&[IpNet]>) {
        let api_networks = network_list(api_networks);
        let www_ssl = AsciiString::from("www-ssl");
        if let Some(current) = current.iter().find(|service| service.name == www_ssl) {
            let mut service = current.data.clone();
            service.disabled = false;
            if let Some(networks) = api_networks {
                if service.available_from.is_some() {
                    service.available_from = Some(networks);
                } else {
                    service.address = Some(networks);
                }
            }
            self.ip_service.insert(www_ssl, service);
        }
        if let Some(www) = self.ip_service.get_mut(&AsciiString::from("www")) {
            www.disabled = true;
        }
    }

    /// The API restriction of [`Self::setup_services`] only where it locks none of `clients`
    /// (the API's open connections) out: otherwise the API stays as in `current`, with a
    /// warning naming those outside `networks`.
    pub fn keep_api_open_for(
        &mut self,
        current: &[IpServiceByName],
        clients: &[IpAddr],
        networks: &[IpNet],
    ) -> Option<ApplyWarning> {
        let outside = clients
            .iter()
            .filter(|client| !networks.iter().any(|net| net.contains(*client)))
            .map(|client| client.to_string().into())
            .collect::<Vec<Box<str>>>();
        if outside.is_empty() {
            return None;
        }
        let name = AsciiString::from("api");
        if let (Some(target), Some(current)) = (
            self.ip_service.get_mut(&name),
            current.iter().find(|service| service.name == name),
        ) {
            *target = current.data.clone();
        }
        Some(ApplyWarning::ApiClientsOutside(ApiClientsOutside {
            clients: outside.into(),
        }))
    }

    /// DNS of the client networks and of the device itself. The config context's servers
    /// (`dns_servers`) come first, then the routers with internet access of its OSPF network as
    /// the backup (`DeviceAccess::internet_resolvers`): the IPv4 ones by DHCP, the IPv6 ones by
    /// router advertisement (RDNSS, `setup_router_advertisements`), and the device asks them too
    /// (a router with internet access not: two of them asking each other would pass a query
    /// round, it has its uplink's servers). A router with internet access answers DNS
    /// (`allow-remote-requests`) for the others; the perimeter firewall keeps the internet out of
    /// it. One of the context's servers its own (its loopback, router-faesigrund-keller) makes
    /// the device a resolver: it asks the others, not itself, and answers its networks. Without
    /// a context the DHCP networks name the device itself first, so it answers them; one without
    /// a DHCP client learns no DNS server of its own and asks the backup alone.
    pub(super) fn setup_dns(&mut self, device: &DeviceAccess) {
        let context = device.dns_servers();
        let internet = device.has_internet();
        let own = device
            .interfaces()
            .iter()
            .flat_map(|interface| interface.ips())
            .filter_map(|ip| ip.addr())
            .chain(device.loopback_ip().and_then(|ip| ip.addr()))
            .chain(device.loopback_ipv6().map(IpAddr::V6))
            .collect::<HashSet<_>>();
        let backup = if internet {
            Vec::new()
        } else {
            device
                .internet_resolvers()
                .iter()
                .filter(|ip| !own.contains(ip))
                .copied()
                .collect()
        };
        if !context.is_empty() {
            let v4 = device
                .client_dns_servers()
                .iter()
                .filter_map(|ip| match ip {
                    IpAddr::V4(ip) => Some(*ip),
                    IpAddr::V6(_) => None,
                })
                .collect::<Box<[_]>>();
            for network in self.dhcp_v_4_server_network.values_mut() {
                network.0.dns_server = v4.clone();
            }
            let resolver = context.iter().any(|ip| own.contains(ip));
            let mut seen = HashSet::new();
            self.dns.servers = context
                .iter()
                .filter(|ip| !own.contains(ip))
                .chain(&backup)
                .copied()
                .filter(|ip| seen.insert(*ip))
                .collect();
            self.dns.allow_remote_requests = resolver || internet;
            return;
        }
        let resolvers = device.internet_resolvers();
        let had_dhcp_server = !self.dhcp_v_4_server_network.is_empty();
        for network in self.dhcp_v_4_server_network.values_mut() {
            // the device itself first (set with the network), then the backup behind it
            let mut dns_server = network.0.dns_server.to_vec();
            for ip in resolvers.iter() {
                if let IpAddr::V4(ip) = ip
                    && !dns_server.contains(ip)
                {
                    dns_server.push(*ip);
                }
            }
            network.0.dns_server = dns_server.into();
        }
        self.dns.allow_remote_requests = had_dhcp_server || internet;
        let has_uplink = device
            .interfaces()
            .iter()
            .any(|interface| interface.is_enable_dhcp_client());
        if !has_uplink && !internet && (had_dhcp_server || !backup.is_empty()) {
            self.dns.servers = backup.into();
        }
    }
}

impl BaseDeviceDataTarget {
    /// Router advertisements only on the interfaces with a prefix the device announces
    /// (`advertise`, a client network's /64 or one set up by hand), with the IPv6 DNS servers
    /// of the config context (RDNSS). RouterOS's own entry for `all` made every device a
    /// router on every interface: an AP or switch in a WLAN's VXLAN (1og-sw2, ap-klr-solar)
    /// announced itself as a default router to the clients there, where it has no address.
    /// That entry can't be removed (`reuse`: it takes one of the interfaces); without any it
    /// is turned off. Runs again after the hand-made addresses are kept.
    pub(super) fn setup_router_advertisements(&mut self, device: &DeviceAccess) {
        let dns = device
            .client_dns_servers()
            .iter()
            .filter_map(|ip| match ip {
                IpAddr::V6(ip) => Some(*ip),
                IpAddr::V4(_) => None,
            })
            .collect::<Box<[_]>>();
        let interfaces = self
            .ipv_6_address
            .values()
            .filter(|address| address.0.advertise)
            .map(|address| address.0.interface.clone())
            .collect::<BTreeSet<_>>();
        self.ipv_6_nd.clear();
        for interface in interfaces {
            let mut nd = Ipv6NdCfg::new(interface.clone(), false);
            if !dns.is_empty() {
                nd.dns = Some(dns.clone());
                nd.advertise_dns = Some(true);
            }
            self.ipv_6_nd.insert(interface, Ipv6NdByInterface(nd));
        }
        if self.ipv_6_nd.is_empty() {
            self.ipv_6_nd.insert(
                b"all".into(),
                Ipv6NdByInterface(Ipv6NdCfg::new(b"all".into(), true)),
            );
        }
    }
}

/// `api_networks` as RouterOS takes them in `address`/`available-from`; `None` for none.
fn network_list(api_networks: Option<&[IpNet]>) -> Option<AsciiString> {
    api_networks
        .filter(|networks| !networks.is_empty())
        .map(|networks| {
            let list = networks
                .iter()
                .map(|net| net.trunc().to_string())
                .collect::<Vec<_>>();
            AsciiString::from(list.join(",").as_str())
        })
}
