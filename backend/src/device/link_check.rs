//! Scope: „Strecke prüfen“: the state of one link of a device, read live at its ends, and pings
//! along it; not the interface view's live checks (`interface_live`), which read every row.
//!
//! A link of the interface view (E10, `docs/interface-view.md`): a direct link to another router,
//! or a radio link over two bridge devices. Each end the provisioner reaches is read (the port's
//! link and rate, at a radio the signal it hears the other at), and the device pings every other
//! device of the link at its address on it: ten normal pings (loss, round trip) and three of the
//! link's MTU that must not be fragmented, which show a way that doesn't carry it (RouterOS
//! answers „packet too large“ where the way out is smaller, CHR 7.24.6). Read only; nothing is
//! kept beyond the facts' usual ages.
use crate::{
    Error,
    device::{
        AccessibleDevice,
        access::{Row, field, observe},
        metrics::{EthernetLink, PortLink, WlanClient},
        uplink::rtt,
    },
    facts::Freshness,
    graphql::scalars::ScalarU64,
    topology::{
        InterfaceId,
        access::{DeviceTarget, device::DeviceAccess, interface::InterfaceAccess},
        findings::{DeviceRef, InterfaceRef, device_ref, interface_ref},
        interfaces::InterfaceTask,
    },
};
use async_graphql::SimpleObject;
use async_graphql::futures_util::future::join_all;
use mikrotik_model::action::{Ping, PingSized};
use std::{net::IpAddr, time::Duration};

/// How old the ends' readings may be: a check is asked for now.
const READ_AGE: Duration = Duration::from_secs(10);
/// The pings of the round trip, and of the full size.
const PINGS: u8 = 10;
const FULL_SIZE_PINGS: u8 = 3;
const PING_INTERVAL: Duration = Duration::from_millis(200);
/// A ping's rows take at most this long, else the device is taken as not answering.
const PING_TIMEOUT: Duration = Duration::from_secs(15);
/// RouterOS' MTU where NetBox gives none.
const DEFAULT_MTU: u16 = 1500;

/// A link checked: its ends in order from the device, and the pings to the others.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct LinkCheck {
    pub ends: Box<[LinkEnd]>,
    pub pings: Box<[LinkPing]>,
}

/// An end of the link: a port (or radio) and what its device reports there.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct LinkEnd {
    pub port: InterfaceRef,
    /// the device couldn't be read (no RouterOS, not reached)
    pub unread: bool,
    /// an Ethernet port: whether it has a link
    pub up: Option<bool>,
    /// its link's rate, while up
    pub rate_bits_per_second: Option<ScalarU64>,
    /// a radio: the signal it hears the other end at (dBm) and over the noise (dB)
    pub signal: Option<i16>,
    pub signal_to_noise: Option<i16>,
}

/// The pings from the device to another of the link, at its address on it.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct LinkPing {
    pub to: DeviceRef,
    pub address: Box<str>,
    pub sent: u32,
    pub received: u32,
    /// the average and longest round trip of the answered ones, milliseconds
    pub rtt_ms: Option<f64>,
    pub max_rtt_ms: Option<f64>,
    /// the size of the pings that must not be fragmented: the link's MTU
    pub size: u16,
    pub full_size_sent: u32,
    pub full_size_received: u32,
    /// the device couldn't send them: its way out is smaller („packet too large“)
    pub too_large: bool,
}

/// What the link consists of: its ends in order and the devices to ping with their address.
struct Layout {
    ends: Vec<InterfaceAccess>,
    targets: Vec<(DeviceAccess, IpAddr)>,
}

impl AccessibleDevice {
    /// „Strecke prüfen“ of the row of `interface` (its interface): a direct link or a radio
    /// link; refused for any other row.
    pub async fn check_link(&self, interface: u32) -> Result<LinkCheck, Error> {
        let layout = layout(&self.device_config, interface)?;
        let mtu = layout
            .ends
            .first()
            .and_then(InterfaceAccess::mtu)
            .unwrap_or(DEFAULT_MTU);
        let pings = join_all(
            layout
                .targets
                .iter()
                .map(|(device, address)| self.ping_along(device, *address, mtu)),
        );
        let ends = join_all(layout.ends.iter().map(|end| self.link_end(end)));
        let (pings, ends) = tokio::join!(pings, ends);
        Ok(LinkCheck {
            ends: ends.into(),
            pings: pings.into(),
        })
    }

