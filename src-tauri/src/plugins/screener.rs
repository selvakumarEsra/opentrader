/*
 * Stock Screener markets served by data plugins (specs/screener-plugin-markets.md, plugins/PROTOCOL.md, data.screen): India from
 * the Zerodha plugin, USA (moomoo) from the moomoo plugin. A plugin declares its markets in its manifest
 * (`screener`); while a screener panel shows one, the app asks the plugin for its rows (`data.screen`) every
 * `POLL` and holds them as a screener table, so scans run on rows the app already holds (REQ-SCREEN-MKT-002).
 *
 * A plugin's rows carry the values the screener shows (the plugin computes them with the live price): the table
 * joins them "at the close", so each is read as sent. Market cap, P/E and P/B come from the inputs the app's own
 * data uses (`shares`, `f.eps_dil_ttm`, `f.book_ps_fq`). Fields the plugin does not give are unavailable.
 *
 * A market's key is `<plugin>:<market>` (`zerodha:IN`).
 *
 * With the owner's market data hub set, India's columns are the hub's India screener state (hub_screener.rs,
 * specs/india-hub-market.md REQ-INHUB-012): the plugin's rows then give each listing's live bar only, and with no data
 * plugin serving India the hub's market (`hub:IN`) lists the state's last bars, the rows its panels show live from the
 * hub (bulk snapshots of those rows only; with `stream:rt` their trades through the hub's live task as well).
 */
use super::Plugins;
use chrono::NaiveDate;
use opentrader_core::data::market_rest::{MarketRow, RefTicker};
use opentrader_core::screener::fields::{self, FieldInfo};
use opentrader_core::screener::india::{Extra, Holidays};
use opentrader_core::screener::scan::{self, ScanRequest, ScanResult};
use opentrader_core::screener::state::{StateFile, STATE_VERSION};
use opentrader_core::screener::table::{Join, Row, Table};
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How often a shown market's rows are asked for (the plugin refreshes them on its own pace).
const POLL: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(30);

/// A market the enabled data plugins serve.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarket {
    /// `zerodha:IN`.
    pub key: String,
    pub plugin: String,
    pub plugin_name: String,
    /// `IN`, `US`.
    pub market: String,
}

/// A market's rows as last received, for the screener's status.
#[derive(Clone, Debug, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketStatus {
    pub key: String,
    pub rows: u32,
    pub currency: String,
    /// When the plugin last built the rows (UNIX ms).
    pub updated_ms: Option<f64>,
    /// What the plugin is doing ("Daily history: 812 of 2,040 stocks").
    pub status: Option<String>,
    /// Why the last refresh failed (the plugin's error, or that it did not answer), and when (UNIX ms).
    pub error: Option<String>,
    pub error_ms: Option<f64>,
}

/// After each answer (or failed ask) of a shown market: the panels showing it scan again.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct PluginScreenerUpdate {
    pub key: String,
    pub version: u32,
}

/// `data.screen`'s answer (plugins/PROTOCOL.md, data.screen).
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Answer {
    pub currency: String,
    pub rows: Vec<AnswerRow>,
    pub updated: Option<f64>,
    pub status: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnswerRow {
    pub ticker: String,
    pub name: String,
    pub exchange: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub time: f64,
    pub live: bool,
    pub price: f64,
    pub change: f64,
    pub change_percent: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub volume: f64,
    pub prev_close: Option<f64>,
    pub values: BTreeMap<String, Option<f64>>,
}

struct Shown {
    table: Arc<Table>,
    status: PluginMarketStatus,
    owners: HashSet<String>,
    polling: bool,
}

#[derive(Default)]
pub struct PluginMarkets {
    markets: Mutex<Vec<PluginMarket>>,
    shown: Mutex<HashMap<String, Shown>>,
}

/// The screener table of an answer: every row joined at the close, its values the state's.
pub fn table_of(version: u32, a: &Answer, today: NaiveDate) -> Table {
    let refs: Vec<RefTicker> = a
        .rows
        .iter()
        .map(|r| RefTicker { ticker: r.ticker.clone(), name: r.name.clone(), kind: r.kind.clone(), exchange: r.exchange.clone(), currency: a.currency.clone(), market: "stocks".into(), primary: None })
        .collect();
    let n = a.rows.len();
    let mut num: HashMap<String, Vec<Option<f64>>> = HashMap::new();
    for (i, r) in a.rows.iter().enumerate() {
        for (k, v) in &r.values {
            num.entry(k.clone()).or_insert_with(|| vec![None; n])[i] = v.filter(|v| v.is_finite());
        }
    }
    // The state's compact columns (core screener/state.rs).
    let num = num.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect();
    let state = StateFile { version: STATE_VERSION, asof: today, tickers: a.rows.iter().map(|r| r.ticker.clone()).collect(), num, text: HashMap::new() };
    let rows = a
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| Row {
            m: MarketRow {
                ticker: r.ticker.clone(),
                last: r.price,
                change: r.change,
                change_percent: r.change_percent,
                open: r.open,
                high: r.high,
                low: r.low,
                volume: r.volume,
                prev_close: r.prev_close,
                live: r.live,
                updated_ms: r.time,
                ext: Default::default(),
            },
            r: Some(i),
            st: Some(i),
            join: Join::AtClose,
            day: None,
        })
        .collect();
    // "Last trade time" reads the US gateway table's session clock; a plugin market has none (REQ-UPS-019).
    Table { version, updated_ms: a.updated, rows, refs: Arc::new(refs), state: Some(Arc::new(state)), blbr: None, complete: true, session: None }
}

/// The field catalog of a plugin market: a state field is available only when the plugin gives it.
pub fn catalog_of(t: &Table) -> Vec<FieldInfo> {
    let held = |k: &str| t.state.as_ref().is_some_and(|s| s.num.contains_key(k) || s.text.contains_key(k));
    fields::catalog(t)
        .into_iter()
        .map(|mut f| {
            if f.source == "state" && !f.id.starts_with("f.") {
                f.available = match f.id.as_str() {
                    "market_cap_basic" => held("shares"),
                    "f.pe" | "f.pb" => f.available,
                    id => held(id),
                };
            }
            f
        })
        .collect()
}

