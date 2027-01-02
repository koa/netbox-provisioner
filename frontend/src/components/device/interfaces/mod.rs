//! Scope: The device's interfaces by task as a card; not the helpers its actions open
//! (`helper_flow`).
//!
//! The device's interfaces by task (`DeviceAccess.interfaceView`,
//! `docs/interface-view.md`): a section per task, each with a table whose rows open to
//! their findings. What NetBox has comes first; the live checks (`live.rs`) follow in a query
//! of their own and mark a row too, „Live prüfen“ asks again. Every port has its row: a bridge's
//! ports below it, the free ones in a section that opens. A row's actions, the ones possible on
//! that port, open a helper starting from it: its draft goes into the view's query and shows
//! as a card above the ports (`components::helper_flow`, Z76). A row
//! written to stays marked until the device is applied. The filter by task and „nur mit Befund“
//! are kept in the browser (`localStorage`, comfort only).
pub mod live;
pub mod loopback;
pub mod rows;
pub mod table;

use crate::target::SelectedTarget;
use crate::{
    components::{
        findings::finding_list, helper_flow::HelperFlow, neighbors::neighbor_finding_list,
        netbox_helper::Draft,
    },
    error::FrontendError,
    graphql::{
        authenticated::{
            findings::Finding,
            interfaces::{DeviceInterfaces, DeviceInterfacesVariables},
            netinstall::{NetinstallPort, NetinstallPortsQuery, NetinstallPortsVariables},
            types::Severity,
        },
        live::{Subscription, watch_data},
        request,
    },
    i18n::{device::as_of, interfaces as t},
    local_storage::{store, stored},
    reading_time::{local_time, same_reading},
    routes::{self, AppRoute, DeviceView},
};
use cynic::{QueryBuilder, SubscriptionBuilder};
use live::Live;
use patternfly_yew::prelude::{
    Alert, AlertType, Badge, Button, ButtonVariant, Card, CardBody, CardHeader,
    CardHeaderActionsObject, CardTitle, ExpandableSection, Icon, Level, Spinner, Switch, Title,
    ToggleGroup, ToggleGroupItem,
};
use rows::{Action, Row, Task, View};
use std::{collections::BTreeMap, rc::Rc};
use table::{Entry, TaskTable};
use yew::{
    Callback, Component, Context, Html, NodeRef, Properties, html, html_nested,
    platform::spawn_local,
};

const FILTER_KEY: &str = "interfaces.task";
const ONLY_FINDINGS_KEY: &str = "interfaces.onlyFindings";

#[derive(Clone, PartialEq, Properties)]
pub struct InterfacesProps {
    pub id: u32,
    /// counts up when NetBox or the device changed: read again
    #[prop_or_default]
    pub refresh: u32,
    /// counts up when the device was applied: no row is changed anymore
    #[prop_or_default]
    pub applied: u32,
    /// how the helpers' previews reach the device
    #[prop_or_default]
    pub target: SelectedTarget,
    /// NetBox was written to: the page reads the changes again
    #[prop_or_default]
    pub on_written: Callback<()>,
    /// „Anwenden“: to the card „Änderungen“
    #[prop_or_default]
    pub on_apply: Callback<()>,
    /// writing to devices is allowed (`allowApply`): „Netinstall“ can start
    #[prop_or_default]
    pub allow_apply: bool,
    /// the device's name, for the texts of „Netinstall“
    #[prop_or_default]
    pub device: String,
    /// the helper open in the view (the route's `draft`, Z76): shown as a card above the ports
    #[prop_or_default]
    pub draft: Option<Draft>,
}

pub struct Interfaces {
    view: Option<Result<Rc<View>, FrontendError>>,
    live: Live,
    /// `None`: all tasks
    filter: Option<Task>,
    only_findings: bool,
    /// the helper open in the modal
    flow: Option<Flow>,
    /// the helper's card, above this one: brought into sight once opened, as the row clicked
    /// may be far below
    flow_ref: NodeRef,
    scroll_to_flow: bool,
    /// „Strecke prüfen“ open: the row's interface and its name
    link_check: Option<(u32, String)>,
    /// the ports a Netinstall can go through, by interface id
    netinstall_ports: Rc<BTreeMap<i32, NetinstallPort>>,
    /// „Netinstall“ open at this port
    netinstall: Option<NetinstallPort>,
    /// the rows written to NetBox since the last apply (their interface), with the action that
    /// wrote: its helper offers to take the write back
    changed: BTreeMap<i32, Action>,
    /// the view subscribed to: shown again when NetBox changed
    subscription: Option<Subscription>,
    /// the live checks subscribed to
    live_subscription: Option<Subscription>,
}

