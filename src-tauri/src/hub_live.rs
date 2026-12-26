/*
 * The desktop's side of the hub's live data (specs/hub-live-stream.md, HLS-DOC): the hub task of
 * `opentrader_core::data::market_stream::hub`, given the hub's address, the token of the hub session (or, only while
 * signed out, the pasted one; hub_session.rs) and the hub's snapshots (hub_market.rs). The connection runs here, in
 * Rust: the token never reaches the webview, and no CORS is needed.
 *
 * The realtime commands (commands/realtime.rs) send the hub's symbols here and the others to the gateway's task, so a
 * hub symbol's live data never comes from the gateway stream (REQ-HLS-001).
 */
use futures_util::future::BoxFuture;
use opentrader_core::data::market_stream::hub::{self, HubConfig, HubLive, HubSnap, HubSource, HubTier};
use opentrader_core::data::types::ChartQuote;
use opentrader_core::host::HostRef;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

static APP: OnceLock<AppHandle> = OnceLock::new();
static CONFIG: OnceLock<watch::Sender<HubConfig>> = OnceLock::new();

fn config_tx() -> &'static watch::Sender<HubConfig> {
    CONFIG.get_or_init(|| watch::channel(HubConfig::default()).0)
}

/// At start: the hub task, in app state for the realtime commands.
pub fn init(app: &AppHandle, host: HostRef) {
    let _ = APP.set(app.clone());
    let live = hub::spawn_hub(host, Arc::new(Desktop), hub::TIMING);
    app.manage(live);
    changed();
}

/// The hub's address, token or session may have changed: the task reads its config again. A new token (another
/// account, a pasted one saved, new scopes) is a new epoch: one the hub refused is tried again. The same one (a
/// window telling the address at its start) changes nothing, so the open session stays.
pub fn changed() {
    let Some(app) = APP.get().cloned() else { return };
    tauri::async_runtime::spawn(async move {
        let configured = crate::hub_market::configured_hub(&app);
        let view = crate::hub_session::hub_session_get();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&configured, view.signed_in, &view.email, &view.scopes).hash(&mut h);
        let print = h.finish();
        let next = config_of(configured, |a| crate::hub_session::signed_in_to(a).then(|| crate::hub_session::has_scope(a, "stream:rt")));
        config_tx().send_if_modified(|c| {
            let mut last = PRINT.lock().unwrap_or_else(|e| e.into_inner());
            if *last == Some(print) {
                return false;
            }
            *last = Some(print);
            *c = HubConfig { epoch: c.epoch + 1, ..next };
            true
        });
    });
}

/// What the current config was made of (address, token, account, scopes), hashed.
static PRINT: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// The task's config from the hub's address and pasted token (`hub_market::configured_hub`): a signed-in session's
/// scopes say whether it holds `stream:rt` (REQ-HSI-006.A3); a pasted token's are not known, so it is tried once.
fn config_of(configured: Option<(String, String)>, session_rt: impl Fn(&str) -> Option<bool>) -> HubConfig {
    match configured {
        None => HubConfig::default(),
        Some((address, _)) => {
            let stream_rt = session_rt(&address);
            HubConfig { address: Some(address), stream_rt, epoch: 0 }
        }
    }
}

struct Desktop;

impl HubSource for Desktop {
    fn config(&self) -> watch::Receiver<HubConfig> {
        config_tx().subscribe()
    }

    fn token(&self, address: &str) -> BoxFuture<'static, Option<String>> {
        let (address, app) = (address.to_string(), APP.get().cloned());
        Box::pin(async move {
            let pasted = app.as_ref().and_then(crate::hub_market::configured_hub).map(|(_, t)| t);
            crate::hub_session::bearer(&address, pasted.as_deref()).await
        })
    }

    fn snapshots(&self, tickers: Vec<String>) -> BoxFuture<'static, Result<Vec<HubSnap>, String>> {
        let app = APP.get().cloned();
        Box::pin(async move {
            let (address, pasted) = app.as_ref().and_then(crate::hub_market::configured_hub).ok_or("hub not configured")?;
            crate::hub_market::live_snapshots(&address, &pasted, &tickers).await
        })
    }

    fn quote(&self, ticker: String) -> BoxFuture<'static, Result<ChartQuote, String>> {
        let app = APP.get().cloned();
        Box::pin(async move {
            let app = app.ok_or("hub not configured")?;
            let r = crate::hub_market::route(&app, &ticker).ok_or("hub not configured")?;
            crate::hub_market::quote(&r).await
        })
    }
}

/// The hub tier now, which a window reads when it starts and then follows by `hub-live-tier` (REQ-HLS-005.A1).
#[tauri::command]
#[specta::specta]
pub fn hub_live_tier(live: tauri::State<'_, HubLive>) -> HubTier {
    *live.tier.borrow()
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-HSI-006.A3 (the stream half): the session's stream:rt decides; a pasted token is tried; no hub, no stream.
    #[test]
    fn the_stream_follows_the_session_scopes() {
        let hub = || Some(("https://hub.example".to_string(), String::new()));
        assert_eq!(config_of(hub(), |_| Some(true)).stream_rt, Some(true));
        assert_eq!(config_of(hub(), |_| Some(false)).stream_rt, Some(false));
        let pasted = config_of(Some(("https://hub.example".into(), "mdh_x".into())), |_| None);
        assert_eq!((pasted.address.as_deref(), pasted.stream_rt), (Some("https://hub.example"), None));
        assert_eq!(config_of(None, |_| Some(true)), HubConfig::default());
    }
}