/// A plugin row's quote.
fn quote_of(r: &AnswerRow, live: bool) -> MarketRow {
    MarketRow {
        ticker: r.ticker.clone(),
        last: r.price,
        change: r.change,
        change_percent: r.change_percent,
        open: r.open,
        high: r.high,
        low: r.low,
        volume: r.volume,
        prev_close: r.prev_close,
        live,
        updated_ms: r.time,
        ext: Default::default(),
    }
}

/// India's view of the hub's state (`india::with_listings`), kept while the state and the extra listings are the same.
static INDIA_VIEW: Mutex<Option<(usize, Vec<String>, Arc<StateFile>)>> = Mutex::new(None);

fn india_view(state: &Arc<StateFile>, extra: Vec<Extra>) -> Arc<StateFile> {
    let key = (Arc::as_ptr(state) as *const u8 as usize, extra.iter().map(|e| e.ticker.clone()).collect::<Vec<_>>());
    let mut held = INDIA_VIEW.locked();
    if let Some((p, t, v)) = held.as_ref() {
        if (*p, t) == (key.0, &key.1) {
            return v.clone();
        }
    }
    let view = opentrader_core::screener::india::with_listings(state, &extra);
    *held = Some((key.0, key.1, view.clone()));
    view
}

/// India from the hub's state, each listing's live bar the plugin's row of it (REQ-INHUB-012). A listing only the
/// plugin lists (an index the hub does not serve) is a row too, with the plugin's quote (REQ-SCREEN-MKT-011.A3).
fn india_table(version: u32, state: Arc<StateFile>, a: &Answer, holidays: &Holidays) -> Table {
    let live: HashMap<String, MarketRow> =
        a.rows.iter().filter(|r| r.live && r.time > 0.0).map(|r| (r.ticker.to_ascii_uppercase(), quote_of(r, true))).collect();
    let extra_rows: Vec<&AnswerRow> = {
        let held = state.index();
        a.rows.iter().filter(|r| !held.contains_key(r.ticker.as_str())).collect()
    };
    let extra = extra_rows.iter().map(|r| Extra { ticker: r.ticker.clone(), name: r.name.clone(), exchange: r.exchange.clone(), kind: r.kind.clone() }).collect();
    let base = state.tickers.len();
    let view = india_view(&state, extra);
    let mut t = opentrader_core::screener::india::build_with(version, view, &live, opentrader_core::clock::utc_for(opentrader_core::clock::Market::India), holidays);
    // A plugin listing with no live bar (no price yet, its broker login failed) keeps its row as the plugin sends it.
    let shown: HashSet<usize> = t.rows.iter().filter_map(|r| r.st).collect();
    for (k, r) in extra_rows.iter().enumerate() {
        let i = base + k;
        if !shown.contains(&i) {
            t.rows.push(Row { m: quote_of(r, r.live), r: Some(i), st: Some(i), join: Join::AtClose, day: None });
        }
    }
    t
}

/// NSE's holidays of the configured hub's calendar (REQ-INHUB-012), kept by hub_market.rs; none until read.
fn nse_holidays(app: &AppHandle) -> Holidays {
    crate::hub_market::configured_hub(app).map(|(a, _)| crate::hub_market::nse_holidays(&a)).unwrap_or_default()
}

/// The hub's India market alone: the state's rows, the shown ones with their live bar from the hub.
fn hub_table(app: &AppHandle) -> Arc<Table> {
    match crate::hub_screener::held() {
        Some((state, version)) => {
            let (live, live_version) = {
                let h = HUB_LIVE.locked();
                (h.live.iter().map(|(t, r)| (t.clone(), MarketRow { ticker: r.ticker.clone(), ..*r })).collect::<HashMap<_, _>>(), h.version)
            };
            Arc::new(opentrader_core::screener::india::build_with(
                version.wrapping_add(live_version),
                india_view(&state, Vec::new()),
                &live,
                opentrader_core::clock::utc_for(opentrader_core::clock::Market::India),
                &nse_holidays(app),
            ))
        }
        None => Arc::new(Table::empty()),
    }
}

// --- the hub's India market's live rows (REQ-INHUB-012)

/// Shown rows asked of the hub at most, all panels together (two bulk requests).
const HUB_VISIBLE_MAX: usize = 2 * opentrader_core::data::market_stream::hub::SNAPSHOT_BATCH;
/// With `stream:rt` the trades move the prices; the snapshots then only refresh the day's bar.
const HUB_STREAM_POLL: Duration = Duration::from_secs(60);
/// The hub live task's owner of the screener's rows.
const HUB_STREAM_OWNER: &str = "screener:hub:IN";

/// The panels showing `hub:IN`, the rows each shows, and those rows' live bars.
#[derive(Default)]
struct HubLiveRows {
    owners: HashSet<String>,
    visible: BTreeMap<String, Vec<String>>,
    live: HashMap<String, MarketRow>,
    /// Bumped with every change of `live`: the table's version moves with it.
    version: u32,
    /// `live` changed since the panels were last told.
    dirty: bool,
    polling: bool,
}

static HUB_LIVE: std::sync::LazyLock<Mutex<HubLiveRows>> = std::sync::LazyLock::new(Default::default);
static HUB_WAKE: std::sync::LazyLock<tokio::sync::Notify> = std::sync::LazyLock::new(tokio::sync::Notify::new);

impl HubLiveRows {
    /// The rows the panels show, each once, at most `HUB_VISIBLE_MAX`.
    fn shown(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.visible.values().flatten().filter(|t| seen.insert(t.as_str())).take(HUB_VISIBLE_MAX).cloned().collect()
    }

