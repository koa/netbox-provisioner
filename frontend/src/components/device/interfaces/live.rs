//! Scope: The live checks of the interface view's rows; not the rows (`rows`).
//!
//! The live checks of the rows (`AccessibleDevice.interfaceLive`): who the device sees at a
//! row's ports, its OSPF neighbors there, the bridge devices of a radio link answering. Read
//! after the view, in a subscription of their own (a job on the device or a change in NetBox
//! brings them anew), with the time they were read; the neighbor findings are those of
//! `neighborFindings`, so `components::neighbors` words them.
use super::rows::{self, Action};
use crate::components::widgets::facts::Facts;
use crate::target::SelectedTarget;
use crate::{
    components::neighbors::{neighbor_finding_list, seen_list},
    error::FrontendError,
    graphql::{
        authenticated::{
            interface_live::{
                BridgeAnswer, DeviceOnlyAddress as DeviceOnly, DeviceOnlyLease,
                InterfaceLiveSubscription, InterfaceLiveVariables, MovedPortLive, OspfNeighbor,
                PoeMismatch, RefreshInterfaceLive, RefreshInterfaceLiveVariables,
            },
            neighbor_findings::{NeighborFinding, SeenNeighbor as Seen},
            types::{DeviceRef as Device, PoeProblem, Severity},
        },
        live::{Subscription, watch},
        request,
    },
    i18n::interfaces as t,
    reading_time::read_at,
};
use cynic::{MutationBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{DescriptionGroup, Icon, Spinner, SpinnerSize};
use std::{collections::HashMap, rc::Rc};
use yew::{Component, Html, html, html::Scope, platform::spawn_local};

/// The live checks of the device.
#[derive(Debug, Clone, PartialEq)]
pub enum Live {
    Pending,
    /// the device couldn't be asked, and why
    Unchecked(String),
    Checked(Rc<Checked>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// when the device was read (milliseconds since the epoch)
    pub read_at: f64,
    /// by the row's interface
    pub rows: HashMap<i32, Rc<LiveRow>>,
    pub other_findings: Box<[NeighborFinding]>,
    /// the addresses only the device has on an interface of no row
    pub other_addresses: Box<[DeviceOnly]>,
    /// the static leases only the device has of a server on no row
    pub other_leases: Box<[DeviceOnlyLease]>,
}

/// What a row's live checks say.
#[derive(Debug, Clone, PartialEq)]
pub enum RowLive {
    Pending,
    Unchecked,
    Checked(Rc<LiveRow>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveRow {
    pub seen: Box<[Seen]>,
    pub ospf: Box<[OspfNeighbor]>,
    pub ospf_missing: Box<[Device]>,
    /// an adjacency where NetBox has no `ospf`: the next apply cuts it
    pub ospf_untagged: bool,
    pub bridges: Box<[BridgeAnswer]>,
    pub findings: Box<[NeighborFinding]>,
    /// the addresses only the device has there: the next apply removes them
    pub device_only: Box<[DeviceOnly]>,
    /// the static leases only the device has there: the next apply removes them
    pub device_only_leases: Box<[DeviceOnlyLease]>,
    /// its ports whose PoE mode in NetBox the device contradicts
    pub poe: Box<[PoeMismatch]>,
    /// its port, whose generated name the device carries under another factory name: nothing
    /// is generated
    pub moved: Box<[MovedPortLive]>,
    /// what the findings suggest, as the row's actions
    pub actions: Box<[Action]>,
    /// what fails at the row, one severity per failure (`LiveRow.severities`); empty: in
    /// order
    pub severities: Box<[Severity]>,
}

impl Live {
    /// The checks of the row of `interface`.
    pub fn row(&self, interface: i32) -> RowLive {
        match self {
            Live::Pending => RowLive::Pending,
            Live::Unchecked(_) => RowLive::Unchecked,
            Live::Checked(checked) => checked
                .rows
                .get(&interface)
                .cloned()
                .map_or(RowLive::Unchecked, RowLive::Checked),
        }
    }
}

/// The row's live checks in its opened view.
pub fn details(netbox: &str, live: &RowLive, device: impl Fn(&Device) -> Html) -> Html {
    let row = match live {
        RowLive::Pending => {
            return html!(<p class="pf-v6-u-text-color-subtle"><Spinner size={SpinnerSize::Sm}/>{" "}{t::LIVE_PENDING}</p>);
        }
        RowLive::Unchecked => {
            return html!(<p class="pf-v6-u-text-color-subtle">{t::LIVE_UNCHECKED}</p>);
        }
        RowLive::Checked(row) => row,
    };
    let ok = |good: bool| {
        if good {
            html!(<span class="pf-v6-u-text-color-status-success">{Icon::CheckCircle}</span>)
        } else {
            html!(<span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationCircle}</span>)
        }
    };
    html! {<>
        <Facts>
            <DescriptionGroup term={t::SEES}>
                if row.seen.is_empty() {
                    {t::SEES_NOBODY}
                } else {
                    {seen_list(netbox, &row.seen)}
                }
            </DescriptionGroup>
            if !row.ospf.is_empty() || !row.ospf_missing.is_empty() {
                <DescriptionGroup term={t::OSPF}>
                    { for row.ospf.iter().map(|n| html! {
                        <div>
                            {ok(n.adjacent)}{" "}
                            { match &n.device {
                                Some(d) => device(d),
                                None => html!({ &n.router_id }),
                            } }
                            {" "}{t::ospf_state(&n.instance, &n.state)}
                        </div>
                    }) }
                    { for row.ospf_missing.iter().map(|d| html! {
                        <div>{ok(false)}{" "}{t::OSPF_MISSING}{" "}{device(d)}</div>
                    }) }
                    if row.ospf_untagged {
                        <div>
                            <span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationTriangle}</span>{" "}
                            {t::OSPF_UNTAGGED}
                        </div>
                    }
                </DescriptionGroup>
            }
            if !row.bridges.is_empty() {
                <DescriptionGroup term={t::BRIDGES}>
                    { for row.bridges.iter().map(|b| html! {
                        <div>
                            if let Some(address) = &b.address {
                                {ok(b.answers)}{" "}{device(&b.device)}{" "}
                                {t::bridge_answer(address, b.answers)}
                            } else {
                                {device(&b.device)}{" "}{t::BRIDGE_NO_ADDRESS}
                            }
                        </div>
                    }) }
                </DescriptionGroup>
            }
            if !row.device_only.is_empty() {
                <DescriptionGroup term={t::DEVICE_ONLY}>{device_only_list(&row.device_only, &device)}</DescriptionGroup>
            }
            if !row.device_only_leases.is_empty() {
                <DescriptionGroup term={t::LEASES_DEVICE_ONLY}>{device_only_lease_list(&row.device_only_leases, &device)}</DescriptionGroup>
            }
            if !row.poe.is_empty() {
                <DescriptionGroup term={t::POE}>
                    { for row.poe.iter().map(|m| html! {
                        <div>
                            <span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationTriangle}</span>{" "}
                            {t::poe_mismatch(
                                &m.port.name,
                                match m.problem {
                                    PoeProblem::NoPoeOut => t::PoeMismatch::NoPoeOut,
                                    PoeProblem::NoLoad => t::PoeMismatch::NoLoad,
                                    PoeProblem::PdMissing => t::PoeMismatch::PdMissing,
                                    PoeProblem::FeedsInstead => t::PoeMismatch::FeedsInstead,
                                    // `mismatches()` never produces this (device::poe::feeding,
                                    // for the network map); unreachable here, but the enum is
                                    // shared and must still match exhaustively.
                                    PoeProblem::Undocumented | PoeProblem::Other => t::PoeMismatch::Other,
                                },
                                m.status.as_ref().map(crate::i18n::poe::status),
                            )}
                        </div>
                    }) }
                </DescriptionGroup>
            }
            if !row.moved.is_empty() {
                <DescriptionGroup term={t::MOVED}>
                    { for row.moved.iter().map(|moved| html! {
                        <div>
                            <span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationCircle}</span>{" "}
                            {t::moved_port(&moved.name, &moved.default_name)}
                        </div>
                    }) }
                </DescriptionGroup>
            }
        </Facts>
        if !row.findings.is_empty() {
            {neighbor_finding_list(netbox, &row.findings)}
        }
    </>}
}

