//! The desktop app's hub client against a running market data hub (scripts/e2e-hub/run.sh): the hub e2e stack in
//! native mode, a seeded user with `stream:rt` and `sync:rw`. Ignored unless asked for:
//!
//!   OPENTRADER_E2E_HUB=http://127.0.0.1:25088 OPENTRADER_E2E_USER=<email> OPENTRADER_E2E_PASSWORD=<password> \
//!   OPENTRADER_E2E_NATS=127.0.0.1:25422 cargo test --lib hub_e2e -- --ignored --nocapture
//!
//! OPENTRADER_E2E_DATA=real (run.sh E2E_HUB_DATA=real): the stack holds real data (the hub's dhan-batch.sh), so the
//! seed-only values (its quote, its Muhurat row, Republic Day 2027) are checked by shape; OPENTRADER_E2E_RELIANCE_TOKEN
//! is RELIANCE's instrument token there (default the seed's 2885), the NATS subjects the live check publishes on.
//!
//! Covers the loopback sign-in (specs/hub-sign-in.md, scripted: the portal's login and consent are made by an HTTP
//! client in place of the browser), the Market API client (india-hub-market.md), account sync's calls
//! (account-sync.md) and the live task on the hub's real-time stream (hub-live-stream.md), fed by trades, bars and
//! quotes published to the hub's NATS as the realtime loader publishes them.
use crate::hub_session::{Hub, HubSessionView, Vault};
use opentrader_core::data::market_stream::hub::{spawn_hub, HubConfig, HubSnap, HubSource, HubTier, Timing};
use opentrader_core::data::market_stream::{ChartQuote, SubscribeMsg};
use opentrader_core::sync::LockExt;
use futures_util::future::BoxFuture;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

struct MemVault(Mutex<Option<String>>);
impl Vault for MemVault {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.0.locked().clone())
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.locked() = Some(value.to_string());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.0.locked() = None;
        Ok(())
    }
}

/// A browser without a cookie store of its own: the portal's cookies kept here, redirects not followed.
struct Browser {
    c: reqwest::Client,
    cookies: Mutex<Vec<(String, String)>>,
}

