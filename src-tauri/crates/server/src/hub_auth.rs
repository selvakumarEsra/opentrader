/*
 * The browser version's sign-in to the owner's market data hub (WEBB-DOC REQ-WEBB-001 to 003, REQ-WEBB-020;
 * specs/hub-sign-in.md REQ-HSI-009): this server is the hub's public client `opentrader-web`. It signs the visitor in
 * through the hub portal's browser OAuth flow, keeps the hub tokens here, and ties them to the browser by a sealed,
 * opaque session cookie that is not a hub token. The page never holds a hub token: it calls the hub through
 * `/hub/…`, and this server attaches the session's access token.
 *
 *   GET  /hub-auth/start      new `state` + PKCE verifier, redirect to the hub's authorize URL (`?return=/path`)
 *   GET  /auth/callback       the hub's answer (also `/hub-auth/callback`): checked, redeemed, session cookie set
 *   GET  /hub-auth/session    who is signed in and the granted scopes (no token)
 *   POST /hub-auth/sign-out   revoked at the hub, session deleted, cookie cleared
 *   ANY  /hub/<path>          the hub's `<path>` with the session's token (401 without a session)
 *   GET  /hub-stream/rt       the hub's real-time stream, authenticated here (hub_stream.rs, specs/hub-live-stream.md)
 *
 * Every other route of the server is behind the sign-in gate (main.rs `gate`, `HubAuth::authenticate`): a page
 * navigation without a session starts sign-in, a call answers 401.
 *
 * A session is re-checked with the hub's user-info endpoint at least every 5 minutes while it is used (its access
 * token refreshed first when due); a 401 there, a refresh refused with `invalid_grant` or a grant without `web` ends
 * it. With the hub unreachable it keeps working until its re-checks have failed for 15 minutes in a row. It also ends
 * after 12 hours without use or 7 days after sign-in (the portal's web-session lifetimes, REQ-PRT-005). An ended
 * session closes its open `/api/events` sockets.
 *
 * Configuration (environment), as the hub's deploy sets it (deploy/docker-compose.opentrader-web.prod.yml there):
 *   OPENTRADER_HUB_URL          the hub's public origin; unset = no hub sign-in (and the server serves nothing)
 *   OPENTRADER_OAUTH_CLIENT_ID  default `opentrader-web`
 *   OPENTRADER_PUBLIC_URL       this server's public origin; the redirect URI is `<it>/auth/callback`, the one the
 *                               hub operator registers (REQ-ASI-003)
 *   OPENTRADER_SESSION_KEY      seals the session cookie; at least 32 bytes
 *
 * Sessions live in memory: a restart signs visitors out.
 */
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use opentrader_core::hub_oauth::{self, Grant, GrantError, Metadata, OAuthError, UserInfo, MISMATCH, NOT_COMPLETED, NO_WEB_SCOPE, SESSION_ENDED};
use opentrader_core::net::SharedClient;
use opentrader_core::sync::LockExt;
use reqwest::RequestBuilder;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

pub const COOKIE: &str = "ot_hub_session";
/// The scopes the server asks for (REQ-WEBB-002.A1); the hub adds `rest:read` to every app grant.
pub const SCOPES: &str = "web sync:rw community:rw stream:rt";
/// The shortest session key (REQ-WEBB-016).
pub const MIN_KEY: usize = 32;
/// An unanswered sign-in is forgotten after this.
const PENDING_FOR: Duration = Duration::from_secs(600);
/// Sign-ins started and not answered, at most (older ones go first).
const MAX_PENDING: usize = 10_000;
/// The longest return target kept for a sign-in.
const MAX_RETURN: usize = 2048;
/// The hub paths the page may reach through `/hub/`.
const HUB_PATHS: [&str; 5] = ["market/v1/", "v1/", "app/v1/", "community/", "oauth/userinfo"];

/// The page's request headers a relayed hub call carries: its body's type, and the cached copy's ETag so the hub can
/// answer `304` (the India screener state, REQ-ISR-012).
static PASSED_TO_HUB: [header::HeaderName; 2] = [header::CONTENT_TYPE, header::IF_NONE_MATCH];

/// The hub's answer headers passed to the page: the body's type; a refusal's wait (429, 503), which account sync and
/// the usage events wait for (ASYNC-DOC REQ-ASYNC-014, REQ-USEC-006.A3); the ETag the page's next `If-None-Match`
/// sends; and the hub's clock, `X-Server-Time`, which the page's clock follows (REQ-INHUB, the Market API).
static PASSED_TO_PAGE: [header::HeaderName; 4] =
    [header::CONTENT_TYPE, header::RETRY_AFTER, header::ETAG, header::HeaderName::from_static("x-server-time")];

/// How long sessions live and how often they are re-checked (REQ-WEBB-003); shorter in the tests.
#[derive(Clone, Copy, Debug)]
pub struct Lifetimes {
    pub recheck: Duration,
    pub idle: Duration,
    pub max: Duration,
    /// Re-checks failing for the network this long in a row end the session.
    pub unreachable: Duration,
}

