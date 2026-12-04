/*
 * The Stock panel's requests (specs/stock-panel.md REQ-STOCK-009, plugins/PROTOCOL.md "Stock panel"), answered from
 * OpenD:
 *   data.quoteDetail   Qot_GetSecuritySnapshot (3203): the quote, valuation and extended-hours values
 *   data.trades        Qot_GetTicker (3010): the newest trades, with their direction (pushed by Qot_UpdateTicker, 3011)
 *   data.moneyFlow     Qot_GetCapitalDistribution (3212) and Qot_GetCapitalFlow (3211)
 *   data.sector        Qot_GetOwnerPlate (3207), Qot_GetPlateSecurity (3205) and snapshots of the members
 * Each OpenD request waits for its own rate limit (`Paces`) instead of being refused. Percentages are as OpenD gives
 * them: 20 is 20%.
 */
use crate::market::{security_of, symbol_of, Market};
use crate::opend::client::Client;
use crate::opend::proto::{self, Security};
use crate::rpc::RpcError;
use chrono::{TimeZone, Timelike, Datelike, Weekday};
use opentrader_plugin_kit::pace::Pace;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// Most trades OpenD returns in one Qot_GetTicker.
pub const MAX_TRADES: usize = 1000;
/// Most members of a plate whose values are read (snapshots of 400 each).
pub const MAX_MEMBERS: usize = 400;

/// OpenD's limits, each kept at about two thirds so the screener (snapshots) and charts have room.
pub struct Paces {
    pub snapshot: Pace,
    pub flow: Pace,
    pub plate: Pace,
}

impl Default for Paces {
    fn default() -> Self {
        Self {
            // 60 snapshots in 30 s, of which the screener takes 30.
            snapshot: Pace::new(20, Duration::from_secs(30)),
            // Capital flow and distribution: 30 in 30 s each; one money flow asks both.
            flow: Pace::new(20, Duration::from_secs(30)),
            // Owner plate and plate securities: 10 in 30 s each.
            plate: Pace::new(8, Duration::from_secs(30)),
        }
    }
}

fn num(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|x: &f64| x.is_finite())
}

fn served(ticker: &str) -> Result<(Market, Security), RpcError> {
    security_of(ticker).ok_or_else(|| RpcError::new(crate::rpc::BAD_PARAMS, format!("{ticker} is not a symbol of this plugin")))
}

/// Which extended session's values a US stock shows at `t`: pre-market from 04:00 to the open, after-hours from the
/// close to 20:00, overnight from 20:00 to 04:00, and on a weekend the last after-hours. None in the regular session.
pub fn extended_session(market: Market, t: i64) -> Option<&'static str> {
    if market != Market::Us {
        return None;
    }
    let local = market.tz().timestamp_opt(t, 0).single()?;
    if matches!(local.weekday(), Weekday::Sat | Weekday::Sun) {
        return Some("post");
    }
    let m = local.hour() * 60 + local.minute();
    match m {
        m if m < 4 * 60 => Some("overnight"),
        m if m < 9 * 60 + 30 => Some("pre"),
        m if m < 16 * 60 => None,
        m if m < 20 * 60 => Some("post"),
        _ => Some("overnight"),
    }
}

