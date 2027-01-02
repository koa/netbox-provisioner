//! Scope: The topology in memory: its records, their ids and the holder that keeps it current; not
//! reading it from NetBox (`fetch`) nor what is derived from it (the submodules).
use crate::{
    netbox::{NetboxError, fetch_topology::FetchTopology},
    topology::fetch::build_topology,
};
use access::device::DeviceAccess;
use async_graphql::{Interface, SimpleObject, Union};
use ipnet::IpNet;
use log::{error, info};
use mikrotik_model::ascii::AsciiString;
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::{Display, Formatter},
    hash::Hash,
    net::IpAddr,
    str::FromStr,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{sync::Mutex, time::Instant};

pub mod access;
pub mod builder;
pub mod directory;
pub mod dns;
pub mod fetch;
pub mod findings;
pub mod forwards;
mod graphql;
pub mod interfaces;
pub mod internal_firewall;
pub mod management;
pub mod natural;
pub mod objects;
pub mod ownership;
#[cfg(test)]
pub(crate) mod test;
pub mod vlan_domain;

#[derive(Debug, Default, Clone)]
pub struct TopologyHolder {
    data: Arc<Mutex<Option<Arc<Topology>>>>,
    /// held while NetBox is read: who finds the topology old while it is, waits for that
    /// reading instead of starting another
    fetching: Arc<Mutex<()>>,
    /// a topology given once, never read from NetBox: the tests' (`From<TopologyBuilder>`),
    /// which went out of date after 10 s like a fetched one and read NetBox without a
    /// `config.yaml`
    fixed: bool,
}

impl TopologyHolder {
    pub async fn fetch(&self) -> Result<(), NetboxError> {
        let data_ref = self.data.clone();
        match build_topology().await {
            Ok(value) => {
                let value = Arc::new(value);
                let before = data_ref.lock().await.replace(value.clone());
                // what is shown from it may differ: subscriptions show it again
                let changed = before.map(|before| before.changed_parts(&value));
                if changed.as_ref().is_none_or(|parts| !parts.is_empty()) {
                    if let Some(parts) = &changed {
                        info!("Topology changed in NetBox: {}", parts.join(", "));
                    }
                    // what is worked out from it is worked out anew on each use
                    crate::facts::announce(crate::facts::Change::Topology);
                }
                Ok(())
            }
            Err(err) => Err(err),
        }
    }
    /// Reads NetBox now, unless a reading is going on: that one is the answer then, begun after
    /// the change that asks for this (the webhook's, `netbox_refresh`).
    pub async fn fetch_now(&self) -> Result<(), NetboxError> {
        if self.fixed {
            return Ok(());
        }
        if let Ok(_fetching) = self.fetching.try_lock() {
            return self.fetch().await;
        }
        // one is going on, perhaps begun before the change: wait for it, then read again
        let _waited = self.fetching.lock().await;
        self.fetch().await
    }
    /// The topology as fetched last, fetched again first if it is older than 10 s.
    async fn load(&self) -> Option<Arc<Topology>> {
        let outdated = || async {
            let guard = self.data.lock().await;
            if let Some(data) = &*guard {
                let duration = data.fetch_time.elapsed();
                duration > Duration::from_secs(10)
            } else {
                true
            }
        };
        if !self.fixed
            && outdated().await
            && let _fetching = self.fetching.lock().await
            && outdated().await
        {
            info!("Fetch Topology");
            if let Err(e) = self.fetch().await {
                error!("Cannot fetch topology data: {e}");
            }
            info!("Topology fetched");
        }
        self.data.lock().await.clone()
    }

