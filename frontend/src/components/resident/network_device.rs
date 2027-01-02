//! Scope: The devices in one of a resident's networks as they are shown: a table of a
//! network's, a list item of one behind a port; not reading them (`network_devices`,
//! `components::resident`).
use crate::{
    components::{findings::interface_ref, widgets::table::plain_head},
    graphql::resident::live::NetworkDevice,
    i18n::{resident as t, wlan_band},
};
use patternfly_yew::prelude::{ComposableTable, TableBody, TableData, TableMode, TableRow};
use yew::{Html, Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct NetworkDeviceProps {
    pub device: NetworkDevice,
}

/// The name its DHCP client sent.
fn name(device: &NetworkDevice) -> &str {
    device.hostname.as_deref().unwrap_or(t::NO_HOSTNAME)
}

/// Its address, else its MAC, with the MAC as tooltip saying whether the device made it up (a
/// phone's private address).
fn address(device: &NetworkDevice) -> Html {
    let address = device.address.as_deref().unwrap_or(&device.mac_address);
    let random = u8::from_str_radix(device.mac_address.get(..2).unwrap_or_default(), 16)
        .is_ok_and(|first| first & 2 != 0);
    html! {
        <code title={t::mac_title(&device.mac_address, random)} class="sock-address">
            {address}
        </code>
    }
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct NetworkDeviceTableProps {
    pub devices: Vec<NetworkDevice>,
}

/// The devices of a network as a table of two columns, narrow enough for the card on a phone:
/// the name with the address below it, and the access point with band and signal below it
/// where it is in the WLAN; where a device has the switch port it is plugged in at (an admin's
/// view), a third column with it.
#[function_component(NetworkDeviceTable)]
pub fn network_device_table(props: &NetworkDeviceTableProps) -> Html {
    let with_ports = props.devices.iter().any(|device| device.port.is_some());
    let rows = props.devices.iter().map(|device| {
        let wlan = match &device.wlan {
            Some(wlan) => {
                let band = wlan.band.as_ref().map(wlan_band::band).unwrap_or_default();
                let access_point = match wlan.access_point.as_str() {
                    "" => t::NONE,
                    access_point => access_point,
                };
                html! {
                    <>
                        {access_point}<br/>
                        <small>{t::wlan_signal(&band, wlan.signal)}</small>
                    </>
                }
            }
            None => html!({ t::NONE }),
        };
        html! {
            <TableRow key={device.mac_address.clone()}>
                <TableData data_label={t::COL_DEVICE}>
                    {name(device)}<br/><small>{address(device)}</small>
                </TableData>
                <TableData data_label={t::COL_WLAN}>{wlan}</TableData>
                if with_ports {
                    <TableData data_label={t::COL_PORT}>
                        { match &device.port {
                            Some(port) => interface_ref(port),
                            None => html!({ t::NONE }),
                        } }
                    </TableData>
                }
            </TableRow>
        }
    });
    let head: &[&str] = match with_ports {
        true => &[t::COL_DEVICE, t::COL_WLAN, t::COL_PORT],
        false => &[t::COL_DEVICE, t::COL_WLAN],
    };
    html! {
        <ComposableTable mode={TableMode::Compact}>
            {plain_head(head)}
            <TableBody>{ for rows }</TableBody>
        </ComposableTable>
    }
}

/// A device as a list item: the name its DHCP client sent, its address with the MAC as tooltip
/// (saying whether the device made the MAC up), and how it is connected.
#[function_component(NetworkDeviceItem)]
pub fn network_device_item(props: &NetworkDeviceProps) -> Html {
    let device = &props.device;
    let wlan = device
        .wlan
        .as_ref()
        .map(|wlan| {
            let band = wlan.band.as_ref().map(wlan_band::band).unwrap_or_default();
            t::wlan_connection(&wlan.access_point, &band, wlan.signal)
        })
        .unwrap_or_default();
    html! {
        <li>
            {name(device)}{" "}{address(device)}{" "}<small>{wlan}</small>
        </li>
    }
}
