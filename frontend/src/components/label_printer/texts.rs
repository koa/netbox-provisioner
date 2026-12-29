//! Scope: What the label of a device can say, and the address its QR code leads to; nothing
//! else.
use super::LabelText;
use crate::{i18n::label_printer as t, routes::AppRoute};
use std::rc::Rc;
use yew_nested_router::target::Target;

/// What is known of a device for its label.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceLabel<'a> {
    pub name: &'a str,
    /// where it is: its location path, else its site
    pub place: Option<&'a str>,
    /// its primary addresses in NetBox
    pub ipv4: Option<&'a str>,
    pub ipv6: Option<&'a str>,
    /// what its QR code holds ([`device_url`])
    pub url: Option<&'a str>,
}

/// The choices for a device's label: its name; its name above its place; its name and IPv4
/// above its IPv6 (those known); and its name beside a QR code leading to its page, as far as
/// they are known. Never more than two lines. The name alone is the first, preselected.
pub fn device_texts(device: &DeviceLabel) -> Rc<[LabelText]> {
    let name = device.name;
    let first = match device.ipv4 {
        Some(ipv4) => format!("{name} – {ipv4}"),
        None => name.to_string(),
    };
    let addresses = (device.ipv4.is_some() || device.ipv6.is_some()).then(|| {
        LabelText::new(
            t::VARIANT_ADDRESSES,
            std::iter::once(first).chain(device.ipv6.map(str::to_string)),
        )
    });
    std::iter::once(LabelText::new(t::VARIANT_NAME, [name]))
        .chain(
            device
                .place
                .map(|place| LabelText::new(t::VARIANT_PLACE, [name, place])),
        )
        .chain(addresses)
        .chain(
            device
                .url
                .map(|url| LabelText::new(t::VARIANT_QR, [name]).with_qr(url)),
        )
        .collect()
}

/// The address of the device `id` at the provisioner at `origin` (`https://host`): its id
/// only, so it stays valid when the device is renamed or moves to another site; the page there
/// finds its site and goes on to it.
pub fn device_url(origin: &str, id: u32) -> String {
    let path = AppRoute::Device { id }.render_path().join("/");
    format!("{}/{path}", origin.trim_end_matches('/'))
}
