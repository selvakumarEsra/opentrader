/*
 * Realtime subscription commands — Feature 9.
 *
 * Both commands push messages onto the live-data task's mpsc channel (the
 * `WsHandle` the active provider spawned into app state); the task diffs against
 * its previous state to emit the minimal subscribe / unsubscribe frames. The
 * frontend just declares its desired state — which provider/transport backs the
 * handle (REST poll vs WebSocket) is invisible here. The symbol clean-up is
 * shared with the web server (`opentrader_core::commands`).
 */
use crate::data::types::{SubscribeMsg, WsHandle};
use opentrader_core::commands as core;
use opentrader_core::data::market_stream::hub::{is_hub_symbol, HubLive};
use tauri::State;

/// The hub's symbols (specs/hub-live-stream.md REQ-HLS-001) and the gateway's: a hub symbol's live data never comes
/// from the gateway stream. A data plugin's symbols were taken out before (REQ-HLS-001.A5).
fn split(symbols: Vec<String>) -> (Vec<String>, Vec<String>) {
    symbols.into_iter().partition(|s| !is_hub_symbol(s))
}

/// One symbol slot: (the gateway's, the hub's).
fn split_one(symbol: Option<String>) -> (Option<String>, Option<String>) {
    match symbol {
        Some(s) if is_hub_symbol(&s) => (None, Some(s)),
        other => (other, None),
    }
}

async fn to_hub(hub: &HubLive, msg: SubscribeMsg) -> Result<(), String> {
    hub.tx.send(msg).await.map_err(|e| format!("hub live task dropped: {e}"))
}

/// Chart slots are owner-keyed "<window label>:<pane id>" so multi-pane
/// layouts and detached windows each hold their own charted symbol; the
/// live task unions them (see SubscriptionState). `pane` is the caller's
/// pane identity within its window.
#[tauri::command]
#[specta::specta]
pub async fn set_chart_subscription(
    app: tauri::AppHandle,
    live: State<'_, WsHandle>,
    hub: State<'_, HubLive>,
    window: tauri::Window,
    pane: String,
    symbol: Option<String>,
) -> Result<(), String> {
    let owner = core::chart_owner(window.label(), &pane);
    // A data plugin's symbol streams from its plugin; the app's own live task drops the slot.
    let symbol = if crate::plugins::data::set_chart(&app, &owner, symbol.as_deref()) { None } else { symbol };
    let (gateway, hubs) = split_one(core::live_symbol(symbol));
    to_hub(&hub, SubscribeMsg::SetChart { owner: owner.clone(), symbol: hubs }).await?;
    Ok(core::subscribe(&live, SubscribeMsg::SetChart { owner, symbol: gateway }).await?)
}

/// A pane (or a script's slot) shows `symbol` on a tick interval (None: no tick chart). A data plugin's symbol streams
/// from its plugin (`data.tick`); the app's own one from the stream's `ticks` channel, on a real-time session.
#[tauri::command]
#[specta::specta]
pub async fn watch_ticks(
    app: tauri::AppHandle,
    live: State<'_, WsHandle>,
    window: tauri::Window,
    pane: String,
    symbol: Option<String>,
) -> Result<(), String> {
    let owner = core::chart_owner(window.label(), &pane);
    let symbol = if crate::plugins::data::watch_ticks(&app, &owner, symbol.as_deref()) { None } else { symbol };
    // The hub serves no ticks (specs/hub-live-stream.md, non-goals): a hub symbol's never go to the gateway.
    let (symbol, _) = split_one(core::live_symbol(symbol));
    Ok(core::subscribe(&live, SubscribeMsg::SetTicks { owner, symbol }).await?)
}

/// A view (`key`, within its window) shows level 1 of `symbols` (none: it closed): their bid and ask stream, next to
/// the quotes a watchlist's symbols get. A data plugin's symbols stream from their plugin.
#[tauri::command]
#[specta::specta]
pub async fn set_level1_subscription(
    app: tauri::AppHandle,
    live: State<'_, WsHandle>,
    hub: State<'_, HubLive>,
    window: tauri::Window,
    key: String,
    symbols: Vec<String>,
) -> Result<(), String> {
    let owner = core::chart_owner(window.label(), &key);
    let symbols = crate::plugins::data::set_level1(&app, &owner, symbols);
    // A hub symbol's level 1: the hub task reads its quote when the view opens and at each poll, or streams it
    // (specs/india-hub-market.md REQ-INHUB-008, specs/hub-live-stream.md).
    let (gateway, hubs) = split(core::live_symbols(symbols));
    to_hub(&hub, SubscribeMsg::SetLevel1 { owner: owner.clone(), symbols: hubs }).await?;
    Ok(core::subscribe(&live, SubscribeMsg::SetLevel1 { owner, symbols: gateway }).await?)
}

/// Watchlist contributions are keyed by the calling window's label — every
/// window declares its own union and the live task merges them, so a second
/// window can no longer clobber the first's subscription.
#[tauri::command]
#[specta::specta]
pub async fn set_watchlist_subscription(
    app: tauri::AppHandle,
    live: State<'_, WsHandle>,
    hub: State<'_, HubLive>,
    window: tauri::Window,
    symbols: Vec<String>,
) -> Result<(), String> {
    let owner = window.label().to_string();
    let symbols = crate::plugins::data::set_watchlist(&app, &owner, symbols);
    let (gateway, hubs) = split(core::live_symbols(symbols));
    to_hub(&hub, SubscribeMsg::SetWatchlist { owner: owner.clone(), symbols: hubs }).await?;
    Ok(core::subscribe(&live, SubscribeMsg::SetWatchlist { owner, symbols: gateway }).await?)
}

/// The subscribed account's pass (#252) from the frontend, or none (signed out,
/// free plan). `exp`: its expiry, UNIX seconds. Market calls and the stream
/// use it from now on (`data::pass`).
#[tauri::command]
#[specta::specta]
pub fn market_pass_set(pass: Option<String>, exp: Option<f64>) {
    crate::data::pass::set(pass.zip(exp).map(|(token, exp)| crate::data::pass::Pass { token, exp: exp as i64 }));
}

/// Take the account's real-time session back on this device after another one
/// took it ("signed in elsewhere"): that device goes back to delayed data.
#[tauri::command]
#[specta::specta]
pub fn market_pass_resume() {
    crate::data::pass::set_elsewhere(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-HLS-001.A1: NASDAQ:AAPL stays with the gateway, NSE:RELIANCE goes to the hub. REQ-HLS-001.A5: a symbol a
    // data plugin serves was taken out before the split, so it reaches neither.
    #[test]
    fn hub_symbols_go_to_the_hub_task_only() {
        let (gateway, hub) = split(vec!["NASDAQ:AAPL".into(), "NSE:RELIANCE".into(), "bse:reliance".into()]);
        assert_eq!(gateway, vec!["NASDAQ:AAPL"]);
        assert_eq!(hub, vec!["NSE:RELIANCE", "bse:reliance"]);
        assert_eq!(split_one(Some("NSE:RELIANCE".into())), (None, Some("NSE:RELIANCE".into())));
        assert_eq!(split_one(Some("NASDAQ:AAPL".into())), (Some("NASDAQ:AAPL".into()), None));
        // the broker plugin serves NSE:RELIANCE: `set_chart` answered true and the slot is None for both
        assert_eq!(split_one(None), (None, None));
    }
}
