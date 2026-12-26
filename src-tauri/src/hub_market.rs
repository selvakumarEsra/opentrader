/*
 * Indian market data from the owner's market data hub (specs/india-hub-market.md). The hub serves the Market API
 * contract under `<address>/market/v1` for Indian listings; the history, symbol and search commands ask `route`
 * after the data plugins and before the app's gateway, so US listings never reach the hub.
 *
 * The address is the Settings > Market data hub one, passed in by the page (`hub_use_market`); the token is the
 * keychain's (`hub::token`), read once and again when it is saved or forgotten. It is sent only as the Bearer header
 * of a hub request: never logged, never in an error.
 */
use crate::data::calendar::SessionCalendar;
use crate::data::interval::{BarUnit, Interval};
use crate::data::session::{Subsession, SymbolSession};
use crate::data::types::{Candle, Snapshot, SymbolSearchResult, TickerInfo};
use crate::plugins::data::{window, window_of};
use opentrader_core::net::SharedClient;
use opentrader_core::sync::LockExt;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

/// The exchanges the hub serves (INDIA-DOC's).
const INDIAN: [&str; 7] = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];
/// Bars of one request at most (the Market API's cap).
const MAX_BARS: u64 = 50_000;

/// The hub address (checked) and the keychain's token. `token` None: not read since it last changed.
struct Config {
    address: Option<String>,
    token: Option<Option<String>>,
}

static CONFIG: Mutex<Config> = Mutex::new(Config { address: None, token: None });

/// A symbol the hub serves: the address and token to ask, and the symbol in the app's form (`NSE:NIFTY_50`).
#[derive(Clone, Debug, PartialEq)]
pub struct HubRoute {
    pub address: String,
    pub token: String,
    pub symbol: String,
}

impl HubRoute {
    fn exchange(&self) -> &str {
        self.symbol.split_once(':').map_or("", |(e, _)| e)
    }
}

/// The page's hub address (Settings > Market data hub), at start and whenever it changes (REQ-INHUB-001).
#[tauri::command]
#[specta::specta]
pub fn hub_use_market(address: String) {
    CONFIG.locked().address = crate::hub::checked_address(&address);
}

/// The token was saved or forgotten: read it again at the next route.
pub fn token_changed() {
    CONFIG.locked().token = None;
}

/// The hub route of `symbol`, when the hub is set and the symbol's exchange is Indian. The caller asks the data
/// plugins first.
pub fn route(app: &AppHandle, symbol: &str) -> Option<HubRoute> {
    if !is_indian(symbol) {
        return None;
    }
    let (address, token) = configured(app)?;
    route_for(Some(&address), Some(&token), symbol)
}

/// The address and token, when both are set (the keychain is read only after a change).
pub(crate) fn configured(app: &AppHandle) -> Option<(String, String)> {
    let address = CONFIG.locked().address.clone()?;
    let cached = CONFIG.locked().token.clone();
    let token = match cached {
        Some(t) => t,
        None => {
            let t = crate::hub::token(app);
            CONFIG.locked().token = Some(t.clone());
            t
        }
    };
    Some((address, token?))
}

fn is_indian(symbol: &str) -> bool {
    symbol.trim().split_once(':').is_some_and(|(e, t)| INDIAN.contains(&e.trim().to_ascii_uppercase().as_str()) && !t.trim().is_empty())
}

/// The route of `symbol` for a checked address and a token (REQ-INHUB-001).
pub fn route_for(address: Option<&str>, token: Option<&str>, symbol: &str) -> Option<HubRoute> {
    let (address, token) = (address?, token.filter(|t| !t.is_empty())?);
    if !is_indian(symbol) {
        return None;
    }
    let (exchange, ticker) = symbol.trim().split_once(':')?;
    let symbol = format!("{}:{}", exchange.trim().to_ascii_uppercase(), ticker.trim().to_ascii_uppercase().replace(' ', "_"));
    Some(HubRoute { address: address.to_string(), token: token.to_string(), symbol })
}

#[derive(Deserialize)]
struct WireError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    r#ref: String,
}

