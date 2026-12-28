/*
 * The India market of the screener from the owner's market data hub (specs/india-hub-market.md REQ-INHUB-012): the
 * hub's India screener state (`GET /v1/screener/india/state`, market-data-hub REQ-ISR-004) is in the columnar form
 * of the US state, under the field ids the screener reads, so the US table's joins and steps apply. What differs is
 * the market's clock: India time (UTC+05:30, no daylight saving), weekday sessions opening at 09:15, and a row's
 * listing taken from the state (`type`, `listing`) rather than from a reference list.
 *
 * A row shows its live bar when one is given (the data plugin's quote) and steps the state's carry-overs with it;
 * else it shows the state's last bar, at the close of the state's session.
 */
use crate::data::market_rest::{ExtHours, MarketRow, RefTicker};
use crate::screener::state::{NumColumn, StateFile, TextColumn};
use crate::screener::table::{Join, Row, Table};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// India time: UTC+05:30 all year.
const IST_SEC: i64 = 19_800;
/// The regular session opens at 09:15 India time.
const OPEN_MIN: i64 = 9 * 60 + 15;

/// The India date of a UNIX ms time.
pub fn ist_date_ms(ms: f64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ms as i64).map(|t| (t + Duration::seconds(IST_SEC)).date_naive())
}

/// 00:00 India time of `date`, UNIX ms (the state's `bar.time`).
pub fn ist_midnight_ms(date: NaiveDate) -> f64 {
    ((date.and_hms_opt(0, 0, 0).expect("midnight").and_utc().timestamp() - IST_SEC) * 1000) as f64
}

/// NSE's trading holidays (the hub's calendar, market-data-hub REQ-MKT-012); empty: every weekday trades.
pub type Holidays = BTreeSet<NaiveDate>;

fn trading(d: NaiveDate, holidays: &Holidays) -> bool {
    !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !holidays.contains(&d)
}

/// The trading day before `date`.
pub fn prev_trading_day(date: NaiveDate, holidays: &Holidays) -> NaiveDate {
    let mut d = date - Duration::days(1);
    while !trading(d, holidays) {
        d -= Duration::days(1);
    }
    d
}

/// The latest session that has opened (09:15 India time) at `utc`: a row that did not trade in it reads no for
/// "Last trade time" (REQ-INHUB-012.A2).
pub fn last_opened_session(utc: DateTime<Utc>, holidays: &Holidays) -> NaiveDate {
    let local = utc + Duration::seconds(IST_SEC);
    let today = local.date_naive();
    let minutes = local.time().signed_duration_since(chrono::NaiveTime::MIN).num_minutes();
    if trading(today, holidays) && minutes >= OPEN_MIN {
        today
    } else {
        let mut d = today;
        loop {
            d -= Duration::days(1);
            if trading(d, holidays) {
                return d;
            }
        }
    }
}

/// How a row showing session `shown` joins a state built at the close of `asof`.
fn join_mode(asof: NaiveDate, shown: NaiveDate, holidays: &Holidays) -> Join {
    if shown <= asof {
        Join::AtClose
    } else if prev_trading_day(shown, holidays) == asof {
        Join::Step
    } else {
        Join::Missing
    }
}

/// The row of a listing without a live bar: the state's last bar (`bar.*`, `close`), at 15:30 India time that day.
fn last_bar(s: &StateFile, i: usize) -> Option<MarketRow> {
    let day = ist_date_ms(s.num("bar.time", i)?)?;
    let close = s.num("close", i)?;
    let prev_close = s.num("bar.prev_close", i);
    Some(MarketRow {
        ticker: s.tickers[i].clone(),
        last: close,
        change: s.num("change_abs", i).or(prev_close.map(|p| close - p)).unwrap_or(0.0),
        change_percent: s.num("change", i).unwrap_or(0.0),
        open: s.num("bar.open", i).unwrap_or(close),
        high: s.num("bar.high", i).unwrap_or(close),
        low: s.num("bar.low", i).unwrap_or(close),
        volume: s.num("bar.volume", i).unwrap_or(0.0),
        prev_close,
        live: false,
        updated_ms: ist_midnight_ms(day) + (15.0 * 3600.0 + 30.0 * 60.0) * 1000.0,
        ext: ExtHours::default(),
    })
}

