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
 * India also reads the market data hub's India state when the hub is set (REQ-SCREEN-MKT-011): the last daily bar and
 * the US screener's columns per listing, joined to the plugin's rows by ticker, the plugin's live quote on top.
 */
use super::Plugins;
use chrono::NaiveDate;
use opentrader_core::data::market_rest::{MarketRow, RefTicker};
use opentrader_core::screener::fields::{self, FieldInfo};
use opentrader_core::screener::scan::{self, ScanRequest, ScanResult};
use opentrader_core::screener::state::{StateFile, STATE_VERSION};
use opentrader_core::screener::table::{Join, Row, Table};
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How often a shown market's rows are asked for (the plugin refreshes them on its own pace).
const POLL: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(30);
/// How often India's hub state is asked again (it changes once a day; a 304 costs nothing).
const HUB_EVERY: Duration = Duration::from_secs(15 * 60);
/// Text columns of the hub's state the rows' own reference already gives.
const HUB_TEXT_SKIPPED: [&str; 2] = ["name", "exchange"];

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
    /// The plugin's last answer, kept to join a newer hub state to it.
    answer: Option<Arc<Answer>>,
    hub: HubHeld,
}

/// India's hub state as last read (REQ-SCREEN-MKT-011).
#[derive(Default)]
struct HubHeld {
    state: Option<Arc<StateFile>>,
    etag: Option<String>,
    asked: Option<Instant>,
    error: Option<String>,
}

#[derive(Default)]
pub struct PluginMarkets {
    markets: Mutex<Vec<PluginMarket>>,
    shown: Mutex<HashMap<String, Shown>>,
}

/// One row of a market's table: the plugin's, the hub's, or both joined by ticker.
struct Line<'a> {
    m: MarketRow,
    name: String,
    exchange: String,
    kind: String,
    /// The plugin's values, when the plugin lists the row.
    values: Option<&'a BTreeMap<String, Option<f64>>>,
    /// The row's index in the hub's state.
    hub: Option<usize>,
    /// The plugin gave the row a price: its own values win over the hub's.
    priced: bool,
}

/// The last daily bar of the hub's listing `j`, as a quote at the close.
fn hub_quote(h: &StateFile, j: usize, ticker: &str) -> MarketRow {
    let n = |k: &str| h.num(k, j);
    let last = n("close").unwrap_or(0.0);
    let prev = n("bar.prev_close");
    let change = n("change_abs").or_else(|| prev.map(|p| last - p)).unwrap_or(0.0);
    MarketRow {
        ticker: ticker.to_string(),
        last,
        change,
        change_percent: n("change").unwrap_or(0.0),
        open: n("bar.open").unwrap_or(0.0),
        high: n("bar.high").unwrap_or(0.0),
        low: n("bar.low").unwrap_or(0.0),
        volume: n("bar.volume").unwrap_or(0.0),
        prev_close: prev,
        live: false,
        updated_ms: n("bar.time").unwrap_or(0.0),
        ext: Default::default(),
    }
}

