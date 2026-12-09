//! Scope: Terms with their values (PatternFly's description list) as the pages show them; not
//! what they say.
use patternfly_yew::prelude::{
    Breakpoint, DescriptionList, DescriptionListMode, WithBreakpointExt, WithBreakpoints,
};
use yew::{Html, Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct FactsProps {
    /// `DescriptionGroup`s
    pub children: Html,
    /// on a phone a term above its value, for long values (RouterOS with its buttons)
    #[prop_or_default]
    pub stacked_on_phone: bool,
}

/// Terms beside their values, each term as wide as it is up to 20 characters (PatternFly's fluid
/// description list), with `stacked_on_phone` above them below `sm`; its rows closer than
/// PatternFly's compact ones (`.facts` in `local.css`).
#[function_component(Facts)]
pub fn facts(props: &FactsProps) -> Html {
    let on = match props.stacked_on_phone {
        true => Breakpoint::Small,
        false => Breakpoint::None,
    };
    let mode = WithBreakpoints::from([DescriptionListMode::Fluid.on(on)]);
    html! {
        <div class="facts">
            <DescriptionList {mode} compact=true>{props.children.clone()}</DescriptionList>
        </div>
    }
}
