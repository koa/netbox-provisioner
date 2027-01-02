//! Scope: The head of a device's page, from its route alone: its name with ▾ to its siblings,
//! its state, the actions on it, its board, the device the connection reached, the networks it
//! filters as their gateway (the internal firewall), how it is reached
//! (with the form for another address or credentials), and the tabs; nothing of a tab's content.
//!
//! It watches the device on its own (`DeviceHeadWatch`), apart from the page below it, through
//! the target chosen for it (`target::chosen`; the page follows a change too, `page_change`). „Anwenden“ and
//! „Umbenennen“ start here; the page shows the job running on the device as it shows any.
use crate::{
    components::{
        device::{adjust_target::AdjustTarget, changes::nothing_to_do},
        findings::external_link,
        frame::{
            page_head::{HeadCard, HeadLabel},
            switch::{DeviceSite, DeviceSwitch, Sites, site_of},
        },
        helper_flow::HelperFlow,
        label_printer::{
            PrintLabelDialog, check_supported,
            texts::{DeviceLabel, device_texts, device_url},
        },
        netbox_helper::{HelperKind, HelperPreset},
        widgets::popup::{MenuActionItem, MenuGroup, PopupMenu},
    },
    error::FrontendError,
    graphql::{
        Response, ask_allow_apply,
        authenticated::{
            device::{
                AccessWay, ApplyDeviceCfg, Connected, ForgetDeviceAddress, RefreshDevice,
                TargetVariables, WwwCertificate,
            },
            device_head::{DeviceHeadWatch, HeadAddress, HeadDevice},
            types::{DeviceVariables, JobState},
        },
        live::{Subscription, watch},
        request,
    },
    i18n::{device as t, helper, label_printer, objects, target},
    page_change::{self, Change, Watching},
    routes::{self, AppRoute, DeviceView},
    target::{SelectedTarget, choose, chosen},
};
use cynic::{MutationBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Color, Icon, MenuToggleVariant, TabRouterItem,
    TabsRouter,
};
use yew::{
    AttrValue, Component, Context, Html, Properties, html, html_nested, platform::spawn_local,
};
use yew_nested_router::components::Link;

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
    fn label(self) -> HeadLabel {
        match self {
            HeadState::Running => HeadLabel::new(t::STATE_RUNNING, Color::Blue),
            HeadState::Unreachable => HeadLabel::new(t::UNREACHABLE, Color::Red),
            HeadState::NotGenerated => HeadLabel::new(t::NOT_GENERATED, Color::Red),
            HeadState::Pending => HeadLabel::new(t::STATE_PENDING, Color::Orange),
            HeadState::InLine => HeadLabel::new(t::IN_LINE, Color::Green),
        }
    }
}

/// The board a device reports, the NetBox device type's `model`, and whether they match.
struct Board {
    /// the model `/system/routerboard` reports, compared with NetBox's device type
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
    /// the networks it filters as their gateway, worded
    internal_firewall: Box<[String]>,
    /// its NetBox location and those it is in, outermost first
    location: Box<[String]>,
    /// its primary addresses in NetBox
    ipv4: Option<String>,
    ipv6: Option<String>,
    /// NetBox' web UI, ending in `/`
    netbox: String,
    /// the board's name (`board-name`) as the lists show it, from the last state
    board_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceHeadProps {
    pub id: u32,
    /// the view shown and the draft in its query, for the tabs
    #[prop_or_default]
    pub view: DeviceView,
    #[prop_or_default]
    pub draft: Option<String>,
    /// the sites with their devices (`PageHead`), for ▾ and the site among the facts
    pub sites: Sites,
}

pub struct DeviceHead {
    seen: Option<Seen>,
    error: Option<FrontendError>,
    allow_apply: bool,
    /// the form for another target is open
    show_target: bool,
    /// the helper „Umbenennen“ is open
    renaming: bool,
    /// „Board erfassen“ is open
    capturing: bool,
    /// the browser can talk to a label printer (Web Bluetooth)
    printer_supported: bool,
    /// „Etikett drucken“ is open
    printing: bool,
    /// an apply was asked for and hasn't shown as a job yet
    starting: bool,
    live: Option<Subscription>,
    /// another target chosen (`page_change`)
    _watching: Watching,
}

pub enum DeviceHeadMsg {
    Seen(Box<Response<DeviceHeadWatch>>),
    Error(FrontendError),
    AllowApply(Result<bool, FrontendError>),
    Apply,
    Started(Result<(), FrontendError>),
    Reload,
    /// the address kept for the device goes
    ForgetAddress,
    ShowTarget(bool),
    Target(SelectedTarget),
    Rename(bool),
    Capture(bool),
    PrinterSupported(bool),
    PrintLabel(bool),
    /// to a tab of the device: the changes after a helper, RouterOS from ⋮
    Go(DeviceView),
    Changed(Change),
}

impl Component for DeviceHead {
    type Message = DeviceHeadMsg;
    type Properties = DeviceHeadProps;