impl Default for Lifetimes {
    fn default() -> Self {
        Self {
            recheck: Duration::from_secs(5 * 60),
            idle: Duration::from_secs(12 * 3600),
            max: Duration::from_secs(7 * 24 * 3600),
            unreachable: Duration::from_secs(15 * 60),
        }
    }
}

pub struct WebSession {
    grant: Grant,
    user: UserInfo,
    scope: Mutex<String>,
    created: Instant,
    used: Mutex<Instant>,
    checked: Mutex<Instant>,
    /// Since when the re-checks fail for the network.
    failing: Mutex<Option<Instant>>,
    /// One re-check at a time.
    checking: tokio::sync::Mutex<()>,
    /// true once the session ended: its event sockets close.
    ended: tokio::sync::watch::Sender<bool>,
}

impl WebSession {
    /// Told when the session ends (its `/api/events` sockets close then).
    pub fn ended(&self) -> tokio::sync::watch::Receiver<bool> {
        self.ended.subscribe()
    }

    /// The hub account of the session (its `sub`, else its email): what the hub's per-account answers are kept under
    /// (the India screener state, REQ-WEBB-023).
    pub fn account(&self) -> &str {
        if self.user.sub.is_empty() { &self.user.email } else { &self.user.sub }
    }

    /// The hub granted the session `scope` (REQ-HSI-006), e.g. `stream:rt` for the real-time stream (hub_stream.rs,
    /// REQ-WEBB-020.A3).
    pub fn has_scope(&self, scope: &str) -> bool {
        hub_oauth::has_scope(&self.scope.locked(), scope)
    }
}

/// Why a hub request for the visitor was not made or answered.
#[derive(Debug)]
pub enum SendError {
    /// No valid session cookie.
    NoSession,
    /// The hub ended the session; it is deleted here.
    Ended,
    Unreachable,
}