    /// The topology as fetched last (again if it is old), `None` when NetBox couldn't be read.
    /// Within a GraphQL operation the one it got first (`operation::topology`): every resolver
    /// works on the same, read from NetBox at most once, however long the operation takes.
    pub async fn current(&self) -> Option<Arc<Topology>> {
        crate::operation::topology(Arc::as_ptr(&self.data) as usize, self.load()).await
    }
    pub async fn devices(&self) -> Box<[DeviceAccess]> {
        if let Some(device) = self.current().await {
            device.list_devices().collect()
        } else {
            Box::default()
        }
    }
    pub async fn devices_by_id(&self, id: DeviceId) -> Option<DeviceAccess> {
        if let Some(topo) = self.current().await {
            topo.get_device_by_id(&id)
        } else {
            None
        }
    }
    pub async fn site(&self, id: SiteId) -> Option<access::site::SiteAccess> {
        let topo = self.current().await?;
        topo.sites
            .contains_key(&id)
            .then(|| <access::site::SiteAccess as access::AccessTopology>::create(topo.clone(), id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    fetch_time: Instant,
    devices: HashMap<DeviceId, Device>,
    sites: HashMap<SiteId, SiteData>,
    interfaces: HashMap<InterfaceId, Interface>,
    front_ports: HashMap<FrontPortId, FrontPort>,
    rear_ports: HashMap<RearPortId, RearPort>,
    circuit_terminations: HashMap<CircuitTerminationId, CircuitTermination>,
    cables: HashMap<CableId, Cable>,
    vxlans: HashMap<VxlanId, VxlanData>,
    wlan_groups: HashMap<WlanGroupId, WlanGroupData>,
    /// the names of the groups without a `controller`, left out of `wlan_groups`: their APs
    /// are a finding (`WlanGroupWithoutController`)
    wlan_groups_without_controller: HashMap<WlanGroupId, Box<str>>,
    wlans: HashMap<WlanId, WlanData>,
    vlan_groups: HashMap<VlanGroupId, VlanGroupData>,
    vlans: HashMap<VlanId, VlanData>,
    ip_addresses: HashMap<IpAddressId, IpAddressData>,
    ip_prefixes: HashMap<IpPrefixId, IpPrefixData>,
    ip_ranges: HashMap<IpRangeId, IpRangeData>,
    ip_range_idx: HashMap<IpNet, Box<[IpRangeId]>>,
    /// the NetBox services with tag `forward`, `guest` or `protected` (`forwards`,
    /// `internal_firewall`)
    services: HashMap<ServiceId, ServiceData>,
    /// NetBox's tunnels, the VPNs between the sites (C22, `docs/vpn.md`)
    tunnels: HashMap<TunnelId, TunnelData>,
    /// NetBox's aggregates: the own address space
    aggregates: Box<[IpNet]>,
    /// the NetBox owners of devices, ports and VLANs, the residents (`ownership`)
    owners: HashMap<OwnerId, OwnerData>,
    /// NetBox's locations (rooms, flats, floors) by id
    locations: BTreeMap<LocationId, LocationData>,
    /// the names of the regions and site groups of the sites and prefixes' scopes
    regions: BTreeMap<RegionId, Box<str>>,
    site_groups: BTreeMap<SiteGroupId, Box<str>>,
    /// `findings::collect`, computed when the topology is built (`Topology::with_findings`)
    findings: Box<[findings::Finding]>,
    /// the NetBox response it is built from, which a helper's plan is tried on
    /// (`helper::preview`); none in tests built from parts
    source: Option<Source>,
    /// how many steps of plans its ids hold, for a helper's preview (`helper::plan::ObjectId`);
    /// none for NetBox's
    planned: usize,
    /// the management proxy's device (`management_proxy.device` of the config), a management
    /// root (`topology::management`); given when built, the findings need it
    management_proxy: Option<Box<str>>,
}

/// A prefix of NetBox ([`Topology::pool_prefixes`], [`Topology::customer_parents`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PrefixRef {
    pub id: IpPrefixId,
    pub net: IpNet,
}

impl Topology {
    /// NetBox's aggregates: the own address space, what OSPF may announce outward.
    pub fn aggregates(&self) -> &[IpNet] {
        &self.aggregates
    }
    /// NetBox's tunnels (C22).
    pub fn tunnels(&self) -> &HashMap<TunnelId, TunnelData> {
        &self.tunnels
    }
    /// What it holds differently from `other`, read at another time (or from another
    /// response): none if the same.
    fn changed_parts(&self, other: &Topology) -> Vec<&'static str> {
        let Topology {
            fetch_time: _,
            devices,
            sites,
            interfaces,
            front_ports,
            rear_ports,
            circuit_terminations,
            cables,
            vxlans,
            wlan_groups,
            wlan_groups_without_controller,
            wlans,
            vlan_groups,
            vlans,
            ip_addresses,
            ip_prefixes,
            ip_ranges,
            ip_range_idx,
            services,
            tunnels,
            aggregates,
            owners,
            locations,
            regions,
            site_groups,
            findings,
            source: _,
            planned: _,
            management_proxy: _,
        } = self;
        [
            ("devices", *devices == other.devices),
            ("sites", *sites == other.sites),
            ("interfaces", *interfaces == other.interfaces),
            ("front_ports", *front_ports == other.front_ports),
            ("rear_ports", *rear_ports == other.rear_ports),
            (
                "circuit_terminations",
                *circuit_terminations == other.circuit_terminations,
            ),
            ("cables", *cables == other.cables),
            ("vxlans", *vxlans == other.vxlans),
            ("wlan_groups", *wlan_groups == other.wlan_groups),
            (
                "wlan_groups_without_controller",
                *wlan_groups_without_controller == other.wlan_groups_without_controller,
            ),
            ("wlans", *wlans == other.wlans),
            ("vlan_groups", *vlan_groups == other.vlan_groups),
            ("vlans", *vlans == other.vlans),
            ("ip_addresses", *ip_addresses == other.ip_addresses),
            ("ip_prefixes", *ip_prefixes == other.ip_prefixes),
            ("ip_ranges", *ip_ranges == other.ip_ranges),
            ("ip_range_idx", *ip_range_idx == other.ip_range_idx),
            ("services", *services == other.services),
            ("tunnels", *tunnels == other.tunnels),
            ("aggregates", *aggregates == other.aggregates),
            ("owners", *owners == other.owners),
            ("locations", *locations == other.locations),
            ("regions", *regions == other.regions),
            ("site_groups", *site_groups == other.site_groups),
            ("findings", *findings == other.findings),
        ]
        .into_iter()
        .filter(|(_, same)| !same)
        .map(|(part, _)| part)
        .collect()
    }
}

/// A NetBox location: a room, a flat, a floor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationData {
    /// its name and the names of the ones it is in, the outermost first
    pub path: Box<[Box<str>]>,
    pub site: Option<SiteId>,
}

/// The NetBox response a topology is built from: compared by identity and not printed, it is
/// the whole of NetBox.
#[derive(Clone)]
pub struct Source(pub Arc<FetchTopology>);
impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Source {}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("Source")
    }
}

