/*
 * The Stock panel's plugin data (specs/stock-panel.md REQ-STOCK-009, plugins/PROTOCOL.md "Stock panel"): a symbol's
 * quote detail, trades, money flow and sector, asked of the data plugin that serves it. A plugin that doesn't know one
 * of these requests is not asked it again until it connects again; the panel then says the plugin doesn't give it.
 * Live trades follow the panels that show them (`data.watchTrades` → `data.trade`).
 */
use super::data::{self, Route};
use super::Plugins;
use opentrader_core::plugins::hub::PluginError;
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

const TIMEOUT: Duration = Duration::from_secs(30);
/// A sector reads up to 400 snapshots, paced: longer.
const SECTOR_TIMEOUT: Duration = Duration::from_secs(90);
const UNKNOWN_METHOD: i64 = -32601;
/// The answer of a request the plugin doesn't give: the panel shows it in place of the part.
pub const UNSUPPORTED: &str = "UNSUPPORTED";
const MAX_TRADES: usize = 1000;
const MAX_FLOW: usize = 2000;
const MAX_MEMBERS: usize = 1000;

#[derive(Default)]
pub struct PluginDetail {
    /// (plugin, method) pairs answered "unknown method", until the plugin connects again.
    unsupported: Mutex<HashSet<(String, String)>>,
    /// Window label → the symbol its Stock panel shows trades of.
    watchers: Mutex<HashMap<String, String>>,
    /// The tickers last sent in each plugin's `data.watchTrades`.
    streaming: Mutex<HashMap<String, BTreeSet<String>>>,
}

fn state(app: &AppHandle) -> &PluginDetail {
    &app.state::<Plugins>().inner().detail
}

fn number(v: Option<&Value>) -> Option<f64> {
    v?.as_f64().filter(|n| n.is_finite())
}

fn text(v: Option<&Value>, max: usize) -> Option<String> {
    let s = v?.as_str()?.trim();
    (!s.is_empty()).then(|| s.chars().take(max).collect())
}

/// The extended-hours line: "pre", "post" or "overnight".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtendedQuote {
    pub session: String,
    pub price: f64,
    pub change: Option<f64>,
    pub change_percent: Option<f64>,
    pub time: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FuturesQuote {
    pub price: f64,
    pub change: Option<f64>,
    pub change_percent: Option<f64>,
    pub premium: Option<f64>,
}

/// `data.quoteDetail`: what the plugin gives of a stock; a value it doesn't give is null. Percentages as plugins send
/// them (20 is 20%); `time` UNIX seconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteDetail {
    pub price: Option<f64>,
    pub time: Option<f64>,
    pub prev_close: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub volume: Option<f64>,
    pub turnover: Option<f64>,
    pub high52w: Option<f64>,
    pub low52w: Option<f64>,
    pub highest: Option<f64>,
    pub lowest: Option<f64>,
    pub bid_ask_ratio: Option<f64>,
    pub lot_size: Option<f64>,
    pub volume_ratio: Option<f64>,
    pub turnover_rate: Option<f64>,
    pub range_percent: Option<f64>,
    pub avg_price: Option<f64>,
    pub pe_ttm: Option<f64>,
    pub pe_lfy: Option<f64>,
    pub pe_forward: Option<f64>,
    pub pb: Option<f64>,
    pub dividend_ttm: Option<f64>,
    pub dividend_yield_ttm: Option<f64>,
    pub market_cap: Option<f64>,
    pub float_market_cap: Option<f64>,
    pub shares: Option<f64>,
    pub float_shares: Option<f64>,
    pub iv: Option<f64>,
    pub iv_rank: Option<f64>,
    pub beta: Option<f64>,
    pub extended: Option<ExtendedQuote>,
    pub futures: Option<FuturesQuote>,
}

