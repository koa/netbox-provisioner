//! Scope: The masthead: the brand, the areas of the UI and the user's menu; not a page's head
//! (`switch`).
//!
//! PatternFly 6's masthead with a horizontal nav, written as its markup: patternfly-yew's `Page`
//! puts no nav of this kind in its masthead and its `Nav` has no horizontal variant. Below
//! 48 rem PatternFly stacks the brand above the nav, whose list scrolls sideways, so a phone
//! needs no sidebar. The object types (docs/concepts/ui.md): the network with its views, the
//! sites, the devices and the residents' support view; beside them the jump search
//! (`frame::jump`).
use crate::{
    auth,
    components::{
        frame::jump::JumpSearch,
        widgets::popup::{MenuActionItem, MenuGroup, PopupMenu},
        www_ca::WwwCaItem,
    },
    i18n::menu as t,
    routes::{AppRoute, NetworkView, TenantRoute},
};
use patternfly_yew::prelude::{Icon, MenuToggleVariant, NavRouterItem};
use yew::{Callback, Html, function_component, html, use_context, use_state};
use yew_nested_router::components::Link;
use yew_oauth2::{components::context::Agent, context::OAuth2Context, openid::Client};

#[function_component]
pub fn AppMasthead() -> Html {
    // each object type with its objects (docs/concepts/ui.md): a device is no site's any more
    let network = Callback::from(|route: AppRoute| {
        matches!(
            route,
            AppRoute::Network { .. }
                | AppRoute::NetworkMap
                | AppRoute::GeoMap
                | AppRoute::Condition
                | AppRoute::Rollout
                | AppRoute::Vpn
        )
    });
    let sites = Callback::from(|route: AppRoute| {
        matches!(
            route,
            AppRoute::Site(_) | AppRoute::Location { .. } | AppRoute::Bench
        )
    });
    let devices = Callback::from(|route: AppRoute| matches!(route, AppRoute::Device(_)));
    let connections = Callback::from(|route: AppRoute| matches!(route, AppRoute::Connection(_)));
    let vlans = Callback::from(|route: AppRoute| {
        matches!(route, AppRoute::Vlan(_) | AppRoute::VlanGroup { .. })
    });
    let wlans = Callback::from(|route: AppRoute| {
        matches!(route, AppRoute::Wlan(_) | AppRoute::WlanGroup { .. })
    });
    let residents = Callback::from(|route: AppRoute| {
        matches!(
            route,
            AppRoute::Tenant(_) | AppRoute::Residents | AppRoute::Resident { .. }
        )
    });
    html! {
        <header class="pf-v6-c-masthead">
            <div class="pf-v6-c-masthead__main">
                <div class="pf-v6-c-masthead__brand">
                    <Link<AppRoute> to={AppRoute::network(NetworkView::Problems)} class="pf-v6-c-masthead__logo app-brand">
                        {t::BRAND}
                    </Link<AppRoute>>
                </div>
            </div>
            <div class="pf-v6-c-masthead__content">
                <div class="pf-v6-c-toolbar pf-m-static">
                    <div class="pf-v6-c-toolbar__content">
                        <div class="pf-v6-c-toolbar__content-section">
                            <div class="pf-v6-c-toolbar__item pf-m-overflow-container">
                                <nav class="pf-v6-c-nav pf-m-horizontal" aria-label={t::AREAS}>
                                    <ul class="pf-v6-c-nav__list" role="list">
                                        <NavRouterItem<AppRoute> to={AppRoute::network(NetworkView::Problems)} predicate={network}>
                                            {t::NETWORK}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::sites()} predicate={sites}>
                                            {t::SITES}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::devices()} predicate={devices}>
                                            {t::DEVICES}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::connections()} predicate={connections}>
                                            {t::CONNECTIONS}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::vlans()} predicate={vlans}>
                                            {t::VLANS}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::wlans()} predicate={wlans}>
                                            {t::WLANS}
                                        </NavRouterItem<AppRoute>>
                                        <NavRouterItem<AppRoute> to={AppRoute::Tenant(TenantRoute::List)} predicate={residents}>
                                            {t::RESIDENTS}
                                        </NavRouterItem<AppRoute>>
                                    </ul>
                                </nav>
                            </div>
                            <div class="pf-v6-c-toolbar__item">
                                <JumpSearch/>
                            </div>
                            <div class="pf-v6-c-toolbar__group pf-m-align-end">
                                <div class="pf-v6-c-toolbar__item"><UserMenu/></div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </header>
    }
}

/// The user's name (from the ID token) with the root CA's download and the logout.
#[function_component]
fn UserMenu() -> Html {
    let auth = use_context::<OAuth2Context>();
    let agent = use_context::<Agent<Client>>();
    let error = use_state(|| None::<String>);
    let name = auth
        .as_ref()
        .and_then(OAuth2Context::claims)
        .and_then(|claims| {
            claims
                .name()
                .and_then(|name| name.get(None))
                .map(|name| name.to_string())
                .or_else(|| claims.preferred_username().map(|user| user.to_string()))
        });
    let logout = {
        let error = error.clone();
        Callback::from(move |()| error.set(auth::logout(agent.as_ref())))
    };
    let text = name.clone().unwrap_or_else(|| t::USER_MENU.to_string());
    html! {
        <PopupMenu
            variant={MenuToggleVariant::Plain}
            icon={html!(Icon::User)}
            text={html!(<span class="app-user-name">{text}</span>)}
            aria_label={t::USER_MENU}
            align_end=true
        >
            <MenuGroup title={name}>
                <WwwCaItem/>
                <MenuActionItem onclick={logout}>{t::LOGOUT}</MenuActionItem>
            </MenuGroup>
            if let Some(error) = &*error {
                <p class="pf-v6-u-text-color-status-danger">{error.clone()}</p>
            }
        </PopupMenu>
    }
}