/// `data.quoteDetail`'s answer from one snapshot (`snapshotList[0]`) at `now`.
pub fn quote_detail(s: &Value, market: Market, now: i64) -> Option<Value> {
    let b = s.get("basic")?;
    let n = |k: &str| num(b.get(k));
    let price = n("curPrice")?;
    let positive = |k: &str| n(k).filter(|x| *x > 0.0);
    let mut out = Map::new();
    let mut put = |k: &str, v: Option<f64>| {
        if let Some(v) = v {
            out.insert(k.into(), json!(v));
        }
    };
    put("price", Some(price));
    put("time", n("updateTimestamp").map(f64::floor));
    put("prevClose", positive("lastClosePrice"));
    put("open", positive("openPrice"));
    put("high", positive("highPrice"));
    put("low", positive("lowPrice"));
    put("volume", n("volume"));
    put("turnover", n("turnover"));
    put("high52w", positive("highest52WeeksPrice"));
    put("low52w", positive("lowest52WeeksPrice"));
    put("highest", positive("highestHistoryPrice"));
    put("lowest", positive("lowestHistoryPrice"));
    put("bidAskRatio", n("bidAskRatio"));
    put("lotSize", positive("lotSize"));
    put("volumeRatio", n("volumeRatio"));
    put("turnoverRate", n("turnoverRate"));
    put("rangePercent", n("amplitude"));
    put("avgPrice", positive("avgPrice"));
    if let Some(e) = s.get("equityExData") {
        let e = |k: &str| num(e.get(k));
        // 0 is how OpenD says "none" (a loss-making company has no P/E).
        let nonzero = |x: Option<f64>| x.filter(|x| *x != 0.0);
        put("peTtm", nonzero(e("peTTMRate")));
        put("peLfy", nonzero(e("peRate")));
        put("pb", nonzero(e("pbRate")));
        put("dividendTtm", e("dividendTTM"));
        put("dividendYieldTtm", e("dividendRatioTTM"));
        put("marketCap", nonzero(e("issuedMarketVal")));
        put("floatMarketCap", nonzero(e("outstandingMarketVal")));
        put("shares", nonzero(e("issuedShares")));
        put("floatShares", nonzero(e("outstandingShares")));
    }
    if let Some(session) = extended_session(market, now) {
        let key = match session {
            "pre" => "preMarket",
            "post" => "afterMarket",
            _ => "overnight",
        };
        // Overnight without values (not traded overnight): the after-hours ones.
        let ext = [key, "afterMarket"].into_iter().find_map(|k| s.get(k).or_else(|| b.get(k)).filter(|x| num(x.get("price")).is_some_and(|p| p > 0.0)).map(|x| (k, x)));
        if let Some((k, x)) = ext {
            let session = match k {
                "preMarket" => "pre",
                "afterMarket" => "post",
                _ => "overnight",
            };
            out.insert(
                "extended".into(),
                json!({
                    "session": session,
                    "price": num(x.get("price")),
                    "change": num(x.get("changeVal")),
                    "changePercent": num(x.get("changeRate")),
                    "time": n("updateTimestamp").map(f64::floor),
                }),
            );
        }
    }
    Some(Value::Object(out))
}

/// A trade as `data.trades` and `data.trade` send it: `[timeMs, price, volume, direction, special]`, direction 1 a
/// buyer's trade, -1 a seller's, 0 neither; special 1 for a trade outside the regular matching (odd lot, late…).
pub fn trade(t: &Value) -> Option<Value> {
    let price = num(t.get("price")).filter(|p| *p > 0.0)?;
    let ms = (num(t.get("timestamp"))? * 1000.0).round();
    let volume = num(t.get("volume")).unwrap_or(0.0);
    // TickerDirection: 1 bid (the buyer took the ask), 2 ask, 3 neutral.
    let dir = match t.get("dir").and_then(Value::as_i64) {
        Some(1) => 1,
        Some(2) => -1,
        _ => 0,
    };
    // TickerType 1 is the automatch; 0 unknown.
    let special = !matches!(t.get("type").and_then(Value::as_i64), None | Some(0) | Some(1));
    Some(json!([ms, price, volume, dir, special as u8]))
}

/// The trades of a Qot_GetTicker answer or a Qot_UpdateTicker push, oldest first.
pub fn trades(s2c: &Value) -> Vec<Value> {
    let mut list: Vec<Value> = s2c.get("tickerList").and_then(Value::as_array).into_iter().flatten().filter_map(trade).collect();
    list.sort_by(|a, b| a[0].as_f64().unwrap_or(0.0).total_cmp(&b[0].as_f64().unwrap_or(0.0)));
    list
}

