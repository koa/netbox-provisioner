//! Scope: The access a user's session chose for its devices (the device page's „Zugang“), carried
//! through everything the session starts; not finding a way to a device (`DeviceAccess::connect`).
//!
//! Every access to a device from a user's session goes the way that session chose for it, no
//! exceptions: the frontend sends the choice of every device with each request (the GraphQL
//! extension `deviceAccess`, over HTTP and the WebSocket alike), [`SessionAccessExtension`] puts
//! it into a task-local scope around the operation, and `DeviceAccess::connect` takes it from
//! there ([`target_for`]). A task spawned for the operation takes it along ([`current`],
//! [`within`]), so do the jobs it starts (`job::start`). Outside a session (the metrics, the
//! automatic rollout, the watchdogs, a job resumed after a restart) there is none, and a device
//! is reached the way NetBox gives. The choice lives in the browser only, ad-hoc passwords too;
//! the server keeps nothing of it. Only an admin's choice counts: a resident naming an address
//! would have the provisioner log in there with the device's credentials.
use crate::{
    role::Role,
    topology::{DeviceId, access::DeviceTarget},
};
use async_graphql::{
    Request, Response, ServerResult,
    async_trait::async_trait,
    extensions::{
        Extension, ExtensionContext, ExtensionFactory, NextExecute, NextPrepareRequest,
        NextSubscribe,
    },
    futures_util::stream::{BoxStream, Stream, StreamExt},
};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

/// The request extension the frontend sends the choice in.
pub const EXTENSION: &str = "deviceAccess";

/// The access a session chose, by device.
#[derive(Debug, Default, Clone)]
pub struct SessionAccess(HashMap<DeviceId, DeviceTarget>);

/// One device's choice as the frontend sends it.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chosen {
    device: u32,
    #[serde(flatten)]
    target: DeviceTarget,
}

impl SessionAccess {
    /// From the request's extension `deviceAccess` (a list of `{ device, address,
    /// credentialName, adhocCredentials }`); none without, or what isn't one.
    pub fn from_extension(value: &serde_json::Value) -> Option<Self> {
        let chosen: Vec<Chosen> = serde_json::from_value(value.clone())
            .inspect_err(|error| log::warn!("deviceAccess not read: {error}"))
            .ok()?;
        Some(SessionAccess(
            chosen
                .into_iter()
                .map(|chosen| (DeviceId(chosen.device), chosen.target))
                .collect(),
        ))
    }
    pub fn of(choices: impl IntoIterator<Item = (DeviceId, DeviceTarget)>) -> Self {
        SessionAccess(choices.into_iter().collect())
    }
}

tokio::task_local! {
    static ACCESS: Arc<SessionAccess>;
}

/// The way to `device` the session running chose; outside a session, or without a choice, the
/// way NetBox gives.
pub fn target_for(device: DeviceId) -> DeviceTarget {
    ACCESS
        .try_with(|access| access.0.get(&device).cloned())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The session's choice running, to hand to a task spawned for it ([`within`]).
pub fn current() -> Option<Arc<SessionAccess>> {
    ACCESS.try_with(Arc::clone).ok()
}

/// Runs `work` with `access` (none: outside any session).
pub async fn within<F: Future>(access: Option<Arc<SessionAccess>>, work: F) -> F::Output {
    match access {
        Some(access) => ACCESS.scope(access, work).await,
        None => work.await,
    }
}

/// The async-graphql extension reading the session's choice from each request and running the
/// operation with it: a query or mutation as a whole, a subscription each time it is polled.
pub struct SessionAccessExtension;

impl ExtensionFactory for SessionAccessExtension {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(SessionAccessExtension)
    }
}

/// The choice of the request, an admin's only.
fn of_request(ctx: &ExtensionContext<'_>) -> Option<Arc<SessionAccess>> {
    if !matches!(ctx.data_opt::<Role>(), Some(Role::Admin)) {
        return None;
    }
    ctx.data_opt::<Arc<SessionAccess>>().cloned()
}

#[async_trait]
impl Extension for SessionAccessExtension {
    async fn prepare_request(
        &self,
        ctx: &ExtensionContext<'_>,
        mut request: Request,
        next: NextPrepareRequest<'_>,
    ) -> ServerResult<Request> {
        if let Some(access) = request
            .extensions
            .get(EXTENSION)
            .and_then(|value| value.clone().into_json().ok())
            .and_then(|value| SessionAccess::from_extension(&value))
        {
            request = request.data(Arc::new(access));
        }
        next.run(ctx, request).await
    }
    async fn execute(
        &self,
        ctx: &ExtensionContext<'_>,
        operation_name: Option<&str>,
        next: NextExecute<'_>,
    ) -> Response {
        within(of_request(ctx), next.run(ctx, operation_name)).await
    }
    fn subscribe<'s>(
        &self,
        ctx: &ExtensionContext<'_>,
        stream: BoxStream<'s, Response>,
        next: NextSubscribe<'_>,
    ) -> BoxStream<'s, Response> {
        let access = of_request(ctx);
        let inner = next.run(ctx, stream);
        match access {
            Some(access) => Scoped { access, inner }.boxed(),
            None => inner,
        }
    }
}

/// A subscription's stream, polled with the session's choice.
struct Scoped<'s> {
    access: Arc<SessionAccess>,
    inner: BoxStream<'s, Response>,
}

impl Stream for Scoped<'_> {
    type Item = Response;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Response>> {
        let access = self.access.clone();
        ACCESS.sync_scope(access, || self.inner.poll_next_unpin(cx))
    }
}

#[cfg(test)]
mod test;