pub struct HubAuth {
    hub: String,
    client_id: String,
    redirect: String,
    key: Vec<u8>,
    life: Lifetimes,
    /// Page origins allowed to post here (`OPENTRADER_ALLOWED_ORIGINS`); None = any.
    origins: Option<Vec<String>>,
    meta: tokio::sync::Mutex<Option<Metadata>>,
    /// state → (verifier, started, return target)
    pending: Mutex<HashMap<String, (String, Instant, String)>>,
    sessions: Mutex<HashMap<String, Arc<WebSession>>>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct View {
    signed_in: bool,
    /// The hub's id of the user (`sub`), for account sync's state (ASYNC-DOC).
    user_id: Option<String>,
    email: Option<String>,
    name: Option<String>,
    scopes: Vec<String>,
}

/// HMAC-SHA256 (RFC 2104) of `msg` under `key`.
fn hmac(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let pad = |b: u8| k.iter().map(|x| x ^ b).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Compared in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A return target of this origin: a path, never `//host`, a scheme or a backslash; else `/` (REQ-WEBB-002.A4).
pub fn local_target(t: &str) -> String {
    let ok = t.starts_with('/') && !t.starts_with("//") && !t.contains('\\') && !t.contains("/\t") && t.len() <= MAX_RETURN
        && !t.chars().any(char::is_control);
    if ok { t.to_string() } else { "/".to_string() }
}

impl HubAuth {
    pub fn new(hub: &str, client_id: &str, public_url: &str, origins: Option<Vec<String>>, key: &[u8], life: Lifetimes) -> Arc<Self> {
        Arc::new(Self {
            hub: hub.trim().trim_end_matches('/').to_string(),
            client_id: client_id.to_string(),
            redirect: format!("{}/auth/callback", public_url.trim().trim_end_matches('/')),
            key: key.to_vec(),
            life,
            origins,
            meta: tokio::sync::Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    /// From the environment; None (with a log line) when the hub, this server's public origin or a long enough
    /// session key is not set.
    pub fn from_env(origins: Option<Vec<String>>) -> Option<Arc<Self>> {
        let hub = std::env::var("OPENTRADER_HUB_URL").ok().filter(|v| !v.trim().is_empty())?;
        let Some(public) = std::env::var("OPENTRADER_PUBLIC_URL").ok().filter(|v| !v.trim().is_empty()) else {
            eprintln!("[server] OPENTRADER_HUB_URL is set but OPENTRADER_PUBLIC_URL is not: no hub sign-in");
            return None;
        };
        let key = std::env::var("OPENTRADER_SESSION_KEY").unwrap_or_default();
        if key.len() < MIN_KEY {
            eprintln!("[server] OPENTRADER_SESSION_KEY is missing or shorter than {MIN_KEY} bytes: no hub sign-in");
            return None;
        }
        let client = std::env::var("OPENTRADER_OAUTH_CLIENT_ID").unwrap_or_else(|_| hub_oauth::WEB_CLIENT.into());
        Some(Self::new(&hub, &client, &public, origins, key.as_bytes(), Lifetimes::default()))
    }

    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/hub-auth/start", get(start))
            .route("/auth/callback", get(callback))
            .route("/hub-auth/callback", get(callback))
            .route("/hub-auth/session", get(session_view))
            .route("/hub-auth/sign-out", post(sign_out))
            .route("/hub/{*path}", any(proxy))
            .route("/hub-stream/rt", get(crate::hub_stream::stream))
            .with_state(self.clone())
    }

    async fn metadata(&self) -> Result<Metadata, hub_oauth::OAuthError> {
        let mut m = self.meta.lock().await;
        if let Some(m) = &*m {
            return Ok(m.clone());
        }
        let fresh = hub_oauth::metadata(&self.hub).await?;
        *m = Some(fresh.clone());
        Ok(fresh)
    }

    pub(crate) fn origin_ok(&self, headers: &HeaderMap) -> bool {
        let Some(list) = &self.origins else { return true };
        match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            None => true,
            Some(o) => list.iter().any(|x| x == o),
        }
    }

    /// The cookie value of session `id`: the id and its seal.
    fn seal(&self, id: &str) -> String {
        format!("{id}.{}", hex(&hmac(&self.key, id.as_bytes())))
    }

    /// The session id of a cookie value whose seal verifies (REQ-WEBB-001.A4).
    fn unseal<'a>(&self, value: &'a str) -> Option<&'a str> {
        let (id, sig) = value.rsplit_once('.')?;
        same(hex(&hmac(&self.key, id.as_bytes())).as_bytes(), sig.as_bytes()).then_some(id)
    }

    /// The visitor's session from the cookie, within its lifetimes; no re-check (see `authenticate`).
    pub fn session(&self, headers: &HeaderMap) -> Option<Arc<WebSession>> {
        let value = cookie_of(headers)?;
        let id = self.unseal(&value)?;
        let s = self.sessions.locked().get(id).cloned()?;
        let now = Instant::now();
        if now.duration_since(*s.used.locked()) >= self.life.idle || now.duration_since(s.created) >= self.life.max {
            self.end(&s);
            return None;
        }
        *s.used.locked() = now;
        Some(s)
    }

    /// The visitor's session, re-checked with the hub when due (REQ-WEBB-003): None when there is none or it ended.
    pub async fn authenticate(&self, headers: &HeaderMap) -> Option<Arc<WebSession>> {
        let s = self.session(headers)?;
        if s.checked.locked().elapsed() < self.life.recheck {
            return Some(s);
        }
        let keep = {
            let _one = s.checking.lock().await;
            if s.checked.locked().elapsed() < self.life.recheck {
                !*s.ended.borrow()
            } else {
                match self.recheck(&s).await {
                    Check::Valid => {
                        *s.checked.locked() = Instant::now();
                        *s.failing.locked() = None;
                        true
                    }
                    Check::Ended => false,
                    Check::Unreachable => {
                        let since = *s.failing.locked().get_or_insert_with(Instant::now);
                        *s.checked.locked() = Instant::now();
                        since.elapsed() < self.life.unreachable
                    }
                }
            }
        };
        if !keep {
            self.end(&s);
            return None;
        }
        Some(s)
    }

    async fn recheck(&self, s: &WebSession) -> Check {
        let access = match s.grant.access().await {
            Ok(t) => t,
            Err(GrantError::Ended) => return Check::Ended,
            Err(GrantError::Network) => return Check::Unreachable,
        };
        match hub_oauth::userinfo(&self.hub, &access).await {
            // An admin who took `web` away ends the session too.
            Ok(u) if !u.scopes.is_empty() && !u.scopes.iter().any(|x| x == "web") => Check::Ended,
            Ok(_) => Check::Valid,
            Err(OAuthError::Hub(status)) if status == "401" || status == "403" => Check::Ended,
            Err(_) => Check::Unreachable,
        }
    }

    /// Ends a session here: no more hub calls with its tokens, its sockets close.
    fn end(&self, s: &Arc<WebSession>) {
        self.sessions.locked().retain(|_, x| !Arc::ptr_eq(x, s));
        s.ended.send_replace(true);
    }

    /// Signed-in sessions held (for the metrics).
    pub fn count(&self) -> usize {
        self.sessions.locked().len()
    }

    /// The visitor's hub access token (refreshed first when due), for a route of this server that calls the hub.
    pub async fn bearer(&self, headers: &HeaderMap) -> Option<String> {
        let s = self.session(headers)?;
        match s.grant.access().await {
            Ok(t) => Some(t),
            Err(_) => {
                self.end(&s);
                None
            }
        }
    }

    /// A hub request for the visitor with the session's token: refreshed first when due, one refresh and one retry
    /// on a `401` (REQ-HSI-005), one refresh at a time per session.
    pub async fn send(&self, headers: &HeaderMap, build: impl Fn(&str) -> RequestBuilder) -> Result<reqwest::Response, SendError> {
        let s = self.session(headers).ok_or(SendError::NoSession)?;
        match s.grant.send(&build).await {
            Ok(r) => r.map_err(|_| SendError::Unreachable),
            Err(GrantError::Ended) => {
                self.end(&s);
                Err(SendError::Ended)
            }
            Err(GrantError::Network) => Err(SendError::Unreachable),
        }
    }

    pub fn hub_url(&self) -> &str {
        &self.hub
    }

    fn prune(&self) {
        let now = Instant::now();
        let mut p = self.pending.locked();
        p.retain(|_, (_, at, _)| now.duration_since(*at) < PENDING_FOR);
        while p.len() >= MAX_PENDING {
            let oldest = p.iter().min_by_key(|(_, (_, at, _))| *at).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => p.remove(&k),
                None => break,
            };
        }
        drop(p);
        let ended: Vec<Arc<WebSession>> = self
            .sessions
            .locked()
            .values()
            .filter(|s| now.duration_since(*s.used.locked()) >= self.life.idle || now.duration_since(s.created) >= self.life.max)
            .cloned()
            .collect();
        for s in ended {
            self.end(&s);
        }
    }

