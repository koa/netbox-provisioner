//! Scope: Building the topology from NetBox's answer; not the query (`netbox::fetch_topology`).
use crate::{
    netbox::{
        NetboxError, WlanStatus, fetch_topology,
        fetch_topology::{
            CableTermination, ClusterScope, FetchTopology, PrefixScope, Region, ServiceParent,
            SiteGroup,
        },
    },
    topology::{
        Cable, CableId, CablePort, CircuitTermination, CircuitTerminationId, Device, DeviceId,
        DeviceRole, Duplex, EspProposalData, FrontPort, FrontPortId, IkeProposalData, Interface,
        InterfaceId, IpAddressData, IpAddressId, IpPrefixData, IpPrefixId, IpRangeData, IpRangeId,
        IpsecProfileData, LocationData, LocationId, OwnerData, OwnerId, PhysicalPortId, PoeMode,
        PortType, PrefixFirewall, PrefixPool, Radio, RadioLink, RadioRole, RearPort, RearPortId,
        RegionId, Scope, ServiceData, ServiceId, ServicePort, ServiceTags, SiteData, SiteGroupId,
        SiteId, Topology, TunnelData, TunnelEnd, TunnelId, VlanData, VlanGroupData, VlanGroupId,
        VlanId, VxlanData, VxlanId, WirelessLinkEnd, WlanAuth, WlanData, WlanGroupData,
        WlanGroupId, WlanId, WlanOpenSettings, WlanWpaSettings,
    },
};
use ipnet::IpNet;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    str::FromStr,
    sync::Arc,
};
use tokio::time::Instant;

pub async fn build_topology() -> Result<Topology, NetboxError> {
    let fetch_time = Instant::now();
    let data = fetch_topology().await?;
    let proxy = crate::config::CONFIG
        .management_proxy
        .as_ref()
        .map(|proxy| proxy.device.clone());
    Ok(build_topology_from(data, fetch_time, proxy))
}

/// Builds the in-memory topology from an already fetched NetBox response - split
/// from `build_topology` so a stored response (`docs/netbox-response-example.json`)
/// can be turned into a topology offline. Each kind of object is a pass of its own
/// ([`Builder`]), in the order they refer to each other. `management_proxy` names the
/// management proxy's device.
pub(crate) fn build_topology_from(
    data: FetchTopology,
    fetch_time: Instant,
    management_proxy: Option<Box<str>>,
) -> Topology {
    // kept whole for a helper's preview; building takes the strings out of the other copy,
    // building from references would copy the same strings one by one
    let source = super::Source(Arc::new(data.clone()));
    let mut credentials_by_tenants = HashMap::<&str, &str>::new();
    for tenant in &data.tenant_list {
        if let Some(cred) = tenant.custom_field_data.mikrotik_credentials.as_ref() {
            credentials_by_tenants.insert(tenant.id.inner(), cred);
        }
    }
    let locations = Locations::new(&data.location_list);
    let mut builder = Builder {
        locations: data
            .location_list
            .iter()
            .filter_map(|location| {
                let data = LocationData {
                    path: locations.path(location.id.inner()),
                    site: location.site.id.inner().parse().ok().map(SiteId),
                };
                Some((LocationId(location.id.inner().parse().ok()?), data))
            })
            .collect(),
        ..Builder::default()
    };
    for wlan_group in data.wireless_lan_group_list {
        builder.add_wlan_group(wlan_group);
    }
    for device in data.device_list {
        builder.add_device(device, &credentials_by_tenants, &locations);
    }
    builder.assign_aps();
    for vlan_group in data.vlan_group_list {
        builder.add_vlan_group(vlan_group);
    }
    for circuit in data.circuit_list {
        builder.add_circuit(circuit);
    }
    for cable in data.cable_list {
        builder.add_cable(cable);
    }
    for prefix in data.prefix_list {
        builder.add_prefix(prefix);
    }
    for ip_range in data.ip_range_list {
        builder.add_ip_range(ip_range);
    }
    for ip_address in data.ip_address_list {
        builder.add_ip_address(ip_address);
    }
    let services = services(data.service_list);
    let tunnels = tunnels(data.tunnel_list);
    let aggregates = data
        .aggregate_list
        .iter()
        .filter_map(|aggregate| aggregate.prefix.parse::<IpNet>().ok())
        .collect();
    builder.build(
        fetch_time,
        source,
        services,
        tunnels,
        aggregates,
        management_proxy,
    )
}

/// NetBox's locations by id, for a device's path of them.
struct Locations<'a> {
    by_id: HashMap<&'a str, &'a fetch_topology::LocationEntry>,
}

impl<'a> Locations<'a> {
    fn new(list: &'a [fetch_topology::LocationEntry]) -> Self {
        let by_id = list
            .iter()
            .map(|location| (location.id.inner(), location))
            .collect();
        Locations { by_id }
    }
    /// The names from the outermost location down to `id`.
    fn path(&self, id: &str) -> Box<[Box<str>]> {
        let mut path = Vec::new();
        let mut next = self.by_id.get(id);
        // a location is in at most every other one: a loop in the data ends there
        while let Some(location) = next.filter(|_| path.len() < self.by_id.len()) {
            path.push(location.name.as_str().into());
            next = location
                .parent
                .as_ref()
                .and_then(|parent| self.by_id.get(parent.id.inner()));
        }
        path.reverse();
        path.into()
    }
}

/// `degrees` in millionths of a degree ([`SiteData::position`]).
fn micro_degrees(degrees: f64) -> i32 {
    (degrees * 1e6).round() as i32
}

