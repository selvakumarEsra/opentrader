//! WEBB-DOC (specs/web-build.md): the whole public server (`app`: sign-in gate, hub routes, built frontend) against a
//! stub hub on this computer (test_hub.rs). The OpenTrader gateway is not stubbed: its address is built in, so a call
//! that would reach it answers its "no token" error here, and the stub hub shows it was not asked instead.
use super::testing::{ask, state};
use super::*;
use crate::hub_auth::{HubAuth, Lifetimes};
use crate::test_hub::{stub_hub, Stub};
use opentrader_core::net::connect_ws;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

const KEY: &[u8] = b"the web server tests' session key, long enough";
const APP_CODE: &str = "console.log('the app')";

/// A built frontend: its page and one hashed file, with its brotli copy.
fn built_frontend() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ot-web-{}", hub_oauth_id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<!doctype html><div id=\"root\"></div><script type=\"module\" src=\"/assets/index-1.js\"></script>").unwrap();
    std::fs::write(dir.join("assets/index-1.js"), APP_CODE).unwrap();
    std::fs::write(dir.join("assets/index-1.js.br"), b"\x0b\x0b\x80brotli copy\x03").unwrap();
    dir
}

fn hub_oauth_id() -> String {
    opentrader_core::hub_oauth::opaque_id().replace(['-', '_'], "x")
}

struct Web {
    address: SocketAddr,
    stub: Arc<Stub>,
    hub: String,
    state: Shared,
}

async fn web_with(scope: &str, life: Lifetimes, market: bool, tweak: impl FnOnce(&mut AppState)) -> Web {
    let (hub, stub) = stub_hub(scope).await;
    let auth = HubAuth::new(&hub, "opentrader-web", "https://app.hub.example", None, KEY, life);
    let mut s = AppState {
        hub: Some(auth),
        market: if market { hub_market::Market::new(&hub, "mdh_server_token") } else { None },
        open_access: false,
        ..state()
    };
    tweak(&mut s);
    let state: Shared = Arc::new(s);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = app(state.clone(), CorsLayer::permissive(), Some(built_frontend()));
    tokio::spawn(async move { axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await });
    Web { address, stub, hub, state }
}

async fn web(scope: &str) -> Web {
    web_with(scope, Lifetimes::default(), true, |_| {}).await
}

fn browser() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).no_gzip().timeout(Duration::from_secs(20)).build().unwrap()
}

fn param(url: &str, k: &str) -> String {
    reqwest::Url::parse(url).unwrap().query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default()
}

impl Web {
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    /// Opens `path` signed out: the authorize URL the gate redirected to.
    async fn authorize_url(&self, b: &reqwest::Client, path: &str) -> String {
        let r = b.get(self.url(path)).send().await.unwrap();
        assert_eq!(r.status(), 302, "{path}");
        r.headers()["location"].to_str().unwrap().to_string()
    }

    /// Signs in from `path`: the cookie (`name=value`) and where the browser lands.
    async fn sign_in_from(&self, b: &reqwest::Client, path: &str) -> (String, String) {
        let url = self.authorize_url(b, path).await;
        let r = b.get(self.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")))).send().await.unwrap();
        assert_eq!(r.status(), 302);
        let cookie = r.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        (cookie, r.headers()["location"].to_str().unwrap().to_string())
    }

    async fn sign_in(&self, b: &reqwest::Client) -> String {
        self.sign_in_from(b, "/").await.0
    }

    async fn invoke(&self, b: &reqwest::Client, cookie: Option<&str>, command: &str, body: &str) -> reqwest::Response {
        let mut r = b.post(self.url(&format!("/api/invoke/{command}"))).header("content-type", "application/json").body(body.to_string());
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r.send().await.unwrap()
    }
}

/// The first bytes of the answer to `request` (the connection may stay open), within 5 seconds.
async fn head_of(address: SocketAddr, request: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut tcp = tokio::net::TcpStream::connect(address).await.unwrap();
    tcp.write_all(request.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(5), tcp.read(&mut buf)).await.expect("an answer").unwrap();
    String::from_utf8_lossy(&buf[..n]).to_string()
}

fn ws_request(path: &str, cookie: Option<&str>) -> String {
    let cookie = cookie.map(|c| format!("Cookie: {c}\r\n")).unwrap_or_default();
    format!(
        "GET {path} HTTP/1.1\r\nHost: test\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{cookie}\r\n"
    )
}

// ── REQ-WEBB-001 ──

#[tokio::test]
async fn req_webb_001_a1_a2_a3_nothing_is_served_without_a_session() {
    let w = web("web sync:rw").await;
    let b = browser();
    for path in ["/", "/assets/index-1.js", "/some/unknown/path"] {
        let r = b.get(w.url(path)).send().await.unwrap();
        assert_eq!(r.status(), 302, "{path}");
        assert!(r.headers()["location"].to_str().unwrap().starts_with(&format!("{}/oauth/authorize?", w.hub)));
        assert!(!r.text().await.unwrap().contains(APP_CODE));
    }
    let r = w.invoke(&b, None, "get_daily_history", r#"{"symbol":"NSE:RELIANCE","days":5,"adjusted":true}"#).await;
    assert_eq!(r.status(), 401);
    for path in ["/api/poll?client=a&wait=0", "/api/ticker-icon/abc"] {
        assert_eq!(b.get(w.url(path)).send().await.unwrap().status(), 401, "{path}");
    }
    assert!(w.stub.market_paths.locked().is_empty(), "the stub hub received no request");
    let answer = head_of(w.address, ws_request("/api/events?client=a", None)).await;
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    assert!(connect_ws(&format!("ws://{}/api/events?client=a", w.address)).await.is_err());
}

#[tokio::test]
async fn req_webb_001_a4_a_cookie_that_does_not_verify_or_whose_session_ended_is_no_session() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 200);
    // Its seal changed by one character, or a session id alone.
    let (name_id, seal) = cookie.rsplit_once('.').unwrap();
    let flipped = format!("{name_id}.{}{}", if seal.starts_with('0') { '1' } else { '0' }, &seal[1..]);
    assert_eq!(w.invoke(&b, Some(&flipped), "server_clock", "{}").await.status(), 401);
    assert_eq!(w.invoke(&b, Some(name_id), "server_clock", "{}").await.status(), 401);
    // A session id with a made-up seal.
    let id = name_id.split_once('=').unwrap().1;
    let forged = format!("ot_hub_session={id}.{}", "ab".repeat(32));
    assert_eq!(w.invoke(&b, Some(&forged), "server_clock", "{}").await.status(), 401);
    // Ended: signed out.
    b.post(w.url("/hub-auth/sign-out")).header("cookie", &cookie).send().await.unwrap();
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
}

