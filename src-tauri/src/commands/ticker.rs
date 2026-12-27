/*
 * Ticker reference + snapshot commands — back the WatchlistDetail panel and
 * the symbol search. The bodies are shared with the web server
 * (`opentrader_core::commands`); the returned shapes are vendor-neutral.
 */
use crate::data::provider::Provider;
use crate::data::session::SymbolSession;
use crate::data::types::{Snapshot, SymbolSearchResult, TickerInfo};
use crate::hub_market as hub;
use crate::plugins::data as plugin;
use opentrader_core::commands as core;
use tauri::{AppHandle, State};

#[tauri::command]
#[specta::specta]
pub async fn get_ticker_info(app: AppHandle, provider: State<'_, Provider>, symbol: String) -> Result<TickerInfo, String> {
    // A data plugin's symbol (plugins/data.rs), here and in the commands below.
    if let Some(r) = plugin::route(&app, &symbol) {
        if let Some(done) = hub::plugin_answer(plugin::ticker_info(&app, &r), hub::route(&app, &symbol).is_some()).await {
            return done;
        }
    }
    // An Indian symbol of the owner's hub, when no plugin serves it (specs/india-hub-market.md), here and below.
    if let Some(h) = hub::route(&app, &symbol) {
        return hub::ticker_info(&h).await;
    }
    plugin::refuse_idle(&app, &symbol)?;
    Ok(core::ticker_info(&provider, &symbol).await?)
}

/// Trading sessions of a symbol (time zone, regular / extended hours,
/// holidays) — read before its first bars, so every session-dependent view
/// follows the symbol's own market.
#[tauri::command]
#[specta::specta]
pub async fn get_symbol_session(app: AppHandle, provider: State<'_, Provider>, symbol: String) -> Result<SymbolSession, String> {
    // The chart reads the session before its bars: a plugin that cannot answer must not hold it (REQ-INHUB-015).
    if let Some(r) = plugin::route(&app, &symbol) {
        if let Some(done) = hub::plugin_answer(plugin::session(&app, &r), hub::route(&app, &symbol).is_some()).await {
            return done;
        }
    }
    if let Some(h) = hub::route(&app, &symbol) {
        return Ok(hub::session(&h).await);
    }
    plugin::refuse_idle(&app, &symbol)?;
    Ok(core::symbol_session(&provider, &symbol).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_ticker_snapshot(app: AppHandle, provider: State<'_, Provider>, symbol: String) -> Result<Snapshot, String> {
    if let Some(r) = plugin::route(&app, &symbol) {
        if let Some(done) = hub::plugin_snapshot_first(plugin::snapshot(&app, &r), hub::route(&app, &symbol).is_some()).await {
            return done;
        }
    }
    if let Some(h) = hub::route(&app, &symbol) {
        return hub::snapshot(&h).await;
    }
    plugin::refuse_idle(&app, &symbol)?;
    Ok(core::ticker_snapshot(&provider, &symbol).await?)
}

/// Symbol-search typeahead over the provider's reference universe. `type_filter`
/// is an optional security type (e.g. "etf") from the dialog's Type chip.
#[tauri::command]
#[specta::specta]
pub async fn search_tickers(
    app: AppHandle,
    provider: State<'_, Provider>,
    query: String,
    type_filter: Option<String>,
) -> Result<Vec<SymbolSearchResult>, String> {
    // The data plugins' and the hub's symbols too, unless a security type is chosen (theirs have none).
    if type_filter.is_some() {
        return Ok(core::search_tickers(&provider, &query, type_filter.as_deref()).await?);
    }
    // And the owner's hub's Indian listings while it is set (specs/india-hub-market.md REQ-INHUB-005).
    let (own, mut plugins, india) =
        tokio::join!(core::search_tickers(&provider, &query, None), plugin::search(&app, &query), hub::search(&app, &query));
    plugins.extend(india);
    match own {
        Ok(mut rows) => {
            rows.extend(plugins);
            Ok(rows)
        }
        Err(_) if !plugins.is_empty() => Ok(plugins),
        Err(e) => Err(e.into()),
    }
}

/// Economy tab of the symbol search: the series matching `query` (the most
/// popular for an empty query) within a source agency, a category and / or an economy.
#[tauri::command]
#[specta::specta]
pub async fn search_economic(
    query: String,
    source: Option<String>,
    category: Option<String>,
    country: Option<String>,
) -> Result<Vec<SymbolSearchResult>, String> {
    Ok(core::search_economic(&query, source.as_deref(), category.as_deref(), country.as_deref()))
}

/// The economies of the economic series catalog (the country panel).
#[tauri::command]
#[specta::specta]
pub async fn economic_countries() -> Result<Vec<opentrader_core::data::market_rest::economics::EconomicCountry>, String> {
    Ok(core::economic_countries())
}

/// The source agencies of the economic series catalog, most series first.
#[tauri::command]
#[specta::specta]
pub async fn economic_sources() -> Result<Vec<String>, String> {
    Ok(core::economic_sources())
}
