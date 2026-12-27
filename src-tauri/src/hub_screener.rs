/*
 * The India screener state of the owner's market data hub (specs/india-hub-market.md REQ-INHUB-012..014): the
 * columns of the screener's India market, as the gateway's state file is the US market's.
 *
 * The state downloads in the background (REQ-INHUB-013, as upstream 03349998 does for the US state): 30 s after
 * launch, then every 15 minutes. The answer's ETag is kept with the copy and sent back as `If-None-Match`, so an
 * unchanged state costs a 304 (market-data-hub REQ-ISR-012). A token the hub does not allow India (403
 * `market_not_allowed`) stops the checks until the token changes; a hub still building it (503 `not_ready`) is asked
 * again after its `Retry-After`. Saving or forgetting the token drops the copy. A screener that opens during a
 * download waits for the copy that download writes.
 *
 * The copy is kept on disk beside the US state, with the ETag and a fingerprint of the token it was read with, so a
 * restart does not download it again and another token's copy is never shown.
 */
use opentrader_core::net::SharedClient;
use opentrader_core::screener::state::StateFile;
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::AppHandle;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(120)));

/// Wait after launch before the first check, so the charts load first.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often the copy is checked.
const RECHECK: Duration = Duration::from_secs(15 * 60);
/// A 503 without a usable `Retry-After`.
const NOT_READY_RETRY: Duration = Duration::from_secs(60);

/// The screener market the hub serves when no data plugin serves India.
pub const MARKET_KEY: &str = "hub:IN";

/// The copy held and what the next check does.
#[derive(Default)]
pub struct Copy {
    pub state: Option<Arc<StateFile>>,
    pub etag: Option<String>,
    /// The fingerprint of the token the copy was read with.
    token_id: Option<u64>,
    /// 403 `market_not_allowed`: no check until the token changes.
    pub blocked: bool,
    /// 503 `not_ready`: no check before then.
    pub retry_at: Option<Instant>,
    /// Bumped at each new copy (the tables built from it).
    pub version: u32,
    /// Why the last check failed; the copy held stays (specs/screener-plugin-markets.md REQ-SCREEN-MKT-011.A4).
    pub error: Option<String>,
}

static COPY: Mutex<Option<Copy>> = Mutex::new(None);
/// Held by a check while it runs: a screener opening then waits for the copy it writes.
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn with_copy<T>(f: impl FnOnce(&mut Copy) -> T) -> T {
    let mut c = COPY.locked();
    f(c.get_or_insert_with(Copy::default))
}

/// The state held (None until a check read one for the current token).
pub fn held() -> Option<(Arc<StateFile>, u32)> {
    with_copy(|c| c.state.clone().map(|s| (s, c.version)))
}

/// Why the last check of the state failed, while it has not succeeded since.
pub fn error() -> Option<String> {
    with_copy(|c| c.error.clone())
}

/// Whether the hub refused India to this token.
pub fn blocked() -> bool {
    with_copy(|c| c.blocked)
}

fn token_id(token: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    token.hash(&mut h);
    h.finish()
}

/// The token (or the hub address) was saved or forgotten: the copy, its ETag and a refusal are dropped, and the
/// next check asks afresh (REQ-INHUB-013.A2, A3).
pub fn token_changed() {
    with_copy(|c| *c = Copy { version: c.version.wrapping_add(1), ..Copy::default() });
    let _ = std::fs::remove_file(cache_path());
    WAKE.notify_one();
}

/// What a check did.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// A new copy (200).
    Updated,
    /// The copy is current (304).
    Unchanged,
    /// 403 `market_not_allowed`.
    NotAllowed,
    /// 503 `not_ready`, asked again after this long.
    NotReady(Duration),
    /// Not asked: refused before, or a 503's wait not over.
    Skipped,
    Failed(String),
}

#[derive(Deserialize)]
struct WireError {
    #[serde(default)]
    code: String,
}

/// One check of the state at `address` with `token` (REQ-INHUB-013).
#[cfg(test)]
pub async fn check(address: &str, token: &str) -> Outcome {
    check_as(address, token, token).await
}