// ── REQ-WEBB-002 ──

#[tokio::test]
async fn req_webb_002_a1_the_authorize_redirect() {
    let w = web("web").await;
    let url = w.authorize_url(&browser(), "/").await;
    assert_eq!(param(&url, "client_id"), "opentrader-web");
    assert_eq!(param(&url, "response_type"), "code");
    assert_eq!(param(&url, "code_challenge_method"), "S256");
    assert_eq!(param(&url, "scope"), "web sync:rw community:rw stream:rt");
    assert_eq!(param(&url, "redirect_uri"), "https://app.hub.example/auth/callback");
    // 32 random bytes, base64url: 256 bits.
    let state = param(&url, "state");
    assert!(state.len() >= 43 && state.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{state}");
    assert_ne!(state, param(&w.authorize_url(&browser(), "/").await, "state"));
}

#[tokio::test]
async fn req_webb_002_a2_unknown_reused_or_declined_answers_set_no_session() {
    let w = web("web").await;
    let b = browser();
    for query in ["code=c&state=forged".to_string(), {
        let url = w.authorize_url(&b, "/").await;
        format!("error=access_denied&state={}", param(&url, "state"))
    }] {
        let r = b.get(w.url(&format!("/auth/callback?{query}"))).send().await.unwrap();
        assert!(r.headers().get("set-cookie").is_none(), "{query}");
        let page = r.text().await.unwrap();
        assert!(page.contains("href=\"/hub-auth/start\"") && page.contains("Sign in again"), "{page}");
    }
    let url = w.authorize_url(&b, "/").await;
    let callback = w.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")));
    assert_eq!(b.get(&callback).send().await.unwrap().status(), 302);
    let again = b.get(&callback).send().await.unwrap();
    assert!(again.headers().get("set-cookie").is_none());
    assert!(again.text().await.unwrap().contains("Sign in again"));
}

#[tokio::test]
async fn req_webb_002_a3_the_cookie_and_no_token_in_any_answer() {
    let w = web("web sync:rw").await;
    let b = browser();
    let url = w.authorize_url(&b, "/").await;
    let r = b.get(w.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")))).send().await.unwrap();
    let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
    for part in ["HttpOnly", "Secure", "SameSite=Lax"] {
        assert!(set.contains(part), "{set}");
    }
    let cookie = set.split(';').next().unwrap().to_string();
    let mut seen = format!("{set}{:?}", r.headers());
    for path in ["/hub-auth/session", "/", "/hub/market/v1/bars/NSE:RELIANCE"] {
        let r = b.get(w.url(path)).header("cookie", &cookie).send().await.unwrap();
        let head = format!("{:?}", r.headers());
        seen += &format!("{head}{}", r.text().await.unwrap());
    }
    assert!(!seen.contains("mdh_live_access") && !seen.contains("mdh_refresh_"), "{seen}");
    // REQ-WEBB-020.A2: the page may make no request to the hub's origin.
    let r = b.get(w.url("/")).header("cookie", &cookie).send().await.unwrap();
    assert_eq!(r.headers()["content-security-policy"], "connect-src 'self' blob: data:");
}

#[tokio::test]
async fn req_webb_002_a4_the_visitor_lands_where_sign_in_started() {
    let w = web("web").await;
    let b = browser();
    let (cookie, landed) = w.sign_in_from(&b, "/?symbol=NSE:RELIANCE").await;
    assert_eq!(landed, "/?symbol=NSE:RELIANCE");
    assert_eq!(b.get(w.url(&landed)).header("cookie", &cookie).send().await.unwrap().status(), 200);
    // A target on another origin: `/`.
    for evil in ["//evil.example/x", "https://evil.example/", "/\\evil.example"] {
        let r = b.get(w.url(&format!("/hub-auth/start?return={}", percent(evil)))).send().await.unwrap();
        let url = r.headers()["location"].to_str().unwrap().to_string();
        let r = b.get(w.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")))).send().await.unwrap();
        assert_eq!(r.headers()["location"], "/", "{evil}");
    }
}

fn percent(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

#[tokio::test]
async fn req_webb_002_a5_a_grant_without_web_sets_no_session() {
    let w = web("sync:rw community:rw").await;
    let b = browser();
    let url = w.authorize_url(&b, "/").await;
    let r = b.get(w.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")))).send().await.unwrap();
    assert_eq!(r.status(), 403);
    assert!(r.headers().get("set-cookie").is_none());
    assert!(r.text().await.unwrap().contains("Ask your hub admin"));
    assert_eq!(*w.stub.revoked.locked(), ["mdh_refresh_0"]);
    assert_eq!(w.invoke(&b, None, "get_daily_history", r#"{"symbol":"NSE:RELIANCE","days":5,"adjusted":true}"#).await.status(), 401);
}

// ── REQ-WEBB-003 ──

fn short(recheck: u64, idle: u64, max: u64, unreachable: u64) -> Lifetimes {
    let ms = Duration::from_millis;
    Lifetimes { recheck: ms(recheck), idle: ms(idle), max: ms(max), unreachable: ms(unreachable) }
}

#[tokio::test]
async fn req_webb_003_a1_a_revoked_grant_ends_the_session_and_its_socket() {
    let w = web_with("web", short(300, 60_000, 60_000, 60_000), true, |_| {}).await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let (mut ws, _) = {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mut req = format!("ws://{}/api/events?client=a", w.address).into_client_request().unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        tokio_tungstenite::connect_async(req).await.unwrap()
    };
    *w.stub.userinfo_status.locked() = 401;
    // Within the re-check period the session still serves.
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 200);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(m)) = ws.next().await {
            if m.is_close() {
                return;
            }
        }
    });
    assert!(closed.await.is_ok(), "the open socket closed");
}

#[tokio::test]
async fn req_webb_003_a2_idle_and_old_sessions_end() {
    // Unused for longer than the idle time.
    let w = web_with("web", short(60_000, 300, 60_000, 60_000), true, |_| {}).await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 200);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
    // Used all along, but older than the most.
    let w = web_with("web", short(60_000, 60_000, 600, 60_000), true, |_| {}).await;
    let cookie = w.sign_in(&b).await;
    for _ in 0..4 {
        assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 200);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
}

#[test]
fn req_webb_003_a2_the_lifetimes_are_the_portals() {
    let l = Lifetimes::default();
    assert_eq!((l.recheck, l.idle, l.max, l.unreachable), (Duration::from_secs(300), Duration::from_secs(12 * 3600), Duration::from_secs(7 * 86400), Duration::from_secs(900)));
}

#[tokio::test]
async fn req_webb_003_a3_sign_out_revokes_and_the_old_cookie_fails() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = b.post(w.url("/hub-auth/sign-out")).header("cookie", &cookie).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers()["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
    assert_eq!(*w.stub.revoked.locked(), ["mdh_refresh_0"]);
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
}

#[tokio::test]
async fn req_webb_003_a4_an_unreachable_hub_ends_a_session_only_after_its_grace() {
    let w = web_with("web", short(50, 60_000, 60_000, 600), true, |_| {}).await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    *w.stub.userinfo_status.locked() = 503;
    // Failing re-checks for less than the grace: still served.
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 200);
    }
    assert!(w.stub.userinfo_requests.load(Ordering::SeqCst) >= 2, "re-checked");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(w.invoke(&b, Some(&cookie), "server_clock", "{}").await.status(), 401);
    // No new session can start while the hub's token endpoint fails.
    *w.stub.token_status.locked() = 503;
    let url = w.authorize_url(&b, "/").await;
    let r = b.get(w.url(&format!("/auth/callback?code=c&state={}", param(&url, "state")))).send().await.unwrap();
    assert!(r.headers().get("set-cookie").is_none());
}

