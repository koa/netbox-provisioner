//! Scope: The open problems of a site or a device as the UI shows them: the table of a view,
//! the count in its tab, the alert above a device's overview; not finding them (the backend's
//! `problems`) nor their words (`i18n::problems`, `components::findings`, `pages::condition`).
//!
//! docs/concepts/ui.md („Probleme“): a container shows its objects' problems in a tab of their
//! own with their number in the tab's title; a device shows its own on top of its overview.
//! Each problem names its device as a link to the view that shows the reason. The list comes
//! from the server's snapshot (`topology.problems`), so it is there at once, and stays live.
use crate::{
    components::findings::{describe, severity_label},
    error::{FrontendError, ServerProblem},
    graphql::{
        authenticated::{
            condition::{ReadCondition, ReadConditionVariables},
            problems::{Problem, ProblemView, ProblemWhat, Problems, ProblemsVariables},
            types::{DeviceRef, Severity},
        },
        live::{Subscription, watch_data},
        request,
    },
    i18n::problems as t,
    pages::condition::condition_text,
    routes::{AppRoute, DeviceView, NetworkView},
};
use cynic::{QueryBuilder, SubscriptionBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Badge, Button, ButtonVariant, Card, CardBody, CardHeader,
    CardHeaderActionsObject, CardTitle, ComposableTable, Icon, List, ListItem, Spinner,
    SpinnerSize, TableBody, TableData, TableGridMode, TableMode, TableRow, TextModifier,
};
use yew::{Component, Context, Html, Properties, html, html_nested, platform::spawn_local};
use yew_nested_router::components::Link;

/// How the problems are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// the view's table in a card
    Table,
    /// „Probleme“ with their number, as a tab's title
    Tab,
    /// an alert with each reason, nothing without problems (a device's overview)
    Alert,
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ProblemsProps {
    /// the device's problems; else the site's
    #[prop_or_default]
    pub device: Option<u32>,
    #[prop_or_default]
    pub site: Option<u32>,
    /// a location's problems, with those of the locations in it
    #[prop_or_default]
    pub location: Option<u32>,
    pub shown: Shown,
}

/// The open problems of a device or a site, live.
pub struct ProblemsView {
    data: Option<Result<(String, Vec<Problem>), FrontendError>>,
    _subscription: Subscription,
    /// „Neu lesen“ of a site's routers runs
    reading: bool,
    /// what that read couldn't do (the routers' findings then stay as they were)
    read_error: Option<FrontendError>,
    /// the LSDB that read couldn't get: its links are unknown, not down
    lsdb_error: Option<String>,
}

pub enum ProblemsMsg {
    Data(Result<(String, Vec<Problem>), FrontendError>),
    /// read the site's routers anew (`networkCondition(siteId)`)
    ReadAgain,
    /// that read is done (the LSDB's error, if any); the new findings come over the
    /// subscription
    ReadDone(Result<Option<String>, FrontendError>),
}

impl Component for ProblemsView {
    type Message = ProblemsMsg;
    type Properties = ProblemsProps;