/// The points of a GeoJSON `LineString` (`[longitude, latitude]`, WGS 84) as (latitude,
/// longitude) in millionths of a degree; empty for anything else (no field, another geometry,
/// a point out of range): the map then draws a straight line.
pub(crate) fn geo_path(value: Option<&serde_json::Value>) -> Box<[(i32, i32)]> {
    let Some(value) = value.filter(|v| v["type"] == "LineString") else {
        return Box::default();
    };
    let points = value["coordinates"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|point| {
            let lon = point.get(0)?.as_f64()?;
            let lat = point.get(1)?.as_f64()?;
            ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
                .then(|| (micro_degrees(lat), micro_degrees(lon)))
        })
        .collect::<Option<Box<[_]>>>()
        .unwrap_or_default();
    if points.len() < 2 {
        Box::default()
    } else {
        points
    }
}

/// A site while its devices are gathered.
struct SiteGathered {
    name: Box<str>,
    devices: Vec<DeviceId>,
    auto_rollout: bool,
    asn: Option<u32>,
    regions: Box<[RegionId]>,
    groups: Box<[SiteGroupId]>,
    position: Option<(i32, i32)>,
}

/// The topology's maps while [`build_topology_from`] fills them, and what one pass gathers
/// for a later one (the interfaces of an address, of a VLAN, the prefix of a network).
#[derive(Default)]
struct Builder {
    locations: BTreeMap<LocationId, LocationData>,
    regions: BTreeMap<RegionId, Box<str>>,
    site_groups: BTreeMap<SiteGroupId, Box<str>>,
    devices: HashMap<DeviceId, Device>,
    sites: HashMap<SiteId, SiteGathered>,
    interfaces: HashMap<InterfaceId, Interface>,
    interface_of_address: HashMap<IpAddressId, InterfaceId>,
    interfaces_of_vlan: HashMap<VlanId, BTreeSet<InterfaceId>>,
    front_ports: HashMap<FrontPortId, FrontPort>,
    rear_ports: HashMap<RearPortId, RearPort>,
    circuit_terminations: HashMap<CircuitTerminationId, CircuitTermination>,
    cables: HashMap<CableId, Cable>,
    wlan_groups: HashMap<WlanGroupId, WlanGroupData>,
    wlan_groups_without_controller: HashMap<WlanGroupId, Box<str>>,
    controllers: HashMap<DeviceId, WlanGroupId>,
    wlan_member_devices: HashMap<WlanGroupId, Vec<DeviceId>>,
    wlans: HashMap<WlanId, WlanData>,
    wlans_of_vlan: HashMap<VlanId, BTreeSet<WlanId>>,
    vlan_groups: HashMap<VlanGroupId, VlanGroupData>,
    vlans: HashMap<VlanId, VlanData>,
    vxlans: HashMap<VxlanId, VxlanData>,
    ip_prefixes: HashMap<IpPrefixId, IpPrefixData>,
    prefix_idx: HashMap<IpNet, IpPrefixId>,
    ip_ranges: HashMap<IpRangeId, IpRangeData>,
    ip_ranges_idx: HashMap<IpNet, Vec<IpRangeId>>,
    ranges_of_prefix: HashMap<IpPrefixId, Vec<IpRangeId>>,
    ip_addresses: HashMap<IpAddressId, IpAddressData>,
    ip_addresses_of_prefix: HashMap<IpPrefixId, Vec<IpAddressId>>,
    owners: HashMap<OwnerId, OwnerGathered>,
}

/// An owner as the objects name it, and what each gives it.
#[derive(Default)]
struct OwnerGathered {
    name: Box<str>,
    devices: Vec<DeviceId>,
    interfaces: Vec<InterfaceId>,
    front_ports: Vec<FrontPortId>,
    vlans: Vec<VlanId>,
}

impl Builder {
    /// The owner `owner` names, with its name; `None` without one.
    fn owner(&mut self, owner: Option<&fetch_topology::OwnerRef>) -> Option<&mut OwnerGathered> {
        let owner = owner?;
        let id = owner.id.inner().parse().ok().map(OwnerId)?;
        let gathered = self.owners.entry(id).or_default();
        gathered.name = owner.name.as_str().into();
        Some(gathered)
    }
    /// A WLAN group with its WLANs; one without `controller` only by name.
    fn add_wlan_group(&mut self, wlan_group: fetch_topology::WirelessLanGroup) {
        if let (Some(wlan_group_id), None) = (
            wlan_group.id.inner().parse().ok().map(WlanGroupId),
            wlan_group.custom_fields.controller,
        ) {
            self.wlan_groups_without_controller
                .insert(wlan_group_id, wlan_group.name.into_boxed_str());
        } else if let (Some(wlan_group_id), Some(controller)) = (
            wlan_group.id.inner().parse().ok().map(WlanGroupId),
            wlan_group.custom_fields.controller.map(DeviceId),
        ) {
            self.controllers.insert(controller, wlan_group_id);
            let mgmt_vlan = wlan_group.custom_fields.wlan_mgmt.map(VlanId);
            let mut wlans_ids = BTreeSet::new();
            for wlan in wlan_group.wireless_lans {
                let vlan = wlan
                    .vlan
                    .and_then(|vlan| vlan.id.inner().parse().ok())
                    .map(VlanId);
                if let (Some(id), Some(wlan_auth)) = (
                    wlan.id.inner().parse().ok().map(WlanId),
                    match wlan.auth_type.as_deref() {
                        Some("wpa-personal") => Some(WlanAuth::Wpa(WlanWpaSettings {
                            key: wlan.auth_psk.into_boxed_str(),
                        })),
                        Some("open") => Some(WlanAuth::Open(WlanOpenSettings { use_owe: true })),
                        _ => None,
                    },
                ) {
                    wlans_ids.insert(id);
                    self.wlans.insert(
                        id,
                        WlanData {
                            enabled: WlanStatus::of(&wlan.status) != Some(WlanStatus::Disabled),
                            ssid: wlan.ssid.into_boxed_str(),
                            vlan,
                            wlan_auth,
                            wlan_group: wlan_group_id,
                        },
                    );
                    if let Some(vlan) = vlan {
                        self.wlans_of_vlan.entry(vlan).or_default().insert(id);
                    }
                }
            }
            self.wlan_groups.insert(
                wlan_group_id,
                WlanGroupData {
                    name: wlan_group.name.into_boxed_str(),
                    mgmt_vlan,
                    controller,
                    aps: Box::new([]),
                    wlans: wlans_ids.into_iter().collect(),
                },
            );
        }
    }