// ── REQ-WEBB-004 ──

/// The stand-in OpenTrader gateway of this test process (core feature `stub-gateway`): one for every test, on its own
/// thread, so it outlives each test's runtime. It answers bars for any ticker and records each request
/// (`<path> <authorization>`).
fn stub_gateway() -> Arc<std::sync::Mutex<Vec<String>>> {
    static STUB: std::sync::OnceLock<Arc<std::sync::Mutex<Vec<String>>>> = std::sync::OnceLock::new();
    STUB.get_or_init(|| {
        let seen: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let log = seen.clone();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tx.send(listener.local_addr().unwrap()).unwrap();
                let router = axum::Router::new().fallback(move |uri: axum::http::Uri, headers: axum::http::HeaderMap| {
                    let log = log.clone();
                    async move {
                        let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                        log.lock().unwrap().push(format!("{} {auth}", uri.path()));
                        if uri.path().starts_with("/market/v1/bars/") {
                            let day = 86_400_000i64;
                            let t0 = (chrono::Utc::now().timestamp_millis() / day - 3) * day;
                            axum::Json(serde_json::json!({
                                "t": [t0, t0 + day, t0 + 2 * day], "o": [10.0, 11.0, 12.0], "h": [11.0, 12.0, 13.0],
                                "l": [9.0, 10.0, 11.0], "c": [10.5, 11.5, 12.5], "v": [100.0, 200.0, 300.0],
                            }))
                            .into_response()
                        } else if uri.path() == "/market/v1/splits" {
                            axum::Json(serde_json::json!({"splits": []})).into_response()
                        } else if uri.path() == "/market/v1/dividends" {
                            axum::Json(serde_json::json!({"dividends": []})).into_response()
                        } else {
                            (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"code": "NOT_FOUND", "error": "not in the stub"}))).into_response()
                        }
                    }
                });
                axum::serve(listener, router).await.unwrap();
            });
        });
        let address: SocketAddr = rx.recv().unwrap();
        opentrader_core::data::gateway::use_stub(&format!("http://{address}/market/v1"), "stub_gateway_token");
        seen
    })
    .clone()
}

