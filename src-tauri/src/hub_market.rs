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
use crate::data::types::{Candle, ChartQuote, Snapshot, SymbolSearchResult, TickerInfo};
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
    let before = std::mem::replace(&mut CONFIG.locked().address, checked.clone());
    // Another hub's India screener state is not this one's (REQ-INHUB-013).
    if before.is_some() && before != checked {
        crate::hub_screener::token_changed();
    }
    // A session of another hub ends before anything goes to this one (specs/hub-sign-in.md REQ-HSI-001.A4).
    crate::hub_session::address_changed(checked);
    crate::hub_live::changed();
}

/// The token was saved or forgotten: read it again at the next route.
pub fn token_changed() {
    CONFIG.locked().token = None;
    crate::hub_live::changed();
    // The India screener state read with the old token goes too (REQ-INHUB-013).
    crate::hub_screener::token_changed();
}

/// The hub's address and pasted token while the hub can be asked (the India screener state, REQ-INHUB-012; the live
/// task's config, specs/hub-live-stream.md).
pub fn configured_hub(app: &AppHandle) -> Option<(String, String)> {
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
    observe_time(resp.headers());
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

/// The hub's time on an answer sets the Indian symbols' clock (REQ-INHUB-007); a missing or bad value is left out.
pub(crate) fn observe_time(headers: &reqwest::header::HeaderMap) {
    use opentrader_core::clock;
    if let Some(ms) = clock::header_ms(headers.get(clock::HEADER).and_then(|v| v.to_str().ok())) {
        clock::observe(ms, clock::Source::Hub);
    }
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

/// The Indian symbols' server time (the hub's, REQ-UPS-006).
fn now() -> f64 {
    opentrader_core::clock::now_for(opentrader_core::clock::Market::India)
}

/// How long a data plugin may take for an Indian symbol the hub also serves, before the hub answers (REQ-INHUB-015).
pub const PLUGIN_WAIT: Duration = Duration::from_secs(8);

/// The plugin's answer, given at most `PLUGIN_WAIT` when the hub serves the symbol, then `keep_plugin`'s choice.
pub async fn plugin_first<T>(answer: impl std::future::Future<Output = Result<Vec<T>, String>>, hub_serves: bool) -> Option<Result<Vec<T>, String>> {
    let answer = if hub_serves { tokio::time::timeout(PLUGIN_WAIT, answer).await.unwrap_or_else(|_| Err("plugin did not answer in time".into())) } else { answer.await };
    keep_plugin(answer, hub_serves)
}

/// The plugin's answer about a symbol (its details, its session), given at most `PLUGIN_WAIT` when the hub serves the
/// symbol: `None` (ask the hub) when it fails or takes longer (REQ-INHUB-015).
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

/// A data plugin's answer for an Indian symbol, or `None` to read the hub instead (REQ-INHUB-015): a plugin that fails
/// (its broker login failed) or has no bars gives way to the hub when the hub serves the symbol.
pub fn keep_plugin<T>(answer: Result<Vec<T>, String>, hub_serves: bool) -> Option<Result<Vec<T>, String>> {
    match answer {
        Ok(bars) if !bars.is_empty() || !hub_serves => Some(Ok(bars)),
        Err(e) if !hub_serves => Some(Err(e)),
        _ => None,
    }
}

/// A data plugin's snapshot, or `None` to read the hub's (REQ-INHUB-015): one that fails or has no price gives way.
pub fn keep_plugin_snapshot(answer: Result<Snapshot, String>, hub_serves: bool) -> Option<Result<Snapshot, String>> {
    match answer {
        Ok(s) if s.last > 0.0 || !hub_serves => Some(Ok(s)),
        Err(e) if !hub_serves => Some(Err(e)),
        _ => None,
    }
}

/// The last second of a closed listing's last session.
fn closed_end(last: chrono::NaiveDate) -> f64 {
    // India time has no daylight saving: UTC+05:30 all year.
    let next = (last + chrono::Duration::days(1)).and_hms_opt(0, 0, 0).expect("midnight");
    (next.and_utc().timestamp() - 19_800 - 1) as f64
}

/// The last `days` trading days of `iv` bars, today's included (as a data plugin's); a closed listing's end at its
/// last session.
pub async fn recent(r: &HubRoute, iv: Interval, days: u32) -> Result<Vec<Candle>, String> {
    let cal = SessionCalendar::new(&kept_session(r));
    let closed = closed_day(&r.symbol);
    let today = closed.unwrap_or_else(|| cal.window_end());
    // A closed listing's window ends at its last session; an active one's last full days end yesterday.
    let days_to = closed.map_or_else(|| cal.last_trading_days(days.max(1) as usize), |d| cal.trading_days_before(d, days.max(1) as usize));
    let first = days_to.first().copied().unwrap_or(today);
    let (from, count) = window(&cal, iv, first, today);
    Ok(window_of(&bars(r, iv, from, now(), count).await?, from, count))
}

// --- daily bars kept under the hub's `corrected` (REQ-INHUB-011)

/// A hub symbol's closed daily bars, kept under the `corrected` of the splits answer they were read with.
#[derive(Clone, Default)]
pub struct DailyMemo {
    corrected: Option<String>,
    /// The day (India time) `corrected` was last asked: at most once a day per symbol.
    checked: Option<chrono::NaiveDate>,
    bars: Vec<Candle>,
}

pub type DailyMemos = Mutex<std::collections::HashMap<String, DailyMemo>>;

static DAILY: std::sync::LazyLock<DailyMemos> = std::sync::LazyLock::new(Default::default);

#[derive(Deserialize)]
struct WireSplits {
    #[serde(default)]
    corrected: Option<String>,
}

/// The time the hub last corrected the listing's stored daily bars (`splits?ticker=`'s `corrected`); None: never.
async fn corrected(r: &HubRoute) -> Result<Option<String>, String> {
    let w: WireSplits = get(r, "splits", "splits", &[("ticker", r.symbol.clone())]).await?;
    Ok(w.corrected.filter(|c| !c.is_empty()))
}

/// A `corrected` answer for kept bars: true when they are dropped (a value other than the one they are kept under);
/// `null` keeps them.
fn take_corrected(m: &mut DailyMemo, answer: Option<String>) -> bool {
    match answer {
        Some(c) if m.corrected.as_deref() != Some(c.as_str()) => {
            let had = !m.bars.is_empty();
            *m = DailyMemo { corrected: Some(c), checked: m.checked, bars: Vec::new() };
            had
        }
        _ => false,
    }
}

/// The last `days` sessions of daily bars, the closed ones kept: a later read asks the hub only for the sessions after
/// the kept ones, until the hub's `corrected` of the symbol changes (checked once a day, after the bars are served,
/// so a failed or slow check never holds the chart back).
pub async fn daily(r: &HubRoute, days: u32) -> Result<Vec<Candle>, String> {
    let out = daily_in(&DAILY, r, days).await?;
    if let Some(check) = corrected_due(&DAILY, r) {
        let r = r.clone();
        tauri::async_runtime::spawn(async move {
            let answer = corrected(&r).await;
            settle_corrected(&DAILY, &r.symbol, check, answer);
        });
    }
    Ok(out)
}

async fn daily_in(memos: &DailyMemos, r: &HubRoute, days: u32) -> Result<Vec<Candle>, String> {
    if closed_day(&r.symbol).is_some() {
        return recent(r, Interval::day(), days).await;
    }
    let cal = SessionCalendar::new(&kept_session(r));
    let today = cal.window_end();
    let first = cal.last_trading_days(days.max(1) as usize).first().copied().unwrap_or(today);
    let (from, count) = window(&cal, Interval::day(), first, today);
    let kept = memos.locked().get(&r.symbol).map(|m| m.bars.clone()).unwrap_or_default();
    let covers = kept.first().is_some_and(|b| b.time <= from);
    let mut all = if covers {
        let after = kept.last().map_or(from, |b| b.time + 1.0);
        let tail = bars(r, Interval::day(), after, now(), count).await?;
        kept.into_iter().filter(|b| b.time < after).chain(tail).collect()
    } else {
        bars(r, Interval::day(), from, now(), count).await?
    };
    all.dedup_by(|b, a| a.time == b.time);
    // Only the closed sessions are kept: today's bar is still forming.
    let closed: Vec<Candle> = all.iter().filter(|b| cal.date_of(b.time as i64).is_some_and(|d| d < cal.today())).cloned().collect();
    memos.locked().entry(r.symbol.clone()).or_default().bars = closed;
    Ok(window_of(&all, from, count))
}

/// The day to check `corrected` for, when it was not checked today.
fn corrected_due(memos: &DailyMemos, r: &HubRoute) -> Option<chrono::NaiveDate> {
    if closed_day(&r.symbol).is_some() {
        return None;
    }
    let today = SessionCalendar::new(&kept_session(r)).today();
    let mut m = memos.locked();
    let memo = m.entry(r.symbol.clone()).or_default();
    if memo.checked == Some(today) {
        return None;
    }
    memo.checked = Some(today);
    Some(today)
}

/// A `corrected` check's answer: a failed one keeps the bars (and is asked again on another day).
fn settle_corrected(memos: &DailyMemos, symbol: &str, _day: chrono::NaiveDate, answer: Result<Option<String>, String>) {
    if let Ok(answer) = answer {
        if let Some(m) = memos.locked().get_mut(symbol) {
            take_corrected(m, answer);
        }
    }
}

/// Bars of `iv` strictly before `before_sec`, over `span_days` trading days (the chart's scroll-back).
pub async fn before(r: &HubRoute, iv: Interval, before_sec: f64, span_days: u32) -> Result<Vec<Candle>, String> {
    let to = before_sec - 1.0;
    let cal = SessionCalendar::new(&kept_session(r));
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
pub async fn session(r: &HubRoute) -> SymbolSession {
    let mut s = weekday_session(r);
    if let Some(c) = calendar(r).await {
        s.holidays = c.holidays;
        s.corrections = c.corrections;
    }
    s
}

/// A hub symbol's session with the calendar kept for its exchange, without asking the hub (the bar windows: the
/// chart reads `session` before its first bars, which reads the calendar).
fn kept_session(r: &HubRoute) -> SymbolSession {
    let mut s = weekday_session(r);
    if let Some(c) = CALENDARS.locked().get(&(r.address.clone(), r.exchange().to_string())).and_then(|k| k.calendar.clone()) {
        s.holidays = c.holidays;
        s.corrections = c.corrections;
    }
    s
}

/// A hub symbol's session without its exchange's calendar: every weekday a session (the hub not reachable yet).
fn weekday_session(r: &HubRoute) -> SymbolSession {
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

// --- trading calendar (REQ-INHUB-003, market-data-hub REQ-MKT-012)

#[derive(Deserialize, Default)]
struct WireHoliday {
    #[serde(default)]
    date: String,
}

#[derive(Deserialize, Default)]
struct WireSpecial {
    #[serde(default)]
    date: String,
    #[serde(default)]
    open: String,
    #[serde(default)]
    close: String,
}

#[derive(Deserialize, Default)]
struct WireCalendar {
    #[serde(default)]
    holidays: Vec<WireHoliday>,
    #[serde(default)]
    sessions: Vec<WireSpecial>,
}

/// An exchange's calendar in the session grammar: holidays `YYYYMMDD,…` and special sessions as corrections
/// `HHMM-HHMM:YYYYMMDD,…;…`; `days` the holidays as dates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HubCalendar {
    pub holidays: String,
    pub corrections: String,
    pub days: std::collections::BTreeSet<chrono::NaiveDate>,
}

fn shape_calendar(w: WireCalendar) -> HubCalendar {
    let ymd = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
    let days: std::collections::BTreeSet<chrono::NaiveDate> = w.holidays.iter().filter_map(|h| ymd(&h.date)).collect();
    let holidays = days.iter().map(|d| d.format("%Y%m%d").to_string()).collect::<Vec<_>>().join(",");
    // Special sessions by their hours, so a correction lists every day of the same hours.
    let mut by_hours: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for s in &w.sessions {
        let hhmm = |t: &str| {
            let t = t.replace(':', "");
            (t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit())).then_some(t)
        };
        if let (Some(d), Some(o), Some(c)) = (ymd(&s.date), hhmm(&s.open), hhmm(&s.close)) {
            by_hours.entry(format!("{o}-{c}")).or_default().push(d.format("%Y%m%d").to_string());
        }
    }
    let corrections = by_hours.into_iter().map(|(h, ds)| format!("{h}:{}", ds.join(","))).collect::<Vec<_>>().join(";");
    HubCalendar { holidays, corrections, days }
}

/// A calendar kept for a hub address and exchange: read once per India day; after a failure not asked again for
/// `CALENDAR_RETRY`.
struct KeptCalendar {
    day: chrono::NaiveDate,
    calendar: Option<HubCalendar>,
    failed_at: Option<std::time::Instant>,
}

const CALENDAR_RETRY: Duration = Duration::from_secs(300);

static CALENDARS: std::sync::LazyLock<Mutex<std::collections::HashMap<(String, String), KeptCalendar>>> = std::sync::LazyLock::new(Default::default);

fn india_today() -> chrono::NaiveDate {
    (chrono::Utc::now() + chrono::Duration::seconds(19_800)).date_naive()
}

/// The exchange's calendar from the hub (`GET calendar/{E}`), kept for the day. When the hub cannot be asked, the
/// last one kept serves; with none, None: the session is every weekday (REQ-INHUB-003).
pub async fn calendar(r: &HubRoute) -> Option<HubCalendar> {
    calendar_in(&CALENDARS, r, india_today()).await
}

async fn calendar_in(kept: &Mutex<std::collections::HashMap<(String, String), KeptCalendar>>, r: &HubRoute, today: chrono::NaiveDate) -> Option<HubCalendar> {
    let key = (r.address.clone(), r.exchange().to_string());
    let last = {
        let k = kept.locked();
        match k.get(&key) {
            Some(c) if c.day == today && c.calendar.is_some() => return c.calendar.clone(),
            Some(c) if c.failed_at.is_some_and(|t| t.elapsed() < CALENDAR_RETRY) => return c.calendar.clone(),
            Some(c) => c.calendar.clone(),
            None => None,
        }
    };
    match get::<WireCalendar>(r, "calendar", &format!("calendar/{}", r.exchange()), &[]).await {
        Ok(w) => {
            let c = shape_calendar(w);
            kept.locked().insert(key, KeptCalendar { day: today, calendar: Some(c.clone()), failed_at: None });
            Some(c)
        }
        Err(e) => {
            eprintln!("[hub] {e}");
            kept.locked().insert(key, KeptCalendar { day: today, calendar: last.clone(), failed_at: Some(std::time::Instant::now()) });
            last
        }
    }
}

/// The NSE holidays kept for the configured hub (the India screener's calendar, REQ-INHUB-012); empty until read.
pub fn nse_holidays(address: &str) -> std::collections::BTreeSet<chrono::NaiveDate> {
    CALENDARS.locked().get(&(address.to_string(), "NSE".to_string())).and_then(|c| c.calendar.as_ref()).map(|c| c.days.clone()).unwrap_or_default()
}

/// Reads the NSE calendar of the configured hub when it is not kept for today (the India screener opening).
pub async fn refresh_nse_calendar(address: &str, token: &str) {
    let r = HubRoute { address: address.to_string(), token: token.to_string(), symbol: "NSE:NIFTY_50".into() };
    calendar(&r).await;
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
    /// The latest best bid and ask of today's session, or null (market-data-hub REQ-MKT-010).
    #[serde(default)]
    quote: Option<WireQuote>,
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

// --- bid and ask (REQ-INHUB-008), and the live snapshots (specs/hub-live-stream.md: the poll without a stream, and
// the previous close of its trades)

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

/// A hub quote (market-data-hub REQ-MKT-010): `t` in Unix ms, an empty side `null`.
#[derive(Deserialize, Clone, Default, Debug)]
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
}

#[derive(Deserialize)]
struct WireLives {
    #[serde(default)]
    tickers: Vec<WireLive>,
}

/// A bulk snapshot entry, shaped for the live views: the newest minute bar when it has a price, and the quote, a side
/// the hub leaves empty sent as 0 (REQ-INHUB-008).
fn shape_live(mut w: WireLive) -> opentrader_core::data::market_stream::hub::HubSnap {
    use opentrader_core::data::market_stream::hub::HubSnap;
    let prev_close = w.snap.prev.c.filter(|c| *c > 0.0);
    let quote = Some(chart_quote(&w.ticker, w.snap.quote.take()));
    let s = shape_snapshot(ticker_of(&w.ticker), w.snap);
    let minute = w.minute.and_then(|m| {
        let c = m.c.filter(|c| *c > 0.0)?;
        Some(Candle { time: (m.t? / 1000.0).floor(), open: m.o.unwrap_or(c), high: m.h.unwrap_or(c), low: m.l.unwrap_or(c), close: c, volume: m.v.unwrap_or(0.0) })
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

/// A bulk snapshot entry as the India screener's live row (REQ-INHUB-012): today's daily bar, its change against the
/// previous session's close; None before today's first bar (the state's last bar then serves).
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
        updated_ms: w.snap.updated.filter(|u| *u > 0.0).unwrap_or_else(|| opentrader_core::clock::now_ms()),
        ext: Default::default(),
    })
}

/// The India screener's live rows of `tickers` (the rows its panels show), from the hub's bulk snapshots in requests
/// of at most `SNAPSHOT_BATCH` tickers (the hub's cap). A batch that fails is left out; all failing is an error.
pub async fn screener_live(address: &str, token: &str, tickers: &[String]) -> Result<Vec<opentrader_core::data::market_rest::MarketRow>, String> {
    use opentrader_core::data::market_stream::hub::SNAPSHOT_BATCH;
    let r = HubRoute { address: address.to_string(), token: token.to_string(), symbol: String::new() };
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
struct WireQuoteAnswer {
    #[serde(default)]
    quote: Option<WireQuote>,
}

/// The windows' quote of a hub quote. The hub's quote is all of the symbol's bid and ask, so a side it leaves empty
/// (no quote, a price not above 0, no price) is sent as 0: the page then shows no line, no label and no spread for it
/// rather than keeping the side it had.
fn chart_quote(symbol: &str, q: Option<WireQuote>) -> ChartQuote {
    let q = q.unwrap_or_default();
    let price = |v: Option<f64>| v.filter(|p| p.is_finite() && *p > 0.0);
    let (bid, ask) = (price(q.bid), price(q.ask));
    ChartQuote {
        symbol: symbol.to_string(),
        time: q.t.unwrap_or(0.0),
        bid: Some(bid.unwrap_or(0.0)),
        ask: Some(ask.unwrap_or(0.0)),
        bid_size: bid.and(q.bid_size),
        ask_size: ask.and(q.ask_size),
        bid_exchange: bid.and(q.bid_exchange),
        ask_exchange: ask.and(q.ask_exchange),
    }
}

/// Level 1 of a symbol (`GET quote/{T}`, a level 1 window), read by the hub task's poll (hub_live.rs).
pub async fn quote(r: &HubRoute) -> Result<ChartQuote, String> {
    let w: WireQuoteAnswer = get(r, "quote", &format!("quote/{}", r.symbol), &[]).await?;
    Ok(chart_quote(&r.symbol, w.quote))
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
    // The reference fields scripts read as `syminfo.*` (market-data-hub REQ-MKT-008, REQ-INHUB-009).
    #[serde(default)]
    isin: Option<String>,
    #[serde(default)]
    sector: Option<String>,
    #[serde(default)]
    industry: Option<String>,
    #[serde(default)]
    shares_outstanding: Option<f64>,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    expiration: Option<String>,
    /// The owner's token only (REQ-ISR-004).
    #[serde(default)]
    market_cap: Option<f64>,
}

/// The type scripts read (`syminfo.type`) of a hub listing's type.
fn script_type(kind: &str) -> String {
    match kind {
        "etf" => "fund",
        "future" => "futures",
        k => k,
    }
    .to_string()
}

/// A closed listing's symbol (`XYZ~20190315`, REQ-INHUB-010): the ticker and its last session (`2019-03-15`).
fn closed_of(ticker: &str) -> Option<(&str, String)> {
    let (base, day) = ticker.split_once('~')?;
    let ok = day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| (base, format!("{}-{}-{}", &day[..4], &day[4..6], &day[6..])))
}

/// The last session of a closed listing's symbol, None for an active one.
pub fn closed_day(symbol: &str) -> Option<chrono::NaiveDate> {
    let (_, day) = closed_of(ticker_of(symbol))?;
    chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok()
}

fn ticker_of(symbol: &str) -> &str {
    symbol.split_once(':').map_or(symbol, |(_, t)| t)
}

fn shape_info(r: &HubRoute, w: WireTicker) -> TickerInfo {
    let text = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
    TickerInfo {
        ticker: ticker_of(&r.symbol).to_string(),
        name: text(w.name),
        exchange: Some(r.exchange().to_string()),
        industry: text(w.industry),
        sector: text(w.sector),
        currency: w.currency.or(Some("INR".into())),
        description: None,
        homepage_url: None,
        total_employees: None,
        // Shown only when the hub gives it (the owner's token). The hub sends it in ₹ crore (its stored value,
        // market-data-hub REQ-ISR-004); TickerInfo holds the currency's units, as the US data does.
        market_cap: w.market_cap.filter(|v| v.is_finite() && *v > 0.0).map(|crore| crore * 1e7),
        figi: None,
        symbol_type: w.r#type.as_deref().map(script_type),
        security_type: w.r#type,
        icon_url: None,
        shares_outstanding: w.shares_outstanding.filter(|v| v.is_finite() && *v > 0.0),
        root: text(w.root),
        isin: text(w.isin),
        country: Some("IN".into()),
        expiration: text(w.expiration),
        closed: closed_of(ticker_of(&r.symbol)).map(|(_, d)| d),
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
            // the symbol `EXCHANGE:SYMBOL~YYYYMMDD` back from them).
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

    // specs/india-hub-market.md REQ-INHUB-015.A1, A2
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

    // specs/india-hub-market.md REQ-INHUB-015.A1: a plugin that never answers gives way after PLUGIN_WAIT.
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
            let s = weekday_session(&hub("https://h", sym));
            assert_eq!((s.timezone.as_str(), s.session.as_str()), ("Asia/Kolkata", hours), "{sym}");
            assert!(!s.intervals.iter().any(|i| i.ends_with('S')));
        }
        assert_eq!(weekday_session(&hub("https://h", "CDS:USDINR")).pricescale, 10_000);
    }

    // REQ-INHUB-012.A6: the shown rows only, in requests of at most 100 tickers; a row before today's first bar is
    // left to the state
    #[tokio::test]
    async fn screener_live_rows_poll_the_shown_tickers_in_batches() {
        let first = r#"{"tickers":[{"ticker":"NSE:T0","updated":1766985300000,"change":5,"changePct":0.5,
            "day":{"o":1000,"h":1010,"l":995,"c":1005,"v":12000},"prev":{"o":990,"h":1001,"l":985,"c":1000,"v":9000}},
            {"ticker":"NSE:T1","day":{"o":0,"h":0,"l":0,"c":0,"v":0},"prev":{"c":50}}]}"#;
        let (addr, seen) = stub_many(vec![(200, "", first.to_string()), (200, "", r#"{"tickers":[]}"#.to_string())]).await;
        let tickers: Vec<String> = (0..150).map(|i| format!("NSE:T{i}")).collect();
        let rows = screener_live(&addr, "mdh_live_secret", &tickers).await.unwrap();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!((r.ticker.as_str(), r.last, r.open, r.high, r.low, r.volume, r.prev_close, r.live), ("NSE:T0", 1005.0, 1000.0, 1010.0, 995.0, 12000.0, Some(1000.0), true));
        assert_eq!((r.change, r.change_percent, r.updated_ms), (5.0, 0.5, 1_766_985_300_000.0));
        let seen = seen.await.unwrap();
        let asked = |req: &str| -> usize {
            let q = req.lines().next().unwrap().split("tickers=").nth(1).unwrap().split(' ').next().unwrap().to_string();
            q.split("%2C").count()
        };
        assert_eq!((seen.len(), asked(&seen[0]), asked(&seen[1])), (2, 100, 50));
        assert!(seen[0].starts_with("GET /market/v1/snapshot?tickers=NSE%3AT0%2CNSE%3AT1%2C"), "{}", seen[0]);
        // no hub: an error, nothing shown
        assert!(screener_live("http://127.0.0.1:9", "t", &tickers[..2]).await.is_err());
    }

    // REQ-INHUB-003.A2, A3, A4
    #[tokio::test]
    async fn the_session_follows_the_hub_calendar() {
        let body = r#"{"exchange":"NSE","timezone":"Asia/Kolkata","from":"2025-01-01","to":"2027-12-31","through":"2027-12-31",
            "holidays":[{"date":"2026-12-25","name":"Christmas"},{"date":"2027-01-26","name":"Republic Day"}],
            "sessions":[{"date":"2026-11-08","open":"18:00","close":"19:15","name":"Muhurat trading"}]}"#;
        let (addr, seen) = stub_many(vec![(200, "", body.to_string()), (503, "", r#"{"code":"UPSTREAM_ERROR","error":"down","ref":"r1"}"#.to_string())]).await;
        let kept = Mutex::new(std::collections::HashMap::new());
        let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let r = hub(&addr, "NSE:RELIANCE");
        // A2: holidays and the special session in the session grammar
        let c = calendar_in(&kept, &r, d(2026, 12, 26)).await.unwrap();
        assert_eq!(c.holidays, "20261225,20270126");
        assert_eq!(c.corrections, "1800-1915:20261108");
        assert!(c.days.contains(&d(2026, 12, 25)));
        // A3: kept for the day: the same day asks nothing
        assert_eq!(calendar_in(&kept, &r, d(2026, 12, 26)).await.as_ref(), Some(&c));
        // A4: the next day the hub fails: the kept calendar serves
        assert_eq!(calendar_in(&kept, &r, d(2026, 12, 27)).await.as_ref(), Some(&c));
        let seen = seen.await.unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].starts_with("GET /market/v1/calendar/NSE "), "{}", seen[0]);
        // A4: no hub reachable and nothing kept: every weekday a session
        let none = hub("http://127.0.0.1:9", "NSE:RELIANCE");
        assert_eq!(calendar_in(&Mutex::new(Default::default()), &none, d(2026, 12, 26)).await, None);
        let s = session(&hub("http://127.0.0.1:9", "BSE:500325")).await;
        assert_eq!((s.holidays.as_str(), s.corrections.as_str(), s.session.as_str()), ("", "", "0915-1530"));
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
        // an empty side is sent as 0, so the page clears it (REQ-INHUB-008.A3)
        assert_eq!((q.bid, q.ask, q.bid_exchange.as_deref(), q.ask_exchange.as_deref()), (Some(100.5), Some(0.0), Some("XNSE"), None));
        let idle = got[1].quote.as_ref().unwrap();
        assert_eq!((idle.bid, idle.ask), (Some(0.0), Some(0.0)));
        assert!(got[1].minute.is_none() && got[1].prev_close.is_none());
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

    /// A hub on this computer answering `answers` in turn (status, extra header lines, body); gives back the requests.
    async fn stub_many(answers: Vec<(u16, &'static str, String)>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let task = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, headers, body) in answers {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap();
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                s.write_all(reply.as_bytes()).await.unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
            }
            seen
        });
        (addr, task)
    }

    fn query_of(req: &str, key: &str) -> Option<f64> {
        let line = req.lines().next()?;
        let q = line.split('?').nth(1)?.split(' ').next()?;
        q.split('&').find_map(|kv| kv.strip_prefix(&format!("{key}=")).and_then(|v| v.parse().ok()))
    }

    // REQ-INHUB-007.A1: a hub answer's X-Server-Time sets the Indian symbols' clock, source `hub`.
    #[tokio::test]
    async fn a_hub_answer_sets_the_indian_clock() {
        use opentrader_core::clock;
        let ahead = (clock::system_ms() + 300_000.0).round();
        let header: &'static str = Box::leak(format!("x-server-time: {ahead}\r\n").into_boxed_str());
        let (addr, _req) = stub_many(vec![(200, header, r#"{"name":"RELIANCE INDUSTRIES LTD"}"#.into())]).await;
        ticker_info(&hub(&addr, "NSE:RELIANCE")).await.unwrap();
        let r = clock::reading();
        assert_eq!(r.india.source, Some(clock::Source::Hub));
        assert!((r.india.now - ahead).abs() < 5_000.0, "{} vs {ahead}", r.india.now);
        assert!((r.india.offset - 300_000.0).abs() < 5_000.0);
    }

    // REQ-INHUB-008.A1, A3: the snapshot's quote gives both sides; a missing quote or an ask of 0 empties the side.
    #[test]
    fn quotes_shape_bid_and_ask() {
        let snap: WireSnapshot = serde_json::from_str(r#"{"day":{},"prev":{},"quote":{"t":1766030100000,"bid":100.5,"bidSize":200,"ask":100.6,"askSize":150,"bidExchange":"XNSE","askExchange":"XNSE"}}"#).unwrap();
        let q = chart_quote("NSE:RELIANCE", snap.quote);
        assert_eq!((q.bid, q.ask, q.bid_size, q.ask_size), (Some(100.5), Some(100.6), Some(200.0), Some(150.0)));
        assert!((q.ask.unwrap() - q.bid.unwrap() - 0.1).abs() < 1e-9, "a spread of 0.1");
        let none: WireQuoteAnswer = serde_json::from_str(r#"{"quote":null}"#).unwrap();
        let q = chart_quote("NSE:RELIANCE", none.quote);
        assert_eq!((q.bid, q.ask), (Some(0.0), Some(0.0)), "no quote: both sides empty");
        let one: WireQuoteAnswer = serde_json::from_str(r#"{"quote":{"t":1,"bid":100.5,"bidSize":200,"ask":0,"askSize":null}}"#).unwrap();
        let q = chart_quote("NSE:RELIANCE", one.quote);
        assert_eq!((q.bid, q.ask, q.ask_size), (Some(100.5), Some(0.0), None), "the bid stays, the ask is empty");
    }

    // REQ-INHUB-008.A2: a level 1 view reads `quote/{T}` with the token.
    #[tokio::test]
    async fn level1_reads_the_quote_route() {
        let (addr, req) = stub_many(vec![(200, "", r#"{"quote":{"t":1766030100000,"bid":100.5,"bidSize":200,"ask":100.6,"askSize":150,"bidExchange":"XNSE","askExchange":"XNSE"}}"#.into())]).await;
        let q = quote(&hub(&addr, "NSE:RELIANCE")).await.unwrap();
        let req = req.await.unwrap();
        assert!(req[0].starts_with("GET /market/v1/quote/NSE:RELIANCE "), "{}", req[0]);
        assert!(req[0].to_lowercase().contains("authorization: bearer mdh_live_secret"));
        assert_eq!((q.bid, q.bid_size, q.ask, q.ask_size), (Some(100.5), Some(200.0), Some(100.6), Some(150.0)));
        assert_eq!((q.bid_exchange.as_deref(), q.ask_exchange.as_deref()), (Some("XNSE"), Some("XNSE")));
    }

    // REQ-INHUB-009.A1..A3: the details carry the reference fields scripts read; a null one stays unknown (na).
    #[test]
    fn details_carry_the_syminfo_fields() {
        let i = shape_info(&hub("https://h", "NSE:RELIANCE"), serde_json::from_str(r#"{"name":"RELIANCE INDUSTRIES LTD","type":"stock","currency":"INR","isin":"INE002A01018","sector":null,"industry":"Refineries","sharesOutstanding":13532000000,"listDate":"1995-11-29","root":null,"expiration":null,"marketCap":null}"#).unwrap());
        assert_eq!((i.isin.as_deref(), i.country.as_deref(), i.currency.as_deref()), (Some("INE002A01018"), Some("IN"), Some("INR")));
        assert_eq!((i.sector.as_deref(), i.industry.as_deref(), i.shares_outstanding), (None, Some("Refineries"), Some(13_532_000_000.0)));
        assert_eq!((i.market_cap, i.root.as_deref(), i.symbol_type.as_deref()), (None, None, Some("stock")));
        let f = shape_info(&hub("https://h", "NFO:NIFTY26DECFUT"), serde_json::from_str(r#"{"name":"NIFTY DEC FUT","type":"future","root":"NIFTY","expiration":"2026-12-29"}"#).unwrap());
        assert_eq!((f.root.as_deref(), f.expiration.as_deref(), f.symbol_type.as_deref()), (Some("NIFTY"), Some("2026-12-29"), Some("futures")));
        let owner = shape_info(&hub("https://h", "NSE:RELIANCE"), serde_json::from_str(r#"{"marketCap":1900000}"#).unwrap());
        assert_eq!(owner.market_cap, Some(1.9e13), "shown when the hub gives it, ₹ crore to ₹");
    }

    // REQ-INHUB-010.A1, A2: a closed listing is its own search line, routes to the hub, and charts daily bars only,
    // none after its last session, with no quote poll.
    #[tokio::test]
    async fn closed_listings() {
        let rows = super::search_rows(serde_json::from_str(r#"{"tickers":[{"ticker":"NSE:XYZ","name":"XYZ LTD","market":"stocks","type":"stock","closed":null},{"ticker":"NSE:XYZ~20190315","name":"XYZ LTD","market":"stocks","type":"stock","closed":"2019-03-15"}]}"#).unwrap());
        assert_eq!((rows[0].ticker.as_str(), rows[0].closed.as_deref()), ("XYZ", None));
        assert_eq!((rows[1].ticker.as_str(), rows[1].closed.as_deref()), ("XYZ", Some("2019-03-15")));
        let r = route_for(Some("https://h"), Some("t"), "NSE:XYZ~20190315").unwrap();
        assert_eq!(closed_day(&r.symbol), chrono::NaiveDate::from_ymd_opt(2019, 3, 15));
        assert_eq!(closed_day("NSE:XYZ"), None);
        // minutes: nothing asked (no hub listens there)
        assert!(bars(&hub("http://127.0.0.1:9", "NSE:XYZ~20190315"), Interval::minutes(5), 0.0, 2e9, 10).await.unwrap().is_empty());
        let (addr, req) = stub_many(vec![(200, "", r#"{"t":[1552588200000],"o":[1],"h":[2],"l":[0.5],"c":[1.5],"v":[10]}"#.into())]).await;
        let got = recent(&hub(&addr, "NSE:XYZ~20190315"), Interval::day(), 30).await.unwrap();
        let req = req.await.unwrap();
        assert!(req[0].contains("tf=1d"), "{}", req[0]);
        let end = query_of(&req[0], "to").unwrap() / 1000.0;
        assert!(end < 1_552_674_600.0, "none after 15/03/2019 (India time): {end}");
        assert_eq!(got.len(), 1);
        // no live data: a closed listing is never subscribed, so the hub task polls no snapshot or quote of it
        assert_eq!(opentrader_core::commands::live_symbol(Some("NSE:XYZ~20190315".into())), None);
        assert_eq!(opentrader_core::commands::live_symbol(Some("NSE:XYZ".into())).as_deref(), Some("NSE:XYZ"));
    }

    fn day_bars(days: &[i64]) -> String {
        // 00:00 India time of each day number since 1970-01-01.
        let t: Vec<String> = days.iter().map(|d| ((d * 86_400 - 19_800) * 1000).to_string()).collect();
        let ones = vec!["1"; days.len()].join(",");
        format!(r#"{{"t":[{}],"o":[{ones}],"h":[{ones}],"l":[{ones}],"c":[{ones}],"v":[{ones}]}}"#, t.join(","))
    }

    // REQ-INHUB-011.A1..A4: kept daily bars are read again in full only when `corrected` changes.
    #[tokio::test]
    async fn corrected_drops_the_kept_daily_bars() {
        let memos: DailyMemos = Default::default();
        let today = chrono::Utc::now().date_naive();
        let day0 = today.signed_duration_since(chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days();
        let past: Vec<i64> = (day0 - 60..day0 - 1).filter(|d| (d + 3) % 7 < 5).collect();
        let (addr, req) = stub_many(vec![(200, "", day_bars(&past)), (200, "", day_bars(&[])), (200, "", day_bars(&past))]).await;
        let r = hub(&addr, "NSE:RELIANCE");
        // A first load asks the whole window and keeps the closed sessions.
        daily_in(&memos, &r, 20).await.unwrap();
        assert!(!memos.locked()["NSE:RELIANCE"].bars.is_empty());
        // A4: null and the same value keep them.
        let mut m = memos.locked()["NSE:RELIANCE"].clone();
        assert!(!take_corrected(&mut m, None) && !m.bars.is_empty());
        settle_corrected(&memos, "NSE:RELIANCE", today, Err("splits: hub answered HTTP 503".into()));
        assert!(!memos.locked()["NSE:RELIANCE"].bars.is_empty(), "A3: a failed check keeps the bars");
        // A2: the next load asks only the sessions after the kept ones.
        daily_in(&memos, &r, 20).await.unwrap();
        // A1: a new `corrected` drops them; the next load asks the whole window again.
        settle_corrected(&memos, "NSE:RELIANCE", today, Ok(Some("2026-12-20T10:00:00Z".into())));
        assert!(memos.locked()["NSE:RELIANCE"].bars.is_empty());
        let mut same = memos.locked()["NSE:RELIANCE"].clone();
        same.bars = vec![Candle { time: 1.0, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 }];
        assert!(!take_corrected(&mut same, Some("2026-12-20T10:00:00Z".into())), "the value kept under: kept");
        daily_in(&memos, &r, 20).await.unwrap();
        let req = req.await.unwrap();
        let from: Vec<f64> = req.iter().map(|q| query_of(q, "from").unwrap()).collect();
        let last_kept = (*past.last().unwrap() * 86_400 - 19_800) as f64 * 1000.0;
        assert!(from[1] > last_kept, "A2: only after the kept sessions ({} vs {last_kept})", from[1]);
        assert_eq!(from[2], from[0], "A1: the full range again");
    }
}