impl Topology {
    /// The hosts of the IP addresses NetBox has in `net`.
    pub(crate) fn addresses_in(&self, net: IpNet) -> Vec<std::net::IpAddr> {
        self.ip_addresses
            .values()
            .map(|address| address.ip.addr())
            .filter(|host| net.contains(host))
            .collect()
    }
    /// The IP address NetBox has under `id`.
    pub(crate) fn ip_address(&self, id: IpAddressId) -> Option<&IpAddressData> {
        self.ip_addresses.get(&id)
    }
    /// The IP address NetBox has with the host `host`, of any length.
    pub(crate) fn ip_address_with_host(&self, host: std::net::IpAddr) -> Option<&IpAddressData> {
        self.ip_addresses
            .values()
            .find(|address| address.ip.addr() == host)
    }
    /// The smallest prefix NetBox has that holds `net`, `net` itself included.
    pub(crate) fn smallest_prefix_holding(&self, net: IpNet) -> Option<&IpPrefixData> {
        self.ip_prefixes
            .values()
            .filter(|prefix| prefix.prefix.contains(&net))
            .max_by_key(|prefix| prefix.prefix.prefix_len())
    }
    /// The prefixes of `pool` for IPv6 or IPv4 at every site, ascending: what is in a pool.
    /// A helper handing out takes [`Self::pool_prefixes_for`] its devices' sites.
    pub(crate) fn pool_prefixes(&self, pool: PrefixPool, v6: bool) -> Vec<PrefixRef> {
        let mut prefixes = self
            .ip_prefixes
            .iter()
            .filter(|(_, prefix)| {
                prefix.pool == Some(pool) && matches!(prefix.prefix, IpNet::V6(_)) == v6
            })
            .map(|(id, prefix)| PrefixRef {
                id: *id,
                net: prefix.prefix,
            })
            .collect::<Vec<_>>();
        prefixes.sort_by_key(|prefix| (prefix.net.network(), prefix.net.prefix_len()));
        prefixes
    }
    /// The prefixes of `pool` a helper takes from for devices at `sites`, in the order they
    /// are filled: those whose scope ([`Self::scope_of_prefix`], own or inherited, as from an
    /// aggregate's prefix for the site) covers one of the sites, a site's or location's before
    /// a site group's or region's, else those without a scope; never those of other sites
    /// only. A site with an internet connection of its own has its own IPv6 pools, as its
    /// addresses must come from its provider's space (`docs/config-helper.md`, Pools).
    pub(crate) fn pool_prefixes_for(
        &self,
        pool: PrefixPool,
        v6: bool,
        sites: &[SiteId],
    ) -> Vec<PrefixRef> {
        let all = self.pool_prefixes(pool, v6);
        let mut own = all
            .iter()
            .filter_map(|prefix| {
                let scope = self.scope_of_prefix(prefix.id)?;
                let covers = sites.iter().any(|site| self.scope_covers(scope, *site));
                let wide = matches!(scope, Scope::Region(_) | Scope::SiteGroup(_));
                covers.then_some((wide, *prefix))
            })
            .collect::<Vec<_>>();
        if !own.is_empty() {
            // stable: by address within each
            own.sort_by_key(|(wide, _)| *wide);
            return own.into_iter().map(|(_, prefix)| prefix).collect();
        }
        all.into_iter()
            .filter(|prefix| self.scope_of_prefix(prefix.id).is_none())
            .collect()
    }
    /// The scope of a prefix, or of the nearest one above it that has one.
    pub(crate) fn scope_of_prefix(&self, prefix: IpPrefixId) -> Option<&Scope> {
        let mut prefix = Some(prefix);
        while let Some(data) = prefix.and_then(|id| self.ip_prefixes.get(&id)) {
            if data.scope.is_some() {
                return data.scope.as_ref();
            }
            prefix = data.parent;
        }
        None
    }
    /// Whether `scope` covers `site`: it is the site, a location of it, its region or one
    /// above, its site group or one above.
    pub(crate) fn scope_covers(&self, scope: &Scope, site: SiteId) -> bool {
        match scope {
            Scope::Site(scoped) => *scoped == site,
            Scope::Location(location) => self
                .locations
                .get(location)
                .is_some_and(|location| location.site == Some(site)),
            Scope::Region(region) => self
                .sites
                .get(&site)
                .is_some_and(|data| data.regions.contains(region)),
            Scope::SiteGroup(group) => self
                .sites
                .get(&site)
                .is_some_and(|data| data.groups.contains(group)),
        }
    }
    /// The site of a prefix, or of the nearest one above it that has one (a customer network is
    /// scoped to its site's prefix).
    pub(crate) fn site_of_prefix(&self, mut prefix: Option<IpPrefixId>) -> Option<SiteId> {
        while let Some(data) = prefix.and_then(|id| self.ip_prefixes.get(&id)) {
            if data.site().is_some() {
                return data.site();
            }
            prefix = data.parent;
        }
        None
    }
    /// The prefixes scoped to `site` that can hold networks, IPv4 or IPv6 (`v6`): no pool's,
    /// none that is a network itself (with an address of its own length), by address.
    pub(crate) fn customer_parents(&self, site: SiteId, v6: bool) -> Vec<PrefixRef> {
        let mut prefixes = self
            .ip_prefixes
            .iter()
            .filter(|(_, prefix)| {
                prefix.site() == Some(site)
                    && prefix.pool.is_none()
                    && prefix.addresses.is_empty()
                    && matches!(prefix.prefix, IpNet::V6(_)) == v6
            })
            .map(|(id, prefix)| PrefixRef {
                id: *id,
                net: prefix.prefix,
            })
            .collect::<Vec<_>>();
        prefixes.sort_by_key(|prefix| (prefix.net.network(), prefix.net.prefix_len()));
        prefixes
    }
    /// The prefixes in a BGP group, each with its groups and those of the prefixes holding it
    /// (`device::ros::bgp`), by address.
    pub(crate) fn bgp_prefixes(&self) -> Vec<BgpPrefix> {
        let grouped = self
            .ip_prefixes
            .values()
            .filter(|prefix| !prefix.bgp_groups.is_empty())
            .collect::<Vec<_>>();
        let mut prefixes = self
            .ip_prefixes
            .values()
            .filter_map(|prefix| {
                let groups = grouped
                    .iter()
                    .filter(|holding| holding.prefix.contains(&prefix.prefix))
                    .flat_map(|holding| holding.bgp_groups.iter().cloned())
                    .collect::<std::collections::BTreeSet<_>>();
                (!groups.is_empty()).then_some(BgpPrefix {
                    net: prefix.prefix,
                    site: prefix.site(),
                    own_groups: !prefix.bgp_groups.is_empty(),
                    groups,
                })
            })
            .collect::<Vec<_>>();
        prefixes.sort_by_key(|prefix| (prefix.net.network(), prefix.net.prefix_len()));
        prefixes
    }
    /// The prefixes scoped to `site`, by address.
    pub(crate) fn site_prefixes(&self, site: SiteId) -> Vec<IpNet> {
        let mut prefixes = self
            .ip_prefixes
            .values()
            .filter(|prefix| prefix.site() == Some(site))
            .map(|prefix| prefix.prefix)
            .collect::<Vec<_>>();
        prefixes.sort_by_key(|net| (net.network(), net.prefix_len()));
        prefixes
    }
    pub(crate) fn prefix_data(&self, id: IpPrefixId) -> Option<&IpPrefixData> {
        self.ip_prefixes.get(&id)
    }
    /// This topology built again from its NetBox response after `change` (the JSON of
    /// `FetchTopology`): what NetBox will be after a helper's plan. `None` for a topology not
    /// built from a response (tests built from parts).
    /// The management proxy's device, a management root (`topology::management`).
    pub fn management_proxy(&self) -> Option<&str> {
        self.management_proxy.as_deref()
    }
    /// NetBox's locations (rooms, flats, floors) by id.
    pub fn locations(&self) -> &BTreeMap<LocationId, LocationData> {
        &self.locations
    }
    /// It with `change` made to the NetBox response it is built from, holding the ids of
    /// `planned` steps of plans then (`planned`).
    pub(crate) fn rebuilt_with(
        &self,
        planned: usize,
        change: impl FnOnce(&mut serde_json::Value),
    ) -> Option<Result<Topology, serde_json::Error>> {
        let source = self.source.as_ref()?;
        Some((|| {
            let mut json = serde_json::to_value(&*source.0)?;
            change(&mut json);
            let data: FetchTopology = serde_json::from_value(json)?;
            Ok(Topology {
                planned,
                ..fetch::build_topology_from(data, Instant::now(), self.management_proxy.clone())
            })
        })())
    }
    /// How many steps of plans its ids hold: the preview of a plan with that many steps
    /// (`helper::plan::ObjectId`), none for NetBox as it is.
    pub(crate) fn planned(&self) -> usize {
        self.planned
    }

    /// Whether a plan this topology is the preview of hands out `net` already: a prefix it
    /// creates overlapping it, or an address it creates in it. NetBox's free lists
    /// (`available-ips`, `available-prefixes`) don't know them, so a helper planned after
    /// another one (`helper::sequence`) passes them over, or both would take the same.
    pub(crate) fn planned_in(&self, net: IpNet) -> bool {
        let is_planned = |id: u32| u32::MAX - id < self.planned as u32;
        self.ip_prefixes.iter().any(|(id, prefix)| {
            is_planned(id.0) && (prefix.prefix.contains(&net) || net.contains(&prefix.prefix))
        }) || self
            .ip_addresses
            .iter()
            .any(|(id, address)| is_planned(id.0) && net.contains(&address.ip.addr()))
    }

