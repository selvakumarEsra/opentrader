/*
 * Indian market data from the owner's market data hub (specs/india-hub-market.md). The hub serves the Market API
 * contract under `<address>/market/v1` for Indian listings; the history, symbol and search commands ask `route`
 * after the data plugins and before the app's gateway, so US listings never reach the hub.
 *
 * The address is the Settings > Market data hub one, passed in by the page (`hub_use_market`); the token is the
 * hub session's while the app is signed in (hub_session.rs, specs/hub-sign-in.md REQ-HSI-008), else the pasted one of
 * the keychain (`hub::token`), read once and again when it is saved or forgotten. It is sent only as the Bearer
 * header of a hub request: never logged, never in an error.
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
    /// The pasted token; empty while the app is signed in without one. The session's token replaces it at the
    /// request (`hub_session::send`).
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
    let checked = crate::hub::checked_address(&address);
    CONFIG.locked().address = checked.clone();
    // A session of another hub ends before anything goes to this one (specs/hub-sign-in.md REQ-HSI-001.A4).
    crate::hub_session::address_changed(checked);
    crate::hub_live::changed();
}

/// The token was saved or forgotten: read it again at the next route.
pub fn token_changed() {
    CONFIG.locked().token = None;
    crate::hub_live::changed();
}

/// The hub address and the pasted token (empty while only signed in), when the hub can be asked
/// (specs/hub-live-stream.md: the live task's config).
pub fn hub_config(app: &AppHandle) -> Option<(String, String)> {
    configured(app)
}

/// The hub route of `symbol`, when the hub is set and the symbol's exchange is Indian. The caller asks the data
/// plugins first.
pub fn route(app: &AppHandle, symbol: &str) -> Option<HubRoute> {
    if !is_indian(symbol) {
        return None;
    }
    let (address, token) = configured(app)?;
    if token.is_empty() {
        // Signed in without a pasted token: the route carries none.
        return route_for(Some(&address), Some("session"), symbol).map(|r| HubRoute { token: String::new(), ..r });
    }
    route_for(Some(&address), Some(&token), symbol)
}

/// The address and the pasted token, when the hub can be asked: signed in to it (the token then empty when none is
/// pasted), or a token pasted. The keychain is read only after a change.
fn configured(app: &AppHandle) -> Option<(String, String)> {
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
    match token {
        Some(t) => Some((address, t)),
        None if crate::hub_session::signed_in_to(&address) => Some((address, String::new())),
        None => None,
    }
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
    let url = format!("{}/market/v1/{path}", r.address);
    let resp = crate::hub_session::send(&r.address, Some(&r.token), |t| CLIENT.get().get(&url).query(query).bearer_auth(t))
        .await
        .map_err(|e| match e {
            crate::hub_session::SendError::NotConfigured => format!("{what}: hub not configured"),
            crate::hub_session::SendError::Ended => format!("{what}: hub session ended"),
            crate::hub_session::SendError::Unreachable => format!("{what}: hub not reachable"),
        })?;
    let status = resp.status();
    let body = resp.bytes().await.map_err(|_| format!("{what}: hub not reachable"))?;
    if !status.is_success() {
        return Err(match serde_json::from_slice::<WireError>(&body) {
            Ok(e) if !e.error.is_empty() && !e.r#ref.is_empty() => format!("{what}: {} (ref {})", e.error, e.r#ref),
            Ok(e) if !e.error.is_empty() => format!("{what}: {}", e.error),
            _ => format!("{what}: hub answered HTTP {}", status.as_u16()),
        });
    }
    serde_json::from_slice(&body).map_err(|e| format!("{what}: unreadable hub answer: {e}"))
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
    opentrader_core::clock::now()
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

// --- live snapshots (specs/hub-live-stream.md: the poll without a stream, and the previous close of its trades)

#[derive(Deserialize, Default)]
struct WireMinute {
    #[serde(default)]
    t: Option<f64>,
    #[serde(default)]
    o: Option<f64>,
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
struct WireQuote {
    #[serde(default)]
    t: Option<f64>,
    #[serde(default)]
    bid: Option<f64>,
    #[serde(default)]
    bid_size: Option<f64>,
    #[serde(default)]
    ask: Option<f64>,
    #[serde(default)]
    ask_size: Option<f64>,
    #[serde(default)]
    bid_exchange: Option<String>,
    #[serde(default)]
    ask_exchange: Option<String>,
}

#[derive(Deserialize)]
struct WireLive {
    ticker: String,
    #[serde(flatten)]
    snap: WireSnapshot,
    #[serde(default)]
    minute: Option<WireMinute>,
    #[serde(default)]
    quote: Option<WireQuote>,
}

#[derive(Deserialize)]
struct WireLives {
    #[serde(default)]
    tickers: Vec<WireLive>,
}

/// A bulk snapshot entry, shaped for the live views: the newest minute bar when it has a price, the quote's sides
/// that have one (REQ-INHUB-008).
fn shape_live(w: WireLive) -> opentrader_core::data::market_stream::hub::HubSnap {
    use opentrader_core::data::market_stream::hub::HubSnap;
    let prev_close = w.snap.prev.c.filter(|c| *c > 0.0);
    let s = shape_snapshot(ticker_of(&w.ticker), w.snap);
    let minute = w.minute.and_then(|m| {
        let c = m.c.filter(|c| *c > 0.0)?;
        Some(Candle { time: (m.t? / 1000.0).floor(), open: m.o.unwrap_or(c), high: m.h.unwrap_or(c), low: m.l.unwrap_or(c), close: c, volume: m.v.unwrap_or(0.0) })
    });
    let quote = w.quote.map(|q| {
        let side = |p: Option<f64>, n: Option<f64>| p.filter(|p| *p > 0.0).map(|p| (p, n));
        let (bid, ask) = (side(q.bid, q.bid_size), side(q.ask, q.ask_size));
        opentrader_core::data::types::ChartQuote {
            symbol: String::new(),
            time: q.t.unwrap_or(0.0),
            bid: bid.map(|b| b.0),
            ask: ask.map(|a| a.0),
            bid_size: bid.and_then(|b| b.1),
            ask_size: ask.and_then(|a| a.1),
            bid_exchange: q.bid_exchange.filter(|_| bid.is_some()),
            ask_exchange: q.ask_exchange.filter(|_| ask.is_some()),
        }
    });
    HubSnap {
        prev_close,
        ticker: w.ticker,
        last: s.last,
        change: s.change,
        change_percent: s.change_percent,
        day_high: s.day_high,
        day_low: s.day_low,
        volume: s.day_volume,
        minute,
        quote,
    }
}

/// `GET <hub>/market/v1/snapshot?tickers=…` of up to 100 hub tickers (`NSE:RELIANCE`).
pub async fn live_snapshots(address: &str, token: &str, tickers: &[String]) -> Result<Vec<opentrader_core::data::market_stream::hub::HubSnap>, String> {
    let r = HubRoute { address: address.to_string(), token: token.to_string(), symbol: String::new() };
    let w: WireLives = get(&r, "snapshots", "snapshot", &[("tickers", tickers.join(","))]).await?;
    Ok(w.tickers.into_iter().map(shape_live).collect())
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
        ..Default::default()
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
                closed: None,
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

    // specs/hub-live-stream.md REQ-HLS-001.A2: the bulk snapshots polled without a stream, asked with the token.
    #[tokio::test]
    async fn polls_bulk_snapshots_for_the_live_views() {
        let body = r#"{"tickers":[{"ticker":"NSE:RELIANCE","updated":1,"change":5,"changePct":5,"day":{"o":100,"h":106,"l":99,"c":105,"v":20},"prev":{"c":100},"minute":{"t":1792000020000,"o":104,"h":105,"l":104,"c":105,"v":2},"quote":{"t":7,"bid":100.5,"bidSize":200,"ask":null,"askSize":null,"bidExchange":"XNSE","askExchange":"XNSE"}},{"ticker":"NSE:IDLE","day":{"c":0},"prev":{"c":0},"minute":{"t":0,"c":0},"quote":null}]}"#;
        let (addr, req) = stub(200, body).await;
        let got = live_snapshots(&addr, "mdh_live_secret", &["NSE:RELIANCE".into(), "NSE:IDLE".into()]).await.unwrap();
        let req = req.await.unwrap();
        assert!(req.starts_with("GET /market/v1/snapshot?tickers=NSE%3ARELIANCE%2CNSE%3AIDLE"), "{req}");
        assert!(req.to_lowercase().contains("authorization: bearer mdh_live_secret"));
        let r = &got[0];
        assert_eq!((r.ticker.as_str(), r.last, r.change, r.prev_close), ("NSE:RELIANCE", 105.0, 5.0, Some(100.0)));
        assert_eq!(r.minute.as_ref().map(|m| (m.time, m.close)), Some((1_792_000_020.0, 105.0)));
        let q = r.quote.as_ref().unwrap();
        assert_eq!((q.bid, q.ask, q.bid_exchange.as_deref(), q.ask_exchange.as_deref()), (Some(100.5), None, Some("XNSE"), None));
        assert!(got[1].minute.is_none() && got[1].quote.is_none() && got[1].prev_close.is_none());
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
