//! Scope: The device page's card „Was fehlt noch“; not the interfaces' card, whose rows and
//! live checks it shares (`components::device::interfaces`), nor the helpers it opens
//! (`helper_flow`).
//!
//! What the device still lacks on its way, stage by stage (E12, `docs/device-page.md`): in
//! NetBox (`DeviceAccess.openSteps`: the errors and warnings of the interface view, loopback
//! first, each with its suggestion), reachable (else the setup), applied (else the changes) and
//! live (the rows whose live checks fail, `LiveRow.severities`, with their suggestions). Every
//! stage shows at once, done or not: no wizard. A suggestion opens its helper in a modal as the
//! interfaces' card does; the other stages lead to the card „Änderungen“, which has the setup
//! and „Anwenden“. With every stage done the card is one line.
use crate::target::SelectedTarget;
use crate::{
    components::{
        device::interfaces::{
            live::{self, Live},
            rows::{self, Action, Task},
            table::state,
        },
        findings::finding_list,
        helper_flow::HelperFlow,
    },
    error::FrontendError,
    graphql::{
        authenticated::{
            interfaces::{DeviceInterfacesVariables, DeviceOpenSteps, OpenStep},
            types::Severity,
        },
        live::{Subscription, watch_data},
    },
    i18n::{interfaces as ti, open_steps as t},
};
use cynic::SubscriptionBuilder;
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle, Icon, Spinner, SpinnerSize,
};
use std::rc::Rc;
use yew::{Callback, Component, Context, Html, Properties, html};

/// How far the device's configuration is, from the page's overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// the device doesn't answer: nothing to compare
    Unknown,
    /// the generator failed
    Failed,
    InLine,
    Pending,
}

#[derive(Clone, PartialEq, Properties)]
pub struct OpenStepsProps {
    pub id: u32,
    /// counts up when NetBox or the device changed: read again
    #[prop_or_default]
    pub refresh: u32,
    /// how the device is reached
    #[prop_or_default]
    pub target: SelectedTarget,
    pub reachable: bool,
    pub applied: Applied,
    /// NetBox was written to: the page reads the changes again
    #[prop_or_default]
    pub on_written: Callback<()>,
    /// to the card „Änderungen“: the setup of an unreachable device, „Anwenden“
    #[prop_or_default]
    pub on_changes: Callback<()>,
}

/// What NetBox lacks, with the names of the rows' interfaces.
#[derive(Debug, PartialEq)]
pub struct Steps {
    netbox: Rc<str>,
    steps: Box<[Step]>,
    /// the rows' interfaces in NetBox' order: their id and name
    names: Box<[(i32, Rc<str>)]>,
}

#[derive(Debug, PartialEq)]
struct Step {
    task: Option<Task>,
    /// the name of the row's interface
    interface: Option<Rc<str>>,
    findings: Box<[crate::graphql::authenticated::findings::Finding]>,
    action: Option<Action>,
}

pub struct OpenSteps {
    steps: Option<Result<Rc<Steps>, FrontendError>>,
    live: Live,
    /// the helper open in the modal: its action and title
    flow: Option<(Action, String)>,
    subscription: Option<Subscription>,
    live_subscription: Option<Subscription>,
}

pub enum OpenStepsMsg {
    Steps(Result<Steps, FrontendError>),
    Live(Live),
    /// a suggestion's helper, with the name of the interface it is for
    Open(Action, Option<Rc<str>>),
    Close,
    Written,
}

impl Component for OpenSteps {
    type Message = OpenStepsMsg;
    type Properties = OpenStepsProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self {
            steps: None,
            live: Live::Pending,
            flow: None,
            subscription: None,
            live_subscription: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            OpenStepsMsg::Steps(steps) => self.steps = Some(steps.map(Rc::new)),
            OpenStepsMsg::Live(live) => self.live = live,
            OpenStepsMsg::Open(action, interface) => {
                let title = ti::flow_title(action.named_label(), interface.as_deref());
                self.flow = Some((action, title));
            }
            OpenStepsMsg::Close => self.flow = None,
            OpenStepsMsg::Written => ctx.props().on_written.emit(()),
        }
        true
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        let props = ctx.props();
        if props.id != old.id || props.refresh != old.refresh || props.target != old.target {
            self.subscribe(ctx);
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let body = match &self.steps {
            None => html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(steps)) => self.stages(ctx, steps),
        };
        let flow = self.flow.as_ref().map(|(action, title)| {
            html! {
                <HelperFlow
                    inline=true
                    id={props.id}
                    target={props.target.clone()}
                    preset={action.preset.clone()}
                    title={title.clone()}
                    onclose={ctx.link().callback(|()| OpenStepsMsg::Close)}
                    on_written={ctx.link().callback(|()| OpenStepsMsg::Written)}
                    on_apply={props.on_changes.clone()}
                />
            }
        });
        html! {<>
            <Card class="open-steps">
                <CardHeader><CardTitle>{t::TITLE}</CardTitle></CardHeader>
                <CardBody>{body}</CardBody>
            </Card>
            {flow}
        </>}
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            self.subscribe(ctx);
        }
    }
}

