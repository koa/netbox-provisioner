//! Scope: The printer's connection and status, fixed at the bottom of every page; nothing else.
use super::{PrinterError, run, use_printer_supported};
use crate::i18n::label_printer as t;
use brady_web_sdk::use_brady;
use patternfly_yew::prelude::{Alert, AlertType, Button, ButtonVariant, Icon};
use yew::{Callback, Html, function_component, html, use_state};

/// The connect button and, once connected, the printer, its tape and battery; not there where
/// the browser can't talk to a printer (no Web Bluetooth).
#[function_component]
pub fn PrinterStatusBar() -> Html {
    let brady = use_brady();
    let supported = use_printer_supported();
    let error = use_state(|| None::<PrinterError>);
    let busy = use_state(|| false);
    let Some(brady) = brady.filter(|_| supported) else {
        return Html::default();
    };
    let status = &brady.status;
    let toggle = {
        let (sdk, connected) = (brady.sdk.clone(), status.connected);
        let (error, busy) = (error.clone(), busy.clone());
        Callback::from(move |_| {
            let sdk = sdk.clone();
            run(&error, &busy, async move {
                if connected {
                    sdk.disconnect().await?;
                } else {
                    sdk.connect().await?;
                }
                Ok(())
            });
        })
    };
    let (label, icon, description) = if status.connected {
        let parts: Vec<String> = [
            status.printer_name.clone(),
            status.supply_name.clone(),
            status.battery_level_percentage.map(t::battery),
        ]
        .into_iter()
        .flatten()
        .collect();
        (t::DISCONNECT, Icon::PowerOff, t::status(&parts))
    } else {
        (t::CONNECT, Icon::Tag, t::NOT_CONNECTED.to_string())
    };
    let alert = error.as_ref().map(|problem| {
        let dismiss = {
            let error = error.clone();
            Callback::from(move |_| error.set(None))
        };
        html! {
            <div class="printer-error">
                <Alert inline=true r#type={AlertType::Danger} title={problem.text()}/>
                <Button variant={ButtonVariant::Plain} icon={Icon::Times}
                    aria_label={t::DISMISS} onclick={dismiss}/>
            </div>
        }
    });
    html! {
        <>
            <div class="printer-status-bar-spacer"/>
            <div class="printer-status-bar">
                {alert}
                <div class="printer-status-bar__row">
                    <Button variant={ButtonVariant::Plain} {icon} aria_label={label}
                        onclick={toggle} disabled={*busy}/>
                    <span class="printer-status-bar__text" title={description.clone()}>{description}</span>
                </div>
            </div>
        </>
    }
}
