//! Scope: The server process: HTTP routes, the login check, the embedded frontend, start and
//! shutdown; not the GraphQL schema (`backend::graphql`).
use actix_4_jwt_auth::{
    DecodedInfo, OIDCValidationError, Oidc, OidcBiscuitValidator,
    biscuit::{ClaimPresenceOptions, Presence, TemporalOptions, Validation, ValidationOptions},
};
use actix_web::{
    App, HttpRequest, HttpResponse, HttpServer,
    body::{BoxBody, MessageBody},
    dev::{HttpServiceFactory, ServiceRequest, ServiceResponse},
    get,
    guard::Post,
    http::StatusCode,
    middleware::{Logger, Next, from_fn},
    web::{Data, resource},
};
use actix_web_prom::PrometheusMetricsBuilder;
use actix_web_static_files::{ResourceFiles, deps::static_files::Resource};
use async_graphql::futures_util::future::join_all;
use async_graphql_actix_web::{GraphQLResponse, GraphQLSubscription};
use env_logger::Env;
use include_dir::{Dir, include_dir};
use issuer_keys::{IssuerKeys, with_issuer_keys};
use log::{error, trace, warn};
use prometheus::{HistogramVec, histogram_opts};
use std::{collections::HashMap, ffi::OsStr};
use thiserror::Error;
use token_expiry::{Expiring, TokenExpiry};
use tracing_actix_web::TracingLogger;

mod issuer_keys;
mod security_headers;
mod token_expiry;

use backend::{
    config::CONFIG,
    context::UserInfo,
    graphql::{GraphqlSchema, create_schema},
    netbox::NetboxError,
    role::Role,
    topology::TopologyHolder,
};

const BUILD_TIME: u64 = include!(concat!(env!("OUT_DIR"), "/timestamp.txt"));
static RESOURCE_FILES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../frontend/dist");

fn generate() -> HashMap<&'static str, Resource> {
    let mut map = HashMap::new();
    walk_resources(&mut map, &RESOURCE_FILES);
    map
}

fn walk_resources(target: &mut HashMap<&'static str, Resource>, dir: &'static Dir) {
    for file in dir.files() {
        let path = file.path();
        if let (Some(filename), Some(mime_type)) = (
            path.as_os_str().to_str(),
            path.extension()
                .and_then(OsStr::to_str)
                .and_then(|e| mime_guess::from_ext(e).first_raw()),
        ) {
            target.insert(
                filename,
                Resource {
                    data: file.contents(),
                    modified: BUILD_TIME,
                    mime_type,
                },
            );
        }
    }
    for directory in dir.dirs() {
        walk_resources(target, directory);
    }
}

/// The largest body `/graphql` reads (`PayloadConfig`); the UI's requests are a few KiB.
const GRAPHQL_BODY_LIMIT: usize = 1 << 20;

/// One request of `/graphql`: with a token its user's [`Role`] and `UserInfo` (`with_role`),
/// without neither; the root fields' guards decide (`backend::graphql::guard`). The body is
/// JSON only, read up to [`GRAPHQL_BODY_LIMIT`] (`async-graphql`'s own extractor took
/// multipart uploads of any size into `/tmp`, before any login). Only an admin may introspect,
/// and only a user with a role names the operation in the histogram: anyone else could add a
/// series per name.
async fn graphql(
    context: Data<ApplicationContext>,
    role: Option<actix_web::web::ReqData<Role>>,
    user: Option<actix_web::web::ReqData<UserInfo>>,
    body: actix_web::web::Bytes,
) -> actix_web::Either<GraphQLResponse, HttpResponse> {
    let request = match serde_json::from_slice::<async_graphql::BatchRequest>(&body)
        .map_err(|error| error.to_string())
        .and_then(|request| request.into_single().map_err(|error| error.to_string()))
    {
        Ok(request) => request,
        Err(error) => return actix_web::Either::Right(HttpResponse::BadRequest().body(error)),
    };
    let role = role.map(|role| role.into_inner());
    let user = user.map(|user| user.into_inner());
    trace!("Execute as {user:?}");
    let known = matches!(role, Some(Role::Admin | Role::Resident { .. }));
    let timer = context
        .graphql_request_histogram
        .with_label_values(&[
            match known {
                true => request.operation_name.as_deref().unwrap_or_default(),
                false => "",
            },
            user.as_ref()
                .filter(|_| known)
                .and_then(|user| user.name.as_deref())
                .unwrap_or_default(),
        ])
        .start_timer();
    let mut request = request;
    if role != Some(Role::Admin) {
        request = request.disable_introspection();
    }
    if let Some(role) = role {
        request = request.data(role);
    }
    if let Some(user) = user {
        request = request.data(user);
    }
    let response = backend::graphql::live::execute_once(&context.schema, request).await;
    timer.stop_and_record();
    actix_web::Either::Left(response.into())
}