    /// A device with its interfaces and patch panel ports, and its site.
    fn add_device(
        &mut self,
        device: fetch_topology::Device,
        credentials_by_tenants: &HashMap<&str, &str>,
        locations: &Locations,
    ) {
        let location = device
            .location
            .as_ref()
            .map(|location| locations.path(location.id.inner()))
            .unwrap_or_default();
        let location_id = device
            .location
            .as_ref()
            .and_then(|location| location.id.inner().parse().ok())
            .map(LocationId);
        let Some(device_id) = device.id.inner().parse().ok().map(DeviceId) else {
            return;
        };
        if let Some(owner) = self.owner(device.owner.as_ref()) {
            owner.devices.push(device_id);
        }
        let role = DeviceRole::from_slug(device.role.slug.as_str());
        let site = device.site.id.inner().parse().ok().map(SiteId);
        for region in std::iter::successors(device.site.region.as_ref(), |region| {
            region.parent.as_deref()
        }) {
            if let Ok(id) = region.id.inner().parse() {
                self.regions
                    .insert(RegionId(id), region.name.as_str().into());
            }
        }
        for group in
            std::iter::successors(device.site.group.as_ref(), |group| group.parent.as_deref())
        {
            if let Ok(id) = group.id.inner().parse() {
                self.site_groups
                    .insert(SiteGroupId(id), group.name.as_str().into());
            }
        }
        if let Some(site) = site {
            self.sites
                .entry(site)
                .or_insert_with(|| SiteGathered {
                    name: device.site.name.as_str().into(),
                    devices: Vec::new(),
                    auto_rollout: device.site.custom_field_data.auto_rollout == Some(true),
                    asn: device.site.asns.first().and_then(|asn| asn.asn.as_u32()),
                    regions: regions_of(device.site.region.as_ref()),
                    groups: groups_of(device.site.group.as_ref()),
                    position: device
                        .site
                        .latitude
                        .zip(device.site.longitude)
                        .map(|(lat, lon)| (micro_degrees(lat.0), micro_degrees(lon.0))),
                })
                .devices
                .push(device_id);
        }
        let country = device.site.region.as_ref().map(country_of_region);
        let credentials = device
            .tenant
            .and_then(|tenant| credentials_by_tenants.get(tenant.id.inner()))
            .or_else(|| {
                device
                    .location
                    .and_then(|location| location.tenant)
                    .and_then(|tenant| credentials_by_tenants.get(tenant.id.inner()))
            })
            .or_else(|| {
                device
                    .site
                    .tenant
                    .and_then(|tenant| credentials_by_tenants.get(tenant.id.inner()))
            })
            .copied()
            .map(Box::<str>::from);
        let primary_ip_v6 = device
            .primary_ip6
            .and_then(|primary_ip| primary_ip.id.inner().parse().map(IpAddressId).ok());
        let primary_ip_v4 = device
            .primary_ip4
            .and_then(|primary_ip| primary_ip.id.inner().parse().map(IpAddressId).ok());
        let primary_ip = Option::or(primary_ip_v6, primary_ip_v4);
        let mut ports = HashSet::new();
        let mut loopback_ip = None;
        for interface in device.interfaces {
            if interface.name.as_str() == "lo"
                && interface.type_.as_str() == "virtual"
                && let Some(ip) = interface
                    .ip_addresses
                    .iter()
                    .filter_map(|address| address.id.inner().parse().map(IpAddressId).ok())
                    .next()
            {
                loopback_ip = Some(ip);
            }
            if let Some(id) = self.add_interface(device_id, interface) {
                ports.insert(CablePort::Interface(id));
            }
        }
        for rear_port in device.rearports {
            if let Ok(port_id) = rear_port.id.inner().parse().map(RearPortId) {
                self.rear_ports.insert(
                    port_id,
                    RearPort {
                        name: rear_port.name.into_boxed_str(),
                        device: device_id,
                        front_port: None,
                        cable: None,
                    },
                );
                ports.insert(CablePort::RearPort(port_id));
            }
        }
        for front_port in device.frontports {
            if let Ok(port_id) = front_port.id.inner().parse().map(FrontPortId) {
                if let Some(owner) = self.owner(front_port.owner.as_ref()) {
                    owner.front_ports.push(port_id);
                }
                // NetBox maps a front port to rear port positions via a list;
                // the topology model only knows a single rear port per front port.
                let rear_port = front_port
                    .mappings
                    .first()
                    .and_then(|m| m.rear_port.id.inner().parse().ok())
                    .map(RearPortId);
                self.front_ports.insert(
                    port_id,
                    FrontPort {
                        name: front_port.name.into_boxed_str(),
                        label: front_port.label.into_boxed_str(),
                        device: device_id,
                        rear_port,
                        cable: None,
                        bench: front_port.tags.iter().any(|t| t.slug == "bench"),
                    },
                );
                if let Some(rear_port_entry) = rear_port
                    .as_ref()
                    .and_then(|id| self.rear_ports.get_mut(id))
                {
                    rear_port_entry.front_port = Some(port_id);
                }
                ports.insert(CablePort::FrontPort(port_id));
            }
        }
        let platform = device.platform.map(|p| p.name).unwrap_or_default();
        let serial = Some(device.serial.into_boxed_str()).filter(|s| !s.is_empty());
        let wlan_controller_of = self.controllers.get(&device_id).cloned();
        let wlan_ap_of = device.custom_field_data.wlan_group.map(WlanGroupId);
        if let Some(wlan_group) = wlan_ap_of {
            self.wlan_member_devices
                .entry(wlan_group)
                .or_default()
                .push(device_id);
        }
        self.devices.insert(
            device_id,
            Device {
                name: device.name.map(String::into_boxed_str).unwrap_or_default(),
                site,
                location,
                location_id,
                ports,
                primary_ip,
                primary_ip_v4,
                primary_ip_v6,
                loopback_ip,
                credentials,
                has_routeros: platform == "routeros",
                device_type_id: device.device_type.id.inner().parse().ok(),
                device_type: device.device_type.model.into_boxed_str(),
                hw_profile: device
                    .device_type
                    .custom_field_data
                    .hw_profile
                    .map(Box::new),
                serial,
                wlan_controller_of,
                wlan_ap_of,
                role,
                country,
                dns_servers: device.config_context.dns_servers.unwrap_or_default(),
                ssh_stage_time: device
                    .config_context
                    .ssh_stage_time
                    .map(|seconds| std::time::Duration::from_secs(seconds.into())),
                ssh_blacklist_time: device
                    .config_context
                    .ssh_blacklist_time
                    .map(|seconds| std::time::Duration::from_secs(seconds.into())),
                propagate_default_route: device
                    .custom_field_data
                    .propagate_default_route
                    .unwrap_or(false),
                map_position: device.custom_field_data.map_position,
                watchdog_target: super::WatchdogTarget::parse(
                    device.custom_field_data.watchdog_target.as_deref(),
                ),
                auto_rollout: device.custom_field_data.auto_rollout,
                vpn_hub: device.custom_field_data.vpn_hub,
                provisioner_host: device.tags.iter().any(|tag| tag.slug == "provisioner"),
            },
        );
    }

