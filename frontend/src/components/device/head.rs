//! Scope: The head of a device's page, from its route alone: its name with ▾ to its siblings,
//! its state, the actions on it, its board, the device the connection reached, how it is reached
//! (with the form for another address or credentials), and the tabs; nothing of a tab's content.
//!
//! It watches the device on its own (`DeviceHeadWatch`), apart from the page below it, through
//! the target chosen for it (`target::shared`, which the page follows too). „Anwenden“ and
//! „Umbenennen“ start here; the page shows the job running on the device as it shows any.
use crate::{
    components::{
        device::adjust_target::AdjustTarget,
        frame::switch::{DeviceSite, DeviceSwitch},
        helper_flow::HelperFlow,
        netbox_helper::{HelperKind, HelperPreset},
        widgets::popup::{MenuActionItem, MenuGroup, PopupMenu},
    },
    error::FrontendError,
    graphql::{
        Response,
        authenticated::{
            device::{
                AllowApply, ApplyDeviceCfg, Connected, RefreshDevice, TargetVariables,
                WwwCertificate,
            },
            device_head::{DeviceHeadWatch, HeadDevice},
            types::{DeviceVariables, JobState},
        },
        live::{Subscription, watch},
        request,
    },
    i18n::{device as t, helper, target},
    routes::{AppRoute, DeviceView},
    target::{
        SelectedTarget,
        shared::{self, Change},
    },
};
use cynic::{MutationBuilder, QueryBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, Color, Icon, Label, Level,
    MenuToggleVariant, TabRouterItem, TabsRouter, Title,
};
use yew::{
    AttrValue, Component, Context, Html, Properties, html, html_nested, platform::spawn_local,
};
use yew_nested_router::prelude::RouterContext;

/// Where the device stands, as the label beside its name says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadState {
    /// a job runs on it
    Running,
    /// it couldn't be reached
    Unreachable,
    /// the generator failed
    NotGenerated,
    /// applying would change it
    Pending,
    InLine,
}

impl HeadState {
    fn label(self) -> (&'static str, Color) {
        match self {
            HeadState::Running => (t::STATE_RUNNING, Color::Blue),
            HeadState::Unreachable => (t::UNREACHABLE, Color::Red),
            HeadState::NotGenerated => (t::NOT_GENERATED, Color::Red),
            HeadState::Pending => (t::STATE_PENDING, Color::Orange),
            HeadState::InLine => (t::IN_LINE, Color::Green),
        }
    }
}

/// The board a device reports, the NetBox device type's `model`, and whether they match.
struct Board {
    reported: String,
    netbox: String,
    matches: bool,
}

/// The device as the head shows it.
struct Seen {
    name: AttrValue,
    state: HeadState,
    /// `None` if it couldn't be reached
    board: Option<Board>,
    connected: Option<Connected>,
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceHeadProps {
    pub site: u32,
    pub id: u32,
}

pub struct DeviceHead {
    seen: Option<Seen>,
    error: Option<FrontendError>,
    allow_apply: bool,
    /// the form for another target is open
    show_target: bool,
    /// the helper „Umbenennen“ is open
    renaming: bool,
    /// an apply was asked for and hasn't shown as a job yet
    starting: bool,
    live: Option<Subscription>,
    watching: u64,
    router: Option<RouterContext<AppRoute>>,
}

pub enum DeviceHeadMsg {
    Seen(Box<Response<DeviceHeadWatch>>),
    Error(FrontendError),
    AllowApply(bool),
    Apply,
    Started(Result<(), FrontendError>),
    Reload,
    ShowTarget(bool),
    Target(SelectedTarget),
    Rename(bool),
    /// to a tab of the device: the changes after a helper, RouterOS from ⋮
    Go(DeviceView),
    Shared(Change),
}

impl Component for DeviceHead {
    type Message = DeviceHeadMsg;
    type Properties = DeviceHeadProps;

