//! Scope: A helper's plan, its preview and writing it; not its form.
//!
//! The plan of the chosen helper (`netboxPlan`), its preview (`netboxPlanPreview`) and the last
//! write that can be taken back.
use super::{HelperChoice, HelperKind, NetboxHelper, NetboxHelperMsg, choice::helper, t};
use crate::graphql::{
    authenticated::{
        netbox_plan::{
            FindingKinds, HelperJobs, HelperJobsVariables, NetboxPlanPreview,
            NetboxPlanPreviewVariables, NetboxPlanQuery, NetboxPlanVariables, PlanStep as Step,
        },
        types::{CfgDiff, JobKind, JobState},
    },
    request,
};
use crate::{components::diff_view::DiffView, i18n::plan_step, target::SelectedTarget};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Alert, AlertType, Button, ButtonVariant, Spinner, SpinnerSize};
use yew::{Context, Html, html, html::Scope, platform::spawn_local};

/// What the preview shows: the device's finding kinds before and after the plan, and the
/// script (`None`: the device isn't reachable).
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub(super) before: Box<[String]>,
    pub(super) after: Box<[String]>,
    pub(super) diff: Option<CfgDiff>,
}

impl NetboxHelper {
    pub(super) fn preview_view(&self) -> Html {
        if self.preview_loading {
            return html!(<Spinner size={SpinnerSize::Md}/>);
        }
        match &self.preview {
            None => Html::default(),
            Some(Err(error)) => error.to_html(),
            Some(Ok(preview)) => {
                let gone: Vec<&String> = preview
                    .before
                    .iter()
                    .filter(|kind| !preview.after.contains(kind))
                    .collect();
                html! {<div class="helper-preview">
                    if preview.after.is_empty() {
                        <p>{t::NO_FINDINGS_AFTER}</p>
                    } else {
                        <p>{t::FINDINGS_AFTER}{" "}{preview.after.join(", ")}</p>
                    }
                    if !gone.is_empty() {
                        <p>{t::findings_gone(&gone)}</p>
                    }
                    { match &preview.diff {
                        None => html!(<p>{t::PREVIEW_UNREACHABLE}</p>),
                        Some(diff) if diff.script.trim().is_empty() => {
                            html!(<p>{t::PREVIEW_NOTHING}</p>)
                        }
                        Some(diff) => html! {<>
                            <p>{t::PREVIEW_TITLE}</p>
                            <DiffView diff={diff.clone()}/>
                        </>},
                    }}
                </div>}
            }
        }
    }
}

/// The newest helper job of the device, if it is a finished write that wrote something: it can
/// still be taken back (until the server restarts, which forgets its jobs). One that failed
/// midway wrote only the steps before.
pub(super) fn last_write(scope: Scope<NetboxHelper>, id: u32) {
    spawn_local(async move {
        let query = HelperJobs::build(HelperJobsVariables {
            device_id: id as i32,
        });
        let Ok(data) = request(scope.clone(), query).await else {
            return;
        };
        let last = data
            .jobs
            .into_iter()
            .find(|job| matches!(job.kind, JobKind::NetboxWrite | JobKind::NetboxUndo));
        if let Some(job) = last
            && job.kind == JobKind::NetboxWrite
            && job.state != JobState::Running
        {
            scope.send_message(NetboxHelperMsg::LastWrite {
                id: job.id,
                complete: job.state == JobState::Done,
                wrote: job.netbox_written_count > 0,
            });
        }
    });
}

pub(super) fn fetch_plan(scope: Scope<NetboxHelper>, id: u32, choice: HelperChoice) {
    spawn_local(async move {
        let helper = helper(choice.clone(), id);
        let plan = request(
            scope.clone(),
            NetboxPlanQuery::build(NetboxPlanVariables { helper }),
        )
        .await
        .map(Box::new);
        scope.send_message(NetboxHelperMsg::Plan(choice, plan));
    });
}

pub(super) fn fetch_preview(
    scope: Scope<NetboxHelper>,
    id: u32,
    choice: HelperChoice,
    target: SelectedTarget,
) {
    spawn_local(async move {
        let query = NetboxPlanPreview::build(NetboxPlanPreviewVariables {
            id: id as i32,
            helper: helper(choice, id),
            target: target.input(),
        });
        let preview = request(scope.clone(), query).await.map(|data| {
            let kinds = |device: FindingKinds| {
                device
                    .findings
                    .iter()
                    .map(|f| t::finding_kind(f.kind.name().into()))
                    .collect()
            };
            Preview {
                before: data.topology.device_by_id.map(kinds).unwrap_or_default(),
                after: kinds(data.netbox_plan.preview),
                diff: data
                    .netbox_plan
                    .preview_access
                    .and_then(|access| access.generate_cfg)
                    .map(|cfg| cfg.diff),
            }
        });
        scope.send_message(NetboxHelperMsg::Preview(preview));
    });
}