/// Subscriptions over a WebSocket (`graphql-transport-ws`, `backend::graphql::live`). A
/// browser can't set headers on one: the token comes in the `connection_init` payload
/// (`{"token": …}`) and is checked as `/graphql` checks its header, against the issuer's keys
/// of the moment ([`IssuerKeys::for_token`]), and gives the connection its user's [`Role`].
/// Every operation on the connection ends at the token's expiry ([`Expiring`]).
async fn graphql_ws(
    context: Data<ApplicationContext>,
    request: actix_web::HttpRequest,
    payload: actix_web::web::Payload,
) -> actix_web::Result<HttpResponse> {
    let keys = request.app_data::<Data<IssuerKeys>>().cloned();
    GraphQLSubscription::new(Expiring(context.schema.clone()))
        .on_connection_init(move |init| async move {
            let token = init
                .get("token")
                .and_then(|token| token.as_str())
                .unwrap_or_default();
            let keys = keys.ok_or_else(|| async_graphql::Error::new("no OIDC"))?;
            let Authenticated {
                subject,
                user,
                expiry,
            } = authenticate(keys.for_token(token).await, token)?;
            let role = backend::role::of(subject.as_deref(), user.as_ref()).await;
            let mut data = async_graphql::Data::default();
            data.insert(expiry);
            data.insert(role);
            if let Some(user) = user {
                data.insert(user);
            }
            Ok(data)
        })
        .start(&request, payload)
}

/// The user of a token and when it expires ([`authenticate`]).
struct Authenticated {
    subject: Option<String>,
    user: Option<UserInfo>,
    expiry: TokenExpiry,
}

/// Checks `token` as the middleware of `/graphql` does (signature, `validation_options`) and
/// gives the user in it and when it expires. The extractor reads the
/// token from a request's header only, so it gets a request carrying it.
fn authenticate(oidc: Oidc, token: &str) -> async_graphql::Result<Authenticated> {
    use actix_web::FromRequest;
    let carrier = actix_web::test::TestRequest::default()
        .insert_header(("Authorization", format!("Bearer {token}")))
        .app_data(oidc)
        .to_http_request();
    // decoding is done at once (`Ready`)
    let info = DecodedInfo::from_request(&carrier, &mut actix_web::dev::Payload::None)
        .into_inner()
        .map_err(|error| async_graphql::Error::new(format!("token refused: {error}")))?;
    if let Err(error) = info.payload.registered.validate(validation_options()) {
        warn!("token refused on the WebSocket: {error}");
        return Err(async_graphql::Error::new("token refused"));
    }
    let subject = info.payload.registered.subject.clone();
    let user = serde_json::from_value::<UserInfo>(info.payload.private.clone()).ok();
    // `exp` is required by `validation_options`
    let expiry = info
        .payload
        .registered
        .expiry
        .ok_or_else(|| async_graphql::Error::new("token without exp"))?;
    let expiry = TokenExpiry(*expiry + chrono::Duration::seconds(LEEWAY_SECONDS));
    Ok(Authenticated {
        subject,
        user,
        expiry,
    })
}

#[get("/health")]
async fn health() -> &'static str {
    "Ok"
}

/// The root CA of WebFig over HTTPS (`www_ca`), for the admins' browsers; public, as every
/// certificate: a browser opens its import with this type.
#[get("/www-ca.crt")]
async fn www_ca() -> HttpResponse {
    match backend::device::www_certificate::root() {
        Some(root) => HttpResponse::Ok()
            .content_type("application/x-x509-ca-cert")
            .body(format!("{root}\n")),
        None => HttpResponse::NotFound().finish(),
    }
}

