//! Scope: The admins' page „Zustand“ (`/condition`); nothing else.
//!
//! What to check or maintain in the network, most urgent first, each finding linking its
//! device; below, the routers' health and resources, shown, not judged
//! (`networkCondition`, `docs/concepts/monitoring.md`). Read once on opening and on „Neu lesen“:
//! it reads every router, up to 30 s old where the network map read it just before.
use crate::{
    components::device_link::DeviceLink,
    error::{FrontendError, ServerProblem},
    graphql::{
        authenticated::{
            condition::{Condition, ConditionFinding, ConditionKind, NetworkCondition},
            network_map::{MapEdgeKind, MapNodeDetails, MapResources},
            types::{DeviceRef, InterfaceRef, PoeProblem},
        },
        request,
    },
    target::shared::{self, Change},
};
use cynic::QueryBuilder;
use i18n::{condition as t, network_map as map};
use patternfly_yew::prelude::{
    Alert, AlertType, Card, CardBody, CardHeader, CardTitle, Color, Icon, Label, Spinner,
    SpinnerSize,
};
use yew::{Component, Context, Html, classes, html, platform::spawn_local};

pub struct ConditionPage {
    condition: Option<Result<NetworkCondition, FrontendError>>,
    /// „Neu lesen“ in the head (`target::shared`)
    watching: u64,
    /// the routers' column sorted by, and whether ascending
    sort: (Column, bool),
}

pub enum ConditionMsg {
    Load,
    Loaded(Result<NetworkCondition, FrontendError>),
    Shared(Change),
    /// sort the routers by this column; again: the other way round
    Sort(Column),
}

/// A column of the routers' table to sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Version,
    Uptime,
    Cpu,
    Memory,
    Disk,
}

/// Less free than this is marked as scarce: disk space in bytes, memory as a share of all.
const SCARCE_DISK: u64 = 10 * 1024 * 1024;
const SCARCE_MEMORY: f64 = 0.2;

impl Component for ConditionPage {
    type Message = ConditionMsg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(ConditionMsg::Load);
        // what runs out first, at the top
        Self {
            condition: None,
            watching: shared::watch(ctx.link().callback(ConditionMsg::Shared)),
            sort: (Column::Disk, true),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ConditionMsg::Load => {
                self.condition = None;
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let data = request(scope.clone(), Condition::build(())).await;
                    scope.send_message(ConditionMsg::Loaded(
                        data.map(|data| data.topology.network_condition),
                    ));
                });
            }
            ConditionMsg::Loaded(condition) => self.condition = Some(condition),
            ConditionMsg::Shared(Change::ReloadCondition) => {
                ctx.link().send_message(ConditionMsg::Load);
                return false;
            }
            ConditionMsg::Shared(_) => return false,
            ConditionMsg::Sort(column) => {
                self.sort = match self.sort {
                    (current, ascending) if current == column => (column, !ascending),
                    _ => (column, true),
                };
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let body = match &self.condition {
            None => html!(<Spinner size={SpinnerSize::Lg} aria_label={t::LOADING}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(condition)) => self.view_condition(ctx, condition),
        };
        html!(<div class="card-stack condition-page">{body}</div>)
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        shared::unwatch(self.watching);
    }
}