    /// Whether `device` is an AP of a Wireless LAN Group whose radios NetBox has as `wlanN`
    /// (`/interface/wireless`): such a radio can only be a CAP of the legacy CAPsMAN
    /// (`/caps-man`), which forwards the clients' traffic to the controller, so the AP needs
    /// neither the WLANs' VLANs nor their VXLAN. A CAP with `wifiN` radios, or without
    /// radios in NetBox, is one of the `/interface/wifi` CAPsMAN.
    pub fn is_legacy_cap(&self, device: DeviceId) -> bool {
        self.devices
            .get(&device)
            .is_some_and(|data| data.wlan_ap_of.is_some())
            && self.interfaces.values().any(|interface| {
                interface.device == device
                    && matches!(interface.external, Some(PhysicalPortId::Wlan(_)))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Device {
    pub name: Box<str>,
    pub site: Option<SiteId>,
    /// the names of its NetBox location and the ones it is in, the outermost first (a
    /// floor, a flat, a room); empty without one
    pub location: Box<[Box<str>]>,
    /// the NetBox id of its location
    pub location_id: Option<LocationId>,
    pub ports: HashSet<CablePort>,
    pub primary_ip: Option<IpAddressId>,
    pub primary_ip_v4: Option<IpAddressId>,
    pub primary_ip_v6: Option<IpAddressId>,
    pub loopback_ip: Option<IpAddressId>,
    pub credentials: Option<Box<str>>,
    pub has_routeros: bool,
    /// the `model` of its NetBox device type, as `/system/routerboard` should report it
    pub device_type: Box<str>,
    /// the board profile its device type holds (`hw_profile`), as NetBox has it, unchecked
    pub hw_profile: Option<Box<serde_json::Value>>,
    /// the NetBox id of its device type
    pub device_type_id: Option<u32>,
    pub serial: Option<Box<str>>,
    pub wlan_controller_of: Option<WlanGroupId>,
    pub wlan_ap_of: Option<WlanGroupId>,
    pub role: Option<DeviceRole>,
    /// Slug of the topmost region of the device's site: the country's ISO 3166 code.
    pub country: Option<Box<str>>,
    /// From the config context (`dns_servers`): the DNS servers of its client networks.
    pub dns_servers: Box<[IpAddr]>,
    /// From the config context (`ssh_stage_time`, `ssh_blacklist_time`, seconds): the times
    /// of the SSH bruteforce protection, where they aren't the generator's.
    pub ssh_stage_time: Option<std::time::Duration>,
    pub ssh_blacklist_time: Option<std::time::Duration>,
    /// Custom field `propagate_default_route`: its OSPF announces its default route.
    pub propagate_default_route: bool,
    /// Custom field `map_position`: where an admin published it on the network map (pixels,
    /// rounded: it only needs to seed the layout, not reproduce the exact spot sub-pixel).
    pub map_position: Option<crate::netbox::MapPosition>,
    /// Custom field `watchdog_target`: what its ping watchdog watches.
    pub watchdog_target: WatchdogTarget,
    /// Custom field `vpn_hub`: how much it suits as a VPN hub (router and internet access),
    /// the higher the more; none, no hub (`device::ros::bgp`)
    pub vpn_hub: Option<u32>,
    /// Custom field `auto_rollout`: `Some(false)` leaves it to the operator in a site that
    /// rolls out automatically.
    pub auto_rollout: Option<bool>,
    /// NetBox tag `provisioner`: the provisioner runs on it (a server), so the devices its
    /// cables go to and those between them and the network cut the provisioner off when they
    /// reboot (`device::dependency::Paths`)
    pub provisioner_host: bool,
}

/// What a device's ping watchdog watches (custom field `watchdog_target`, `docs/watchdog.md`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WatchdogTarget {
    /// empty: its parent on the way to a management root (`topology::management`)
    #[default]
    Parent,
    /// `none`: nothing
    Off,
    /// a fixed IPv4
    Address(std::net::Ipv4Addr),
    /// anything else, which NetBox's validation should have refused: watched as [`Self::Parent`],
    /// and an error among the findings
    Invalid(Box<str>),
}

impl WatchdogTarget {
    pub fn parse(value: Option<&str>) -> WatchdogTarget {
        match value.map(str::trim) {
            None | Some("") => WatchdogTarget::Parent,
            Some("none") => WatchdogTarget::Off,
            Some(value) => value.parse().map_or_else(
                |_| WatchdogTarget::Invalid(value.into()),
                WatchdogTarget::Address,
            ),
        }
    }
}

/// Device-role slugs relevant to config generation. Other NetBox roles (anything not
/// listed here) are intentionally not modeled - `wlan-ap`/`wlan-controller` behavior
/// is already derived from the `wlan_group`/`controller` custom fields, not from this
/// enum (see `Device.wlan_ap_of`/`wlan_controller_of`).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DeviceRole {
    Router,
    Switch,
    WlanBridge,
}

impl DeviceRole {
    pub fn from_slug(slug: &str) -> Option<DeviceRole> {
        match slug {
            "router" => Some(DeviceRole::Router),
            "switch" => Some(DeviceRole::Switch),
            "wireless-bridge" => Some(DeviceRole::WlanBridge),
            _ => None,
        }
    }
}

/// A NetBox site: the UI chooses one before its devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteData {
    pub name: Box<str>,
    pub devices: Box<[DeviceId]>,
    /// Custom field `auto_rollout`: its devices get NetBox' changes without an apply by hand.
    pub auto_rollout: bool,
    /// The site's ASN in NetBox (the first one): its routers speak BGP with it
    /// (`device::ros::bgp`).
    pub asn: Option<u32>,
    /// Its region and those above it, and its site group and those above: what a prefix may
    /// be scoped to for the site ([`Topology::scope_covers`]).
    pub regions: Box<[RegionId]>,
    pub groups: Box<[SiteGroupId]>,
    /// Where it is (latitude, longitude, WGS 84, in millionths of a degree, about 10 cm), as
    /// NetBox has it: the map of the sites.
    pub position: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The VXLAN of a VLAN group with a `vxlan_vni`: a VLAN trunk carrying, tagged,
/// every VLAN of the group that is used on more than one device (see
/// `VlanAccess::tunnel`). Its id is the group's id.
pub struct VxlanData {
    pub name: Box<str>,
    pub vni: u32,
    pub vlans: Box<[VlanId]>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VlanData {
    pub name: Box<str>,
    pub vlan_id: u16,
    pub group: VlanGroupId,
    pub terminations: Box<[InterfaceId]>,
    pub vxlan: Option<VxlanId>,
    pub wlans: Box<[WlanId]>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlanGroupData {
    pub name: Box<str>,
    pub mgmt_vlan: Option<VlanId>,
    pub controller: DeviceId,
    pub aps: Box<[DeviceId]>,
    pub wlans: Box<[WlanId]>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VlanGroupData {
    pub name: Box<str>,
    pub vlans: Box<[VlanId]>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlanData {
    pub ssid: Box<str>,
    /// not switched off (NetBox `status` other than `disabled`): the APs send it
    pub enabled: bool,
    pub vlan: Option<VlanId>,
    pub wlan_auth: WlanAuth,
    pub wlan_group: WlanGroupId,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpRangeData {
    pub is_dhcp: bool,
    pub net: IpNet,
    pub start: IpAddr,
    pub end: IpAddr,
    pub prefix: Option<IpPrefixId>,
}
/// A NetBox service with tag `forward`, `guest` or `protected`: what its tags open at its
/// addresses (`docs/firewall.md`); a service without them is only documentation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServiceData {
    pub name: Box<str>,
    /// its parent, if that is a device
    pub device: Option<DeviceId>,
    /// the site of its parent where that is a virtual machine (a Kubernetes cluster's
    /// LoadBalancer address): the machine's, else the one its cluster is scoped to
    pub site: Option<SiteId>,
    pub addresses: Box<[IpAddressId]>,
    pub ports: Box<[ServicePort]>,
    pub tags: ServiceTags,
}
/// A NetBox tunnel (C22, `docs/vpn.md`): its kind and its ends.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TunnelData {
    pub name: Box<str>,
    /// NetBox's `status`: `active`, `planned`, `disabled`
    pub status: Box<str>,
    /// NetBox's `encapsulation`: `wireguard`, `gre`, `ipsec-tunnel`, `ipsec-transport`,
    /// `ip-ip`, `openvpn`, `l2tp`, `pptp`
    pub encapsulation: Box<str>,
    /// NetBox's `tunnel_id`: a WireGuard hub's listen port
    pub tunnel_id: Option<u32>,
    /// the other end where it is outside NetBox (one termination only, Z60)
    pub description: Box<str>,
    pub ends: Box<[TunnelEnd]>,
    /// custom field `bgp_groups`: the BGP groups whose prefixes it carries; with one, its ends
    /// speak BGP (`device::ros::bgp`)
    pub bgp_groups: Box<[Box<str>]>,
    /// NetBox's `ipsec_profile`: how a `gre` tunnel is encrypted (`device::ros::ipsec`)
    pub ipsec: Option<IpsecProfileData>,
}
/// A tunnel's IPsec profile, its values as NetBox names them (`aes-256-gcm`, `hmac-sha256`,
/// DH group numbers).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IpsecProfileData {
    pub name: Box<str>,
    /// `esp` or `ah`
    pub mode: Box<str>,
    /// the IKE policy's `version`, 1 or 2
    pub ike_version: u8,
    /// the IKE policy's `mode` for IKEv1: `main` or `aggressive`
    pub ike_mode: Option<Box<str>>,
    pub ike: Box<[IkeProposalData]>,
    /// the IPsec policy's `pfs_group`
    pub pfs_group: Option<u32>,
    pub esp: Box<[EspProposalData]>,
}
/// An IKE proposal of an [`IpsecProfileData`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IkeProposalData {
    /// `preshared-keys`, `certificates`, `rsa-signatures`, `dsa-signatures`
    pub authentication_method: Box<str>,
    pub encryption: Box<str>,
    pub authentication: Option<Box<str>>,
    pub group: u32,
    /// seconds
    pub lifetime: Option<u32>,
}
/// An IPsec (ESP) proposal of an [`IpsecProfileData`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EspProposalData {
    pub encryption: Option<Box<str>>,
    pub authentication: Option<Box<str>>,
    /// seconds
    pub lifetime: Option<u32>,
}
/// A termination of a tunnel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TunnelEnd {
    /// the device's interface it ends at; none at a virtual machine's
    pub interface: Option<InterfaceId>,
    /// NetBox's `role`: `peer`, `hub`, `spoke`
    pub role: Box<str>,
    /// NetBox's `outside_ip`: the fixed address it is reached at
    pub outside_ip: Option<IpAddressId>,
    /// custom field `endpoint`: the name it is reached at, where its address is dynamic
    pub endpoint: Option<Box<str>>,
    /// custom field `bgp_remote_asn`: the ASN of the other end where that is outside NetBox
    pub bgp_remote_asn: Option<u32>,
}
/// What a service's tags open its ports to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServiceTags {
    /// `forward`: the internet (`topology::forwards`, `docs/firewall.md#freigaben`)
    pub forward: bool,
    /// `guest`: every guest network (`topology::internal_firewall`)
    pub guest: bool,
    /// `protected`: every network, where the address is in a protected one
    pub protected: bool,
}
/// One of a service's `port_mappings`, `tcp/443`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ServicePort {
    pub protocol: ServiceProtocol,
    pub port: u16,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, async_graphql::Enum)]