/// `GET <address>/market/v1/<path>?<query>` with the token; `what` names the request in errors (REQ-INHUB-006).
async fn get<T: DeserializeOwned>(r: &HubRoute, what: &str, path: &str, query: &[(&str, String)]) -> Result<T, String> {
    let resp = CLIENT
        .get()
        .get(format!("{}/market/v1/{path}", r.address))
        .query(query)
        .bearer_auth(&r.token)
        .send()
        .await
        .map_err(|_| format!("{what}: hub not reachable"))?;
    let status = resp.status();
    let body = resp.bytes().await.map_err(|_| format!("{what}: hub not reachable"))?;
    if !status.is_success() {
        return Err(failure(what, status.as_u16(), &body));
    }
    serde_json::from_slice(&body).map_err(|e| format!("{what}: unreadable hub answer: {e}"))
}

/// A hub error, told with its ref and never with the token (REQ-INHUB-006).
fn failure(what: &str, status: u16, body: &[u8]) -> String {
    match serde_json::from_slice::<WireError>(body) {
        Ok(e) if !e.error.is_empty() && !e.r#ref.is_empty() => format!("{what}: {} (ref {})", e.error, e.r#ref),
        Ok(e) if !e.error.is_empty() => format!("{what}: {}", e.error),
        _ => format!("{what}: hub answered HTTP {status}"),
    }
}

// --- India screener state (REQ-SCREEN-MKT-011, market-data-hub REQ-ISR-004)

/// The hub's India screener state: the US state's columnar form, a value per listing for each column.
#[derive(Deserialize)]
pub struct IndiaState {
    #[serde(flatten)]
    pub state: opentrader_core::screener::state::StateFile,
}

/// An answer of the India state: a new state and its ETag, or the same as the one held (304).
pub enum Fetched {
    New(Box<IndiaState>, Option<String>),
    Same,
}

/// `GET <hub>/v1/screener/india/state`, with the held state's ETag. `Ok(None)`: the hub is not set.
pub async fn india_state(app: &AppHandle, etag: Option<&str>) -> Result<Option<Fetched>, String> {
    const WHAT: &str = "India state";
    let Some((address, token)) = configured(app) else { return Ok(None) };
    let mut req = CLIENT.get().get(format!("{address}/v1/screener/india/state")).bearer_auth(&token);
    if let Some(e) = etag {
        req = req.header(reqwest::header::IF_NONE_MATCH, e);
    }
    let resp = req.send().await.map_err(|_| format!("{WHAT}: hub not reachable"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Some(Fetched::Same));
    }
    let tag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let body = resp.bytes().await.map_err(|_| format!("{WHAT}: hub not reachable"))?;
    if !status.is_success() {
        return Err(failure(WHAT, status.as_u16(), &body));
    }
    let s: IndiaState = serde_json::from_slice(&body).map_err(|e| format!("{WHAT}: unreadable hub answer: {e}"))?;
    Ok(Some(Fetched::New(Box::new(s), tag)))
}

// --- bars (REQ-INHUB-002)

#[derive(Deserialize, Default)]
struct WireBars {
    #[serde(default)]
    t: Vec<Option<f64>>,
    #[serde(default)]
    o: Vec<Option<f64>>,
    #[serde(default)]
    h: Vec<Option<f64>>,
    #[serde(default)]
    l: Vec<Option<f64>>,
    #[serde(default)]
    c: Vec<Option<f64>>,
    #[serde(default)]
    v: Vec<Option<f64>>,
}