    fn create(ctx: &Context<Self>) -> Self {
        let watching = shared::watch(ctx.link().callback(DeviceHeadMsg::Shared));
        let scope = ctx.link().clone();
        spawn_local(async move {
            let allowed = request(scope.clone(), AllowApply::build(()))
                .await
                .is_ok_and(|data| data.allow_apply);
            scope.send_message(DeviceHeadMsg::AllowApply(allowed));
        });
        let router = ctx
            .link()
            .context::<RouterContext<AppRoute>>(Default::default())
            .map(|(router, _)| router);
        let mut head = Self {
            seen: None,
            error: None,
            allow_apply: false,
            show_target: false,
            renaming: false,
            starting: false,
            live: None,
            watching,
            router,
        };
        head.start_live(ctx);
        head
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let id = ctx.props().id;
        match msg {
            DeviceHeadMsg::Seen(response) => {
                self.seen = seen(*response);
                if self
                    .seen
                    .as_ref()
                    .is_some_and(|seen| seen.state == HeadState::Running)
                {
                    self.starting = false;
                }
            }
            DeviceHeadMsg::Error(error) => self.error = Some(error),
            DeviceHeadMsg::AllowApply(allowed) => self.allow_apply = allowed,
            DeviceHeadMsg::Apply => {
                self.starting = true;
                self.error = None;
                let variables = TargetVariables {
                    id: id as i32,
                    target: shared::target(id).input(),
                };
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let started = request(scope.clone(), ApplyDeviceCfg::build(variables))
                        .await
                        .map(|_| ());
                    scope.send_message(DeviceHeadMsg::Started(started));
                });
                // the page shows the job on its overview
                self.go(ctx, DeviceView::Show);
            }
            DeviceHeadMsg::Started(Ok(())) => return false,
            DeviceHeadMsg::Started(Err(error)) => {
                self.starting = false;
                self.error = Some(error);
            }
            DeviceHeadMsg::Reload => {
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let refresh = RefreshDevice::build(DeviceVariables { id: id as i32 });
                    if let Err(error) = request(scope.clone(), refresh).await {
                        scope.send_message(DeviceHeadMsg::Error(error));
                    }
                });
                return false;
            }
            DeviceHeadMsg::ShowTarget(show) => self.show_target = show,
            DeviceHeadMsg::Target(target) => shared::choose(id, target),
            DeviceHeadMsg::Rename(open) => self.renaming = open,
            DeviceHeadMsg::Go(view) => {
                self.go(ctx, view);
                return false;
            }
            DeviceHeadMsg::Shared(Change::Target(device)) if device == id => {
                self.seen = None;
                self.start_live(ctx);
            }
            DeviceHeadMsg::Shared(_) => return false,
        }
        true
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        if ctx.props().id != old.id {
            self.seen = None;
            self.start_live(ctx);
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let link = ctx.link();
        let seen = self.seen.as_ref();
        let reachable = seen.is_some_and(|seen| seen.board.is_some());
        let can_apply = self.allow_apply
            && !self.starting
            && seen.is_some_and(|seen| seen.state == HeadState::Pending);
        let state = seen.map(|seen| {
            let (label, color) = match self.starting {
                true => HeadState::Running.label(),
                false => seen.state.label(),
            };
            html!(<Label {label} {color}/>)
        });
        let target = shared::target(props.id);
        let tabs = DeviceView::ALL.into_iter().map(|view| {
            html_nested! {
                <TabRouterItem<AppRoute> to={AppRoute::device_tab(props.site, props.id, view)}
                    title={tab_title(view)}/>
            }
        });
        let name = seen.map(|seen| seen.name.clone()).unwrap_or_default();
        html! {
            <>
            <Card class="page-head device-head">
                <CardBody>
                    <div class="page-head-top">
                        <div class="page-title">
                            <Title level={Level::H1}>{name}</Title>
                            <DeviceSwitch device={props.id}/>
                        </div>
                        {state}
                        <div class="page-actions">
                            <Button variant={ButtonVariant::Link} label={t::RELOAD}
                                class="page-action-wide" onclick={link.callback(|_| DeviceHeadMsg::Reload)}/>
                            <Button variant={ButtonVariant::Primary} label={t::APPLY}
                                disabled={!can_apply} onclick={link.callback(|_| DeviceHeadMsg::Apply)}/>
                            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::EllipsisV)}
                                aria_label={t::MORE_ACTIONS} align_end=true>
                                <MenuGroup>
                                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Reload)}>{t::RELOAD}</MenuActionItem>
                                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Rename(true))}>{helper::RENAME}</MenuActionItem>
                                    if reachable {
                                        <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::ShowTarget(true))}>
                                            {t::CHANGE_ACCESS}
                                        </MenuActionItem>
                                    }
                                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Go(DeviceView::Routeros))}>
                                        {t::ROUTEROS_ACTIONS}
                                    </MenuActionItem>
                                </MenuGroup>
                            </PopupMenu>
                        </div>
                    </div>
                    <div class="page-facts">
                        <span>{t::SITE}{" "}<DeviceSite device={props.id}/></span>
                        if let Some(board) = seen.and_then(|seen| seen.board.as_ref()) {
                            <span>{t::BOARD}{" "}<b>{ board.reported.clone() }</b></span>
                        }
                        if let Some(connected) = seen.and_then(|seen| seen.connected.as_ref()) {
                            <span>{t::CONNECTED}{" "}<b>{ t::connected(&connected.address, connected.neighbor.as_deref(), &connected.identity) }</b></span>
                        }
                        <span>{target::ACCESS}{" "}<b>{ target::describe(&target) }</b></span>
                    </div>
                    {warnings(seen)}
                    if let Some(error) = &self.error {
                        {error.to_html()}
                    }
                    if reachable && self.show_target {
                        <AdjustTarget onchange={link.callback(DeviceHeadMsg::Target)} value={target.clone()}/>
                        <Button variant={ButtonVariant::Link} label={target::HIDE}
                            onclick={link.callback(|_| DeviceHeadMsg::ShowTarget(false))}/>
                    }
                </CardBody>
            </Card>
            <div class="page-tabs">
                <TabsRouter<AppRoute>>{ for tabs }</TabsRouter<AppRoute>>
            </div>
            if self.renaming {
                <HelperFlow
                    id={props.id}
                    {target}
                    preset={HelperPreset::Kind(HelperKind::Rename)}
                    title={helper::RENAME.to_string()}
                    onclose={link.callback(|()| DeviceHeadMsg::Rename(false))}
                    on_written={link.callback(|()| DeviceHeadMsg::Rename(false))}
                    on_apply={link.callback(|()| DeviceHeadMsg::Go(DeviceView::Show))}
                />
            }
            </>
        }
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        shared::unwatch(self.watching);
    }
}