pub fn parse_quote_detail(v: &Value) -> QuoteDetail {
    let n = |k: &str| number(v.get(k));
    let extended = v.get("extended").and_then(|e| {
        let session = text(e.get("session"), 16).filter(|s| matches!(s.as_str(), "pre" | "post" | "overnight"))?;
        Some(ExtendedQuote {
            session,
            price: number(e.get("price")).filter(|p| *p > 0.0)?,
            change: number(e.get("change")),
            change_percent: number(e.get("changePercent")),
            time: number(e.get("time")),
        })
    });
    let futures = v.get("futures").and_then(|f| {
        Some(FuturesQuote {
            price: number(f.get("price")).filter(|p| *p > 0.0)?,
            change: number(f.get("change")),
            change_percent: number(f.get("changePercent")),
            premium: number(f.get("premium")),
        })
    });
    QuoteDetail {
        price: n("price"),
        time: n("time"),
        prev_close: n("prevClose"),
        open: n("open"),
        high: n("high"),
        low: n("low"),
        volume: n("volume"),
        turnover: n("turnover"),
        high52w: n("high52w"),
        low52w: n("low52w"),
        highest: n("highest"),
        lowest: n("lowest"),
        bid_ask_ratio: n("bidAskRatio"),
        lot_size: n("lotSize"),
        volume_ratio: n("volumeRatio"),
        turnover_rate: n("turnoverRate"),
        range_percent: n("rangePercent"),
        avg_price: n("avgPrice"),
        pe_ttm: n("peTtm"),
        pe_lfy: n("peLfy"),
        pe_forward: n("peForward"),
        pb: n("pb"),
        dividend_ttm: n("dividendTtm"),
        dividend_yield_ttm: n("dividendYieldTtm"),
        market_cap: n("marketCap"),
        float_market_cap: n("floatMarketCap"),
        shares: n("shares"),
        float_shares: n("floatShares"),
        iv: n("iv"),
        iv_rank: n("ivRank"),
        beta: n("beta"),
        extended,
        futures,
    }
}

/// A trade: `direction` 1 a buyer's, -1 a seller's, 0 neither; `special` outside the regular matching.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    pub time_ms: f64,
    pub price: f64,
    pub volume: f64,
    pub direction: i8,
    pub special: bool,
}

/// `[[timeMs, price, volume, direction, special], …]`: valid rows, oldest first.
pub fn parse_trades(v: &Value) -> Vec<Trade> {
    let mut out: Vec<Trade> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let r = r.as_array()?;
            let time_ms = number(r.first())?;
            let price = number(r.get(1)).filter(|p| *p > 0.0)?;
            let volume = number(r.get(2)).unwrap_or(0.0).max(0.0);
            let direction = number(r.get(3)).map_or(0, |d| d.signum() as i8);
            let special = number(r.get(4)).is_some_and(|s| s != 0.0) || r.get(4).and_then(Value::as_bool).unwrap_or(false);
            Some(Trade { time_ms, price, volume, direction, special })
        })
        .take(MAX_TRADES * 10)
        .collect();
    out.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    out
}

/// Money by order size: extra large, large, medium, small.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SizeMoney {
    pub xl: f64,
    pub l: f64,
    pub m: f64,
    pub s: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct FlowPoint {
    pub time: f64,
    pub net: Option<f64>,
    pub xl: Option<f64>,
    pub l: Option<f64>,
    pub m: Option<f64>,
    pub s: Option<f64>,
}

/// `data.moneyFlow`: the day's in- and outflow by order size, and the net flow over the period asked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct MoneyFlow {
    pub inflow: SizeMoney,
    pub outflow: SizeMoney,
    pub time: Option<f64>,
    pub flow: Vec<FlowPoint>,
}

fn size_money(v: Option<&Value>) -> SizeMoney {
    let n = |k: &str| v.and_then(|v| number(v.get(k))).unwrap_or(0.0);
    SizeMoney { xl: n("xl"), l: n("l"), m: n("m"), s: n("s") }
}

pub fn parse_money_flow(v: &Value) -> MoneyFlow {
    let mut flow: Vec<FlowPoint> = v
        .get("flow")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let r = r.as_array()?;
            Some(FlowPoint { time: number(r.first())?, net: number(r.get(1)), xl: number(r.get(2)), l: number(r.get(3)), m: number(r.get(4)), s: number(r.get(5)) })
        })
        .take(MAX_FLOW)
        .collect();
    flow.sort_by(|a, b| a.time.total_cmp(&b.time));
    MoneyFlow { inflow: size_money(v.get("inflow")), outflow: size_money(v.get("outflow")), time: number(v.get("time")), flow }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Plate {
    pub id: String,
    pub name: String,
    /// "industry", "region", "concept" or "other".
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SectorMember {
    /// The app's symbol (`US:LAES`).
    pub symbol: String,
    pub name: String,
    pub price: f64,
    pub change_percent: Option<f64>,
    pub volume: Option<f64>,
    pub turnover: Option<f64>,
}

/// `data.sector`: the stock's plates, the one shown and its members (`total` of them in the plate).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Sector {
    pub plates: Vec<Plate>,
    pub plate: String,
    pub members: Vec<SectorMember>,
    pub total: u32,
}

