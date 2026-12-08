//! Scope: The head of the device page: its name with ▾ to its siblings, its state, the actions
//! on it, its board, the device the connection reached and how it is reached (with the form for
//! another address or credentials), and the parts of it that couldn't be read; nothing else.
use crate::{
    components::{
        device::adjust_target::AdjustTarget,
        frame::switch::{DeviceSite, DeviceSwitch},
        widgets::popup::{MenuActionItem, MenuGroup, PopupMenu},
    },
    graphql::authenticated::device::Connected,
    i18n::{device as t, helper, target},
    target::SelectedTarget,
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, Color, HelperText, HelperTextItem,
    HelperTextItemVariant, Icon, Label, Level, MenuToggleVariant, Title,
};
use yew::{AttrValue, Callback, Component, Context, Html, Properties, html, html_nested};

/// The board a device that answered reports, against NetBox's.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// as `/system/routerboard` reports it
    pub board: Box<str>,
    /// the `model` of its NetBox device type
    pub netbox_device_type: Box<str>,
    pub matches: bool,
}

/// Where the device stands, as the label beside its name says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadState {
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

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceHeadProps {
    /// its name in NetBox, and its NetBox id for ▾ to the other devices of its site
    pub name: AttrValue,
    pub id: u32,
    pub state: HeadState,
    /// `None` if the device couldn't be reached
    pub board: Option<Board>,
    /// the device the connection reached, `None` if it couldn't be reached
    pub connected: Option<Connected>,
    /// parts of it that couldn't be read
    #[prop_or_default]
    pub side_problems: Box<[Box<str>]>,
    pub target: SelectedTarget,
    pub on_target: Callback<SelectedTarget>,
    /// „Anwenden“ can start: something to apply, nothing running, writing allowed
    pub can_apply: bool,
    pub on_apply: Callback<()>,
    pub on_reload: Callback<()>,
    /// „Umbenennen“: the helper giving it a new name in NetBox
    pub on_rename: Callback<()>,
    /// to the tab with update, downgrade, reboot and power cycle
    pub on_routeros: Callback<()>,
}

/// The head; the form for another target opens in it on a device that answered (on one that
/// doesn't, the page shows it with the changes).
pub struct DeviceHead {
    show_target: bool,
}

impl Component for DeviceHead {
    /// open or close the form
    type Message = bool;
    type Properties = DeviceHeadProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self { show_target: false }
    }

    fn update(&mut self, _ctx: &Context<Self>, show: bool) -> bool {
        self.show_target = show;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let reachable = props.board.is_some();
        let show = !self.show_target;
        let (state, color) = props.state.label();
        let warnings = html! {<>
            if let Some(board) = props.board.as_ref().filter(|board| !board.matches) {
                <Alert inline=true r#type={AlertType::Warning}
                    title={t::other_device_type(&board.netbox_device_type)}/>
            }
            if let Some(connected) = &props.connected {
                if connected.confirmed {
                    <Alert inline=true r#type={AlertType::Info}
                        title={t::confirmed_identity(&connected.identity, &props.name)}/>
                } else if !connected.same_name {
                    <Alert inline=true r#type={AlertType::Warning}
                        title={t::other_identity(&connected.identity, &props.name)}/>
                }
            }
        </>};
        html! {
            <Card class="page-head device-head">
                <CardBody>
                    <div class="page-head-top">
                        <div class="page-title">
                            <Title level={Level::H1}>{ props.name.clone() }</Title>
                            <DeviceSwitch device={props.id}/>
                        </div>
                        <Label label={state} {color}/>
                        <div class="page-actions">
                            <Button variant={ButtonVariant::Link} label={t::RELOAD}
                                class="page-action-wide" onclick={props.on_reload.reform(|_| ())}/>
                            <Button variant={ButtonVariant::Primary} label={t::APPLY}
                                disabled={!props.can_apply} onclick={props.on_apply.reform(|_| ())}/>
                            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::EllipsisV)}
                                aria_label={t::MORE_ACTIONS} align_end=true>
                                <MenuGroup>
                                    <MenuActionItem onclick={props.on_reload.clone()}>{t::RELOAD}</MenuActionItem>
                                    <MenuActionItem onclick={props.on_rename.clone()}>{helper::RENAME}</MenuActionItem>
                                    if reachable {
                                        <MenuActionItem onclick={ctx.link().callback(move |()| show)}>
                                            {t::CHANGE_ACCESS}
                                        </MenuActionItem>
                                    }
                                    <MenuActionItem onclick={props.on_routeros.clone()}>{t::ROUTEROS_ACTIONS}</MenuActionItem>
                                </MenuGroup>
                            </PopupMenu>
                        </div>
                    </div>
                    <div class="page-facts">
                        <span>{t::SITE}{" "}<DeviceSite device={props.id}/></span>
                        if let Some(board) = &props.board {
                            <span>{t::BOARD}{" "}<b>{ board.board.as_ref() }</b></span>
                        }
                        if let Some(connected) = &props.connected {
                            <span>{t::CONNECTED}{" "}<b>{ t::connected(&connected.address, connected.neighbor.as_deref(), &connected.identity) }</b></span>
                        }
                        <span>{target::ACCESS}{" "}<b>{ target::describe(&props.target) }</b></span>
                    </div>
                    {warnings}
                    if !props.side_problems.is_empty() {
                        <HelperText>
                            { for props.side_problems.iter().map(|problem| html_nested! {
                                <HelperTextItem variant={HelperTextItemVariant::Warning}>
                                    {problem.to_string()}
                                </HelperTextItem>
                            })}
                        </HelperText>
                    }
                    if reachable && self.show_target {
                        <AdjustTarget onchange={props.on_target.clone()} value={props.target.clone()}/>
                        <Button variant={ButtonVariant::Link} label={target::HIDE}
                            onclick={ctx.link().callback(|_| false)}/>
                    }
                </CardBody>
            </Card>
        }
    }
}