#[tokio::test]
async fn req_webb_004_a1_a4_indian_listings_go_to_the_hub_with_the_servers_token() {
    let gateway = stub_gateway();
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = w.invoke(&b, Some(&cookie), "get_daily_history", r#"{"symbol":"NSE:RELIANCE","days":5,"adjusted":true}"#).await;
    let headers = format!("{:?}", r.headers());
    let body = r.text().await.unwrap();
    assert!(body.contains("\"bars\""), "{body}");
    assert!(w.stub.market_paths.locked().iter().any(|p| p.starts_with("bars/NSE:RELIANCE")));
    assert_eq!(w.stub.market_auth.locked().last().unwrap(), "Bearer mdh_server_token");
    assert!(!gateway.lock().unwrap().iter().any(|p| p.contains("RELIANCE")), "the Indian listing did not reach the gateway");
    // A4: the token is in no answer.
    assert!(!body.contains("mdh_server_token") && !headers.contains("mdh_server_token"));
    // A1: a US listing reaches the stub gateway only, with the gateway's token, not the hub's.
    // A ticker of this run only, so no bars cached by an earlier run answer in the gateway's place.
    let ticker: String = hub_oauth_id().chars().filter(|c| c.is_ascii_alphabetic()).take(5).collect::<String>().to_uppercase();
    let before = w.stub.market_paths.locked().len();
    let r = w.invoke(&b, Some(&cookie), "get_daily_history", &format!(r#"{{"symbol":"NASDAQ:{ticker}","days":5,"adjusted":true}}"#)).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.contains("12.5"), "the stub gateway's bars: {body}");
    assert_eq!(w.stub.market_paths.locked().len(), before, "the hub was not asked for a US listing");
    let asked: Vec<String> = gateway.lock().unwrap().iter().filter(|p| p.contains(&format!("/{ticker}"))).cloned().collect();
    assert!(asked.iter().any(|p| p.starts_with(&format!("/market/v1/bars/{ticker} "))), "{asked:?}");
    assert!(asked.iter().all(|p| p.ends_with(" Bearer stub_gateway_token")), "{asked:?}");
}

#[tokio::test]
async fn req_webb_004_a2_without_a_hub_an_indian_symbol_is_an_error_naming_it() {
    let gateway = stub_gateway();
    let w = web_with("web", Lifetimes::default(), false, |_| {}).await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    for (command, body) in [
        ("get_daily_history", r#"{"symbol":"NSE:RELIANCE","days":5,"adjusted":true}"#),
        ("get_ticker_snapshot", r#"{"symbol":"BSE:TCS"}"#),
    ] {
        let r = w.invoke(&b, Some(&cookie), command, body).await;
        assert_eq!(r.status(), 503);
        assert!(r.text().await.unwrap().contains("market data hub"));
    }
    // The gateway was not asked.
    assert!(!gateway.lock().unwrap().iter().any(|p| p.contains("RELIANCE") || p.contains("TCS")));
}

#[tokio::test]
async fn req_webb_004_a3_data_source_commands_are_refused() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    for command in ["hub_use_market", "hub_set_token", "hub_forget_token", "set_gateway_token"] {
        let r = w.invoke(&b, Some(&cookie), command, r#"{"address":"https://evil.example","token":"x"}"#).await;
        assert_eq!(r.status(), 403, "{command}");
    }
    // The next visitor's routing is unchanged.
    w.invoke(&b, Some(&cookie), "get_ticker_snapshot", r#"{"symbol":"NSE:RELIANCE"}"#).await;
    assert_eq!(w.stub.market_auth.locked().last().unwrap(), "Bearer mdh_server_token");
}

// ── REQ-WEBB-012 ──

#[tokio::test]
async fn req_webb_012_a2_a4_built_files_from_their_brotli_copy_answers_never_brotli() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = b.get(w.url("/assets/index-1.js")).header("cookie", &cookie).header("accept-encoding", "br").send().await.unwrap();
    assert_eq!(r.headers()["content-encoding"], "br");
    let body = r#"{"symbol":"NASDAQ:AAPL"}"#;
    let r = b.post(w.url("/api/invoke/get_symbol_session")).header("cookie", &cookie).header("accept-encoding", "br").body(body).send().await.unwrap();
    assert!(r.headers().get("content-encoding").is_none());
    let r = b.post(w.url("/api/invoke/get_symbol_session")).header("cookie", &cookie).header("accept-encoding", "gzip, deflate, br, zstd").body(body).send().await.unwrap();
    assert_eq!(r.headers()["content-encoding"], "gzip");
}

// ── REQ-WEBB-014 ──

#[tokio::test]
async fn req_webb_014_a1_a2_metrics_on_their_own_listener_only() {
    let w = web("web").await;
    let b = browser();
    // On the public port: the sign-in gate.
    assert_eq!(b.get(w.url("/metrics")).send().await.unwrap().status(), 302);
    let cookie = w.sign_in(&b).await;
    let big = format!("{{\"symbol\":\"{}\"}}", "x".repeat(70 * 1024));
    assert_eq!(w.invoke(&b, Some(&cookie), "get_ticker_info", &big).await.status(), 413);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let m = metrics_router(w.state.clone());
    tokio::spawn(async move { axum::serve(listener, m).await });
    let r = b.get(format!("http://{address}/metrics")).send().await.unwrap();
    assert!(r.headers()["content-type"].to_str().unwrap().starts_with("text/plain"));
    let text = r.text().await.unwrap();
    assert!(text.contains("opentrader_refused_total{reason=\"body_size\"} 1"), "{text}");
    assert!(text.contains("opentrader_http_responses_total{route=\"invoke\",status=\"413\"} 1"), "{text}");
    assert!(text.contains("opentrader_cache_cap_bytes ") && text.contains("opentrader_sessions 1"));
    assert!(!text.contains("127.0.0.1") && !text.contains("asha"), "{text}");
}

// ── REQ-WEBB-016 ──

fn configured() -> Health {
    Health {
        static_dir: Some(built_frontend()),
        hub_address: true,
        hub_token: true,
        sign_in: true,
        session_key: true,
        cache_dir: Some(std::env::temp_dir().join(format!("ot-cache-{}", hub_oauth_id()))),
        gateway_token: Some(true),
    }
}

#[tokio::test]
async fn req_webb_016_a1_a2_health_answers_without_a_session() {
    let w = web_with("web", Lifetimes::default(), true, |s| s.health = configured()).await;
    let r = browser().get(w.url("/api/health")).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let w = web_with("web", Lifetimes::default(), true, |s| s.health = Health { gateway_token: Some(false), ..configured() }).await;
    let r = browser().get(w.url("/api/health")).send().await.unwrap();
    assert_eq!(r.status(), 503);
    let body = r.text().await.unwrap();
    assert!(body.contains("OpenTrader gateway token"), "{body}");
    assert!(!body.contains("mdh_server_token") && !body.contains(&w.hub) && !body.contains("example"), "{body}");
    // Each piece names itself.
    for (h, name) in [
        (Health { static_dir: None, ..configured() }, "built frontend"),
        (Health { hub_token: false, ..configured() }, "hub token"),
        (Health { hub_address: false, ..configured() }, "hub address"),
        (Health { sign_in: false, ..configured() }, "sign-in configuration"),
        (Health { session_key: false, ..configured() }, "session key"),
    ] {
        assert_eq!(h.missing(), [name]);
    }
}

#[cfg(unix)]
#[test]
fn req_webb_016_a3_a_read_only_cache_folder_is_unhealthy() {
    use std::os::unix::fs::PermissionsExt;
    let h = configured();
    let dir = h.cache_dir.clone().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let missing = h.missing();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    // root writes anywhere: meaningful for another user only (the image runs as nobody).
    if std::env::var("USER").is_ok_and(|u| u == "root") {
        return;
    }
    assert_eq!(missing, ["writable cache folder"]);
}

// ── REQ-WEBB-010.A2, REQ-WEBB-011.A2/A3 ──

#[tokio::test(start_paused = true)]
async fn req_webb_010_a2_a_body_that_does_not_arrive_in_30_seconds_answers_408() {
    let address = testing::serve(state()).await;
    let answer = ask(address, "POST /api/invoke/server_clock HTTP/1.1\r\nHost: test\r\nConnection: close\r\nContent-Length: 10\r\n\r\n{".into()).await;
    assert!(answer.starts_with("HTTP/1.1 408"), "{answer}");
}

#[tokio::test]
async fn req_webb_011_a2_a3_a_4_kb_message_is_taken_and_one_byte_more_is_not() {
    use futures_util::SinkExt;
    let address = testing::serve(state()).await;
    let url = format!("ws://{address}/api/events?client=a");
    let mut ws = connect_ws(&url).await.unwrap();
    ws.send("x".repeat(4096).into()).await.unwrap();
    // Still open: a ping is answered.
    ws.send(tokio_tungstenite::tungstenite::Message::Ping(vec![1].into())).await.unwrap();
    let pong = tokio::time::timeout(Duration::from_secs(2), ws.next()).await.unwrap().unwrap().unwrap();
    assert!(pong.is_pong(), "{pong:?}");
    let mut ws = connect_ws(&url).await.unwrap();
    ws.send("x".repeat(4097).into()).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                Some(Ok(m)) if m.is_close() => return,
                Some(Ok(_)) => {}
                _ => return,
            }
        }
    });
    assert!(end.await.is_ok());
}

// ── REQ-WEBB-020 ──

#[tokio::test]
async fn req_webb_020_a1_a4_hub_calls_carry_the_users_token_and_stop_with_the_session() {
    let w = web("web sync:rw").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let batch = r#"{"app_version":"0.4.42","os":"Linux","events":[{"event":"screener_opened","timestamp":"2026-12-26T10:00:00Z","properties":{}}]}"#;
    let r = b.post(w.url("/hub/v1/app-events")).header("cookie", &cookie).header("content-type", "application/json").body(batch).send().await.unwrap();
    assert_eq!(r.status(), 202);
    let sent = w.stub.app_events.locked().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "Bearer mdh_live_access0", "the user's token, not the server's");
    assert_eq!(sent[0].1, batch);
    // After the session ends: 401, nothing sent.
    b.post(w.url("/hub-auth/sign-out")).header("cookie", &cookie).send().await.unwrap();
    let r = b.post(w.url("/hub/v1/app-events")).header("cookie", &cookie).body(batch).send().await.unwrap();
    assert_eq!(r.status(), 401);
    assert_eq!(w.stub.app_events.locked().len(), 1);
}

