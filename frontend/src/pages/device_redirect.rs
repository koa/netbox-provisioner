//! Scope: `/device/<id>`, a device by its NetBox id alone (a label's QR code): finding its
//! site and going on to its page; nothing of the page itself.
//!
//! The label holds the id only, so its code stays valid when the device is renamed or moves to
//! another site. The login before comes back to this address (`auth::start_login`), then this
//! page asks the device's site and replaces itself by the device's page, so going back doesn't
//! land here again.
use crate::{
    error::FrontendError,
    graphql::{
        authenticated::device_site::{DeviceSite, DeviceSiteVariables},
        request,
    },
    i18n,
    routes::AppRoute,
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Alert, AlertType, Bullseye, Spinner};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};
use yew_nested_router::prelude::RouterContext;

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DeviceRedirectProps {
    /// the device's NetBox id
    pub id: u32,
}

/// Goes on to the page of the device `id` at its site; says so where there is none.
pub struct DeviceRedirect {
    /// none while asking; `Ok(())` when the device or its site is missing
    failed: Option<Result<(), FrontendError>>,
}

pub enum DeviceRedirectMsg {
    Site(Result<Option<u32>, FrontendError>),
}

impl Component for DeviceRedirect {
    type Message = DeviceRedirectMsg;
    type Properties = DeviceRedirectProps;

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        let id = ctx.props().id;
        spawn_local(async move {
            let site = request(
                scope.clone(),
                DeviceSite::build(DeviceSiteVariables { id: id as i32 }),
            )
            .await
            .map(|data| {
                data.topology
                    .device_by_id
                    .and_then(|device| device.site)
                    .map(|site| site.id as u32)
            });
            scope.send_message(DeviceRedirectMsg::Site(site));
        });
        Self { failed: None }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            DeviceRedirectMsg::Site(Ok(Some(site))) => {
                if let Some((router, _)) = ctx
                    .link()
                    .context::<RouterContext<AppRoute>>(Callback::noop())
                {
                    router.replace(AppRoute::device(site, ctx.props().id));
                }
                false
            }
            DeviceRedirectMsg::Site(Ok(None)) => {
                self.failed = Some(Ok(()));
                true
            }
            DeviceRedirectMsg::Site(Err(error)) => {
                self.failed = Some(Err(error));
                true
            }
        }
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        match &self.failed {
            None => html!(<Bullseye><Spinner/></Bullseye>),
            Some(Ok(())) => html! {
                <Alert inline=true r#type={AlertType::Warning} title={i18n::pages::DEVICE_NOT_FOUND}/>
            },
            Some(Err(error)) => error.to_html(),
        }
    }
}
