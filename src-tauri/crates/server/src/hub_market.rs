/*
 * Indian listings of the web server, from the owner's market data hub (WEBB-DOC REQ-WEBB-004, as the desktop app's
 * src-tauri/src/hub_market.rs, specs/india-hub-market.md): an Indian exchange goes to the hub's Market API, everything
 * else to the OpenTrader gateway. The address and token are the server's configuration, never a visitor's:
 *
 *   OPENTRADER_HUB_MARKET_URL  the Market API's origin (the hub's deploy: http://gateway:8089); default OPENTRADER_HUB_URL
 *   OPENTRADER_HUB_TOKEN       the web app's own hub token (rest:read, markets IN)
 *
 * The token is sent only as the Bearer header of a hub request: never to a page, never in an error or a log line.
 */
use opentrader_core::data::calendar::SessionCalendar;
use opentrader_core::data::interval::{BarUnit, Interval};
use opentrader_core::data::session::{Subsession, SymbolSession};
use opentrader_core::data::types::{Candle, Snapshot, SymbolSearchResult, TickerInfo};
use opentrader_core::net::SharedClient;
use chrono::NaiveDate;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::time::Duration;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

/// The exchanges the hub serves.
const INDIAN: [&str; 7] = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];
/// Bars of one request at most (the Market API's cap).
const MAX_BARS: u64 = 50_000;
/// The error of an Indian listing when no hub is configured: it never goes to the gateway (REQ-WEBB-004.A2).
pub const NO_HUB: &str = "Indian listings come from the market data hub, and this server has none configured";

/// The server's hub for Indian listings.
#[derive(Clone)]
pub struct Market {
    address: String,
    token: String,
}

impl std::fmt::Debug for Market {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Market").field("address", &self.address).finish_non_exhaustive()
    }
}

impl Market {
    pub fn new(address: &str, token: &str) -> Option<Self> {
        let address = address.trim().trim_end_matches('/');
        let token = token.trim();
        (!address.is_empty() && !token.is_empty()).then(|| Self { address: address.to_string(), token: token.to_string() })
    }

    pub fn from_env() -> Option<Self> {
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.trim().is_empty());
        let address = var("OPENTRADER_HUB_MARKET_URL").or_else(|| var("OPENTRADER_HUB_URL"))?;
        Self::new(&address, &var("OPENTRADER_HUB_TOKEN")?)
    }

    /// The hub's address (the Market API's origin).
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The server's hub token, for a hub request of the server only (never in an answer).
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// The hub route of `symbol`.
    pub fn route(&self, symbol: &str) -> Option<HubRoute> {
        let (exchange, ticker) = symbol.trim().split_once(':')?;
        let symbol = format!("{}:{}", exchange.trim().to_ascii_uppercase(), ticker.trim().to_ascii_uppercase().replace(' ', "_"));
        Some(HubRoute { address: self.address.clone(), token: self.token.clone(), symbol })
    }

    /// The hub's listings matching `query` with the server's token; none when the query names another exchange, or
    /// the hub fails.
    pub async fn search(&self, query: &str) -> Vec<SymbolSearchResult> {
        search_at(&self.address, &self.token, query).await.unwrap_or_default()
    }
}

/// A query the hub's search answers: not empty, and naming no exchange or an Indian one (`NSE:RELI`).
pub fn hub_query(query: &str) -> Option<&str> {
    let q = query.trim();
    (!q.is_empty() && (!q.contains(':') || is_indian(q))).then_some(q)
}

/// `GET <address>/market/v1/tickers?search=<query>&limit=50` with `token` (REQ-INHUB-005, REQ-INHUB-010): the rows of
/// the hub's Indian listings, a closed listing's with its `closed` day. No rows for a query the hub does not answer;
/// an error (without the token) when the hub fails.
pub async fn search_at(address: &str, token: &str, query: &str) -> Result<Vec<SymbolSearchResult>, String> {
    let Some(q) = hub_query(query) else {
        return Ok(Vec::new());
    };
    let r = HubRoute { address: address.trim_end_matches('/').to_string(), token: token.to_string(), symbol: String::new() };
    let query = [("search", q.to_string()), ("limit", "50".to_string())];
    get::<WireRows>(&r, "search", "tickers", &query).await.map(search_rows)
}

/// A symbol the hub serves: where to ask, and the symbol in the app's form (`NSE:NIFTY_50`).
#[derive(Clone)]
pub struct HubRoute {
    address: String,
    token: String,
    pub symbol: String,
}