/// One check of the state at `address` for `who` (the pasted token, or the signed-in account: the copy's owner),
/// sending `bearer` (REQ-INHUB-013).
pub async fn check_as(address: &str, who: &str, bearer: &str) -> Outcome {
    let token = bearer;
    let _turn = CHECKING.lock().await;
    let id = token_id(who);
    let etag = with_copy(|c| {
        if c.token_id.is_some_and(|t| t != id) {
            *c = Copy { version: c.version.wrapping_add(1), ..Copy::default() };
        }
        c.token_id = Some(id);
        if c.blocked || c.retry_at.is_some_and(|t| Instant::now() < t) {
            return Err(());
        }
        Ok(c.etag.clone().filter(|_| c.state.is_some()))
    });
    let Ok(etag) = etag else { return Outcome::Skipped };
    let mut req = CLIENT.get().get(format!("{address}/v1/screener/india/state")).bearer_auth(token);
    if let Some(e) = &etag {
        req = req.header(reqwest::header::IF_NONE_MATCH, e);
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(_) => return Outcome::Failed("India screener state: hub not reachable".into()),
    };
    let status = resp.status().as_u16();
    let new_etag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    let retry_after = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
    match status {
        304 => Outcome::Unchanged,
        200 => {
            let body = match resp.bytes().await {
                Ok(b) => b,
                Err(_) => return Outcome::Failed("India screener state: hub not reachable".into()),
            };
            let state: StateFile = match serde_json::from_slice(&body) {
                Ok(s) => s,
                Err(e) => return Outcome::Failed(format!("India screener state: unreadable hub answer: {e}")),
            };
            if let Err(e) = state.check() {
                return Outcome::Failed(format!("India screener state: {e}"));
            }
            save(&body, new_etag.as_deref(), id);
            with_copy(|c| {
                c.state = Some(Arc::new(state));
                c.etag = new_etag;
                c.version = c.version.wrapping_add(1);
            });
            Outcome::Updated
        }
        403 | 503 => {
            let code = resp.bytes().await.ok().and_then(|b| serde_json::from_slice::<WireError>(&b).ok()).map(|e| e.code).unwrap_or_default();
            if status == 403 && code == "market_not_allowed" {
                with_copy(|c| {
                    c.blocked = true;
                    c.state = None;
                });
                Outcome::NotAllowed
            } else if status == 503 {
                let wait = retry_after.map_or(NOT_READY_RETRY, Duration::from_secs);
                with_copy(|c| c.retry_at = Some(Instant::now() + wait));
                Outcome::NotReady(wait)
            } else {
                Outcome::Failed(format!("India screener state: hub answered HTTP {status}"))
            }
        }
        _ => Outcome::Failed(format!("India screener state: hub answered HTTP {status}")),
    }
}

/// Wait for a check running now (a screener opening during a download reads its copy).
pub async fn settled() {
    let _ = CHECKING.lock().await;
}

/// The rows of `tickers` (full `EXCHANGE:SYMBOL`) alone (`?tickers=`, market-data-hub REQ-ISR-013): a watchlist's few
/// symbols while no copy is held (REQ-INHUB-014).
pub async fn subset(address: &str, token: &str, tickers: &[String]) -> Result<StateFile, String> {
    let list: Vec<&str> = tickers.iter().map(String::as_str).filter(|t| opentrader_core::clock::Market::of(t) == opentrader_core::clock::Market::India).take(500).collect();
    if list.is_empty() {
        return Err("no Indian symbol".into());
    }
    let resp = CLIENT
        .get()
        .get(format!("{address}/v1/screener/india/state"))
        .query(&[("tickers", list.join(","))])
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| "India screener state: hub not reachable".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("India screener state: hub answered HTTP {}", resp.status().as_u16()));
    }
    let body = resp.bytes().await.map_err(|_| "India screener state: hub not reachable".to_string())?;
    let state: StateFile = serde_json::from_slice(&body).map_err(|e| format!("India screener state: {e}"))?;
    state.check().map_err(|e| format!("India screener state: {e}"))?;
    Ok(state)
}

// --- the copy on disk

#[derive(Serialize, Deserialize)]
struct Meta {
    etag: Option<String>,
    token_id: u64,
}

/// The folder of the copy (the tests' own one).
static DIR: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

fn dir() -> std::path::PathBuf {
    DIR.locked().clone().unwrap_or_else(opentrader_core::data::cache_root)
}

fn cache_path() -> std::path::PathBuf {
    dir().join("hub_india_state.json")
}

fn meta_path() -> std::path::PathBuf {
    dir().join("hub_india_state.meta.json")
}

fn save(body: &[u8], etag: Option<&str>, token_id: u64) {
    let _ = std::fs::create_dir_all(dir());
    let meta = Meta { etag: etag.map(str::to_string), token_id };
    if std::fs::write(cache_path(), body).is_ok() {
        let _ = std::fs::write(meta_path(), serde_json::to_vec(&meta).unwrap_or_default());
    }
}

