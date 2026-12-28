/*
 * opentrader-server — the web version's backend. The same core as the desktop
 * app, reached over HTTP instead of the webview bridge:
 *
 *   POST /api/invoke/<command>  JSON arguments, named as the desktop bindings
 *                               send them; answers the command's value, or
 *                               its error string with a 4xx/5xx status.
 *   GET  /api/events            WebSocket of the live events
 *                               (`{"event": <name>, "payload": ...}`).
 *   GET  /api/poll              the same events over plain HTTP, for a tab
 *                               whose WebSocket cannot open (see poll.rs).
 *   GET  /api/ticker-icon/<url> ticker logos (the token stays here).
 *   GET  /api/health            200 only when the server can serve (no session needed)
 *   /api/community/…           the Community, forwarded to the hub with the
 *                               visitor's token (community.rs, specs/hub-community.md)
 *   /hub-auth/…, /auth/callback, /hub/…  the visitor's sign-in to the owner's
 *                               market data hub and the hub calls made with
 *                               it (hub_auth.rs)
 *
 * Every other route needs a hub sign-in session (`gate`, WEBB-DOC
 * REQ-WEBB-001): a page navigation without one starts sign-in, a call
 * answers 401. Metrics are served on their own listener (metrics.rs).
 *
 * Each browser tab is a client: it names itself (`x-opentrader-client`
 * header, `?client=` on the WebSocket), which takes the place of the desktop
 * window label in the subscription owners. Its live subscriptions (charts,
 * watchlist, screener) need its WebSocket (or poll session) open and end when
 * it closes; the tab subscribes again after a reconnect.
 *
 * Configuration (environment):
 *   OPENTRADER_GATEWAY_TOKEN   gateway token (required for market data)
 *   OPENTRADER_BIND            listen address, default 127.0.0.1:8787
 *   OPENTRADER_PUBLIC_URL      origin the icon URLs start with, default none
 *                              (same origin as the page)
 *   OPENTRADER_ALLOWED_ORIGINS comma-separated page origins; unset = any
 *   OPENTRADER_STATIC_DIR      serve the built frontend from this folder
 *   OPENTRADER_CACHE_DIR       disk cache folder (see `opentrader_core::data`)
 *   OPENTRADER_CACHE_MB        most the bars and archives on disk may take, megabytes (2000; 0 = no limit)
 *   OPENTRADER_KEEP_LARGE      bar histories and company statements kept in memory, each (40)
 *   OPENTRADER_RATE_PER_MIN    API calls a minute per visitor IP (600; 0 = no limit)
 *   OPENTRADER_RATE_BURST      burst of API calls per IP (120)
 *   OPENTRADER_MAX_CLIENTS     visitors connected at once (500; 0 = no limit)
 *   OPENTRADER_MAX_CLIENTS_PER_ADDRESS visitors connected at once from one address (100; 0 = no limit)
 *   OPENTRADER_MAX_HISTORY_BARS bars in the history answers under way (400000, about 240 MB; 0 = no limit)
 *   OPENTRADER_MAX_LIVE_SYMBOLS distinct symbols streamed for all visitors (2000; 0 = no limit)
 *   OPENTRADER_HUB_URL         the market data hub's public origin: hub sign-in (hub_auth.rs)
 *   OPENTRADER_OAUTH_CLIENT_ID the hub client of this server (opentrader-web)
 *   OPENTRADER_SESSION_KEY     seals the session cookie (at least 32 bytes)
 *   OPENTRADER_HUB_MARKET_URL  the hub's Market API for Indian listings (default OPENTRADER_HUB_URL; hub_market.rs)
 *   OPENTRADER_HUB_TOKEN       the server's own hub token for Indian listings
 *   OPENTRADER_METRICS_BIND    the metrics listener (`GET /metrics`), off when unset; never the public port
 *   OPENTRADER_OPEN_ACCESS     `1`: no sign-in gate (development on this computer only)
 */