/// The screener table of an answer: every row joined at the close, its values the state's. With India's hub state
/// (REQ-SCREEN-MKT-011), a row the plugin cannot price takes the hub's last bar, the hub's columns fill the values the
/// plugin does not give, and a listing only the hub serves is a row too: no listing is left out.
pub fn table_of(version: u32, a: &Answer, today: NaiveDate, hub: Option<&StateFile>) -> Table {
    let hub_ix: HashMap<&str, usize> = hub.map(|h| h.index()).unwrap_or_default();
    let mut lines: Vec<Line> = Vec::with_capacity(a.rows.len().max(hub.map_or(0, |h| h.tickers.len())));
    let mut listed: HashSet<&str> = HashSet::new();
    for r in &a.rows {
        listed.insert(r.ticker.as_str());
        let j = hub_ix.get(r.ticker.as_str()).copied();
        let priced = r.price > 0.0;
        let mut m = MarketRow {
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
        };
        if let (Some(h), Some(j)) = (hub, j) {
            if m.last <= 0.0 && h.num("close", j).is_some() {
                m = hub_quote(h, j, &r.ticker);
            }
        }
        lines.push(Line { m, name: r.name.clone(), exchange: r.exchange.clone(), kind: r.kind.clone(), values: Some(&r.values), hub: j, priced });
    }
    if let Some(h) = hub {
        // A company's NSE listing, by ISIN: its BSE row is the second listing (Primary listing).
        let nse: HashSet<&str> = (0..h.tickers.len()).filter(|&j| h.tickers[j].starts_with("NSE:")).filter_map(|j| h.text("isin", j)).collect();
        for (j, t) in h.tickers.iter().enumerate() {
            if listed.contains(t.as_str()) {
                continue;
            }
            let exchange = h.text("exchange", j).map(str::to_owned).unwrap_or_else(|| t.split_once(':').map_or("", |(e, _)| e).to_string());
            let second = exchange == "BSE" && h.text("isin", j).is_some_and(|i| nse.contains(i));
            lines.push(Line {
                m: hub_quote(h, j, t),
                name: h.text("name", j).unwrap_or(t).to_string(),
                exchange,
                kind: if second { "secondary" } else { "stock" }.to_string(),
                values: None,
                hub: Some(j),
                priced: false,
            });
        }
    }

    let refs: Vec<RefTicker> = lines
        .iter()
        .map(|l| RefTicker { ticker: l.m.ticker.clone(), name: l.name.clone(), kind: l.kind.clone(), exchange: l.exchange.clone(), currency: a.currency.clone() })
        .collect();
    let n = lines.len();
    let mut num: HashMap<String, Vec<Option<f64>>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        for (k, v) in l.values.into_iter().flatten() {
            num.entry(k.clone()).or_insert_with(|| vec![None; n])[i] = v.filter(|v| v.is_finite());
        }
    }
    let mut text: HashMap<String, Vec<Option<String>>> = HashMap::new();
    if let Some(h) = hub {
        for (k, col) in &h.num {
            let out = num.entry(k.clone()).or_insert_with(|| vec![None; n]);
            for (i, l) in lines.iter().enumerate() {
                let Some(v) = l.hub.and_then(|j| col.get(j).copied().flatten()).filter(|v| v.is_finite()) else { continue };
                // A row the plugin prices keeps its own values; one it cannot price reads the hub's.
                if out[i].is_none() || !l.priced {
                    out[i] = Some(v);
                }
            }
        }
        for (k, col) in &h.text {
            if HUB_TEXT_SKIPPED.contains(&k.as_str()) {
                continue;
            }
            let out = text.entry(k.clone()).or_insert_with(|| vec![None; n]);
            for (i, l) in lines.iter().enumerate() {
                out[i] = l.hub.and_then(|j| col.get(j).cloned().flatten());
            }
            // REITs and InvITs are one Instrument choice (REQ-SCREEN-MKT-010).
            if k == "instrument" {
                out.iter_mut().flatten().filter(|v| v.as_str() == "invit").for_each(|v| *v = "reit".into());
            }
        }
    }
    // An index the hub does not serve still reads its kind and its exchange (REQ-SCREEN-MKT-010.A4).
    for (i, l) in lines.iter().enumerate() {
        if l.kind == "index" {
            text.entry("instrument".into()).or_insert_with(|| vec![None; n])[i].get_or_insert_with(|| "index".into());
            text.entry("segment".into()).or_insert_with(|| vec![None; n])[i].get_or_insert_with(|| l.exchange.clone());
        }
    }
    let state = StateFile {
        version: STATE_VERSION,
        asof: hub.map_or(today, |h| h.asof.max(today)),
        tickers: lines.iter().map(|l| l.m.ticker.clone()).collect(),
        num,
        text,
    };
    let rows = lines.into_iter().enumerate().map(|(i, l)| Row { m: l.m, r: Some(i), st: Some(i), join: Join::AtClose, day: None }).collect();
    let updated = a.updated.or_else(|| hub.map(|_| chrono::Utc::now().timestamp_millis() as f64));
    Table { version, updated_ms: updated, rows, refs: Arc::new(refs), state: Some(Arc::new(state)), blbr: None, complete: true }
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

impl PluginMarkets {
    fn table(&self, key: &str) -> Arc<Table> {
        self.shown.locked().get(key).map(|s| s.table.clone()).unwrap_or_else(|| Arc::new(Table::empty()))
    }