/// The copy of the last run, when it was read with `token`.
fn load(token: &str) {
    let Some(meta) = std::fs::read(meta_path()).ok().and_then(|b| serde_json::from_slice::<Meta>(&b).ok()) else { return };
    if meta.token_id != token_id(token) {
        return;
    }
    let Some(state) = std::fs::read(cache_path()).ok().and_then(|b| serde_json::from_slice::<StateFile>(&b).ok()).filter(|s| s.check().is_ok()) else { return };
    with_copy(|c| {
        if c.state.is_none() {
            c.state = Some(Arc::new(state));
            c.etag = meta.etag;
            c.token_id = Some(meta.token_id);
            c.version = c.version.wrapping_add(1);
        }
    });
}

/// Who reads the hub's India state, and with which bearer: the signed-in account (its session's token) when the app
/// is signed in to the hub, else the pasted token (specs/india-hub-market.md REQ-INHUB-013; fixed 27/12/2026: a
/// sign-in without a pasted token got no India market). None: the hub is not set, or no token can be had.
pub async fn credentials(app: &AppHandle) -> Option<(String, String, String)> {
    let (address, pasted) = crate::hub_market::configured_hub(app)?;
    let bearer = crate::hub_session::bearer(&address, Some(&pasted)).await.filter(|t| !t.is_empty())?;
    Some((address.clone(), who(&address, &pasted, crate::hub_session::account_of(&address).as_deref()), bearer))
}

/// The copy's owner: the signed-in account of `address`, else the pasted token.
pub fn who(address: &str, pasted: &str, account: Option<&str>) -> String {
    match account {
        Some(a) => format!("session:{address}:{a}"),
        None => pasted.to_string(),
    }
}

static SESSION: Mutex<Option<String>> = Mutex::new(None);

/// The hub session changed: a new account (signed in, out, or another one) drops the copy as a new token does.
pub fn session_changed(account: Option<String>) {
    let changed = std::mem::replace(&mut *SESSION.locked(), account.clone()) != account;
    if changed {
        token_changed();
    }
}