    /// A poll's rows: the shown rows' bars replace theirs, the rows no longer shown go.
    fn polled(&mut self, rows: Vec<MarketRow>) {
        let shown: HashSet<String> = self.shown().into_iter().collect();
        self.live.retain(|t, _| shown.contains(t));
        for r in rows.into_iter().filter(|r| shown.contains(&r.ticker)) {
            self.live.insert(r.ticker.clone(), r);
        }
        self.version = self.version.wrapping_add(1);
        self.dirty = true;
    }

    /// A trade of a shown row (the hub's live task): its price, range and change move; true when it changed a row.
    fn trade(&mut self, symbol: &str, price: f64, now_ms: f64) -> bool {
        let Some(r) = self.live.get_mut(&symbol.to_ascii_uppercase()) else { return false };
        if price <= 0.0 || (r.last == price && r.updated_ms >= now_ms) {
            return false;
        }
        r.last = price;
        r.high = r.high.max(price);
        r.low = if r.low > 0.0 { r.low.min(price) } else { price };
        if let Some(p) = r.prev_close {
            r.change = price - p;
            r.change_percent = r.change / p * 100.0;
        }
        r.updated_ms = r.updated_ms.max(now_ms);
        self.version = self.version.wrapping_add(1);
        self.dirty = true;
        true
    }
}

/// A quote of the hub's live task (`HostRef::on_quote`: every streamed trade and polled snapshot): a shown row of the
/// hub's India market takes its price.
pub fn on_hub_quote(symbol: &str, last: f64) {
    HUB_LIVE.locked().trade(symbol, last, opentrader_core::clock::now_ms());
}

/// Whether the hub token holds `stream:rt` (the hub's live task streams the shown rows' trades).
fn hub_streams(address: &str) -> bool {
    crate::hub_session::signed_in_to(address) && crate::hub_session::has_scope(address, "stream:rt")
}

/// The shown rows go to the hub's live task when it streams, none when it polls (the screener polls them itself).
fn subscribe_stream(app: &AppHandle, symbols: Vec<String>) {
    if let Some(live) = app.try_state::<opentrader_core::data::market_stream::hub::HubLive>() {
        let _ = live.tx.try_send(opentrader_core::data::market_stream::SubscribeMsg::SetWatchlist { owner: HUB_STREAM_OWNER.into(), symbols });
    }
}

/// Polls the hub's bulk snapshots of the shown rows while a panel shows `hub:IN`: every `POLL`, or every
/// `HUB_STREAM_POLL` while the trades stream; tells the panels when the rows changed.
async fn hub_poll(app: AppHandle) {
    let mut last_poll: Option<std::time::Instant> = None;
    let mut last_shown: Vec<String> = Vec::new();
    let mut streamed: Vec<String> = Vec::new();
    loop {
        let shown = {
            let mut h = HUB_LIVE.locked();
            if h.owners.is_empty() {
                h.polling = false;
                h.live.clear();
                drop(h);
                subscribe_stream(&app, Vec::new());
                return;
            }
            h.shown()
        };
        let hub = crate::hub_market::configured_hub(&app);
        let streams = hub.as_ref().is_some_and(|(a, _)| hub_streams(a));
        let every = if streams { HUB_STREAM_POLL } else { POLL };
        let to_stream = if streams { shown.clone() } else { Vec::new() };
        if to_stream != streamed {
            subscribe_stream(&app, to_stream.clone());
            streamed = to_stream;
        }
        let due = shown != last_shown || last_poll.is_none_or(|t| t.elapsed() >= every);
        if let (Some((address, token)), true, false) = (hub, due, shown.is_empty()) {
            last_poll = Some(std::time::Instant::now());
            match crate::hub_market::screener_live(&address, &token, &shown).await {
                Ok(rows) => HUB_LIVE.locked().polled(rows),
                Err(e) => eprintln!("[screener] hub live rows: {e}"),
            }
        }
        last_shown = shown;
        let version = {
            let mut h = HUB_LIVE.locked();
            std::mem::take(&mut h.dirty).then_some(h.version)
        };
        if let Some(v) = version {
            let base = crate::hub_screener::held().map_or(0, |(_, sv)| sv);
            let _ = PluginScreenerUpdate { key: crate::hub_screener::MARKET_KEY.into(), version: base.wrapping_add(v) }.emit(&app);
        }
        let _ = tokio::time::timeout(POLL, HUB_WAKE.notified()).await;
    }
}

/// The rows a panel showing `key` shows now (`owner` as `plugin_screener_open`'s): for the hub's India market, their
/// prices are kept live (REQ-INHUB-012); other markets need no list.
#[tauri::command]
#[specta::specta]
pub fn plugin_screener_visible(key: String, owner: String, tickers: Vec<String>) {
    if key != crate::hub_screener::MARKET_KEY {
        return;
    }
    let mut h = HUB_LIVE.locked();
    if !h.owners.contains(&owner) {
        return;
    }
    let list: Vec<String> = tickers.into_iter().map(|t| t.trim().to_ascii_uppercase()).filter(|t| !t.is_empty()).take(HUB_VISIBLE_MAX).collect();
    if h.visible.get(&owner) != Some(&list) {
        h.visible.insert(owner, list);
        HUB_WAKE.notify_one();
    }
}

impl PluginMarkets {
    fn table(&self, app: &AppHandle, key: &str) -> Arc<Table> {
        if key == crate::hub_screener::MARKET_KEY {
            return hub_table(app);
        }
        self.shown.locked().get(key).map(|s| s.table.clone()).unwrap_or_else(|| Arc::new(Table::empty()))
    }

    fn served(&self, key: &str) -> Option<PluginMarket> {
        self.markets.locked().iter().find(|m| m.key == key).cloned()
    }
}