/// A listing as the screener's reference reads it: its name and exchange, its kind (`secondary` for the BSE row of a
/// company also listed on NSE, so "Primary listing" keeps one row per company, else the state's `type`).
fn reference(s: &StateFile, i: usize) -> RefTicker {
    let text = |k: &str| s.text(k, i).unwrap_or_default().to_string();
    let secondary = s.text("listing", i) == Some("secondary");
    RefTicker {
        ticker: s.tickers[i].clone(),
        name: text("name"),
        kind: if secondary { "secondary".into() } else { text("type") },
        exchange: text("exchange"),
        currency: "INR".into(),
        market: "stocks".into(),
        primary: Some(!secondary),
    }
}

/// The India table: every listing of the state, with its live bar when `live` has one (keyed by `EXCHANGE:SYMBOL`),
/// every weekday a session.
pub fn build(version: u32, state: Arc<StateFile>, live: &HashMap<String, MarketRow>, now: DateTime<Utc>) -> Table {
    build_with(version, state, live, now, &Holidays::new())
}

/// `build` on NSE's calendar: no session on `holidays` (REQ-INHUB-012).
pub fn build_with(version: u32, state: Arc<StateFile>, live: &HashMap<String, MarketRow>, now: DateTime<Utc>, holidays: &Holidays) -> Table {
    let refs: Vec<RefTicker> = (0..state.tickers.len()).map(|i| reference(&state, i)).collect();
    let rows: Vec<Row> = (0..state.tickers.len())
        .filter_map(|i| {
            let ticker = &state.tickers[i];
            let m = match live.get(ticker.as_str()).filter(|m| m.updated_ms > 0.0) {
                Some(m) => MarketRow { ticker: ticker.clone(), ..*m },
                None => last_bar(&state, i)?,
            };
            let day = ist_date_ms(m.updated_ms);
            let join = day.map_or(Join::Missing, |d| join_mode(state.asof, d, holidays));
            Some(Row { m, r: Some(i), st: Some(i), join, day })
        })
        .collect();
    let updated_ms = rows.iter().map(|r| r.m.updated_ms).filter(|t| *t > 0.0).reduce(f64::max);
    Table { version, updated_ms, rows, refs: Arc::new(refs), state: Some(state), blbr: None, complete: true, session: Some(last_opened_session(now, holidays)) }
}

/// A data plugin's listing the hub's state does not hold (an index), kept as a row of India (specs/screener-plugin-markets.md
/// REQ-SCREEN-MKT-011.A3).
pub struct Extra {
    pub ticker: String,
    pub name: String,
    pub exchange: String,
    /// The plugin's `type`: `stock`, `secondary`, `index`…
    pub kind: String,
}

/// An extra listing's value of text column `key`: an index reads instrument Index and its exchange as segment
/// (REQ-SCREEN-MKT-010.A4).
fn extra_text(key: &str, e: &Extra) -> Option<String> {
    match key {
        "name" => Some(e.name.clone()),
        "exchange" => Some(e.exchange.clone()),
        "type" => Some(e.kind.clone()),
        "listing" => Some(if e.kind == "secondary" { "secondary" } else { "primary" }.into()),
        "instrument" if e.kind == "index" => Some("index".into()),
        "segment" if e.kind == "index" => Some(e.exchange.clone()),
        _ => None,
    }
}