/// NetBox' webhook (an event rule on every change): NetBox is read again at once
/// (`backend::netbox_refresh`) and the automatic rollout runs a round once NetBox is quiet. Only with `netbox_webhook_secret`, and only a call NetBox signed with it.
#[actix_web::post("/netbox-webhook")]
async fn netbox_webhook(request: HttpRequest, body: actix_web::web::Bytes) -> HttpResponse {
    let Some(secret) = CONFIG.netbox_webhook_secret.as_deref() else {
        return HttpResponse::NotFound().finish();
    };
    let signature = request
        .headers()
        .get("X-Hook-Signature")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !backend::auto_rollout::webhook::signed(secret, &body, signature) {
        warn!("NetBox webhook: call without a valid signature refused");
        return HttpResponse::Forbidden().finish();
    }
    // the page's data first, then the rollout (which reads NetBox itself once it is quiet)
    backend::netbox_refresh::changed();
    backend::auto_rollout::netbox_changed();
    HttpResponse::NoContent().finish()
}

/// What `/metrics` renders: the registry's metrics and the devices' (`backend::metrics`).
struct Scrape {
    registry: prometheus::Registry,
    topology: TopologyHolder,
}

/// Every scrape reads the devices anew (`backend::metrics::scrape`), within the time
/// Prometheus waits.
#[get("/metrics")]
async fn metrics(request: HttpRequest, scrape: Data<Scrape>) -> HttpResponse {
    let scrape_timeout = request
        .headers()
        .get("X-Prometheus-Scrape-Timeout-Seconds")
        .and_then(|value| value.to_str().ok()?.parse::<f64>().ok())
        .and_then(|seconds| std::time::Duration::try_from_secs_f64(seconds).ok());
    match backend::metrics::scrape(&scrape.registry, &scrape.topology, scrape_timeout).await {
        Ok(text) => HttpResponse::Ok()
            .content_type(prometheus::TEXT_FORMAT)
            .body(text),
        Err(error) => {
            error!("cannot render /metrics: {error}");
            HttpResponse::InternalServerError().finish()
        }
    }
}

#[derive(Clone)]
struct ApplicationContext {
    graphql_request_histogram: HistogramVec,
    schema: GraphqlSchema,
}