/// The in- and outflow by order size of a Qot_GetCapitalDistribution answer.
pub fn distribution(s2c: &Value) -> Value {
    let n = |k: &str| num(s2c.get(k)).unwrap_or(0.0);
    json!({
        "inflow": { "xl": n("capitalInSuper"), "l": n("capitalInBig"), "m": n("capitalInMid"), "s": n("capitalInSmall") },
        "outflow": { "xl": n("capitalOutSuper"), "l": n("capitalOutBig"), "m": n("capitalOutMid"), "s": n("capitalOutSmall") },
        "time": num(s2c.get("updateTimestamp")).map(f64::floor),
    })
}

/// The net flow points of a Qot_GetCapitalFlow answer: `[time, net, xl, l, m, s]`, oldest first.
pub fn flow(s2c: &Value) -> Vec<Value> {
    let mut list: Vec<Value> = s2c
        .get("flowItemList")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let t = num(f.get("timestamp"))?.floor();
            let n = |k: &str| num(f.get(k));
            Some(json!([t, n("inFlow"), n("superInFlow"), n("bigInFlow"), n("midInFlow"), n("smlInFlow")]))
        })
        .collect();
    list.sort_by(|a, b| a[0].as_f64().unwrap_or(0.0).total_cmp(&b[0].as_f64().unwrap_or(0.0)));
    list
}

/// Qot_GetCapitalFlow's period type of a `data.moneyFlow` period.
pub fn period_type(period: &str) -> Option<i32> {
    match period {
        "intraday" => Some(1),
        "day" => Some(2),
        "week" => Some(3),
        "month" => Some(4),
        _ => None,
    }
}

/// The plates of a Qot_GetOwnerPlate answer: industries first, then regions and concepts, `{id, name, kind}`.
pub fn plates(s2c: &Value) -> Vec<Value> {
    let mut list: Vec<(i64, Value)> = s2c
        .get("ownerPlateList")
        .and_then(Value::as_array)
        .and_then(|l| l.first())
        .and_then(|o| o.get("plateInfoList"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let sec: Security = serde_json::from_value(p.get("plate")?.clone()).ok()?;
            let kind = p.get("plateType").and_then(Value::as_i64).unwrap_or(0);
            let name = p.get("name").and_then(Value::as_str)?.to_string();
            let label = match kind {
                1 => "industry",
                2 => "region",
                3 => "concept",
                _ => "other",
            };
            Some((if kind == 0 { 9 } else { kind }, json!({ "id": format!("{}:{}", sec.market, sec.code), "name": name, "kind": label })))
        })
        .collect();
    list.sort_by_key(|(k, _)| *k);
    list.into_iter().map(|(_, v)| v).collect()
}

fn plate_security(id: &str) -> Option<Security> {
    let (market, code) = id.split_once(':')?;
    Some(Security { market: market.parse().ok()?, code: code.to_string() })
}

/// The members of a Qot_GetPlateSecurity answer: their securities and names.
pub fn members(s2c: &Value) -> Vec<(Security, String)> {
    s2c.get("staticInfoList")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let b = s.get("basic")?;
            let sec: Security = serde_json::from_value(b.get("security")?.clone()).ok()?;
            Some((sec, b.get("name").and_then(Value::as_str).unwrap_or_default().to_string()))
        })
        .collect()
}

/// A member's row from its snapshot.
pub fn member_row(s: &Value, name: &str) -> Option<Value> {
    let b = s.get("basic")?;
    let sec: Security = serde_json::from_value(b.get("security")?.clone()).ok()?;
    let ticker = symbol_of(&sec)?;
    let n = |k: &str| num(b.get(k));
    let price = n("curPrice")?;
    let prev = n("lastClosePrice").filter(|p| *p > 0.0);
    Some(json!({
        "ticker": ticker, "name": name, "price": price,
        "changePercent": prev.map(|p| (price - p) / p * 100.0),
        "volume": n("volume"), "turnover": n("turnover"),
    }))
}

