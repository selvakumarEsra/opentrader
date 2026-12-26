/*
 * The screener's India market (specs/india-plugins.md REQ-INDIA-006, specs/screener-plugin-markets.md): every NSE and
 * BSE cash listing of the scrip master and the two exchanges' indices, quoted by Dhan's POST /v2/marketfeed/quote
 * (at most 1,000 instruments a request, 1 request a second). The body groups security ids by Dhan segment
 * (`{"NSE_EQ": [2885], "IDX_I": [13]}`); the answer comes back the same way:
 * `{"data": {"NSE_EQ": {"2885": {"last_price", "ohlc": {open, high, low, close}, "volume", "last_trade_time"}}}}`,
 * `ohlc.close` being the previous session's close.
 */
use chrono::{NaiveDateTime, TimeZone};
use chrono_tz::Asia::Kolkata;
use opentrader_plugin_kit::catalog::Instrument;
use opentrader_plugin_kit::screen::Quote;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The market id.
pub const INDIA: &str = "IN";
/// A company on both exchanges is primary on NSE.
pub const PRIMARY: &[&str] = &["NSE", "BSE"];
/// Dhan's most instruments in one quote request.
pub const BATCH: usize = 1000;
pub const QUOTE_PATH: &str = "/v2/marketfeed/quote";

/// A cash-market listing (stock or ETF) or an index of NSE or BSE (no derivative): the app's filters choose among them.
pub fn member(market: &str, i: &Instrument) -> bool {
    let cash = matches!(i.segment.as_str(), "NSE_EQ" | "BSE_EQ");
    let index = i.segment == "IDX_I" && i.kind == "index";
    market == INDIA && PRIMARY.contains(&i.exchange()) && (cash || index)
}

/// The quote request's body: the security ids (numbers) by Dhan segment.
pub fn quote_body(insts: &[Instrument]) -> Value {
    let mut body = Map::new();
    for i in insts {
        let Ok(id) = i.id.parse::<u64>() else { continue };
        body.entry(i.segment.clone()).or_insert_with(|| Value::Array(vec![])).as_array_mut().expect("an array").push(id.into());
    }
    Value::Object(body)
}

/// Dhan's `dd/mm/yyyy HH:MM:SS` (India time) as UNIX seconds; its `01/01/1980` placeholder is none.
fn ist(v: &Value) -> Option<i64> {
    let t = NaiveDateTime::parse_from_str(v.as_str()?, "%d/%m/%Y %H:%M:%S").ok()?;
    Kolkata.from_local_datetime(&t).earliest().map(|d| d.timestamp()).filter(|s| *s > 946_684_800)
}

/// The quotes of a quote answer, by the app's symbol of the instruments asked. `now` stands for the quote's time.
pub fn quotes(v: &Value, insts: &[Instrument], now: i64) -> Result<HashMap<String, Quote>, String> {
    if let Some(m) = v.get("errorMessage").and_then(Value::as_str) {
        return Err(format!("Dhan quote: {m}"));
    }
    let data = v.get("data").and_then(Value::as_object).ok_or("Dhan quote: no data")?;
    let num = |q: &Value, k: &str| q.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(insts
        .iter()
        .filter_map(|i| {
            let q = data.get(&i.segment)?.get(&i.id)?;
            let price = q.get("last_price")?.as_f64().filter(|p| *p > 0.0)?;
            let ohlc = q.get("ohlc").cloned().unwrap_or(Value::Null);
            let quote = Quote {
                time: now,
                traded: q.get("last_trade_time").and_then(ist),
                price,
                open: num(&ohlc, "open"),
                high: num(&ohlc, "high"),
                low: num(&ohlc, "low"),
                volume: num(q, "volume"),
                prev_close: Some(num(&ohlc, "close")).filter(|c| *c > 0.0),
            };
            Some((i.symbol.clone(), quote))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inst(symbol: &str, kind: &str, segment: &str, id: &str) -> Instrument {
        Instrument { symbol: symbol.into(), kind: kind.into(), segment: segment.into(), id: id.into(), ..Default::default() }
    }

    /// REQ-INDIA-006: NSE and BSE cash listings and indices are in, derivatives and other exchanges out.
    #[test]
    fn members_are_cash_listings_and_indices() {
        assert!(member(INDIA, &inst("NSE:RELIANCE", "stock", "NSE_EQ", "2885")));
        assert!(member(INDIA, &inst("BSE:NIFTYBEES", "fund", "BSE_EQ", "1")));
        assert!(member(INDIA, &inst("NSE:NIFTY", "index", "IDX_I", "13")));
        assert!(!member(INDIA, &inst("NFO:NIFTY-24NOV2026-FUT", "futures", "NSE_FNO", "5")));
        assert!(!member(INDIA, &inst("MCX:GOLD", "futures", "MCX_COMM", "6")));
        assert!(!member("US", &inst("NSE:RELIANCE", "stock", "NSE_EQ", "2885")));
    }

    /// REQ-INDIA-006.A2: ids grouped by segment, as numbers.
    #[test]
    fn the_quote_body_groups_by_segment() {
        let insts = [inst("NSE:RELIANCE", "stock", "NSE_EQ", "2885"), inst("NSE:TCS", "stock", "NSE_EQ", "11536"), inst("BSE:RELIANCE", "stock", "BSE_EQ", "500325"), inst("NSE:NIFTY", "index", "IDX_I", "13")];
        assert_eq!(quote_body(&insts), json!({ "NSE_EQ": [2885, 11536], "BSE_EQ": [500325], "IDX_I": [13] }));
        let many: Vec<Instrument> = (0..2500).map(|n| inst(&format!("NSE:S{n}"), "stock", "NSE_EQ", &n.to_string())).collect();
        assert_eq!(many.chunks(BATCH).count(), 3);
    }

    /// REQ-INDIA-006.A1, A3: the price, the session and the previous close; an error message is an error.
    #[test]
    fn quotes_read_dhans_answer() {
        let insts = [inst("NSE:RELIANCE", "stock", "NSE_EQ", "2885"), inst("NSE:TCS", "stock", "NSE_EQ", "11536")];
        let v = json!({ "status": "success", "data": { "NSE_EQ": { "2885": {
            "last_price": 1228.8, "volume": 1_234_567, "last_trade_time": "24/12/2026 15:29:59",
            "ohlc": { "open": 1236.0, "high": 1240.5, "low": 1222.1, "close": 1235.0 } } } } });
        let q = quotes(&v, &insts, 1_800_000_000).unwrap();
        let r = q["NSE:RELIANCE"];
        assert_eq!((r.price, r.prev_close, r.open, r.high, r.low, r.volume), (1228.8, Some(1235.0), 1236.0, 1240.5, 1222.1, 1_234_567.0));
        assert_eq!(r.traded, Kolkata.with_ymd_and_hms(2026, 12, 24, 15, 29, 59).earliest().map(|d| d.timestamp()));
        assert!(!q.contains_key("NSE:TCS"));
        let placeholder = json!({ "data": { "NSE_EQ": { "2885": { "last_price": 10.0, "last_trade_time": "01/01/1980 00:00:00" } } } });
        assert_eq!(quotes(&placeholder, &insts, 5).unwrap()["NSE:RELIANCE"].traded, None);
        assert!(quotes(&json!({ "errorMessage": "Invalid Token" }), &insts, 0).unwrap_err().contains("Invalid Token"));
    }
}