mod clients;
mod community;
mod history_room;
mod hub_auth;
mod hub_market;
mod hub_screener;
mod hub_stream;
mod invoke;
mod limits;
mod metrics;
mod poll;
#[cfg(test)]
mod test_hub;
#[cfg(test)]
mod webb_tests;
#[cfg(test)]
mod india_e2e;

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::Extension;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clients::{Clients, ServerHost};
use futures_util::StreamExt;
use opentrader_core::data::market_rest;
use opentrader_core::data::provider::{self, Provider};
use opentrader_core::data::types::{SubscribeMsg, WsHandle};
use opentrader_core::host::HostRef;
use opentrader_core::screener::Screener;
use opentrader_core::sync::LockExt;
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tower::ServiceBuilder;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

/// What every request handler reads.
pub struct AppState {
    pub provider: Provider,
    pub live: WsHandle,
    pub screener: Screener,
    pub host: Arc<ServerHost>,
    pub clients: Clients,
    /// Page origins allowed to connect; `None` = any.
    pub origins: Option<Vec<String>>,
    /// Clients reading their events by polling.
    pub polls: poll::Sessions,
    /// Public server limits (see limits.rs).
    pub limits: limits::Limits,
    /// Commands and logos under way of each address.
    pub calls: limits::PerAddress,
    /// Open connections (WebSockets and poll sessions) of each address.
    pub places: limits::PerAddress,
    /// Memory the bars of the history answers may take (see history_room.rs).
    pub history: history_room::HistoryRoom,
    /// Turns of the scans: SCANS at once, half of them for one address.
    pub scans: history_room::HistoryRoom,
    /// The visitors' hub sessions (hub_auth.rs); None without the sign-in configuration (nothing is served then).
    pub hub: Option<Arc<hub_auth::HubAuth>>,
    /// The server's hub for Indian listings (hub_market.rs); None without OPENTRADER_HUB_TOKEN.
    pub market: Option<hub_market::Market>,
    /// The hub's India screener market `hub:IN` (hub_screener.rs, REQ-WEBB-023).
    pub india: hub_screener::HubScreener,
    pub metrics: metrics::Metrics,
    pub health: Health,
    /// No sign-in gate (OPENTRADER_OPEN_ACCESS=1, development only).
    pub open_access: bool,
}

/// What `/api/health` checks besides the cache folder and the gateway token, which it reads each time (REQ-WEBB-016).
#[derive(Default)]
pub struct Health {
    /// The built frontend's folder.
    pub static_dir: Option<std::path::PathBuf>,
    pub hub_address: bool,
    pub hub_token: bool,
    pub sign_in: bool,
    pub session_key: bool,
    /// The tests' cache folder and gateway token; None: the server's (`cache_root`, `gateway::token`).
    pub cache_dir: Option<std::path::PathBuf>,
    pub gateway_token: Option<bool>,
}

impl Health {
    fn from_env() -> Self {
        let set = |n: &str| std::env::var(n).is_ok_and(|v| !v.trim().is_empty());
        Self {
            static_dir: std::env::var("OPENTRADER_STATIC_DIR").ok().map(Into::into),
            hub_address: set("OPENTRADER_HUB_MARKET_URL") || set("OPENTRADER_HUB_URL"),
            hub_token: set("OPENTRADER_HUB_TOKEN"),
            sign_in: set("OPENTRADER_HUB_URL") && set("OPENTRADER_PUBLIC_URL"),
            session_key: std::env::var("OPENTRADER_SESSION_KEY").is_ok_and(|k| k.len() >= hub_auth::MIN_KEY),
            cache_dir: None,
            gateway_token: None,
        }
    }

    /// What is missing for the server to serve, by name (never a value).
    fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.static_dir.as_ref().is_some_and(|d| d.join("index.html").is_file()) {
            out.push("built frontend");
        }
        if !cache_writable(self.cache_dir.clone().unwrap_or_else(opentrader_core::data::cache_root)) {
            out.push("writable cache folder");
        }
        if !self.gateway_token.unwrap_or_else(|| opentrader_core::data::gateway::token().is_some()) {
            out.push("OpenTrader gateway token");
        }
        if !self.hub_address {
            out.push("hub address");
        }
        if !self.hub_token {
            out.push("hub token");
        }
        if !self.sign_in {
            out.push("sign-in configuration");
        }
        if !self.session_key {
            out.push("session key");
        }
        out
    }
}