    /// An interface of `device`, its addresses and untagged VLAN noted for their passes.
    fn add_interface(
        &mut self,
        device_id: DeviceId,
        interface: fetch_topology::Interface,
    ) -> Option<InterfaceId> {
        let id = interface.id.inner().parse().ok().map(InterfaceId)?;
        if let Some(owner) = self.owner(interface.owner.as_ref()) {
            owner.interfaces.push(id);
        }
        let ips = interface
            .ip_addresses
            .into_iter()
            .filter_map(|address| address.id.inner().parse().map(IpAddressId).ok())
            .collect::<Box<[_]>>();
        for ip_id in &ips {
            self.interface_of_address.insert(*ip_id, id);
        }
        let use_ospf = interface.tags.iter().any(|t| t.slug == "ospf");
        let enable_dhcp_client = interface.tags.iter().any(|t| t.slug == "dhcp-client");
        let enable_dhcp_server = interface.tags.iter().any(|t| t.slug == "dhcp");
        let nat = interface.tags.iter().any(|t| t.slug == "nat");
        let internet = interface.tags.iter().any(|t| t.slug == "internet");
        let bench = interface.tags.iter().any(|t| t.slug == "bench");
        let external = PhysicalPortId::from_str(&interface.name).ok();
        let sixty_ghz = matches!(interface.type_.as_str(), "ieee802.11ad" | "ieee802.11ay");
        let port_type = port_type(&interface.type_);
        let vlan = interface
            .untagged_vlan
            .and_then(|vlan| vlan.id.inner().parse().ok().map(VlanId));
        let tagged_vlans = interface
            .tagged_vlans
            .into_iter()
            .filter_map(|vlan| vlan.id.inner().parse().ok().map(VlanId))
            .collect();
        let bridge = interface
            .bridge
            .and_then(|b| b.id.inner().parse().ok())
            .map(InterfaceId);
        let poe = interface.poe_mode.as_deref().and_then(|mode| match mode {
            "pse" => Some(PoeMode::Pse),
            "pd" => Some(PoeMode::Pd),
            _ => None,
        });
        let wireless_link = interface.wireless_link.map(|link| {
            let ends = [&link.interface_a.id, &link.interface_b.id]
                .map(|end| end.inner().parse().ok().map(InterfaceId));
            WirelessLinkEnd {
                id: link.id.inner().parse().unwrap_or_default(),
                peer: ends.into_iter().flatten().find(|end| *end != id),
                link: RadioLink {
                    ssid: link.ssid.into_boxed_str(),
                    encrypted: link
                        .auth_type
                        .as_deref()
                        .is_some_and(|auth| !auth.is_empty() && auth != "open"),
                    psk: Some(link.auth_psk)
                        .filter(|psk| !psk.is_empty())
                        .map(String::into_boxed_str),
                    country: link
                        .custom_field_data
                        .rf_country
                        .filter(|country| !country.is_empty()),
                    frequency_mode: link
                        .custom_field_data
                        .rf_frequency_mode
                        .filter(|mode| !mode.is_empty()),
                },
            }
        });
        let radio = interface
            .rf_role
            .as_deref()
            .and_then(|role| match role {
                "ap" => Some(RadioRole::Ap),
                "station" => Some(RadioRole::Station),
                _ => None,
            })
            .map(|role| Radio {
                role,
                frequency: interface.rf_channel_frequency.map(|f| f.0.round() as u32),
                channel_width: interface.rf_channel_width.map(|w| w.0.round() as u32),
                tx_power: interface
                    .tx_power
                    .and_then(|power| i8::try_from(power).ok()),
                link: wireless_link.as_ref().map(|end| end.link.clone()),
            });
        let mac = interface
            .primary_mac_address
            .map(|mac| mac.mac_address.to_ascii_uppercase().into_boxed_str());
        let macs = interface
            .mac_addresses
            .into_iter()
            .map(|mac| mac.mac_address.to_ascii_uppercase().into_boxed_str())
            .collect();
        self.interfaces.insert(
            id,
            Interface {
                name: interface.name.into_boxed_str(),
                label: interface.label.into_boxed_str(),
                device: device_id,
                external,
                port_type,
                vlan,
                tagged_vlans,
                ips,
                use_ospf,
                enable_dhcp_client,
                enable_dhcp_server,
                nat,
                internet,
                bench,
                bridge,
                cable: None,
                poe,
                passive_poe: interface
                    .poe_type
                    .as_deref()
                    .is_some_and(|poe_type| poe_type.starts_with("passive-")),
                mtu: interface.mtu.and_then(|mtu| u16::try_from(mtu).ok()),
                speed: interface.speed.and_then(|speed| speed.kbits()),
                duplex: match interface.duplex.as_deref() {
                    Some("half") => Some(Duplex::Half),
                    Some("full") => Some(Duplex::Full),
                    Some("auto") => Some(Duplex::Auto),
                    _ => None,
                },
                radio,
                wireless_link,
                sixty_ghz,
                mac,
                macs,
            },
        );
        if let Some(vlan_id) = vlan {
            self.interfaces_of_vlan
                .entry(vlan_id)
                .or_default()
                .insert(id);
        }
        Some(id)
    }