/// Candles of a bars answer, oldest first, times in Unix seconds; a bar missing a price is left out.
fn candles(w: WireBars) -> Vec<Candle> {
    let at = |xs: &[Option<f64>], i: usize| xs.get(i).copied().flatten();
    let mut out: Vec<Candle> = (0..w.t.len())
        .filter_map(|i| {
            Some(Candle {
                time: (at(&w.t, i)? / 1000.0).floor(),
                open: at(&w.o, i)?,
                high: at(&w.h, i)?,
                low: at(&w.l, i)?,
                close: at(&w.c, i)?,
                volume: at(&w.v, i).unwrap_or(0.0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out.dedup_by(|b, a| a.time == b.time);
    out
}

/// The Market API width of an interval; None for seconds (the hub has none).
fn tf(iv: Interval) -> Option<String> {
    match iv.unit() {
        BarUnit::Second => None,
        BarUnit::Minute => Some(format!("{}m", iv.mult())),
        BarUnit::Day => Some("1d".into()),
    }
}

/// Bars of `iv` in [`from`, `to`] (Unix seconds), the newest `count` of them, oldest first.
pub async fn bars(r: &HubRoute, iv: Interval, from: f64, to: f64, count: u64) -> Result<Vec<Candle>, String> {
    let Some(tf) = tf(iv) else {
        return Ok(Vec::new());
    };
    let query = [
        ("tf", tf),
        ("from", ((from.max(0.0) * 1000.0) as i64).to_string()),
        ("to", ((to * 1000.0) as i64).to_string()),
        ("order", "desc".to_string()),
        ("limit", count.clamp(1, MAX_BARS).to_string()),
    ];
    let w: WireBars = get(r, "bars", &format!("bars/{}", r.symbol), &query).await?;
    let mut out = candles(w);
    out.retain(|b| b.time >= from && b.time <= to);
    Ok(out)
}

fn now() -> f64 {
    chrono::Utc::now().timestamp() as f64
}

/// How long a data plugin may take for an Indian symbol the hub also serves, before the hub answers (REQ-INHUB-007).
pub const PLUGIN_WAIT: Duration = Duration::from_secs(8);

/// The plugin's answer, given at most `PLUGIN_WAIT` when the hub serves the symbol, then `keep_plugin`'s choice.
pub async fn plugin_first<T>(answer: impl std::future::Future<Output = Result<Vec<T>, String>>, hub_serves: bool) -> Option<Result<Vec<T>, String>> {
    let answer = if hub_serves { tokio::time::timeout(PLUGIN_WAIT, answer).await.unwrap_or_else(|_| Err("plugin did not answer in time".into())) } else { answer.await };
    keep_plugin(answer, hub_serves)
}

/// The plugin's answer about a symbol (its details, its session), given at most `PLUGIN_WAIT` when the hub serves the
/// symbol: `None` (ask the hub) when it fails or takes longer (REQ-INHUB-007).
pub async fn plugin_answer<T>(answer: impl std::future::Future<Output = Result<T, String>>, hub_serves: bool) -> Option<Result<T, String>> {
    if !hub_serves {
        return Some(answer.await);
    }
    tokio::time::timeout(PLUGIN_WAIT, answer).await.ok().and_then(|a| a.ok()).map(Ok)
}

/// The plugin's snapshot, given at most `PLUGIN_WAIT` when the hub serves the symbol, then `keep_plugin_snapshot`'s choice.
pub async fn plugin_snapshot_first(answer: impl std::future::Future<Output = Result<Snapshot, String>>, hub_serves: bool) -> Option<Result<Snapshot, String>> {
    let answer = if hub_serves { tokio::time::timeout(PLUGIN_WAIT, answer).await.unwrap_or_else(|_| Err("plugin did not answer in time".into())) } else { answer.await };
    keep_plugin_snapshot(answer, hub_serves)
}

/// A data plugin's answer for an Indian symbol, or `None` to read the hub instead (REQ-INHUB-007): a plugin that fails
/// (its broker login failed) or has no bars gives way to the hub when the hub serves the symbol.
pub fn keep_plugin<T>(answer: Result<Vec<T>, String>, hub_serves: bool) -> Option<Result<Vec<T>, String>> {
    match answer {
        Ok(bars) if !bars.is_empty() || !hub_serves => Some(Ok(bars)),
        Err(e) if !hub_serves => Some(Err(e)),
        _ => None,
    }
}

/// A data plugin's snapshot, or `None` to read the hub's (REQ-INHUB-007): one that fails or has no price gives way.
pub fn keep_plugin_snapshot(answer: Result<Snapshot, String>, hub_serves: bool) -> Option<Result<Snapshot, String>> {
    match answer {
        Ok(s) if s.last > 0.0 || !hub_serves => Some(Ok(s)),
        Err(e) if !hub_serves => Some(Err(e)),
        _ => None,
    }
}

/// The last `days` trading days of `iv` bars, today's included (as a data plugin's).
pub async fn recent(r: &HubRoute, iv: Interval, days: u32) -> Result<Vec<Candle>, String> {
    let cal = SessionCalendar::new(&session(r));
    let today = cal.window_end();
    let first = cal.last_trading_days(days.max(1) as usize).first().copied().unwrap_or(today);
    let (from, count) = window(&cal, iv, first, today);
    Ok(window_of(&bars(r, iv, from, now(), count).await?, from, count))
}

/// Bars of `iv` strictly before `before_sec`, over `span_days` trading days (the chart's scroll-back).
pub async fn before(r: &HubRoute, iv: Interval, before_sec: f64, span_days: u32) -> Result<Vec<Candle>, String> {
    let to = before_sec - 1.0;
    let cal = SessionCalendar::new(&session(r));
    let Some(last) = cal.date_of(to as i64) else {
        return Ok(Vec::new());
    };
    let n = span_days.max(1) as usize + usize::from(iv.unit() != BarUnit::Day);
    let first = cal.trading_days_before(last, n).first().copied().unwrap_or(last);
    let (from, count) = window(&cal, iv, first, last);
    bars(r, iv, from, to, count).await
}

// --- session (REQ-INHUB-003)

/// The exchange's trading session in India time.
pub fn session(r: &HubRoute) -> SymbolSession {
    let (hours, pricescale) = match r.exchange() {
        "MCX" => ("0900-2330", 100),
        "CDS" | "BCD" => ("0900-1700", 10_000),
        _ => ("0915-1530", 100),
    };
    SymbolSession {
        timezone: "Asia/Kolkata".into(),
        session: hours.into(),
        subsessions: vec![Subsession::new("regular", "Regular Trading Hours", hours)],
        holidays: String::new(),
        corrections: String::new(),
        pricescale,
        minmov: 1,
        variable_tick_size: String::new(),
        intervals: ["1", "3", "5", "10", "15", "30", "60", "1D"].map(String::from).to_vec(),
        bar_origin: None,
        point_value: None,
    }
}

// --- quotes and details (REQ-INHUB-004)

#[derive(Deserialize, Default)]
struct WireBar {
    #[serde(default)]
    h: Option<f64>,
    #[serde(default)]
    l: Option<f64>,
    #[serde(default)]
    c: Option<f64>,
    #[serde(default)]
    v: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireSnapshot {
    #[serde(default)]
    updated: Option<f64>,
    #[serde(default)]
    change: Option<f64>,
    #[serde(default)]
    change_pct: Option<f64>,
    #[serde(default)]
    day: WireBar,
    #[serde(default)]
    prev: WireBar,
}

/// The panel's numbers: the day's, or the previous session's before the day's first bar.
fn shape_snapshot(ticker: &str, w: WireSnapshot) -> Snapshot {
    let day = if w.day.c.unwrap_or(0.0) > 0.0 { &w.day } else { &w.prev };
    Snapshot {
        ticker: ticker.to_string(),
        last: day.c.unwrap_or(0.0),
        change: w.change.unwrap_or(0.0),
        change_percent: w.change_pct.unwrap_or(0.0),
        day_high: day.h.unwrap_or(0.0),
        day_low: day.l.unwrap_or(0.0),
        day_volume: day.v.unwrap_or(0.0),
        ext_change_percent: None,
        source: "live".into(),
        updated_ms: w.updated.unwrap_or(0.0),
    }
}

pub async fn snapshot(r: &HubRoute) -> Result<Snapshot, String> {
    let w: WireSnapshot = get(r, "snapshot", &format!("snapshot/{}", r.symbol), &[]).await?;
    Ok(shape_snapshot(ticker_of(&r.symbol), w))
}

#[derive(Deserialize)]
struct WireTicker {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    currency: Option<String>,
}

fn ticker_of(symbol: &str) -> &str {
    symbol.split_once(':').map_or(symbol, |(_, t)| t)
}

fn shape_info(r: &HubRoute, w: WireTicker) -> TickerInfo {
    TickerInfo {
        ticker: ticker_of(&r.symbol).to_string(),
        name: w.name.filter(|n| !n.is_empty()),
        exchange: Some(r.exchange().to_string()),
        industry: None,
        sector: None,
        currency: w.currency.or(Some("INR".into())),
        description: None,
        homepage_url: None,
        total_employees: None,
        market_cap: None,
        figi: None,
        symbol_type: w.r#type.clone(),
        security_type: w.r#type,
        icon_url: None,
    }
}

pub async fn ticker_info(r: &HubRoute) -> Result<TickerInfo, String> {
    let w: WireTicker = get(r, "details", &format!("tickers/{}", r.symbol), &[]).await?;
    Ok(shape_info(r, w))
}

// --- search (REQ-INHUB-005)

#[derive(Deserialize)]
struct WireRow {
    ticker: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    market: Option<String>,
    #[serde(default)]
    r#type: Option<String>,
}

#[derive(Deserialize)]
struct WireRows {
    #[serde(default)]
    tickers: Vec<WireRow>,
}

/// The search tab of a hub row (the frontend's market buckets).
fn tab_of(market: &str, kind: &str) -> &'static str {
    match (market, kind) {
        ("indices", _) => "indices",
        ("fx", _) => "fx",
        (_, "option") => "options",
        ("fno" | "commodities", _) => "futures",
        _ => "stocks",
    }
}

fn search_rows(w: WireRows) -> Vec<SymbolSearchResult> {
    w.tickers
        .into_iter()
        .filter_map(|row| {
            let (exchange, ticker) = row.ticker.split_once(':')?;
            let kind = row.r#type.unwrap_or_default();
            Some(SymbolSearchResult {
                ticker: ticker.to_string(),
                name: row.name.filter(|n| !n.is_empty()),
                market: Some(tab_of(row.market.as_deref().unwrap_or(""), &kind).to_string()),
                locale: Some("in".into()),
                exchange: Some(exchange.to_string()),
                r#type: Some(kind).filter(|k| !k.is_empty()),
            })
        })
        .collect()
}

/// The hub's listings matching `query` while the hub is set; none when it is not, or fails. A query naming another
/// exchange (`NASDAQ:AAPL`) is not the hub's.
pub async fn search(app: &AppHandle, query: &str) -> Vec<SymbolSearchResult> {
    let q = query.trim();
    if q.is_empty() || (q.contains(':') && !is_indian(q)) {
        return Vec::new();
    }
    let Some((address, token)) = configured(app) else {
        return Vec::new();
    };
    let r = HubRoute { address, token, symbol: String::new() };
    let query = [("search", q.to_string()), ("limit", "50".to_string())];
    get::<WireRows>(&r, "search", "tickers", &query).await.map(search_rows).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A one-request hub on this computer: answers `status` and `body`, and gives back the request it read.
    async fn stub(status: u16, body: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let task = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).await.unwrap();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (addr, task)
    }

    fn hub(addr: &str, symbol: &str) -> HubRoute {
        route_for(Some(addr), Some("mdh_live_secret"), symbol).unwrap()
    }

    // specs/india-hub-market.md REQ-INHUB-007.A1, A2
    #[test]
    fn a_plugin_that_cannot_answer_gives_way_to_the_hub() {
        let bar = |c: f64| Candle { time: 1.0, open: c, high: c, low: c, close: c, volume: 1.0 };
        // The plugin's bars are kept.
        assert!(matches!(keep_plugin(Ok(vec![bar(1.0)]), true), Some(Ok(b)) if b.len() == 1));
        // A failed login or no bars: the hub answers instead.
        assert!(keep_plugin::<Candle>(Err("Kite login: no request token".into()), true).is_none());
        assert!(keep_plugin::<Candle>(Ok(vec![]), true).is_none());
        // Without the hub, the plugin's answer stands, error included.
        assert!(matches!(keep_plugin::<Candle>(Err("x".into()), false), Some(Err(e)) if e == "x"));
        assert!(matches!(keep_plugin::<Candle>(Ok(vec![]), false), Some(Ok(b)) if b.is_empty()));
        let snap = |last: f64| Snapshot { ticker: "NSE:RELIANCE".into(), last, change: 0.0, change_percent: 0.0, day_high: 0.0, day_low: 0.0, day_volume: 0.0, ext_change_percent: None, source: "plugin".into(), updated_ms: 0.0 };
        assert!(keep_plugin_snapshot(Ok(snap(0.0)), true).is_none());
        assert!(keep_plugin_snapshot(Err("down".into()), true).is_none());
        assert!(matches!(keep_plugin_snapshot(Ok(snap(1500.0)), true), Some(Ok(s)) if s.last == 1500.0));
    }

    // specs/india-hub-market.md REQ-INHUB-007.A1: a plugin that never answers gives way after PLUGIN_WAIT.
    #[tokio::test]
    async fn a_plugin_that_does_not_answer_gives_way_to_the_hub() {
        let never = std::future::pending::<Result<Vec<Candle>, String>>();
        assert!(plugin_first(never, true).await.is_none());
        let ready = async { Ok(vec![Candle { time: 1.0, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 }]) };
        assert!(matches!(plugin_first(ready, true).await, Some(Ok(b)) if b.len() == 1));
        // A symbol's details or session: a failing or silent plugin gives way, an answer is kept.
        assert!(plugin_answer(std::future::pending::<Result<u8, String>>(), true).await.is_none());
        assert!(plugin_answer(async { Err::<u8, String>("Kite login".into()) }, true).await.is_none());
        assert!(matches!(plugin_answer(async { Ok::<u8, String>(7) }, true).await, Some(Ok(7))));
        assert!(matches!(plugin_answer(async { Err::<u8, String>("x".into()) }, false).await, Some(Err(_))));
    }

    // specs/india-hub-market.md REQ-INHUB-001.A1, A2
    #[test]
    fn routes_indian_exchanges_only() {
        let a = Some("https://hub.example");
        assert_eq!(route_for(a, Some("t"), "NSE:RELIANCE").unwrap().symbol, "NSE:RELIANCE");
        assert_eq!(route_for(a, Some("t"), "nse:nifty_50").unwrap().symbol, "NSE:NIFTY_50");
        assert_eq!(route_for(a, Some("t"), "NSE:NIFTY 50").unwrap().symbol, "NSE:NIFTY_50");
        assert!(route_for(a, Some("t"), "MCX:CRUDEOIL").is_some());
        assert!(route_for(a, Some("t"), "NASDAQ:AAPL").is_none());
        assert!(route_for(a, Some("t"), "AAPL").is_none());
        assert!(route_for(a, None, "NSE:RELIANCE").is_none());
        assert!(route_for(a, Some(""), "NSE:RELIANCE").is_none());
        assert!(route_for(None, Some("t"), "NSE:RELIANCE").is_none());
        // the page's address goes through the same check as the company page's
        assert!(crate::hub::checked_address("http://hub.example").is_none());
        assert!(crate::hub::checked_address("").is_none());
    }

    // REQ-INHUB-002.A1, A2
    #[tokio::test]
    async fn reads_bars_with_the_token() {
        let (addr, req) = stub(200, r#"{"truncated":false,"t":[1766030100000,null],"o":[1,2],"h":[2,3],"l":[0.5,1],"c":[1.5,2],"v":[10,null]}"#).await;
        let r = hub(&addr, "NSE:NIFTY 50");
        let got = bars(&r, Interval::minutes(15), 1_766_000_000.0, 1_766_100_000.0, 100).await.unwrap();
        let req = req.await.unwrap();
        assert!(req.starts_with("GET /market/v1/bars/NSE:NIFTY_50?"), "{req}");
        for part in ["tf=15m", "order=desc", "limit=100", "from=1766000000000", "to=1766100000000"] {
            assert!(req.contains(part), "{part} in {req}");
        }
        assert!(req.to_lowercase().contains("authorization: bearer mdh_live_secret"));
        assert_eq!(got, vec![Candle { time: 1_766_030_100.0, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0 }]);
        // seconds: nothing asked (no hub listens at this address)
        let none = hub("http://127.0.0.1:9", "NSE:RELIANCE");
        assert!(bars(&none, Interval::seconds(5), 0.0, 1.0, 10).await.unwrap().is_empty());
    }

    // REQ-INHUB-003.A1
    #[test]
    fn sessions_per_exchange() {
        for (sym, hours) in [("NSE:RELIANCE", "0915-1530"), ("BFO:SENSEX", "0915-1530"), ("MCX:CRUDEOIL", "0900-2330"), ("CDS:USDINR", "0900-1700")] {
            let s = session(&hub("https://h", sym));
            assert_eq!((s.timezone.as_str(), s.session.as_str()), ("Asia/Kolkata", hours), "{sym}");
            assert!(!s.intervals.iter().any(|i| i.ends_with('S')));
        }
        assert_eq!(session(&hub("https://h", "CDS:USDINR")).pricescale, 10_000);
    }

    // REQ-INHUB-004.A1, A2
    #[test]
    fn shapes_snapshot_and_details() {
        let w = |s: &str| serde_json::from_str::<WireSnapshot>(s).unwrap();
        let s = shape_snapshot("RELIANCE", w(r#"{"updated":1,"change":5,"changePct":5,"day":{"o":100,"h":106,"l":99,"c":105,"v":20},"prev":{"c":100}}"#));
        assert_eq!((s.last, s.change, s.change_percent, s.day_high), (105.0, 5.0, 5.0, 106.0));
        let s = shape_snapshot("RELIANCE", w(r#"{"change":2,"changePct":2,"day":{"o":0,"h":0,"l":0,"c":0,"v":0},"prev":{"h":101,"c":100}}"#));
        assert_eq!((s.last, s.day_high), (100.0, 101.0));
        let r = hub("https://h", "NSE:RELIANCE");
        let i = shape_info(&r, serde_json::from_str(r#"{"name":"RELIANCE INDUSTRIES LTD","type":"stock","currency":"INR","logo":null}"#).unwrap());
        assert_eq!(i.ticker, "RELIANCE");
        assert_eq!(i.name.as_deref(), Some("RELIANCE INDUSTRIES LTD"));
        assert_eq!((i.exchange.as_deref(), i.currency.as_deref(), i.security_type.as_deref()), (Some("NSE"), Some("INR"), Some("stock")));
    }

    // REQ-INHUB-005.A1, A2
    #[tokio::test]
    async fn search_rows() {
        let rows = super::search_rows(serde_json::from_str(r#"{"tickers":[{"ticker":"NSE:NIFTY_50","name":"NIFTY 50","market":"indices","type":"index"},{"ticker":"NFO:NIFTY26DECFUT","market":"fno","type":"future"},{"ticker":"bad"}]}"#).unwrap());
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].ticker.as_str(), rows[0].exchange.as_deref(), rows[0].market.as_deref(), rows[0].r#type.as_deref()), ("NIFTY_50", Some("NSE"), Some("indices"), Some("index")));
        assert_eq!(rows[1].market.as_deref(), Some("futures"));
        // an unreachable hub: no rows, no error
        let r = hub("http://127.0.0.1:9", "NSE:X");
        assert!(get::<WireRows>(&r, "search", "tickers", &[]).await.map(super::search_rows).unwrap_or_default().is_empty());
    }

    // REQ-INHUB-006.A1
    #[tokio::test]
    async fn errors_carry_the_ref_not_the_token() {
        let (addr, _req) = stub(404, r#"{"code":"NOT_FOUND","error":"no such listing","ref":"ab12"}"#).await;
        let e = bars(&hub(&addr, "NSE:NOSUCH"), Interval::day(), 0.0, 1.0, 1).await.unwrap_err();
        assert_eq!(e, "bars: no such listing (ref ab12)");
        let e = bars(&hub("http://127.0.0.1:9", "NSE:X"), Interval::day(), 0.0, 1.0, 1).await.unwrap_err();
        assert_eq!(e, "bars: hub not reachable");
        assert!(!e.contains("mdh_live_secret"));
    }
}
