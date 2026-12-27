/*
 * The commands the desktop app and the web server both answer, written once.
 * The desktop wraps each in a Tauri command (src-tauri/src/commands/), the
 * server routes `POST /api/invoke/<name>` to it (crates/server/src/invoke.rs)
 * with the argument structs of `args`, named as the bindings send them.
 *
 * `SERVED` lists those names: the desktop tests check each is a registered
 * command, the server tests that it routes exactly these.
 */
use crate::data::market_rest::economics;
use crate::data::market_rest::{fetch_theme_company, fetch_themes_index, ThemeCompany, ThemesIndex};
use crate::data::provider::capabilities::ProviderCapabilities;
use crate::data::provider::{entitlements, Provider};
use crate::data::session::SymbolSession;
use crate::data::symbol::Symbol;
use crate::data::types::{
    DividendEvent, FilingList, FilingQuery, FilingText, Fundamentals, NewsItem, RevenueBreakdown, Snapshot, SplitEvent, SubscribeMsg,
    SymbolSearchResult, TickerInfo, WsHandle,
};
use crate::error::{Error, Result};
use crate::screener::fields::{self, FieldInfo};
use crate::screener::progress::ScreenerProgress;
use crate::screener::scan::{self, ScanRequest, ScanResult};
use crate::screener::Screener;

/// The commands the web server answers (the desktop answers them too).
pub const SERVED: &[&str] = &[
    "get_daily_history",
    "get_minute_history",
    "get_second_history",
    "get_second_history_tail",
    "get_aggregates_before",
    "get_daily_history_before",
    "clear_cache",
    "set_chart_subscription",
    "set_watchlist_subscription",
    "get_ticker_info",
    "get_symbol_session",
    "get_ticker_snapshot",
    "search_tickers",
    "search_economic",
    "economic_sources",
    "economic_countries",
    "get_dividends",
    "get_splits",
    "get_latest_news",
    "get_fundamentals",
    "get_filings",
    "read_filing",
    "get_revenue_breakdown",
    "get_themes_index",
    "get_theme_company",
    "get_data_provider",
    "get_provider_capabilities",
    "server_clock",
    "screener_open",
    "screener_close",
    "screener_scan",
    "screener_fields",
    "screener_custom_fields",
    "screener_values",
    "screener_progress",
    // The hub's India market `hub:IN` only (the web server's hub_screener.rs, WEBB-DOC REQ-WEBB-023).
    "plugin_screener_markets",
    "plugin_screener_open",
    "plugin_screener_close",
    "plugin_screener_scan",
    "plugin_screener_fields",
    "plugin_screener_values",
    "plugin_screener_status",
    "plugin_screener_visible",
];