/// The state as India's screener reads it: REITs and InvITs are one Instrument choice (REQ-SCREEN-MKT-010), and the
/// `extra` listings follow the state's, no value of their own but their reference. The state itself when nothing
/// changes.
pub fn with_listings(state: &Arc<StateFile>, extra: &[Extra]) -> Arc<StateFile> {
    let invit = state.text.get("instrument").is_some_and(|c| (0..c.len()).any(|i| c.get(i) == Some("invit")));
    if extra.is_empty() && !invit {
        return state.clone();
    }
    let n = state.tickers.len();
    let tickers: Vec<String> = state.tickers.iter().cloned().chain(extra.iter().map(|e| e.ticker.clone())).collect();
    let num = state.num.iter().map(|(k, c)| (k.clone(), (0..n).map(|i| c.get(i)).chain(extra.iter().map(|_| None)).collect::<NumColumn>())).collect();
    let mut keys: BTreeSet<String> = state.text.keys().cloned().collect();
    if !extra.is_empty() {
        keys.extend(["name", "exchange", "type", "listing", "instrument", "segment"].map(String::from));
    }
    let text = keys
        .into_iter()
        .map(|k| {
            let col = state.text.get(&k);
            let own: Vec<Option<String>> = extra.iter().map(|e| extra_text(&k, e)).collect();
            let held = (0..n).map(|i| col.and_then(|c| c.get(i)).map(|v| if k == "instrument" && v == "invit" { "reit" } else { v }));
            let c: TextColumn = held.chain(own.iter().map(|v| v.as_deref())).collect();
            (k, c)
        })
        .collect();
    Arc::new(StateFile { version: state.version, asof: state.asof, tickers: tickers.into(), num, text })
}