#[tokio::test]
async fn req_webb_020_a3_indian_symbols_are_not_streamed_from_the_gateway() {
    let state: Shared = Arc::new(state());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = api(state.clone());
    tokio::spawn(async move { axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await });
    let _ws = connect_ws(&format!("ws://{address}/api/events?client=a")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let subscribe = |symbol: &str| {
        let body = format!(r#"{{"pane":"p1","symbol":"{symbol}"}}"#);
        ask(address, format!("POST /api/invoke/set_chart_subscription HTTP/1.1\r\nHost: test\r\nConnection: close\r\nx-opentrader-client: a\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
    };
    // The stream is not running in the tests: the answer is the stream's error; what was kept is checked.
    subscribe("NASDAQ:AAPL").await;
    assert_eq!(state.clients.connected("a").unwrap().locked().charts.get("p1").map(String::as_str), Some("NASDAQ:AAPL"));
    subscribe("NSE:RELIANCE").await;
    assert!(state.clients.connected("a").unwrap().locked().charts.get("p1").is_none(), "no gateway stream for an Indian listing");
}

// REQ-WEBB-020.A3: the public server's `/hub-stream/rt` is behind the sign-in gate, and a session whose grant lacks
// `stream:rt` (`WebSession::has_scope`) is refused 403: the server opens no stream to the hub for that user; a
// session with `stream:rt` gets the stream, which the server opens with that user's token.
#[tokio::test]
async fn req_webb_020_a3_the_stream_needs_stream_rt_after_the_sign_in_gate() {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    // Signed out: refused by the gate before any upgrade.
    let w = web("web").await;
    let answer = head_of(w.address, ws_request("/hub-stream/rt", None)).await;
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    // Signed in without stream:rt: 403, nothing opened at the hub.
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let answer = head_of(w.address, ws_request("/hub-stream/rt", Some(&cookie))).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(w.stub.stream_texts.locked().is_empty(), "no stream opened for the user");
    // With stream:rt: the stream opens with the user's token.
    let w = web("web stream:rt").await;
    let cookie = w.sign_in(&b).await;
    let mut req = format!("ws://{}/hub-stream/rt", w.address).into_client_request().unwrap();
    req.headers_mut().insert("cookie", cookie.parse().unwrap());
    req.headers_mut().insert("origin", "https://app.hub.example".parse().unwrap());
    let (_page, _) = tokio_tungstenite::connect_async(req).await.expect("the stream opens");
    for _ in 0..50 {
        if !w.stub.stream_texts.locked().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(w.stub.stream_texts.locked().first().map(String::as_str), Some(r#"{"op":"auth","token":"mdh_live_access0"}"#));
}


// ── REQ-WEBB-021 ──

// REQ-WEBB-021.A1, A2: the search of the browser version lists the hub's Indian listings, the closed one as its own
// line with its day, read with the signed-in user's token; the gateway's failure (no gateway token here) keeps them.
#[tokio::test]
async fn req_webb_021_a1_a2_search_lists_the_hubs_indian_listings_with_the_users_token() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = w.invoke(&b, Some(&cookie), "search_tickers", r#"{"query":"RELI","typeFilter":null}"#).await;
    assert_eq!(r.status(), 200);
    let rows: Vec<serde_json::Value> = r.json().await.unwrap();
    let india: Vec<&serde_json::Value> = rows.iter().filter(|r| r["locale"] == "in").collect();
    assert_eq!(india.len(), 2, "{rows:?}");
    assert_eq!((india[0]["ticker"].as_str(), india[0]["exchange"].as_str(), india[0]["closed"].as_str()), (Some("RELIANCE"), Some("NSE"), None));
    assert_eq!((india[1]["ticker"].as_str(), india[1]["closed"].as_str()), (Some("XYZ"), Some("2019-03-15")));
    let searches = w.stub.searches.locked().clone();
    assert_eq!(searches.len(), 1);
    assert!(searches[0].starts_with("Bearer mdh_live_access0 "), "the user's token, not the server's: {searches:?}");
    assert!(searches[0].contains("search=RELI"), "{searches:?}");
    // A query naming another exchange does not ask the hub.
    w.invoke(&b, Some(&cookie), "search_tickers", r#"{"query":"NASDAQ:AAPL","typeFilter":null}"#).await;
    assert_eq!(w.stub.searches.locked().len(), 1);
}

// REQ-WEBB-021.A2: a hub without the server's token still answers the search with the user's.
#[tokio::test]
async fn req_webb_021_a2_search_needs_no_server_hub_token() {
    let w = web_with("web", Lifetimes::default(), false, |_| {}).await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = w.invoke(&b, Some(&cookie), "search_tickers", r#"{"query":"NSE:RELI","typeFilter":null}"#).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.contains("\"RELIANCE\"") && !body.contains("mdh_live_access"), "{body}");
}

// REQ-WEBB-021.A3: a closed listing charts daily bars only, none after its last session.
#[tokio::test]
async fn req_webb_021_a3_a_closed_listing_charts_its_daily_bars_only() {
    let w = web("web").await;
    let b = browser();
    let cookie = w.sign_in(&b).await;
    let r = w.invoke(&b, Some(&cookie), "get_minute_history", r#"{"symbol":"NSE:XYZ~20190315","days":2,"intervalMin":5,"adjusted":true}"#).await;
    assert_eq!(r.status(), 200);
    assert!(w.stub.market_paths.locked().is_empty(), "no minute bars asked for a closed listing");
    let r = w.invoke(&b, Some(&cookie), "get_daily_history", r#"{"symbol":"NSE:XYZ~20190315","days":30,"adjusted":true}"#).await;
    assert_eq!(r.status(), 200);
    assert_eq!(w.stub.market_paths.locked().as_slice(), ["bars/NSE:XYZ~20190315"]);
}

// ── REQ-WEBB-023 ──

/// A tab of a signed-in browser: its event socket open (as the page holds it) and its calls named with its client id.
struct Tab {
    ws: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    cookie: String,
}

async fn tab(w: &Web, b: &reqwest::Client) -> Tab {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let cookie = w.sign_in(b).await;
    let mut req = format!("ws://{}/api/events?client=tab", w.address).into_client_request().unwrap();
    req.headers_mut().insert("cookie", cookie.parse().unwrap());
    let (ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    Tab { ws, cookie }
}

impl Web {
    async fn call(&self, b: &reqwest::Client, t: &Tab, command: &str, body: serde_json::Value) -> (u16, String) {
        let r = b
            .post(self.url(&format!("/api/invoke/{command}")))
            .header("content-type", "application/json")
            .header("cookie", &t.cookie)
            .header(crate::clients::CLIENT_HEADER, "tab")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

fn scan_of(columns: &[&str]) -> serde_json::Value {
    serde_json::json!({ "key": "hub:IN", "req": { "columns": columns, "filter": [], "sort": null, "range": [0, 50], "tickers": null } })
}

/// The value of `column` (its index in the scan's columns) of `ticker`'s row.
fn cell(answer: &str, ticker: &str, column: usize) -> serde_json::Value {
    let v: serde_json::Value = serde_json::from_str(answer).unwrap();
    v["rows"].as_array().unwrap().iter().find(|r| r["s"] == ticker).map(|r| r["d"][column].clone()).unwrap_or_else(|| panic!("{ticker} in {answer}"))
}

// REQ-WEBB-023.A1: signed in, hub:IN is listed and scans the state read with the visitor's token; its fields are the
// state's; with neither a visitor's nor the server's hub token, no market; no answer holds a token.
#[tokio::test]
async fn req_webb_023_a1_the_hubs_india_market_with_the_users_token() {
    let w = web("web rest:read").await;
    let b = browser();
    let t = tab(&w, &b).await;
    let (status, markets) = w.call(&b, &t, "plugin_screener_markets", serde_json::json!({})).await;
    assert_eq!(status, 200);
    let m: serde_json::Value = serde_json::from_str(&markets).unwrap();
    assert_eq!(m, serde_json::json!([{"key": "hub:IN", "plugin": "hub", "pluginName": "Market data hub", "market": "IN"}]));
    let (status, opened) = w.call(&b, &t, "plugin_screener_open", serde_json::json!({"key": "hub:IN", "owner": "main:screener"})).await;
    assert_eq!(status, 200, "{opened}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&opened).unwrap()["rows"], 3);
    let (status, scanned) = w.call(&b, &t, "plugin_screener_scan", scan_of(&["name", "RSI"])).await;
    assert_eq!(status, 200, "{scanned}");
    assert_eq!(cell(&scanned, "NSE:RELIANCE", 1), serde_json::json!(55.1));
    let states = w.stub.india_states.locked().clone();
    assert!(states[0].starts_with("Bearer mdh_live_access0|"), "the visitor's token, not the server's: {states:?}");
    let (_, fields) = w.call(&b, &t, "plugin_screener_fields", serde_json::json!({"key": "hub:IN"})).await;
    let fields: Vec<serde_json::Value> = serde_json::from_str(&fields).unwrap();
    let available = |id: &str| fields.iter().find(|f| f["id"] == id).map(|f| f["available"].clone());
    assert_eq!(available("RSI"), Some(serde_json::json!(true)));
    assert_eq!(available("Aroon.Up"), Some(serde_json::json!(false)), "a field the state lacks is not offered");
    let (_, values) = w.call(&b, &t, "plugin_screener_values", serde_json::json!({"key": "hub:IN", "field": "name"})).await;
    assert!(values.contains("NSE:INFY"), "{values}");
    // Another market is no plugin's.
    assert_eq!(w.call(&b, &t, "plugin_screener_scan", serde_json::json!({"key": "zerodha:IN", "req": {"columns": [], "filter": [], "sort": null, "range": [0, 1], "tickers": null}})).await.0, 404);
    for answer in [&markets, &opened, &scanned] {
        assert!(!answer.contains("mdh_"), "{answer}");
    }
    // No hub for the visitor: no market.
    let w = web_with("web", Lifetimes::default(), false, |s| {
        s.hub = None;
        s.open_access = true;
    })
    .await;
    let r = w.invoke(&b, None, "plugin_screener_markets", "{}").await;
    assert_eq!(r.text().await.unwrap(), "[]");
}

// REQ-WEBB-023.A2: one read for panels opening within the recheck time; the next sends the ETag and a 304 keeps the
// rows; 403 market_not_allowed drops hub:IN from the account's markets.
#[tokio::test]
async fn req_webb_023_a2_the_state_is_kept_by_its_etag_and_refusals_stop_it() {
    let w = web("web rest:read").await;
    let b = browser();
    let t = tab(&w, &b).await;
    for owner in ["main:screener", "watchlist:metrics"] {
        assert_eq!(w.call(&b, &t, "plugin_screener_open", serde_json::json!({"key": "hub:IN", "owner": owner})).await.0, 200);
    }
    assert_eq!(w.call(&b, &t, "plugin_screener_scan", scan_of(&["close"])).await.0, 200);
    assert_eq!(w.stub.india_states.locked().len(), 1, "one read");
    let mut headers = HeaderMap::new();
    headers.insert("cookie", t.cookie.parse().unwrap());
    let who = hub_screener::who(&w.state, &headers).await.unwrap();
    assert_eq!(w.state.india.check_at(&who, Duration::ZERO).await, hub_screener::Outcome::Unchanged);
    assert!(w.stub.india_states.locked()[1].contains("|\"s1\"|"), "the ETag sent back");
    let (_, scanned) = w.call(&b, &t, "plugin_screener_scan", scan_of(&["close"])).await;
    assert_eq!(cell(&scanned, "NSE:INFY", 0), serde_json::json!(1600.0), "the copy kept");
    *w.stub.india_status.locked() = 403;
    assert_eq!(w.state.india.check_at(&who, Duration::ZERO).await, hub_screener::Outcome::NotAllowed);
    assert_eq!(w.call(&b, &t, "plugin_screener_markets", serde_json::json!({})).await.1, "[]");
    assert_eq!(w.state.india.check_at(&who, Duration::ZERO).await, hub_screener::Outcome::Skipped, "not asked again");
    // Without a copy, a watchlist's few symbols are read by full ticker.
    let w = web("web rest:read").await;
    let t = tab(&w, &b).await;
    let body = serde_json::json!({ "key": "hub:IN", "req": { "columns": ["RSI"], "filter": [], "sort": null, "range": [0, 5], "tickers": ["NSE:INFY", "NASDAQ:AAPL"] } });
    *w.stub.india_status.locked() = 0;
    let who = hub_screener::who(&w.state, &{
        let mut h = HeaderMap::new();
        h.insert("cookie", t.cookie.parse().unwrap());
        h
    })
    .await
    .unwrap();
    assert!(w.state.india.held(&who).is_none());
    let state = w.state.india.subset(&who, &["NSE:INFY".into(), "NASDAQ:AAPL".into()]).await.unwrap();
    assert_eq!(state.tickers.len(), 1);
    assert!(w.stub.india_states.locked().last().unwrap().ends_with("|NSE:INFY"), "{:?}", w.stub.india_states.locked());
    let (status, scanned) = w.call(&b, &t, "plugin_screener_scan", body).await;
    assert_eq!((status, cell(&scanned, "NSE:INFY", 0)), (200, serde_json::json!(48.0)));
}

// REQ-WEBB-023.A3: the shown rows are read from the hub's bulk snapshots with the visitor's token, the tab is told, and
// the next scan shows the snapshot's price; a row not shown keeps the state's; closing the panel ends the reads.
#[tokio::test]
async fn req_webb_023_a3_the_shown_rows_are_live() {
    use futures_util::StreamExt;
    let w = web("web rest:read").await;
    let b = browser();
    let mut t = tab(&w, &b).await;
    assert_eq!(w.call(&b, &t, "plugin_screener_open", serde_json::json!({"key": "hub:IN", "owner": "main:screener"})).await.0, 200);
    let shown = serde_json::json!({"key": "hub:IN", "owner": "main:screener", "tickers": ["NSE:RELIANCE"]});
    assert_eq!(w.call(&b, &t, "plugin_screener_visible", shown).await.0, 200);
    let told = tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(Ok(m)) = t.ws.next().await {
            if let Ok(text) = m.to_text() {
                let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
                if v["event"] == "plugin-screener-update" {
                    return v["payload"]["key"].clone();
                }
            }
        }
        serde_json::Value::Null
    })
    .await
    .expect("the tab is told");
    assert_eq!(told, "hub:IN");
    let snaps = w.stub.snapshots.locked().clone();
    assert_eq!(snaps.len(), 1, "{snaps:?}");
    assert!(snaps[0].starts_with("Bearer mdh_live_access0 tickers=NSE%3ARELIANCE"), "the shown row only, the visitor's token: {snaps:?}");
    let (_, scanned) = w.call(&b, &t, "plugin_screener_scan", scan_of(&["close"])).await;
    assert_eq!(cell(&scanned, "NSE:RELIANCE", 0), serde_json::json!(2961.4));
    assert_eq!(cell(&scanned, "NSE:INFY", 0), serde_json::json!(1600.0), "a row not shown keeps the state's");
    assert_eq!(w.call(&b, &t, "plugin_screener_close", serde_json::json!({"key": "hub:IN", "owner": "main:screener"})).await.0, 200);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.state.india.tabs_open(), 0, "the reads end with the last panel");
}