    fn create(ctx: &Context<Self>) -> Self {
        ask_allow_apply(ctx.link(), DeviceHeadMsg::AllowApply);
        check_supported(ctx.link(), DeviceHeadMsg::PrinterSupported);
        let mut head = Self {
            seen: None,
            error: None,
            allow_apply: false,
            show_target: false,
            renaming: false,
            capturing: false,
            printer_supported: false,
            printing: false,
            starting: false,
            live: None,
            _watching: page_change::watch(ctx.link().callback(DeviceHeadMsg::Changed)),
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
            DeviceHeadMsg::AllowApply(Ok(allowed)) => self.allow_apply = allowed,
            DeviceHeadMsg::AllowApply(Err(error)) => self.error = Some(error),
            DeviceHeadMsg::Apply => {
                self.starting = true;
                self.error = None;
                let variables = TargetVariables { id: id as i32 };
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let started = request(scope.clone(), ApplyDeviceCfg::build(variables))
                        .await
                        .map(|_| ());
                    scope.send_message(DeviceHeadMsg::Started(started));
                });
                // the page shows the job with the changes it applies
                self.go(ctx, DeviceView::Changes);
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
            DeviceHeadMsg::ForgetAddress => {
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let forget = ForgetDeviceAddress::build(DeviceVariables { id: id as i32 });
                    if let Err(error) = request(scope.clone(), forget).await {
                        scope.send_message(DeviceHeadMsg::Error(error));
                    }
                });
                return false;
            }
            DeviceHeadMsg::ShowTarget(show) => self.show_target = show,
            DeviceHeadMsg::Target(target) => choose(id, target),
            DeviceHeadMsg::Rename(open) => self.renaming = open,
            DeviceHeadMsg::Capture(open) => self.capturing = open,
            DeviceHeadMsg::PrinterSupported(supported) => self.printer_supported = supported,
            DeviceHeadMsg::PrintLabel(open) => self.printing = open,
            DeviceHeadMsg::Go(view) => {
                self.go(ctx, view);
                return false;
            }
            DeviceHeadMsg::Changed(Change::Target(device)) if device == id => {
                self.seen = None;
                self.start_live(ctx);
            }
            DeviceHeadMsg::Changed(_) => return false,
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
        let state = seen.map(|seen| match self.starting {
            true => HeadState::Running.label(),
            false => seen.state.label(),
        });
        let target = chosen(props.id);
        // the current view's tab is its route with what the query holds (a draft), so it stays
        // marked
        let tabs = DeviceView::ALL.into_iter().map(|view| {
            let to = match &props.draft {
                Some(draft) if props.view == view => {
                    AppRoute::device_draft(props.id, view, draft.clone())
                }
                _ => AppRoute::device_tab(props.id, view),
            };
            html_nested! {
                <TabRouterItem<AppRoute> {to} title={tab_title(view)}/>
            }
        });
        // NetBox's name from the sites while the device is read
        let name = seen.map(|seen| seen.name.clone()).unwrap_or_else(|| {
            site_of(&props.sites, props.id)
                .and_then(|site| site.devices.iter().find(|d| d.id as u32 == props.id))
                .map(|device| device.name.clone().into())
                .unwrap_or_default()
        });
        let in_netbox = seen.map(|seen| {
            external_link(
                format!("{}dcim/devices/{}/", seen.netbox, props.id),
                html!({ objects::IN_NETBOX }),
            )
        });
        let actions = html! {<>
            {in_netbox}
            <Button variant={ButtonVariant::Link} label={t::RELOAD}
                class="page-action-wide" onclick={link.callback(|_| DeviceHeadMsg::Reload)}/>
            <Button variant={ButtonVariant::Primary} label={t::APPLY}
                disabled={!can_apply} onclick={link.callback(|_| DeviceHeadMsg::Apply)}/>
            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::EllipsisV)}
                aria_label={t::MORE_ACTIONS} align_end=true>
                <MenuGroup>
                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Reload)}>{t::RELOAD}</MenuActionItem>
                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Rename(true))}>{helper::RENAME}</MenuActionItem>
                    if self.printer_supported && seen.is_some() {
                        <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::PrintLabel(true))}>{label_printer::PRINT}</MenuActionItem>
                    }
                    if reachable {
                        <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Capture(true))}>{helper::BOARD_PROFILE}</MenuActionItem>
                        <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::ShowTarget(true))}>
                            {t::CHANGE_ACCESS}
                        </MenuActionItem>
                    }
                    <MenuActionItem onclick={link.callback(|()| DeviceHeadMsg::Go(DeviceView::Software))}>
                        {t::ROUTEROS_ACTIONS}
                    </MenuActionItem>
                </MenuGroup>
            </PopupMenu>
        </>};
        let facts = html! {<>
            <span>{t::SITE}{" "}<DeviceSite device={props.id} sites={props.sites.clone()}/></span>
            // the board's name as every list has it; the model until the device was read once
            if let Some(board) = seen.and_then(|seen| {
                seen.board_name.clone().or_else(|| seen.board.as_ref().map(|b| b.reported.clone()))
            }) {
                <span>{t::BOARD}{" "}<b>{ board }</b></span>
            }
            if let Some(connected) = seen.and_then(|seen| seen.connected.as_ref()) {
                <span>
                    {t::CONNECTED}{" "}
                    <b>{ t::connected(&connected.address, None, &connected.identity) }</b>
                    // the neighbor the tunnel goes through, a link to it where NetBox has it
                    if let Some(neighbor) = &connected.neighbor {
                        {t::VIA}
                        <b>{ match neighbor_id(&props.sites, neighbor) {
                            Some(id) => html! {
                                <Link<AppRoute> to={AppRoute::device(id)}>{neighbor.clone()}</Link<AppRoute>>
                            },
                            None => html!({ neighbor.clone() }),
                        } }</b>
                    }
                    {" "}{ t::access_way(way_name(connected.way), connected.kept) }
                    if connected.kept {
                        {" "}
                        <Button variant={ButtonVariant::Link} label={t::FORGET_ADDRESS}
                            onclick={ctx.link().callback(|_| DeviceHeadMsg::ForgetAddress)}/>
                    }
                </span>
            }
            <span>{target::ACCESS}{" "}<b>{ target::describe(&target) }</b></span>
            if let Some(seen) = seen.filter(|seen| !seen.internal_firewall.is_empty()) {
                <span title={t::INTERNAL_FIREWALL_COST}>
                    {t::INTERNAL_FIREWALL}{" "}<b>{ seen.internal_firewall.join(", ") }</b>
                </span>
            }
        </>};
        let site_name = site_of(&props.sites, props.id).map(|site| site.name.as_str());
        let place = seen
            .filter(|seen| !seen.location.is_empty())
            .map(|seen| seen.location.join(", "))
            .or_else(|| site_name.map(str::to_string));
        let url = gloo::utils::window()
            .location()
            .origin()
            .ok()
            .map(|origin| device_url(&origin, props.id));
        let label = DeviceLabel {
            name: name.as_str(),
            place: place.as_deref(),
            ipv4: seen.and_then(|seen| seen.ipv4.as_deref()),
            ipv6: seen.and_then(|seen| seen.ipv6.as_deref()),
            url: url.as_deref(),
        };
        html! {
            <>
            <HeadCard title={name.clone()}
                switch={html!(<DeviceSwitch device={props.id} sites={props.sites.clone()}/>)}
                label={state} {actions} {facts}>
                {warnings(seen)}
                if let Some(error) = &self.error {
                    {error.to_html()}
                }
                if reachable && self.show_target {
                    <AdjustTarget onchange={link.callback(DeviceHeadMsg::Target)} value={target.clone()}/>
                    <Button variant={ButtonVariant::Link} label={target::HIDE}
                        onclick={link.callback(|_| DeviceHeadMsg::ShowTarget(false))}/>
                }
            </HeadCard>
            <div class="page-tabs">
                <TabsRouter<AppRoute>>{ for tabs }</TabsRouter<AppRoute>>
            </div>
            if self.capturing {
                <HelperFlow
                    inline=true
                    id={props.id}
                    target={target.clone()}
                    preset={HelperPreset::Kind(HelperKind::BoardProfile)}
                    title={helper::BOARD_PROFILE.to_string()}
                    onclose={link.callback(|()| DeviceHeadMsg::Capture(false))}
                    on_written={link.callback(|()| DeviceHeadMsg::Capture(false))}
                    on_apply={link.callback(|()| DeviceHeadMsg::Go(DeviceView::Changes))}
                />
            }
            if self.printing {
                <PrintLabelDialog texts={device_texts(&label)}
                    onclose={link.callback(|()| DeviceHeadMsg::PrintLabel(false))}/>
            }
            if self.renaming {
                <HelperFlow
                    inline=true
                    id={props.id}
                    {target}
                    preset={HelperPreset::Kind(HelperKind::Rename)}
                    title={helper::RENAME.to_string()}
                    onclose={link.callback(|()| DeviceHeadMsg::Rename(false))}
                    on_written={link.callback(|()| DeviceHeadMsg::Rename(false))}
                    on_apply={link.callback(|()| DeviceHeadMsg::Go(DeviceView::Changes))}
                />
            }
            </>
        }
    }
}