    /// The APs of each WLAN group, once every device is read.
    fn assign_aps(&mut self) {
        for (wlan, devices) in std::mem::take(&mut self.wlan_member_devices) {
            if let Some(group) = self.wlan_groups.get_mut(&wlan) {
                group.aps = devices.into_boxed_slice();
            }
        }
    }

    /// A VLAN group with its VLANs (the interfaces and WLANs in them read before) and its
    /// VXLAN.
    fn add_vlan_group(&mut self, vlan_group: fetch_topology::VlanGroup) {
        if let Some(vlan_group_id) = vlan_group.id.inner().parse().ok().map(VlanGroupId) {
            let vxlan = vlan_group.custom_field_data.vxlan_vni.map(|vni| {
                let vxlan_id = VxlanId(vlan_group_id.0);
                (vxlan_id, vni)
            });
            let mut vlan_ids = BTreeSet::new();
            for vlan in vlan_group.vlans {
                if let Some(vlan_id) = vlan.id.inner().parse().ok().map(VlanId) {
                    vlan_ids.insert(vlan_id);
                    if let Some(owner) = self.owner(vlan.owner.as_ref()) {
                        owner.vlans.push(vlan_id);
                    }
                    self.vlans.insert(
                        vlan_id,
                        VlanData {
                            name: vlan.name.into_boxed_str(),
                            vlan_id: vlan.vid as u16,
                            group: vlan_group_id,
                            terminations: Box::from_iter(
                                self.interfaces_of_vlan.remove(&vlan_id).unwrap_or_default(),
                            ),
                            vxlan: vxlan.map(|(vxlan_id, _)| vxlan_id),
                            wlans: Box::from_iter(
                                self.wlans_of_vlan.remove(&vlan_id).unwrap_or_default(),
                            ),
                        },
                    );
                }
            }
            if let Some((vxlan_id, vni)) = vxlan {
                self.vxlans.insert(
                    vxlan_id,
                    VxlanData {
                        name: vlan_group.name.clone().into_boxed_str(),
                        vni,
                        vlans: Box::from_iter(vlan_ids.iter().copied()),
                    },
                );
            }
            self.vlan_groups.insert(
                vlan_group_id,
                VlanGroupData {
                    name: vlan_group.name.into_boxed_str(),
                    vlans: Box::from_iter(vlan_ids),
                },
            );
        }
    }

    /// The ends of a circuit, each the other's peer where it has two, with its way.
    fn add_circuit(&mut self, circuit: fetch_topology::Circuit) {
        let path = geo_path(circuit.custom_field_data.geo_path.as_ref());
        let ends = circuit
            .terminations
            .iter()
            .filter_map(|end| end.id.inner().parse().ok().map(CircuitTerminationId))
            .collect::<Vec<_>>();
        for (index, id) in ends.iter().enumerate() {
            let peer = match ends.as_slice() {
                [a, z] => Some(if index == 0 { *z } else { *a }),
                _ => None,
            };
            self.circuit_terminations.insert(
                *id,
                CircuitTermination {
                    circuit: circuit.cid.as_str().into(),
                    peer,
                    cable: None,
                    path: path.clone(),
                },
            );
        }
    }

    /// A cable, noted at the ports it ends at.
    fn add_cable(&mut self, cable: fetch_topology::Cable) {
        if let Ok(cable_id) = cable.id.inner().parse().map(CableId) {
            let port_a: Box<[CablePort]> = cable
                .a_terminations
                .into_iter()
                .filter_map(termination_2_cable_port)
                .collect();
            let port_b: Box<[CablePort]> = cable
                .b_terminations
                .into_iter()
                .filter_map(termination_2_cable_port)
                .collect();
            for port in port_a.iter().chain(port_b.iter()) {
                match &port {
                    CablePort::Interface(if_id) => {
                        if let Some(interface) = self.interfaces.get_mut(if_id) {
                            interface.cable = Some(cable_id);
                        }
                    }
                    CablePort::FrontPort(fp_id) => {
                        if let Some(fp) = self.front_ports.get_mut(fp_id) {
                            fp.cable = Some(cable_id);
                        }
                    }
                    CablePort::RearPort(rp_id) => {
                        if let Some(rp) = self.rear_ports.get_mut(rp_id) {
                            rp.cable = Some(cable_id);
                        }
                    }
                    CablePort::CircuitTermination(ct_id) => {
                        if let Some(ct) = self.circuit_terminations.get_mut(ct_id) {
                            ct.cable = Some(cable_id);
                        }
                    }
                }
            }
            self.cables.insert(
                cable_id,
                Cable {
                    port_a,
                    port_b,
                    kind: cable.type_.filter(|kind| !kind.is_empty()).map(Into::into),
                },
            );
        }
    }