/// How a stage stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Done,
    Open,
    /// read or not to be judged yet
    Waiting,
    Failed,
}

impl OpenSteps {
    fn subscribe(&mut self, ctx: &Context<Self>) {
        let props = ctx.props();
        let (to, id) = (ctx.link().clone(), props.id);
        self.subscription = Some(watch_data(
            ctx.link(),
            DeviceOpenSteps::build(DeviceInterfacesVariables {
                device: props.id as i32,
            }),
            move |data| {
                to.send_message(OpenStepsMsg::Steps(
                    data.and_then(|data| Steps::of(data, id)),
                ))
            },
        ));
        self.live = Live::Pending;
        let to = ctx.link().clone();
        self.live_subscription = Some(live::subscribe_live(
            ctx.link(),
            props.id,
            props.target.clone(),
            move |live| to.send_message(OpenStepsMsg::Live(live)),
        ));
    }

    fn stages(&self, ctx: &Context<Self>, steps: &Steps) -> Html {
        let props = ctx.props();
        let netbox = if steps.steps.is_empty() {
            Stage::Done
        } else {
            Stage::Open
        };
        let reachable = if props.reachable {
            Stage::Done
        } else {
            Stage::Open
        };
        let applied = match props.applied {
            Applied::InLine => Stage::Done,
            Applied::Pending => Stage::Open,
            Applied::Failed => Stage::Failed,
            Applied::Unknown => Stage::Waiting,
        };
        let failing = self.failing_rows(steps);
        // the neighbor findings on no interface, without hints
        let others = match &self.live {
            Live::Checked(checked) => checked
                .other_findings
                .iter()
                .filter(|finding| open(finding.severity))
                .count(),
            _ => 0,
        };
        let live = match &self.live {
            Live::Pending | Live::Unchecked(_) => Stage::Waiting,
            Live::Checked(_) if failing.is_empty() && others == 0 => Stage::Done,
            Live::Checked(_) => Stage::Open,
        };
        if [netbox, reachable, applied, live]
            .iter()
            .all(|stage| *stage == Stage::Done)
        {
            return html!(<p>{icon(Stage::Done)}{" "}{t::COMPLETE}</p>);
        }
        let on_open = ctx
            .link()
            .callback(|(action, interface)| OpenStepsMsg::Open(action, interface));
        let to_changes = |label: &'static str| {
            let on_changes = props.on_changes.clone();
            html!(<Button variant={ButtonVariant::Secondary} {label}
                onclick={Callback::from(move |_| on_changes.emit(()))}/>)
        };
        let netbox_state = match netbox {
            Stage::Done => t::NETBOX_DONE.to_string(),
            _ => t::netbox_open(steps.steps.len()),
        };
        let live_state = match &self.live {
            Live::Pending => html!(<>{t::LIVE_PENDING}{" "}<Spinner size={SpinnerSize::Sm}/></>),
            Live::Unchecked(_) => html!({ t::LIVE_UNCHECKED }),
            Live::Checked(_) => {
                let mut parts = Vec::new();
                if !failing.is_empty() {
                    parts.push(t::live_open(failing.len()));
                }
                if others > 0 {
                    parts.push(t::live_other(others));
                }
                if parts.is_empty() {
                    html!({ t::LIVE_DONE })
                } else {
                    html!({ parts.join(", ") })
                }
            }
        };
        html! {
            <ol class="plain-list open-steps-stages">
                <li>
                    {stage_head(netbox, t::NETBOX, html!({netbox_state}))}
                    if !steps.steps.is_empty() {
                        <ul class="plain-list open-steps-list">
                            { for steps.steps.iter().map(|step| step_view(steps, step, &on_open)) }
                        </ul>
                    }
                </li>
                <li>
                    {stage_head(reachable, t::REACHABLE, html!({
                        if props.reachable { t::REACHABLE_DONE } else { t::UNREACHABLE }
                    }))}
                    if !props.reachable {
                        <div class="row-buttons">{to_changes(t::TO_SETUP)}</div>
                    }
                </li>
                <li>
                    {stage_head(applied, t::APPLIED, html!({ match props.applied {
                        Applied::InLine => t::APPLIED_DONE,
                        Applied::Pending => t::APPLY_PENDING,
                        Applied::Failed => t::APPLY_FAILED,
                        Applied::Unknown => t::APPLY_UNKNOWN,
                    } }))}
                    if matches!(props.applied, Applied::Pending | Applied::Failed) {
                        <div class="row-buttons">{to_changes(t::TO_CHANGES)}</div>
                    }
                </li>
                <li>
                    {stage_head(live, t::LIVE, live_state)}
                    if !failing.is_empty() {
                        <ul class="plain-list open-steps-list">
                            { for failing.iter().map(|(name, row)| {
                                let suggestions = row
                                    .actions
                                    .iter()
                                    .filter(|action| action.kind == rows::Kind::Suggestion)
                                    .cloned()
                                    .collect::<Vec<_>>();
                                let on_action = {
                                    let (name, on_open) = (name.clone(), on_open.clone());
                                    Callback::from(move |action| {
                                        on_open.emit((action, Some(name.clone())))
                                    })
                                };
                                html! {
                                    <li>
                                        <span class="open-steps-where">{&**name}</span>
                                        {" "}{state(row.severities.iter())}
                                        if suggestions.is_empty() {
                                            <p>{t::SEE_INTERFACES}</p>
                                        } else {
                                            {suggestion_buttons(&suggestions, &on_action)}
                                        }
                                    </li>
                                }
                            }) }
                        </ul>
                    }
                </li>
            </ol>
        }
    }

    /// The live rows with errors or warnings, with the name of their interface, in NetBox'
    /// order.
    fn failing_rows(&self, steps: &Steps) -> Vec<(Rc<str>, Rc<live::LiveRow>)> {
        let Live::Checked(checked) = &self.live else {
            return Vec::new();
        };
        steps
            .names
            .iter()
            .filter_map(|(id, name)| Some((name.clone(), checked.rows.get(id)?.clone())))
            .filter(|(_, row)| row.severities.iter().any(|severity| open(*severity)))
            .collect()
    }
}