impl Browser {
    fn new() -> Self {
        Browser { c: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap(), cookies: Mutex::default() }
    }
    fn header(&self) -> String {
        self.cookies.locked().iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.cookies.locked().iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }
    fn keep(&self, r: &reqwest::Response) {
        for v in r.headers().get_all("set-cookie") {
            let kv = v.to_str().unwrap_or("").split(';').next().unwrap_or("");
            if let Some((k, v)) = kv.split_once('=') {
                let mut c = self.cookies.locked();
                c.retain(|(x, _)| x != k.trim());
                c.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    async fn send(&self, method: reqwest::Method, url: &str, json: Option<serde_json::Value>) -> reqwest::Response {
        if method != reqwest::Method::GET && self.cookie("XSRF-TOKEN").is_none() {
            let origin = reqwest::Url::parse(url).unwrap().origin().ascii_serialization();
            let r = self.c.get(format!("{origin}/api/meta")).send().await.unwrap();
            self.keep(&r);
        }
        let mut b = self.c.request(method, url).header("cookie", self.header());
        if let Some(x) = self.cookie("XSRF-TOKEN") {
            b = b.header("x-xsrf-token", x);
        }
        if let Some(j) = json {
            b = b.json(&j);
        }
        let r = b.send().await.unwrap();
        self.keep(&r);
        r
    }
}

/// What a browser does with the authorize URL: signed in to the portal, consent given; the loopback answer reached.
async fn approve(hub: String, email: String, password: String, authorize: String) -> Result<(), String> {
    let b = Browser::new();
    let r = b.send(reqwest::Method::POST, &format!("{hub}/api/auth/login"), Some(serde_json::json!({"email": email, "password": password}))).await;
    if r.status() != 200 {
        return Err(format!("portal login: {}", r.status()));
    }
    let r = b.send(reqwest::Method::GET, &authorize, None).await;
    let loc = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let id = loc.split("request=").nth(1).ok_or(format!("authorize: {} {loc}", r.status()))?.to_string();
    let r = b
        .send(reqwest::Method::POST, &format!("{hub}/api/oauth/requests/{id}"), Some(serde_json::json!({"approve": true, "markets": ["IN"]})))
        .await;
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let back = v["redirect"].as_str().ok_or(format!("consent: {v}"))?.to_string();
    if !back.starts_with("http://127.0.0.1:") || !back.contains("/hub-auth?") {
        return Err(format!("not the loopback answer: {back}"));
    }
    reqwest::get(&back).await.map_err(|e| e.to_string())?;
    Ok(())
}

/// The events the live task emitted.
#[derive(Default)]
struct Rec(Mutex<Vec<(&'static str, serde_json::Value)>>);
impl opentrader_core::host::Host for Rec {
    fn emit_value(&self, name: &'static str, payload: serde_json::Value) {
        self.0.locked().push((name, payload));
    }
}
impl Rec {
    fn of(&self, name: &str) -> Vec<serde_json::Value> {
        self.0.locked().iter().filter(|(n, _)| *n == name).map(|(_, v)| v.clone()).collect()
    }
}

/// The live task's source: the signed-in session's token and scopes, as hub_live.rs `Desktop` gives them.
struct Session {
    hub: Arc<Hub>,
    address: String,
    cfg: watch::Sender<HubConfig>,
}
impl HubSource for Session {
    fn config(&self) -> watch::Receiver<HubConfig> {
        self.cfg.subscribe()
    }
    fn token(&self, address: &str) -> BoxFuture<'static, Option<String>> {
        let (hub, address) = (self.hub.clone(), address.to_string());
        Box::pin(async move { hub.bearer(&address, None).await })
    }
    fn snapshots(&self, tickers: Vec<String>) -> BoxFuture<'static, Result<Vec<HubSnap>, String>> {
        let address = self.address.clone();
        Box::pin(async move { crate::hub_market::live_snapshots(&address, "", &tickers).await })
    }
    fn quote(&self, ticker: String) -> BoxFuture<'static, Result<ChartQuote, String>> {
        let address = self.address.clone();
        Box::pin(async move {
            let r = crate::hub_market::route_for(Some(&address), Some("session"), &ticker).ok_or("not a hub symbol")?;
            crate::hub_market::quote(&r).await
        })
    }
}

/// Core NATS publish over TCP, as the hub's realtime loader does (fire-and-forget).
async fn nats_publish(addr: &str, messages: &[(String, String)]) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(addr).await.expect("nats");
    let mut out = String::from("CONNECT {\"verbose\":false}\r\n");
    for (subject, payload) in messages {
        out.push_str(&format!("PUB {subject} {}\r\n{payload}\r\n", payload.len()));
    }
    out.push_str("PING\r\n");
    s.write_all(out.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 4096];
    let mut seen = String::new();
    while !seen.contains("PONG") {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf)).await.expect("PONG").unwrap();
        seen.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
}

async fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let until = tokio::time::Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(tokio::time::Instant::now() < until, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a running hub: scripts/e2e-hub/run.sh"]
async fn the_desktop_hub_client_against_a_running_hub() {
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set (scripts/e2e-hub/run.sh sets it)"));
    let (address, email, password, nats) = (env("OPENTRADER_E2E_HUB"), env("OPENTRADER_E2E_USER"), env("OPENTRADER_E2E_PASSWORD"), env("OPENTRADER_E2E_NATS"));
    let real = std::env::var("OPENTRADER_E2E_DATA").is_ok_and(|v| v == "real");
    let rel = std::env::var("OPENTRADER_E2E_RELIANCE_TOKEN").unwrap_or_else(|_| "2885".into());
    let mut passed = 0;

    // ── sign-in: loopback OAuth, the portal's login and consent scripted ──
    let views: Arc<Mutex<Vec<HubSessionView>>> = Arc::default();
    let seen = views.clone();
    let hub = Hub::new(Box::new(MemVault(Mutex::new(None))), Box::new(move |v| seen.locked().push(v.clone())));
    let (a, e, p) = (address.clone(), email.clone(), password.clone());
    let approved: Arc<Mutex<Option<tokio::task::JoinHandle<Result<(), String>>>>> = Arc::default();
    let handle = approved.clone();
    let view = hub
        .sign_in(&address, move |url| {
            *handle.locked() = Some(tokio::spawn(approve(a, e, p, url.to_string())));
            Ok(())
        })
        .await
        .expect("sign-in");
    let task = approved.locked().take().unwrap();
    task.await.unwrap().expect("the scripted browser");
    assert!(view.signed_in && view.email.as_deref() == Some(email.as_str()), "{view:?}");
    assert!(view.scopes.iter().any(|s| s == "stream:rt") && view.scopes.iter().any(|s| s == "sync:rw"), "{view:?}");
    assert!(views.locked().iter().any(|v| v.signed_in), "the windows were told");
    let token = hub.bearer(&address, None).await.expect("a session token");
    assert!(!format!("{view:?}").contains(&token), "no token in the view");
    crate::hub_session::install_for_tests(hub.clone());
    passed += 1;
    eprintln!("  ok   [desktop] loopback sign-in, scopes {:?}", view.scopes);

    // ── Market API client: calls carry the session's token ──
    let route = |s: &str| crate::hub_market::route_for(Some(&address), Some("session"), s).unwrap();
    let info = crate::hub_market::ticker_info(&route("NSE:RELIANCE")).await.expect("ticker info");
    assert_eq!(info.currency.as_deref(), Some("INR"), "{:?}", serde_json::to_string(&info));
    let snap = crate::hub_market::snapshot(&route("NSE:RELIANCE")).await.expect("snapshot");
    assert!(snap.last > 0.0, "{:?}", serde_json::to_string(&snap));
    let q = crate::hub_market::quote(&route("NSE:RELIANCE")).await.expect("quote");
    if real {
        // a closed day: no realtime quote (each empty side is sent as 0, chart_quote), or a real one
        let (b, a) = (q.bid.unwrap_or(0.0), q.ask.unwrap_or(0.0));
        assert!((b == 0.0 && a == 0.0) || (b > 0.0 && a >= b), "{q:?}");
    } else {
        assert_eq!((q.bid, q.ask), (Some(100.5), Some(100.6)), "{q:?}");
    }
    let daily = crate::hub_market::daily(&route("NSE:RELIANCE"), 4000).await.expect("daily bars");
    assert!(!daily.is_empty());
    // INFY's bars were corrected (the stack's seed): its daily read goes through the corrected check.
    assert!(!crate::hub_market::daily(&route("NSE:INFY"), 4000).await.expect("INFY daily").is_empty());
    // The session follows the hub's NSE calendar (the stack's seed: Christmas, Republic Day, a Muhurat session).
    let session = crate::hub_market::session(&route("NSE:RELIANCE")).await;
    if real {
        // NSE's own list as the hub's reference job loads it
        assert!(session.holidays.contains("20261225"), "{}", session.holidays);
    } else {
        assert!(session.holidays.contains("20261225") && session.holidays.contains("20270126"), "{}", session.holidays);
        assert_eq!(session.corrections, "1800-1915:20261108");
    }
    passed += 1;
    eprintln!(
        "  ok   [desktop] market: details, snapshot ({}), quote {:?}/{:?}, {} daily bars, holidays {}",
        snap.last, q.bid, q.ask, daily.len(), session.holidays
    );

    // ── account sync's calls ──
    let call = |m: &'static str, path: &'static str, body: Option<serde_json::Value>| {
        let a = address.clone();
        async move { crate::hub_sync::hub_sync_call(a, m.into(), path.into(), body.map(|b| b.to_string())).await.expect(path) }
    };
    let st = call("GET", "/app/v1/sync/state", None).await;
    assert_eq!(st.status, 200, "{st:?}");
    let s: serde_json::Value = serde_json::from_str(&st.body).unwrap();
    let w = call("POST", "/app/v1/sync", Some(serde_json::json!({"since": s["rev"], "epoch": s["epoch"], "changes": [{"key": "ot:theme", "value": "\"dark\""}]}))).await;
    assert_eq!(w.status, 200, "{w:?}");
    let r = call("GET", "/app/v1/sync?since=0", None).await;
    assert!(r.status == 200 && r.body.contains("ot:theme"), "{r:?}");
    let d = call("DELETE", "/app/v1/sync", None).await;
    assert_eq!(d.status, 200, "{d:?}");
    passed += 1;
    eprintln!("  ok   [desktop] sync: state, write, read back, delete");

    // ── the company page's reads with the session (specs/fundamentals-view.md REQ-FUND-VIEW-014.A5) ──
    // This user is not the hub's owner: the hub's 404 not_found, shown as "no data", whatever pasted token is saved.
    let company = std::env::var("OPENTRADER_E2E_COMPANY").unwrap_or_else(|_| "NSE:RELIANCE".into());
    let e = crate::hub::fetch_via(Some(&hub), &address, "mdh_live_pasted_not_used", &company).await.unwrap_err();
    assert_eq!(e.code, "no_data", "{e:?}");
    assert_eq!(crate::hub::fetch_companies_via(Some(&hub), &address, "").await.unwrap_err().code, "no_data");
    passed += 1;
    eprintln!("  ok   [desktop] fundamentals: a user who is not the owner gets no data for {company}");
    if let (Ok(owner), Ok(owner_password)) = (std::env::var("OPENTRADER_E2E_OWNER"), std::env::var("OPENTRADER_E2E_OWNER_PASSWORD")) {
        let oh = Hub::new(Box::new(MemVault(Mutex::new(None))), Box::new(|_| {}));
        let (a, e, p) = (address.clone(), owner.clone(), owner_password);
        let approved: Arc<Mutex<Option<tokio::task::JoinHandle<Result<(), String>>>>> = Arc::default();
        let handle = approved.clone();
        oh.sign_in(&address, move |url| {
            *handle.locked() = Some(tokio::spawn(approve(a, e, p, url.to_string())));
            Ok(())
        })
        .await
        .expect("the owner's sign-in");
        let task = approved.locked().take().unwrap();
        task.await.unwrap().expect("the scripted browser (owner)");
        let f = crate::hub::fetch_via(Some(&oh), &address, "", &company).await.expect("the owner's company");
        let values: usize = f.financials.values().flat_map(|b| b.values()).map(Vec::len).sum();
        assert!(!f.companies.is_empty() && values > 0, "{company}: {} companies, {values} values", f.companies.len());
        assert_eq!(f.exchanges.first().map(String::as_str), Some("NSE"), "{:?}", f.exchanges);
        let list = crate::hub::fetch_companies_via(Some(&oh), &address, "").await.expect("the owner's list");
        assert!(list.iter().any(|c| c.listing == company), "{company} in the Markets list");
        passed += 1;
        eprintln!("  ok   [desktop] fundamentals: the owner reads {company} ({values} values, exchanges {:?}) and the Markets list ({})", f.exchanges, list.len());
    } else {
        eprintln!("  skip [desktop] fundamentals as the owner: OPENTRADER_E2E_OWNER is not set");
    }

    // ── the live task on the hub's real-time stream ──
    let rec = Arc::new(Rec::default());
    let source = Arc::new(Session {
        hub: hub.clone(),
        address: address.clone(),
        cfg: watch::channel(HubConfig { address: Some(address.clone()), stream_rt: Some(view.scopes.iter().any(|s| s == "stream:rt")), epoch: 1 }).0,
    });
    let timing = Timing { poll_every: Duration::from_secs(60), stream_poll_every: Duration::from_secs(60), ..opentrader_core::data::market_stream::hub::TIMING };
    let live = spawn_hub(rec.clone(), source, timing);
    live.tx.send(SubscribeMsg::SetChart { owner: "main:0".into(), symbol: Some("NSE:RELIANCE".into()) }).await.unwrap();
    let mut tier = live.tier.clone();
    wait_for("the real-time tier", 20, || *tier.borrow_and_update() == HubTier::Realtime).await;
    tokio::time::sleep(Duration::from_millis(500)).await; // the subscribe answered
    let now = chrono::Utc::now().timestamp_millis();
    let minute = now - now % 60_000;
    nats_publish(&nats, &[
        (format!("mdh.rt.dhan.{rel}.trade"), format!(r#"{{"p":104.25,"s":3,"t":{now}}}"#)),
        (format!("mdh.rt.dhan.{rel}.bar"), format!(r#"{{"o":104,"h":105,"l":103.5,"c":104.25,"v":7,"closed":false,"t":{minute}}}"#)),
        (format!("mdh.rt.dhan.{rel}.quote"), format!(r#"{{"bp":104.2,"bs":20,"ap":104.3,"as":15,"t":{now}}}"#)),
    ])
    .await;
    wait_for("the trade, bar and quote", 10, || {
        rec.of("trade-tick").iter().any(|t| t["symbol"] == "NSE:RELIANCE" && t["price"] == 104.25)
            && !rec.of("chart-aggregate").is_empty()
            && rec.of("chart-quote").iter().any(|q| q["bid"] == 104.2)
    })
    .await;
    let events = format!("{:?}", rec.0.locked());
    assert!(!events.contains(&token), "no token in an event");
    passed += 1;
    eprintln!("  ok   [desktop] live: real-time tier, trade 104.25, forming bar, quote 104.2/104.3 from NATS");

    let out = hub.sign_out().await;
    assert!(!out.signed_in);
    passed += 1;
    eprintln!("  ok   [desktop] sign-out\ndesktop e2e: {passed} passed, 0 failed");
}