    fn add_prefix(&mut self, prefix_data: fetch_topology::Prefix) {
        if let (Ok(id), Ok(prefix)) = (
            prefix_data.id.inner().parse().map(IpPrefixId),
            prefix_data.prefix.parse::<IpNet>(),
        ) {
            self.prefix_idx.insert(prefix, id);
            let pool = prefix_data
                .tags
                .iter()
                .find_map(|tag| match tag.slug.as_str() {
                    "loopback" => Some(PrefixPool::Loopback),
                    "transfer" => Some(PrefixPool::Transfer),
                    "tunnel-endpoint" => Some(PrefixPool::TunnelEndpoint),
                    _ => None,
                });
            let dhcp_lease_time = prefix_data
                .custom_field_data
                .dhcp_lease_time
                .filter(|secs| *secs > 0)
                .map(|secs| std::time::Duration::from_secs(secs.into()));
            let has_tag = |slug: &str| prefix_data.tags.iter().any(|tag| tag.slug == slug);
            let ids = |ids: &Option<Box<[u32]>>| -> Box<[IpPrefixId]> {
                ids.iter().flatten().copied().map(IpPrefixId).collect()
            };
            let firewall = PrefixFirewall {
                guest: has_tag("guest"),
                protected: has_tag("protected"),
                guest_access: ids(&prefix_data.custom_field_data.guest_access),
                protected_access: ids(&prefix_data.custom_field_data.protected_access),
            };
            let scope = prefix_data.scope.as_ref().and_then(|scope| match scope {
                PrefixScope::Site(site) => site
                    .id
                    .inner()
                    .parse()
                    .ok()
                    .map(|id| Scope::Site(SiteId(id))),
                PrefixScope::Location(location) => location
                    .id
                    .inner()
                    .parse()
                    .ok()
                    .map(|id| Scope::Location(LocationId(id))),
                PrefixScope::Region(region) => {
                    let id = RegionId(region.id.inner().parse().ok()?);
                    self.regions.insert(id, region.name.as_str().into());
                    Some(Scope::Region(id))
                }
                PrefixScope::SiteGroup(group) => {
                    let id = SiteGroupId(group.id.inner().parse().ok()?);
                    self.site_groups.insert(id, group.name.as_str().into());
                    Some(Scope::SiteGroup(id))
                }
                PrefixScope::Other => None,
            });
            self.ip_prefixes.insert(
                id,
                IpPrefixData {
                    prefix,
                    addresses: Box::new([]),
                    children: Box::new([]),
                    parent: None,
                    ranges: Box::new([]),
                    pool,
                    scope,
                    dhcp_lease_time,
                    firewall,
                    bgp_groups: groups(&prefix_data.custom_field_data.bgp_groups),
                },
            );
        }
    }

    /// A range within one network, noted at its prefix.
    fn add_ip_range(&mut self, ip_range: fetch_topology::IpRange) {
        let is_dhcp = ip_range
            .role
            .map(|role| role.slug.as_str() == "dhcp")
            .unwrap_or(false);
        if let (Ok(id), Ok(start_addr), Ok(end_addr)) = (
            ip_range.id.inner().parse().map(IpRangeId),
            ip_range.start_address.parse::<IpNet>(),
            ip_range.end_address.parse::<IpNet>(),
        ) {
            let start_net = start_addr.trunc();
            let end_net = end_addr.trunc();
            if start_net == end_net {
                let prefix = self.prefix_idx.get(&start_net).copied();
                if let Some(prefix_id) = prefix {
                    self.ranges_of_prefix.entry(prefix_id).or_default().push(id);
                }
                self.ip_ranges.insert(
                    id,
                    IpRangeData {
                        is_dhcp,
                        net: start_net,
                        start: start_addr.addr(),
                        end: end_addr.addr(),
                        prefix,
                    },
                );
                self.ip_ranges_idx.entry(start_net).or_default().push(id);
            } else {
                log::error!(
                    "different ranges: start: {}, end: {} on {id:?}",
                    start_net,
                    end_net
                );
            }
        }
    }

    /// An address, with its interface and prefix.
    fn add_ip_address(&mut self, ip_addr_data: fetch_topology::IpAddress) {
        if let (Ok(id), Ok(ip)) = (
            ip_addr_data.id.inner().parse().map(IpAddressId),
            ip_addr_data.address.parse::<IpNet>(),
        ) {
            let prefix = self.prefix_idx.get(&ip.trunc()).copied();
            if let Some(prefix_id) = prefix {
                self.ip_addresses_of_prefix
                    .entry(prefix_id)
                    .or_default()
                    .push(id);
            }

            self.ip_addresses.insert(
                id,
                IpAddressData {
                    ip,
                    interface: self.interface_of_address.get(&id).copied(),
                    prefix,
                },
            );
        }
    }