/// An error or a warning, which leaves something to do; a hint doesn't.
fn open(severity: Severity) -> bool {
    matches!(severity, Severity::Error | Severity::Warning)
}

impl Steps {
    /// The steps of device `id`.
    fn of(data: DeviceOpenSteps, id: u32) -> Result<Steps, FrontendError> {
        let device = data
            .topology
            .device_by_id
            .ok_or(FrontendError::MissingData)?;
        Ok(Steps {
            netbox: data.topology.netbox_url.into(),
            steps: device
                .open_steps
                .into_iter()
                .map(|step: OpenStep| Step {
                    task: step.task.as_ref().map(Task::of),
                    interface: step.interface.map(|interface| interface.name.into()),
                    action: step.action.and_then(|action| rows::action(action, id)),
                    findings: step.findings.into(),
                })
                .collect(),
            names: device
                .interface_view
                .rows
                .into_iter()
                .map(|row| (row.interface.id, row.interface.name.into()))
                .collect(),
        })
    }
}

/// A stage's line: its state as an icon, its title and what it says.
fn stage_head(stage: Stage, title: &str, state: Html) -> Html {
    html! {
        <div>
            {icon(stage)}{" "}<strong>{title}</strong>{": "}{state}
        </div>
    }
}

fn icon(stage: Stage) -> Html {
    let (icon, class) = match stage {
        Stage::Done => (Icon::CheckCircle, "pf-v6-u-text-color-status-success"),
        Stage::Open => (
            Icon::ExclamationTriangle,
            "pf-v6-u-text-color-status-warning",
        ),
        Stage::Failed => (Icon::ExclamationCircle, "pf-v6-u-text-color-status-danger"),
        Stage::Waiting => (Icon::InProgress, "pf-v6-u-text-color-subtle"),
    };
    html!(<span class={class}>{icon}</span>)
}

/// A step in NetBox: where (the task and interface, or the whole device), its findings, and
/// its suggestion as a button.
fn step_view(steps: &Steps, step: &Step, on_open: &Callback<(Action, Option<Rc<str>>)>) -> Html {
    let name = step.interface.clone();
    let place = match (step.task, &name) {
        (Some(task), Some(name)) => format!("{}: {name}", ti::section(task)),
        (Some(task), None) => format!("{}: {}", ti::section(task), t::WHOLE_DEVICE),
        (None, _) => t::NO_INTERFACE.to_string(),
    };
    let on_action = {
        let on_open = on_open.clone();
        Callback::from(move |action| on_open.emit((action, name.clone())))
    };
    html! {
        <li>
            <span class="open-steps-where">{place}</span>
            {finding_list(&steps.netbox, &step.findings)}
            if let Some(action) = &step.action {
                {suggestion_buttons(std::slice::from_ref(action), &on_action)}
            }
        </li>
    }
}

/// The suggestions as buttons, the first primary, each naming its helper: without the row next
/// to it „Lösungsvorschlag“ would say nothing.
fn suggestion_buttons(actions: &[Action], on_action: &Callback<Action>) -> Html {
    html! {
        <div class="row-buttons">
            { for actions.iter().enumerate().map(|(index, action)| {
                let variant = if index == 0 {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                };
                let (on_action, chosen) = (on_action.clone(), action.clone());
                html!(<Button {variant} label={action.named_label()}
                    onclick={Callback::from(move |_| on_action.emit(chosen.clone()))}/>)
            }) }
        </div>
    }
}
