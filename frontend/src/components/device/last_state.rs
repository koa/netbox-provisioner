//! Scope: The card of a device's last state on its overview; not reading the device
//! (`backend::last_state`), nor the live cards that do (`state_card`, `routeros`).
//!
//! docs/concepts/ui.md („Schnell: keine View wartet auf Geräte“): the overview shows at once
//! what the server read last (reached, RouterOS, board, figures) with how old it is; the parts
//! that ask the device come below it as they answer.
use crate::{
    components::widgets::facts::Facts,
    error::FrontendError,
    graphql::{
        authenticated::last_state::{DeviceLastState, LastState, LastStateVariables},
        request,
    },
    i18n::{condition as figures, device as t, network_map, problems},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Card, CardBody, CardHeader, CardTitle, DescriptionGroup, Spinner, SpinnerSize,
};
use yew::{Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct LastStateProps {
    pub id: u32,
}

pub struct LastStateCard {
    /// none while asked; `Ok(None)` for a device never read
    state: Option<Result<Option<LastState>, FrontendError>>,
}

pub enum LastStateMsg {
    State(Result<Option<LastState>, FrontendError>),
}

impl Component for LastStateCard {
    type Message = LastStateMsg;
    type Properties = LastStateProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let id = ctx.props().id as i32;
        spawn_local(async move {
            let state = request(
                scope.clone(),
                DeviceLastState::build(LastStateVariables { id }),
            )
            .await
            .map(|data| {
                data.topology
                    .device_by_id
                    .and_then(|device| device.last_state)
            });
            scope.send_message(LastStateMsg::State(state));
        });
        Self { state: None }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            LastStateMsg::State(state) => self.state = Some(state),
        }
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let body = match &self.state {
            None => html!(<Spinner size={SpinnerSize::Md} aria_label={t::LAST_STATE}/>),
            Some(Err(error)) => error.to_html(),
            Some(Ok(None)) => html!(<p>{t::LAST_STATE_NONE}</p>),
            Some(Ok(Some(state))) => facts(state),
        };
        html! {
            <Card>
                <CardHeader><CardTitle>{t::LAST_STATE}</CardTitle></CardHeader>
                <CardBody>{body}</CardBody>
            </Card>
        }
    }
}

fn ago(nanos: u64) -> String {
    problems::as_of(nanos / 1_000_000_000)
}

/// What was read last: reached and when, then the figures as of the last reach.
fn facts(state: &LastState) -> Html {
    let reached = match state.reached {
        true => t::last_reached(&ago(state.age)),
        false => t::last_not_reached(&ago(state.age), state.reached_age.map(ago).as_deref()),
    };
    let row = |term: &'static str, value: Option<String>| match value {
        Some(value) => html!(<DescriptionGroup {term}>{value}</DescriptionGroup>),
        None => html!(),
    };
    let memory = state
        .free_memory
        .zip(state.total_memory)
        .map(|(free, total)| figures::of_mib(free.0, total.0));
    let disk = state
        .free_hdd_space
        .zip(state.total_hdd_space)
        .map(|(free, total)| figures::of_mib(free.0, total.0));
    // the figures are as old as the last reach, which is older than the reading when it failed
    let figures_age = (!state.reached)
        .then_some(state.reached_age)
        .flatten()
        .map(|age| t::as_of_reach(&ago(age)));
    html! {<>
        <Facts>
            {row(t::LAST_REACHED, Some(reached))}
            {row(t::LAST_ROUTEROS, state.routeros.clone())}
            {row(t::LAST_BOARD, state.board.clone())}
            {row(t::LAST_UPTIME, state.uptime.map(|nanos| network_map::uptime(nanos / 1_000_000_000)))}
            {row(t::LAST_CPU, state.cpu_load.map(figures::percent))}
            {row(t::LAST_MEMORY, memory)}
            {row(t::LAST_DISK, disk)}
        </Facts>
        if let Some(age) = figures_age {
            <p class="pf-v6-u-text-color-subtle">{age}</p>
        }
    </>}
}