    /// A new sign-in that returns to `target` (a path of this origin): a redirect to the hub's authorize URL with its
    /// own `state` and verifier, so a second click starts over (REQ-WEBB-002, REQ-HSI-009).
    pub async fn begin(&self, target: &str) -> Response {
        let m = match self.metadata().await {
            Ok(m) => m,
            Err(_) => return page(StatusCode::BAD_GATEWAY, "The market data hub cannot be reached. Try again in a moment.", true),
        };
        self.prune();
        let p = hub_oauth::pkce();
        let url = hub_oauth::authorize_url(&m, &self.client_id, &self.redirect, SCOPES, &p);
        self.pending.locked().insert(p.state.clone(), (p.verifier.clone(), Instant::now(), local_target(target)));
        redirect(&url, None)
    }
}

enum Check {
    Valid,
    Ended,
    Unreachable,
}

fn cookie_of(headers: &HeaderMap) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == COOKIE && !v.is_empty()).then(|| v.to_string())
    })
}

/// Not readable by page scripts, sent only over HTTPS, `SameSite=Lax`; a browser session cookie: the server's
/// lifetimes end the session (REQ-WEBB-002.A3).
fn session_cookie(value: &str) -> String {
    format!("{COOKIE}={value}; Path=/; HttpOnly; Secure; SameSite=Lax")
}

pub fn cleared_cookie() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=0")
}