/// `symbol_of` maps a plugin's ticker to the app's symbol.
pub fn parse_sector(v: &Value, symbol_of: impl Fn(&str) -> Option<String>) -> Sector {
    let plates = v
        .get("plates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some(Plate { id: text(p.get("id"), 64)?, name: text(p.get("name"), 120)?, kind: text(p.get("kind"), 16).unwrap_or_else(|| "other".into()) }))
        .take(100)
        .collect();
    let members: Vec<SectorMember> = v
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(SectorMember {
                symbol: symbol_of(m.get("ticker")?.as_str()?)?,
                name: text(m.get("name"), 120).unwrap_or_default(),
                price: number(m.get("price"))?,
                change_percent: number(m.get("changePercent")),
                volume: number(m.get("volume")),
                turnover: number(m.get("turnover")),
            })
        })
        .take(MAX_MEMBERS)
        .collect();
    let total = number(v.get("total")).map_or(members.len() as u32, |t| t.max(0.0) as u32);
    Sector { plates, plate: text(v.get("plate"), 64).unwrap_or_default(), members, total }
}

/// Ask `symbol`'s plugin `method`; "UNSUPPORTED" when it doesn't give it.
async fn ask(app: &AppHandle, symbol: &str, method: &str, extra: Value, timeout: Duration) -> Result<(Route, Value), String> {
    let r = data::route(app, symbol).ok_or_else(|| UNSUPPORTED.to_string())?;
    let key = (r.plugin.clone(), method.to_string());
    if state(app).unsupported.locked().contains(&key) {
        return Err(UNSUPPORTED.into());
    }
    let mut params = json!({ "ticker": r.ticker });
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    let hub = app.state::<Plugins>().hub.clone();
    match hub.request(&r.plugin, method, params, timeout).await {
        Ok(v) => Ok((r, v)),
        Err(PluginError::Rpc { code: UNKNOWN_METHOD, .. }) => {
            state(app).unsupported.locked().insert(key);
            Err(UNSUPPORTED.into())
        }
        Err(e) => Err(data::error_text(e)),
    }
}

/// The quote, valuation and extended-hours values of a plugin's stock (Stock panel header).
#[tauri::command]
#[specta::specta]
pub async fn plugin_quote_detail(app: AppHandle, symbol: String) -> Result<QuoteDetail, String> {
    let (_, v) = ask(&app, &symbol, "data.quoteDetail", json!({}), TIMEOUT).await?;
    Ok(parse_quote_detail(&v))
}

/// The newest `count` trades of a plugin's stock, oldest first (Stock panel, Ticks and Summary).
#[tauri::command]
#[specta::specta]
pub async fn plugin_trades(app: AppHandle, symbol: String, count: u32) -> Result<Vec<Trade>, String> {
    let count = (count as usize).clamp(1, MAX_TRADES);
    let (_, v) = ask(&app, &symbol, "data.trades", json!({ "count": count }), TIMEOUT).await?;
    Ok(parse_trades(v.get("trades").unwrap_or(&Value::Null)))
}

/// Money flow of a plugin's stock over `period`: "intraday", "day", "week" or "month".
#[tauri::command]
#[specta::specta]
pub async fn plugin_money_flow(app: AppHandle, symbol: String, period: String) -> Result<MoneyFlow, String> {
    if !matches!(period.as_str(), "intraday" | "day" | "week" | "month") {
        return Err(format!("No money flow period {period}"));
    }
    let (_, v) = ask(&app, &symbol, "data.moneyFlow", json!({ "period": period }), TIMEOUT).await?;
    Ok(parse_money_flow(&v))
}

/// The sector members of a plugin's stock: its first industry, or `plate`.
#[tauri::command]
#[specta::specta]
pub async fn plugin_sector(app: AppHandle, symbol: String, plate: Option<String>) -> Result<Sector, String> {
    let extra = plate.map_or_else(|| json!({}), |p| json!({ "plate": p }));
    let (r, v) = ask(&app, &symbol, "data.sector", extra, SECTOR_TIMEOUT).await?;
    Ok(parse_sector(&v, |t| data::symbol_of_plugin(&app, &r.plugin, t)))
}

/// The live trades of a plugin's stock shown in a Stock panel (`data.trade`).
#[derive(Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct PluginTrades {
    pub symbol: String,
    pub trades: Vec<Trade>,
}

/// A window's Stock panel shows the trades of `symbol` (None: none): its plugin streams them (`data.watchTrades`).
#[tauri::command]
#[specta::specta]
pub fn plugin_watch_trades(app: AppHandle, window: tauri::Window, symbol: Option<String>) {
    let routed = symbol.as_deref().and_then(|s| data::route(&app, s));
    {
        let mut w = state(&app).watchers.locked();
        match routed {
            Some(r) => w.insert(window.label().to_string(), r.symbol),
            None => w.remove(window.label()),
        };
    }
    push(&app);
}