impl DeviceHead {
    fn start_live(&mut self, ctx: &Context<Self>) {
        let id = ctx.props().id;
        let variables = TargetVariables { id: id as i32 };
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
        let props = ctx.props();
        routes::go(ctx.link(), AppRoute::device_tab(props.id, view));
    }
}

/// The id of the device named `name` among the sites' devices.
fn neighbor_id(sites: &Sites, name: &str) -> Option<u32> {
    sites
        .iter()
        .flat_map(|site| &site.devices)
        .find(|device| device.name == name)
        .map(|device| device.id as u32)
}

fn way_name(way: AccessWay) -> &'static str {
    match way {
        AccessWay::Primary => t::WAY_PRIMARY,
        AccessWay::Netbox => t::WAY_NETBOX,
        AccessWay::Manual => t::WAY_MANUAL,
        AccessWay::Neighbor => t::WAY_NEIGHBOR,
        AccessWay::Other => "",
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
        DeviceView::Overview => t::TAB_OVERVIEW,
        DeviceView::Ports => t::TAB_PORTS,
        DeviceView::Connections => t::TAB_CONNECTIONS,
        DeviceView::Nets => t::TAB_NETS,
        DeviceView::Wifi => t::TAB_WIFI,
        DeviceView::Vpn => t::TAB_VPN,
        DeviceView::Changes => t::TAB_CHANGES,
        DeviceView::Software => t::TAB_SOFTWARE,
        DeviceView::History => t::TAB_HISTORY,
        // no tab: reached from the ports and connections
        DeviceView::Port { .. } => t::TAB_PORTS,
    }
}

