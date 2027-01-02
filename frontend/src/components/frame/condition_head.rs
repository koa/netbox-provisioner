//! Scope: The head of the page „Zustand“: its title, how many findings, „Neu lesen“; not the
//! findings and routers (`pages::condition`).
//!
//! It reads the network's condition on its own, as the page does (the routers' readings are
//! shared facts in the backend, so the second read finds them read), and „Neu lesen“ tells the
//! page to read again too (`page_change`).
use crate::{
    components::frame::page_head::{HeadCard, HeadLabel},
    error::FrontendError,
    graphql::{authenticated::condition::Condition, request},
    i18n::condition as t,
    page_change::{self, Change},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Button, ButtonVariant, Color};
use yew::{Component, Context, Html, html, platform::spawn_local};

pub struct ConditionHead {
    /// how many findings, `None` while read or when the read failed
    findings: Option<usize>,
    error: Option<FrontendError>,
    reading: bool,
}

pub enum ConditionHeadMsg {
    Read,
    Findings(Result<usize, FrontendError>),
}

impl Component for ConditionHead {
    type Message = ConditionHeadMsg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(ConditionHeadMsg::Read);
        Self {
            findings: None,
            error: None,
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
                        .map(|data| data.topology.network_condition.findings.len());
                    scope.send_message(ConditionHeadMsg::Findings(findings));
                });
            }
            ConditionHeadMsg::Findings(findings) => {
                self.reading = false;
                (self.findings, self.error) = match findings {
                    Ok(findings) => (Some(findings), None),
                    Err(error) => (None, Some(error)),
                };
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let label = self.findings.map(|count| match count {
            0 => HeadLabel::new(t::NOTHING_LABEL, Color::Green),
            count => HeadLabel::new(t::findings(count), Color::Orange),
        });
        let read = ctx.link().callback(|_| {
            page_change::tell(Change::ReloadCondition);
            ConditionHeadMsg::Read
        });
        let actions = html! {
            <Button variant={ButtonVariant::Primary} disabled={self.reading} onclick={read}>
                {t::RELOAD}
            </Button>
        };
        html! {
            <HeadCard title={t::NETWORK_TITLE} {label} {actions}
                facts={html!(<span>{t::NETWORK_FACTS}</span>)}>
                if let Some(error) = &self.error {
                    {error.to_html()}
                }
            </HeadCard>
        }
    }
}