/// Tell each plugin the whole set of its tickers whose trades a panel shows, when it changed.
fn push(app: &AppHandle) {
    let s = state(app);
    let mut per_plugin: HashMap<String, BTreeSet<String>> = s.streaming.locked().keys().map(|p| (p.clone(), BTreeSet::new())).collect();
    let wanted: Vec<String> = s.watchers.locked().values().cloned().collect();
    for sym in wanted {
        if let Some(r) = data::route(app, &sym) {
            per_plugin.entry(r.plugin).or_default().insert(r.ticker);
        }
    }
    let hub = app.state::<Plugins>().hub.clone();
    for (plugin, tickers) in per_plugin {
        if hub.connected(&plugin).is_none() || s.streaming.locked().get(&plugin) == Some(&tickers) {
            continue;
        }
        if s.unsupported.locked().contains(&(plugin.clone(), "data.trades".to_string())) {
            continue;
        }
        if hub.notify(&plugin, "data.watchTrades", json!({ "tickers": tickers })).is_ok() {
            s.streaming.locked().insert(plugin, tickers);
        }
    }
}

/// `data.trade`: a plugin's new trades of a watched ticker.
pub fn on_trades(app: &AppHandle, plugin: &str, params: Value) {
    let Some(ticker) = params.get("ticker").and_then(Value::as_str) else { return };
    let Some(symbol) = data::symbol_of_plugin(app, plugin, ticker) else { return };
    let trades = parse_trades(params.get("trades").unwrap_or(&Value::Null));
    if !trades.is_empty() {
        let _ = PluginTrades { symbol, trades }.emit(app);
    }
}

/// A plugin connected again, or went away: ask it everything again, and tell it the watched trades.
pub fn connected(app: &AppHandle, plugin: &str) {
    let s = state(app);
    s.unsupported.locked().retain(|(p, _)| p != plugin);
    s.streaming.locked().remove(plugin);
    push(app);
}

pub fn disconnected(app: &AppHandle, plugin: &str) {
    let s = state(app);
    s.unsupported.locked().retain(|(p, _)| p != plugin);
    s.streaming.locked().remove(plugin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_detail_keeps_what_was_sent() {
        let q = parse_quote_detail(&json!({
            "price": 151.72, "prevClose": 156.42, "peTtm": 16.3, "marketCap": 3.66e12, "volume": "x",
            "extended": { "session": "pre", "price": 150.46, "change": -1.26, "changePercent": -0.83, "time": 1764669000 },
            "futures": { "price": 0 }
        }));
        assert_eq!((q.price, q.prev_close, q.pe_ttm, q.market_cap), (Some(151.72), Some(156.42), Some(16.3), Some(3.66e12)));
        assert_eq!(q.volume, None);
        assert_eq!(q.extended.unwrap().session, "pre");
        assert_eq!(q.futures, None);
        assert_eq!(parse_quote_detail(&json!({ "extended": { "session": "lunch", "price": 1 } })).extended, None);
    }

    #[test]
    fn trades_are_valid_rows_oldest_first() {
        let t = parse_trades(&json!([[2000, 151.73, 700, -1, 0], [1000, 151.72, 2136, 1, 1], [3000, 0, 5, 1, 0], "x", [4000, 151.7]]));
        assert_eq!(t.len(), 3);
        assert_eq!((t[0].time_ms, t[0].direction, t[0].special), (1000.0, 1, true));
        assert_eq!((t[1].direction, t[1].special), (-1, false));
        assert_eq!((t[2].volume, t[2].direction), (0.0, 0));
    }

    #[test]
    fn money_flow_and_sector_parse() {
        let m = parse_money_flow(&json!({ "inflow": { "xl": 1, "l": 2, "m": 3, "s": 4 }, "outflow": { "xl": 5 },
            "flow": [[200, -1, null, null, null, null], [100, 2, 1, 0.5, 0.25, 0.25]] }));
        assert_eq!(m.inflow, SizeMoney { xl: 1.0, l: 2.0, m: 3.0, s: 4.0 });
        assert_eq!(m.outflow.l, 0.0);
        assert_eq!(m.flow[0].time, 100.0);
        let s = parse_sector(
            &json!({ "plates": [{ "id": "11:LIST1", "name": "Semiconductors", "kind": "industry" }], "plate": "11:LIST1",
                "members": [{ "ticker": "US:LAES", "name": "SEALSQ", "price": 3.01, "changePercent": 35.59 }, { "ticker": "XX:NO", "price": 1 }], "total": 120 }),
            |t| t.starts_with("US:").then(|| t.to_string()),
        );
        assert_eq!(s.members.len(), 1);
        assert_eq!((s.members[0].symbol.as_str(), s.total, s.plates[0].kind.as_str()), ("US:LAES", 120, "industry"));
    }
}