pub enum ServiceProtocol {
    Tcp,
    Udp,
    Sctp,
}
impl ServiceProtocol {
    /// as NetBox and RouterOS write it
    pub fn name(self) -> &'static str {
        match self {
            ServiceProtocol::Tcp => "tcp",
            ServiceProtocol::Udp => "udp",
            ServiceProtocol::Sctp => "sctp",
        }
    }
}
impl std::fmt::Display for ServicePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.protocol.name(), self.port)
    }
}
impl std::str::FromStr for ServicePort {
    type Err = ();
    /// NetBox's `port_mappings` entry: `<protocol>/<port>`
    fn from_str(mapping: &str) -> Result<Self, ()> {
        let (protocol, port) = mapping.split_once('/').ok_or(())?;
        let protocol = match protocol {
            "tcp" => ServiceProtocol::Tcp,
            "udp" => ServiceProtocol::Udp,
            "sctp" => ServiceProtocol::Sctp,
            _ => return Err(()),
        };
        Ok(ServicePort {
            protocol,
            port: port.parse().map_err(|_| ())?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpAddressData {
    pub ip: IpNet,
    pub interface: Option<InterfaceId>,
    pub prefix: Option<IpPrefixId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpPrefixData {
    pub prefix: IpNet,
    pub addresses: Box<[IpAddressId]>,
    pub children: Box<[IpPrefixId]>,
    pub parent: Option<IpPrefixId>,
    pub ranges: Box<[IpRangeId]>,
    /// NetBox tag `loopback` or `transfer`: the prefix is part of that pool.
    pub pool: Option<PrefixPool>,
    /// its scope: a site's is a customer network's parent, and a pool serves the sites its
    /// scope covers ([`Topology::scope_covers`])
    pub scope: Option<Scope>,
    /// custom field `dhcp_lease_time` (seconds): the lease time of its DHCP server, else
    /// RouterOS's 30 min
    pub dhcp_lease_time: Option<Duration>,
    /// the tags `guest`, `protected` and what they let through
    pub firewall: PrefixFirewall,
    /// custom field `bgp_groups`: the BGP groups it is in, with its children
    /// (`device::ros::bgp`)
    pub bgp_groups: Box<[Box<str>]>,
}
impl IpPrefixData {
    /// the site it is scoped to, none for any other scope
    pub fn site(&self) -> Option<SiteId> {
        match self.scope {
            Some(Scope::Site(site)) => Some(site),
            _ => None,
        }
    }
}
/// What a prefix is scoped to in NetBox.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    Site(SiteId),
    /// a location: its site
    Location(LocationId),
    /// a region: its sites and those of the regions in it
    Region(RegionId),
    /// a site group: its sites and those of the groups in it
    SiteGroup(SiteGroupId),
}
/// A prefix in a BGP group ([`Topology::bgp_prefixes`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgpPrefix {
    pub net: IpNet,
    pub site: Option<SiteId>,
    /// its groups and those of the prefixes holding it
    pub groups: std::collections::BTreeSet<Box<str>>,
    /// whether it has groups of its own (custom field `bgp_groups`), not only those it holds
    pub own_groups: bool,
}
/// The NetBox tags `guest` and `protected` of a prefix and its custom fields `guest_access` and
/// `protected_access`: the internal firewall at the gateway of its network
/// (`topology::internal_firewall`, `docs/firewall.md#interne-firewall`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrefixFirewall {
    /// a guest network: the internet, and inside only what is let through
    pub guest: bool,
    /// a protected network: no new connection from inside but what is let through
    pub protected: bool,
    /// the networks its guests reach (`guest_access`)
    pub guest_access: Box<[IpPrefixId]>,
    /// the networks that reach it (`protected_access`)
    pub protected_access: Box<[IpPrefixId]>,
}
/// What a prefix with one of the tags `loopback`, `transfer` or `tunnel-endpoint` hands out:
/// all prefixes with the same tag and IP version form one pool (`docs/config-helper.md`).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, async_graphql::Enum)]
pub enum PrefixPool {
    /// `/32` and `/128` on `lo`
    Loopback,
    /// The networks between two routers
    Transfer,
    /// `/128` on `lo` a tunnel runs from (`device::ros::tunnel`): in no BGP group, so the other
    /// end never learns it through the tunnel itself
    TunnelEndpoint,
}
#[derive(Debug, Clone, PartialEq, Eq, Union)]
pub enum WlanAuth {
    Wpa(WlanWpaSettings),
    Open(WlanOpenSettings),
}
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanWpaSettings {
    key: Box<str>,
}
impl WlanWpaSettings {
    pub fn new(key: impl Into<Box<str>>) -> Self {
        WlanWpaSettings { key: key.into() }
    }
    pub fn psk(&self) -> &str {
        &self.key
    }
}
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct WlanOpenSettings {
    pub use_owe: bool,
}
impl Device {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn credentials(&self) -> Option<&str> {
        self.credentials.as_ref().map(|s| s.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Default)]
pub struct Interface {
    pub name: Box<str>,
    pub label: Box<str>,
    pub device: DeviceId,
    pub external: Option<PhysicalPortId>,
    pub port_type: Option<PortType>,
    pub vlan: Option<VlanId>,
    pub tagged_vlans: Box<[VlanId]>,
    pub ips: Box<[IpAddressId]>,
    pub use_ospf: bool,
    pub enable_dhcp_client: bool,
    pub enable_dhcp_server: bool,
    /// NetBox tag `nat`: the uplink whose network doesn't route back to the device's ones;
    /// what leaves through it is masqueraded
    pub nat: bool,
    /// NetBox tag `internet`: an interface to the internet, which the perimeter firewall
    /// guards (`docs/firewall.md`); `nat` needs it
    pub internet: bool,
    /// NetBox tag `bench`: a port of the bench, where devices are set up before they go to
    /// their place (`device::bench`)
    pub bench: bool,
    pub bridge: Option<InterfaceId>,
    pub cable: Option<CableId>,
    /// NetBox `poe_mode`: `Pse` feeds the device at the other end of its cable
    pub poe: Option<PoeMode>,
    /// NetBox `poe_type` `passive-…`: a `pse` port feeds without detecting a load first
    pub passive_poe: bool,
    /// NetBox `mtu`: the L3 MTU of a physical port, for both ends of its cable
    pub mtu: Option<u16>,
    /// NetBox `speed` (kbit/s) and `duplex`: the port runs at it, without auto-negotiation
    /// (`device::ros::speed`)
    pub speed: Option<u32>,
    pub duplex: Option<Duplex>,
    /// Set on a radio port with an RF role in NetBox (a point-to-point bridge end).
    pub radio: Option<Radio>,
    /// The NetBox wireless link it is an end of, with or without RF role.
    pub wireless_link: Option<WirelessLinkEnd>,
    /// NetBox type 802.11ad or ay: a 60 GHz radio, `wlan60-<N>` on RouterOS.
    pub sixty_ghz: bool,
    /// its primary MAC address, in upper case: a lease client's (`device::ros::dhcp`)
    pub mac: Option<Box<str>>,
    /// every MAC address assigned to it in NetBox, in upper case, the primary one among them
    pub macs: Box<[Box<str>]>,
}

/// An interface's end of a NetBox wireless link.
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct WirelessLinkEnd {
    /// NetBox id of the wireless link
    pub id: u32,
    /// the interface at the other end
    pub peer: Option<InterfaceId>,
    pub link: RadioLink,
}

/// NetBox `duplex` of an interface.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Duplex {
    Half,
    Full,
    Auto,
}

/// NetBox `poe_mode` of an interface.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, async_graphql::Enum)]
pub enum PoeMode {
    /// powering equipment: it feeds what is cabled to it
    Pse,
    /// powered device: fed through it
    Pd,
}

impl PoeMode {
    /// as NetBox' API takes it
    pub fn value(self) -> &'static str {
        match self {
            PoeMode::Pse => "pse",
            PoeMode::Pd => "pd",
        }
    }
}

/// A radio port's settings from NetBox: its RF role, channel and wireless link.
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct Radio {
    pub role: RadioRole,
    /// Center frequency in MHz; `None` lets the radio pick (`frequency=auto`).
    pub frequency: Option<u32>,
    /// Channel width in MHz.
    pub channel_width: Option<u32>,
    /// Fixed transmit power in dBm; `None` leaves it to the radio's defaults.
    pub tx_power: Option<i8>,
    pub link: Option<RadioLink>,
}

#[derive(Debug, Clone, Copy, PartialEq, Ord, PartialOrd, Eq, Hash, async_graphql::Enum)]
pub enum RadioRole {
    /// NetBox RF role `ap`: the side the station connects to (`mode=bridge`).
    Ap,
    /// NetBox RF role `station` (`mode=station-bridge`).
    Station,
}

impl RadioRole {
    /// as NetBox' API takes it (`rf_role`)
    pub fn value(self) -> &'static str {
        match self {
            RadioRole::Ap => "ap",
            RadioRole::Station => "station",
        }
    }
}