impl ConditionPage {
    fn view_condition(&self, ctx: &Context<Self>, condition: &NetworkCondition) -> Html {
        let lsdb_error = condition.lsdb_error.as_ref().map(|error| {
            let text = t::lsdb_error(&ServerProblem::from(error).text());
            html!(<Alert inline=true r#type={AlertType::Warning} title={text}/>)
        });
        let findings = match condition.findings.is_empty() {
            true => html!(<Alert inline=true r#type={AlertType::Success} title={t::NOTHING}/>),
            false => html! {
                <table class="pf-v6-c-table pf-m-compact pf-m-grid-md condition-findings">
                    <tbody class="pf-v6-c-table__tbody">
                        { for condition.findings.iter().map(view_finding) }
                    </tbody>
                </table>
            },
        };
        let mut devices = condition.devices.iter().collect::<Vec<_>>();
        let (column, ascending) = self.sort;
        devices.sort_by(|a, b| {
            let order = compare(column, a, b);
            if ascending { order } else { order.reverse() }
        });
        let head = |column: Column, label: &'static str| self.sort_head(ctx, column, label);
        html! {
            <>
                <Card>
                    <CardHeader><CardTitle>{t::TO_CHECK}</CardTitle></CardHeader>
                    <CardBody>{lsdb_error}{findings}</CardBody>
                </Card>
                <Card>
                    <CardHeader><CardTitle>{t::DEVICES}</CardTitle></CardHeader>
                    <CardBody>
                        <table class="pf-v6-c-table pf-m-compact pf-m-grid-md condition-devices" role="grid">
                            <thead class="pf-v6-c-table__thead">
                                <tr class="pf-v6-c-table__tr" role="row">
                                    {head(Column::Name, t::COL_ROUTER)}
                                    {head(Column::Version, t::COL_VERSION)}
                                    {head(Column::Uptime, t::COL_UPTIME)}
                                    {head(Column::Cpu, t::COL_CPU)}
                                    {head(Column::Memory, t::COL_MEMORY)}
                                    {head(Column::Disk, t::COL_DISK)}
                                    <th class="pf-v6-c-table__th" role="columnheader" scope="col">{t::COL_HEALTH}</th>
                                </tr>
                            </thead>
                            <tbody class="pf-v6-c-table__tbody" role="rowgroup">
                                { for devices.into_iter().map(view_device) }
                            </tbody>
                        </table>
                    </CardBody>
                </Card>
            </>
        }
    }

    /// A sortable column's head (PatternFly's sort button and indicator).
    fn sort_head(&self, ctx: &Context<Self>, column: Column, label: &'static str) -> Html {
        let (current, ascending) = self.sort;
        let selected = current == column;
        let class = classes!(
            "pf-v6-c-table__th",
            "pf-v6-c-table__sort",
            "pf-m-nowrap",
            selected.then_some("pf-m-selected")
        );
        let icon = match (selected, ascending) {
            (false, _) => Icon::ArrowsAltV,
            (true, true) => Icon::LongArrowAltUp,
            (true, false) => Icon::LongArrowAltDown,
        };
        let sort = match (selected, ascending) {
            (true, true) => "ascending",
            (true, false) => "descending",
            (false, _) => "none",
        };
        html! {
            <th {class} role="columnheader" aria-sort={sort} scope="col">
                <button class="pf-v6-c-table__button" type="button"
                    onclick={ctx.link().callback(move |_| ConditionMsg::Sort(column))}>
                    <div class="pf-v6-c-table__button-content">
                        <span class="pf-v6-c-table__text">{label}</span>
                        <span class="pf-v6-c-table__sort-indicator">{icon}</span>
                    </div>
                </button>
            </th>
        }
    }
}

/// The order of two routers by `column`; one without resources last.
fn compare(column: Column, a: &MapNodeDetails, b: &MapNodeDetails) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let by_name = a.device.name.cmp(&b.device.name);
    if column == Column::Name {
        return by_name;
    }
    let (Some(ra), Some(rb)) = (&a.resources, &b.resources) else {
        return match (&a.resources, &b.resources) {
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            _ => by_name,
        };
    };
    let order = match column {
        Column::Name => Ordering::Equal,
        Column::Version => ra.version.cmp(&rb.version),
        Column::Uptime => ra.uptime.cmp(&rb.uptime),
        Column::Cpu => ra.cpu_load.cmp(&rb.cpu_load),
        Column::Memory => memory_share(ra).total_cmp(&memory_share(rb)),
        Column::Disk => ra.free_hdd_space.0.cmp(&rb.free_hdd_space.0),
    };
    order.then(by_name)
}

/// The share of memory free.
fn memory_share(resources: &MapResources) -> f64 {
    match resources.total_memory.0 {
        0 => 1.0,
        total => resources.free_memory.0 as f64 / total as f64,
    }
}

fn device_link(device: &DeviceRef) -> Html {
    html! {
        <DeviceLink
            site={device.site.map(|site| site as u32)}
            id={device.id as u32}
            name={device.name.clone()}
        />
    }
}

fn port(interface: &InterfaceRef) -> String {
    format!("{} {}", interface.device.name, interface.name)
}

/// How urgent a finding is, as PatternFly's status colour.
fn status(kind: ConditionKind) -> &'static str {
    match kind {
        ConditionKind::Unreachable | ConditionKind::LinkDown | ConditionKind::NoDefaultRoute => {
            "danger"
        }
        ConditionKind::SignalBad => "danger",
        ConditionKind::LinkIpv6Down
        | ConditionKind::UplinkLoss
        | ConditionKind::SignalWeak
        | ConditionKind::PoeMismatch => "warning",
        ConditionKind::Rebooted | ConditionKind::PoeNoLoad | ConditionKind::Other => "info",
    }
}