/// Whether a file can be written in the cache folder.
fn cache_writable(dir: std::path::PathBuf) -> bool {
    let probe = dir.join(".health-probe");
    let ok = std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// `GET /api/health`: 200 only when the server can serve, else 503 naming what is missing; no session needed.
async fn health(State(state): State<Shared>) -> Response {
    let missing = state.health.missing();
    if missing.is_empty() {
        ([(header::CACHE_CONTROL, "no-store")], "ok").into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, [(header::CACHE_CONTROL, "no-store")], format!("missing: {}", missing.join(", "))).into_response()
    }
}

/// Scans of the whole market computed at once: the container has a quarter of a processor.
const SCANS: u32 = 2;

type Shared = Arc<AppState>;

/// Give the memory freed since the last pass back to the system, every minute. The allocator keeps it for itself
/// otherwise, spread between the answers still held: under load the process only grew, up to the container's limit.
fn return_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            // SAFETY: glibc's own function, callable from any thread at any time.
            unsafe { malloc_trim(0) };
        });
    }
}

#[tokio::main]
async fn main() {
    opentrader_core::data::gateway::set_client_name("OpenTrader-Server");
    let bind = std::env::var("OPENTRADER_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let public = std::env::var("OPENTRADER_PUBLIC_URL").unwrap_or_default();
    let origins: Option<Vec<String>> = std::env::var("OPENTRADER_ALLOWED_ORIGINS").ok().map(|v| {
        v.split(',').map(|o| o.trim().trim_end_matches('/').to_string()).filter(|o| !o.is_empty()).collect()
    });
    if opentrader_core::data::gateway::token().is_none() {
        eprintln!("[server] {}", opentrader_core::data::gateway::NO_TOKEN);
    }

    // One small machine for every visitor: fewer histories in memory than an app of one user, the disk cache has them.
    opentrader_core::memo::limit_large(std::env::var("OPENTRADER_KEEP_LARGE").ok().and_then(|v| v.parse().ok()).unwrap_or(40));
    // Its disk too (4 GB): the bars of every symbol any visitor opened stay on it.
    market_rest::limit_disk_cache(std::env::var("OPENTRADER_CACHE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(2000) << 20);
    return_freed_memory();

    market_rest::set_icon_proxy_base(format!("{}/api/ticker-icon/", public.trim_end_matches('/')));
    let host = Arc::new(ServerHost::new());
    let host_ref: HostRef = host.clone();
    let provider = provider::build();
    // The server's own gateway token is kept with its caches.
    let live = opentrader_core::start(&host_ref, &provider, opentrader_core::data::cache_root().join("gateway-install.json"));

    let state = Arc::new(AppState {
        provider,
        live,
        screener: Screener::default(),
        host,
        clients: Clients::default(),
        origins: origins.clone(),
        polls: poll::Sessions::default(),
        limits: limits::Limits::from_env(),
        calls: limits::PerAddress::new(limits::MAX_CALLS),
        places: limits::PerAddress::clients_from_env(),
        history: history_room::HistoryRoom::from_env(),
        scans: history_room::HistoryRoom::new(SCANS),
        hub: hub_auth::HubAuth::from_env(origins.clone()),
        market: hub_market::Market::from_env(),
        india: Default::default(),
        metrics: metrics::Metrics::default(),
        health: Health::from_env(),
        open_access: std::env::var("OPENTRADER_OPEN_ACCESS").is_ok_and(|v| v == "1"),
    });
    if state.open_access {
        eprintln!("[server] OPENTRADER_OPEN_ACCESS=1: no sign-in gate; never on a public address");
    } else if state.hub.is_none() {
        eprintln!("[server] no hub sign-in configured: every page and call is refused");
    }
    if let Ok(bind) = std::env::var("OPENTRADER_METRICS_BIND") {
        let listener = tokio::net::TcpListener::bind(&bind).await.unwrap_or_else(|e| panic!("bind {bind}: {e}"));
        eprintln!("[server] metrics on http://{bind}/metrics");
        let metrics = metrics_router(state.clone());
        tokio::spawn(async move { axum::serve(listener, metrics).await });
    }

    let cors = match &origins {
        None => {
            eprintln!("[server] OPENTRADER_ALLOWED_ORIGINS unset: any page origin may call this server");
            CorsLayer::permissive()
        }
        Some(list) => {
            let values: Vec<HeaderValue> = list.iter().filter_map(|o| o.parse().ok()).collect();
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(values))
                .allow_methods([axum::http::Method::GET, axum::http::Method::POST])
                .allow_headers([header::CONTENT_TYPE, header::HeaderName::from_static(clients::CLIENT_HEADER)])
                .expose_headers([header::HeaderName::from_static(history_room::REST_HEADER)])
        }
    };

    let app = app(state, cors, std::env::var("OPENTRADER_STATIC_DIR").ok().map(Into::into));

    let listener = tokio::net::TcpListener::bind(&bind).await.unwrap_or_else(|e| panic!("bind {bind}: {e}"));
    eprintln!("[server] listening on http://{bind}");
    // The connection's address: the visitor IP when no proxy names it.
    let serve = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>());
    tokio::select! {
        r = serve => r.expect("server"),
        _ = stop_signal() => {
            eprintln!("[server] stop signal: exiting");
            // At once, open WebSockets included: nothing is left to save.
            std::process::exit(0);
        }
    }
}

/// Answers compressed on the fly: gzip only, a brotli encoder keeps 10 to 20 MB for each answer being sent (measured
/// 23/12/2026 on answers of 200 KB and 2 MB; gzip about 0.3 MB).
fn compression() -> CompressionLayer {
    CompressionLayer::new().br(false).gzip(true)
}

/// The whole public server: the API, the sign-in and hub routes, the built frontend, behind the sign-in gate, every
/// answer counted for the metrics.
fn app(state: Shared, cors: CorsLayer, static_dir: Option<std::path::PathBuf>) -> Router {
    let mut app = api(state.clone()).layer(cors);
    // Same-origin only: the page's hub sign-in and its hub calls, with the session cookie.
    if let Some(hub) = &state.hub {
        app = app.merge(hub.router()).merge(community::router(hub));
    }
    if let Some(dir) = static_dir {
        // Hashed build assets never change under their name: cached for good.
        // `.br` / `.gz` copies made at image build are sent when accepted.
        let assets = ServiceBuilder::new()
            .layer(SetResponseHeaderLayer::overriding(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ))
            .service(ServeDir::new(dir.join("assets")).precompressed_br().precompressed_gzip());
        // The single-page app: unknown paths get its index, read again on every visit.
        let index = ServeFile::new(dir.join("index.html")).precompressed_br().precompressed_gzip();
        let rest = ServiceBuilder::new()
            .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, HeaderValue::from_static("no-cache")))
            .service(ServeDir::new(&dir).precompressed_br().precompressed_gzip().fallback(index));
        app = app.nest_service("/assets", assets).fallback_service(rest);
    }
    // Files sent already compressed are left as they are. The page reaches nothing but this server: no request to the
    // hub's origin (REQ-WEBB-020), whose calls go through `/hub/`.
    app.layer(compression())
        .layer(SetResponseHeaderLayer::if_not_present(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP)))
        .layer(middleware::from_fn_with_state(state.clone(), gate))
        .layer(middleware::from_fn_with_state(state, count))
}

