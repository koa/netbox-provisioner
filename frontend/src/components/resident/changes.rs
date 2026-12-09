//! Scope: The tab of a resident's saved changes: each with how far it has reached its devices
//! (the view reads them every 15 s), and taking one back (its parts go to the view as
//! drafts); not saving them (`save_dialog`).
use crate::components::widgets::facts::Facts;
use crate::{
    error::FrontendError,
    graphql::{
        request,
        resident::changes::{
            ChangeDevice, ChangeState, RolloutState, UndoChangeQuery, UndoChangeVariables, UndoStep,
        },
    },
    i18n::{auto_rollout as rollout, change_rollout, resident as t},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardFooter, CardHeader, CardSize, CardTitle, Color,
    DescriptionGroup, Label,
};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ChangesProps {
    pub resident: i32,
    /// the saved changes, the newest first; none while read
    pub changes: Option<Vec<ChangeState>>,
    /// reading them failed the last time: why
    pub failed: Option<Html>,
    /// read them again, after a failure
    pub on_read_again: Callback<()>,
    /// what takes a change back: the view makes drafts of it and opens the preview
    pub on_undo: Callback<Vec<UndoStep>>,
}

pub struct ChangesTab {
    /// taking a change back failed, or it can't be anymore (none of it left)
    undo_failed: Option<Option<FrontendError>>,
}

pub enum ChangesMsg {
    /// take the change with this id back
    Undo(i32),
    UndoAnswer(Result<Vec<UndoStep>, FrontendError>),
}

impl Component for ChangesTab {
    type Message = ChangesMsg;
    type Properties = ChangesProps;

    fn create(_ctx: &Context<Self>) -> Self {
        ChangesTab { undo_failed: None }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ChangesMsg::Undo(change) => {
                let scope = ctx.link().clone();
                let variables = UndoChangeVariables {
                    resident: ctx.props().resident,
                    change,
                };
                self.undo_failed = None;
                spawn_local(async move {
                    let answer = request(scope.clone(), UndoChangeQuery::build(variables))
                        .await
                        .map(|data| data.undo_change);
                    scope.send_message(ChangesMsg::UndoAnswer(answer));
                });
                true
            }
            ChangesMsg::UndoAnswer(Ok(steps)) if steps.is_empty() => {
                self.undo_failed = Some(None);
                true
            }
            ChangesMsg::UndoAnswer(Ok(steps)) => {
                ctx.props().on_undo.emit(steps);
                false
            }
            ChangesMsg::UndoAnswer(Err(error)) => {
                self.undo_failed = Some(Some(error));
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let failed = props.failed.clone().map(|error| {
            let again = props.on_read_again.reform(|_| ());
            html! {
                <>
                    {error}
                    <Button variant={ButtonVariant::Link} label={t::READ_AGAIN} onclick={again}/>
                </>
            }
        });
        let changes = match (&props.changes, failed) {
            (_, Some(failed)) => return failed,
            (None, None) => return html!(<p>{t::READING_CHANGES}</p>),
            (Some(changes), None) => changes,
        };
        if changes.is_empty() {
            return html!(<p>{t::NO_CHANGES}</p>);
        }
        let undo_failed = self.undo_failed.as_ref().map(|error| match error {
            Some(error) => error.to_html(),
            None => html!(<p>{t::UNDO_GONE}</p>),
        });
        html! {
            <>
                <p>{t::CHANGES_HINT}</p>
                {undo_failed}
                { for changes.iter().map(|saved| change(ctx, saved)) }
            </>
        }
    }
}

/// One saved change as a card, with taking it back where it can be.
fn change(ctx: &Context<ChangesTab>, change: &ChangeState) -> Html {
    let head = t::change_head(&rollout::ago(change.age.into()), &change.by);
    let done = change
        .devices
        .iter()
        .filter(|device| device.state == RolloutState::RolledOut)
        .count();
    let body = match change.devices.is_empty() {
        true => html!(<p>{t::NETBOX_ONLY}</p>),
        false => html! {
            <>
                <p>{t::change_progress(done, change.devices.len())}</p>
                <Facts>
                    { for change.devices.iter().map(device) }
                </Facts>
            </>
        },
    };
    let undo = change.undoable.then(|| {
        let id = change.id;
        html! {
            <CardFooter>
                <Button variant={ButtonVariant::Secondary} label={t::UNDO_CHANGE}
                    onclick={ctx.link().callback(move |_| ChangesMsg::Undo(id))}/>
            </CardFooter>
        }
    });
    html! {
        <Card size={CardSize::Compact} key={change.id}>
            <CardHeader><CardTitle>{head}</CardTitle></CardHeader>
            <CardBody>{body}</CardBody>
            {undo}
        </Card>
    }
}

/// A device of a change with its state, and why it waits for an admin.
fn device(device: &ChangeDevice) -> Html {
    let state = change_rollout::resident_state(device);
    let color = match &state {
        rollout::RolloutState::RolledOut => Color::Green,
        rollout::RolloutState::Pending => Color::Blue,
        rollout::RolloutState::Waiting
        | rollout::RolloutState::WaitingForAdmin
        | rollout::RolloutState::Deferred => Color::Orange,
        rollout::RolloutState::Failed => Color::Red,
        rollout::RolloutState::Manual => Color::Grey,
    };
    let reasons = device
        .reasons
        .iter()
        .map(change_rollout::resident_hold_reason)
        .collect::<Vec<_>>()
        .join("; ");
    html! {
        <>
            <DescriptionGroup term={device.device.name.clone()}>
                <Label label={t::rollout_state(state)} {color} compact=true/>
                { (!reasons.is_empty()).then(|| html!(<p>{reasons}</p>)) }
            </DescriptionGroup>
        </>
    }
}