fn view_finding(finding: &ConditionFinding) -> Html {
    let text = match (finding.kind, &finding.link, &finding.uplink) {
        (ConditionKind::Unreachable, ..) => t::UNREACHABLE.to_string(),
        (ConditionKind::LinkDown, Some(link), _) => t::link_down(
            link.kind == MapEdgeKind::Radio,
            &port(&link.a),
            &port(&link.b),
        ),
        (ConditionKind::LinkIpv6Down, Some(link), _) => {
            t::link_ipv6_down(&port(&link.a), &port(&link.b))
        }
        (ConditionKind::NoDefaultRoute, ..) => t::NO_DEFAULT_ROUTE.to_string(),
        (ConditionKind::UplinkLoss, _, Some(uplink)) => {
            t::uplink_loss(uplink.loss, &uplink.gateway, uplink.rtt_ms)
        }
        (ConditionKind::SignalBad | ConditionKind::SignalWeak, ..) => match &finding.client {
            Some(client) => t::weak_signal(
                finding.kind == ConditionKind::SignalBad,
                client.hostname.as_deref().unwrap_or(&client.mac_address),
                &client.ssid,
                match client.access_point.is_empty() {
                    true => &client.interface,
                    false => &client.access_point,
                },
                client.signal,
            ),
            None => t::UNKNOWN.to_string(),
        },
        (ConditionKind::Rebooted, ..) => {
            t::rebooted(finding.uptime.unwrap_or_default() / 1_000_000_000)
        }
        (ConditionKind::PoeMismatch, ..) => {
            let problem = match finding.poe {
                Some(PoeProblem::NoPoeOut) => map::POE_NO_POE_OUT,
                Some(PoeProblem::NoLoad) => map::POE_NO_LOAD,
                Some(PoeProblem::PdMissing) => map::POE_PD_MISSING,
                Some(PoeProblem::FeedsInstead) => map::POE_FEEDS_INSTEAD,
                Some(PoeProblem::Undocumented) => map::POE_UNDOCUMENTED,
                Some(PoeProblem::Other) | None => t::UNKNOWN,
            };
            let port = finding.port.as_ref().map(|port| port.name.as_str());
            t::poe_mismatch(port.unwrap_or_default(), problem)
        }
        (ConditionKind::PoeNoLoad, ..) => t::poe_no_load(
            finding
                .port
                .as_ref()
                .map(|port| port.name.as_str())
                .unwrap_or_default(),
        ),
        _ => t::UNKNOWN.to_string(),
    };
    let style = format!(
        "border-left: 4px solid var(--pf-t--global--color--status--{}--default)",
        status(finding.kind)
    );
    html! {
        <tr class="pf-v6-c-table__tr">
            <td class="pf-v6-c-table__td" {style}>{device_link(&finding.device)}</td>
            <td class="pf-v6-c-table__td">{text}</td>
        </tr>
    }
}

fn view_device(node: &MapNodeDetails) -> Html {
    let health = node
        .health
        .iter()
        .map(|h| map::health_row(&h.name, &h.value, h.unit.as_deref()))
        .collect::<Vec<_>>()
        .join(", ");
    let cell = |label: &'static str, value: Html| html!(<td class="pf-v6-c-table__td" role="cell" data-label={label}>{value}</td>);
    let scarce = |text: String, scarce: bool| match scarce {
        true => html!(<Label compact=true color={Color::Orange} label={text}/>),
        false => html!({ text }),
    };
    let resources = match &node.resources {
        Some(r) => html! {<>
            {cell(t::COL_VERSION, html!({ r.version.clone() }))}
            {cell(t::COL_UPTIME, html!({ map::uptime(r.uptime / 1_000_000_000) }))}
            {cell(t::COL_CPU, html!({ t::percent(r.cpu_load) }))}
            {cell(t::COL_MEMORY, scarce(
                t::of_mib(r.free_memory.0, r.total_memory.0),
                memory_share(r) < SCARCE_MEMORY,
            ))}
            {cell(t::COL_DISK, scarce(t::mib(r.free_hdd_space.0), r.free_hdd_space.0 < SCARCE_DISK))}
        </>},
        None => html! {<>
            {cell(t::COL_VERSION, html!())}
            {cell(t::COL_UPTIME, html!())}
            {cell(t::COL_CPU, html!())}
            {cell(t::COL_MEMORY, html!())}
            {cell(t::COL_DISK, html!())}
        </>},
    };
    html! {
        <tr class="pf-v6-c-table__tr" role="row">
            <td class="pf-v6-c-table__td" role="cell" data-label={t::COL_ROUTER}>{device_link(&node.device)}</td>
            {resources}
            {cell(t::COL_HEALTH, html!({ health }))}
        </tr>
    }
}