/// The hub's India market, listed while the hub is set and allows India, and no data plugin serves India.
fn hub_market(app: &AppHandle, plugin_markets: &[PluginMarket]) -> Option<PluginMarket> {
    let served = plugin_markets.iter().any(|m| m.market == "IN");
    // The hub set with a pasted token, or signed in to it (REQ-INHUB-013).
    let set = crate::hub_market::configured_hub(app).is_some();
    (!served && set && !crate::hub_screener::blocked()).then(|| PluginMarket {
        key: crate::hub_screener::MARKET_KEY.into(),
        plugin: "hub".into(),
        plugin_name: "Market data hub".into(),
        market: "IN".into(),
    })
}

/// The hub's India state changed (a new copy, a refusal, a new token): the panels showing India scan again and the
/// market list is read again.
pub fn india_state_changed(app: &AppHandle) {
    let Some(pm) = app.try_state::<PluginMarkets>() else { return };
    let keys: Vec<String> = pm.markets.locked().iter().filter(|m| m.market == "IN").map(|m| m.key.clone()).collect();
    let version = crate::hub_screener::held().map_or(0, |(_, v)| v);
    for key in keys.into_iter().chain([crate::hub_screener::MARKET_KEY.to_string()]) {
        let _ = PluginScreenerUpdate { key, version }.emit(app);
    }
    let _ = super::PluginsChanged.emit(app);
}

/// The field catalog of a market: a field of the hub's India state, `f.` fundamentals included, is offered only when
/// the state holds its key (a non-owner token's state has no fundamentals, REQ-INHUB-012.A3).
fn catalog_for(key: &str, t: &Table) -> Vec<FieldInfo> {
    let hub_built = t.session.is_some() && t.state.as_ref().is_some_and(|s| s.text.contains_key("listing"));
    if !hub_built || !(key == crate::hub_screener::MARKET_KEY || key.ends_with(":IN")) {
        return catalog_of(t);
    }
    opentrader_core::screener::india::catalog(t)
}

fn markets(app: &AppHandle) -> tauri::State<'_, PluginMarkets> {
    app.state::<PluginMarkets>()
}

pub fn init(app: &AppHandle) {
    app.manage(PluginMarkets::default());
}

/// The markets of the enabled data plugins: `(plugin id, plugin name, market ids)`.
pub fn set_markets(app: &AppHandle, served: Vec<(String, String, Vec<String>)>) {
    let Some(pm) = app.try_state::<PluginMarkets>() else { return };
    let list: Vec<PluginMarket> = served
        .into_iter()
        .flat_map(|(plugin, name, ms)| {
            ms.into_iter().map(move |m| PluginMarket { key: format!("{plugin}:{m}"), plugin: plugin.clone(), plugin_name: name.clone(), market: m })
        })
        .collect();
    *pm.markets.locked() = list;
}

fn status_of(pm: &PluginMarkets, key: &str) -> PluginMarketStatus {
    pm.shown.locked().get(key).map(|s| s.status.clone()).unwrap_or_else(|| PluginMarketStatus { key: key.into(), ..Default::default() })
}

/// Asks the market's plugin for its rows while a panel shows the market.
async fn poll(app: AppHandle, market: PluginMarket) {
    let mut version = 0u32;
    loop {
        let hub = app.state::<Plugins>().hub.clone();
        let asked = hub.request(&market.plugin, "data.screen", json!({ "market": market.market }), TIMEOUT).await;
        let now_ms = opentrader_core::clock::now_ms();
        version = version.wrapping_add(1);
        {
            let pm = markets(&app);
            let mut shown = pm.shown.locked();
            let Some(s) = shown.get_mut(&market.key) else { return };
            if s.owners.is_empty() {
                s.polling = false;
                return;
            }
            match asked.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<Answer>(v).map_err(|e| format!("{}: {e}", market.plugin_name))) {
                Ok(a) => {
                    let today = opentrader_core::clock::utc().date_naive();
                    s.table = Arc::new(match (market.market.as_str(), crate::hub_screener::held()) {
                        ("IN", Some((state, _))) => india_table(version, state, &a, &nse_holidays(&app)),
                        _ => table_of(version, &a, today),
                    });
                    // The hub's last failure is named beside the plugin's; its last state stays (REQ-SCREEN-MKT-011.A4).
                    let hub_error = if market.market == "IN" { crate::hub_screener::error() } else { None };
                    let error = match (a.error, hub_error) {
                        (Some(p), Some(h)) => Some(format!("{p} · {h}")),
                        (p, h) => p.or(h),
                    };
                    s.status = PluginMarketStatus {
                        key: market.key.clone(),
                        rows: s.table.rows.len() as u32,
                        currency: a.currency.clone(),
                        updated_ms: a.updated.or(s.table.updated_ms),
                        status: a.status.clone(),
                        error_ms: error.as_ref().map(|_| now_ms),
                        error,
                    };
                }
                // The last rows stay (REQ-SCREEN-MKT-002.A3).
                Err(e) => {
                    s.status.error = Some(e);
                    s.status.error_ms = Some(now_ms);
                }
            }
        }
        let _ = PluginScreenerUpdate { key: market.key.clone(), version }.emit(&app);
        tokio::time::sleep(POLL).await;
    }
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_markets(app: AppHandle) -> Vec<PluginMarket> {
    let mut list = markets(&app).markets.locked().clone();
    list.extend(hub_market(&app, &list));
    list
}

