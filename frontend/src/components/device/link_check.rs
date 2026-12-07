//! Scope: The modal of „Strecke prüfen“; not the row it is opened from (`interfaces`).
//!
//! One link of the device checked live (E10, `AccessibleDevice.linkCheck`): its ends in order
//! from the device, each with its link and rate or, at a radio, the signal it hears the other
//! end at, and the pings from the device to the others of the link, normal ones and ones of
//! the link's MTU that must not be fragmented. Asked on opening and on „Erneut prüfen“; nothing
//! is written.
use crate::{
    error::FrontendError,
    graphql::{
        authenticated::link_check::{LinkCheck, LinkCheckQuery, LinkCheckVariables},
        request,
    },
    i18n::link_check as t,
    target::SelectedTarget,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Bullseye, Button, ButtonVariant, Modal, ModalVariant, Spinner, SpinnerSize, Title,
};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Clone, PartialEq, Properties)]
pub struct LinkCheckModalProps {
    /// the device of the page
    pub id: u32,
    pub target: SelectedTarget,
    /// the row's interface and its name
    pub interface: u32,
    pub name: String,
    pub onclose: Callback<()>,
}

pub struct LinkCheckModal {
    check: Option<Result<LinkCheck, FrontendError>>,
}

pub enum LinkCheckMsg {
    Check,
    Checked(Result<LinkCheck, FrontendError>),
}

impl Component for LinkCheckModal {
    type Message = LinkCheckMsg;
    type Properties = LinkCheckModalProps;

    fn create(ctx: &Context<Self>) -> Self {
        ctx.link().send_message(LinkCheckMsg::Check);
        Self { check: None }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            LinkCheckMsg::Check => {
                self.check = None;
                let props = ctx.props();
                let variables = LinkCheckVariables {
                    id: props.id as i32,
                    target: props.target.input(),
                    interface: props.interface as i32,
                };
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let check = request(scope.clone(), LinkCheckQuery::build(variables))
                        .await
                        .and_then(|data| {
                            data.topology
                                .device_by_id
                                .and_then(|device| device.access)
                                .map(|access| access.link_check)
                                .ok_or(FrontendError::MissingData)
                        });
                    scope.send_message(LinkCheckMsg::Checked(check));
                });
            }
            LinkCheckMsg::Checked(check) => self.check = Some(check),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let body = match &self.check {
            None => html! {<>
                <p>{t::CHECKING}</p>
                <Spinner size={SpinnerSize::Md}/>
            </>},
            Some(Err(error)) => error.to_html(),
            Some(Ok(check)) => checked(check),
        };
        let footer = html! {<>
            <Button
                variant={ButtonVariant::Secondary}
                label={t::AGAIN}
                disabled={self.check.is_none()}
                onclick={ctx.link().callback(|_| LinkCheckMsg::Check)}
            />
            <Button variant={ButtonVariant::Link} label={t::CLOSE}
                onclick={props.onclose.reform(|_| ())}/>
        </>};
        html! {
            <div class="pf-v6-c-backdrop link-check">
                <Bullseye>
                    <Modal
                        title={t::title(&props.name)}
                        variant={ModalVariant::Large}
                        onclose={props.onclose.clone()}
                        {footer}
                    >
                        {body}
                    </Modal>
                </Bullseye>
            </div>
        }
    }
}

/// The ends and the pings.
fn checked(check: &LinkCheck) -> Html {
    let ends = check.ends.iter().map(|end| {
        let link = match end.up {
            _ if end.unread => t::UNREAD,
            Some(true) => t::UP,
            Some(false) => t::DOWN,
            None => t::NONE,
        };
        let rate = end
            .rate_bits_per_second
            .map_or_else(|| t::NONE.to_string(), |rate| t::rate(rate.0));
        let signal = end
            .signal
            .map_or_else(|| t::NONE.to_string(), |dbm| t::signal(dbm, end.signal_to_noise));
        html! {
            <tr class="pf-v6-c-table__tr">
                <td class="pf-v6-c-table__td">{format!("{} {}", end.port.device.name, end.port.name)}</td>
                <td class="pf-v6-c-table__td">{link}</td>
                <td class="pf-v6-c-table__td">{rate}</td>
                <td class="pf-v6-c-table__td">{signal}</td>
            </tr>
        }
    });
    let pings = check.pings.iter().map(|ping| {
        let round_trip = ping.rtt_ms.map_or_else(
            || t::NONE.to_string(),
            |rtt| t::round_trip(rtt, ping.max_rtt_ms),
        );
        html! {
            <tr class="pf-v6-c-table__tr">
                <td class="pf-v6-c-table__td">{format!("{} ({})", ping.to.name, ping.address)}</td>
                <td class="pf-v6-c-table__td">{t::loss(ping.sent as u32, ping.received as u32)}</td>
                <td class="pf-v6-c-table__td">{round_trip}</td>
                <td class="pf-v6-c-table__td">{t::full_size(
                    ping.size as u32,
                    ping.full_size_sent as u32,
                    ping.full_size_received as u32,
                    ping.too_large,
                )}</td>
            </tr>
        }
    });
    html! {<>
        <Title level={patternfly_yew::prelude::Level::H3}>{t::ENDS}</Title>
        <div class="link-check-table">
            <table class="pf-v6-c-table pf-m-compact">
                <thead class="pf-v6-c-table__thead"><tr class="pf-v6-c-table__tr">
                    <th class="pf-v6-c-table__th">{t::PORT}</th>
                    <th class="pf-v6-c-table__th">{t::LINK}</th>
                    <th class="pf-v6-c-table__th">{t::RATE}</th>
                    <th class="pf-v6-c-table__th">{t::SIGNAL}</th>
                </tr></thead>
                <tbody class="pf-v6-c-table__tbody">{ for ends }</tbody>
            </table>
        </div>
        <Title level={patternfly_yew::prelude::Level::H3}>{t::PINGS}</Title>
        if check.pings.is_empty() {
            <p>{t::NO_PINGS}</p>
        } else {
            <div class="link-check-table">
                <table class="pf-v6-c-table pf-m-compact">
                    <thead class="pf-v6-c-table__thead"><tr class="pf-v6-c-table__tr">
                        <th class="pf-v6-c-table__th">{t::TO}</th>
                        <th class="pf-v6-c-table__th">{t::LOSS}</th>
                        <th class="pf-v6-c-table__th">{t::ROUND_TRIP}</th>
                        <th class="pf-v6-c-table__th">{t::FULL_SIZE}</th>
                    </tr></thead>
                    <tbody class="pf-v6-c-table__tbody">{ for pings }</tbody>
                </table>
            </div>
        }
    </>}
}