    async fn ping_along(&self, device: &DeviceAccess, address: IpAddr, mtu: u16) -> LinkPing {
        let reader = self.reader().at(Freshness::MaxAge(Duration::ZERO));
        let normal = Ping {
            address,
            count: PINGS,
            interval: PING_INTERVAL,
        };
        let full = PingSized {
            address,
            count: FULL_SIZE_PINGS,
            interval: PING_INTERVAL,
            size: mtu,
            do_not_fragment: true,
        };
        let rows = |result: Result<Result<Vec<Row>, Error>, _>| result.ok().and_then(Result::ok);
        let normal = rows(tokio::time::timeout(PING_TIMEOUT, observe(&reader, &normal)).await)
            .unwrap_or_default();
        let full = rows(tokio::time::timeout(PING_TIMEOUT, observe(&reader, &full)).await)
            .unwrap_or_default();
        let count = |rows: &[Row], name| {
            rows.last()
                .and_then(|row| field(row, name))
                .and_then(|value| value.parse().ok())
                .unwrap_or(0)
        };
        let millis = |name| {
            normal
                .last()
                .and_then(|row| field(row, name))
                .and_then(rtt)
                .map(|rtt| rtt.as_secs_f64() * 1000.0)
        };
        let received = count(&normal, "received");
        LinkPing {
            to: device_ref(device),
            address: address.to_string().into(),
            sent: count(&normal, "sent"),
            received,
            rtt_ms: (received > 0).then(|| millis("avg-rtt")).flatten(),
            max_rtt_ms: (received > 0).then(|| millis("max-rtt")).flatten(),
            size: mtu,
            full_size_sent: count(&full, "sent"),
            full_size_received: count(&full, "received"),
            too_large: full.iter().any(|row| {
                field(row, "status").is_some_and(|status| status.starts_with("packet too large"))
            }),
        }
    }

    /// What the device of `end` reports at it: this device's from its own login, another's
    /// over a login of its own.
    async fn link_end(&self, end: &InterfaceAccess) -> LinkEnd {
        let unread = LinkEnd {
            port: interface_ref(end),
            unread: true,
            up: None,
            rate_bits_per_second: None,
            signal: None,
            signal_to_noise: None,
        };
        let Some(device) = end.device().filter(DeviceAccess::has_routeros) else {
            return unread;
        };
        let read = async {
            let own;
            let reached = if device.id() == self.device_config.id() {
                self
            } else {
                own = device
                    .connect(DeviceTarget::default())
                    .await?
                    .ok_or(Error::MissingCredentials)?;
                &own
            };
            reached.link_end_reading(end).await
        };
        read.await.unwrap_or(unread)
    }

    async fn link_end_reading(&self, end: &InterfaceAccess) -> Result<LinkEnd, Error> {
        let freshness = Freshness::MaxAge(READ_AGE);
        let name = end.name();
        let mut reading = LinkEnd {
            port: interface_ref(end),
            unread: false,
            up: None,
            rate_bits_per_second: None,
            signal: None,
            signal_to_noise: None,
        };
        if end.radio().is_some() || end.has_wireless_link() {
            let clients = self.wlan_clients(freshness).await?;
            // the other end as this radio hears it: an AP's station, a station's AP; the radio
            // under the name the config gives it (`w01`), else NetBox's
            let generated = end.interface_name().map(|name| name.to_string());
            if let Some(client) = clients.iter().find(|client| {
                radio_named(client, name)
                    || generated
                        .as_deref()
                        .is_some_and(|generated| radio_named(client, generated))
            }) {
                reading.signal = Some(client.signal);
                reading.signal_to_noise = client.signal_to_noise;
            }
            return Ok(reading);
        }
        let links = self.port_links(freshness).await?;
        if let Some(link) = links.iter().find(|link| port_named(link, name)) {
            reading.up = Some(link.up);
            let ethernet = self.metrics(freshness).await?.ethernet;
            reading.rate_bits_per_second = ethernet
                .iter()
                .find(|ethernet: &&EthernetLink| ethernet.name == link.name)
                .and_then(|ethernet| ethernet.rate_bits_per_second)
                .map(ScalarU64);
        }
        Ok(reading)
    }
}