/// The background checks, for the life of the app.
pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        let mut loaded = false;
        loop {
            let mut wait = RECHECK;
            if let Some((address, who, bearer)) = credentials(&app).await {
                if !loaded {
                    load(&who);
                    loaded = true;
                }
                let outcome = check_as(&address, &who, &bearer).await;
                let failed = match &outcome {
                    Outcome::Failed(e) => Some(e.clone()),
                    Outcome::Skipped => with_copy(|c| c.error.clone()),
                    _ => None,
                };
                with_copy(|c| c.error = failed);
                match outcome {
                    Outcome::Updated => crate::plugins::screener::india_state_changed(&app),
                    Outcome::NotAllowed => crate::plugins::screener::india_state_changed(&app),
                    Outcome::NotReady(w) => wait = w,
                    _ => {}
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = WAKE.notified() => {
                    // A token change: the markets list changes at once, the check runs a moment later.
                    crate::plugins::screener::india_state_changed(&app);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A hub answering `answers` in turn (status, extra header lines, body); gives back the requests.
    async fn stub(answers: Vec<(u16, &'static str, &'static str)>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let task = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, headers, body) in answers {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap();
                let reply = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                s.write_all(reply.as_bytes()).await.unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).to_lowercase());
            }
            seen
        });
        (addr, task)
    }

    const STATE: &str = r#"{"version":1,"asof":"2026-12-24","amfi_period":"Jul-Dec 2026","tickers":["NSE:INFY","BSE:RELIANCE"],"num":{"relative_volume_10d_calc":[1.4,0.8]},"text":{"name":["INFOSYS LTD","RELIANCE INDUSTRIES LTD"]}}"#;

    /// The copy is one per app: the tests of it run one after another.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn reset(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ot-hub-india-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        *DIR.locked() = Some(dir.clone());
        *COPY.locked() = None;
        dir
    }

    // REQ-INHUB-013.A1: the second check sends the first answer's ETag and keeps the copy on a 304.
    #[tokio::test]
    async fn an_unchanged_state_is_a_304() {
        let _s = SERIAL.lock().await;
        reset("etag");
        let (addr, req) = stub(vec![(200, "etag: \"abc\"\r\n", STATE), (304, "etag: \"abc\"\r\n", "")]).await;
        assert_eq!(check(&addr, "tok-a").await, Outcome::Updated);
        let (state, version) = held().unwrap();
        assert_eq!(state.tickers.len(), 2);
        assert_eq!(check(&addr, "tok-a").await, Outcome::Unchanged);
        let req = req.await.unwrap();
        assert!(req[0].starts_with("get /v1/screener/india/state "), "{}", req[0]);
        assert!(!req[0].contains("if-none-match"));
        assert!(req[1].contains("if-none-match: \"abc\""), "{}", req[1]);
        assert!(req[1].contains("authorization: bearer tok-a"));
        assert_eq!(held().map(|(_, v)| v), Some(version), "the copy kept, no download");
        // A restart reads the copy from disk for the same token only.
        *COPY.locked() = None;
        load("tok-b");
        assert!(held().is_none());
        load("tok-a");
        assert_eq!(held().map(|(s, _)| s.tickers.len()), Some(2));
    }

    // REQ-INHUB-013.A2: a 403 market_not_allowed stops the checks until the token changes; a 503 waits its Retry-After.
    #[tokio::test]
    async fn refusals_and_retries() {
        let _s = SERIAL.lock().await;
        reset("refusals");
        let (addr, req) = stub(vec![
            (403, "", r#"{"code":"market_not_allowed","error":"token not allowed IN"}"#),
            (503, "retry-after: 60\r\n", r#"{"code":"not_ready","error":"building"}"#),
        ])
        .await;
        assert_eq!(check(&addr, "tok-a").await, Outcome::NotAllowed);
        assert!(blocked());
        assert_eq!(check(&addr, "tok-a").await, Outcome::Skipped, "not asked again");
        token_changed();
        assert!(!blocked());
        assert_eq!(check(&addr, "tok-a").await, Outcome::NotReady(Duration::from_secs(60)));
        assert_eq!(check(&addr, "tok-a").await, Outcome::Skipped, "not before its Retry-After");
        assert_eq!(req.await.unwrap().len(), 2);
    }

    // REQ-INHUB-013.A3: after the token changes the next check sends no If-None-Match (and drops the copy).
    #[tokio::test]
    async fn a_new_token_asks_afresh() {
        let _s = SERIAL.lock().await;
        reset("token");
        let (addr, req) = stub(vec![(200, "etag: \"abc\"\r\n", STATE), (200, "etag: \"def\"\r\n", STATE), (200, "etag: \"ghi\"\r\n", STATE)]).await;
        check(&addr, "tok-a").await;
        token_changed();
        assert!(held().is_none(), "the copy is dropped");
        check(&addr, "tok-a").await;
        // Another token without a change call: its own answer too.
        check(&addr, "tok-b").await;
        let req = req.await.unwrap();
        assert!(!req[1].contains("if-none-match"), "{}", req[1]);
        assert!(!req[2].contains("if-none-match"), "{}", req[2]);
    }

    // REQ-INHUB-014.A4: a few symbols' rows by full ticker; a failing request is an error (the cells stay dashes).
    #[tokio::test]
    async fn rows_of_a_few_symbols() {
        let (addr, req) = stub(vec![(200, "", STATE), (503, "", r#"{"code":"not_ready"}"#)]).await;
        let s = subset(&addr, "tok", &["NSE:INFY".into(), "INFY".into(), "NASDAQ:AAPL".into(), "BSE:RELIANCE".into()]).await.unwrap();
        assert_eq!(s.tickers.len(), 2);
        assert!(subset(&addr, "tok", &["NSE:INFY".into()]).await.is_err());
        let req = req.await.unwrap();
        assert!(req[0].contains("tickers=nse%3ainfy%2cbse%3areliance"), "only the Indian symbols, by full ticker: {}", req[0]);
        assert!(subset(&addr, "tok", &["INFY".into()]).await.is_err(), "no Indian symbol: nothing asked");
    }

    /// A signed-in account owns its copy, whatever token is pasted; signed out, the pasted token does (REQ-INHUB-013).
    #[test]
    fn a_signed_in_account_owns_the_copy() {
        assert_eq!(who("https://h", "tok-a", Some("u1")), "session:https://h:u1");
        assert_eq!(who("https://h", "", Some("u1")), who("https://h", "tok-b", Some("u1")));
        assert_ne!(who("https://h", "", Some("u1")), who("https://h", "", Some("u2")));
        assert_eq!(who("https://h", "tok-a", None), "tok-a");
    }
}