/// The NetBox wireless link a radio port is an end of.
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct RadioLink {
    pub ssid: Box<str>,
    /// Whether the link has an authentication type other than open.
    pub encrypted: bool,
    /// Pre-shared key; `None` for an open link or when NetBox returns none (e.g. an
    /// export without secrets).
    pub psk: Option<Box<str>>,
    /// RouterOS `country` (5 GHz) or `region` (60 GHz) of both ends, overriding the
    /// one derived from the site's region (`rf_country`).
    pub country: Option<Box<str>>,
    /// RouterOS `frequency-mode` of both ends (`rf_frequency_mode`).
    pub frequency_mode: Option<Box<str>>,
}

#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Copy)]
pub enum PortType {
    Ethernet,
    Wireless,
    Loopback,
    Bridge,
}

/// A physical port, identified by its RouterOS default name (the NetBox interface
/// name must match it exactly, see `docs/netbox-modeling.md`). The numbering and
/// short names mirror `mikrotik_model::hwconfig::EthernetNamePattern`, which builds
/// the per-board port list these are looked up in.
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub enum PhysicalPortId {
    Ethernet(u16),
    SfpSfpPlus(u16),
    /// `sfpplus{id}`: an SFP+ cage without SFP, numbered on from the `sfp-sfpplus` ones (a
    /// CRS226-24G-2S+ has `sfp-sfpplus1` and `sfpplus2`)
    SfpPlus(u16),
    /// `sfp28-{id}`: a 25G SFP28 cage
    Sfp28(u16),
    Sfp(u16),
    Combo(u16),
    /// `qsfpplus{port}-{lane}`: RouterOS always names QSFP+ ports per lane, even
    /// without a breakout cable (`qsfpplus1-1` is then the whole 40G port).
    QsfpPlus(u16, u16),
    Wifi(u16),
    Wlan(u16),
    /// `wlan60-{id}`: a 60 GHz radio (`/interface/w60g`)
    W60g(u16),
    Loopback,
}
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Default)]
pub struct FrontPort {
    pub name: Box<str>,
    /// NetBox's label, what the socket says on the wall
    pub label: Box<str>,
    pub device: DeviceId,
    pub rear_port: Option<RearPortId>,
    pub cable: Option<CableId>,
    /// NetBox tag `bench`: a socket of the bench, the switch port behind it is the bench's port
    /// (`device::bench`)
    pub bench: bool,
}
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Default)]
pub struct RearPort {
    pub name: Box<str>,
    pub device: DeviceId,
    pub front_port: Option<FrontPortId>,
    pub cable: Option<CableId>,
}
/// An end of a circuit (a leased line, a fiber between buildings): a cable path goes on at the
/// circuit's other end, `peer`, as NetBox' trace does.
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Default)]
pub struct CircuitTermination {
    /// the circuit's `cid`
    pub circuit: Box<str>,
    /// none where the circuit has another number of ends than two (one to a provider network)
    pub peer: Option<CircuitTerminationId>,
    pub cable: Option<CableId>,
    /// the circuit's way on the ground (`geo_path`, latitude and longitude in millionths of a
    /// degree, as NetBox has it, A end to Z end), empty without one
    pub path: Box<[(i32, i32)]>,
}
#[derive(Debug, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, Default)]
pub struct Cable {
    pub port_a: Box<[CablePort]>,
    pub port_b: Box<[CablePort]>,
    /// NetBox `type`: `dac-passive`, `smf-os2`, `cat6` ... (`device::ros::speed`)
    pub kind: Option<Box<str>>,
}
static ETHER_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^ether([0-9]+)$").unwrap());
static SFP_PLUS_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^sfp-sfpplus([0-9]+)$").unwrap());
static SFPPLUS_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^sfpplus([0-9]+)$").unwrap());
static SFP28_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^sfp28-([0-9]+)$").unwrap());
static SFP_PORT_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new("^sfp([0-9]+)$").unwrap());
static COMBO_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^combo([0-9]+)$").unwrap());
static QSFP_PLUS_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^qsfpplus([0-9]+)-([0-9]+)$").unwrap());
static WIFI_PORT_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new("^wifi([0-9]+)$").unwrap());
static WLAN_PORT_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new("^wlan([0-9]+)$").unwrap());
static W60G_PORT_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^wlan60-([0-9]+)$").unwrap());
impl PhysicalPortId {
    /// Whether it is a radio (`wifi<N>`, `wlan<N>`, `wlan60-<N>`), not a port of the switch
    /// chip.
    pub fn is_radio(&self) -> bool {
        matches!(
            self,
            PhysicalPortId::Wifi(_) | PhysicalPortId::Wlan(_) | PhysicalPortId::W60g(_)
        )
    }
    pub fn short_name(&self) -> AsciiString {
        AsciiString::from(match self {
            PhysicalPortId::Ethernet(id) => format!("e{id:02}"),
            PhysicalPortId::SfpSfpPlus(id)
            | PhysicalPortId::SfpPlus(id)
            | PhysicalPortId::Sfp(id) => format!("s{id:02}"),
            PhysicalPortId::Sfp28(id) => format!("x{id:02}"),
            PhysicalPortId::Combo(id) => format!("c{id:02}"),
            PhysicalPortId::QsfpPlus(port, lane) => format!("q{port:02}-{lane}"),
            PhysicalPortId::Wifi(id) | PhysicalPortId::Wlan(id) | PhysicalPortId::W60g(id) => {
                format!("w{id:02}")
            }
            PhysicalPortId::Loopback => "lo".to_string(),
        })
    }
    /// Its short name among the other ports of its device (`siblings`): a plain `sfp<N>` is
    /// `g<N>` where the device has an `sfp-sfpplus<N>` or `sfpplus<N>` too, which is `s<N>` (a
    /// CCR1009-8G-1S-1S+'s `sfp1` and `sfp-sfpplus1`, both `s01` before); else
    /// [`Self::short_name`].
    pub fn short_name_among(
        &self,
        siblings: impl IntoIterator<Item = PhysicalPortId>,
    ) -> AsciiString {
        match self {
            PhysicalPortId::Sfp(id)
                if siblings.into_iter().any(|sibling| {
                    matches!(sibling,
                        PhysicalPortId::SfpSfpPlus(other) | PhysicalPortId::SfpPlus(other)
                            if other == *id)
                }) =>
            {
                AsciiString::from(format!("g{id:02}"))
            }
            _ => self.short_name(),
        }
    }
    /// The short names a port may carry from being named: [`Self::short_name`], and for a plain
    /// `sfp<N>` also `g<N>` ([`Self::short_name_among`]).
    pub fn short_names(&self) -> Vec<AsciiString> {
        match self {
            PhysicalPortId::Sfp(id) => {
                vec![self.short_name(), AsciiString::from(format!("g{id:02}"))]
            }
            _ => vec![self.short_name()],
        }
    }
    pub fn default_name(&self) -> Option<AsciiString> {
        match self {
            PhysicalPortId::Ethernet(_)
            | PhysicalPortId::SfpSfpPlus(_)
            | PhysicalPortId::SfpPlus(_)
            | PhysicalPortId::Sfp28(_)
            | PhysicalPortId::Sfp(_)
            | PhysicalPortId::Combo(_)
            | PhysicalPortId::QsfpPlus(_, _) => Some(self.to_string()),
            PhysicalPortId::Wifi(_)
            | PhysicalPortId::Wlan(_)
            | PhysicalPortId::W60g(_)
            | PhysicalPortId::Loopback => None,
        }
        .map(AsciiString::from)
    }
    pub fn is_ethernet(&self) -> bool {
        match self {
            PhysicalPortId::Ethernet(_)
            | PhysicalPortId::SfpSfpPlus(_)
            | PhysicalPortId::SfpPlus(_)
            | PhysicalPortId::Sfp28(_)
            | PhysicalPortId::Sfp(_)
            | PhysicalPortId::Combo(_)
            | PhysicalPortId::QsfpPlus(_, _) => true,
            PhysicalPortId::Wifi(_)
            | PhysicalPortId::Wlan(_)
            | PhysicalPortId::W60g(_)
            | PhysicalPortId::Loopback => false,
        }
    }
}
impl FromStr for PhysicalPortId {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let number = |pattern: &Regex, group: usize| {
            pattern
                .captures(s)
                .and_then(|c| c.get(group).and_then(|c| u16::from_str(c.as_str()).ok()))
        };
        if s == "lo" {
            Ok(PhysicalPortId::Loopback)
        } else if let Some(id) = number(&ETHER_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Ethernet(id))
        } else if let Some(id) = number(&SFP_PLUS_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::SfpSfpPlus(id))
        } else if let Some(id) = number(&SFPPLUS_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::SfpPlus(id))
        } else if let Some(id) = number(&SFP28_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Sfp28(id))
        } else if let Some(id) = number(&SFP_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Sfp(id))
        } else if let Some(id) = number(&COMBO_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Combo(id))
        } else if let (Some(port), Some(lane)) = (
            number(&QSFP_PLUS_PORT_PATTERN, 1),
            number(&QSFP_PLUS_PORT_PATTERN, 2),
        ) {
            Ok(PhysicalPortId::QsfpPlus(port, lane))
        } else if let Some(id) = number(&WIFI_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Wifi(id))
        } else if let Some(id) = number(&WLAN_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::Wlan(id))
        } else if let Some(id) = number(&W60G_PORT_PATTERN, 1) {
            Ok(PhysicalPortId::W60g(id))
        } else {
            Err(())
        }
    }
}

