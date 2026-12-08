//! Scope: The download of the root CA of WebFig over HTTPS, an entry of the user's menu in the
//! masthead; nothing else.
//!
//! A link to `/www-ca.crt` (the backend's, public), shown only with `www_ca` in the config.
use crate::{
    components::widgets::popup::MenuHrefItem,
    graphql::{authenticated::www_ca::WwwCa as WwwCaQuery, request},
    i18n::menu as t,
};
use cynic::QueryBuilder;
use yew::{Component, Context, Html, html, platform::spawn_local};

pub struct WwwCaItem {
    offered: bool,
}

pub enum WwwCaMsg {
    Offered(bool),
}

impl Component for WwwCaItem {
    type Message = WwwCaMsg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        spawn_local(async move {
            // without the answer the entry stays away, as without `www_ca`
            let offered = request(scope.clone(), WwwCaQuery::build(()))
                .await
                .is_ok_and(|data| data.www_ca);
            scope.send_message(WwwCaMsg::Offered(offered));
        });
        Self { offered: false }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            WwwCaMsg::Offered(offered) => self.offered = offered,
        }
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        if !self.offered {
            return html!();
        }
        html! {
            <MenuHrefItem href="/www-ca.crt" download="webfig-ca.crt" description={t::WWW_CA_HINT}>
                {t::WWW_CA}
            </MenuHrefItem>
        }
    }
}
