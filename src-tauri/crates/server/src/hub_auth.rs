/*
 * The browser version's sign-in to the owner's market data hub (specs/hub-sign-in.md REQ-HSI-009, REQ-HSI-004):
 * this server is the hub's `opentrader-web` client. It signs the visitor in, keeps the hub tokens here, and ties
 * them to the browser by an opaque session cookie that is not a hub token. The page never holds a hub token: it
 * calls the hub through `/hub/…`, and this server attaches the session's access token.
 *
 *   GET  /hub-auth/start      new `state` + PKCE verifier, redirect to the hub's authorize URL
 *   GET  /auth/callback       the hub's answer (also `/hub-auth/callback`): checked, redeemed, session cookie set
 *   GET  /hub-auth/session    who is signed in and the granted scopes (no token)
 *   POST /hub-auth/sign-out   revoked at the hub, session deleted, cookie cleared
 *   ANY  /hub/<path>          the hub's `<path>` with the session's token (401 without a session)
 *   GET  /hub-stream/rt       the hub's real-time stream, authenticated here (hub_stream.rs, specs/hub-live-stream.md)
 *
 * Other routes of this server reach the hub for the visitor with `HubAuth::send(headers, build)` or read the token
 * with `HubAuth::bearer(headers)`.
 *
 * Configuration (environment), as the hub's deploy sets it (deploy/docker-compose.opentrader-web.prod.yml there):
 *   OPENTRADER_HUB_URL          the hub's public origin; unset = no hub sign-in
 *   OPENTRADER_OAUTH_CLIENT_ID  default `opentrader-web`
 *   OPENTRADER_PUBLIC_URL       this server's public origin; the redirect URI is `<it>/auth/callback`, the one the
 *                               hub operator registers (REQ-ASI-003)
 *
 * Sessions live in memory: a restart signs visitors out.
 */
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use opentrader_core::hub_oauth::{self, Grant, GrantError, Metadata, UserInfo, MISMATCH, NOT_COMPLETED, NO_WEB_SCOPE, SESSION_ENDED};
use opentrader_core::net::SharedClient;
use opentrader_core::sync::LockExt;
use reqwest::RequestBuilder;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

pub const COOKIE: &str = "ot_hub_session";
/// An unanswered sign-in is forgotten after this.
const PENDING_FOR: Duration = Duration::from_secs(600);
/// Sign-ins started and not answered, at most (older ones go first).
const MAX_PENDING: usize = 10_000;
/// A session unused this long is dropped (the hub's refresh token lives 30 days after its last use).
const IDLE_FOR: Duration = Duration::from_secs(30 * 24 * 3600);
/// The hub paths the page may reach through `/hub/`.
const HUB_PATHS: [&str; 5] = ["market/v1/", "v1/", "app/v1/", "community/", "oauth/userinfo"];

pub struct WebSession {
    grant: Grant,
    user: UserInfo,
    scope: Mutex<String>,
    used: Mutex<Instant>,
}

