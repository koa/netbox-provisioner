//! Scope: Access to a device and what it has; not a whole topic about it (`topology::interfaces`,
//! `findings`).
use crate::error_info::ErrorInfo;
use crate::{
    Error,
    device::{
        AccessWay, AccessibleDevice, Credentials, Path,
        bootstrap::{self, BootstrapPlan},
        login, manual_address, went_lately,
    },
    facts::{self, FactKey, FactKind, Freshness},
    topology::{
        CablePort, Device, DeviceId, DeviceRole, Topology,
        access::{
            AccessTopology, AdhocCredentials, DeviceTarget, interface::InterfaceAccess,
            ip_addresses::IpAddressAccess, site::SiteAccess, wlan_group::WlanGroupAccess,
        },
        findings::Finding,
    },
};
use async_graphql::Object;
use log::{error, info};
use std::{net::IpAddr, sync::Arc, time::Duration};

/// What tells the tryings of `connect` apart: the address asked for and the credentials (only
/// a hash of typed-in ones).
fn route_detail(target: Option<IpAddr>, credentials: &Credentials) -> String {
    let target = target.map_or("NetBox".into(), |t| t.to_string());
    format!("{target} {}", credentials.fact_key())
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceAccess {
    topology: Arc<Topology>,
    id: DeviceId,
}

impl AccessTopology for DeviceAccess {
    type Id = DeviceId;
    type Data = Device;

    fn topology(&self) -> Arc<Topology> {
        self.topology.clone()
    }

    fn id(&self) -> Self::Id {
        self.id
    }

    fn data(&self) -> Option<&Self::Data> {
        self.topology.devices.get(&self.id)
    }

    fn create(topology: Arc<Topology>, id: Self::Id) -> Self {
        DeviceAccess { topology, id }
    }
}

/// How `connect` reaches a device ([`DeviceAccess::find_way`]).
pub struct Way {
    pub address: IpAddr,
    pub path: Path,
}

impl DeviceAccess {
    pub(crate) fn topology(&self) -> &Arc<Topology> {
        &self.topology
    }
    pub fn id(&self) -> DeviceId {
        self.id
    }
    pub fn name(&self) -> &str {
        self.data().map(|d| d.name()).unwrap_or_default()
    }
    /// the names of its NetBox location and the ones it is in, the outermost first
    pub fn location(&self) -> &[Box<str>] {
        self.data().map(|d| &*d.location).unwrap_or_default()
    }
    /// the NetBox id of its location
    pub fn location_id(&self) -> Option<crate::topology::LocationId> {
        self.data().and_then(|d| d.location_id)
    }
    /// the `model` of its NetBox device type
    pub fn device_type(&self) -> &str {
        self.data().map(|d| &*d.device_type).unwrap_or_default()
    }
    /// the NetBox id of its device type
    pub fn device_type_id(&self) -> Option<u32> {
        self.data().and_then(|d| d.device_type_id)
    }
    /// The board profile of its device type as NetBox has it, unchecked.
    pub fn hw_profile_json(&self) -> Option<&serde_json::Value> {
        self.data().and_then(|d| d.hw_profile.as_deref())
    }
    /// The board profile of its device type, checked: `None` where it has none, an error where
    /// it has one that isn't valid.
    pub fn hw_profile(
        &self,
    ) -> Result<
        Option<crate::device::ros::hw_facts::BoardProfile>,
        crate::device::ros::hw_facts::ProfileError,
    > {
        self.data()
            .and_then(|d| d.hw_profile.as_deref())
            .map(crate::device::ros::hw_facts::BoardProfile::from_json)
            .transpose()
    }
    pub fn serial(&self) -> Option<&str> {
        self.data().and_then(|d| d.serial.as_deref())
    }
    pub fn primary_ip(&self) -> Option<IpAddr> {
        self.data()
            .and_then(|d| d.primary_ip)
            .map(self.create_access())
            .and_then(|a: IpAddressAccess| a.addr())
    }
    pub fn primary_ip_v4(&self) -> Option<IpAddressAccess> {
        self.data()
            .and_then(|d| d.primary_ip_v4)
            .map(self.create_access())
    }
    pub fn primary_ip_v6(&self) -> Option<IpAddressAccess> {
        self.data()
            .and_then(|d| d.primary_ip_v6)
            .map(self.create_access())
    }
    /// Logs in to the device the way the session running chose for it (`session_access`, the
    /// device page's „Zugang“), outside a session the way NetBox gives: every access to a
    /// device goes through here. `None` without address or credentials.
    pub async fn connect(&self) -> Result<Option<AccessibleDevice>, Error> {
        self.connect_as(crate::session_access::target_for(self.id()))
            .await
    }
    /// Logs in to the device: at `target` or else its primary IP, with the named or the ad-hoc
    /// credentials or else those of its tenant. `None` without address or credentials. Only for
    /// a job resumed after a restart, which brings the credentials its session chose (`saved_job`);
    /// everything else calls [`Self::connect`].
    ///
    /// Without `target`, a device that doesn't answer at its primary IP is tried at the address
    /// its [initial setup](bootstrap) gives it, through a tunnel to a neighbor on the cable
    /// (every one of [`bootstrap::plans`] in turn): before its first apply that is all it has,
    /// and no route back, and a device whose OSPF is cut off is still reached like that.
    pub(crate) async fn connect_as(
        &self,
        target: DeviceTarget,
    ) -> Result<Option<AccessibleDevice>, Error> {
        let DeviceTarget {
            address,
            credential_name,
            adhoc_credentials,
        } = target;
        let target: Option<IpAddr> = address.and_then(|ip| ip.parse().ok());
        let credentials = if let Some(credential_name) = credential_name {
            Some(Credentials::Named(credential_name))
        } else if let Some(AdhocCredentials { username, password }) = adhoc_credentials {
            Some(Credentials::Adhoc { username, password })
        } else {
            self.credentials()
                .map(|cred| Credentials::Named(cred.to_string().into()))
        };
        let Some(credentials) = credentials else {
            return Ok(None);
        };
        // one trying at a time: who comes meanwhile joins it (`facts`)
        let key = FactKey::new(
            FactKind::Route,
            Some(self.id()),
            route_detail(target, &credentials),
        );
        let way = facts::get(
            key,
            Freshness::MaxAge(Duration::ZERO),
            Self::find_way(self.clone(), target, credentials.clone()),
        )
        .await
        .result()?;
        match &*way {
            Some(Way { address, path }) => {
                AccessibleDevice::create_client(self.clone(), *address, path.clone(), credentials)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    }

    /// The address and way `connect` reaches the device at: `target`, or else the primary IP,
    /// the address kept for it ([`manual_address`]) and the addresses of [`bootstrap::plans`]
    /// (directly, then over the neighbor). A way that went lately goes first; logins refused or
    /// unanswered lately fail at once ([`device::login`](crate::device::login)). A `target`
    /// NetBox doesn't have on the device that goes is kept for every access; the kept one goes
    /// once the primary IP answers, which is tried now and then while the kept one is taken.
    async fn find_way(
        self,
        target: Option<IpAddr>,
        credentials: Credentials,
    ) -> Result<Option<Way>, Error> {
        // on the bench (`device::bench`) it is reached there and only there: a spare's
        // original keeps running at its place, at the primary IP
        if target.is_none()
            && let Some(plan) = bootstrap::plans(&self)
                .unwrap_or_default()
                .into_iter()
                .find(bootstrap::over_bench)
        {
            let address = plan.port_address();
            let path = Path::Neighbor(plan.into());
            let fact = login(&self, address, &path, &credentials).await;
            return match fact.value {
                Ok(_) => Ok(Some(Way { address, path })),
                Err(error) => Err(Error::Shared(error)),
            };
        }
        let primary = bootstrap::reachable_address(&self);
        let kept = target
            .is_none()
            .then(|| manual_address::kept(self.id()))
            .flatten()
            .filter(|kept| Some(*kept) != primary);
        let mut ways = Vec::new();
        if let Some(address) = target.or(primary) {
            ways.push((address, Path::Routed));
        }
        if let Some(kept) = kept {
            ways.push((kept, Path::Routed));
        }
        if target.is_none() {
            for plan in bootstrap::plans(&self).unwrap_or_default() {
                let address = plan.port_address();
                if Some(address) == self.primary_ip() {
                    continue;
                }
                // directly first: the port's address may well be routed to (berghof-stall-haus'
                // 10.198.1.4 was, from the provisioner's own network), only the device has no
                // route back to the provisioner on all of its sites' networks
                ways.push((address, Path::Routed));
                ways.push((address, Path::Neighbor(plan.into())));
            }
        }
        if ways.is_empty() {
            return Ok(None);
        }
        // stable: otherwise in the order above
        ways.sort_by_key(|(address, path)| !went_lately(&self, *address, path, &credentials));
        let mut error = None;
        for (address, path) in ways {
            let fact = login(&self, address, &path, &credentials).await;
            let age = fact.age();
            match fact.value {
                Ok(_) => {
                    let way = AccessWay::of(&self, address, &path);
                    if target == Some(address) && way == AccessWay::Manual {
                        manual_address::went(self.id(), self.name(), address);
                    }
                    if kept.is_some() && way == AccessWay::Primary {
                        manual_address::forget(self.id(), self.name());
                    }
                    if kept == Some(address)
                        && let Some(primary) = primary
                        && manual_address::probe_due(self.id())
                    {
                        // in the background: the access goes on over the kept address
                        let (device, credentials) = (self.clone(), credentials.clone());
                        tokio::spawn(async move {
                            let probe = login(&device, primary, &Path::Routed, &credentials).await;
                            if probe.value.is_ok() {
                                manual_address::forget(device.id(), device.name());
                            }
                        });
                    }
                    return Ok(Some(Way { address, path }));
                }
                Err(e) => {
                    info!(
                        "{}: {address} {} not reachable ({e}{})",
                        self.name(),
                        match &path {
                            Path::Routed => String::new(),
                            Path::Neighbor(plan) => format!(" through {}", plan.neighbor),
                        },
                        match fact.came {
                            facts::Came::Hit => format!(", {}s ago", age.as_secs()),
                            _ => String::new(),
                        }
                    );
                    error.get_or_insert(e);
                }
            }
        }
        // the first way's error: why the primary IP doesn't answer
        Err(Error::Shared(error.expect("a way tried")))
    }

    pub fn loopback_ip(&self) -> Option<IpAddressAccess> {
        self.data()
            .and_then(|d| d.loopback_ip)
            .map(self.create_access())
    }

    pub fn has_routeros(&self) -> bool {
        self.data().map(|d| d.has_routeros).unwrap_or(false)
    }
    /// NetBox tag `provisioner`: the provisioner runs on it (`device::dependency::Paths`).
    pub fn is_provisioner_host(&self) -> bool {
        self.data().is_some_and(|d| d.provisioner_host)
    }
    /// Why the device couldn't be reached the last time someone tried (`connect`), without
    /// trying; none when it was, or nobody tried lately.
    pub fn unreached(&self) -> Option<Arc<Error>> {
        facts::peek_newest::<Option<Way>>(FactKind::Route, self.id(), |_| true)?
            .value
            .err()
    }
    pub fn credentials(&self) -> Option<&str> {
        self.data().and_then(|d| Device::credentials(d))
    }
    /// The one global IPv6 (2000::/3) NetBox has at the device's `lo`: where a tunnel runs from
    /// when its termination names no `outside_ip` (`device::ros::tunnel`). None without, or with
    /// several: which of them is meant, only `outside_ip` says.
    pub fn loopback_ipv6(&self) -> Option<std::net::Ipv6Addr> {
        let mut global = self
            .interfaces()
            .iter()
            .filter(|interface| interface.name() == "lo")
            .flat_map(|interface| interface.ips())
            .filter_map(|address| match address.addr()? {
                IpAddr::V6(address) if address.segments()[0] & 0xe000 == 0x2000 => Some(address),
                _ => None,
            })
            .collect::<Vec<_>>();
        global.dedup();
        match global[..] {
            [address] => Some(address),
            _ => None,
        }
    }
    pub fn interfaces(&self) -> Box<[InterfaceAccess]> {
        self.topology
            .devices
            .get(&self.id)
            .map(|data| {
                data.ports
                    .iter()
                    .filter_map(|p| {
                        if let CablePort::Interface(p) = p {
                            Some(p)
                        } else {
                            None
                        }
                    })
                    .copied()
                    .map(self.create_access())
                    .collect::<Box<[_]>>()
            })
            .unwrap_or_default()
    }
    pub fn site(&self) -> Option<SiteAccess> {
        self.data().and_then(|d| d.site).map(self.create_access())
    }
    /// Whether NetBox' changes reach it without an apply by hand
    /// (`docs/auto-rollout.md`): RouterOS, at a site with `auto_rollout`, and not
    /// left to the operator by its own `auto_rollout: false`.
    pub fn rolls_out_automatically(&self) -> bool {
        self.has_routeros()
            && self.data().and_then(|d| d.auto_rollout) != Some(false)
            && self.site().is_some_and(|site| site.auto_rollout())
    }
    pub fn wlan_controller_of(&self) -> Option<WlanGroupAccess> {
        self.data()
            .and_then(|d| d.wlan_controller_of)
            .map(self.create_access())
    }
    pub fn wlan_ap_of(&self) -> Option<WlanGroupAccess> {
        self.data()
            .and_then(|d| d.wlan_ap_of)
            .map(self.create_access())
    }
    /// The group this device is a CAP of with `/interface/wifi` (`Topology::is_legacy_cap`).
    pub fn wifi_cap_of(&self) -> Option<WlanGroupAccess> {
        self.wlan_ap_of().filter(|_| !self.is_legacy_cap())
    }
    /// The group this device is a CAP of with `/interface/wireless`
    /// (`Topology::is_legacy_cap`).
    pub fn legacy_cap_of(&self) -> Option<WlanGroupAccess> {
        self.wlan_ap_of().filter(|_| self.is_legacy_cap())
    }
    fn is_legacy_cap(&self) -> bool {
        self.topology.is_legacy_cap(self.id)
    }

    pub fn role(&self) -> Option<DeviceRole> {
        self.data().and_then(|d| d.role)
    }
    /// ISO 3166 code of the country the device's site is in (its topmost region).
    pub fn country(&self) -> Option<&str> {
        self.data().and_then(|d| d.country.as_deref())
    }
    /// Whether its OSPF announces its default route (custom field `propagate_default_route`).
    pub fn propagates_default_route(&self) -> bool {
        self.data().is_some_and(|d| d.propagate_default_route)
    }
    /// Its position on the network map, published by an admin (custom field `map_position`).
    pub fn map_position(&self) -> Option<crate::netbox::MapPosition> {
        self.data().and_then(|d| d.map_position)
    }
    /// What its ping watchdog watches (custom field `watchdog_target`).
    /// Custom field `vpn_hub`: how much it suits as a VPN hub, the higher the more; none, no
    /// hub (`device::ros::bgp`).
    pub fn vpn_hub(&self) -> Option<u32> {
        self.data().and_then(|d| d.vpn_hub)
    }
    pub fn watchdog_target(&self) -> crate::topology::WatchdogTarget {
        self.data()
            .map(|d| d.watchdog_target.clone())
            .unwrap_or_default()
    }
    /// The DNS servers of the device's client networks (config context `dns_servers`).
    pub fn dns_servers(&self) -> &[IpAddr] {
        self.data().map(|d| &*d.dns_servers).unwrap_or_default()
    }
    /// How long a new SSH connection from the internet keeps its source in a stage of the
    /// bruteforce protection (config context `ssh_stage_time`, else a minute, as MikroTik's
    /// guide has it).
    pub fn ssh_stage_time(&self) -> Duration {
        self.data()
            .and_then(|d| d.ssh_stage_time)
            .unwrap_or(Duration::from_secs(60))
    }
    /// How long a source the bruteforce protection caught stays blocked (config context
    /// `ssh_blacklist_time`, else 10 minutes: MikroTik's guide has 10 days, which locks an
    /// operator out that long after a few mistyped logins from outside).
    pub fn ssh_blacklist_time(&self) -> Duration {
        self.data()
            .and_then(|d| d.ssh_blacklist_time)
            .unwrap_or(Duration::from_secs(10 * 60))
    }
}

/// A device to apply together with another (`batchCandidates`).
#[derive(async_graphql::SimpleObject)]
pub struct BatchCandidate {
    device: DeviceAccess,
    /// how it is at the other end, if it is: then the two have a link only together
    link: Option<PartnerLink>,
}

/// What a device and its partner in a batch share, which works only once both have their
/// changes.
#[derive(async_graphql::Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum PartnerLink {
    /// a wireless link
    Radio,
    /// a WireGuard or GRE tunnel
    Tunnel,
}

#[Object]
impl DeviceAccess {
    #[graphql(name = "id")]
    async fn api_id(&self) -> u32 {
        self.id.0
    }
    #[graphql(name = "name")]
    async fn api_name(&self) -> &str {
        self.name()
    }
    #[graphql(name = "site")]
    async fn api_site(&self) -> Option<SiteAccess> {
        self.site()
    }
    async fn management_address(&self) -> Option<IpAddressAccess> {
        self.data()
            .and_then(|a| a.primary_ip)
            .map(self.create_access())
    }
    /// Its primary IPv4 in NetBox (a label names it).
    #[graphql(name = "primaryIpv4")]
    async fn api_primary_ipv4(&self) -> Option<IpAddressAccess> {
        self.primary_ip_v4()
    }
    /// Its primary IPv6 in NetBox (a label names it).
    #[graphql(name = "primaryIpv6")]
    async fn api_primary_ipv6(&self) -> Option<IpAddressAccess> {
        self.primary_ip_v6()
    }
    /// The names of its NetBox location and the ones it is in, the outermost first; empty
    /// without a location.
    #[graphql(name = "locationPath")]
    async fn api_location_path(&self) -> Vec<String> {
        self.location().iter().map(ToString::to_string).collect()
    }
    /// The NetBox id of its location; none without one.
    #[graphql(name = "locationId")]
    async fn api_location_id(&self) -> Option<u32> {
        self.location_id().map(|id| id.0)
    }
    #[graphql(name = "serial")]
    async fn api_serial(&self) -> Option<String> {
        self.serial().map(ToString::to_string)
    }
    /// RouterOS runs on it (platform `routeros`): the provisioner configures it.
    #[graphql(name = "hasRouteros")]
    async fn api_has_routeros(&self) -> bool {
        self.has_routeros()
    }
    /// What was read of it last, kept over restarts (`last_state`): no device is asked, so a
    /// list or a head shows it at once.
    async fn last_state(&self) -> Option<crate::last_state::LastState> {
        crate::last_state::LastState::of(self.id())
    }
    /// `maxAge`: how old, in seconds, what the device was asked may be at most (`facts`);
    /// each field has its own otherwise, `0` asks anew.
    async fn access(
        &self,
        ctx: &async_graphql::Context<'_>,
        max_age: Option<u32>,
    ) -> Option<AccessibleDevice> {
        // the page shows why next to "unreachable" (an error at this path, which a returned
        // error would put on the whole device); `None` also without credentials or an address
        let result = self
            .connect()
            .await
            .inspect_err(|error| error!("Cannot access device {}: {}", self.name(), error));
        let max_age = max_age.map(|seconds| Duration::from_secs(seconds.into()));
        crate::device::ros::graphql::nullable(ctx, result)
            .flatten()
            .map(|device| device.with_max_age(max_age))
    }
    /// The devices to apply together with this one (`applyBatch`): the other ends of its
    /// wireless links and WireGuard or GRE tunnels (`link`; a wireless link first), then
    /// the RouterOS devices of its site and theirs.
    async fn batch_candidates(&self) -> Vec<BatchCandidate> {
        let mut partners = crate::device::batch::wireless_partners(self)
            .into_iter()
            .map(|device| (device, PartnerLink::Radio))
            .chain(
                crate::device::batch::tunnel_partners(self)
                    .into_iter()
                    .map(|device| (device, PartnerLink::Tunnel)),
            )
            .collect::<Vec<_>>();
        let mut sites: Vec<SiteAccess> = self.site().into_iter().collect();
        sites.extend(partners.iter().filter_map(|(device, _)| device.site()));
        let mut seen = std::collections::HashSet::from([self.id()]);
        let mut candidates: Vec<BatchCandidate> = Vec::new();
        // stable: a device at both ends of a wireless link and a tunnel keeps the link
        partners.sort_by(|(a, _), (b, _)| a.name().cmp(b.name()));
        for (device, link) in partners {
            if seen.insert(device.id()) {
                candidates.push(BatchCandidate {
                    device,
                    link: Some(link),
                });
            }
        }
        let mut others: Vec<DeviceAccess> = sites
            .iter()
            .flat_map(|site| site.devices())
            .filter(DeviceAccess::has_routeros)
            .collect();
        others.sort_by(|a, b| a.name().cmp(b.name()));
        for device in others {
            if seen.insert(device.id()) {
                candidates.push(BatchCandidate { device, link: None });
            }
        }
        candidates
    }
    /// How the device would be set up over mac-telnet, see [`MutationAdmin::bootstrap`].
    #[graphql(name = "bootstrapPlan")]
    async fn api_bootstrap_plan(&self) -> Option<BootstrapPlan> {
        bootstrap::working_plan(self).await.ok()
    }
    /// Why there is no `bootstrapPlan`.
    async fn bootstrap_problem(&self) -> Option<ErrorInfo> {
        bootstrap::plan(self)
            .err()
            .map(|error| ErrorInfo::from(&error))
    }
    /// The provisioner's entries in the device's journal in NetBox, newest first: what its
    /// jobs did (`crate::journal`, the device page's „Verlauf“).
    async fn journal(
        &self,
    ) -> Result<Vec<crate::journal::JournalEntry>, crate::error_info::ApiError> {
        Ok(crate::journal::entries(self.id)
            .await
            .map_err(Error::Netbox)?)
    }
    /// The RouterOS device feeding this one over PoE and its port: a cold boot
    /// (`Mutation.powerCycle`) is possible.
    async fn power_supply(&self) -> Option<crate::device::power_cycle::PowerSupply> {
        crate::device::power_cycle::supply(self).map(|supplier| supplier.supply)
    }
    /// The port of the bench the device hangs at (`device::bench`), while it does.
    async fn bench(&self) -> Option<crate::device::bench::BenchPort> {
        crate::device::bench::slot_of(self)
            .and_then(|slot| crate::device::bench::BenchPort::of(&slot.port))
    }
    /// What the page „Werkbank“ says before the device goes onto the bench: whether it answers
    /// at its place (a spare is prepared then) and whether `board`, the one seen at the port,
    /// is its device type.
    async fn bench_check(&self, board: Option<String>) -> crate::device::bench::BenchCheck {
        crate::device::bench::check(self, board.as_deref()).await
    }
    /// The Ethernet ports a Netinstall of the device at their cable can go through
    /// (`Mutation.netinstall`): every one with a factory name, on a RouterOS device.
    async fn netinstall_ports(&self) -> Vec<crate::device::netinstall::NetinstallPort> {
        crate::device::netinstall::ports(self)
    }
    /// The networks this device filters as their gateway (the internal firewall,
    /// `docs/firewall.md#interne-firewall`): its connection tracking costs the router.
    async fn internal_firewall(&self) -> Vec<crate::topology::internal_firewall::GatewayFirewall> {
        self.gateway_firewalls()
    }
    /// The neighbors this device stays reachable through when an update leaves it without
    /// OSPF (`device::update_fallback::neighbors`): its way back where it has no two
    /// partitions; without either, an update needs `updateRouteros(withoutFallback:)`.
    async fn update_neighbors(&self) -> Vec<Box<str>> {
        crate::device::update_fallback::neighbors(self).into()
    }
    /// How far it is from NetBox as far as the provisioner knows, without asking it
    /// („Abweichung von NetBox“).
    async fn known_diff(&self) -> crate::device::site_diff::KnownDiff {
        crate::device::site_diff::known(self).await
    }
    /// `jobs(deviceId:)` of the query: those of this device, also those working through it.
    async fn jobs(&self) -> Vec<std::sync::Arc<crate::job::Job>> {
        crate::job::list_shown(Some(crate::job::JobSubject::Device(self.id)))
    }
    /// The watchdogs that may fire while this device updates (`device::watchdog::watchers`):
    /// of the devices powering it, which cut its power mid-install, and of the ones reaching
    /// the network through it (`updateRouteros(suspendWatchdogs:)`). Only those watching
    /// something or that can't be read.
    async fn watchdogs(&self) -> Vec<crate::device::watchdog::Watchdog> {
        use crate::device::watchdog;
        let powered = watchdog::addresses(self);
        let watchers = watchdog::watchers(
            self,
            &crate::topology::management::ManagementTree::of_device(self),
        );
        let read = watchers
            .iter()
            .map(|watchdog::Watcher { device, supplier }| {
                let powered = if *supplier { powered.as_slice() } else { &[] };
                async move {
                    let read = async {
                        let link = device.connect().await?.ok_or(Error::MissingCredentials)?;
                        watchdog::read(&link.connect_again().await?, powered).await
                    };
                    let (watching, problem) = match read.await {
                        Ok(watching) => (watching, None),
                        Err(error) => (Default::default(), Some(ErrorInfo::from(&error))),
                    };
                    watchdog::Watchdog {
                        device: device.name().into(),
                        supplier: *supplier,
                        watching,
                        problem,
                    }
                }
            });
        async_graphql::futures_util::future::join_all(read)
            .await
            .into_iter()
            .filter(|watchdog| !watchdog.watching.is_empty() || watchdog.problem.is_some())
            .collect()
    }
    /// The findings about it, the worst first.
    async fn findings(&self) -> Vec<Finding> {
        self.topology
            .findings()
            .iter()
            .filter(|finding| finding.devices.contains(&self.id))
            .cloned()
            .collect()
    }
    /// Its interfaces by task, with the findings about each (NetBox only).
    #[graphql(name = "interfaceView")]
    async fn api_interface_view(&self) -> crate::topology::interfaces::InterfaceView {
        self.interface_view()
    }
    /// What it still lacks in NetBox, in the order a device is built up (E12): the errors and
    /// warnings of its interface view with their suggestions.
    #[graphql(name = "openSteps")]
    async fn api_open_steps(&self) -> Vec<crate::topology::interfaces::OpenStep> {
        self.interface_view().open_steps()
    }
    #[graphql(name = "wlanControllerOf")]
    async fn api_is_wlan_controller_of(&self) -> Option<WlanGroupAccess> {
        self.wlan_controller_of()
    }
    #[graphql(name = "wlanApOf")]
    async fn api_is_wlan_ap_of(&self) -> Option<WlanGroupAccess> {
        self.wlan_ap_of()
    }
    /// Its Ethernet ports, for choosing the ends of a link (helper „Verbindung“).
    async fn link_ports(&self) -> Vec<crate::helper::connection::LinkPort> {
        crate::helper::connection::link_ports(self)
    }
    /// What the helper „Kunden-Netz“ can choose from.
    async fn customer_net_options(&self) -> crate::helper::customer_net::CustomerNetOptions {
        crate::helper::customer_net::options(self)
    }
    /// What „VLAN am Port“ can choose from: the ports that can take a customer's VLAN and the
    /// VLANs they can have.
    async fn port_vlan_options(&self) -> crate::helper::port_vlan::PortVlanOptions {
        crate::helper::port_vlan::options(self)
    }
    /// What the helper „PoE“ can choose from.
    async fn poe_options(&self) -> crate::helper::poe::PoeOptions {
        crate::helper::poe::options(self)
    }
    /// What the helper „GRE-Tunnel“ can choose from: the other devices, NetBox's IPsec
    /// profiles (read over REST) and the BGP groups.
    async fn gre_tunnel_options(
        &self,
    ) -> Result<crate::helper::gre_tunnel::GreTunnelOptions, crate::error_info::ApiError> {
        Ok(crate::helper::gre_tunnel::options(self).await?)
    }
    /// What the helper „WireGuard-Tunnel“ can choose from: the other devices with their hubs,
    /// ports and whether they can be reached, and the BGP groups.
    async fn wireguard_tunnel_options(
        &self,
    ) -> Result<crate::helper::wireguard_tunnel::WireguardTunnelOptions, crate::error_info::ApiError>
    {
        Ok(crate::helper::wireguard_tunnel::options(self).await?)
    }
    /// The radio bridge devices of the network, for the helper „Funkbrücke“.
    async fn radio_bridge_candidates(
        &self,
    ) -> Vec<crate::helper::radio_bridge::RadioBridgeCandidate> {
        crate::helper::radio_bridge::candidates(self.topology())
    }
    /// Its interfaces whose tags count, for the helper „Flags“.
    async fn flag_interfaces(&self) -> Vec<crate::helper::flags::FlagInterface> {
        crate::helper::flags::flag_interfaces(self)
    }
}
