//! The browser version's Indian listings against a running market data hub (the hub's deploy/tests/e2e/stack.sh,
//! seeded with RELIANCE, XYZ and the closed XYZ of 2019): the search rows (REQ-WEBB-021) and the bulk snapshots the
//! page polls (REQ-WEBB-022, src/web/hub-live.ts reads `tickers[].day`, `prev`, `minute`, `quote`). Ignored unless
//! asked for:
//!
//!   OPENTRADER_E2E_MARKET=http://127.0.0.1:25089 OPENTRADER_E2E_MARKET_TOKEN=<a token with rest:read, market IN> \
//!   cargo test -p opentrader-server india_e2e -- --ignored --nocapture
//!
//! With OPENTRADER_E2E_DATA=real the stack holds real data (the hub's dhan-batch.sh): there is no closed XYZ, so the
//! closed-listing checks are skipped and the snapshot's prices are checked against the hub's own daily bars.
use crate::hub_market::{self, Market};
use opentrader_core::data::interval::Interval;

fn lines(rows: &[opentrader_core::data::types::SymbolSearchResult]) -> Vec<String> {
    rows.iter().map(|r| format!("{}:{} {:?}", r.exchange.as_deref().unwrap_or("-"), r.ticker, r.closed)).collect()
}

fn hub() -> (String, String) {
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} is not set"));
    (var("OPENTRADER_E2E_MARKET"), var("OPENTRADER_E2E_MARKET_TOKEN"))
}

#[tokio::test]
#[ignore = "needs a running hub: OPENTRADER_E2E_MARKET, OPENTRADER_E2E_MARKET_TOKEN"]
async fn indian_listings_of_the_browser_version_against_a_running_hub() {
    let (address, token) = hub();
    let real = std::env::var("OPENTRADER_E2E_DATA").is_ok_and(|v| v == "real");
    let m = Market::new(&address, &token).unwrap();
    if !real {
        // REQ-WEBB-021.A1: the active and the closed XYZ, each its own line.
        let rows = hub_market::search_at(&address, &token, "XYZ").await.expect("the hub's search");
        let xyz: Vec<_> = rows.iter().filter(|r| r.ticker == "XYZ" && r.exchange.as_deref() == Some("NSE")).collect();
        assert!(xyz.iter().any(|r| r.closed.is_none()), "{:?}", lines(&rows));
        assert!(xyz.iter().any(|r| r.closed.as_deref() == Some("2019-03-15")), "{:?}", lines(&rows));
        // REQ-WEBB-021.A3: the closed listing's daily bars, none after its last session.
        let closed = m.route("NSE:XYZ~20190315").unwrap();
        let bars = hub_market::recent(&closed, Interval::day(), 30).await.expect("the closed listing's bars");
        assert!(!bars.is_empty() && bars.iter().all(|b| b.time < 1_552_674_600.0), "{bars:?}");
        assert!(hub_market::recent(&closed, Interval::minutes(5), 2).await.unwrap().is_empty());
    }
    let rows = hub_market::search_at(&address, &token, "NSE:RELI").await.expect("the hub's search");
    assert!(rows.iter().any(|r| r.ticker == "RELIANCE"), "{:?}", lines(&rows));
    // the chart's daily bars of an active listing
    let daily = hub_market::recent(&m.route("NSE:RELIANCE").unwrap(), Interval::day(), 30).await.expect("RELIANCE's daily bars");
    assert!(!daily.is_empty() && daily.iter().all(|b| b.close > 0.0), "{daily:?}");
    // REQ-WEBB-022.A1: the bulk snapshot the page reads (its shape, as hub-live.ts takes it).
    let url = format!("{}/market/v1/snapshot?tickers=NSE:RELIANCE,NSE:INFY", address.trim_end_matches('/'));
    let v: serde_json::Value = reqwest::Client::new().get(url).bearer_auth(&token).send().await.unwrap().json().await.unwrap();
    let rel = v["tickers"].as_array().and_then(|t| t.iter().find(|s| s["ticker"] == "NSE:RELIANCE")).unwrap_or_else(|| panic!("{v}"));
    let last = rel["day"]["c"].as_f64().filter(|c| *c > 0.0).or_else(|| rel["prev"]["c"].as_f64());
    assert!(last.is_some_and(|c| c > 0.0), "a last price: {rel}");
    assert!(rel["prev"]["c"].as_f64().is_some_and(|c| c > 0.0), "the previous close: {rel}");
    assert!(rel.get("change").is_some() && rel.get("changePct").is_some(), "{rel}");
    if real {
        // the last close the page shows is the hub's last daily bar
        let c = last.unwrap();
        assert!(daily.last().is_some_and(|b| (b.close - c).abs() < 1e-9), "snapshot {c} vs last daily bar {:?}", daily.last());
    }
    println!("india_e2e: search, closed listing and bulk snapshot shapes as the browser version reads them");
}