/// The device as an answer of the head's watch shows it: unreachable without its access, not
/// generated without a configuration.
fn seen(response: Response<DeviceHeadWatch>) -> Option<Seen> {
    let topology = response.data?.topology;
    let netbox = topology.netbox_url;
    let device: HeadDevice = topology.device_by_id?;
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
                    if nothing_to_do(
                        &cfg.diff.script,
                        cfg.previous_password,
                        cfg.www_certificate == WwwCertificate::Needed,
                    ) =>
                {
                    HeadState::InLine
                }
                Some(_) => HeadState::Pending,
            };
            (state, Some(board), Some(access.connected))
        }
    };
    let internal_firewall = device
        .internal_firewall
        .iter()
        .map(|net| t::gateway_firewall(&net.interface, net.guest, net.protected))
        .collect();
    Some(Seen {
        name: device.name.into(),
        state: if running { HeadState::Running } else { state },
        board,
        connected,
        internal_firewall,
        location: device.location_path.into(),
        ipv4: address(device.primary_ipv4),
        ipv6: address(device.primary_ipv6),
        netbox,
        board_name: device.last_state.and_then(|state| state.board),
    })
}

/// The IP of one of the device's addresses in NetBox.
fn address(address: Option<HeadAddress>) -> Option<String> {
    address
        .and_then(|address| address.address)
        .map(|address| address.ip)
}