impl Display for PhysicalPortId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            PhysicalPortId::Ethernet(id) => write!(f, "ether{id}"),
            PhysicalPortId::SfpSfpPlus(id) => write!(f, "sfp-sfpplus{id}"),
            PhysicalPortId::SfpPlus(id) => write!(f, "sfpplus{id}"),
            PhysicalPortId::Sfp28(id) => write!(f, "sfp28-{id}"),
            PhysicalPortId::Sfp(id) => write!(f, "sfp{id}"),
            PhysicalPortId::Combo(id) => write!(f, "combo{id}"),
            PhysicalPortId::QsfpPlus(port, lane) => write!(f, "qsfpplus{port}-{lane}"),
            PhysicalPortId::Wifi(id) => write!(f, "wifi{id}"),
            PhysicalPortId::Wlan(id) => write!(f, "wlan{id}"),
            PhysicalPortId::W60g(id) => write!(f, "wlan60-{id}"),
            PhysicalPortId::Loopback => f.write_str("lo"),
        }
    }
}

#[derive(
    Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct InterfaceId(pub u32);
#[derive(
    Debug,
    Copy,
    Clone,
    PartialEq,
    Ord,
    PartialOrd,
    Eq,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct DeviceId(pub u32);
#[derive(
    Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SiteId(pub u32);
