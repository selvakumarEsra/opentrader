/*
 * US listings through the real OpenTrader gateway, end to end, with a token given at run time (never compiled in).
 *
 *   OT_GATEWAY_TOKEN=<token> cargo test -p opentrader-core --lib gateway_us_e2e -- --ignored --nocapture
 *
 * The token goes in `OT_GATEWAY_TOKEN`, not `OPENTRADER_GATEWAY_TOKEN`: cargo would compile that one into the test
 * binary (build.rs, `option_env!`). The test hands it to this process's `OPENTRADER_GATEWAY_TOKEN` at run time, before
 * any gateway call, and keeps its cache in a temporary folder (not the app's). Without the variable it says so and
 * passes. Checks the gateway's US answers the desktop app and the web server use (specs/web-build.md WEBB-DOC: US
 * listings stay the gateway's): search, ticker details, daily, minute and hourly bars, the snapshot and the last
 * quote, and the market stream's level 1 quote and bar channels for AAPL, with no TRADES (`trade:`) channel
 * (specs/upstream-sync.md REQ-UPS-015).
 */
use crate::data::{gateway, market_rest, market_stream};
use chrono::{Duration, Utc};

const TICKER: &str = "AAPL";

#[tokio::test]
#[ignore = "hits the real gateway with OT_GATEWAY_TOKEN; run explicitly"]
async fn us_listings_through_the_real_gateway() {
    let Some(token) = std::env::var("OT_GATEWAY_TOKEN").ok().filter(|t| !t.trim().is_empty()) else {
        eprintln!("OT_GATEWAY_TOKEN not set: skipped");
        return;
    };
    let cache = std::env::temp_dir().join(format!("ot-gateway-us-e2e-{}", std::process::id()));
    std::env::set_var("OPENTRADER_CACHE_DIR", &cache);
    std::env::set_var("OPENTRADER_GATEWAY_TOKEN", token);
    std::env::remove_var("OT_GATEWAY_TOKEN");
    assert!(gateway::token().is_some(), "{}", gateway::NO_TOKEN);

    let hits = market_rest::search_tickers(TICKER, None).await.expect("search");
    assert!(hits.iter().any(|h| h.ticker == TICKER), "search {TICKER}: {:?}", hits.iter().take(5).map(|h| &h.ticker).collect::<Vec<_>>());
    eprintln!("search: {} hits", hits.len());

    let info = market_rest::fetch_ticker_info(TICKER).await.expect("ticker details");
    assert_eq!(info.ticker, TICKER);
    assert!(info.name.as_deref().is_some_and(|n| n.to_lowercase().contains("apple")), "{:?}", info.name);
    eprintln!("details: {:?} {:?}", info.name, info.exchange);

    let to = Utc::now().date_naive();
    let daily = market_rest::fetch_daily_aggs(TICKER, to - Duration::days(30), to, true).await.expect("daily bars");
    assert!(daily.len() >= 10, "daily bars: {}", daily.len());
    for mult in [1, 5, 60] {
        let bars = market_rest::fetch_minute_aggs(TICKER, mult, to - Duration::days(7), to, true).await.expect("minute bars");
        assert!(!bars.is_empty(), "{mult}-minute bars: none");
        assert!(bars.windows(2).all(|w| w[0].time < w[1].time), "{mult}-minute bars out of order");
        eprintln!("{mult}-minute bars: {}", bars.len());
    }

    let snap = market_rest::fetch_ticker_snapshot(TICKER).await.expect("snapshot");
    assert!(snap.last > 0.0, "snapshot last: {}", snap.last);
    let quote = market_rest::fetch_quote(TICKER).await.expect("quote");
    eprintln!("snapshot last {} / quote {:?}", snap.last, quote.as_ref().map(|q| (q.bid, q.ask)));

    // The stream: level 1 quotes and bars granted; no TRADES channel asked for (REQ-UPS-015).
    let channels: Vec<String> = ["quote:", "bar1m:"].iter().map(|p| format!("{p}{TICKER}")).collect();
    assert!(!channels.iter().any(|c| c.starts_with("trade:")));
    let granted = market_stream::probe_channels(&channels).await.expect("stream");
    eprintln!("stream: {channels:?} granted {granted:?}");
    assert_eq!(granted, [true, true], "{channels:?}");

    let _ = std::fs::remove_dir_all(cache);
}