    fn create(ctx: &Context<Self>) -> Self {
        let props = ctx.props();
        let variables = ProblemsVariables {
            site: props.site.map(|site| site as i32),
            location: props.location.map(|location| location as i32),
            device: props.device.map(|device| device as i32),
        };
        let scope = ctx.link().clone();
        let subscription = watch_data(ctx.link(), Problems::build(variables), move |data| {
            let data = data.map(|data| (data.topology.netbox_url, data.topology.problems));
            scope.send_message(ProblemsMsg::Data(data));
        });
        Self {
            data: None,
            _subscription: subscription,
            reading: false,
            read_error: None,
            lsdb_error: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ProblemsMsg::Data(data) => self.data = Some(data),
            ProblemsMsg::ReadAgain => {
                let Some(site) = ctx.props().site else {
                    return false;
                };
                self.reading = true;
                self.read_error = None;
                self.lsdb_error = None;
                let scope = ctx.link().clone();
                let query = ReadCondition::build(ReadConditionVariables {
                    site: Some(site as i32),
                });
                spawn_local(async move {
                    let done = request(scope.clone(), query).await.map(|data| {
                        data.topology
                            .network_condition
                            .lsdb_error
                            .map(|error| ServerProblem::from(&error).text())
                    });
                    scope.send_message(ProblemsMsg::ReadDone(done));
                });
            }
            ProblemsMsg::ReadDone(done) => {
                self.reading = false;
                match done {
                    Ok(lsdb_error) => self.lsdb_error = lsdb_error,
                    Err(error) => self.read_error = Some(error),
                }
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        match ctx.props().shown {
            Shown::Tab => self.tab(),
            Shown::Alert => self.alert(),
            Shown::Table => self.table(ctx),
        }
    }
}

impl ProblemsView {
    fn tab(&self) -> Html {
        let count = match &self.data {
            Some(Ok((_, problems))) if !problems.is_empty() => Some(problems.len()),
            _ => None,
        };
        html! {<>
            {t::TAB}
            if let Some(count) = count {
                {" "}<Badge read=false>{count.to_string()}</Badge>
            }
        </>}
    }

    fn alert(&self) -> Html {
        let Some(Ok((netbox, problems))) = &self.data else {
            return html!();
        };
        if problems.is_empty() {
            return html!();
        }
        let r#type = match problems.iter().any(|p| p.severity == Severity::Error) {
            true => AlertType::Danger,
            false => AlertType::Warning,
        };
        html! {
            <Alert inline=true {r#type} title={t::device_alert(problems.len())}>
                <List>
                    { for problems.iter().map(|problem| html_nested! {
                        <ListItem>{reason(netbox, problem)}{as_of(problem)}</ListItem>
                    }) }
                </List>
            </Alert>
        }
    }

    fn table(&self, ctx: &Context<Self>) -> Html {
        let body = match &self.data {
            None => html!(<Spinner size={SpinnerSize::Md} aria_label={t::LOADING}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok((_, problems))) if problems.is_empty() => html!(<p>{t::NONE}</p>),
            Some(Ok((netbox, problems))) => {
                let rows = problems.iter().map(|problem| {
                    html_nested! {
                        <TableRow>
                            <TableData data_label={t::COL_STATE} text_modifier={TextModifier::NoWrap}>{severity_label(problem.severity)}</TableData>
                            <TableData data_label={t::COL_OBJECT} text_modifier={TextModifier::NoWrap}>{object(problem)}</TableData>
                            <TableData data_label={t::COL_PLACE}>{place(problem)}</TableData>
                            <TableData data_label={t::COL_REASON}>{reason(netbox, problem)}</TableData>
                            <TableData data_label={t::COL_AS_OF} text_modifier={TextModifier::NoWrap}>{as_of_cell(problem)}</TableData>
                        </TableRow>
                    }
                });
                html! {
                    <ComposableTable mode={TableMode::Compact} grid={TableGridMode::Medium}>
                        {crate::components::widgets::table::plain_head(&[
                            t::COL_STATE, t::COL_OBJECT, t::COL_PLACE, t::COL_REASON, t::COL_AS_OF,
                        ])}
                        <TableBody>{ for rows }</TableBody>
                    </ComposableTable>
                }
            }
        };
        let props = ctx.props();
        let intro = match (props.location, props.site) {
            (Some(_), _) => t::LOCATION_INTRO,
            (None, Some(_)) => t::SITE_INTRO,
            (None, None) => t::NETWORK_INTRO,
        };
        // a site's routers read anew, as „Zustand“ reads them all
        let read_again =
            (props.site.is_some() && props.location.is_none()).then(|| CardHeaderActionsObject {
                actions: html! {
                    <div class="row-buttons">
                        if self.reading {
                            <Spinner size={SpinnerSize::Md} aria_label={t::READING}/>
                        }
                        <Button
                            variant={ButtonVariant::Secondary}
                            icon={Icon::SyncAlt}
                            label={t::READ_AGAIN}
                            disabled={self.reading}
                            onclick={ctx.link().callback(|_| ProblemsMsg::ReadAgain)}
                        />
                    </div>
                },
                has_no_offset: false,
                class: Default::default(),
            });
        html! {
            <Card>
                <CardHeader actions={read_again}><CardTitle>{t::TITLE}</CardTitle></CardHeader>
                <CardBody>
                    <p class="pf-v6-u-text-color-subtle">{intro}</p>
                    if let Some(error) = &self.read_error {
                        {error.to_html()}
                    }
                    if let Some(error) = &self.lsdb_error {
                        <Alert inline=true r#type={AlertType::Warning} title={crate::i18n::condition::lsdb_error(error)}/>
                    }
                    {body}
                </CardBody>
            </Card>
        }
    }
}

/// The view a problem is looked at in.
fn target(problem: &Problem, device: &DeviceRef) -> AppRoute {
    match problem.view {
        ProblemView::DevicePorts => AppRoute::device_tab(device.id as u32, DeviceView::Ports),
        ProblemView::NetworkProblems => AppRoute::network(NetworkView::Problems),
        ProblemView::DeviceOverview | ProblemView::Other => AppRoute::device(device.id as u32),
    }
}

/// The problem's first device as a link to the view showing it; the network without one.
fn object(problem: &Problem) -> Html {
    match problem.devices.first() {
        Some(device) => html! {
            <Link<AppRoute> to={target(problem, device)}>{device.name.clone()}</Link<AppRoute>>
        },
        None => html!({ t::NETWORK }),
    }
}

/// Where the problem's device is: site › location; a dash for the network.
fn place(problem: &Problem) -> Html {
    match problem.place.is_empty() {
        true => html!({ t::NO_PLACE }),
        false => html!({ problem.place.join(" › ") }),
    }
}

/// What the problem says.
fn reason(netbox: &str, problem: &Problem) -> Html {
    match &problem.what {
        ProblemWhat::Finding(finding) => describe(netbox, &finding.kind),
        ProblemWhat::ConditionFinding(finding) => html!({ condition_text(finding) }),
        ProblemWhat::NotReached(not_reached) => {
            html!({ t::not_reached(not_reached.reached_age.map(seconds)) })
        }
        ProblemWhat::Other => html!({ t::UNKNOWN }),
    }
}

fn seconds(nanos: u64) -> u64 {
    nanos / 1_000_000_000
}

/// How old the reading is, or that it is NetBox's.
fn as_of_cell(problem: &Problem) -> Html {
    match problem.age {
        Some(age) => html!({ t::as_of(seconds(age)) }),
        None => html!({ t::FROM_NETBOX }),
    }
}

/// How old the reading is, after the reason in the alert; nothing for NetBox's.
fn as_of(problem: &Problem) -> Html {
    match problem.age {
        Some(age) => html! {
            <span class="pf-v6-u-text-color-subtle">{" ("}{t::as_of(seconds(age))}{")"}</span>
        },
        None => html!(),
    }
}