#[derive(
    Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct LocationId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct RegionId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct SiteGroupId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct VxlanId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct VlanId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct WlanId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct VlanGroupId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct WlanGroupId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct FrontPortId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct RearPortId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct CircuitTerminationId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct CableId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct IpRangeId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct IpAddressId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct IpPrefixId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct ServiceId(pub u32);
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct TunnelId(pub u32);
impl From<u32> for TunnelId {
    fn from(value: u32) -> Self {
        TunnelId(value)
    }
}
impl From<u32> for ServiceId {
    fn from(value: u32) -> Self {
        ServiceId(value)
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Ord, PartialOrd, Eq, Hash)]
pub struct OwnerId(pub u32);
impl From<u32> for OwnerId {
    fn from(value: u32) -> Self {
        OwnerId(value)
    }
}

/// A NetBox owner of devices, ports or VLANs, and what NetBox gives it directly; what follows
/// from that is `ownership::Owned`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnerData {
    pub name: Box<str>,
    pub devices: Box<[DeviceId]>,
    /// ports of other devices (a port on a switch of the operator)
    pub interfaces: Box<[InterfaceId]>,
    /// sockets in its flat: front ports, whose front side takes its device and whose rear
    /// port leads to the network
    pub front_ports: Box<[FrontPortId]>,
    pub vlans: Box<[VlanId]>,
}

#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum CablePort {
    Interface(InterfaceId),
    FrontPort(FrontPortId),
    RearPort(RearPortId),
    CircuitTermination(CircuitTerminationId),
}

impl From<u32> for DeviceId {
    fn from(value: u32) -> Self {
        DeviceId(value)
    }
}
impl From<u32> for SiteId {
    fn from(value: u32) -> Self {
        SiteId(value)
    }
}
impl From<u32> for VxlanId {
    fn from(value: u32) -> Self {
        VxlanId(value)
    }
}
impl From<u32> for VlanId {
    fn from(value: u32) -> Self {
        VlanId(value)
    }
}
impl From<u32> for WlanId {
    fn from(value: u32) -> Self {
        WlanId(value)
    }
}
impl From<u32> for VlanGroupId {
    fn from(value: u32) -> Self {
        VlanGroupId(value)
    }
}
impl From<u32> for WlanGroupId {
    fn from(value: u32) -> Self {
        WlanGroupId(value)
    }
}
impl From<u32> for FrontPortId {
    fn from(value: u32) -> Self {
        FrontPortId(value)
    }
}
impl From<u32> for RearPortId {
    fn from(value: u32) -> Self {
        RearPortId(value)
    }
}
impl From<u32> for CircuitTerminationId {
    fn from(value: u32) -> Self {
        CircuitTerminationId(value)
    }
}
impl From<u32> for CableId {
    fn from(value: u32) -> Self {
        CableId(value)
    }
}
impl From<u32> for IpRangeId {
    fn from(value: u32) -> Self {
        IpRangeId(value)
    }
}
impl From<u32> for IpAddressId {
    fn from(value: u32) -> Self {
        IpAddressId(value)
    }
}
impl Display for IpAddressId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl From<u32> for IpPrefixId {
    fn from(value: u32) -> Self {
        IpPrefixId(value)
    }
}
impl Display for IpPrefixId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl From<u32> for InterfaceId {
    fn from(value: u32) -> Self {
        InterfaceId(value)
    }
}
