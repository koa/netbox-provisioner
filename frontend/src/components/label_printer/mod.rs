//! Scope: Printing labels for devices on a Brady label printer over Bluetooth (C26,
//! `docs/concepts/etikettendruck.md`); not the devices' pages that offer it.
//!
//! The printer connection is the `BradyProvider` around the app (`app.rs`), which owns the SDK
//! so the connection survives a page change. `layout` is plain arithmetic on what the printer
//! reports about its tape, tested natively; `render` draws the label into a canvas, `dialog`
//! asks for the text and previews it, `status_bar` connects and shows the printer.

mod dialog;
pub mod layout;
mod render;
mod status_bar;
#[cfg(test)]
mod test;
pub mod texts;

use crate::i18n::label_printer as t;
use brady_web_sdk::{Brady, PrinterStatus, use_brady};
pub use dialog::{LabelText, PrintLabelDialog};
use layout::{LayoutError, TapeStatus};
pub use status_bar::PrinterStatusBar;
use std::future::Future;
use wasm_bindgen::{JsCast, JsValue};
use yew::{
    Callback, Component, UseStateHandle, hook, html::Scope, platform::spawn_local, use_effect_with,
    use_state,
};

/// Why the printer or the browser couldn't do what was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum PrinterError {
    Sdk(brady_web_sdk::Error),
    Browser(String),
    Layout(LayoutError),
}

impl PrinterError {
    /// One line for the user.
    pub fn text(&self) -> String {
        match self {
            PrinterError::Sdk(error) => t::printer_error(&error.to_string()),
            PrinterError::Browser(what) => t::browser_error(what),
            PrinterError::Layout(LayoutError::Disconnected) => t::NO_PRINTER.into(),
            PrinterError::Layout(LayoutError::NoSupply) => t::NO_SUPPLY.into(),
            PrinterError::Layout(LayoutError::UnsupportedTape) => t::DIE_CUT.into(),
        }
    }
}

impl From<brady_web_sdk::Error> for PrinterError {
    fn from(error: brady_web_sdk::Error) -> Self {
        PrinterError::Sdk(error)
    }
}

impl From<LayoutError> for PrinterError {
    fn from(error: LayoutError) -> Self {
        PrinterError::Layout(error)
    }
}

impl From<JsValue> for PrinterError {
    fn from(value: JsValue) -> Self {
        PrinterError::Browser(
            value
                .as_string()
                .or_else(|| {
                    value
                        .dyn_ref::<js_sys::Error>()
                        .map(|error| error.message().into())
                })
                .unwrap_or_else(|| format!("{value:?}")),
        )
    }
}

impl From<&PrinterStatus> for TapeStatus {
    fn from(status: &PrinterStatus) -> Self {
        TapeStatus {
            connected: status.connected,
            supply_width: status.supply_width,
            media_is_die_cut: status.media_is_die_cut,
            printer_model: status.printer_model.clone(),
            print_zone_width: status.print_zone.map(|zone| zone.width),
            dots_per_inch: status.dots_per_inch,
        }
    }
}

/// Whether the browser can talk to the printer (Web Bluetooth); false until checked, and
/// without a `BradyProvider`.
#[hook]
pub fn use_printer_supported() -> bool {
    let brady = use_brady();
    let supported = use_state(|| false);
    {
        let supported = supported.clone();
        use_effect_with(brady.map(|brady| brady.sdk), move |sdk| {
            if let Some(sdk) = sdk {
                let sdk = sdk.clone();
                spawn_local(async move { supported.set(sdk.is_supported_browser().await) });
            }
        });
    }
    *supported
}

/// `use_printer_supported` for a struct component: sends `msg` with the answer once known.
pub fn check_supported<C: Component>(scope: &Scope<C>, msg: fn(bool) -> C::Message) {
    if let Some((Brady { sdk, .. }, _)) = scope.context::<Brady>(Callback::noop()) {
        let scope = scope.clone();
        spawn_local(async move { scope.send_message(msg(sdk.is_supported_browser().await)) });
    }
}

/// Runs a printer task, keeping `busy` set and `error` the task's last error.
fn run(
    error: &UseStateHandle<Option<PrinterError>>,
    busy: &UseStateHandle<bool>,
    task: impl Future<Output = Result<(), PrinterError>> + 'static,
) {
    let (error, busy) = (error.clone(), busy.clone());
    busy.set(true);
    spawn_local(async move {
        error.set(task.await.err());
        busy.set(false);
    });
}