/// A short page for the end of a sign-in that did not lead back into the app; `again` offers to sign in again.
fn page(status: StatusCode, message: &str, again: bool) -> Response {
    let link = if again { "<a href=\"/hub-auth/start\">Sign in again</a>" } else { "<a href=\"/hub-auth/start\">Sign in with another account</a>" };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>OpenTrader</title><style>body{{font:15px system-ui,sans-serif;\
         background:#131722;color:#d1d4dc;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}\
         main{{max-width:420px;padding:32px;background:#1e222d;border-radius:8px}}a{{color:#2962ff}}</style></head>\
         <body><main><p>{message}</p><p>{link}</p></main></body></html>"
    );
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

fn redirect(to: &str, cookie: Option<String>) -> Response {
    let mut r = (StatusCode::FOUND, [(header::LOCATION, to.to_string()), (header::CACHE_CONTROL, "no-store".to_string())]).into_response();
    if let Some(c) = cookie.and_then(|c| HeaderValue::from_str(&c).ok()) {
        r.headers_mut().insert(header::SET_COOKIE, c);
    }
    r
}

async fn start(State(h): State<Arc<HubAuth>>, Query(q): Query<HashMap<String, String>>) -> Response {
    h.begin(q.get("return").map(String::as_str).unwrap_or("/")).await
}

async fn callback(State(h): State<Arc<HubAuth>>, Query(q): Query<HashMap<String, String>>) -> Response {
    // The state is used once: an unknown, old or replayed one is refused before anything is sent (REQ-WEBB-002.A2).
    let state = q.get("state").cloned().unwrap_or_default();
    let Some((verifier, at, target)) = h.pending.locked().remove(&state) else {
        return page(StatusCode::BAD_REQUEST, MISMATCH, true);
    };
    if at.elapsed() >= PENDING_FOR {
        return page(StatusCode::BAD_REQUEST, MISMATCH, true);
    }
    match q.get("error").map(String::as_str) {
        Some("access_denied") => return page(StatusCode::FORBIDDEN, "Sign-in was declined at the market data hub.", true),
        Some(_) => return page(StatusCode::BAD_REQUEST, NOT_COMPLETED, true),
        None => {}
    }
    let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
        return page(StatusCode::BAD_REQUEST, NOT_COMPLETED, true);
    };
    let m = match h.metadata().await {
        Ok(m) => m,
        Err(_) => return page(StatusCode::BAD_GATEWAY, NOT_COMPLETED, true),
    };
    let tokens = match hub_oauth::redeem(&m, &h.client_id, code, &verifier, &h.redirect).await {
        Ok(t) => t,
        Err(_) => return page(StatusCode::BAD_GATEWAY, NOT_COMPLETED, true),
    };
    let scope = tokens.scope.clone();
    let grant = Grant::new(&m, &h.client_id, tokens, Box::new(|_| {}));
    // Without the admin-granted `web` scope: the grant ends at once, no session (REQ-WEBB-002.A5).
    if !hub_oauth::has_scope(&scope, "web") {
        let _ = grant.revoke().await;
        return page(StatusCode::FORBIDDEN, NO_WEB_SCOPE, false);
    }
    let access = grant.tokens().await.access;
    let user = hub_oauth::userinfo(&h.hub, &access).await.unwrap_or_default();
    let id = hub_oauth::opaque_id();
    let now = Instant::now();
    let session = Arc::new(WebSession {
        grant,
        user,
        scope: Mutex::new(scope),
        created: now,
        used: Mutex::new(now),
        checked: Mutex::new(now),
        failing: Mutex::new(None),
        checking: tokio::sync::Mutex::new(()),
        ended: tokio::sync::watch::channel(false).0,
    });
    h.sessions.locked().insert(id.clone(), session);
    redirect(&target, Some(session_cookie(&h.seal(&id))))
}

fn view_of(s: Option<&WebSession>) -> View {
    match s {
        None => View::default(),
        Some(s) => View {
            signed_in: true,
            user_id: Some(s.user.sub.clone()).filter(|u| !u.is_empty()),
            email: Some(s.user.email.clone()).filter(|e| !e.is_empty()),
            name: Some(s.user.name.clone()).filter(|n| !n.is_empty()),
            scopes: s.scope.locked().split_whitespace().map(str::to_string).collect(),
        },
    }
}

async fn session_view(State(h): State<Arc<HubAuth>>, headers: HeaderMap) -> Response {
    let s = h.session(&headers);
    ([(header::CACHE_CONTROL, "no-store")], Json(view_of(s.as_deref()))).into_response()
}

/// Revoked at the hub, ended here, cookie cleared (REQ-WEBB-003.A3, REQ-HSI-009.A6).
async fn sign_out(State(h): State<Arc<HubAuth>>, headers: HeaderMap) -> Response {
    if !h.origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    if let Some(s) = h.session(&headers) {
        h.end(&s);
        let _ = tokio::time::timeout(Duration::from_secs(5), s.grant.revoke()).await;
    }
    let mut r = Json(View::default()).into_response();
    if let Ok(c) = HeaderValue::from_str(&cleared_cookie()) {
        r.headers_mut().insert(header::SET_COOKIE, c);
    }
    r
}

fn hub_error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(serde_json::json!({"error": {"code": code, "message": message}}))).into_response()
}

/// The page's hub call: the session's token attached here, never sent back (REQ-WEBB-020, REQ-HSI-009.A2, A5).
async fn proxy(State(h): State<Arc<HubAuth>>, Path(path): Path<String>, method: Method, headers: HeaderMap, Query(q): Query<Vec<(String, String)>>, body: Bytes) -> Response {
    if !h.origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    if !HUB_PATHS.iter().any(|p| path.starts_with(p) || path == p.trim_end_matches('/')) || path.contains("..") {
        return hub_error(StatusCode::NOT_FOUND, "not_found", "not a hub path");
    }
    let url = format!("{}/{path}", h.hub);
    let passed: Vec<(header::HeaderName, HeaderValue)> =
        PASSED_TO_HUB.iter().filter_map(|n| headers.get(n).map(|v| (n.clone(), v.clone()))).collect();
    let sent = h
        .send(&headers, |t| {
            let mut b = CLIENT.get().request(method.clone(), &url).query(&q).bearer_auth(t).body(body.clone());
            for (n, v) in &passed {
                b = b.header(n, v);
            }
            b
        })
        .await;
    let resp = match sent {
        Ok(r) => r,
        Err(SendError::NoSession) => return hub_error(StatusCode::UNAUTHORIZED, "missing_session", "sign in to the market data hub"),
        Err(SendError::Ended) => {
            let mut r = hub_error(StatusCode::UNAUTHORIZED, "session_ended", SESSION_ENDED);
            if let Ok(c) = HeaderValue::from_str(&cleared_cookie()) {
                r.headers_mut().insert(header::SET_COOKIE, c);
            }
            return r;
        }
        Err(SendError::Unreachable) => return hub_error(StatusCode::BAD_GATEWAY, "unreachable", "hub not reachable"),
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let kept: Vec<(header::HeaderName, HeaderValue)> =
        PASSED_TO_PAGE.iter().filter_map(|n| resp.headers().get(n).map(|v| (n.clone(), v.clone()))).collect();
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(_) => return hub_error(StatusCode::BAD_GATEWAY, "unreachable", "hub not reachable"),
    };
    let mut r = Response::new(Body::from(bytes));
    *r.status_mut() = status;
    for (n, v) in kept {
        r.headers_mut().insert(n, v);
    }
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    pub const KEY: &[u8] = b"a session key of the tests, 32 bytes or more";

    use crate::test_hub::stub_hub;

    /// This server's hub routes on this computer, and a browser that does not follow redirects.
    async fn web(hub: &str) -> (String, Arc<HubAuth>, reqwest::Client) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let auth = HubAuth::new(hub, "opentrader-web", "https://app.hub.example", None, KEY, Lifetimes::default());
        let app = auth.router();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (origin, auth, reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap())
    }

    fn param(url: &str, k: &str) -> String {
        reqwest::Url::parse(url).unwrap().query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default()
    }

    async fn start_url(origin: &str, b: &reqwest::Client) -> String {
        let r = b.get(format!("{origin}/hub-auth/start")).send().await.unwrap();
        assert_eq!(r.status(), 302);
        r.headers()["location"].to_str().unwrap().to_string()
    }

    /// Signs in; the session cookie (`name=value`).
    async fn sign_in(origin: &str, b: &reqwest::Client) -> String {
        let url = start_url(origin, b).await;
        let r = b.get(format!("{origin}/auth/callback?code=c&state={}", param(&url, "state"))).send().await.unwrap();
        assert_eq!(r.status(), 302);
        let c = r.headers()["set-cookie"].to_str().unwrap();
        c.split(';').next().unwrap().to_string()
    }

    // specs/hub-sign-in.md REQ-HSI-009.A1, REQ-HSI-004.A3
    #[tokio::test]
    async fn signs_in_through_the_web_server() {
        let (hub, stub) = stub_hub("rest:read sync:rw community:rw web").await;
        let (origin, _auth, b) = web(&hub).await;
        let url = start_url(&origin, &b).await;
        assert!(url.starts_with(&format!("{hub}/oauth/authorize?")));
        assert_eq!(param(&url, "client_id"), "opentrader-web");
        assert!(param(&url, "scope").split(' ').any(|s| s == "web"));
        assert_eq!(param(&url, "redirect_uri"), "https://app.hub.example/auth/callback");
        let r = b.get(format!("{origin}/auth/callback?code=thecode&state={}", param(&url, "state"))).send().await.unwrap();
        assert_eq!(r.status(), 302);
        assert_eq!(r.headers()["location"], "/");
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        for part in ["HttpOnly", "Secure", "SameSite=Lax"] {
            assert!(set.contains(part), "{set}");
        }
        assert!(!set.contains("mdh_"), "the cookie is not a hub token: {set}");
        let f = stub.forms.locked()[0].clone();
        assert_eq!((f["code"].as_str(), f["redirect_uri"].as_str(), f["client_id"].as_str()), ("thecode", "https://app.hub.example/auth/callback", "opentrader-web"));
        let cookie = set.split(';').next().unwrap().to_string();
        let v = b.get(format!("{origin}/hub-auth/session")).header("cookie", &cookie).send().await.unwrap().text().await.unwrap();
        assert!(v.contains("\"signedIn\":true") && v.contains("asha@example.com"), "{v}");
        assert!(!v.contains("mdh_"), "no token in any answer: {v}");
    }

    // REQ-HSI-009.A2, A5
    #[tokio::test]
    async fn the_page_reaches_the_hub_through_the_server() {
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, _auth, b) = web(&hub).await;
        let r = b.get(format!("{origin}/hub/market/v1/bars/NSE:RELIANCE?tf=1d")).send().await.unwrap();
        assert_eq!(r.status(), 401);
        assert!(stub.market_auth.locked().is_empty(), "nothing sent to the hub without a session");
        let r = b.get(format!("{origin}/hub/market/v1/bars/NSE:RELIANCE?tf=1d")).header("cookie", "ot_hub_session=forged").send().await.unwrap();
        assert_eq!(r.status(), 401);
        let cookie = sign_in(&origin, &b).await;
        let r = b.get(format!("{origin}/hub/market/v1/bars/NSE:RELIANCE?tf=1d")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let body = r.text().await.unwrap();
        assert!(!body.contains("mdh_"));
        assert_eq!(*stub.market_auth.locked(), ["Bearer mdh_live_access0"]);
        // not a hub data path
        let r = b.get(format!("{origin}/hub/oauth/token")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 404);
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-014.A4: the company page's two owner-only reads go to the hub with the
    // visitor's session token, and the hub's answer, a 404 included, comes back unchanged.
    #[tokio::test]
    async fn fundamentals_reach_the_hub_with_the_visitors_token() {
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, _auth, b) = web(&hub).await;
        let company = format!("{origin}/hub/v1/listings/NSE%3AABB/fundamentals/company");
        let r = b.get(&company).send().await.unwrap();
        assert_eq!(r.status(), 401);
        assert!(stub.fundamentals.locked().is_empty(), "nothing sent to the hub without a session");
        let cookie = sign_in(&origin, &b).await;
        let r = b.get(&company).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let v: serde_json::Value = r.json().await.unwrap();
        assert_eq!(v["companies"][0]["company_name"], "ABB INDIA LTD");
        assert_eq!(v["exchanges"], serde_json::json!(["NSE", "BSE"]));
        let r = b.get(format!("{origin}/hub/v1/fundamentals/companies")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let body = r.text().await.unwrap();
        assert!(body.contains("NSE:ABB") && !body.contains("mdh_"));
        for (listing, code) in [("NSE:NOSUCH", "not_found"), ("US:AAPL", "market_not_enabled")] {
            let r = b.get(format!("{origin}/hub/v1/listings/{listing}/fundamentals/company")).header("cookie", &cookie).send().await.unwrap();
            assert_eq!(r.status(), 404, "{listing}");
            let v: serde_json::Value = r.json().await.unwrap();
            assert_eq!(v["error"]["code"], code, "the hub's 404 body passes through");
        }
        let seen = stub.fundamentals.locked().clone();
        assert_eq!(seen.len(), 4);
        assert!(seen.iter().all(|s| s.starts_with("Bearer mdh_live_access0 ")), "{seen:?}");
        assert_eq!(seen[0], "Bearer mdh_live_access0 /v1/listings/NSE:ABB/fundamentals/company");
        assert_eq!(seen[1], "Bearer mdh_live_access0 /v1/fundamentals/companies");
    }

    // REQ-HSI-009.A3
    #[tokio::test]
    async fn a_state_not_issued_or_used_is_refused() {
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, _auth, b) = web(&hub).await;
        let r = b.get(format!("{origin}/auth/callback?code=c&state=forged")).send().await.unwrap();
        assert_eq!(r.status(), 400);
        assert!(r.headers().get("set-cookie").is_none());
        assert!(r.text().await.unwrap().contains("The sign-in answer doesn't match. Try again."));
        // a second click: the first state is still valid only once; an older one used twice is refused
        let first = start_url(&origin, &b).await;
        let second = start_url(&origin, &b).await;
        assert_ne!(param(&first, "state"), param(&second, "state"));
        let ok = b.get(format!("{origin}/hub-auth/callback?code=c&state={}", param(&second, "state"))).send().await.unwrap();
        assert_eq!(ok.status(), 302);
        let again = b.get(format!("{origin}/auth/callback?code=c&state={}", param(&second, "state"))).send().await.unwrap();
        assert_eq!(again.status(), 400);
        assert!(again.headers().get("set-cookie").is_none());
        assert_eq!(stub.token_requests.load(Ordering::SeqCst), 1);
    }

    // REQ-HSI-009.A4
    #[tokio::test]
    async fn a_grant_without_web_is_revoked() {
        let (hub, stub) = stub_hub("rest:read sync:rw community:rw").await;
        let (origin, auth, b) = web(&hub).await;
        let url = start_url(&origin, &b).await;
        let r = b.get(format!("{origin}/auth/callback?code=c&state={}", param(&url, "state"))).send().await.unwrap();
        assert_eq!(r.status(), 403);
        assert!(r.headers().get("set-cookie").is_none());
        assert!(r.text().await.unwrap().contains("This account may not use the browser version. Ask your hub admin."));
        assert_eq!(*stub.revoked.locked(), ["mdh_refresh_0"]);
        assert!(auth.sessions.locked().is_empty());
    }

    // REQ-HSI-009.A6, REQ-HSI-007.A1
    #[tokio::test]
    async fn sign_out_revokes_and_the_cookie_no_longer_works() {
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, auth, b) = web(&hub).await;
        let cookie = sign_in(&origin, &b).await;
        let r = b.post(format!("{origin}/hub-auth/sign-out")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.headers()["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
        assert_eq!(*stub.revoked.locked(), ["mdh_refresh_0"]);
        let r = b.get(format!("{origin}/hub/market/v1/bars/NSE:RELIANCE")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 401);
        assert!(stub.market_auth.locked().is_empty());
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, cookie.parse().unwrap());
        assert_eq!(auth.bearer(&h).await, None);
    }

    // REQ-HSI-005 on the server: other routes attach the visitor's token, refreshed when the hub answers 401
    #[tokio::test]
    async fn other_routes_attach_the_visitors_token() {
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, auth, b) = web(&hub).await;
        let cookie = sign_in(&origin, &b).await;
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, cookie.parse().unwrap());
        assert_eq!(auth.bearer(&h).await.as_deref(), Some("mdh_live_access0"));
        *stub.valid.locked() = "expired early".into();
        let url = format!("{hub}/market/v1/bars/NSE:RELIANCE");
        let r = auth.send(&h, |t| reqwest::Client::new().get(&url).bearer_auth(t)).await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(*stub.market_auth.locked(), ["Bearer mdh_live_access0", "Bearer mdh_live_access1"]);
        assert!(matches!(auth.send(&HeaderMap::new(), |t| reqwest::Client::new().get(&url).bearer_auth(t)).await, Err(SendError::NoSession)));
    }

    // specs/hub-live-stream.md REQ-HLS-001 (browser version): the page opens the stream through this server, which
    // sends the session's token in the auth message; the page's own auth is dropped and no token reaches the page.
    #[tokio::test]
    async fn the_page_streams_through_the_server_which_authenticates() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};
        let (hub, stub) = stub_hub("rest:read web stream:rt").await;
        let (origin, _auth, b) = web(&hub).await;
        let ws_url = format!("ws{}/hub-stream/rt", &origin[4..]);
        // without a session: no stream
        assert!(tokio_tungstenite::connect_async(&ws_url).await.is_err());
        let cookie = sign_in(&origin, &b).await;
        let mut req = ws_url.as_str().into_client_request().unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        let (mut page, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        page.send(Message::Text(r#"{"op":"auth","token":"forged"}"#.into())).await.unwrap();
        page.send(Message::Text(r#"{"op":"subscribe","channels":["trade:NSE:RELIANCE"]}"#.into())).await.unwrap();
        let mut got = Vec::new();
        while got.len() < 2 {
            if let Some(Ok(Message::Text(t))) = page.next().await {
                got.push(t);
            }
        }
        assert!(got[0].contains("authenticated") && got[1].contains(r#""p":101"#), "{got:?}");
        assert!(!got.iter().any(|t| t.contains("mdh_")), "no token reaches the page");
        let texts = stub.stream_texts.locked().clone();
        assert_eq!(texts, vec![r#"{"op":"auth","token":"mdh_live_access0"}"#.to_string(), r#"{"op":"subscribe","channels":["trade:NSE:RELIANCE"]}"#.to_string()]);
    }

    // REQ-HSI-006.A3 (browser version): without stream:rt, no stream is opened.
    #[tokio::test]
    async fn without_stream_rt_the_server_opens_no_stream() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let (hub, stub) = stub_hub("rest:read web").await;
        let (origin, _auth, b) = web(&hub).await;
        let cookie = sign_in(&origin, &b).await;
        let mut req = format!("ws{}/hub-stream/rt", &origin[4..]).into_client_request().unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        match tokio_tungstenite::connect_async(req).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) => assert_eq!(r.status(), 403),
            other => panic!("{:?}", other.map(|_| ())),
        }
        assert!(stub.stream_texts.locked().is_empty());
    }

    // The hub's ETag and clock reach the page, and the page's If-None-Match reaches the hub: a 304 with no body
    // (the India screener state through this server; X-Server-Time on every relayed answer).
    #[tokio::test]
    async fn relayed_answers_keep_the_etag_the_304_and_the_hubs_clock() {
        let (hub, _stub) = stub_hub("rest:read web").await;
        let (origin, _auth, b) = web(&hub).await;
        let cookie = sign_in(&origin, &b).await;
        let r = b.get(format!("{origin}/hub/v1/screener/india/state")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["etag"], "\"s1\"");
        assert_eq!(r.headers()["x-server-time"], "1798300000000");
        let r = b.get(format!("{origin}/hub/v1/screener/india/state")).header("cookie", &cookie).header("if-none-match", "\"s1\"").send().await.unwrap();
        assert_eq!(r.status(), 304);
        assert_eq!(r.headers()["etag"], "\"s1\"");
        assert!(r.bytes().await.unwrap().is_empty());
    }

    // specs/account-sync.md REQ-ASYNC-001 (web build: sync through this server), REQ-ASYNC-014.A1 (Retry-After kept)
    #[tokio::test]
    async fn account_sync_goes_through_the_server() {
        let (hub, stub) = stub_hub("rest:read sync:rw web").await;
        let (origin, _auth, b) = web(&hub).await;
        let cookie = sign_in(&origin, &b).await;
        let v = b.get(format!("{origin}/hub-auth/session")).header("cookie", &cookie).send().await.unwrap().text().await.unwrap();
        assert!(v.contains("\"userId\":\"7\""), "{v}");
        let r = b.post(format!("{origin}/hub/app/v1/sync")).header("cookie", &cookie).header("content-type", "application/json")
            .body(r#"{"since":0,"epoch":0,"changes":[]}"#).send().await.unwrap();
        assert_eq!(r.status(), 429);
        assert_eq!(r.headers()["retry-after"], "3600");
        let r = b.delete(format!("{origin}/hub/app/v1/sync")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(*stub.sync_calls.locked(), [
            r#"POST Bearer mdh_live_access0 {"since":0,"epoch":0,"changes":[]}"#.to_string(),
            "DELETE Bearer mdh_live_access0 ".to_string(),
        ]);
    }
}