impl HubRoute {
    fn exchange(&self) -> &str {
        self.symbol.split_once(':').map_or("", |(e, _)| e)
    }
}

/// An exchange the hub serves.
pub fn is_indian(symbol: &str) -> bool {
    symbol.trim().split_once(':').is_some_and(|(e, t)| INDIAN.contains(&e.trim().to_ascii_uppercase().as_str()) && !t.trim().is_empty())
}

fn per_day(cal: &SessionCalendar, iv: Interval) -> u64 {
    if iv.unit() == BarUnit::Day {
        return 1;
    }
    let bar = iv.secs();
    (cal.day_minutes() as u64 * 60).div_ceil(bar).saturating_add(1).min(86_400u64.div_ceil(bar))
}

/// From the start of trading day `first` to the end of `last`: its start (UNIX seconds) and the bars it holds at most.
fn window(cal: &SessionCalendar, iv: Interval, first: NaiveDate, last: NaiveDate) -> (f64, u64) {
    let days = cal.trading_days_in_range(first, last).len().max(1) as u64;
    (cal.day_start(first) as f64, per_day(cal, iv) * days)
}

fn window_of(bars: &[Candle], from: f64, count: u64) -> Vec<Candle> {
    let newest = bars.len().saturating_sub(count as usize);
    let after = bars.partition_point(|b| b.time < from);
    let start = if after < bars.len() { after.max(newest) } else { newest };
    bars[start..].to_vec()
}

#[derive(Deserialize)]
struct WireError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    r#ref: String,
}