/// Addresses only the device has, each with where NetBox has it instead.
pub fn device_only_list(addresses: &[DeviceOnly], device: impl Fn(&Device) -> Html) -> Html {
    html! {
        { for addresses.iter().map(|a| html! {
            <div>
                <span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationTriangle}</span>{" "}
                {t::device_only(&a.address, &a.interface_name, a.disabled)}
                if let Some(elsewhere) = &a.elsewhere {
                    {" "}{t::DEVICE_ONLY_ELSEWHERE}{" "}{device(elsewhere)}
                } else if a.unassigned {
                    {" "}{t::DEVICE_ONLY_UNASSIGNED}
                }
            </div>
        }) }
    }
}

/// Static leases only the device has, each with what a takeover can't keep and where NetBox
/// has the address instead.
pub fn device_only_lease_list(
    leases: &[DeviceOnlyLease],
    device: impl Fn(&Device) -> Html,
) -> Html {
    html! {
        { for leases.iter().map(|l| html! {
            <div>
                <span class="pf-v6-u-text-color-status-danger">{Icon::ExclamationTriangle}</span>{" "}
                {t::device_only_lease(
                    &l.address,
                    l.mac.as_deref().or(l.client_id.as_deref()).unwrap_or_default(),
                    l.name.as_deref(),
                    l.disabled,
                )}
                if !l.settings.is_empty() {
                    {" "}{t::lease_settings_lost(&l.settings)}
                }
                if let Some(elsewhere) = &l.elsewhere {
                    {" "}{t::DEVICE_ONLY_ELSEWHERE}{" "}{device(elsewhere)}
                } else if l.unassigned {
                    {" "}{t::DEVICE_ONLY_UNASSIGNED}
                } else if l.mac.is_none() {
                    {" "}{t::LEASE_BY_CLIENT_ID}
                }
            </div>
        }) }
    }
}