    /// The topology: each prefix with its parent, children, ranges and addresses.
    fn build(
        mut self,
        fetch_time: Instant,
        source: super::Source,
        services: HashMap<ServiceId, ServiceData>,
        tunnels: HashMap<TunnelId, TunnelData>,
        aggregates: Box<[IpNet]>,
        management_proxy: Option<Box<str>>,
    ) -> Topology {
        let mut children_prefix = HashMap::<_, Vec<_>>::new();
        for (id, prefix_data) in &mut self.ip_prefixes {
            let mut prefix = prefix_data.prefix;
            while let Some(net_address) = prefix.supernet() {
                if let Some(parent_idx) = self.prefix_idx.get(&net_address) {
                    prefix_data.parent = Some(*parent_idx);
                    children_prefix.entry(*parent_idx).or_default().push(*id);
                    break;
                }
                prefix = net_address;
            }
        }
        // sorted: gathered from maps, they would come in another order on each fetch, and a
        // topology fetched again would never be the same (`Topology::changed_parts`)
        fn sorted<T: Ord>(mut ids: Vec<T>) -> Box<[T]> {
            ids.sort_unstable();
            ids.into_boxed_slice()
        }
        for (id, prefix) in &mut self.ip_prefixes {
            prefix.children = children_prefix.remove(id).map(sorted).unwrap_or_default();
            prefix.ranges = self
                .ranges_of_prefix
                .remove(id)
                .map(sorted)
                .unwrap_or_default();
            prefix.addresses = self
                .ip_addresses_of_prefix
                .remove(id)
                .map(sorted)
                .unwrap_or_default();
        }
        Topology {
            fetch_time,
            source: Some(source),
            planned: 0,
            management_proxy,
            devices: self.devices,
            sites: self
                .sites
                .into_iter()
                .map(|(id, site)| {
                    let data = SiteData {
                        name: site.name,
                        devices: site.devices.into_boxed_slice(),
                        auto_rollout: site.auto_rollout,
                        asn: site.asn,
                        regions: site.regions,
                        groups: site.groups,
                        position: site.position,
                    };
                    (id, data)
                })
                .collect(),
            interfaces: self.interfaces,
            front_ports: self.front_ports,
            rear_ports: self.rear_ports,
            circuit_terminations: self.circuit_terminations,
            cables: self.cables,
            vxlans: self.vxlans,
            wlan_groups: self.wlan_groups,
            wlan_groups_without_controller: self.wlan_groups_without_controller,
            wlans: self.wlans,
            vlan_groups: self.vlan_groups,
            vlans: self.vlans,
            ip_addresses: self.ip_addresses,
            ip_prefixes: self.ip_prefixes,
            ip_ranges: self.ip_ranges,
            ip_range_idx: self
                .ip_ranges_idx
                .into_iter()
                .map(|(id, ranges)| (id, ranges.into_boxed_slice()))
                .collect(),
            services,
            tunnels,
            aggregates,
            owners: self
                .owners
                .into_iter()
                .map(|(id, owner)| {
                    let data = OwnerData {
                        name: owner.name,
                        devices: owner.devices.into_boxed_slice(),
                        interfaces: owner.interfaces.into_boxed_slice(),
                        front_ports: owner.front_ports.into_boxed_slice(),
                        vlans: owner.vlans.into_boxed_slice(),
                    };
                    (id, data)
                })
                .collect(),
            locations: self.locations,
            regions: self.regions,
            site_groups: self.site_groups,
            findings: Box::default(),
        }
        .with_findings()
    }
}

/// NetBox's tunnels with their ends; an end at a device's interface names it, one elsewhere (a
/// virtual machine's) none.
/// The BGP groups of a custom field `bgp_groups`, sorted, without empty ones.
fn groups(field: &Option<Box<[Box<str>]>>) -> Box<[Box<str>]> {
    let mut groups = field
        .iter()
        .flatten()
        .filter(|group| !group.trim().is_empty())
        .cloned()
        .collect::<Vec<_>>();
    groups.sort();
    groups.dedup();
    groups.into()
}

fn tunnels(tunnel_list: Vec<fetch_topology::Tunnel>) -> HashMap<TunnelId, TunnelData> {
    tunnel_list
        .into_iter()
        .filter_map(|tunnel| {
            let id = tunnel.id.inner().parse().map(TunnelId).ok()?;
            let ends = tunnel
                .terminations
                .into_iter()
                .map(|end| {
                    let at_interface = end
                        .termination_type
                        .as_ref()
                        .is_some_and(|kind| kind.app_label == "dcim" && kind.model == "interface");
                    TunnelEnd {
                        // bit for bit: a helper's preview gives an interface it creates an id
                        // above `i32::MAX` (`ObjectId::preview_id`), NetBox's ids are below
                        interface: end
                            .termination_id
                            .filter(|_| at_interface)
                            .map(|id| InterfaceId(id as u32)),
                        role: end.role.into(),
                        outside_ip: end
                            .outside_ip
                            .and_then(|ip| ip.id.inner().parse().ok())
                            .map(IpAddressId),
                        endpoint: end
                            .custom_field_data
                            .endpoint
                            .filter(|endpoint| !endpoint.trim().is_empty()),
                        bgp_remote_asn: end.custom_field_data.bgp_remote_asn,
                    }
                })
                .collect();
            Some((
                id,
                TunnelData {
                    name: tunnel.name.into(),
                    status: tunnel.status.into(),
                    encapsulation: tunnel.encapsulation.into(),
                    tunnel_id: tunnel.tunnel_id.and_then(|id| u32::try_from(id).ok()),
                    description: tunnel.description.into(),
                    ends,
                    bgp_groups: groups(&tunnel.custom_field_data.bgp_groups),
                    ipsec: tunnel.ipsec_profile.map(ipsec_profile),
                },
            ))
        })
        .collect()
}

fn ipsec_profile(profile: fetch_topology::IpsecProfile) -> IpsecProfileData {
    let seconds = |value: Option<i32>| value.and_then(|value| u32::try_from(value).ok());
    IpsecProfileData {
        name: profile.name.into(),
        mode: profile.mode.into(),
        ike_version: u8::try_from(profile.ike_policy.version).unwrap_or_default(),
        ike_mode: profile.ike_policy.mode.map(Into::into),
        ike: profile
            .ike_policy
            .proposals
            .into_iter()
            .map(|proposal| IkeProposalData {
                authentication_method: proposal.authentication_method.into(),
                encryption: proposal.encryption_algorithm.into(),
                authentication: proposal.authentication_algorithm.map(Into::into),
                group: u32::try_from(proposal.group).unwrap_or_default(),
                lifetime: seconds(proposal.sa_lifetime),
            })
            .collect(),
        pfs_group: profile
            .ipsec_policy
            .pfs_group
            .and_then(|group| u32::try_from(group).ok()),
        esp: profile
            .ipsec_policy
            .proposals
            .into_iter()
            .map(|proposal| EspProposalData {
                encryption: proposal.encryption_algorithm.map(Into::into),
                authentication: proposal.authentication_algorithm.map(Into::into),
                lifetime: seconds(proposal.sa_lifetime_seconds),
            })
            .collect(),
    }
}

