//! Scope: The loopback's part of the interface view; nothing else.
//!
//! The loopback: a list of its facts, with the findings about the device as a whole.
use super::{
    rows::{Action, Row},
    table::{action_buttons, changed_label, state},
};
use crate::components::widgets::facts::Facts;
use crate::{
    components::findings::external_link, components::findings::finding_list,
    graphql::authenticated::findings::Finding, i18n::interfaces as t,
};
use patternfly_yew::prelude::{DescriptionGroup, EmptyState, Size};
use yew::{Callback, Html, html};

/// `lo` if NetBox has it, the findings about the device and what the helpers can do: the
/// loopback's actions, which are there without `lo` too.
pub fn view(
    netbox: &str,
    row: Option<&Row>,
    device_findings: &[Finding],
    actions: &[Action],
    changed: bool,
    on_action: &Callback<Action>,
) -> Html {
    let findings = row
        .map(|row| &row.findings[..])
        .unwrap_or_default()
        .iter()
        .chain(device_findings)
        .cloned()
        .collect::<Vec<_>>();
    let list = if findings.is_empty() {
        html!()
    } else {
        finding_list(netbox, &findings)
    };
    let Some(row) = row else {
        return html! {<>
            <EmptyState title={t::NO_LOOPBACK} size={Size::Small}>{t::NO_LOOPBACK_TEXT}</EmptyState>
            {list}
            {action_buttons(actions, on_action)}
        </>};
    };
    let family = |v6: bool| {
        let addresses = row
            .addresses
            .iter()
            .filter(|a| a.is_v6() == v6)
            .map(|a| a.address.as_str())
            .collect::<Vec<_>>();
        if addresses.is_empty() {
            t::NONE.to_string()
        } else {
            addresses.join(", ")
        }
    };
    html! {<>
        <Facts>
            <DescriptionGroup term={t::PORT}>
                {external_link(
                    format!("{netbox}dcim/interfaces/{}/", row.interface.id),
                    html!({ &row.interface.name }),
                )}
            </DescriptionGroup>
            <DescriptionGroup term={t::IPV4}>{family(false)}</DescriptionGroup>
            <DescriptionGroup term={t::IPV6}>{family(true)}</DescriptionGroup>
            <DescriptionGroup term={t::STATE}>
                if changed {
                    {changed_label()}
                } else {
                    {state(findings.iter().map(|f| &f.severity))}
                }
            </DescriptionGroup>
        </Facts>
        {list}
        {action_buttons(actions, on_action)}
    </>}
}