async fn ask(client: &Client, pace: &Pace, proto: u32, c2s: Value) -> Result<Value, RpcError> {
    pace.wait().await;
    client.request(proto, c2s).await.map_err(RpcError::from)
}

/// `data.quoteDetail {ticker}`.
pub async fn read_quote_detail(client: &Client, paces: &Paces, ticker: &str) -> Result<Value, RpcError> {
    let (market, sec) = served(ticker)?;
    let s2c = ask(client, &paces.snapshot, proto::QOT_SECURITY_SNAPSHOT, json!({ "securityList": [sec] })).await?;
    let snap = s2c.get("snapshotList").and_then(Value::as_array).and_then(|l| l.first());
    snap.and_then(|s| quote_detail(s, market, opentrader_plugin_kit::now()))
        .ok_or_else(|| RpcError::from(format!("OpenD has no snapshot of {ticker}")))
}

/// `data.trades {ticker, count}`: the newest `count` trades (at most 1000), oldest first. OpenD only gives the ticker's
/// trades while it is subscribed for them, so the caller subscribes first.
pub async fn read_trades(client: &Client, ticker: &str, count: usize) -> Result<Value, RpcError> {
    let (_, sec) = served(ticker)?;
    let n = count.clamp(1, MAX_TRADES);
    let s2c = client.request(proto::QOT_GET_TICKER, json!({ "security": sec, "maxRetNum": n })).await.map_err(RpcError::from)?;
    Ok(json!({ "trades": trades(&s2c) }))
}

/// `data.moneyFlow {ticker, period}`.
pub async fn read_money_flow(client: &Client, paces: &Paces, ticker: &str, period: &str) -> Result<Value, RpcError> {
    let (_, sec) = served(ticker)?;
    let kind = period_type(period).ok_or_else(|| RpcError::new(crate::rpc::BAD_PARAMS, format!("No money flow period {period} (intraday, day, week, month)")))?;
    let dist = ask(client, &paces.flow, proto::QOT_GET_CAPITAL_DISTRIBUTION, json!({ "security": sec })).await?;
    let flows = ask(client, &paces.flow, proto::QOT_GET_CAPITAL_FLOW, json!({ "security": sec, "periodType": kind })).await?;
    let mut out = distribution(&dist);
    out["flow"] = Value::Array(flow(&flows));
    Ok(out)
}

/// `data.sector {ticker, plate?}`: the ticker's plates, and the members of `plate` (its first industry by default).
pub async fn read_sector(client: &Client, paces: &Paces, ticker: &str, plate: Option<&str>) -> Result<Value, RpcError> {
    let (_, sec) = served(ticker)?;
    let owner = ask(client, &paces.plate, proto::QOT_GET_OWNER_PLATE, json!({ "securityList": [sec] })).await?;
    let list = plates(&owner);
    let chosen = plate
        .map(str::to_string)
        .or_else(|| list.first().and_then(|p| p["id"].as_str()).map(str::to_string))
        .ok_or_else(|| RpcError::from(format!("OpenD lists no sector of {ticker}")))?;
    let plate_sec = plate_security(&chosen).ok_or_else(|| RpcError::new(crate::rpc::BAD_PARAMS, format!("No plate {chosen}")))?;
    let found = ask(client, &paces.plate, proto::QOT_GET_PLATE_SECURITY, json!({ "plate": plate_sec })).await?;
    let all = members(&found);
    let total = all.len();
    let names: std::collections::HashMap<Security, String> = all.iter().cloned().collect();
    let mut rows = Vec::new();
    for chunk in all.iter().take(MAX_MEMBERS).collect::<Vec<_>>().chunks(screen_batch()) {
        let secs: Vec<&Security> = chunk.iter().map(|(s, _)| s).collect();
        let snaps = ask(client, &paces.snapshot, proto::QOT_SECURITY_SNAPSHOT, json!({ "securityList": secs })).await?;
        for s in snaps.get("snapshotList").and_then(Value::as_array).into_iter().flatten() {
            let name = s
                .pointer("/basic/security")
                .and_then(|v| serde_json::from_value::<Security>(v.clone()).ok())
                .and_then(|sec| names.get(&sec).cloned())
                .unwrap_or_default();
            if let Some(r) = member_row(s, &name) {
                rows.push(r);
            }
        }
    }
    Ok(json!({ "plates": list, "plate": chosen, "members": rows, "total": total }))
}