/// The page's Content-Security-Policy: its requests go to this origin only (and to the page's own blob and data URLs).
const CSP: &str = "connect-src 'self' blob: data:";

/// Paths served without a session: the health check, sign-in and its return address, and who is signed in.
const OPEN_PATHS: [&str; 5] = ["/api/health", "/auth/callback", "/hub-auth/callback", "/hub-auth/start", "/hub-auth/session"];

/// The sign-in gate (REQ-WEBB-001): without a valid session, a page navigation starts sign-in and comes back to it,
/// anything else answers 401 with no data, a WebSocket upgrade included (before it is upgraded).
async fn gate(State(state): State<Shared>, mut req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if state.open_access || OPEN_PATHS.contains(&path.as_str()) {
        return next.run(req).await;
    }
    let Some(hub) = &state.hub else {
        return (StatusCode::SERVICE_UNAVAILABLE, [(header::CACHE_CONTROL, "no-store")], "sign-in is not configured").into_response();
    };
    if let Some(session) = hub.authenticate(req.headers()).await {
        req.extensions_mut().insert(session);
        return next.run(req).await;
    }
    state.metrics.refused("no_session");
    let call = path.starts_with("/api/") || path.starts_with("/hub/") || path.starts_with("/hub-auth/") || path.starts_with("/hub-stream/");
    let navigation = matches!(*req.method(), axum::http::Method::GET | axum::http::Method::HEAD) && !call;
    let mut res = if navigation {
        let target = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_else(|| "/".into());
        hub.begin(&target).await
    } else {
        (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], Json("sign in to the market data hub")).into_response()
    };
    // A cookie that no longer opens a session is cleared.
    if req.headers().contains_key(header::COOKIE) {
        if let Ok(c) = HeaderValue::from_str(&hub_auth::cleared_cookie()) {
            res.headers_mut().append(header::SET_COOKIE, c);
        }
    }
    res
}