    fn served(&self, key: &str) -> Option<PluginMarket> {
        self.markets.locked().iter().find(|m| m.key == key).cloned()
    }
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

/// Asks the market's plugin for its rows while a panel shows the market; India also reads the hub's state, at most
/// every `HUB_EVERY` (REQ-SCREEN-MKT-011).
async fn poll(app: AppHandle, market: PluginMarket) {
    use crate::hub_market::{self, Fetched};
    let mut version = 0u32;
    let india = market.market == "IN";
    loop {
        let plugins = app.state::<Plugins>().hub.clone();
        let (hub_due, etag) = {
            let pm = markets(&app);
            let shown = pm.shown.locked();
            let Some(s) = shown.get(&market.key) else { return };
            (india && s.hub.asked.is_none_or(|t| t.elapsed() >= HUB_EVERY), s.hub.etag.clone())
        };
        let ask_hub = async {
            if hub_due {
                Some(hub_market::india_state(&app, etag.as_deref()).await)
            } else {
                None
            }
        };
        let (asked, fetched) = tokio::join!(plugins.request(&market.plugin, "data.screen", json!({ "market": market.market }), TIMEOUT), ask_hub);
        let now_ms = chrono::Utc::now().timestamp_millis() as f64;
        version = version.wrapping_add(1);
        {
            let pm = markets(&app);
            let mut shown = pm.shown.locked();
            let Some(s) = shown.get_mut(&market.key) else { return };
            if s.owners.is_empty() {
                s.polling = false;
                return;
            }
            match fetched {
                None => {}
                // The hub is not set: asked again at the next poll, so setting it takes effect at once.
                Some(Ok(None)) => s.hub = HubHeld::default(),
                Some(Ok(Some(Fetched::New(st, tag)))) => {
                    s.hub = HubHeld { state: Some(Arc::new(st.state)), etag: tag, asked: Some(Instant::now()), error: None };
                }
                Some(Ok(Some(Fetched::Same))) => {
                    s.hub.asked = Some(Instant::now());
                    s.hub.error = None;
                }
                // The last state stays (REQ-SCREEN-MKT-011.A4).
                Some(Err(e)) => {
                    s.hub.asked = Some(Instant::now());
                    s.hub.error = Some(e);
                }
            }
            let plugin_error = match asked.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<Answer>(v).map_err(|e| format!("{}: {e}", market.plugin_name))) {
                Ok(a) => {
                    let e = a.error.clone();
                    s.status.status = a.status.clone();
                    s.answer = Some(Arc::new(a));
                    e
                }
                // The last rows stay (REQ-SCREEN-MKT-002.A3).
                Err(e) => Some(e),
            };
            let answer = s.answer.clone().unwrap_or_else(|| Arc::new(Answer { currency: if india { "INR".into() } else { String::new() }, ..Default::default() }));
            let table = table_of(version, &answer, chrono::Utc::now().date_naive(), s.hub.state.as_deref());
            let error = match (plugin_error, s.hub.error.clone()) {
                (Some(p), Some(h)) => Some(format!("{p} · {h}")),
                (p, h) => p.or(h),
            };
            s.status.key = market.key.clone();
            s.status.rows = table.rows.len() as u32;
            s.status.currency = answer.currency.clone();
            s.status.updated_ms = table.updated_ms;
            s.status.error_ms = error.as_ref().map(|_| now_ms);
            s.status.error = error;
            s.table = Arc::new(table);
        }
        let _ = PluginScreenerUpdate { key: market.key.clone(), version }.emit(&app);
        tokio::time::sleep(POLL).await;
    }
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_markets(app: AppHandle) -> Vec<PluginMarket> {
    markets(&app).markets.locked().clone()
}

/// Start showing `key` for `owner` ("<window label>:screener").
#[tauri::command]
#[specta::specta]
pub fn plugin_screener_open(app: AppHandle, key: String, owner: String) -> Result<PluginMarketStatus, String> {
    let pm = markets(&app);
    let market = pm.served(&key).ok_or_else(|| format!("No enabled plugin serves the screener market {key}"))?;
    let start = {
        let mut shown = pm.shown.locked();
        let s = shown.entry(key.clone()).or_insert_with(|| Shown {
            table: Arc::new(Table::empty()),
            status: PluginMarketStatus { key: key.clone(), ..Default::default() },
            owners: HashSet::new(),
            polling: false,
            answer: None,
            hub: HubHeld::default(),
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
    if let Some(s) = markets(&app).shown.locked().get_mut(&key) {
        s.owners.remove(&owner);
    }
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_scan(app: AppHandle, key: String, req: ScanRequest) -> Result<ScanResult, String> {
    scan::run(&markets(&app).table(&key), &req).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_fields(app: AppHandle, key: String) -> Vec<FieldInfo> {
    catalog_of(&markets(&app).table(&key))
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_values(app: AppHandle, key: String, field: String) -> Result<Vec<String>, String> {
    fields::text_values(&markets(&app).table(&key), &field).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn plugin_screener_status(app: AppHandle, key: String) -> PluginMarketStatus {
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
        let t = table_of(1, &answer(), NaiveDate::from_ymd_opt(2025, 11, 13).unwrap(), None);
        let r = scan(&t, json!({"columns": ["name", "close", "SMA50", "market_cap_basic", "exchange", "currency"],
            "filter": [{"left": "type", "operation": "in_range", "right": ["stock"]}], "range": [0, 50]}));
        assert_eq!(r.total_count, 1);
        let d = serde_json::to_value(&r.rows[0]).unwrap();
        assert_eq!(d["d"], json!(["NSE:RELIANCE", 1500.0, 1450.5, 1_500_000.0, "NSE", "INR"]), "{d}");
    }

    /// REQ-SCREEN-MKT-002.A2: a field the plugin does not give is unavailable and matches nothing.
    #[test]
    fn a_field_not_given_is_unavailable() {
        let t = table_of(1, &answer(), NaiveDate::from_ymd_opt(2025, 11, 13).unwrap(), None);
        let cat = catalog_of(&t);
        let avail = |id: &str| cat.iter().find(|f| f.id == id).map(|f| f.available);
        assert_eq!((avail("SMA50"), avail("SMA200"), avail("market_cap_basic"), avail("close")), (Some(true), Some(false), Some(true), Some(true)));
        let r = scan(&t, json!({"columns": ["name"], "filter": [{"left": "SMA200", "operation": "greater", "right": 0}], "range": [0, 50]}));
        assert_eq!(r.total_count, 0);
    }

    /// India's hub state: RELIANCE on NSE and BSE, an ETF only the hub lists.
    fn hub_state() -> StateFile {
        let tickers = vec!["NSE:RELIANCE".to_string(), "BSE:RELIANCE".to_string(), "NSE:GOLDBEES".to_string()];
        let col = |v: [Option<f64>; 3]| v.to_vec();
        let txt = |v: [Option<&str>; 3]| v.iter().map(|x| x.map(str::to_owned)).collect::<Vec<_>>();
        let num = HashMap::from([
            ("close".to_string(), col([Some(1550.0), Some(1549.0), Some(80.0)])),
            ("bar.prev_close".to_string(), col([Some(1500.0), Some(1500.0), Some(79.0)])),
            ("change".to_string(), col([Some(3.333), Some(3.267), Some(1.27)])),
            ("change_abs".to_string(), col([Some(50.0), Some(49.0), Some(1.0)])),
            ("bar.volume".to_string(), col([Some(9e6), Some(5e5), Some(1e6)])),
            ("bar.time".to_string(), col([Some(1766514600000.0), Some(1766514600000.0), Some(1766514600000.0)])),
            ("SMA50".to_string(), col([Some(1400.0), Some(1401.0), None])),
            ("RSI".to_string(), col([Some(61.0), Some(60.0), Some(55.0)])),
            ("shares".to_string(), col([Some(1.0e10), Some(1.0e10), None])),
        ]);
        let text = HashMap::from([
            ("name".to_string(), txt([Some("RELIANCE INDUSTRIES"), Some("RELIANCE INDUSTRIES"), Some("NIPPON GOLD BEES")])),
            ("exchange".to_string(), txt([Some("NSE"), Some("BSE"), Some("NSE")])),
            ("isin".to_string(), txt([Some("INE002A01018"), Some("INE002A01018"), Some("INF204KB17I5")])),
            ("indexes".to_string(), txt([Some("NIFTY_50,NIFTY_100"), Some("NIFTY_50,NIFTY_100"), None])),
            ("sector".to_string(), txt([Some("Oil Gas & Consumable Fuels"), Some("Oil Gas & Consumable Fuels"), None])),
            ("instrument".to_string(), txt([Some("equity"), Some("equity"), Some("etf")])),
            ("segment".to_string(), txt([Some("NSE"), Some("BSE"), Some("NSE")])),
        ]);
        StateFile { version: STATE_VERSION, asof: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(), tickers, num, text }
    }

    /// The plugin's rows with no price (its broker login failed), plus an index the hub does not serve.
    fn unpriced() -> Answer {
        let row = |t: &str, kind: &str| json!({"ticker": t, "name": t, "exchange": &t[..3], "type": kind, "time": 0, "live": false,
            "price": 0, "change": 0, "changePercent": 0, "open": 0, "high": 0, "low": 0, "volume": 0, "values": {}});
        serde_json::from_value(json!({"currency": "INR", "error": "Kite login: no request token",
            "rows": [row("NSE:RELIANCE", "stock"), row("BSE:RELIANCE", "secondary"), row("NSE:NIFTY_50", "index")]})).unwrap()
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 26).unwrap()
    }

    /// specs/screener-plugin-markets.md REQ-SCREEN-MKT-011.A1: rows the plugin cannot price read the hub's last bar
    /// and columns, and the US filters work on them.
    #[test]
    fn the_hub_state_fills_rows_the_plugin_cannot_price() {
        let h = hub_state();
        let t = table_of(1, &unpriced(), day(), Some(&h));
        let r = scan(&t, json!({"columns": ["name", "close", "change", "volume", "SMA50", "RSI", "market_cap_basic", "sector", "indexes"],
            "filter": [{"left": "indexes", "operation": "in_range", "right": ["NIFTY_50"]}], "range": [0, 50]}));
        assert_eq!(r.total_count, 2);
        let d = serde_json::to_value(&r.rows[0]).unwrap();
        assert_eq!(d["d"], json!(["BSE:RELIANCE", 1549.0, 3.267, 5e5, 1401.0, 60.0, 1549.0e10, "Oil Gas & Consumable Fuels", "NIFTY_50,NIFTY_100"]), "{d}");
        let cat = catalog_of(&t);
        let avail = |id: &str| cat.iter().find(|f| f.id == id).map(|f| f.available);
        assert_eq!((avail("indexes"), avail("sector"), avail("RSI"), avail("market_cap_basic"), avail("instrument")), (Some(true), Some(true), Some(true), Some(true), Some(true)));
    }

    /// REQ-SCREEN-MKT-011.A2: a live quote keeps the plugin's price; the hub fills what the plugin does not give.
    #[test]
    fn a_live_quote_wins_over_the_hub() {
        let h = hub_state();
        let mut a = answer();
        a.rows[0].price = 1560.0;
        a.rows[0].values.insert("RSI".into(), Some(70.0));
        let t = table_of(1, &a, day(), Some(&h));
        let r = scan(&t, json!({"columns": ["name", "close", "SMA50", "RSI"], "filter": [{"left": "name", "operation": "in_range", "right": ["NSE:RELIANCE"]}], "range": [0, 50]}));
        // SMA50 is the plugin's own (1450.5), RSI the plugin's 70; the price is the live 1,560.
        assert_eq!(serde_json::to_value(&r.rows[0]).unwrap()["d"], json!(["NSE:RELIANCE", 1560.0, 1450.5, 70.0]));
    }

    /// REQ-SCREEN-MKT-011.A3, REQ-SCREEN-MKT-003.A1: a listing only the hub serves is a row; an index the hub does not
    /// serve keeps the plugin's row and reads instrument Index.
    #[test]
    fn no_listing_is_left_out() {
        let h = hub_state();
        let t = table_of(1, &unpriced(), day(), Some(&h));
        let all = scan(&t, json!({"columns": ["name", "instrument", "segment"], "filter": [], "range": [0, 50]}));
        let rows: Vec<serde_json::Value> = all.rows.iter().map(|r| serde_json::to_value(r).unwrap()["d"].clone()).collect();
        assert_eq!(rows, vec![
            json!(["NSE:GOLDBEES", "etf", "NSE"]),
            json!(["NSE:NIFTY_50", "index", "NSE"]),
            json!(["BSE:RELIANCE", "equity", "BSE"]),
            json!(["NSE:RELIANCE", "equity", "NSE"]),
        ]);
        let idx = scan(&t, json!({"columns": ["name"], "filter": [{"left": "instrument", "operation": "in_range", "right": ["index"]}], "range": [0, 50]}));
        assert_eq!(idx.total_count, 1);
        // Without the hub, the plugin's rows alone, as before.
        assert_eq!(table_of(1, &unpriced(), day(), None).rows.len(), 3);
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
        table_of(1, &a, NaiveDate::from_ymd_opt(2026, 5, 14).unwrap(), None)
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
}