/// Start showing `key` for `owner` ("<window label>:screener").
#[tauri::command]
#[specta::specta]
pub fn plugin_screener_open(app: AppHandle, key: String, owner: String) -> Result<PluginMarketStatus, String> {
    let pm = markets(&app);
    if key == crate::hub_screener::MARKET_KEY {
        // The hub's India market: the state held, no plugin to ask; the rows the panel shows are kept live from the hub
        // (REQ-INHUB-012), on NSE's calendar.
        let start = {
            let mut h = HUB_LIVE.locked();
            h.owners.insert(owner);
            !std::mem::replace(&mut h.polling, true)
        };
        if start {
            tauri::async_runtime::spawn(hub_poll(app.clone()));
        }
        if let Some((address, token)) = crate::hub_market::configured_hub(&app) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let before = crate::hub_market::nse_holidays(&address);
                crate::hub_market::refresh_nse_calendar(&address, &token).await;
                if crate::hub_market::nse_holidays(&address) != before {
                    india_state_changed(&app);
                }
            });
        }
        return Ok(hub_status());
    }
    let market = pm.served(&key).ok_or_else(|| format!("No enabled plugin serves the screener market {key}"))?;
    let start = {
        let mut shown = pm.shown.locked();
        let s = shown.entry(key.clone()).or_insert_with(|| Shown {
            table: Arc::new(Table::empty()),
            status: PluginMarketStatus { key: key.clone(), ..Default::default() },
            owners: HashSet::new(),
            polling: false,
        });
        s.owners.insert(owner);
        !std::mem::replace(&mut s.polling, true)
    };
    if start {
        tauri::async_runtime::spawn(poll(app.clone(), market));
    }
    Ok(status_of(&pm, &key))
}

/// Stop showing `key` for `owner`; with no owner left, the plugin is no longer asked (REQ-SCREEN-MKT-002.A1).
#[tauri::command]
#[specta::specta]
pub fn plugin_screener_close(app: AppHandle, key: String, owner: String) {
    if key == crate::hub_screener::MARKET_KEY {
        let mut h = HUB_LIVE.locked();
        h.owners.remove(&owner);
        h.visible.remove(&owner);
        HUB_WAKE.notify_one();
        return;
    }
    if let Some(s) = markets(&app).shown.locked().get_mut(&key) {
        s.owners.remove(&owner);
    }
}