/// Every answer, by route word and status (metrics.rs).
async fn count(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let route = metrics::route_of(req.uri().path());
    let res = next.run(req).await;
    state.metrics.answered(route, res.status().as_u16());
    res
}

/// The metrics listener: `GET /metrics` only.
fn metrics_router(state: Shared) -> Router {
    Router::new()
        .route(
            "/metrics",
            get(|State(state): State<Shared>| async move {
                let (history_bars, history_bars_max) = state.history.in_use();
                let (cache_bytes, cache_cap_bytes) = market_rest::disk_cache_usage();
                let g = metrics::Gauges {
                    clients: state.clients.count(),
                    history_bars,
                    history_bars_max,
                    cache_bytes,
                    cache_cap_bytes,
                    sessions: state.hub.as_ref().map_or(0, |h| h.count()),
                };
                ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], state.metrics.render(&g))
            }),
        )
        .with_state(state)
}

fn api(state: Shared) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/invoke/{command}", post(invoke::handle))
        .route("/api/events", get(events))
        .route("/api/poll", get(poll::handle))
        .route("/api/ticker-icon/{*encoded}", get(icon))
        .with_state(state.clone())
        .layer(compression())
        .layer(middleware::from_fn_with_state(state, front))
}

/// Longest body of a command: the 500 symbols of a watchlist take 30 KB; a scan names the symbols of an index.
const MAX_BODY: usize = 64 * 1024;
const MAX_SCAN_BODY: usize = 256 * 1024;
/// Longest wait for a body.
const BODY_WAIT: Duration = Duration::from_secs(30);

/// Before a command or a logo is worked on, its body included: the calls of its address (limits.rs), a minute and at
/// once. A call is under way until its answer, compressed, is sent.
async fn front(State(state): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut req: Request, next: Next) -> Response {
    let ip = limits::client_ip(req.headers(), Some(peer));
    match ip.and_then(|ip| ip.to_string().parse().ok()) {
        Some(ip) => req.headers_mut().insert(limits::ADDRESS, ip),
        None => req.headers_mut().remove(limits::ADDRESS),
    };
    let path = req.uri().path();
    let command = path.strip_prefix("/api/invoke/");
    if command.is_none() && !path.starts_with("/api/ticker-icon/") {
        return next.run(req).await;
    }
    let refuse = |status: StatusCode, why: &str| (status, Json(why.to_string())).into_response();
    if !ip.is_none_or(|ip| state.limits.allow(ip)) {
        state.metrics.refused("rate");
        return refuse(StatusCode::TOO_MANY_REQUESTS, "too many requests, try again in a moment");
    }
    let Some(place) = state.calls.enter(ip) else {
        state.metrics.refused("calls_in_flight");
        return refuse(StatusCode::TOO_MANY_REQUESTS, limits::TOO_MANY_CALLS);
    };
    let max = if command == Some("screener_scan") { MAX_SCAN_BODY } else { MAX_BODY };
    let (parts, body) = req.into_parts();
    let body = match tokio::time::timeout(BODY_WAIT, axum::body::to_bytes(body, max)).await {
        Ok(Ok(body)) => body,
        Ok(Err(_)) => {
            state.metrics.refused("body_size");
            return refuse(StatusCode::PAYLOAD_TOO_LARGE, "arguments too long");
        }
        Err(_) => {
            state.metrics.refused("body_timeout");
            return refuse(StatusCode::REQUEST_TIMEOUT, "arguments not received");
        }
    };
    let (parts, body) = next.run(Request::from_parts(parts, Body::from(body))).await.into_parts();
    let held = body.into_data_stream().map(move |piece| {
        let _under_way = &place;
        piece
    });
    Response::from_parts(parts, Body::from_stream(held))
}