/// Subscribes to the live checks for a card of `scope`, which gets each answer by `deliver`.
pub fn subscribe_live<C: Component>(
    scope: &Scope<C>,
    id: u32,
    target: SelectedTarget,
    deliver: impl Fn(Live) + 'static,
) -> Subscription {
    let variables = InterfaceLiveVariables {
        id: id as i32,
        target: target.input(),
    };
    watch(
        scope,
        InterfaceLiveSubscription::build(variables),
        move |response| {
            // `access` is null where the device can't be reached, the error says why
            let live = match response {
                Ok(response) => match response.data.and_then(|data| Checked::of(data, id)) {
                    Some(checked) => Live::Checked(Rc::new(checked)),
                    None => Live::Unchecked(
                        FrontendError::Graphql(response.errors.unwrap_or_default()).message(),
                    ),
                },
                Err(error) => Live::Unchecked(error.message()),
            };
            deliver(live);
        },
    )
}

/// Drops the device's live checks: the subscriptions read them anew. A failure comes to
/// `deliver`.
pub fn check_again<C: Component>(scope: Scope<C>, id: u32, deliver: impl Fn(Live) + 'static) {
    spawn_local(async move {
        let refresh = RefreshInterfaceLive::build(RefreshInterfaceLiveVariables { id: id as i32 });
        if let Err(error) = request(scope, refresh).await {
            deliver(Live::Unchecked(error.message()));
        }
    });
}

impl Checked {
    /// `None` where the device has no access (not reachable).
    fn of(data: InterfaceLiveSubscription, device_id: u32) -> Option<Checked> {
        let access = data.topology.device_by_id?.access?;
        let live = access.interface_live;
        let rows = live
            .rows
            .into_iter()
            .map(|row| {
                let live = LiveRow {
                    seen: row.seen.into(),
                    ospf: row.ospf.into(),
                    ospf_missing: row.ospf_missing.into(),
                    ospf_untagged: row.ospf_untagged,
                    bridges: row.bridges.into(),
                    findings: row.findings.into(),
                    device_only: row.device_only_addresses.into(),
                    device_only_leases: row.device_only_leases.into(),
                    poe: row.poe.into(),
                    moved: row.moved.into(),
                    actions: row
                        .actions
                        .into_iter()
                        .filter_map(|action| rows::action(action, device_id))
                        .collect(),
                    severities: row.severities.into(),
                };
                (row.interface, Rc::new(live))
            })
            .collect();
        Some(Checked {
            read_at: read_at(access.interface_live_age),
            rows,
            other_findings: live.other_findings.into(),
            other_addresses: live.other_addresses.into(),
            other_leases: live.other_leases.into(),
        })
    }
}