/// The field catalog of a table `build_with` made: a field of the state, `f.` fundamentals included, is offered only
/// when the state holds its key (a non-owner token's state has no fundamentals, REQ-INHUB-012.A3). The desktop app's
/// India markets and the web server's `hub:IN` (WEBB-DOC REQ-WEBB-023) both read it.
pub fn catalog(t: &Table) -> Vec<crate::screener::fields::FieldInfo> {
    let held = |k: &str| t.state.as_ref().is_some_and(|s| s.num.contains_key(k) || s.text.contains_key(k));
    crate::screener::fields::catalog(t)
        .into_iter()
        .map(|mut f| {
            if f.source == "state" {
                f.available = match f.id.as_str() {
                    "market_cap_basic" => held("shares") || held("market_cap"),
                    "f.pe" => held("f.eps_dil_ttm"),
                    "f.pb" => held("f.book_ps_fq"),
                    id => held(id),
                };
            }
            f
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screener::scan::{self, ScanRequest};
    use serde_json::json;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn ist(y: i32, m: u32, day: u32, h: u32, min: u32) -> DateTime<Utc> {
        d(y, m, day).and_hms_opt(h, min, 0).unwrap().and_utc() - Duration::seconds(IST_SEC)
    }

    /// A state of Thu 24/12/2026: RELIANCE on NSE and BSE (BSE its secondary listing), and INFY last traded the day
    /// before.
    fn state() -> Arc<StateFile> {
        let day = ist_midnight_ms(d(2026, 12, 24));
        let before = ist_midnight_ms(d(2026, 12, 23));
        Arc::new(
            serde_json::from_value(json!({
                "version": 1, "asof": "2026-12-24", "amfi_period": "Jul-Dec 2026",
                "tickers": ["NSE:RELIANCE", "BSE:RELIANCE", "NSE:INFY"],
                "num": {
                    "close": [1550.2, 1549.8, 1600.0], "bar.time": [day, day, before], "bar.open": [1540.0, 1540.0, 1590.0],
                    "bar.high": [1555.0, 1555.0, 1610.0], "bar.low": [1535.0, 1535.0, 1580.0], "bar.volume": [1e6, 1e5, 5e5],
                    "bar.prev_close": [1530.0, 1530.0, 1590.0], "change": [1.32, 1.29, 0.63], "RSI": [55.1, 55.0, 48.0],
                    "AvgValue.Traded_30d": [1.5e10, 1.4e9, 8e9], "Aroon.Up": [78.57, 78.57, 21.4],
                    "SMA20": [1500.0, 1500.0, 1580.0], "SMA20|next": [29500.0, 29500.0, 31000.0],
                    "DonchCh20.Upper": [1560.0, 1560.0, 1620.0], "DonchCh20|h19": [null, null, 1620.0], "active_symbol": [1, 1, 0]
                },
                "text": {"name": ["RELIANCE INDUSTRIES LTD", "RELIANCE INDUSTRIES LTD", "INFOSYS LTD"], "exchange": ["NSE", "BSE", "NSE"],
                         "type": ["stock", "stock", "stock"], "listing": ["primary", "secondary", "primary"], "segment": ["NSE", "BSE", "NSE"]}
            }))
            .unwrap(),
        )
    }

    fn scan(t: &Table, req: serde_json::Value) -> scan::ScanResult {
        scan::run(t, &serde_json::from_value::<ScanRequest>(req).unwrap()).unwrap()
    }

    fn row(r: &scan::ScanResult, i: usize) -> serde_json::Value {
        serde_json::to_value(&r.rows[i]).unwrap()
    }

    // REQ-INHUB-012.A1: the state's columns, and "Primary listing" leaving out BSE:RELIANCE.
    #[test]
    fn lists_the_states_columns_one_listing_per_company() {
        let t = build(1, state(), &HashMap::new(), ist(2026, 12, 24, 20, 0));
        let r = scan(&t, json!({"columns": ["name", "RSI", "AvgValue.Traded_30d", "Aroon.Up", "close"],
            "filter": [{"left": "type", "operation": "in_range", "right": ["stock"]}], "range": [0, 50],
            "sort": {"sortBy": "close", "sortOrder": "asc"}}));
        assert_eq!(r.total_count, 2, "BSE:RELIANCE is the secondary listing");
        assert_eq!(row(&r, 0)["s"], json!("NSE:RELIANCE"));
        assert_eq!(row(&r, 0)["d"], json!(["NSE:RELIANCE", 55.1, 1.5e10, 78.57, 1550.2]));
        let all = scan(&t, json!({"columns": ["name"], "filter": [{"left": "type", "operation": "in_range", "right": ["stock", "secondary"]}], "range": [0, 50]}));
        assert_eq!(all.total_count, 3);
    }

    // REQ-INHUB-012.A2: before 09:15 "Last trade time" reads the previous session; from 09:15 a row needs a trade today.
    #[test]
    fn last_trade_time_follows_the_nse_open() {
        let yes = |t: &Table| {
            let r = scan(t, json!({"columns": ["name"], "filter": [{"left": "active_symbol", "operation": "equal", "right": 1}], "range": [0, 50]}));
            let mut s: Vec<String> = r.rows.iter().map(|x| serde_json::to_value(x).unwrap()["s"].as_str().unwrap().to_string()).collect();
            s.sort();
            s
        };
        // Fri 25/12/2026 09:10: the session that opened last is Thu 24/12.
        let before_open = build(1, state(), &HashMap::new(), ist(2026, 12, 25, 9, 10));
        assert_eq!(before_open.session, Some(d(2026, 12, 24)));
        assert_eq!(yes(&before_open), ["BSE:RELIANCE", "NSE:RELIANCE"]);
        // 09:20: only a row with a trade today.
        let live = HashMap::from([(
            "NSE:RELIANCE".to_string(),
            MarketRow {
                ticker: "NSE:RELIANCE".into(), last: 1560.0, change: 9.8, change_percent: 0.63, open: 1552.0, high: 1561.0, low: 1550.0,
                volume: 2e5, prev_close: Some(1550.2), live: true, updated_ms: ist(2026, 12, 25, 9, 20).timestamp_millis() as f64, ext: ExtHours::default(),
            },
        )]);
        let open = build(2, state(), &live, ist(2026, 12, 25, 9, 20));
        assert_eq!(open.session, Some(d(2026, 12, 25)));
        assert_eq!(yes(&open), ["NSE:RELIANCE"]);
        let reliance = open.rows.iter().find(|r| r.m.ticker == "NSE:RELIANCE").unwrap();
        assert_eq!((reliance.join, reliance.m.last), (Join::Step, 1560.0), "stepped with the live bar");
    }

    // REQ-INHUB-012.A4: a carry-over the history cannot fill gives no Donchian value in the session.
    #[test]
    fn no_donchian_without_its_carry_over() {
        let live: HashMap<String, MarketRow> = ["NSE:RELIANCE", "NSE:INFY"]
            .iter()
            .map(|t| {
                (t.to_string(), MarketRow {
                    ticker: t.to_string(), last: 1700.0, change: 0.0, change_percent: 0.0, open: 1600.0, high: 1700.0, low: 1600.0, volume: 1e5,
                    prev_close: None, live: true, updated_ms: ist(2026, 12, 25, 10, 0).timestamp_millis() as f64, ext: ExtHours::default(),
                })
            })
            .collect();
        let t = build(1, state(), &live, ist(2026, 12, 25, 10, 0));
        let r = scan(&t, json!({"columns": ["name", "DonchCh20.Upper"], "filter": [], "range": [0, 50], "sort": {"sortBy": "name", "sortOrder": "asc"}}));
        let by: HashMap<String, serde_json::Value> = r.rows.iter().map(|x| {
            let v = serde_json::to_value(x).unwrap();
            (v["s"].as_str().unwrap().to_string(), v["d"][1].clone())
        }).collect();
        assert_eq!(by["NSE:RELIANCE"], serde_json::Value::Null, "DonchCh20|h19 null: no value from the live bar alone");
        assert_eq!(by["NSE:INFY"], json!(1700.0), "max(h19, today's high)");
    }

    // REQ-INHUB-012.A5: the hub's NSE holidays are no sessions
    #[test]
    fn holidays_of_the_hub_calendar_have_no_session() {
        let hols: Holidays = [d(2026, 12, 25)].into_iter().collect();
        assert_eq!(prev_trading_day(d(2026, 12, 28), &hols), d(2026, 12, 24), "Monday after a Christmas Friday");
        assert_eq!(last_opened_session(ist(2026, 12, 25, 12, 0), &hols), d(2026, 12, 24), "on the holiday itself");
        assert_eq!(last_opened_session(ist(2026, 12, 26, 12, 0), &hols), d(2026, 12, 24));
        // a state of Thu 24/12 steps with Monday 28/12's live bar across the holiday, and is missing without the calendar
        assert_eq!(join_mode(d(2026, 12, 24), d(2026, 12, 28), &hols), Join::Step);
        assert_eq!(join_mode(d(2026, 12, 24), d(2026, 12, 28), &Holidays::new()), Join::Missing);
        let t = build_with(1, state(), &HashMap::new(), ist(2026, 12, 25, 12, 0), &hols);
        assert_eq!(t.session, Some(d(2026, 12, 24)));
    }

    #[test]
    fn india_calendar() {
        let none = Holidays::new();
        assert_eq!(prev_trading_day(d(2026, 12, 28), &none), d(2026, 12, 25));
        assert_eq!(last_opened_session(ist(2026, 12, 26, 12, 0), &none), d(2026, 12, 25), "a Saturday");
        assert_eq!(ist_date_ms(ist_midnight_ms(d(2026, 12, 24))), Some(d(2026, 12, 24)));
    }

    /// specs/screener-plugin-markets.md REQ-SCREEN-MKT-010, REQ-SCREEN-MKT-011.A3: an InvIT reads REIT / InvIT; a
    /// plugin's index the state does not hold follows its rows, instrument Index and its exchange as segment.
    #[test]
    fn listings_add_the_plugins_index_and_fold_invits() {
        let s: Arc<StateFile> = Arc::new(serde_json::from_value(serde_json::json!({"version": 1, "asof": "2026-12-24", "tickers": ["NSE:PGINVIT", "NSE:EMBASSY"],
            "num": {"close": [90.0, 400.0]}, "text": {"instrument": ["invit", "reit"]}})).unwrap());
        assert_eq!(with_listings(&s, &[]).text("instrument", 0), Some("reit"));
        let v = with_listings(&s, &[Extra { ticker: "NSE:NIFTY_50".into(), name: "NIFTY 50".into(), exchange: "NSE".into(), kind: "index".into() }]);
        assert_eq!(v.tickers.len(), 3);
        assert_eq!((v.text("instrument", 0), v.text("instrument", 1), v.text("instrument", 2)), (Some("reit"), Some("reit"), Some("index")));
        assert_eq!((v.text("segment", 2), v.text("listing", 2), v.num("close", 2)), (Some("NSE"), Some("primary"), None));
        assert!(v.check().is_ok());
        let plain: Arc<StateFile> = Arc::new(serde_json::from_value(serde_json::json!({"version": 1, "asof": "2026-12-24", "tickers": ["NSE:A"], "num": {}, "text": {}})).unwrap());
        assert!(Arc::ptr_eq(&with_listings(&plain, &[]), &plain), "nothing to change: the state itself");
    }
}