/// A helper in the modal: what it starts with, its title, the row and action it is for.
/// The helper opened from a row in this page, to mark the row once written.
struct Flow {
    row: Option<(i32, Action)>,
}

pub enum InterfacesMsg {
    Data(Result<View, FrontendError>),
    Live(Live),
    /// subscribe to the live checks (the device or the way to it changed)
    SubscribeLive,
    /// „Erneut prüfen“: the device read anew
    CheckLive,
    Filter(Option<Task>),
    OnlyFindings(bool),
    /// the action of a row's port, its id and name (`None`: the loopback's, which may have no
    /// row)
    Open(Option<(i32, String)>, Action),
    Close,
    /// „Strecke prüfen“ of a row's interface, its id and name; `None` closes it
    LinkCheck(Option<(u32, String)>),
    NetinstallPorts(Vec<NetinstallPort>),
    /// „Netinstall“ at a port; `None` closes it
    Netinstall(Option<NetinstallPort>),
    Written,
    /// the write of the open helper is done (`true`) or taken back
    Done(bool),
}

impl Component for Interfaces {
    type Message = InterfacesMsg;
    type Properties = InterfacesProps;

    fn create(_ctx: &Context<Self>) -> Self {
        let filter =
            stored(FILTER_KEY).and_then(|key| Task::ALL.into_iter().find(|task| task.key() == key));
        Self {
            view: None,
            live: Live::Pending,
            filter,
            only_findings: stored(ONLY_FINDINGS_KEY).as_deref() == Some("true"),
            flow: None,
            flow_ref: NodeRef::default(),
            scroll_to_flow: false,
            link_check: None,
            netinstall_ports: Rc::default(),
            netinstall: None,
            changed: BTreeMap::new(),
            subscription: None,
            live_subscription: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            InterfacesMsg::Data(view) => self.view = Some(view.map(Rc::new)),
            InterfacesMsg::Live(mut live) => {
                if let (Live::Checked(before), Live::Checked(checked)) = (&self.live, &mut live) {
                    let read_at = same_reading(Some(before.read_at), checked.read_at);
                    Rc::make_mut(checked).read_at = read_at;
                }
                self.live = live;
            }
            InterfacesMsg::SubscribeLive => {
                self.live = Live::Pending;
                let props = ctx.props();
                let to = ctx.link().clone();
                self.live_subscription =
                    Some(live::subscribe_live(ctx.link(), props.id, move |live| {
                        to.send_message(InterfacesMsg::Live(live))
                    }));
            }
            InterfacesMsg::CheckLive => {
                self.live = Live::Pending;
                let to = ctx.link().clone();
                live::check_again(ctx.link().clone(), ctx.props().id, move |live| {
                    to.send_message(InterfacesMsg::Live(live))
                });
            }
            InterfacesMsg::Filter(filter) => {
                self.filter = filter;
                store(FILTER_KEY, filter.map(Task::key).unwrap_or_default());
            }
            InterfacesMsg::OnlyFindings(only) => {
                self.only_findings = only;
                store(ONLY_FINDINGS_KEY, if only { "true" } else { "false" });
            }
            InterfacesMsg::Open(port, action) => {
                // the draft goes into the view's query (Z76); the row is kept here to mark it
                // once written
                let draft = Draft {
                    title: t::flow_title(
                        action.label(),
                        port.as_ref().map(|(_, name)| name.as_str()),
                    ),
                    preset: action.preset.clone(),
                };
                self.flow = Some(Flow {
                    row: port.map(|(id, _)| (id, action)),
                });
                self.scroll_to_flow = true;
                routes::go(
                    ctx.link(),
                    AppRoute::device_draft(ctx.props().id, DeviceView::Ports, draft.to_query()),
                );
            }
            InterfacesMsg::Close => {
                self.flow = None;
                routes::go(
                    ctx.link(),
                    AppRoute::device_tab(ctx.props().id, DeviceView::Ports),
                );
            }
            InterfacesMsg::LinkCheck(check) => self.link_check = check,
            InterfacesMsg::NetinstallPorts(ports) => {
                self.netinstall_ports = Rc::new(
                    ports
                        .into_iter()
                        .map(|port| (port.interface.id, port))
                        .collect(),
                );
            }
            InterfacesMsg::Netinstall(port) => self.netinstall = port,
            InterfacesMsg::Written => ctx.props().on_written.emit(()),
            InterfacesMsg::Done(done) => {
                if let Some((row, action)) = self.flow.as_ref().and_then(|flow| flow.row.clone()) {
                    if done {
                        self.changed.insert(row, action);
                    } else {
                        self.changed.remove(&row);
                    }
                }
            }
        }
        true
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        let props = ctx.props();
        if props.applied != old.applied {
            self.changed.clear();
        }
        if props.id != old.id || props.refresh != old.refresh || props.target != old.target {
            load_netinstall_ports(ctx);
            self.subscription = Some(subscribe_view(ctx));
            ctx.link().send_message(InterfacesMsg::SubscribeLive);
        }
        // a draft opened or closed shows at once, not with the next live answer
        props.applied != old.applied || props.target != old.target || props.draft != old.draft
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let body = match &self.view {
            None => html!(<Spinner/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(view)) => self.sections(ctx, view),
        };
        let props = ctx.props();
        let flow = props.draft.as_ref().map(|draft| {
            html! {
                <div ref={self.flow_ref.clone()} key={draft.to_query()}>
                <HelperFlow
                    key={draft.to_query()}
                    inline=true
                    id={props.id}
                    target={props.target.clone()}
                    preset={draft.preset.clone()}
                    title={draft.title.clone()}
                    onclose={ctx.link().callback(|()| InterfacesMsg::Close)}
                    on_written={ctx.link().callback(|()| InterfacesMsg::Written)}
                    on_done={ctx.link().callback(InterfacesMsg::Done)}
                    on_apply={props.on_apply.clone()}
                />
                </div>
            }
        });
        let link_check = self.link_check.as_ref().map(|(interface, name)| {
            html! {
                <crate::components::device::link_check::LinkCheckModal
                    id={props.id}
                    target={props.target.clone()}
                    interface={*interface}
                    name={name.clone()}
                    onclose={ctx.link().callback(|()| InterfacesMsg::LinkCheck(None))}
                />
            }
        });
        let netinstall = self.netinstall.as_ref().map(|port| {
            html! {
                <crate::components::device::netinstall::NetinstallModal
                    id={props.id}
                    device={props.device.clone()}
                    port={port.clone()}
                    allow_apply={props.allow_apply}
                    onclose={ctx.link().callback(|()| InterfacesMsg::Netinstall(None))}
                />
            }
        });
        let as_of = match &self.live {
            Live::Checked(checked) => {
                html!(<span class="pf-v6-u-text-color-subtle">{as_of(&local_time(checked.read_at))}</span>)
            }
            _ => html!(),
        };
        let check_live = html! {
            <Button
                variant={ButtonVariant::Secondary}
                icon={Icon::SyncAlt}
                label={t::CHECK_LIVE}
                disabled={self.live == Live::Pending}
                onclick={ctx.link().callback(|_| InterfacesMsg::CheckLive)}
            />
        };
        html! {<>
            {flow}
            <Card class="interfaces">
                <CardHeader actions={CardHeaderActionsObject { actions: html!(<div class="row-buttons">{as_of}{check_live}</div>), has_no_offset: false, class: Default::default() }}>
                    <CardTitle>{t::TITLE}</CardTitle>
                </CardHeader>
                <CardBody>{body}</CardBody>
            </Card>
            {link_check}
            {netinstall}
        </>}
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        // the draft comes with the route after the click, so the card may not be there yet
        if self.scroll_to_flow
            && ctx.props().draft.is_some()
            && let Some(card) = self.flow_ref.cast::<web_sys::Element>()
        {
            self.scroll_to_flow = false;
            let options = web_sys::ScrollIntoViewOptions::new();
            options.set_block(web_sys::ScrollLogicalPosition::Start);
            card.scroll_into_view_with_scroll_into_view_options(&options);
        }
        if first_render {
            load_netinstall_ports(ctx);
            self.subscription = Some(subscribe_view(ctx));
            ctx.link().send_message(InterfacesMsg::SubscribeLive);
        }
    }
}