/// `GET <market>/market/v1/<path>?<query>` with the server's token; `what` names the request in errors. The token is
/// only the Bearer header: never in an error or a log line (REQ-WEBB-004.A4).
async fn get<T: DeserializeOwned>(r: &HubRoute, what: &str, path: &str, query: &[(&str, String)]) -> Result<T, String> {
    let url = format!("{}/market/v1/{path}", r.address);
    let resp = CLIENT.get().get(&url).query(query).bearer_auth(&r.token).send().await.map_err(|_| format!("{what}: hub not reachable"))?;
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
    // A closed listing has daily bars only, none after its last session (REQ-INHUB-010).
    let to = match closed_day(&r.symbol) {
        Some(_) if iv.unit() != BarUnit::Day => return Ok(Vec::new()),
        Some(last) => to.min(closed_end(last)),
        None => to,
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

/// The last second of a closed listing's last session.
fn closed_end(last: NaiveDate) -> f64 {
    // India time has no daylight saving: UTC+05:30 all year.
    let next = (last + chrono::Duration::days(1)).and_hms_opt(0, 0, 0).expect("midnight");
    (next.and_utc().timestamp() - 19_800 - 1) as f64
}

/// A closed listing's symbol (`NSE:XYZ~20190315`, REQ-INHUB-010): its last session; None for an active one.
pub fn closed_day(symbol: &str) -> Option<NaiveDate> {
    let (_, day) = ticker_of(symbol).split_once('~')?;
    (day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
    NaiveDate::parse_from_str(day, "%Y%m%d").ok()
}

/// The last `days` trading days of `iv` bars, today's included (as a data plugin's); a closed listing's end at its
/// last session.
pub async fn recent(r: &HubRoute, iv: Interval, days: u32) -> Result<Vec<Candle>, String> {
    let cal = SessionCalendar::new(&session(r));
    let closed = closed_day(&r.symbol);
    let today = closed.unwrap_or_else(|| cal.window_end());
    let last_days = closed.map_or_else(|| cal.last_trading_days(days.max(1) as usize), |d| cal.trading_days_before(d, days.max(1) as usize));
    let first = last_days.first().copied().unwrap_or(today);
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

// --- the India screener's live rows and calendar (REQ-WEBB-023)

#[derive(Deserialize)]
struct WireLive {
    ticker: String,
    #[serde(flatten)]
    snap: WireSnapshot,
}

#[derive(Deserialize)]
struct WireLives {
    #[serde(default)]
    tickers: Vec<WireLive>,
}

/// A bulk snapshot entry as a screener row: the day's bar, its change against the previous close; none without a
/// price today (the row keeps the state's last bar).
fn screener_row(w: WireLive) -> Option<opentrader_core::data::market_rest::MarketRow> {
    let d = &w.snap.day;
    let c = d.c.filter(|c| *c > 0.0)?;
    let prev_close = w.snap.prev.c.filter(|p| *p > 0.0);
    let change = prev_close.map_or(0.0, |p| c - p);
    Some(opentrader_core::data::market_rest::MarketRow {
        ticker: w.ticker.to_ascii_uppercase(),
        last: c,
        change,
        change_percent: prev_close.map_or(0.0, |p| change / p * 100.0),
        open: d.o.filter(|o| *o > 0.0).unwrap_or(c),
        high: d.h.filter(|h| *h > 0.0).unwrap_or(c),
        low: d.l.filter(|l| *l > 0.0).unwrap_or(c),
        volume: d.v.unwrap_or(0.0),
        prev_close,
        live: true,
        updated_ms: w.snap.updated.filter(|u| *u > 0.0).unwrap_or_else(opentrader_core::clock::now_ms),
        ext: Default::default(),
    })
}

/// The India screener's live rows of `tickers` (the rows a tab's panels show), from the hub's bulk snapshots
/// (`GET snapshot?tickers=`) in requests of at most `SNAPSHOT_BATCH` (the hub's cap), with `token`. A batch that fails is
/// left out; all failing is an error.
pub async fn screener_live(address: &str, token: &str, tickers: &[String]) -> Result<Vec<opentrader_core::data::market_rest::MarketRow>, String> {
    use opentrader_core::data::market_stream::hub::SNAPSHOT_BATCH;
    let r = HubRoute { address: address.trim_end_matches('/').to_string(), token: token.to_string(), symbol: String::new() };
    let (mut out, mut last_err, mut ok) = (Vec::new(), None, false);
    for chunk in tickers.chunks(SNAPSHOT_BATCH) {
        match get::<WireLives>(&r, "snapshots", "snapshot", &[("tickers", chunk.join(","))]).await {
            Ok(w) => {
                ok = true;
                out.extend(w.tickers.into_iter().filter_map(screener_row));
            }
            Err(e) => last_err = Some(e),
        }
    }
    match (ok, last_err) {
        (false, Some(e)) => Err(e),
        _ => Ok(out),
    }
}

#[derive(Deserialize)]
struct WireHoliday {
    #[serde(default)]
    date: String,
}

#[derive(Deserialize)]
struct WireCalendar {
    #[serde(default)]
    holidays: Vec<WireHoliday>,
}

/// NSE's holidays of the hub's calendar (`GET calendar/NSE`, REQ-INHUB-003): the India screener's sessions.
pub async fn nse_holidays(address: &str, token: &str) -> Result<std::collections::BTreeSet<NaiveDate>, String> {
    let r = HubRoute { address: address.trim_end_matches('/').to_string(), token: token.to_string(), symbol: "NSE:NIFTY_50".into() };
    let w: WireCalendar = get(&r, "calendar", "calendar/NSE", &[]).await?;
    Ok(w.holidays.iter().filter_map(|h| NaiveDate::parse_from_str(&h.date, "%Y-%m-%d").ok()).collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTicker {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    currency: Option<String>,
    // The reference fields the Details panel shows, as the desktop app's (REQ-WEBB-022.A5).
    #[serde(default)]
    isin: Option<String>,
    #[serde(default)]
    sector: Option<String>,
    #[serde(default)]
    industry: Option<String>,
    #[serde(default)]
    shares_outstanding: Option<f64>,
    #[serde(default)]
    market_cap: Option<f64>,
}

fn ticker_of(symbol: &str) -> &str {
    symbol.split_once(':').map_or(symbol, |(_, t)| t)
}

fn shape_info(r: &HubRoute, w: WireTicker) -> TickerInfo {
    let text = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
    let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
    TickerInfo {
        ticker: ticker_of(&r.symbol).to_string(),
        name: w.name.filter(|n| !n.is_empty()),
        exchange: Some(r.exchange().to_string()),
        industry: text(w.industry),
        sector: text(w.sector),
        isin: text(w.isin),
        shares_outstanding: positive(w.shares_outstanding),
        country: Some("IN".into()),
        currency: w.currency.or(Some("INR".into())),
        description: None,
        homepage_url: None,
        total_employees: None,
        // ₹ crore on the hub (its stored value, owner token only); the currency's units here, as the desktop's.
        market_cap: positive(w.market_cap).map(|crore| crore * 1e7),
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
    /// The last session (`YYYY-MM-DD`) of a closed listing, null for the active one (REQ-INHUB-010).
    #[serde(default)]
    closed: Option<String>,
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
            // A closed listing's line: its ticker, the closed sign and its date come from `closed` (the page writes
            // the symbol `EXCHANGE:SYMBOL~YYYYMMDD` back from them), as the desktop app's.
            let closed = row.closed.filter(|d| !d.is_empty());
            let ticker = if closed.is_some() { ticker.split_once('~').map_or(ticker, |(t, _)| t) } else { ticker };
            Some(SymbolSearchResult {
                ticker: ticker.to_string(),
                name: row.name.filter(|n| !n.is_empty()),
                market: Some(tab_of(row.market.as_deref().unwrap_or(""), &kind).to_string()),
                locale: Some("in".into()),
                exchange: Some(exchange.to_string()),
                r#type: Some(kind).filter(|k| !k.is_empty()),
                closed,
            })
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    // REQ-INHUB-010.A1, A2 in the browser version (REQ-WEBB-021.A1, A3)
    #[tokio::test]
    async fn closed_listings() {
        let w: WireRows = serde_json::from_str(r#"{"tickers":[{"ticker":"NSE:XYZ","name":"XYZ LTD","market":"stocks","type":"stock","closed":null},{"ticker":"NSE:XYZ~20190315","name":"XYZ LTD","market":"stocks","type":"stock","closed":"2019-03-15"}]}"#).unwrap();
        let rows = search_rows(w);
        assert_eq!((rows[0].ticker.as_str(), rows[0].closed.as_deref()), ("XYZ", None));
        assert_eq!((rows[1].ticker.as_str(), rows[1].closed.as_deref()), ("XYZ", Some("2019-03-15")));
        let m = Market::new("http://127.0.0.1:9", "t").unwrap();
        let r = m.route("NSE:XYZ~20190315").unwrap();
        assert_eq!(closed_day(&r.symbol), NaiveDate::from_ymd_opt(2019, 3, 15));
        assert_eq!(closed_day("NSE:XYZ"), None);
        assert_eq!(closed_day("NSE:XYZ~2019"), None);
        // Minutes: nothing asked (no hub listens there).
        assert!(bars(&r, Interval::minutes(5), 0.0, 2e9, 10).await.unwrap().is_empty());
        // The end of 15/03/2019 in India time.
        assert_eq!(closed_end(NaiveDate::from_ymd_opt(2019, 3, 15).unwrap()), 1_552_674_600.0 - 1.0);
    }

    // REQ-WEBB-022.A5: the Details panel of an Indian symbol gets the hub's sector, industry and ISIN (found
    // 27/12/2026 on real data: the browser version showed "—" where the desktop app showed them).
    #[test]
    fn req_webb_022_a5_ticker_info_keeps_the_hubs_reference_fields() {
        let m = Market::new("http://127.0.0.1:9", "t").unwrap();
        let w: WireTicker = serde_json::from_str(r#"{"name":"RELIANCE INDUSTRIES LTD","type":"stock","currency":"INR","isin":"INE002A01018","sector":"Oil Gas & Consumable Fuels","industry":"Refineries","sharesOutstanding":13532000000,"marketCap":null}"#).unwrap();
        let i = shape_info(&m.route("NSE:RELIANCE").unwrap(), w);
        assert_eq!((i.sector.as_deref(), i.industry.as_deref(), i.isin.as_deref()), (Some("Oil Gas & Consumable Fuels"), Some("Refineries"), Some("INE002A01018")));
        assert_eq!((i.shares_outstanding, i.market_cap, i.country.as_deref()), (Some(13_532_000_000.0), None, Some("IN")));
        // the owner's token: ₹ crore on the hub, rupees here (scripts/e2e-hub/HUB-API-AUDIT.md)
        let w: WireTicker = serde_json::from_str(r#"{"name":"RELIANCE INDUSTRIES LTD","marketCap":1900000}"#).unwrap();
        assert_eq!(shape_info(&m.route("NSE:RELIANCE").unwrap(), w).market_cap, Some(1.9e13));
        let w: WireTicker = serde_json::from_str(r#"{"name":"X","sector":" ","industry":null}"#).unwrap();
        let i = shape_info(&m.route("NSE:X").unwrap(), w);
        assert_eq!((i.sector, i.industry, i.isin), (None, None, None));
    }

    #[test]
    fn hub_queries() {
        assert_eq!(hub_query(" RELI "), Some("RELI"));
        assert_eq!(hub_query("NSE:RELI"), Some("NSE:RELI"));
        assert_eq!(hub_query("NASDAQ:AAPL"), None);
        assert_eq!(hub_query("  "), None);
    }
}