impl NetboxHelper {
    pub(super) fn plan_view(&self, ctx: &Context<Self>) -> Html {
        match (&self.planned, &self.plan) {
            (None, _) if self.kind == HelperKind::Disconnect => {
                html!(<p>{t::CHOOSE_DISCONNECT_PORT}</p>)
            }
            (None, _) if self.kind == HelperKind::Flags => html!(<p>{t::CHOOSE_FLAGS}</p>),
            // a port's row gave the port: only the rest is left to choose
            (None, _) if self.kind == HelperKind::CustomerNet && self.fixed_port => {
                html!(<p>{t::CHOOSE_NET_PREFIX}</p>)
            }
            (None, _) if self.kind == HelperKind::CustomerNet => html!(<p>{t::CHOOSE_NET}</p>),
            (None, _) if self.kind == HelperKind::Poe && self.fixed_port => {
                html!(<p>{t::CHOOSE_POE_PEER}</p>)
            }
            (None, _) if self.kind == HelperKind::Poe => html!(<p>{t::CHOOSE_POE}</p>),
            (None, _) if self.kind == HelperKind::RadioBridge => {
                html!(<p>{t::CHOOSE_RADIO_BRIDGE}</p>)
            }
            (None, _) if self.kind == HelperKind::RadioDisconnect => {
                html!(<p>{t::CHOOSE_RADIO_DISCONNECT}</p>)
            }
            (None, _) if self.kind == HelperKind::CustomerDisconnect => {
                html!(<p>{t::CHOOSE_CUSTOMER_DISCONNECT}</p>)
            }
            (None, _) if self.kind == HelperKind::PortVlan && self.fixed_port => {
                html!(<p>{t::CHOOSE_PORT_VLAN_GROUP_VLAN}</p>)
            }
            (None, _) if self.kind == HelperKind::PortVlan => html!(<p>{t::CHOOSE_PORT_VLAN}</p>),
            (None, _) if self.kind == HelperKind::BridgeLeave => {
                html!(<p>{t::CHOOSE_BRIDGE_LEAVE}</p>)
            }
            (None, _) if self.kind == HelperKind::AddressTakeover => {
                html!(<p>{t::CHOOSE_ADDRESS_TAKEOVER}</p>)
            }
            (None, _) if self.kind == HelperKind::NewDevice => {
                html!(<p>{t::CHOOSE_NEW_DEVICE_NAME}</p>)
            }
            (None, _) if self.kind == HelperKind::Rename => html!(<p>{t::CHOOSE_RENAME}</p>),
            (None, _) if self.fixed_port => html!(<p>{t::CHOOSE_PEER}</p>),
            (None, _) => html!(<p>{t::CHOOSE_PORTS}</p>),
            (_, None) if self.removed => html!(),
            (_, None) => html!(<Spinner size={SpinnerSize::Md}/>),
            (_, Some(Err(error))) => error.to_html(),
            (_, Some(Ok(plan))) if plan.netbox_plan.steps.is_empty() => html!(<p>{t::COMPLETE}</p>),
            (_, Some(Ok(plan))) => {
                let allowed = plan.allow_netbox_write;
                html! {<>
                    <ol class="helper-steps">
                        { for plan.netbox_plan.steps.iter().map(|step| html!(<li>{plan_step::describe(step)}</li>)) }
                    </ol>
                    if let Some(router) = &plan.netbox_plan.checked_with {
                        <p>{t::checked_with(router)}</p>
                    }
                    if plan.netbox_plan.steps.iter().any(|step| matches!(step, Step::DeleteAddress(_))) {
                        <p>{t::ADDRESSES_GO}</p>
                    }
                    if !plan.netbox_plan.cut_off.is_empty() {
                        <Alert inline=true title={t::CUT_OFF} r#type={AlertType::Warning}>
                            <ul>
                            { for plan.netbox_plan.cut_off.iter().map(|device| html!(<li>{&device.name}</li>)) }
                            </ul>
                        </Alert>
                    }
                    if let Some(replaced) = &plan.netbox_plan.replaced_address {
                        <Alert inline=true title={t::replaced_address(&replaced.on_device, &replaced.in_netbox)} r#type={AlertType::Warning}>
                            <p>{t::replaced_address_text(&replaced.on_device, &replaced.in_netbox)}</p>
                        </Alert>
                    }
                    if plan.netbox_plan.without_ipv6_transfer {
                        <Alert inline=true title={t::WITHOUT_IPV6_TRANSFER} r#type={AlertType::Warning}>
                            <p>{t::WITHOUT_IPV6_TRANSFER_TEXT}</p>
                        </Alert>
                    }
                    if let Some(bridge) = &plan.netbox_plan.emptied_bridge {
                        <Alert inline=true title={t::emptied_bridge(&bridge.name)} r#type={AlertType::Warning}>
                            <p>{t::EMPTIED_BRIDGE_TEXT}</p>
                        </Alert>
                    }
                    if !plan.netbox_plan.apply_together.is_empty() {
                        <Alert inline=true title={t::APPLY_TOGETHER} r#type={AlertType::Warning}>
                            <ul>
                            { for plan.netbox_plan.apply_together.iter().map(|device| html!(<li>{&device.name}</li>)) }
                            </ul>
                        </Alert>
                    }
                    if !plan.netbox_plan.undocumented.is_empty() {
                        <Alert inline=true title={t::UNDOCUMENTED} r#type={AlertType::Warning}>
                            <ul>
                            { for plan.netbox_plan.undocumented.iter().map(|taken| html!(
                                <li>{t::undocumented(&taken.address, &taken.route, taken.gateway.as_deref(), &taken.router)}</li>
                            ))}
                            </ul>
                        </Alert>
                    }
                    { self.preview_view() }
                    if !allowed {
                        <Alert inline=true title={t::LOCKED} r#type={AlertType::Info}/>
                    }
                    <div class="helper-actions">
                        <Button
                            variant={ButtonVariant::Secondary}
                            label={t::PREVIEW}
                            disabled={self.preview_loading || self.job_running}
                            onclick={ctx.link().callback(|_| NetboxHelperMsg::LoadPreview)}
                        />
                        {" "}
                        <Button
                            variant={ButtonVariant::Primary}
                            label={t::WRITE}
                            disabled={!allowed || self.job_running}
                            onclick={ctx.link().callback(|_| NetboxHelperMsg::Write)}
                        />
                    </div>
                </>}
            }
        }
    }
}
