//! Scope: The head of the page „VPNs“: its title, what it reads, „Neu lesen“; not the routers'
//! VPNs (`pages::vpn`), which it tells to read again (`page_change`).
use crate::{
    components::frame::page_head::HeadCard,
    i18n::vpn as t,
    page_change::{self, Change},
};
use patternfly_yew::prelude::{Button, ButtonVariant};
use yew::{Callback, Html, function_component, html};

#[function_component]
pub fn VpnHead() -> Html {
    let read = Callback::from(|_| page_change::tell(Change::ReloadVpn));
    let actions = html! {
        <Button variant={ButtonVariant::Primary} onclick={read}>{t::RELOAD}</Button>
    };
    html!(<HeadCard title={t::TITLE} {actions} facts={html!(<span>{t::INTRO}</span>)}/>)
}
