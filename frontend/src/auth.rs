//! Scope: The login: leaving for the provider and whether the server takes the token; not the
//! screens for it (`components::frame`).
//!
//! The login: leaving for the provider ([`start_login`]), and whether the server takes the token
//! (E20): the requests (`graphql::post`) and the WebSocket (`graphql::live`) [`report`] it, the
//! note `components::frame::login_expired` [`watch`]es it.
use reqwest::Url;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsValue;
use yew::{Callback, Component, html::Scope};
use yew_nested_router::History;
use yew_oauth2::{
    agent::{LoginOptions, OAuth2Operations},
    components::context::Agent,
    openid::Client,
};

/// Leaves for the provider's login, which comes back to the current page; the error if it
/// can't start. Also for a session whose token the server refuses: without a refresh token
/// (Pocket-ID without `offline_access`) `yew-oauth2` keeps an expired one as authenticated.
///
/// The provider comes back to the page without its query: `yew-oauth2` drops the whole query
/// after the login, with its `code` and `state` the page's own (a list's filters, a draft,
/// docs/concepts/ui.md). The page with its query waits in the session meanwhile and comes back
/// by [`login_options`].
pub(crate) fn start_login<C: Component>(scope: &Scope<C>) -> Option<String> {
    let mut options = login_options();
    if let Some(page) = page_without_query() {
        options = options.with_redirect_url(page);
    }
    scope
        .context::<Agent<Client>>(Callback::noop())
        .and_then(|(agent, _)| agent.start_login_opts(options).err())
        .map(|error| error.to_string())
}

/// What every login takes (`app::MainOAuth2`): after it, the page it left, query and all,
/// in place of the one the provider came back to.
pub(crate) fn login_options() -> LoginOptions {
    LoginOptions::default().with_redirect_callback(Callback::from(|page: String| {
        if let Err(error) = History::replace_state(JsValue::NULL, &page) {
            log::warn!("back to {page} after the login: {error:?}");
        }
    }))
}

/// The current page without its query (and fragment); none without a window or with a query
/// it doesn't have.
fn page_without_query() -> Option<Url> {
    let href = gloo::utils::window().location().href().ok()?;
    let mut url = Url::parse(&href).ok()?;
    url.query()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

/// Ends the session („Abmelden“ in the masthead); the error if it can't.
pub(crate) fn logout(agent: Option<&Agent<Client>>) -> Option<String> {
    agent
        .and_then(|agent| agent.logout().err())
        .map(|error| error.to_string())
}

/// The close code async-graphql ends a WebSocket with whose `connection_init` it refused
/// (`graphql-transport-ws`), the error as the reason.
const WS_INIT_REFUSED: u16 = 1002;

thread_local! {
    static REFUSED: Cell<bool> = const { Cell::new(false) };
    static WATCHERS: RefCell<Vec<(u64, Callback<bool>)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Whether a WebSocket closed with `code` and `reason` before its `connection_ack` was the
/// server refusing the token: `token refused …` or `token without exp` (`authenticate`), not
/// the server without a login provider (`no OIDC`).
pub fn ws_refuses_token(code: u16, reason: &str) -> bool {
    code == WS_INIT_REFUSED && reason.starts_with("token ")
}

/// Whether the server refused the token (`true`) or took it (`false`); the note follows.
pub fn report(refused: bool) {
    if REFUSED.replace(refused) == refused {
        return;
    }
    let watchers = WATCHERS.with_borrow(|watchers| {
        watchers
            .iter()
            .map(|(_, watcher)| watcher.clone())
            .collect::<Vec<_>>()
    });
    for watcher in watchers {
        watcher.emit(refused);
    }
}

/// Whether the server refuses the token now.
pub fn refused() -> bool {
    REFUSED.get()
}

/// `watcher` gets each change of [`refused`] until [`unwatch`] with the id given back.
pub fn watch(watcher: Callback<bool>) -> u64 {
    let id = NEXT.replace(NEXT.get() + 1);
    WATCHERS.with_borrow_mut(|watchers| watchers.push((id, watcher)));
    id
}

pub fn unwatch(id: u64) {
    WATCHERS.with_borrow_mut(|watchers| watchers.retain(|(watcher, _)| *watcher != id));
}

#[cfg(test)]
mod test {
    use super::ws_refuses_token;

    #[test]
    fn a_socket_refused_for_its_token_is_an_expired_login() {
        assert!(ws_refuses_token(1002, "token refused"));
        assert!(ws_refuses_token(1002, "token refused: InvalidSignature"));
        assert!(!ws_refuses_token(1002, "no OIDC"));
        assert!(!ws_refuses_token(1006, ""));
    }
}