impl DeviceHead {
    fn start_live(&mut self, ctx: &Context<Self>) {
        let id = ctx.props().id;
        let variables = TargetVariables {
            id: id as i32,
            target: shared::target(id).input(),
        };
        let scope = ctx.link().clone();
        self.live = None;
        self.live = Some(watch(
            ctx.link(),
            DeviceHeadWatch::build(variables),
            move |response| {
                scope.send_message(match response {
                    Ok(response) => DeviceHeadMsg::Seen(Box::new(response)),
                    Err(error) => DeviceHeadMsg::Error(error),
                })
            },
        ));
    }

    /// To the tab `view` of this device.
    fn go(&self, ctx: &Context<Self>, view: DeviceView) {
        if let Some(router) = &self.router {
            let props = ctx.props();
            router.push(AppRoute::device_tab(props.site, props.id, view));
        }
    }
}

/// A board other than NetBox's, an identity other than the name.
fn warnings(seen: Option<&Seen>) -> Html {
    let Some(seen) = seen else {
        return html!();
    };
    html! {<>
        if let Some(board) = seen.board.as_ref().filter(|board| !board.matches) {
            <Alert inline=true r#type={AlertType::Warning} title={t::other_device_type(&board.netbox)}/>
        }
        if let Some(connected) = &seen.connected {
            if connected.confirmed {
                <Alert inline=true r#type={AlertType::Info}
                    title={t::confirmed_identity(&connected.identity, &seen.name)}/>
            } else if !connected.same_name {
                <Alert inline=true r#type={AlertType::Warning}
                    title={t::other_identity(&connected.identity, &seen.name)}/>
            }
        }
    </>}
}

fn tab_title(view: DeviceView) -> &'static str {
    match view {
        DeviceView::Show => t::TAB_OVERVIEW,
        DeviceView::Interfaces => t::TAB_INTERFACES,
        DeviceView::Routeros => t::TAB_ROUTEROS,
        DeviceView::History => t::TAB_HISTORY,
    }
}

/// The device as an answer of the head's watch shows it: unreachable without its access, not
/// generated without a configuration.
fn seen(response: Response<DeviceHeadWatch>) -> Option<Seen> {
    let device: HeadDevice = response.data?.topology.device_by_id?;
    let running = device.jobs.iter().any(|job| job.state == JobState::Running);
    let (state, board, connected) = match device.access {
        None => (HeadState::Unreachable, None, None),
        Some(access) => {
            let board = Board {
                reported: access.device_stats.routerboard.device_type,
                netbox: access.device_stats.netbox_device_type,
                matches: access.device_stats.board_matches,
            };
            let state = match access.generate_cfg {
                None => HeadState::NotGenerated,
                Some(cfg)
                    if cfg.diff.script.trim().is_empty()
                        && !cfg.previous_password
                        && cfg.www_certificate != WwwCertificate::Needed =>
                {
                    HeadState::InLine
                }
                Some(_) => HeadState::Pending,
            };
            (state, Some(board), Some(access.connected))
        }
    };
    Some(Seen {
        name: device.name.into(),
        state: if running { HeadState::Running } else { state },
        board,
        connected,
    })
}