/// A port the device reports under NetBox's `name`, or under the name the config gave it.
fn port_named(link: &PortLink, name: &str) -> bool {
    &*link.name == name || link.default_name.as_deref() == Some(name)
}

/// A WLAN client at the radio RouterOS names `name`.
fn radio_named(client: &WlanClient, name: &str) -> bool {
    &*client.interface == name
}

/// The ends and ping targets of the link at `interface`'s row of `device`.
fn layout(device: &DeviceAccess, interface: u32) -> Result<Layout, Error> {
    let topology = device.topology();
    let view = device.interface_view();
    let row = view
        .rows
        .iter()
        .find(|row| row.interface.id == interface)
        .ok_or(Error::UnknownInterface(interface))?;
    let get = |port: &InterfaceRef| topology.get_interface_by_id(InterfaceId(port.id));
    let mut ends = Vec::new();
    let mut targets = Vec::new();
    // the far port's IPv4 in the network of `near`, where the device reaches it
    let target = |far: &InterfaceAccess, near: &InterfaceAccess| {
        let far_device = far.device()?;
        let networks = near
            .ips()
            .iter()
            .filter_map(|ip| ip.net())
            .collect::<Vec<_>>();
        let address = far
            .ips()
            .iter()
            .filter_map(|ip| ip.addr())
            .find(|address| networks.iter().any(|net| net.contains(address)))
            .or_else(|| {
                far_device
                    .primary_ip_v4()
                    .and_then(|primary| primary.addr())
            });
        address.map(|address| (far_device, address))
    };
    let own = get(&row.interface).ok_or(Error::UnknownInterface(interface))?;
    match row.task {
        InterfaceTask::Direct => {
            let far = row
                .far_ends
                .iter()
                .filter_map(get)
                .find(|far| far.device().is_some_and(|d| d.has_routeros()))
                .ok_or(Error::UnknownInterface(interface))?;
            // the port cabled to it: the row's interface, or a port of its bridge
            let port = std::iter::once(row.interface.clone())
                .chain(row.ports.iter().cloned())
                .filter_map(|port| get(&port))
                .find(|port| port.connected_interfaces().contains(&far))
                .unwrap_or_else(|| own.clone());
            targets.extend(target(&far, &own));
            ends.extend([port, far]);
        }
        InterfaceTask::RadioLink => {
            let path = row
                .radio_path
                .as_ref()
                .ok_or(Error::UnknownInterface(interface))?;
            let along = [
                &path.router_port,
                &path.bridge_port,
                &path.radio,
                &path.peer_radio,
                &path.peer_bridge_port,
                &path.peer_router_port,
            ];
            ends.extend(along.into_iter().flatten().filter_map(get));
            // the bridge devices at their primary IPv4, the far router on the segment
            for bridge in [&path.radio, &path.peer_radio]
                .into_iter()
                .flatten()
                .filter_map(get)
                .filter_map(|radio| radio.device())
            {
                if bridge.id() != device.id()
                    && let Some(address) = bridge.primary_ip_v4().and_then(|ip| ip.addr())
                {
                    targets.push((bridge, address));
                }
            }
            if let Some(far) = path.peer_router_port.as_ref().and_then(get)
                && far.device().is_some_and(|d| d.id() != device.id())
            {
                targets.extend(target(&far, &own));
            }
        }
        _ => return Err(Error::NotALink(row.interface.name.clone())),
    }
    Ok(Layout { ends, targets })
}

#[cfg(test)]
mod test;