impl Interfaces {
    fn sections(&self, ctx: &Context<Self>, view: &View) -> Html {
        let count = |task: Task| view.rows.iter().filter(|r| r.task == task).count();
        let loopback = view.rows.iter().find(|r| r.task == Task::Loopback);
        let mut tasks = Task::ALL
            .into_iter()
            .filter(|task| *task == Task::Loopback || count(*task) > 0)
            .collect::<Vec<_>>();
        // a task with errors first
        tasks.sort_by_key(|task| {
            let errors = if *task == Task::Loopback {
                has_error(
                    loopback
                        .iter()
                        .flat_map(|r| &r.findings)
                        .chain(&view.device_findings),
                )
            } else {
                view.rows
                    .iter()
                    .filter(|r| r.task == *task)
                    .any(|r| has_error(&r.findings))
            };
            !errors
        });
        let filter = html! {
            <div class="interfaces-filter">
                <ToggleGroup compact=true>
                    <ToggleGroupItem
                        text={format!("{} {}", t::ALL, view.rows.len())}
                        selected={self.filter.is_none()}
                        onchange={ctx.link().callback(|_| InterfacesMsg::Filter(None))}
                    />
                    { for tasks.iter().map(|task| {
                        let task = *task;
                        html_nested!(<ToggleGroupItem
                            text={format!("{} {}", t::task(task), count(task))}
                            selected={self.filter == Some(task)}
                            onchange={ctx.link().callback(move |_| InterfacesMsg::Filter(Some(task)))}
                        />)
                    }) }
                </ToggleGroup>
                <Switch
                    label={t::ONLY_FINDINGS}
                    checked={self.only_findings}
                    onchange={ctx.link().callback(InterfacesMsg::OnlyFindings)}
                />
            </div>
        };
        let netbox: Rc<str> = (&*view.netbox).into();
        let sections = tasks
            .iter()
            .filter(|task| self.filter.is_none_or(|filter| filter == **task))
            .map(|task| self.section(ctx, *task, view, &netbox))
            .collect::<Vec<_>>();
        let empty = sections.iter().all(Option::is_none);
        let (live_findings, live_addresses, live_leases) = match &self.live {
            Live::Checked(checked) => (
                checked.other_findings.clone(),
                checked.other_addresses.clone(),
                checked.other_leases.clone(),
            ),
            _ => (Box::default(), Box::default(), Box::default()),
        };
        let unchecked = match &self.live {
            Live::Unchecked(message) => Some(html! {
                <Alert inline=true r#type={AlertType::Warning} title={t::LIVE_UNCHECKED_TITLE}>
                    <p>{message.clone()}</p>
                </Alert>
            }),
            _ => None,
        };
        html! {<>
            {filter}
            {unchecked}
            { for sections.into_iter().flatten() }
            if empty {
                <p>{t::NONE_WITH_FINDINGS}</p>
            }
            if (!view.other_findings.is_empty()
                || !live_findings.is_empty()
                || !live_addresses.is_empty()
                || !live_leases.is_empty())
                && self.filter.is_none()
            {
                <section class="interfaces-section">
                    <Title level={Level::H3}>{t::OTHER_FINDINGS}</Title>
                    if !view.other_findings.is_empty() {
                        {finding_list(&netbox, &view.other_findings)}
                    }
                    if !live_findings.is_empty() {
                        {neighbor_finding_list(&netbox, &live_findings)}
                    }
                    if !live_addresses.is_empty() {
                        <p>{t::OTHER_ADDRESSES}</p>
                        {live::device_only_list(&live_addresses, table::device)}
                    }
                    if !live_leases.is_empty() {
                        <p>{t::OTHER_LEASES}</p>
                        {live::device_only_lease_list(&live_leases, table::device)}
                    }
                </section>
            }
        </>}
    }