/// SIGTERM (or Ctrl+C). In a container the server is process 1, which the
/// system spares from signals it does not handle: without this, a host
/// stopping the idle container (SIGTERM) left it running.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[derive(Deserialize)]
struct EventsQuery {
    client: String,
}

/// The live events of one client, filtered to what it subscribed.
async fn events(
    State(state): State<Shared>,
    Query(q): Query<EventsQuery>,
    headers: HeaderMap,
    session: Option<Extension<Arc<hub_auth::WebSession>>>,
    ws: WebSocketUpgrade,
) -> Response {
    if !clients::valid_id(&q.client) {
        return (StatusCode::BAD_REQUEST, "invalid client id").into_response();
    }
    if !origin_ok(&state, &headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    if state.clients.over_cap(&q.client, state.limits.max_clients) {
        state.metrics.refused("clients");
        return (StatusCode::SERVICE_UNAVAILABLE, limits::TOO_MANY_VISITORS).into_response();
    }
    let Some(place) = state.places.enter(limits::address(&headers)) else {
        state.metrics.refused("clients");
        return (StatusCode::SERVICE_UNAVAILABLE, limits::TOO_MANY_VISITORS).into_response();
    };
    // The socket closes when the visitor's session ends (REQ-WEBB-003.A1).
    let ended = session.map(|Extension(s)| s.ended());
    // Nothing is read from a visitor here (its commands are HTTP calls): by default the library holds messages of 64 MB,
    // and 128 KB of buffer for each connection.
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
        .read_buffer_size(MAX_WS_MESSAGE)
        .on_upgrade(move |socket| run_events(state, q.client, socket, place, ended))
}

/// Longest WebSocket message taken from a visitor, bytes.
const MAX_WS_MESSAGE: usize = 4096;

/// `_place`: the address's, held while the connection is open.
async fn run_events(state: Shared, client: String, mut socket: WebSocket, _place: limits::Place, ended: Option<tokio::sync::watch::Receiver<bool>>) {
    let subs = state.clients.connect(&client);
    let mut rx = state.host.subscribe();
    // Without a session to follow (open access), one that never ends.
    let (_never, idle) = tokio::sync::watch::channel(false);
    let mut ended = ended.unwrap_or(idle);
    loop {
        tokio::select! {
            changed = ended.changed() => {
                if changed.is_err() || *ended.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            ev = rx.recv() => match ev {
                Ok(ev) => {
                    if subs.locked().wants(&client, &ev) && socket.send(Message::Text(ev.text.clone().into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Lagged(n)) => eprintln!("[server] client {client} missed {n} events"),
                Err(RecvError::Closed) => break,
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(e)) => {
                    // A message over MAX_WS_MESSAGE (REQ-WEBB-011).
                    let e = e.to_string();
                    if e.contains("too long") || e.contains("Space limit") || e.contains("too big") {
                        state.metrics.refused("ws_message");
                    }
                    break;
                }
                Some(Ok(_)) => {}
            },
        }
    }
    client_gone(&state, &client, &subs).await;
}

/// Browsers send no CORS preflight for a WebSocket or a GET: the page origin,
/// when the server is limited to some, is checked here. A page of another site
/// always sends its `Origin`; a same-site GET has none.
pub(crate) fn origin_ok(state: &Shared, headers: &HeaderMap) -> bool {
    let Some(list) = &state.origins else { return true };
    match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        None => true,
        Some(origin) => list.iter().any(|o| o == origin),
    }
}

/// A connection of the client closed (WebSocket or poll session). When it was
/// its last: drop its subscriptions and screener panels.
pub(crate) async fn client_gone(state: &Shared, client: &str, subs: &Arc<std::sync::Mutex<clients::Subs>>) {
    if let Some(gone) = state.clients.disconnect(client, subs) {
        let _ = state.live.tx.send(SubscribeMsg::DropOwner { owner: client.to_string() }).await;
        for owner in gone.screener_owners {
            state.screener.close(&owner);
        }
    }
}

/// A ticker logo by its encoded gateway URL (see `market_rest::fetch_icon`).
async fn icon(State(state): State<Shared>, Path(encoded): Path<String>) -> Response {
    match state.provider.icon(&encoded).await {
        Ok((bytes, content_type)) => (
            [(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "public, max-age=86400".into())],
            bytes,
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

/// The server on a local port, without a gateway token: a call that would ask the gateway answers its error.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub fn state() -> AppState {
        std::env::remove_var("OPENTRADER_GATEWAY_TOKEN");
        AppState {
            provider: provider::build(),
            live: WsHandle { tx: tokio::sync::mpsc::channel(64).0 },
            screener: Default::default(),
            host: Arc::new(ServerHost::new()),
            clients: Default::default(),
            origins: None,
            polls: Default::default(),
            limits: limits::Limits::new(0, 1, 0, 0),
            calls: limits::PerAddress::new(0),
            places: limits::PerAddress::new(0),
            history: history_room::HistoryRoom::new(0),
            scans: history_room::HistoryRoom::new(SCANS),
            hub: None,
            market: None,
            india: Default::default(),
            metrics: Default::default(),
            health: Default::default(),
            open_access: true,
        }
    }

    pub async fn serve(state: AppState) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = api(Arc::new(state));
        tokio::spawn(async move { axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await });
        address
    }

    /// The whole answer to `request` (its head and body, the connection closed after it).
    pub async fn ask(address: SocketAddr, request: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut tcp = tokio::net::TcpStream::connect(address).await.unwrap();
        tcp.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        let _ = tcp.read_to_end(&mut answer).await;
        String::from_utf8_lossy(&answer).to_string()
    }

    pub fn get_request(path: &str, more: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n{more}\r\n")
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use opentrader_core::net::connect_ws;

    fn events_url(address: SocketAddr, client: &str) -> String {
        format!("ws://{address}/api/events?client={client}")
    }

    #[tokio::test]
    async fn an_address_opens_a_bounded_number_of_connections() {
        let address = serve(AppState { places: limits::PerAddress::new(2), ..state() }).await;
        let first = connect_ws(&events_url(address, "a")).await.unwrap();
        // A second connection of the same client counts too.
        let _second = connect_ws(&events_url(address, "a")).await.unwrap();
        assert!(connect_ws(&events_url(address, "a")).await.is_err());
        let poll = |client: &str| ask(address, get_request(&format!("/api/poll?client={client}&wait=0"), ""));
        let refused = poll("b").await;
        assert!(refused.starts_with("HTTP/1.1 503") && refused.contains(limits::TOO_MANY_VISITORS), "{refused}");
        // The visitor behind another address of the proxy.
        let other = ask(address, get_request("/api/poll?client=c&wait=0", "CF-Connecting-IP: 203.0.113.5\r\n")).await;
        assert!(other.starts_with("HTTP/1.1 200"), "{other}");
        // A closed connection gives its place back.
        drop(first);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(poll("b").await.starts_with("HTTP/1.1 200"));
    }

    #[tokio::test]
    async fn a_large_message_of_a_visitor_ends_its_connection() {
        use futures_util::SinkExt;
        let address = serve(state()).await;
        let mut ws = connect_ws(&events_url(address, "a")).await.unwrap();
        ws.send("x".repeat(100_000).into()).await.unwrap();
        let end = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(Ok(m)) = ws.next().await {
                if m.is_close() {
                    break;
                }
            }
        });
        assert!(end.await.is_ok(), "the message was taken");
    }

    fn post_request(command: &str, length: usize, body: &str) -> String {
        format!("POST /api/invoke/{command} HTTP/1.1\r\nHost: test\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}")
    }

    #[tokio::test]
    async fn a_command_is_counted_before_its_body_is_read() {
        let address = serve(AppState { limits: limits::Limits::new(1, 1, 0, 0), ..state() }).await;
        assert!(ask(address, post_request("server_clock", 2, "{}")).await.starts_with("HTTP/1.1 200"));
        // Its body never comes: refused at once all the same.
        let late = tokio::time::timeout(Duration::from_secs(5), ask(address, post_request("server_clock", 1000, "")));
        assert!(late.await.unwrap().starts_with("HTTP/1.1 429"));
        // The logos count too.
        assert!(ask(address, get_request("/api/ticker-icon/x", "")).await.starts_with("HTTP/1.1 429"));
        assert!(!ask(address, get_request("/api/health", "")).await.starts_with("HTTP/1.1 429"), "the health check is not counted");
    }

    #[tokio::test]
    async fn a_body_has_a_longest_length() {
        let address = serve(state()).await;
        let status = |command: &'static str, length: usize| async move {
            let body = format!("{{{}", " ".repeat(length - 1));
            ask(address, post_request(command, length, &body)).await[9..12].to_string()
        };
        assert_eq!(status("get_ticker_info", MAX_BODY + 1).await, "413");
        assert_eq!(status("get_ticker_info", MAX_BODY).await, "400", "read, and no JSON");
        assert_eq!(status("screener_scan", MAX_BODY + 1).await, "400");
        assert_eq!(status("screener_scan", MAX_SCAN_BODY + 1).await, "413");
    }

    #[tokio::test]
    async fn an_address_has_a_bounded_number_of_calls_under_way() {
        use tokio::io::AsyncWriteExt;
        let calls = limits::PerAddress::new(1);
        let address = serve(AppState { calls, ..state() }).await;
        // One whose body is awaited is under way.
        let mut slow = tokio::net::TcpStream::connect(address).await.unwrap();
        slow.write_all(post_request("server_clock", 2, "").as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let busy = ask(address, post_request("server_clock", 2, "{}")).await;
        assert!(busy.starts_with("HTTP/1.1 429") && busy.contains("(RATE_LIMITED)"), "{busy}");
        drop(slow);
        tokio::time::sleep(Duration::from_millis(200)).await;
        for _ in 0..3 {
            assert!(ask(address, post_request("server_clock", 2, "{}")).await.starts_with("HTTP/1.1 200"), "given back once sent");
        }
    }

    #[tokio::test]
    async fn answers_are_compressed_with_gzip() {
        let address = serve(state()).await;
        let body = r#"{"symbol":"NASDAQ:AAPL"}"#;
        let ask_with = |accept: &str| {
            ask(address, format!("POST /api/invoke/get_symbol_session HTTP/1.1\r\nHost: test\r\nConnection: close\r\nAccept-Encoding: {accept}\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
        };
        assert!(ask_with("gzip, deflate, br, zstd").await.contains("content-encoding: gzip"));
        assert!(!ask_with("br").await.contains("content-encoding"));
    }

    #[tokio::test]
    async fn one_poll_of_a_session_waits_at_a_time() {
        let address = serve(state()).await;
        assert!(ask(address, get_request("/api/poll?client=a&wait=0", "")).await.ends_with("[]"));
        let waiting = tokio::spawn(ask(address, get_request("/api/poll?client=a", "")));
        tokio::time::sleep(Duration::from_millis(200)).await;
        let second = tokio::time::timeout(Duration::from_secs(2), ask(address, get_request("/api/poll?client=a", ""))).await;
        assert!(second.expect("the second poll waits too").ends_with("[]"));
        assert!(!waiting.is_finished());
        waiting.abort();
    }
}
