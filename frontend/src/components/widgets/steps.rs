//! Scope: The steps of a flow and where it stands, in a row; not what a step does (a helper's
//! dialog `helper_flow`, the updates `pages::rollout`).
//!
//! patternfly-yew's `ProgressStepperStep`s in PatternFly's horizontal stepper, written as its
//! `<ol>`: `ProgressStepper` stacks the steps below `md` (`pf-m-vertical`), which takes a third of
//! a phone's height for three or four words.
use patternfly_yew::prelude::{ProgressStepperStep, ProgressStepperStepStatus};
use yew::{Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct StepsProps {
    pub labels: &'static [&'static str],
    /// the step it is at (an index of `labels`)
    pub current: usize,
    /// the current step failed
    #[prop_or_default]
    pub failed: bool,
    /// the current step is done too (the last one, when the flow is through)
    #[prop_or_default]
    pub done: bool,
}

/// The steps, those before the current one done.
#[function_component]
pub fn Steps(props: &StepsProps) -> yew::Html {
    let steps = props.labels.iter().enumerate().map(|(index, label)| {
        let current = index == props.current;
        let status = match () {
            _ if current && props.failed => ProgressStepperStepStatus::Danger,
            _ if index < props.current || (current && props.done) => {
                ProgressStepperStepStatus::Success
            }
            _ if current => ProgressStepperStepStatus::Info,
            _ => ProgressStepperStepStatus::Pending,
        };
        html! {
            <ProgressStepperStep {status} is_current={current}><span>{*label}</span></ProgressStepperStep>
        }
    });
    html! {
        <ol class="pf-v6-c-progress-stepper pf-m-horizontal steps">{ for steps }</ol>
    }
}