    /// The section of `task`; none when „nur mit Befund“ leaves nothing in it.
    fn section(
        &self,
        ctx: &Context<Self>,
        task: Task,
        view: &View,
        netbox: &Rc<str>,
    ) -> Option<Html> {
        let rows = view
            .rows
            .iter()
            .filter(|r| r.task == task)
            .filter(|r| !self.only_findings || !r.findings.is_empty())
            .collect::<Vec<_>>();
        let content = if task == Task::Loopback {
            let loopback = view.rows.iter().find(|r| r.task == Task::Loopback);
            let findings = loopback.map_or(0, |r| r.findings.len()) + view.device_findings.len();
            if self.only_findings && findings == 0 {
                return None;
            }
            let on_action = ctx
                .link()
                .callback(|action| InterfacesMsg::Open(None, action));
            let changed = loopback.is_some_and(|row| self.changed.contains_key(&row.interface.id));
            loopback::view(
                netbox,
                loopback,
                &view.device_findings,
                &view.loopback_actions,
                changed,
                &on_action,
            )
        } else {
            if rows.is_empty() {
                return None;
            }
            let (free, used): (Vec<&Row>, Vec<&Row>) = rows.into_iter().partition(|r| r.free);
            let entries = Rc::new(self.entries(ctx, &used, netbox));
            let free_entries = Rc::new(self.entries(ctx, &free, netbox));
            let free_text = t::free_ports(free.len());
            html! {<>
                if !entries.is_empty() {
                    <TaskTable {task} {entries}/>
                }
                if !free.is_empty() {
                    <ExpandableSection toggle_text_hidden={free_text.clone()} toggle_text_expanded={free_text}>
                        <TaskTable {task} entries={free_entries}/>
                    </ExpandableSection>
                }
            </>}
        };
        let count = view.rows.iter().filter(|r| r.task == task).count();
        Some(html! {
            <section class="interfaces-section">
                <Title level={Level::H3}>{t::section(task)}{" "}<Badge read=true>{count}</Badge></Title>
                {content}
            </section>
        })
    }
}

