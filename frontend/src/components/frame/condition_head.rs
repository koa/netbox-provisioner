//! Scope: The head of the page „Zustand“: its title, how many findings, „Neu lesen“; not the
//! findings and routers (`pages::condition`).
//!
//! It reads the network's condition on its own, as the page does (the routers' readings are
//! shared facts in the backend, so the second read finds them read), and „Neu lesen“ tells the
//! page to read again too (`target::shared`).
use crate::{
    components::frame::page_head::HeadCard,
    graphql::{authenticated::condition::Condition, request},
    target::shared::{self, Change},
};
use ::i18n::condition as t;
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Button, ButtonVariant, Color};
use yew::{Component, Context, Html, html, platform::spawn_local};

pub struct ConditionHead {
    /// how many findings, `None` while read
    findings: Option<usize>,
    reading: bool,
}

pub enum ConditionHeadMsg {
    Read,
    Findings(Option<usize>),
}

impl Component for ConditionHead {
    type Message = ConditionHeadMsg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(ConditionHeadMsg::Read);
        Self {
            findings: None,
            reading: false,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ConditionHeadMsg::Read => {
                self.reading = true;
                self.findings = None;
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let findings = request(scope.clone(), Condition::build(()))
                        .await
                        .ok()
                        .map(|data| data.topology.network_condition.findings.len());
                    scope.send_message(ConditionHeadMsg::Findings(findings));
                });
            }
            ConditionHeadMsg::Findings(findings) => {
                self.reading = false;
                self.findings = findings;
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let label = self.findings.map(|count| match count {
            0 => (t::NOTHING_LABEL.into(), Color::Green),
            count => (t::findings(count).into(), Color::Orange),
        });
        let read = ctx.link().callback(|_| {
            shared::tell(Change::ReloadCondition);
            ConditionHeadMsg::Read
        });
        let actions = html! {
            <Button variant={ButtonVariant::Primary} disabled={self.reading} onclick={read}>
                {t::RELOAD}
            </Button>
        };
        html! {
            <HeadCard title={t::TITLE} {label} {actions} facts={html!(<span>{t::INTRO}</span>)}/>
        }
    }
}
