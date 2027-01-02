//! Scope: The topology's GraphQL fields; not a single record's (`access`).
use crate::topology::{
    DeviceId, SiteId, TopologyHolder,
    access::{AccessTopology, device::DeviceAccess, site::SiteAccess},
    findings::Finding,
    natural::naturalize,
};
use crate::{error_info::ApiError, helper::Helper};
use async_graphql::{InputObject, Object};

#[derive(InputObject)]
struct DeviceListFilter {
    has_routeros: Option<bool>,
}

#[Object]
impl TopologyHolder {
    /// NetBox' web UI, ending in `/`, for links to its objects: as `netboxUrl` of the query,
    /// here for a subscription, which has `topology` as its one root field.
    async fn netbox_url(&self) -> String {
        crate::netbox::web_url()
    }
    /// In NetBox' order of names.
    async fn all_devices(&self, filter: Option<DeviceListFilter>) -> Box<[DeviceAccess]> {
        let mut devices: Box<[DeviceAccess]> = self
            .current()
            .await
            .map(|topo| {
                topo.list_devices()
                    .filter(|d| {
                        filter
                            .as_ref()
                            .map(|filter| {
                                if let Some(flag) = filter.has_routeros
                                    && d.has_routeros() != flag
                                {
                                    return false;
                                }
                                true
                            })
                            .unwrap_or(true)
                    })
                    .collect()
            })
            .unwrap_or_default();
        devices.sort_by_cached_key(|device| naturalize(device.name()));
        devices
    }
    /// Sorted by name, the ones with a device with RouterOS.
    async fn all_sites(&self) -> Box<[SiteAccess]> {
        let Some(topo) = self.current().await else {
            return Box::default();
        };
        let mut sites = topo
            .sites
            .keys()
            .map(|id| SiteAccess::create(topo.clone(), *id))
            .filter(|site| site.devices().any(|d| d.has_routeros()))
            .collect::<Box<[_]>>();
        sites.sort_by(|a, b| a.name().cmp(b.name()));
        sites
    }
    async fn site_by_id(&self, id: u32) -> Option<SiteAccess> {
        let topo = self.current().await?;
        topo.sites
            .contains_key(&SiteId(id))
            .then(|| SiteAccess::create(topo.clone(), SiteId(id)))
    }
    /// The findings about the devices of the site `site_id` or about the device `device_id`,
    /// without either those about the whole network (the prefix pools); the worst first. With
    /// `after`, as NetBox would be after that helper's plan.
    async fn findings(
        &self,
        site_id: Option<u32>,
        device_id: Option<u32>,
        after: Option<Helper>,
    ) -> Result<Vec<Finding>, ApiError> {
        let Some(mut topo) = self.current().await else {
            return Ok(Vec::new());
        };
        if let Some(helper) = after {
            topo = helper.plan(&topo).await?.preview_topology()?;
        }
        Ok(match (site_id, device_id) {
            (Some(site), _) => topo.site_findings(SiteId(site)),
            (None, Some(device)) => topo
                .findings()
                .iter()
                .filter(|finding| finding.devices.contains(&DeviceId(device)))
                .cloned()
                .collect(),
            (None, None) => topo
                .findings()
                .iter()
                .filter(|finding| finding.devices.is_empty())
                .cloned()
                .collect(),
        })
    }
    /// Every object the UI has a page for, with what the jump search finds it by
    /// (`topology::directory`); from NetBox alone, asked again when the topology is new.
    async fn directory(&self) -> Vec<crate::topology::directory::DirectoryEntry> {
        self.current()
            .await
            .map(|topology| topology.directory())
            .unwrap_or_default()
    }
    /// Who is in the VLAN `vlanId` now: the leases of its DHCP routers and the WLAN clients of
    /// its WLANs at their controllers, read live (`graphql::resident::live::devices_in`, as the
    /// residents' view reads it).
    async fn vlan_clients(
        &self,
        vlan_id: u32,
    ) -> Result<crate::graphql::resident::live::NetworkDevices, ApiError> {
        let topology = self.current().await.ok_or(crate::Error::NoTopology)?;
        Ok(crate::graphql::resident::live::devices_in(
            &topology,
            crate::topology::VlanId(vlan_id),
            true,
        )
        .await?)
    }
    /// The port (NetBox interface) `id` with its connection (`topology::objects`), from NetBox
    /// alone.
    async fn port_by_id(&self, id: u32) -> Option<crate::topology::objects::PortObject> {
        self.current()
            .await
            .and_then(|topology| topology.port_object(crate::topology::InterfaceId(id)))
    }
    /// Every location with its site (`topology::objects`), from NetBox alone.
    async fn locations(&self) -> Vec<crate::topology::objects::LocationObject> {
        self.current()
            .await
            .map(|topology| topology.location_objects())
            .unwrap_or_default()
    }
    /// Every VLAN group with its VLANs (`topology::objects`), from NetBox alone.
    async fn vlan_groups(&self) -> Vec<crate::topology::objects::VlanGroupObject> {
        self.current()
            .await
            .map(|topology| topology.vlan_group_objects())
            .unwrap_or_default()
    }
    /// Every WLAN group with its WLANs (`topology::objects`), from NetBox alone.
    async fn wlan_groups(&self) -> Vec<crate::topology::objects::WlanGroupObject> {
        self.current()
            .await
            .map(|topology| topology.wlan_group_objects())
            .unwrap_or_default()
    }
    /// Every cable between two devices, wireless link and tunnel (`topology::objects`), from
    /// NetBox alone.
    async fn connections(&self) -> Vec<crate::topology::objects::ConnectionObject> {
        self.current()
            .await
            .map(|topology| topology.connection_objects())
            .unwrap_or_default()
    }
    /// The open problems of the device `deviceId`, else of the location `locationId` and those
    /// in it, else of the site `siteId`, else of the whole network, the worst first (`problems`): from NetBox's findings, the devices' last state
    /// and the last „Zustand“ read; no device is asked.
    async fn problems(
        &self,
        site_id: Option<u32>,
        location_id: Option<u32>,
        device_id: Option<u32>,
    ) -> Vec<crate::problems::Problem> {
        let Some(topology) = self.current().await else {
            return Vec::new();
        };
        let scope = match (device_id, location_id, site_id) {
            (Some(device), ..) => crate::problems::Scope::Device(DeviceId(device)),
            (None, Some(location), _) => {
                crate::problems::Scope::Location(crate::topology::LocationId(location))
            }
            (None, None, Some(site)) => crate::problems::Scope::Site(SiteId(site)),
            (None, None, None) => crate::problems::Scope::Network,
        };
        crate::problems::problems(&topology, scope)
    }
    async fn device_by_id(&self, id: u32) -> Option<DeviceAccess> {
        self.current().await?.get_device_by_id(&DeviceId(id))
    }
    /// The ports of the bench (NetBox tag `bench`, `device::bench`), with the device on each.
    async fn bench(&self) -> Vec<crate::device::bench::BenchPort> {
        let Some(topology) = self.current().await else {
            return Vec::new();
        };
        crate::device::bench::ports(&topology)
            .iter()
            .filter_map(crate::device::bench::BenchPort::of)
            .collect()
    }
    /// The devices that can go onto the bench: RouterOS in NetBox, by site and name.
    async fn bench_targets(&self) -> Vec<crate::device::bench::BenchTarget> {
        match self.current().await {
            Some(topology) => crate::device::bench::targets(&topology),
            None => Vec::new(),
        }
    }
    /// The devices and edges of the site `site_id`, or without it of every site, as OSPF sees
    /// them, for the network map; read anew after `network_state::read::LSDB_AGE`. Fast: only
    /// the LSDB, no device polled. Health, resources and PoE are `networkStateDetails`, asked
    /// separately so the overview doesn't wait on them.
    async fn network_state(
        &self,
        site_id: Option<u32>,
    ) -> crate::network_state::graphql::NetworkState {
        crate::network_state::graphql::network_state(self.map_devices(site_id).await).await
    }
    /// Health, resources and PoE edges of `network_state`'s devices with OSPF of their own,
    /// read from each device anew after `network_state::device_data::DEVICE_DATA_AGE`: slower
    /// than `networkState` (one round trip per device), asked separately so it doesn't hold up
    /// the overview.
    async fn network_state_details(
        &self,
        site_id: Option<u32>,
    ) -> crate::network_state::graphql::NetworkStateDetails {
        crate::network_state::graphql::network_state_details(self.map_devices(site_id).await).await
    }
    /// The page „Zustand“: what to check or maintain at the routers of the site `site_id`, or
    /// without it of every site, most urgent first, and their health (shown, not judged). Reads
    /// the LSDB (at most `network_state::read::LSDB_AGE` old), every router and the uplinks'
    /// pings (at most `network_state::device_data::DEVICE_DATA_AGE`, shared with the network
    /// map): a second or more.
    async fn network_condition(
        &self,
        site_id: Option<u32>,
    ) -> crate::network_state::condition::NetworkCondition {
        crate::network_state::condition::network_condition(self.map_devices(site_id).await).await
    }
    /// What VPNs and BGP sessions the RouterOS devices of `site_id`, or of every site, run, as
    /// they report them (C22's inventory): each read at once, tables up to 30 s old. With
    /// `device_id` that device's alone (its view „Tunnel“).
    async fn vpn_inventory(
        &self,
        site_id: Option<u32>,
        device_id: Option<u32>,
    ) -> crate::device::vpn::VpnOverview {
        let mut devices = self.map_devices(site_id).await;
        if let Some(device) = device_id {
            devices.retain(|d| d.id() == DeviceId(device));
        }
        crate::device::vpn::read_all(devices).await
    }
}

impl TopologyHolder {
    /// `site_id`'s devices, or without it every device of every site, for `network_state` and
    /// `network_state_details`.
    async fn map_devices(&self, site_id: Option<u32>) -> Vec<DeviceAccess> {
        self.current()
            .await
            .map(|topo| match site_id {
                Some(id) => SiteAccess::create(topo.clone(), SiteId(id))
                    .devices()
                    .collect(),
                None => topo.list_devices().collect(),
            })
            .unwrap_or_default()
    }
}