/// The arguments of the served commands as the bindings send them (camelCase).
pub mod args {
    use super::{FilingQuery, ScanRequest};
    use crate::data::interval::BarUnit;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Symbol {
        pub symbol: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Daily {
        pub symbol: String,
        pub days: u32,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Minute {
        pub symbol: String,
        pub days: u32,
        pub interval_min: u32,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Second {
        pub symbol: String,
        pub mult: u32,
        pub days: u32,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SecondTail {
        pub symbol: String,
        pub mult: u32,
        pub since_sec: f64,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AggregatesBefore {
        pub symbol: String,
        pub timespan: BarUnit,
        pub mult: u32,
        pub before_sec: f64,
        pub span_days: u32,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DailyBefore {
        pub symbol: String,
        pub before_sec: f64,
        pub span_days: u32,
        pub adjusted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ChartSubscription {
        pub pane: String,
        pub symbol: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct WatchlistSubscription {
        pub symbols: Vec<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Search {
        pub query: String,
        pub type_filter: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EconomicSearch {
        pub query: String,
        pub source: Option<String>,
        pub category: Option<String>,
        #[serde(default)]
        pub country: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct News {
        pub symbol: String,
        pub limit: u32,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Filings {
        pub symbol: String,
        #[serde(default)]
        pub query: FilingQuery,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ReadFiling {
        pub symbol: String,
        pub accn: String,
        #[serde(default)]
        pub section: Option<String>,
        #[serde(default)]
        pub offset: Option<u32>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Owner {
        pub owner: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Scan {
        pub req: ScanRequest,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CustomFields {
        pub ids: Vec<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Ticker {
        pub ticker: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Field {
        pub field: String,
    }
}

// ── Live subscriptions ──

/// "ECONOMICS:<ID>": an economic series (no live data).
fn is_economic_symbol(symbol: &str) -> bool {
    symbol.split_once(':').is_some_and(|(ex, _)| economics::is_economic(ex))
}

/// The symbol a chart streams, normalised as every [`Symbol`]; none for an
/// economic series or a closed listing (data/listings.rs).
pub fn live_symbol(symbol: Option<String>) -> Option<String> {
    symbol.map(|s| Symbol::parse(&s)).filter(|s| s.closed().is_none()).map(|s| s.to_string()).filter(|s| !is_economic_symbol(s))
}

/// The symbols a watchlist streams (see [`live_symbol`]).
pub fn live_symbols(symbols: Vec<String>) -> Vec<String> {
    symbols.into_iter().filter_map(|s| live_symbol(Some(s))).collect()
}

/// A chart's subscription owner: "<view>:<pane>", so multi-pane layouts and
/// other windows (or browser tabs) each hold their own charted symbol; the
/// live task unions them.
pub fn chart_owner(view: &str, pane: &str) -> String {
    format!("{view}:{pane}")
}

/// Hand a subscription change to the live-data task.
pub async fn subscribe(live: &WsHandle, msg: SubscribeMsg) -> Result<()> {
    live.tx.send(msg).await.map_err(|e| Error::upstream(format!("realtime task dropped: {e}")))
}

// ── Reference ──

pub async fn ticker_info(provider: &Provider, symbol: &str) -> Result<TickerInfo> {
    Ok(provider.ticker_info(&Symbol::parse(symbol)).await?)
}

pub async fn symbol_session(provider: &Provider, symbol: &str) -> Result<SymbolSession> {
    Ok(provider.symbol_session(&Symbol::parse(symbol)).await?)
}

pub async fn ticker_snapshot(provider: &Provider, symbol: &str) -> Result<Snapshot> {
    Ok(provider.ticker_snapshot(&Symbol::parse(symbol)).await?)
}

pub async fn search_tickers(provider: &Provider, query: &str, type_filter: Option<&str>) -> Result<Vec<SymbolSearchResult>> {
    Ok(provider.search(query.trim(), type_filter).await?)
}

pub fn search_economic(query: &str, source: Option<&str>, category: Option<&str>, country: Option<&str>) -> Vec<SymbolSearchResult> {
    economics::search_filtered(query.trim(), &economics::Filter { source, category, country })
}

pub fn economic_sources() -> Vec<String> {
    economics::sources()
}

pub fn economic_countries() -> Vec<economics::EconomicCountry> {
    economics::countries()
}

// ── Chart events ──

pub async fn dividends(provider: &Provider, symbol: &str) -> Result<Vec<DividendEvent>> {
    Ok(provider.dividends(&Symbol::parse(symbol)).await?)
}

pub async fn splits(provider: &Provider, symbol: &str) -> Result<Vec<SplitEvent>> {
    Ok(provider.splits(&Symbol::parse(symbol)).await?)
}

/// Markers are decorative: a failed lookup is an empty list.
pub async fn latest_news(provider: &Provider, symbol: &str, limit: u32) -> Vec<NewsItem> {
    provider.latest_news(&Symbol::parse(symbol), limit.clamp(1, 50)).await
}

pub async fn fundamentals(provider: &Provider, symbol: &str) -> Result<Fundamentals> {
    Ok((*provider.fundamentals(&Symbol::parse(symbol)).await?).clone())
}

pub async fn filings(provider: &Provider, symbol: &str, query: &FilingQuery) -> Result<FilingList> {
    Ok(provider.filings(&Symbol::parse(symbol), query).await?)
}

pub async fn read_filing(provider: &Provider, symbol: &str, accn: &str, section: Option<&str>, offset: Option<u32>) -> Result<FilingText> {
    Ok(provider.filing_text(&Symbol::parse(symbol), accn, section, offset.unwrap_or(0)).await?)
}

pub async fn revenue_breakdown(provider: &Provider, symbol: &str) -> Result<RevenueBreakdown> {
    Ok(provider.revenue_breakdown(&Symbol::parse(symbol)).await?)
}

// ── Themes ──

/// The tree of business groups, the price themes and every company's weights
/// (the Themes screen). The gateway's own data, whatever feeds the charts.
pub async fn themes_index() -> Result<ThemesIndex> {
    Ok(ThemesIndex::clone(&*fetch_themes_index().await?))
}

/// One company of the themes: `ticker` as the index spells it.
pub async fn theme_company(ticker: &str) -> Result<ThemeCompany> {
    Ok(fetch_theme_company(ticker.trim()).await?)
}

// ── Provider ──

pub fn data_provider(provider: &Provider) -> String {
    provider.name().to_string()
}

pub fn provider_capabilities(provider: &Provider) -> ProviderCapabilities {
    entitlements::full_capabilities(provider)
}

/// The server clock (#422): the window measures its own offset from `now` and the round trip.
pub fn server_clock() -> crate::clock::Reading {
    crate::clock::reading()
}

// ── Screener ──

pub fn screener_scan(screener: &Screener, req: &ScanRequest) -> Result<ScanResult> {
    // The BL/BR Trend is seeded only while a screen shows, filters or sorts on it (specs/blbr.md REQ-BLBR-010).
    let trend = |f: &str| f.starts_with("blbr.");
    if req.columns.iter().any(|c| trend(c))
        || req.filter.iter().any(|c| trend(&c.left))
        || req.sort.as_ref().is_some_and(|s| trend(&s.sort_by))
    {
        screener.want_trend();
        // The stocks to seed: the rows the screen's other filters match, largest first (once a minute).
        if screener.trend_universe_due() {
            let all = ScanRequest {
                columns: Vec::new(),
                filter: req.filter.iter().filter(|c| !trend(&c.left)).cloned().collect(),
                sort: Some(scan::SortSpec { sort_by: "market_cap_basic".into(), sort_order: scan::SortOrder::Desc }),
                range: (0, u32::MAX),
                tickers: req.tickers.clone(),
            };
            if let Ok(r) = scan::run(&screener.table(), &all) {
                if !r.rows.is_empty() {
                    screener.set_trend_universe(r.rows.into_iter().map(|r| r.s).collect());
                }
            }
        }
    }
    scan::run(&screener.table(), req)
}

pub fn screener_fields(screener: &Screener) -> Vec<FieldInfo> {
    fields::catalog(&screener.table())
}

pub fn screener_values(screener: &Screener, field: &str) -> Result<Vec<String>> {
    fields::text_values(&screener.table(), field)
}

pub fn screener_progress(screener: &Screener) -> ScreenerProgress {
    screener.progress()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn economic_series_and_case_are_handled_before_the_live_task() {
        assert_eq!(live_symbol(Some("nasdaq:aapl".into())).as_deref(), Some("NASDAQ:AAPL"));
        assert_eq!(live_symbol(Some(" nasdaq:aapl ".into())).as_deref(), Some("NASDAQ:AAPL"));
        assert_eq!(live_symbol(Some("ECONOMICS:UNRATE".into())), None);
        assert_eq!(live_symbols(vec!["spy".into(), "ECONOMICS:GDP".into()]), vec!["SPY".to_string()]);
        assert_eq!(chart_owner("main", "0"), "main:0");
    }

    #[test]
    fn a_timespan_that_is_not_a_unit_is_refused_when_read() {
        let a = r#"{"symbol":"SPY","timespan":"weird","mult":1,"beforeSec":0,"spanDays":1,"adjusted":true}"#;
        assert!(serde_json::from_str::<args::AggregatesBefore>(a).is_err());
        let a = a.replace("weird", "second");
        assert!(serde_json::from_str::<args::AggregatesBefore>(&a).is_ok());
    }

    #[test]
    fn served_names_are_unique() {
        let mut names = SERVED.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SERVED.len());
    }
}