impl WebSession {
    /// The hub granted the session `scope` (REQ-HSI-006), e.g. `stream:rt` for the real-time stream (hub_stream.rs).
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
    /// Page origins allowed to post here (`OPENTRADER_ALLOWED_ORIGINS`); None = any.
    origins: Option<Vec<String>>,
    meta: tokio::sync::Mutex<Option<Metadata>>,
    pending: Mutex<HashMap<String, (String, Instant)>>,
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

impl HubAuth {
    pub fn new(hub: &str, client_id: &str, public_url: &str, origins: Option<Vec<String>>) -> Arc<Self> {
        Arc::new(Self {
            hub: hub.trim().trim_end_matches('/').to_string(),
            client_id: client_id.to_string(),
            redirect: format!("{}/auth/callback", public_url.trim().trim_end_matches('/')),
            origins,
            meta: tokio::sync::Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    /// From the environment; None (with a log line) when the hub or this server's public origin is not set.
    pub fn from_env(origins: Option<Vec<String>>) -> Option<Arc<Self>> {
        let hub = std::env::var("OPENTRADER_HUB_URL").ok().filter(|v| !v.trim().is_empty())?;
        let Some(public) = std::env::var("OPENTRADER_PUBLIC_URL").ok().filter(|v| !v.trim().is_empty()) else {
            eprintln!("[server] OPENTRADER_HUB_URL is set but OPENTRADER_PUBLIC_URL is not: no hub sign-in");
            return None;
        };
        let client = std::env::var("OPENTRADER_OAUTH_CLIENT_ID").unwrap_or_else(|_| hub_oauth::WEB_CLIENT.into());
        Some(Self::new(&hub, &client, &public, origins))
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

    /// The visitor's session, from the cookie.
    pub fn session(&self, headers: &HeaderMap) -> Option<Arc<WebSession>> {
        let id = cookie_of(headers)?;
        let s = self.sessions.locked().get(&id).cloned()?;
        *s.used.locked() = Instant::now();
        Some(s)
    }

    fn drop_session(&self, s: &Arc<WebSession>) {
        self.sessions.locked().retain(|_, x| !Arc::ptr_eq(x, s));
    }

    /// The visitor's hub access token (refreshed first when due), for a route of this server that calls the hub.
    pub async fn bearer(&self, headers: &HeaderMap) -> Option<String> {
        let s = self.session(headers)?;
        match s.grant.access().await {
            Ok(t) => Some(t),
            Err(_) => {
                self.drop_session(&s);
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
                self.drop_session(&s);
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
        p.retain(|_, (_, at)| now.duration_since(*at) < PENDING_FOR);
        while p.len() >= MAX_PENDING {
            let oldest = p.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => p.remove(&k),
                None => break,
            };
        }
        drop(p);
        self.sessions.locked().retain(|_, s| now.duration_since(*s.used.locked()) < IDLE_FOR);
    }
}

fn cookie_of(headers: &HeaderMap) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == COOKIE && !v.is_empty()).then(|| v.to_string())
    })
}

fn session_cookie(id: &str) -> String {
    format!("{COOKIE}={id}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={}", IDLE_FOR.as_secs())
}

fn cleared_cookie() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=0")
}

/// A short page for the end of a sign-in that did not lead back into the app.
fn page(status: StatusCode, message: &str) -> Response {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>OpenTrader</title><style>body{{font:15px system-ui,sans-serif;\
         background:#131722;color:#d1d4dc;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}\
         main{{max-width:420px;padding:32px;background:#1e222d;border-radius:8px}}a{{color:#2962ff}}</style></head>\
         <body><main><p>{message}</p><p><a href=\"/\">OpenTrader</a></p></main></body></html>"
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

/// A new sign-in: its own `state` and verifier, so a second click starts over (REQ-HSI-009, REQ-HSI-003).
async fn start(State(h): State<Arc<HubAuth>>) -> Response {
    let m = match h.metadata().await {
        Ok(m) => m,
        Err(e) => return page(StatusCode::BAD_GATEWAY, &e.to_string()),
    };
    h.prune();
    let p = hub_oauth::pkce();
    let url = hub_oauth::authorize_url(&m, &h.client_id, &h.redirect, hub_oauth::WEB_SCOPES, &p);
    h.pending.locked().insert(p.state.clone(), (p.verifier.clone(), Instant::now()));
    redirect(&url, None)
}

async fn callback(State(h): State<Arc<HubAuth>>, Query(q): Query<HashMap<String, String>>) -> Response {
    // The state is used once: an unknown, old or replayed one is refused before anything is sent (REQ-HSI-009.A3).
    let state = q.get("state").cloned().unwrap_or_default();
    let Some((verifier, at)) = h.pending.locked().remove(&state) else {
        return page(StatusCode::BAD_REQUEST, MISMATCH);
    };
    if at.elapsed() >= PENDING_FOR {
        return page(StatusCode::BAD_REQUEST, MISMATCH);
    }
    match q.get("error").map(String::as_str) {
        Some("access_denied") => return redirect("/", None),
        Some(_) => return page(StatusCode::BAD_REQUEST, NOT_COMPLETED),
        None => {}
    }
    let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
        return page(StatusCode::BAD_REQUEST, NOT_COMPLETED);
    };
    let m = match h.metadata().await {
        Ok(m) => m,
        Err(_) => return page(StatusCode::BAD_GATEWAY, NOT_COMPLETED),
    };
    let tokens = match hub_oauth::redeem(&m, &h.client_id, code, &verifier, &h.redirect).await {
        Ok(t) => t,
        Err(_) => return page(StatusCode::BAD_GATEWAY, NOT_COMPLETED),
    };
    let scope = tokens.scope.clone();
    let grant = Grant::new(&m, &h.client_id, tokens, Box::new(|_| {}));
    // Without the admin-granted `web` scope: the grant ends at once, no session (REQ-HSI-009.A4).
    if !hub_oauth::has_scope(&scope, "web") {
        let _ = grant.revoke().await;
        return page(StatusCode::FORBIDDEN, NO_WEB_SCOPE);
    }
    let access = grant.tokens().await.access;
    let user = hub_oauth::userinfo(&h.hub, &access).await.unwrap_or_default();
    let id = hub_oauth::opaque_id();
    let session = Arc::new(WebSession { grant, user, scope: Mutex::new(scope), used: Mutex::new(Instant::now()) });
    h.sessions.locked().insert(id.clone(), session);
    redirect("/", Some(session_cookie(&id)))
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

/// Revoked at the hub, deleted here, cookie cleared (REQ-HSI-007, REQ-HSI-009.A6).
async fn sign_out(State(h): State<Arc<HubAuth>>, headers: HeaderMap) -> Response {
    if !h.origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    if let Some(s) = h.session(&headers) {
        h.drop_session(&s);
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

/// The page's hub call: the session's token attached here, never sent back (REQ-HSI-009.A2, A5).
async fn proxy(State(h): State<Arc<HubAuth>>, Path(path): Path<String>, method: Method, headers: HeaderMap, Query(q): Query<Vec<(String, String)>>, body: Bytes) -> Response {
    if !h.origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    if !HUB_PATHS.iter().any(|p| path.starts_with(p) || path == p.trim_end_matches('/')) || path.contains("..") {
        return hub_error(StatusCode::NOT_FOUND, "not_found", "not a hub path");
    }
    let url = format!("{}/{path}", h.hub);
    let content_type = headers.get(header::CONTENT_TYPE).cloned();
    let sent = h
        .send(&headers, |t| {
            let mut b = CLIENT.get().request(method.clone(), &url).query(&q).bearer_auth(t).body(body.clone());
            if let Some(ct) = &content_type {
                b = b.header(header::CONTENT_TYPE, ct);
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
    let ct = resp.headers().get(header::CONTENT_TYPE).cloned();
    // A hub refusal's wait (429, 503): account sync waits for it (ASYNC-DOC REQ-ASYNC-014).
    let retry_after = resp.headers().get(header::RETRY_AFTER).cloned();
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(_) => return hub_error(StatusCode::BAD_GATEWAY, "unreachable", "hub not reachable"),
    };
    let mut r = Response::new(Body::from(bytes));
    *r.status_mut() = status;
    if let Some(ct) = ct {
        r.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if let Some(ra) = retry_after {
        r.headers_mut().insert(header::RETRY_AFTER, ra);
    }
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Form;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A hub on this computer: metadata, token, userinfo, revoke and one Market API route.
    #[derive(Default)]
    struct Stub {
        addr: Mutex<String>,
        token_requests: AtomicUsize,
        forms: Mutex<Vec<HashMap<String, String>>>,
        revoked: Mutex<Vec<String>>,
        valid: Mutex<String>,
        scope: Mutex<String>,
        market_auth: Mutex<Vec<String>>,
        stream_texts: Mutex<Vec<String>>,
        sync_calls: Mutex<Vec<String>>,
    }

    async fn stub_hub(scope: &str) -> (String, Arc<Stub>) {
        let s = Arc::new(Stub { scope: Mutex::new(scope.into()), ..Default::default() });
        let app = Router::new()
            .route(
                "/.well-known/oauth-authorization-server",
                get(|State(s): State<Arc<Stub>>| async move {
                    let a = s.addr.locked().clone();
                    Json(serde_json::json!({"issuer": a, "authorization_endpoint": format!("{a}/oauth/authorize"),
                        "token_endpoint": format!("{a}/oauth/token"), "revocation_endpoint": format!("{a}/oauth/revoke")}))
                }),
            )
            .route(
                "/oauth/token",
                post(|State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>| async move {
                    let n = s.token_requests.fetch_add(1, Ordering::SeqCst);
                    s.forms.locked().push(f);
                    let access = format!("mdh_live_access{n}");
                    *s.valid.locked() = access.clone();
                    Json(serde_json::json!({"access_token": access, "refresh_token": format!("mdh_refresh_{n}"), "token_type": "Bearer",
                        "expires_in": 3600, "scope": s.scope.locked().clone()}))
                }),
            )
            .route("/oauth/userinfo", get(|| async { Json(serde_json::json!({"sub": "7", "email": "asha@example.com", "name": "Asha"})) }))
            .route(
                "/oauth/revoke",
                post(|State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>| async move {
                    s.revoked.locked().push(f.get("token").cloned().unwrap_or_default());
                    if let Some(t) = f.get("token") {
                        if t.starts_with("mdh_refresh_") {
                            *s.valid.locked() = "revoked".into();
                        }
                    }
                    StatusCode::OK
                }),
            )
            .route(
                "/market/v1/stream/rt",
                get(|State(s): State<Arc<Stub>>, ws: axum::extract::ws::WebSocketUpgrade| async move {
                    ws.on_upgrade(move |mut socket| async move {
                        use axum::extract::ws::Message;
                        while let Some(Ok(Message::Text(t))) = socket.recv().await {
                            s.stream_texts.locked().push(t.to_string());
                            let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                            let reply = match v["op"].as_str() {
                                Some("auth") => r#"[{"type":"status","status":"authenticated"}]"#.to_string(),
                                _ => r#"[{"type":"subscribed","channel":"trade:NSE:RELIANCE"},{"type":"trade","ticker":"NSE:RELIANCE","p":101}]"#.to_string(),
                            };
                            if socket.send(Message::Text(reply.into())).await.is_err() {
                                break;
                            }
                        }
                    })
                }),
            )
            .route(
                "/market/v1/bars/{sym}",
                get(|State(s): State<Arc<Stub>>, headers: HeaderMap| async move {
                    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                    s.market_auth.locked().push(auth.clone());
                    if auth == format!("Bearer {}", s.valid.locked()) {
                        (StatusCode::OK, Json(serde_json::json!({"t": [1], "c": [2]}))).into_response()
                    } else {
                        hub_error(StatusCode::UNAUTHORIZED, "token_revoked", "x")
                    }
                }),
            )
            .route(
                "/app/v1/sync",
                any(|State(s): State<Arc<Stub>>, method: Method, headers: HeaderMap, body: String| async move {
                    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                    s.sync_calls.locked().push(format!("{method} {auth} {body}"));
                    if method == Method::POST {
                        let mut r = (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"code": "RATE_LIMITED", "error": "Daily writes used up.", "ref": "r"}))).into_response();
                        r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("3600"));
                        return r;
                    }
                    Json(serde_json::json!({"rev": 0, "epoch": 0})).into_response()
                }),
            )
            .with_state(s.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        *s.addr.locked() = addr.clone();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (addr, s)
    }

    /// This server's hub routes on this computer, and a browser that does not follow redirects.
    async fn web(hub: &str) -> (String, Arc<HubAuth>, reqwest::Client) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let auth = HubAuth::new(hub, "opentrader-web", "https://app.hub.example", None);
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