/// The hub's India market's status: the state's rows and session.
fn hub_status() -> PluginMarketStatus {
    let held = crate::hub_screener::held();
    PluginMarketStatus {
        key: crate::hub_screener::MARKET_KEY.into(),
        rows: held.as_ref().map_or(0, |(s, _)| s.tickers.len() as u32),
        currency: "INR".into(),
        updated_ms: held.map(|(s, _)| opentrader_core::screener::india::ist_midnight_ms(s.asof) + 15.5 * 3_600_000.0),
        status: None,
        error_ms: crate::hub_screener::error().map(|_| opentrader_core::clock::now_ms()),
        error: crate::hub_screener::error(),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_screener_scan(app: AppHandle, key: String, req: ScanRequest) -> Result<ScanResult, String> {
    if key == crate::hub_screener::MARKET_KEY {
        // A screener opening during a download reads the copy it writes (REQ-INHUB-013).
        crate::hub_screener::settled().await;
        if crate::hub_screener::held().is_none() {
            // No copy yet: a watchlist's few symbols are read by full ticker (REQ-INHUB-014); a failure gives no rows.
            let tickers = req.tickers.clone().unwrap_or_default();
            let creds = if tickers.is_empty() { None } else { crate::hub_screener::credentials(&app).await };
            let Some((address, _, token)) = creds else {
                return scan::run(&Table::empty(), &req).map_err(|e| e.to_string());
            };
            let table = match crate::hub_screener::subset(&address, &token, &tickers).await {
                Ok(state) => opentrader_core::screener::india::build_with(0, Arc::new(state), &HashMap::new(), opentrader_core::clock::utc_for(opentrader_core::clock::Market::India), &nse_holidays(&app)),
                Err(_) => Table::empty(),
            };
            return scan::run(&table, &req).map_err(|e| e.to_string());
        }
    }
    scan::run(&markets(&app).table(&app, &key), &req).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_fields(app: AppHandle, key: String) -> Vec<FieldInfo> {
    catalog_for(&key, &markets(&app).table(&app, &key))
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_values(app: AppHandle, key: String, field: String) -> Result<Vec<String>, String> {
    fields::text_values(&markets(&app).table(&app, &key), &field).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_status(app: AppHandle, key: String) -> PluginMarketStatus {
    if key == crate::hub_screener::MARKET_KEY {
        return hub_status();
    }
    status_of(&markets(&app), &key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentrader_core::screener::scan::ScanRequest;

    fn answer() -> Answer {
        serde_json::from_value(json!({
            "market": "IN", "currency": "INR", "updated": 1763027999000.0, "fields": ["SMA50"],
            "rows": [
                {"ticker": "NSE:RELIANCE", "name": "Reliance", "exchange": "NSE", "type": "stock", "time": 1763027999000.0, "live": true,
                 "price": 1500.0, "change": 15.0, "changePercent": 1.01, "open": 1490.0, "high": 1510.0, "low": 1480.0, "volume": 1000000.0,
                 "prevClose": 1485.0, "values": {"SMA50": 1450.5, "shares": 1000.0}},
                {"ticker": "BSE:RELIANCE", "name": "Reliance", "exchange": "BSE", "type": "secondary", "time": 0, "live": false,
                 "price": 0, "change": 0, "changePercent": 0, "open": 0, "high": 0, "low": 0, "volume": 0, "values": {}}
            ]
        }))
        .unwrap()
    }

    fn scan(t: &Table, req: serde_json::Value) -> ScanResult {
        let req: ScanRequest = serde_json::from_value(req).unwrap();
        scan::run(t, &req).unwrap()
    }

    /// REQ-SCREEN-MKT-002: the plugin's values are read as sent; the primary listing filter keeps one row.
    #[test]
    fn a_plugin_answer_scans_like_the_market() {
        let t = table_of(1, &answer(), NaiveDate::from_ymd_opt(2025, 11, 13).unwrap());
        let r = scan(&t, json!({"columns": ["name", "close", "SMA50", "market_cap_basic", "exchange", "currency"],
            "filter": [{"left": "type", "operation": "in_range", "right": ["stock"]}], "range": [0, 50]}));
        assert_eq!(r.total_count, 1);
        let d = serde_json::to_value(&r.rows[0]).unwrap();
        assert_eq!(d["d"], json!(["NSE:RELIANCE", 1500.0, 1450.5, 1_500_000.0, "NSE", "INR"]), "{d}");
    }

    /// REQ-SCREEN-MKT-002.A2: a field the plugin does not give is unavailable and matches nothing.
    #[test]
    fn a_field_not_given_is_unavailable() {
        let t = table_of(1, &answer(), NaiveDate::from_ymd_opt(2025, 11, 13).unwrap());
        let cat = catalog_of(&t);
        let avail = |id: &str| cat.iter().find(|f| f.id == id).map(|f| f.available);
        assert_eq!((avail("SMA50"), avail("SMA200"), avail("market_cap_basic"), avail("close")), (Some(true), Some(false), Some(true), Some(true)));
        let r = scan(&t, json!({"columns": ["name"], "filter": [{"left": "SMA200", "operation": "greater", "right": 0}], "range": [0, 50]}));
        assert_eq!(r.total_count, 0);
    }

    /// Rows with the given Trend (`blbr.signed`, none for "—"), as a plugin sends them.
    fn trends(signed: &[Option<f64>]) -> Table {
        let rows: Vec<serde_json::Value> = signed
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let values = s.map_or(json!({}), |s| json!({"blbr.signed": s, "blbr.count": s.abs()}));
                json!({"ticker": format!("NSE:S{i}"), "name": format!("S{i}"), "exchange": "NSE", "type": "stock", "time": 1.0, "live": true,
                       "price": 10.0, "change": 0, "changePercent": 0, "open": 10.0, "high": 10.0, "low": 10.0, "volume": 1.0, "values": values})
            })
            .collect();
        let a: Answer = serde_json::from_value(json!({"currency": "INR", "updated": 1.0, "rows": rows})).unwrap();
        table_of(1, &a, NaiveDate::from_ymd_opt(2026, 5, 14).unwrap())
    }

    fn signed_of(r: &ScanResult) -> Vec<Option<f64>> {
        r.rows.iter().map(|x| serde_json::to_value(x).unwrap()["d"][0].as_f64()).collect()
    }

    /// REQ-BLBR-005.A1/A3: "BL > 5" (signed ≥ 1 and count > 5) and "BR < 3" (signed ≤ -1 and count < 3); "—" matches neither.
    #[test]
    fn trend_filters_match_by_series_and_count() {
        let t = trends(&[Some(6.0), Some(5.0), Some(-6.0), Some(-1.0), Some(-2.0), Some(-3.0), None]);
        let bl = scan(&t, json!({"columns": ["blbr.signed"], "filter": [{"left": "blbr.signed", "operation": "egreater", "right": 1}, {"left": "blbr.count", "operation": "greater", "right": 5}], "range": [0, 50]}));
        assert_eq!(signed_of(&bl), [Some(6.0)]);
        let br = scan(&t, json!({"columns": ["blbr.signed"], "filter": [{"left": "blbr.signed", "operation": "eless", "right": -1}, {"left": "blbr.count", "operation": "less", "right": 3}], "range": [0, 50],
            "sort": {"sortBy": "blbr.signed", "sortOrder": "desc"}}));
        assert_eq!(signed_of(&br), [Some(-1.0), Some(-2.0)]);
        let any = scan(&t, json!({"columns": ["blbr.signed"], "filter": [{"left": "blbr.count", "operation": "egreater", "right": 0}], "range": [0, 50]}));
        assert_eq!(any.total_count, 6, "a row without a Trend matches no Trend filter");
        assert_eq!(catalog_of(&t).iter().find(|f| f.id == "blbr.bull").map(|f| f.available), Some(false), "a field no row gives is not available");
    }

    /// REQ-BLBR-006.A1/A2: sorted by the signed count, rows without a Trend last both ways.
    #[test]
    fn trend_sorts_by_the_signed_count() {
        let t = trends(&[Some(12.0), Some(-8.0), None, Some(1.0), Some(-1.0)]);
        let sorted = |order: &str| signed_of(&scan(&t, json!({"columns": ["blbr.signed"], "filter": [], "range": [0, 50], "sort": {"sortBy": "blbr.signed", "sortOrder": order}})));
        assert_eq!(sorted("desc"), [Some(12.0), Some(1.0), Some(-1.0), Some(-8.0), None]);
        assert_eq!(sorted("asc"), [Some(-8.0), Some(-1.0), Some(1.0), Some(12.0), None]);
    }

    fn hub_state(owner: bool) -> Arc<StateFile> {
        let mut num = serde_json::json!({"close": [1550.2], "bar.time": [1766514600000.0], "RSI": [55.1], "AvgValue.Traded_30d": [1.5e10]});
        if owner {
            num["f.revenue_ttm"] = json!([9.6e12]);
            num["shares"] = json!([1.35e10]);
        }
        Arc::new(serde_json::from_value(json!({"version": 1, "asof": "2026-12-24", "tickers": ["NSE:RELIANCE"], "num": num,
            "text": {"name": ["RELIANCE INDUSTRIES LTD"], "listing": ["primary"], "type": ["stock"]}})).unwrap())
    }

    /// specs/india-hub-market.md REQ-INHUB-012.A3: a non-owner token's state has no Revenue to offer; the owner's has.
    #[test]
    fn hub_fields_follow_the_state_held() {
        let avail = |owner: bool, id: &str| {
            let t = opentrader_core::screener::india::build(1, hub_state(owner), &HashMap::new(), chrono::Utc::now());
            catalog_for(crate::hub_screener::MARKET_KEY, &t).into_iter().find(|f| f.id == id).map(|f| f.available)
        };
        assert_eq!(avail(false, "f.revenue_ttm"), None, "not offered");
        assert_eq!(avail(true, "f.revenue_ttm"), Some(true));
        assert_eq!((avail(false, "RSI"), avail(false, "AvgValue.Traded_30d"), avail(false, "SMA200")), (Some(true), Some(true), Some(false)));
        assert_eq!((avail(false, "market_cap_basic"), avail(true, "market_cap_basic")), (Some(false), Some(true)));
    }

    fn live_row(ticker: &str, last: f64, prev: f64) -> MarketRow {
        MarketRow { ticker: ticker.into(), last, change: last - prev, change_percent: (last - prev) / prev * 100.0, open: prev, high: last, low: prev,
            volume: 1e5, prev_close: Some(prev), live: true, updated_ms: 1_766_985_300_000.0, ext: Default::default() }
    }

    /// REQ-INHUB-012.A6: only the shown rows are asked and kept, each once, at most two bulk requests' worth; a
    /// streamed trade moves a shown row and nothing else.
    #[test]
    fn hub_live_rows_are_the_shown_rows() {
        let mut h = HubLiveRows::default();
        h.visible.insert("main:screener".into(), vec!["NSE:RELIANCE".into(), "NSE:INFY".into()]);
        h.visible.insert("w2:screener".into(), (0..300).map(|i| format!("NSE:S{i}")).chain(["NSE:INFY".to_string()]).collect());
        let shown = h.shown();
        assert_eq!(shown.len(), HUB_VISIBLE_MAX);
        assert_eq!(shown.iter().filter(|t| *t == "NSE:INFY").count(), 1);
        h.polled(vec![live_row("NSE:RELIANCE", 1560.0, 1550.0), live_row("NSE:NOTSHOWN", 10.0, 9.0)]);
        assert!(h.live.contains_key("NSE:RELIANCE") && !h.live.contains_key("NSE:NOTSHOWN"));
        assert!(std::mem::take(&mut h.dirty));
        assert!(h.trade("nse:reliance", 1565.5, 1_766_985_400_000.0));
        let r = &h.live["NSE:RELIANCE"];
        assert_eq!((r.last, r.high, r.change, r.updated_ms), (1565.5, 1565.5, 15.5, 1_766_985_400_000.0));
        assert!(!h.trade("NSE:TCS", 4000.0, 1.0), "a row not shown");
        // a row no longer shown is dropped at the next poll
        h.visible.clear();
        h.polled(Vec::new());
        assert!(h.live.is_empty());
    }

    /// REQ-INHUB-012.A6: the hub's India market shows a shown row's live price over the state's last close.
    #[test]
    fn the_hub_market_shows_the_live_price() {
        let live: HashMap<String, MarketRow> = [("NSE:RELIANCE".to_string(), live_row("NSE:RELIANCE", 1560.0, 1550.2))].into_iter().collect();
        let now = chrono::DateTime::from_timestamp_millis(1_766_985_400_000).unwrap();
        let t = opentrader_core::screener::india::build_with(1, hub_state(false), &live, now, &Holidays::new());
        let r = scan::run(&t, &serde_json::from_value(json!({"columns": ["close"], "filter": [], "range": [0, 10]})).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&r.rows[0]).unwrap()["d"][0], json!(1560.0));
        let still = opentrader_core::screener::india::build_with(1, hub_state(false), &HashMap::new(), now, &Holidays::new());
        let r = scan::run(&still, &serde_json::from_value(json!({"columns": ["close"], "filter": [], "range": [0, 10]})).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&r.rows[0]).unwrap()["d"][0], json!(1550.2), "no live row: the state's last close");
    }

    /// REQ-INHUB-012.A6: a panel's shown rows count only for the hub's market and an open panel.
    #[test]
    fn visible_rows_need_an_open_hub_panel() {
        plugin_screener_visible("zerodha:IN".into(), "t1:screener".into(), vec!["NSE:A".into()]);
        plugin_screener_visible(crate::hub_screener::MARKET_KEY.into(), "t1:screener".into(), vec!["NSE:A".into()]);
        assert!(!HUB_LIVE.locked().visible.contains_key("t1:screener"), "not open");
        HUB_LIVE.locked().owners.insert("t2:screener".into());
        plugin_screener_visible(crate::hub_screener::MARKET_KEY.into(), "t2:screener".into(), vec![" nse:a ".into(), "".into()]);
        assert_eq!(HUB_LIVE.locked().visible.get("t2:screener"), Some(&vec!["NSE:A".to_string()]));
        let mut h = HUB_LIVE.locked();
        h.owners.remove("t2:screener");
        h.visible.remove("t2:screener");
    }

    /// REQ-INHUB-012: with the plugin serving India, the hub's state gives the columns and the plugin's row the live bar.
    #[test]
    fn india_joins_the_hub_state_with_the_plugins_live_bar() {
        let a: Answer = serde_json::from_value(json!({"currency": "INR", "rows": [
            {"ticker": "NSE:RELIANCE", "name": "Reliance", "exchange": "NSE", "type": "stock", "time": 1766640600000.0, "live": true,
             "price": 1560.0, "change": 9.8, "changePercent": 0.63, "open": 1552.0, "high": 1561.0, "low": 1550.0, "volume": 2e5, "values": {}}]})).unwrap();
        let t = india_table(1, hub_state(false), &a, &Holidays::new());
        let r = scan::run(&t, &serde_json::from_value(json!({"columns": ["close", "RSI"], "filter": [], "range": [0, 10]})).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&r.rows[0]).unwrap()["d"][0], json!(1560.0), "the live price");
    }

    /// India's hub state (specs/screener-plugin-markets.md REQ-SCREEN-MKT-011): RELIANCE on NSE and BSE, an ETF and an
    /// InvIT only the hub lists.
    fn india_state() -> Arc<StateFile> {
        Arc::new(serde_json::from_value(json!({"version": 1, "asof": "2025-12-24", "tickers": ["NSE:RELIANCE", "BSE:RELIANCE", "NSE:GOLDBEES", "NSE:PGINVIT"],
            "num": {"close": [1550.0, 1549.0, 80.0, 90.0], "bar.prev_close": [1500.0, 1500.0, 79.0, 89.0], "change": [3.333, 3.267, 1.27, 1.12],
                    "change_abs": [50.0, 49.0, 1.0, 1.0], "bar.volume": [9e6, 5e5, 1e6, 1e4],
                    "bar.time": [1766514600000.0, 1766514600000.0, 1766514600000.0, 1766514600000.0],
                    "SMA50": [1400.0, 1401.0, null, null], "RSI": [61.0, 60.0, 55.0, 50.0], "shares": [1.0e10, 1.0e10, null, null]},
            "text": {"name": ["RELIANCE INDUSTRIES", "RELIANCE INDUSTRIES", "NIPPON GOLD BEES", "POWERGRID INVIT"],
                     "exchange": ["NSE", "BSE", "NSE", "NSE"], "listing": ["primary", "secondary", "primary", "primary"],
                     "type": ["stock", "stock", "fund", "fund"], "indexes": ["NIFTY_50,NIFTY_100", "NIFTY_50,NIFTY_100", null, null],
                     "sector": ["Oil Gas & Consumable Fuels", "Oil Gas & Consumable Fuels", null, null],
                     "instrument": ["equity", "equity", "etf", "invit"], "segment": ["NSE", "BSE", "NSE", "NSE"]}})).unwrap())
    }

    /// The plugin's rows with no price (its broker login failed), plus an index the hub does not serve.
    fn unpriced() -> Answer {
        let row = |t: &str, kind: &str| json!({"ticker": t, "name": t, "exchange": &t[..3], "type": kind, "time": 0, "live": false,
            "price": 0, "change": 0, "changePercent": 0, "open": 0, "high": 0, "low": 0, "volume": 0, "values": {}});
        serde_json::from_value(json!({"currency": "INR", "error": "Kite login: no request token",
            "rows": [row("NSE:RELIANCE", "stock"), row("BSE:RELIANCE", "secondary"), row("NSE:NIFTY_50", "index")]})).unwrap()
    }

    fn row_of(r: &ScanResult, ticker: &str) -> serde_json::Value {
        r.rows.iter().map(|x| serde_json::to_value(x).unwrap()).find(|d| d["s"] == json!(ticker) || d["d"][0] == json!(ticker)).unwrap_or_else(|| panic!("no {ticker}"))["d"].clone()
    }

    /// REQ-SCREEN-MKT-011.A1: rows the plugin cannot price read the hub's last bar and columns, and the US filters work
    /// on them.
    #[test]
    fn the_hub_state_fills_rows_the_plugin_cannot_price() {
        let t = india_table(1, india_state(), &unpriced(), &Holidays::new());
        let r = scan(&t, json!({"columns": ["name", "close", "change", "volume", "SMA50", "RSI", "market_cap_basic", "sector", "indexes"],
            "filter": [{"left": "indexes", "operation": "in_range", "right": ["NIFTY_50"]}], "range": [0, 50]}));
        assert_eq!(r.total_count, 2);
        assert_eq!(row_of(&r, "BSE:RELIANCE"), json!(["BSE:RELIANCE", 1549.0, 3.267, 5e5, 1401.0, 60.0, 1549.0e10, "Oil Gas & Consumable Fuels", "NIFTY_50,NIFTY_100"]));
        let cat = catalog_for("zerodha:IN", &t);
        let avail = |id: &str| cat.iter().find(|f| f.id == id).map(|f| f.available);
        assert_eq!((avail("indexes"), avail("sector"), avail("RSI"), avail("market_cap_basic"), avail("instrument")), (Some(true), Some(true), Some(true), Some(true), Some(true)));
    }

    /// REQ-SCREEN-MKT-011.A2: a live quote gives the price; the hub's columns stay the hub's (REQ-INHUB-012).
    #[test]
    fn a_live_quote_wins_over_the_hub() {
        let mut a = unpriced();
        a.rows[0].price = 1560.0;
        a.rows[0].live = true;
        // 11:00 India time on the state's own session (24/12/2025): the state's values are read as they are.
        a.rows[0].time = 1766554200000.0;
        let t = india_table(1, india_state(), &a, &Holidays::new());
        let r = scan(&t, json!({"columns": ["name", "close", "SMA50"], "filter": [], "range": [0, 50]}));
        assert_eq!(row_of(&r, "NSE:RELIANCE"), json!(["NSE:RELIANCE", 1560.0, 1400.0]));
    }

    /// REQ-SCREEN-MKT-011.A3, REQ-SCREEN-MKT-010.A4: a listing only the hub serves is a row; an index the hub does not
    /// serve keeps the plugin's row and reads instrument Index; an InvIT reads REIT / InvIT.
    #[test]
    fn no_listing_is_left_out() {
        let t = india_table(1, india_state(), &unpriced(), &Holidays::new());
        let all = scan(&t, json!({"columns": ["name", "instrument", "segment"], "filter": [], "range": [0, 50]}));
        assert_eq!(all.total_count, 5);
        assert_eq!(row_of(&all, "NSE:GOLDBEES"), json!(["NSE:GOLDBEES", "etf", "NSE"]));
        assert_eq!(row_of(&all, "NSE:NIFTY_50"), json!(["NSE:NIFTY_50", "index", "NSE"]));
        assert_eq!(row_of(&all, "NSE:PGINVIT"), json!(["NSE:PGINVIT", "reit", "NSE"]));
        let idx = scan(&t, json!({"columns": ["name"], "filter": [{"left": "instrument", "operation": "in_range", "right": ["index"]}], "range": [0, 50]}));
        assert_eq!(idx.total_count, 1);
        // Without the hub, the plugin's rows alone, as before.
        assert_eq!(table_of(1, &unpriced(), NaiveDate::from_ymd_opt(2026, 12, 26).unwrap()).rows.len(), 3);
    }
}