fn screen_batch() -> usize {
    crate::screen::BATCH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ny(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        chrono_tz::America::New_York.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp()
    }

    #[test]
    fn the_extended_session_follows_the_new_york_clock() {
        // Wednesday 2026-12-02.
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 2, 4, 7)), Some("pre"));
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 2, 10, 0)), None);
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 2, 16, 30)), Some("post"));
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 2, 21, 0)), Some("overnight"));
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 2, 2, 0)), Some("overnight"));
        assert_eq!(extended_session(Market::Us, ny(2026, 12, 5, 12, 0)), Some("post"));
        assert_eq!(extended_session(Market::Hk, ny(2026, 12, 2, 4, 7)), None);
    }

    fn snapshot() -> Value {
        json!({
            "basic": {
                "security": {"market": 11, "code": "NVDA"}, "curPrice": 151.72, "lastClosePrice": 156.42,
                "openPrice": 153.1, "highPrice": 153.43, "lowPrice": 149.22, "volume": "206440000", "turnover": 31.33e9,
                "highest52WeeksPrice": 242.982, "lowest52WeeksPrice": 124.301, "highestHistoryPrice": 242.982,
                "lowestHistoryPrice": 0.03, "bidAskRatio": -69.23, "lotSize": 1, "volumeRatio": 0.63, "turnoverRate": 0.89,
                "amplitude": 2.69, "avgPrice": 151.785, "updateTimestamp": 1764709200.5,
                "preMarket": {"price": 150.46, "changeVal": -1.26, "changeRate": -0.83}
            },
            "equityExData": {
                "peTTMRate": 16.3, "peRate": 30.96, "pbRate": 13.711, "dividendTTM": 0.52, "dividendRatioTTM": 0.34,
                "issuedMarketVal": 3.66e12, "outstandingMarketVal": 3.54e12, "issuedShares": "24100000000",
                "outstandingShares": "23330000000"
            }
        })
    }

    // specs/stock-panel.md REQ-STOCK-002.A1
    #[test]
    fn a_snapshot_gives_every_value_opend_has() {
        let q = quote_detail(&snapshot(), Market::Us, ny(2026, 12, 2, 10, 0)).unwrap();
        for k in ["price", "prevClose", "open", "high", "low", "volume", "turnover", "high52w", "low52w", "highest", "lowest", "bidAskRatio", "lotSize",
            "volumeRatio", "turnoverRate", "rangePercent", "avgPrice", "peTtm", "peLfy", "pb", "dividendTtm", "dividendYieldTtm", "marketCap",
            "floatMarketCap", "shares", "floatShares"] {
            assert!(q.get(k).is_some_and(|v| v.is_number()), "{k} missing");
        }
        assert_eq!(q["volume"], json!(206_440_000.0));
        assert_eq!(q["time"], json!(1_764_709_200.0));
        for k in ["iv", "ivRank", "beta", "peForward", "extended"] {
            assert!(q.get(k).is_none(), "{k}");
        }
    }

    // specs/stock-panel.md REQ-STOCK-002.A5
    #[test]
    fn a_value_opend_leaves_out_or_zeroes_is_not_sent() {
        let mut s = snapshot();
        s["equityExData"]["peTTMRate"] = json!(0);
        s["basic"].as_object_mut().unwrap().remove("highest52WeeksPrice");
        let q = quote_detail(&s, Market::Us, ny(2026, 12, 2, 10, 0)).unwrap();
        assert!(q.get("peTtm").is_none());
        assert!(q.get("high52w").is_none());
    }

    // specs/stock-panel.md REQ-STOCK-003.A1
    #[test]
    fn pre_market_values_come_with_the_pre_market_session() {
        let q = quote_detail(&snapshot(), Market::Us, ny(2026, 12, 2, 4, 7)).unwrap();
        assert_eq!(q["extended"]["session"], "pre");
        assert_eq!(q["extended"]["price"], json!(150.46));
        assert_eq!(q["extended"]["changePercent"], json!(-0.83));
    }

    #[test]
    fn trades_carry_their_direction_oldest_first() {
        let s2c = json!({"tickerList": [
            {"timestamp": 1764709201.25, "price": 151.73, "volume": "700", "dir": 2, "type": 1},
            {"timestamp": 1764709200.0, "price": 151.72, "volume": "2136", "dir": 1, "type": 1},
            {"timestamp": 1764709202.0, "price": 151.72, "volume": "20", "dir": 3, "type": 9},
            {"timestamp": 1764709203.0, "price": 0, "volume": "5", "dir": 1}
        ]});
        let t = trades(&s2c);
        assert_eq!(t, vec![
            json!([1764709200000.0, 151.72, 2136.0, 1, 0]),
            json!([1764709201250.0, 151.73, 700.0, -1, 0]),
            json!([1764709202000.0, 151.72, 20.0, 0, 1]),
        ]);
    }

    // specs/stock-panel.md REQ-STOCK-006.A1
    #[test]
    fn money_flow_is_split_by_order_size() {
        let d = distribution(&json!({"capitalInSuper": 512.76, "capitalInBig": 1498.05, "capitalInMid": 1844.39, "capitalInSmall": 2563.87,
            "capitalOutSuper": 581.18, "capitalOutBig": 1686.16, "capitalOutMid": 1975.57, "capitalOutSmall": 2660.94, "updateTimestamp": 1764709200}));
        assert_eq!(d["inflow"]["xl"], json!(512.76));
        assert_eq!(d["outflow"]["s"], json!(2660.94));
        let f = flow(&json!({"flowItemList": [
            {"timestamp": 1764709260, "inFlow": -2.0, "superInFlow": -1.0, "bigInFlow": -0.5, "midInFlow": -0.25, "smlInFlow": -0.25},
            {"timestamp": 1764709200, "inFlow": 1.0}
        ]}));
        assert_eq!(f[0], json!([1764709200.0, 1.0, null, null, null, null]));
        assert_eq!(f[1][1], json!(-2.0));
        assert_eq!(period_type("month"), Some(4));
        assert_eq!(period_type("year"), None);
    }

    // specs/stock-panel.md REQ-STOCK-008.A1
    #[test]
    fn industries_come_first_and_members_get_their_change() {
        let p = plates(&json!({"ownerPlateList": [{"plateInfoList": [
            {"plate": {"market": 11, "code": "LIST2121"}, "name": "AI", "plateType": 3},
            {"plate": {"market": 11, "code": "LIST20052"}, "name": "Semiconductors", "plateType": 1}
        ]}]}));
        assert_eq!(p[0], json!({"id": "11:LIST20052", "name": "Semiconductors", "kind": "industry"}));
        assert_eq!(plate_security("11:LIST20052"), Some(Security { market: 11, code: "LIST20052".into() }));
        let row = member_row(&json!({"basic": {"security": {"market": 11, "code": "LAES"}, "curPrice": 3.01, "lastClosePrice": 2.22, "volume": "92810000", "turnover": 240.6e6}}), "SEALSQ Corp").unwrap();
        assert_eq!(row["ticker"], "US:LAES");
        assert!((row["changePercent"].as_f64().unwrap() - 35.585).abs() < 0.01);
    }
}