/// The NetBox services with tag `forward`, `guest` or `protected`: their addresses and ports,
/// and the device or site they belong to.
fn services(service_list: Vec<fetch_topology::Service>) -> HashMap<ServiceId, ServiceData> {
    service_list
        .into_iter()
        .filter_map(|service| {
            let has_tag = |slug: &str| service.tags.iter().any(|tag| tag.slug == slug);
            let tags = ServiceTags {
                forward: has_tag("forward"),
                guest: has_tag("guest"),
                protected: has_tag("protected"),
            };
            if tags == ServiceTags::default() {
                return None;
            }
            let id = service.id.inner().parse().map(ServiceId).ok()?;
            let ports = service
                .port_mappings
                .iter()
                .filter_map(|mapping| {
                    let port = mapping.parse::<ServicePort>().ok();
                    if port.is_none() {
                        log::error!("service {}: no port mapping {mapping:?}", service.name);
                    }
                    port
                })
                .collect();
            let (device, site) = match service.parent {
                Some(ServiceParent::Device(device)) => {
                    (device.id.inner().parse().map(DeviceId).ok(), None)
                }
                Some(ServiceParent::VirtualMachine(machine)) => {
                    let cluster_site = machine.cluster.and_then(|cluster| match cluster.scope? {
                        ClusterScope::Site(site) => Some(site.id),
                        ClusterScope::Other => None,
                    });
                    let site = machine.site.map(|site| site.id).or(cluster_site);
                    (
                        None,
                        site.and_then(|id| id.inner().parse().ok()).map(SiteId),
                    )
                }
                _ => (None, None),
            };
            let addresses = service
                .ipaddresses
                .iter()
                .filter_map(|address| address.id.inner().parse().map(IpAddressId).ok())
                .collect();
            Some((
                id,
                ServiceData {
                    name: service.name.into(),
                    device,
                    site,
                    addresses,
                    ports,
                    tags,
                },
            ))
        })
        .collect()
}

fn termination_2_cable_port(termination: CableTermination) -> Option<CablePort> {
    match termination {
        CableTermination::CircuitTermination(end) => end
            .id
            .inner()
            .parse()
            .ok()
            .map(CircuitTerminationId)
            .map(CablePort::CircuitTermination),
        CableTermination::FrontPort(port) => port
            .id
            .inner()
            .parse()
            .ok()
            .map(FrontPortId)
            .map(CablePort::FrontPort),
        CableTermination::Interface(interface) => interface
            .id
            .inner()
            .parse()
            .ok()
            .map(InterfaceId)
            .map(CablePort::Interface),
        CableTermination::RearPort(port) => port
            .id
            .inner()
            .parse()
            .ok()
            .map(RearPortId)
            .map(CablePort::RearPort),
        CableTermination::Other => None,
    }
}

/// `region` and the regions above it, as far as the query reaches.
fn regions_of(region: Option<&Region>) -> Box<[RegionId]> {
    std::iter::successors(region, |region| region.parent.as_deref())
        .filter_map(|region| region.id.inner().parse().ok().map(RegionId))
        .collect()
}
/// `group` and the site groups above it, as far as the query reaches.
fn groups_of(group: Option<&SiteGroup>) -> Box<[SiteGroupId]> {
    std::iter::successors(group, |group| group.parent.as_deref())
        .filter_map(|group| group.id.inner().parse().ok().map(SiteGroupId))
        .collect()
}
/// The slug of the topmost region above (or being) `region`, as far as the query
/// reaches (`Region`): the country.
fn country_of_region(region: &Region) -> Box<str> {
    let mut region = region;
    while let Some(parent) = &region.parent {
        region = parent;
    }
    region.slug.as_str().into()
}

/// The kind of a port by its NetBox interface type: every `…base-…` is ethernet (`2.5gbase-t`,
/// `25gbase-x-sfp28`), the IEEE 802.11 ones are radios. Any other (`lte`, `other` of a
/// Tinkerforge controller) is none the provisioner builds anything from, and no warning: there
/// is nothing to change in NetBox.
fn port_type(netbox_type: &str) -> Option<PortType> {
    match netbox_type {
        "bridge" => Some(PortType::Bridge),
        "virtual" => Some(PortType::Loopback),
        t if t.starts_with("ieee802.11") => Some(PortType::Wireless),
        t if t.contains("base-") => Some(PortType::Ethernet),
        _ => None,
    }
}

#[cfg(test)]
mod port_type_test {
    use super::port_type;
    use crate::topology::PortType;

    #[test]
    fn kinds_of_the_example_types() {
        for (netbox_type, expected) in [
            ("1000base-t", Some(PortType::Ethernet)),
            ("2.5gbase-t", Some(PortType::Ethernet)),
            ("25gbase-x-sfp28", Some(PortType::Ethernet)),
            ("10gbase-x-sfpp", Some(PortType::Ethernet)),
            ("ieee802.11ax", Some(PortType::Wireless)),
            ("bridge", Some(PortType::Bridge)),
            ("virtual", Some(PortType::Loopback)),
            ("lte", None),
            ("other", None),
        ] {
            assert_eq!(port_type(netbox_type), expected, "{netbox_type}");
        }
    }
}