#[derive(Error, Debug)]
enum BackendError {
    #[error("An IO Error happened {0}")]
    IO(#[from] std::io::Error),
    #[error("An Error from prometheus {0}")]
    Prometheus(#[from] prometheus::Error),
    /// `actix_web_prom`'s builder gives its errors boxed
    #[error("An Error from the prometheus middleware {0}")]
    PrometheusMiddleware(#[from] Box<dyn std::error::Error + Send + Sync>),
    #[error("{0}")]
    IssuerKeys(#[from] issuer_keys::KeysError),
    #[error("Error from netbox {0}")]
    Netbox(#[from] NetboxError),
    #[error("State directory: {0}")]
    StateDir(#[from] backend::saved_job::StoreError),
    #[error("{0}")]
    Backend(#[from] backend::Error),
}

#[actix_web::main]
async fn main() -> Result<(), BackendError> {
    env_logger::init_from_env(Env::default().filter_or("LOG_LEVEL", "debug"));

    let bind_addr = CONFIG.server_bind_address();
    let api_port = CONFIG.server_port();
    let mgmt_port = CONFIG.server_mgmt_port();

    let mut labels = HashMap::new();
    labels.insert("server".to_string(), "api".to_string());

    let graphql_request_histogram = HistogramVec::new(
        histogram_opts!("graphql_request", "Measure graphql queries"),
        &["name", "user"],
    )?;
    let prometheus = PrometheusMetricsBuilder::new("")
        .const_labels(labels)
        .build()?;

    let registry = prometheus.registry.clone();
    registry.register(Box::new(graphql_request_histogram.clone()))?;
    backend::facts::register(&registry);
    backend::device::ros::cfg::register(&registry);
    // before anything else: a second provisioner on the same state_dir stops here
    backend::saved_job::open(CONFIG.state_dir())?;
    backend::device::www_certificate::check_ca()?;
    let topology = TopologyHolder::default();
    // ensure initial fetch
    topology.fetch().await?;
    backend::job::resume::resume_saved_jobs(&topology).await;
    backend::graphql::live::watch_netbox(topology.clone());
    backend::netbox_refresh::start(topology.clone());
    backend::auto_rollout::register(&registry);
    backend::auto_rollout::start(topology.clone());
    backend::device::netinstall::store::start();

    let schema = create_schema(topology.clone());

    let issuer_keys = IssuerKeys::fetch(CONFIG.auth_issuer()).await?;
    issuer_keys.clone().keep_fresh();

    let biscuit_validator = OidcBiscuitValidator {
        options: validation_options(),
    };

    let policy = security_headers::content_security_policy(
        &RESOURCE_FILES
            .get_file("index.html")
            .and_then(|file| file.contents_utf8())
            .map(security_headers::inline_script_hashes)
            .unwrap_or_default(),
        CONFIG.auth_issuer(),
    );
    let data = Data::new(ApplicationContext {
        graphql_request_histogram,
        schema,
    });
    let main_server = HttpServer::new(move || {
        let resources = generate();

        App::new()
            .wrap(security_headers::headers(&policy))
            .wrap(prometheus.clone())
            .wrap(TracingLogger::default())
            .wrap(Logger::default())
            .app_data(data.clone())
            .app_data(Data::from(issuer_keys.clone()))
            // `/…/`: workaround for proxy troubles
            .service(graphql_with_token("/graphql", biscuit_validator.clone()))
            .service(graphql_with_token("/graphql/", biscuit_validator.clone()))
            .service(graphql_without_token("/graphql"))
            .service(graphql_without_token("/graphql/"))
            .service(
                resource("/graphql/ws")
                    .guard(actix_web::guard::Get())
                    .to(graphql_ws),
            )
            .service(www_ca)
            .service(netbox_webhook)
            .service(ResourceFiles::new("/", resources).resolve_not_found_to_root())
    })
    .bind((bind_addr, api_port))?
    .run();
    let mut labels = HashMap::new();
    labels.insert("server".to_string(), "mgmt".to_string());

    let prometheus = PrometheusMetricsBuilder::new("")
        .const_labels(labels)
        .registry(registry.clone())
        .exclude("/metrics")
        .build()
        .unwrap();
    let scrape = Data::new(Scrape { registry, topology });
    let mgmt_server = HttpServer::new(move || {
        App::new()
            .wrap(prometheus.clone())
            .app_data(scrape.clone())
            .service(health)
            .service(metrics)
    })
    .bind((bind_addr, mgmt_port))?
    .workers(2)
    .run();
    let served = join_all(vec![main_server, mgmt_server]).await;
    // the servers stopped (SIGTERM, SIGINT): jobs that go on after a restart stay, the
    // others are cancelled, within the chart's termination grace period
    backend::job::shutdown(std::time::Duration::from_secs(20)).await;
    if let Some(e) = served.into_iter().flat_map(|r| r.err()).next() {
        return Err(e.into());
    }
    Ok(())
}

/// `/graphql` with a token: a valid one (`biscuit_validator`, against the issuer's keys of the
/// moment, `with_issuer_keys`; why one is refused is logged by `log_refused_token`), otherwise
/// `403`, or `401` for one that can't be read (`unreadable_token`), and the user's role
/// (`with_role`).
fn graphql_with_token(
    path: &'static str,
    biscuit_validator: OidcBiscuitValidator,
) -> impl HttpServiceFactory {
    resource(path)
        .guard(Post())
        .guard(actix_web::guard::fn_guard(|ctx| {
            ctx.head()
                .headers()
                .contains_key(actix_web::http::header::AUTHORIZATION)
        }))
        .wrap(from_fn(with_role))
        .wrap(biscuit_validator)
        .wrap(from_fn(unreadable_token))
        .wrap(from_fn(log_refused_token))
        .wrap(from_fn(with_issuer_keys))
        .app_data(actix_web::web::PayloadConfig::new(GRAPHQL_BODY_LIMIT))
        .to(graphql)
}

/// `/graphql` without a token: no role, only the root fields open to anyone answer.
fn graphql_without_token(path: &'static str) -> impl HttpServiceFactory {
    resource(path)
        .guard(Post())
        .app_data(actix_web::web::PayloadConfig::new(GRAPHQL_BODY_LIMIT))
        .to(graphql)
}

/// Finds the user's role (`backend::role::of`) after the token is checked and hands it on to
/// the request.
async fn with_role(
    mut req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, actix_web::Error> {
    use actix_web::HttpMessage;
    let info = req.extract::<DecodedInfo>().await.ok();
    let subject = info
        .as_ref()
        .and_then(|info| info.payload.registered.subject.clone());
    let user = info
        .as_ref()
        .and_then(|info| serde_json::from_value::<UserInfo>(info.payload.private.clone()).ok());
    let role = backend::role::of(subject.as_deref(), user.as_ref()).await;
    if role == Role::Nobody {
        warn!("user neither admin nor resident: {subject:?}");
    }
    req.extensions_mut().insert(role);
    if let Some(user) = user {
        req.extensions_mut().insert(user);
    }
    Ok(next.call(req).await?.map_into_boxed_body())
}

/// How far the token's times may be off this server's clock: without, a token was refused as
/// not yet valid by a server one second behind the issuer (Pocket-ID).
const LEEWAY_SECONDS: i64 = 60;

/// What a token has to meet besides its signature, [`validation_options_for`] this app.
fn validation_options() -> ValidationOptions {
    validation_options_for(CONFIG.auth_issuer(), CONFIG.auth_client_id())
}

/// What a token from `issuer` for the app `audience` has to meet besides its signature. The
/// audience must name this app, else tokens the issuer made for other apps would pass. biscuit
/// checks a claim only where the token has it, so `exp`, `iss` and `sub` are required too:
/// without, a token lacking `exp` would never expire and one lacking `iss` pass the issuer
/// check (`sub` is what `auth_users` lists).
fn validation_options_for(issuer: &str, audience: &str) -> ValidationOptions {
    ValidationOptions {
        claim_presence_options: ClaimPresenceOptions {
            expiry: Presence::Required,
            issuer: Presence::Required,
            audience: Presence::Required,
            subject: Presence::Required,
            ..ClaimPresenceOptions::default()
        },
        issuer: Validation::Validate(issuer.to_string()),
        audience: Validation::Validate(audience.to_string()),
        temporal_options: TemporalOptions {
            epsilon: chrono::Duration::seconds(LEEWAY_SECONDS),
            now: None,
        },
        ..ValidationOptions::default()
    }
}

/// Answers a token `OidcBiscuitValidator` can't read or whose signature is wrong with `401`
/// instead of its `500` (it gives the decoding's `CryptoError` on as an error): the token is
/// refused, the server is fine, and the UI asks to log in again. Its other errors (the keys not
/// loaded) stay.
async fn unreadable_token(
    req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, actix_web::Error> {
    let request = req.request().clone();
    match next.call(req).await {
        Ok(response) => Ok(response.map_into_boxed_body()),
        Err(error) => match unreadable(&error) {
            Some(reason) => {
                warn!("token refused, unreadable: {reason}");
                Ok(ServiceResponse::new(
                    request,
                    HttpResponse::Unauthorized().body("token refused"),
                ))
            }
            None => Err(error),
        },
    }
}

/// Why `error` is a token that can't be read or verified, if it is one.
fn unreadable(error: &actix_web::Error) -> Option<String> {
    match error.as_error::<OIDCValidationError>()? {
        OIDCValidationError::CryptoError(error) => Some(format!("{error:?}")),
        _ => None,
    }
}

/// Logs why `OidcBiscuitValidator` refused a token with a valid signature, which it answers
/// only with `403` "Token does not have sufficient rights": the claims and the failed check
/// (`biscuit::ValidationError`, e.g. a token not yet valid by this server's clock).
async fn log_refused_token(
    mut req: ServiceRequest,
    next: Next<impl MessageBody>,
) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
    let claims = req
        .extract::<DecodedInfo>()
        .await
        .ok()
        .map(|info| info.payload.registered);
    let response = next.call(req).await?;
    if response.status() == StatusCode::FORBIDDEN
        && let Some(claims) = claims
        && let Err(error) = claims.validate(validation_options())
    {
        warn!(
            "token refused: {error} (iss {:?}, aud {:?}, iat {:?}, nbf {:?}, exp {:?}, now {})",
            claims.issuer,
            claims.audience,
            claims.issued_at.map(|t| t.timestamp()),
            claims.not_before.map(|t| t.timestamp()),
            claims.expiry.map(|t| t.timestamp()),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|now| now.as_secs())
                .unwrap_or_default(),
        );
    }
    Ok(response)
}

#[cfg(test)]
mod test {
    use super::*;

    /// `/graphql` without a token as the server has it, its body as given.
    async fn anonymous(body: &[u8], content_type: &str) -> (StatusCode, String) {
        let histogram = HistogramVec::new(
            histogram_opts!("graphql_request", "test"),
            &["name", "user"],
        )
        .unwrap();
        let app = actix_web::test::init_service(
            App::new()
                .app_data(Data::new(ApplicationContext {
                    graphql_request_histogram: histogram,
                    schema: create_schema(TopologyHolder::default()),
                }))
                .service(graphql_without_token("/graphql")),
        )
        .await;
        let request = actix_web::test::TestRequest::post()
            .uri("/graphql")
            .insert_header(("Content-Type", content_type))
            .set_payload(body.to_vec())
            .to_request();
        let response = actix_web::test::call_service(&app, request).await;
        let status = response.status();
        let body = actix_web::test::read_body(response).await;
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// The page built has its import map and trunk's start inline: without their hashes the
    /// browser runs neither.
    #[test]
    fn the_page_s_inline_scripts_get_into_the_policy() {
        let page = RESOURCE_FILES
            .get_file("index.html")
            .and_then(|file| file.contents_utf8())
            .expect("frontend/dist/index.html");
        assert!(page.contains(r#"<script type="importmap">"#));
        assert_eq!(security_headers::inline_script_hashes(page).len(), 2);
    }

    #[actix_web::test]
    async fn graphql_without_a_token_answers_what_is_open_and_no_more() {
        let (status, body) = anonymous(br#"{"query":"{ me { role } }"}"#, "application/json").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains("\"me\""), "{body}");
        // no schema for anyone but an admin
        let (_, body) = anonymous(
            br#"{"query":"{ __schema { types { name } } }"}"#,
            "application/json",
        )
        .await;
        assert!(body.contains(r#""__schema":null"#), "{body}");
        // no uploads, no bodies over the limit
        let (status, _) = anonymous(
            b"--x\r\nContent-Disposition: form-data; name=\"operations\"\r\n\r\n{}\r\n--x--\r\n",
            "multipart/form-data; boundary=x",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let mut big = br#"{"query":"{ me { role } }","variables":{"x":""#.to_vec();
        big.extend(std::iter::repeat_n(b'a', GRAPHQL_BODY_LIMIT));
        big.extend(br#""}}"#);
        let (status, _) = anonymous(&big, "application/json").await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    /// A token with a wrong signature or broken Base64 is refused as one, keys not loaded aren't.
    #[test]
    fn an_unreadable_token_is_refused_not_a_server_error() {
        use actix_4_jwt_auth::biscuit::errors::{Error as Biscuit, ValidationError};
        let error = |error: OIDCValidationError| actix_web::Error::from(error);
        assert!(
            unreadable(&error(OIDCValidationError::CryptoError(
                Biscuit::ValidationError(ValidationError::InvalidSignature)
            )))
            .is_some()
        );
        assert!(unreadable(&error(OIDCValidationError::InvalidAccess)).is_none());
        assert!(unreadable(&actix_web::error::ErrorInternalServerError("keys")).is_none());
    }
    use actix_4_jwt_auth::biscuit::{RegisteredClaims, SingleOrMultiple, Timestamp};
    use chrono::Utc;

    const ISSUER: &str = "https://id.example";
    const APP: &str = "netbox-provisioner";

    fn claims(expires_in: Option<i64>) -> RegisteredClaims {
        RegisteredClaims {
            issuer: Some(ISSUER.into()),
            subject: Some("someone".into()),
            audience: Some(SingleOrMultiple::Single(APP.into())),
            expiry: expires_in
                .map(|seconds| Timestamp::from(Utc::now() + chrono::Duration::seconds(seconds))),
            ..RegisteredClaims::default()
        }
    }

    fn valid(claims: &RegisteredClaims) -> bool {
        claims.validate(validation_options_for(ISSUER, APP)).is_ok()
    }

    #[test]
    fn a_token_is_valid_until_its_expiry_and_the_leeway() {
        assert!(valid(&claims(Some(300))));
        assert!(valid(&claims(Some(-LEEWAY_SECONDS + 5))));
        assert!(!valid(&claims(Some(-LEEWAY_SECONDS - 5))));
    }

    #[test]
    fn a_token_needs_exp_iss_aud_and_sub() {
        assert!(!valid(&claims(None)), "without exp");
        for strip in [
            |c: &mut RegisteredClaims| c.issuer = None,
            |c: &mut RegisteredClaims| c.audience = None,
            |c: &mut RegisteredClaims| c.subject = None,
        ] {
            let mut claims = claims(Some(300));
            strip(&mut claims);
            assert!(!valid(&claims), "{claims:?}");
        }
    }

    #[test]
    fn a_token_from_another_issuer_or_for_another_app_is_refused() {
        let mut other_issuer = claims(Some(300));
        other_issuer.issuer = Some("https://other.example".into());
        assert!(!valid(&other_issuer));
        let mut other_app = claims(Some(300));
        other_app.audience = Some(SingleOrMultiple::Single("other-app".into()));
        assert!(!valid(&other_app));
    }
}