impl Interfaces {
    /// The table entries of `rows`, each followed by its bridge's ports.
    fn entries(&self, ctx: &Context<Self>, rows: &[&Row], netbox: &Rc<str>) -> Vec<Entry> {
        let entry = |row: &Rc<Row>, port: Option<Rc<rows::PortRow>>| {
            let (id, name) = match &port {
                Some(port) => (port.interface.id, port.interface.name.clone()),
                None => (row.interface.id, row.interface.name.clone()),
            };
            let undo = self.changed.get(&id).map(|action| {
                let (name, action) = (name.clone(), action.clone());
                ctx.link().callback(move |()| {
                    InterfacesMsg::Open(Some((id, name.clone())), action.clone())
                })
            });
            // a bridge's port is no link of its own, its row is
            let on_link_check = (port.is_none() && row.link_check).then(|| {
                let (interface, name) = (row.interface.id as u32, row.interface.name.clone());
                ctx.link()
                    .callback(move |()| InterfacesMsg::LinkCheck(Some((interface, name.clone()))))
            });
            let on_netinstall = self.netinstall_ports.get(&id).map(|port| {
                let port = port.clone();
                ctx.link()
                    .callback(move |()| InterfacesMsg::Netinstall(Some(port.clone())))
            });
            Entry {
                on_link_check,
                on_netinstall,
                live: self.live.row(id),
                changed: undo,
                row: row.clone(),
                port,
                netbox: netbox.clone(),
                on_action: ctx
                    .link()
                    .callback(move |action| InterfacesMsg::Open(Some((id, name.clone())), action)),
                on_apply: ctx.props().on_apply.clone(),
            }
        };
        rows.iter()
            .flat_map(|row| {
                let row = Rc::new((*row).clone());
                std::iter::once(entry(&row, None)).chain(
                    row.port_rows
                        .iter()
                        .map(|port| entry(&row, Some(Rc::new(port.clone()))))
                        .collect::<Vec<_>>(),
                )
            })
            .collect()
    }
}

fn has_error<'f>(findings: impl IntoIterator<Item = &'f Finding>) -> bool {
    findings.into_iter().any(|f| f.severity == Severity::Error)
}

/// The ports a Netinstall can go through, read once per view: NetBox decides them.
fn load_netinstall_ports(ctx: &Context<Interfaces>) {
    let scope = ctx.link().clone();
    let variables = NetinstallPortsVariables {
        device: ctx.props().id as i32,
    };
    spawn_local(async move {
        // without them only the button is missing
        if let Ok(data) = request(scope.clone(), NetinstallPortsQuery::build(variables)).await
            && let Some(device) = data.topology.device_by_id
        {
            scope.send_message(InterfacesMsg::NetinstallPorts(device.netinstall_ports));
        }
    });
}

fn subscribe_view(ctx: &Context<Interfaces>) -> Subscription {
    let scope = ctx.link().clone();
    let variables = DeviceInterfacesVariables {
        device: ctx.props().id as i32,
    };
    watch_data(
        ctx.link(),
        DeviceInterfaces::build(variables),
        move |data| {
            scope.send_message(InterfacesMsg::Data(data.and_then(View::of)));
        },
    )
}
