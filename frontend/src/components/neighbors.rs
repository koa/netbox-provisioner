//! Scope: What the devices see at their ports against NetBox's cables, for a site or a device; not
//! asking for it (`site::neighbor_check`).
//!
//! What the devices see at their ports against NetBox's cables, worded with links to the devices
//! and ports in the provisioner:
//! for the site's neighbor check (`site::neighbor_check`) and the live checks of a device's
//! interfaces (`device::interfaces`).
use crate::{
    components::findings::{device_ref, interface_ref, severity_label},
    graphql::authenticated::{
        neighbor_findings::{
            NeighborFinding as Finding, NeighborFindingKind as Kind, SeenNeighbor as Seen,
        },
        types::{InterfaceRef as Interface, PortRef as Port},
    },
    i18n::neighbors as t,
    routes::{AppRoute, PortView},
};
use patternfly_yew::prelude::{List, ListItem, ListType};
use yew::{Html, html, html_nested};
use yew_nested_router::components::Link;

/// A neighbor finding in words.
pub fn describe(_netbox: &str, kind: &Kind) -> Html {
    Links.describe(kind)
}

/// Neighbor findings as a list, the worst first (the interface view's live checks); without
/// taking a cable over, the row's actions do that.
pub fn neighbor_finding_list(_netbox: &str, findings: &[Finding]) -> Html {
    let links = Links;
    html! {
        <List r#type={ListType::Bordered}>
            { for findings.iter().map(|finding| html_nested! {
                <ListItem>
                    <div class="finding">
                        {severity_label(finding.severity)}
                        <span>{links.describe(&finding.kind)}</span>
                    </div>
                </ListItem>
            }) }
        </List>
    }
}

/// Who the device sees, linked into NetBox.
pub fn seen_list(_netbox: &str, seen: &[Seen]) -> Html {
    Links.seen(seen)
}

/// Links to the devices and ports the findings name, in the provisioner.
struct Links;

impl Links {
    fn interface(&self, interface: &Interface) -> Html {
        interface_ref(interface)
    }
    /// the port as the device names it, linked to its page where NetBox has it
    fn port(&self, port: &Port) -> Html {
        match &port.interface {
            Some(interface) if interface.device.site.is_some() => {
                let to = AppRoute::port(
                    interface.device.id as u32,
                    interface.id as u32,
                    PortView::Overview,
                );
                html!(<Link<AppRoute> {to}>{port.name.clone()}</Link<AppRoute>>)
            }
            _ => html!({ port.name.clone() }),
        }
    }
    /// as the device reports it (its identity and port), linked to what NetBox has of it
    fn seen_one(&self, seen: &Seen) -> Html {
        let named = |device: &crate::graphql::authenticated::types::DeviceRef| {
            device_ref(&crate::graphql::authenticated::types::DeviceRef {
                name: seen.identity.clone(),
                ..device.clone()
            })
        };
        match (&seen.interface, &seen.device) {
            (Some(interface), _) => {
                let port = self.port(&Port {
                    name: seen.interface_name.clone(),
                    interface: Some(interface.clone()),
                });
                html!(<>{named(&interface.device)}{" "}{port}</>)
            }
            (None, Some(device)) => {
                html!(<>{named(device)}{format!(" {}", seen.interface_name)}</>)
            }
            (None, None) => {
                html!({ t::unknown(&seen.identity, &seen.interface_name, &seen.board) })
            }
        }
    }
    fn seen(&self, seen: &[Seen]) -> Html {
        t::seen(seen.iter().map(|s| self.seen_one(s)).collect())
    }

    fn describe(&self, kind: &Kind) -> Html {
        match kind {
            Kind::CableMissing(f) => t::cable_missing(self.port(&f.port), self.seen(&f.seen)),
            Kind::CableElsewhere(f) => t::cable_elsewhere(
                self.port(&f.port),
                self.interface(&f.far_end),
                self.seen(&f.seen),
            ),
            Kind::OtherFarPort(f) => t::other_far_port(
                self.port(&f.port),
                self.interface(&f.far_end),
                self.seen_one(&f.seen),
            ),
            Kind::NeighborNotSeen(f) => t::not_seen(self.port(&f.port), self.interface(&f.far_end)),
            Kind::NeighborsNotInNetbox(f) => {
                t::not_in_netbox(self.port(&f.port), self.seen(&f.seen))
            }
            Kind::DiscoveryOff(f) => html!({ t::discovery_off(&f.list) }),
            Kind::Unknown => html!({ crate::i18n::findings::UNKNOWN }),
        }
    }
}
