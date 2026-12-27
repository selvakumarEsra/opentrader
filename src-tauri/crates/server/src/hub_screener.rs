/*
 * The Stock Screener's India market of the owner's market data hub (`hub:IN`) in the browser version (WEBB-DOC
 * REQ-WEBB-023, the desktop app's src-tauri/src/hub_screener.rs and plugins/screener.rs, specs/india-hub-market.md
 * REQ-INHUB-012..014).
 *
 * The hub's India screener state (`GET <hub>/v1/screener/india/state`) is kept per hub account: the signed-in
 * visitor's (read with that visitor's token), or the server's own hub token's. A copy is read again when a panel opens
 * or scans and it is older than `RECHECK`, sending its ETag (`If-None-Match`): a 304 keeps it. 403
 * `market_not_allowed` stops the reads of that account; 503 `not_ready` waits its `Retry-After`.
 *
 * The rows a tab's panels show are live: while the tab holds a panel on `hub:IN`, its task reads the hub's bulk
 * snapshots of those rows only, every `POLL`, with the tab's token, and tells that tab (`plugin-screener-update`).
 * Hub tokens are only sent to the hub, never in an answer or a log line.
 */
use crate::hub_market;
use crate::AppState;
use axum::http::HeaderMap;
use chrono::NaiveDate;
use opentrader_core::data::market_rest::MarketRow;
use opentrader_core::host::Host;
use opentrader_core::screener::india::{self, Holidays};
use opentrader_core::screener::state::StateFile;
use opentrader_core::screener::table::Table;
use opentrader_core::sync::LockExt;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MARKET_KEY: &str = "hub:IN";
/// How old a copy may be before its next use reads it again.
const RECHECK: Duration = Duration::from_secs(15 * 60);
/// A 503 without a usable `Retry-After`.
const NOT_READY_RETRY: Duration = Duration::from_secs(60);
/// How often the shown rows are read.
pub const POLL: Duration = Duration::from_secs(10);
/// Shown rows of one tab read at most (two bulk requests).
pub const VISIBLE_MAX: usize = 2 * opentrader_core::data::market_stream::hub::SNAPSHOT_BATCH;
/// Hub accounts whose copy is kept (the oldest read goes first).
const MAX_COPIES: usize = 64;
/// A calendar that failed is not asked again before this.
const CALENDAR_RETRY: Duration = Duration::from_secs(300);

static CLIENT: opentrader_core::net::SharedClient =
    opentrader_core::net::SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(120)));

/// Whose hub answers a visitor's India market: the account the copy is kept under, the hub and the token.
#[derive(Clone)]
pub struct Who {
    pub account: String,
    pub address: String,
    token: String,
}

impl std::fmt::Debug for Who {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Who").field("account", &self.account).finish_non_exhaustive()
    }
}

/// The signed-in visitor with that visitor's hub token; else the server's own hub token; None when neither is had.
pub async fn who(state: &AppState, headers: &HeaderMap) -> Option<Who> {
    if let Some(h) = &state.hub {
        if let Some(s) = h.session(headers) {
            if let Some(token) = h.bearer(headers).await {
                return Some(Who { account: format!("user:{}", s.account()), address: h.hub_url().trim_end_matches('/').to_string(), token });
            }
        }
    }
    state.market.as_ref().map(|m| Who { account: "server".into(), address: m.address().to_string(), token: m.token().to_string() })
}

/// One account's copy of the state.
#[derive(Default)]
struct Copy {
    state: Option<Arc<StateFile>>,
    etag: Option<String>,
    /// When the copy was last read or confirmed (304).
    checked: Option<Instant>,
    /// 403 `market_not_allowed`: never asked again for this account (until the server restarts).
    blocked: bool,
    /// 503 `not_ready`: not asked before then.
    retry_at: Option<Instant>,
    version: u32,
}

/// What a check did.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Updated,
    Unchanged,
    /// The copy is recent enough, or the account is refused or waiting: nothing asked.
    Skipped,
    NotAllowed,
    NotReady(Duration),
    Failed(String),
}

/// A tab's panels on `hub:IN`, the rows they show and those rows' live bars.
#[derive(Default)]
struct TabRows {
    /// The request headers of the tab's last open (its session cookie): the polls read its token with them.
    headers: HeaderMap,
    owners: HashSet<String>,
    visible: BTreeMap<String, Vec<String>>,
    live: HashMap<String, MarketRow>,
    version: u32,
    dirty: bool,
    polling: bool,
}

impl TabRows {
    /// The rows the panels show, each once, at most `VISIBLE_MAX`.
    fn shown(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.visible.values().flatten().filter(|t| seen.insert(t.as_str())).take(VISIBLE_MAX).cloned().collect()
    }

    /// A poll's rows: the shown rows' bars replace theirs, the rows no longer shown go.
    fn polled(&mut self, rows: Vec<MarketRow>) {
        let shown: HashSet<String> = self.shown().into_iter().collect();
        self.live.retain(|t, _| shown.contains(t));
        for r in rows.into_iter().filter(|r| shown.contains(&r.ticker)) {
            self.live.insert(r.ticker.clone(), r);
        }
        self.version = self.version.wrapping_add(1);
        self.dirty = true;
    }
}

/// The market as the screener's market list shows it (the desktop's `PluginMarket`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketInfo {
    pub key: &'static str,
    pub plugin: &'static str,
    pub plugin_name: &'static str,
    pub market: &'static str,
}

pub const MARKET: MarketInfo = MarketInfo { key: MARKET_KEY, plugin: "hub", plugin_name: "Market data hub", market: "IN" };

/// The market's status (the desktop's `PluginMarketStatus`): the state's rows and session.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub key: &'static str,
    pub rows: u32,
    pub currency: &'static str,
    pub updated_ms: Option<f64>,
    pub status: Option<String>,
    pub error: Option<String>,
    pub error_ms: Option<f64>,
}

#[derive(Default)]
pub struct HubScreener {
    copies: Mutex<HashMap<String, Copy>>,
    /// Held by a check while it runs: a scan arriving then waits for the copy it writes.
    checking: tokio::sync::Mutex<()>,
    tabs: Mutex<HashMap<String, TabRows>>,
    /// NSE's holidays, the India day they were read and when a read last failed.
    calendar: Mutex<(Option<NaiveDate>, Holidays, Option<Instant>)>,
    wake: tokio::sync::Notify,
}

fn india_today() -> NaiveDate {
    (chrono::Utc::now() + chrono::Duration::seconds(19_800)).date_naive()
}

#[derive(serde::Deserialize)]
struct WireError {
    #[serde(default)]
    code: String,
}

impl HubScreener {
    /// Whether the hub refused India to this account.
    pub fn blocked(&self, who: &Who) -> bool {
        self.copies.locked().get(&who.account).is_some_and(|c| c.blocked)
    }

    /// The copy held for the account, and its version.
    pub fn held(&self, who: &Who) -> Option<(Arc<StateFile>, u32)> {
        self.copies.locked().get(&who.account).and_then(|c| c.state.clone().map(|s| (s, c.version)))
    }

    /// Reads the account's state when it has no copy or it is older than `RECHECK` (with its ETag).
    pub async fn check(&self, who: &Who) -> Outcome {
        self.check_at(who, RECHECK).await
    }

    pub(crate) async fn check_at(&self, who: &Who, recheck: Duration) -> Outcome {
        let _turn = self.checking.lock().await;
        let etag = {
            let mut copies = self.copies.locked();
            if !copies.contains_key(&who.account) && copies.len() >= MAX_COPIES {
                let oldest = copies.iter().min_by_key(|(_, c)| c.checked).map(|(k, _)| k.clone());
                if let Some(k) = oldest {
                    copies.remove(&k);
                }
            }
            let c = copies.entry(who.account.clone()).or_default();
            if c.blocked || c.retry_at.is_some_and(|t| Instant::now() < t) {
                return Outcome::Skipped;
            }
            if c.state.is_some() && c.checked.is_some_and(|t| t.elapsed() < recheck) {
                return Outcome::Skipped;
            }
            c.etag.clone().filter(|_| c.state.is_some())
        };
        let mut req = CLIENT.get().get(format!("{}/v1/screener/india/state", who.address)).bearer_auth(&who.token);
        if let Some(e) = &etag {
            req = req.header(reqwest::header::IF_NONE_MATCH, e);
        }
        let Ok(resp) = req.send().await else { return Outcome::Failed("India screener state: hub not reachable".into()) };
        let status = resp.status().as_u16();
        let header = |n: reqwest::header::HeaderName| resp.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        let new_etag = header(reqwest::header::ETAG);
        let retry_after = header(reqwest::header::RETRY_AFTER).and_then(|v| v.trim().parse::<u64>().ok());
        let update = |f: &dyn Fn(&mut Copy)| f(self.copies.locked().entry(who.account.clone()).or_default());
        match status {
            304 => {
                update(&|c| c.checked = Some(Instant::now()));
                Outcome::Unchanged
            }
            200 => {
                let Ok(body) = resp.bytes().await else { return Outcome::Failed("India screener state: hub not reachable".into()) };
                let state: StateFile = match serde_json::from_slice(&body) {
                    Ok(s) => s,
                    Err(e) => return Outcome::Failed(format!("India screener state: unreadable hub answer: {e}")),
                };
                if let Err(e) = state.check() {
                    return Outcome::Failed(format!("India screener state: {e}"));
                }
                // REITs and InvITs are one Instrument choice (specs/screener-plugin-markets.md REQ-SCREEN-MKT-010).
                let state = india::with_listings(&Arc::new(state), &[]);
                update(&|c| {
                    c.state = Some(state.clone());
                    c.etag = new_etag.clone();
                    c.checked = Some(Instant::now());
                    c.version = c.version.wrapping_add(1);
                });
                Outcome::Updated
            }
            403 | 503 => {
                let code = resp.bytes().await.ok().and_then(|b| serde_json::from_slice::<WireError>(&b).ok()).map(|e| e.code).unwrap_or_default();
                if status == 403 && code == "market_not_allowed" {
                    update(&|c| {
                        c.blocked = true;
                        c.state = None;
                    });
                    Outcome::NotAllowed
                } else if status == 503 {
                    let wait = retry_after.map_or(NOT_READY_RETRY, Duration::from_secs);
                    update(&|c| c.retry_at = Some(Instant::now() + wait));
                    Outcome::NotReady(wait)
                } else {
                    Outcome::Failed(format!("India screener state: hub answered HTTP {status}"))
                }
            }
            _ => Outcome::Failed(format!("India screener state: hub answered HTTP {status}")),
        }
    }

    /// The rows of a few `tickers` alone (`?tickers=`, REQ-INHUB-014): a watchlist's while the account has no copy.
    pub async fn subset(&self, who: &Who, tickers: &[String]) -> Result<StateFile, String> {
        let list: Vec<&str> = tickers.iter().map(String::as_str).filter(|t| hub_market::is_indian(t)).take(500).collect();
        if list.is_empty() {
            return Err("no Indian symbol".into());
        }
        let resp = CLIENT
            .get()
            .get(format!("{}/v1/screener/india/state", who.address))
            .query(&[("tickers", list.join(","))])
            .bearer_auth(&who.token)
            .send()
            .await
            .map_err(|_| "India screener state: hub not reachable".to_string())?;
        if !resp.status().is_success() {
            return Err(format!("India screener state: hub answered HTTP {}", resp.status().as_u16()));
        }
        let body = resp.bytes().await.map_err(|_| "India screener state: hub not reachable".to_string())?;
        let state: StateFile = serde_json::from_slice(&body).map_err(|e| format!("India screener state: {e}"))?;
        state.check().map_err(|e| format!("India screener state: {e}"))?;
        Ok(state)
    }

    /// NSE's holidays of the hub's calendar, read once an India day (a failure keeps the last ones for a while).
    pub async fn refresh_calendar(&self, who: &Who) {
        let today = india_today();
        {
            let c = self.calendar.locked();
            if c.0 == Some(today) || c.2.is_some_and(|t| t.elapsed() < CALENDAR_RETRY) {
                return;
            }
        }
        match hub_market::nse_holidays(&who.address, &who.token).await {
            Ok(days) => *self.calendar.locked() = (Some(today), days, None),
            Err(e) => {
                eprintln!("[screener] {e}");
                self.calendar.locked().2 = Some(Instant::now());
            }
        }
    }

    fn holidays(&self) -> Holidays {
        self.calendar.locked().1.clone()
    }

    /// The table of `who`'s copy, the rows `client`'s panels show with their live bar.
    pub fn table(&self, who: &Who, client: &str) -> Arc<Table> {
        let Some((state, version)) = self.held(who) else { return Arc::new(Table::empty()) };
        let (live, live_version) = {
            let tabs = self.tabs.locked();
            match tabs.get(client) {
                Some(t) => (t.live.iter().map(|(k, r)| (k.clone(), MarketRow { ticker: r.ticker.clone(), ..*r })).collect(), t.version),
                None => (HashMap::new(), 0),
            }
        };
        Arc::new(india::build_with(
            version.wrapping_add(live_version),
            state,
            &live,
            opentrader_core::clock::utc_for(opentrader_core::clock::Market::India),
            &self.holidays(),
        ))
    }

    /// The table of a few tickers' rows (no copy held).
    pub fn subset_table(&self, state: StateFile) -> Table {
        india::build_with(0, Arc::new(state), &HashMap::new(), opentrader_core::clock::utc_for(opentrader_core::clock::Market::India), &self.holidays())
    }

    /// The market's status for `who`.
    pub fn status(&self, who: Option<&Who>) -> Status {
        let held = who.and_then(|w| self.held(w));
        Status {
            key: MARKET_KEY,
            rows: held.as_ref().map_or(0, |(s, _)| s.tickers.len() as u32),
            currency: "INR",
            updated_ms: held.map(|(s, _)| india::ist_midnight_ms(s.asof) + 15.5 * 3_600_000.0),
            status: None,
            error: None,
            error_ms: None,
        }
    }

    /// Tabs with a panel on the market (their tasks run).
    #[cfg(test)]
    pub(crate) fn tabs_open(&self) -> usize {
        self.tabs.locked().len()
    }

    /// A panel of `client` opened on the market (`owner` already prefixed with the client); true when its task must
    /// start.
    pub fn open(&self, client: &str, owner: String, headers: &HeaderMap) -> bool {
        let mut tabs = self.tabs.locked();
        let t = tabs.entry(client.to_string()).or_default();
        t.owners.insert(owner);
        t.headers = session_headers(headers);
        !std::mem::replace(&mut t.polling, true)
    }

    pub fn close(&self, client: &str, owner: &str) {
        if let Some(t) = self.tabs.locked().get_mut(client) {
            t.owners.remove(owner);
            t.visible.remove(owner);
        }
        self.wake.notify_waiters();
    }

    /// The rows a panel shows now; ignored for a panel not open.
    pub fn visible(&self, client: &str, owner: &str, tickers: Vec<String>) {
        let mut tabs = self.tabs.locked();
        let Some(t) = tabs.get_mut(client).filter(|t| t.owners.contains(owner)) else { return };
        let list: Vec<String> = tickers.into_iter().map(|t| t.trim().to_ascii_uppercase()).filter(|t| !t.is_empty()).take(VISIBLE_MAX).collect();
        if t.visible.get(owner) != Some(&list) {
            t.visible.insert(owner.to_string(), list);
            drop(tabs);
            self.wake.notify_waiters();
        }
    }
}

/// The headers a poll needs to read the tab's hub token again: its cookie alone.
fn session_headers(headers: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    if let Some(c) = headers.get(axum::http::header::COOKIE) {
        out.insert(axum::http::header::COOKIE, c.clone());
    }
    out
}

/// A tab's task while it holds a panel on `hub:IN`: reads the shown rows' bulk snapshots every `POLL` (at once when
/// the rows change) with the tab's token, and tells the tab when they changed. Ends with the tab's last panel or its
/// event socket.
pub async fn poll(state: Arc<AppState>, client: String) {
    let s = &state.india;
    let mut last_poll: Option<Instant> = None;
    let mut last_shown: Vec<String> = Vec::new();
    loop {
        let gone = state.clients.connected(&client).is_none();
        let (shown, headers) = {
            let mut tabs = s.tabs.locked();
            let Some(t) = tabs.get_mut(&client) else { return };
            if t.owners.is_empty() || gone {
                tabs.remove(&client);
                return;
            }
            (t.shown(), t.headers.clone())
        };
        let due = shown != last_shown || last_poll.is_none_or(|t| t.elapsed() >= POLL);
        if due && !shown.is_empty() {
            if let Some(w) = who(&state, &headers).await {
                last_poll = Some(Instant::now());
                match hub_market::screener_live(&w.address, &w.token, &shown).await {
                    Ok(rows) => {
                        if let Some(t) = s.tabs.locked().get_mut(&client) {
                            t.polled(rows);
                        }
                    }
                    Err(e) => eprintln!("[screener] hub live rows: {e}"),
                }
            }
        }
        last_shown = shown;
        let version = s.tabs.locked().get_mut(&client).and_then(|t| std::mem::take(&mut t.dirty).then_some(t.version));
        if let Some(v) = version {
            state.host.emit_value_to(&client, "plugin-screener-update", serde_json::json!({ "key": MARKET_KEY, "version": v }));
        }
        let _ = tokio::time::timeout(POLL, s.wake.notified()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(t: &str, last: f64) -> MarketRow {
        MarketRow {
            ticker: t.into(),
            last,
            change: 0.0,
            change_percent: 0.0,
            open: last,
            high: last,
            low: last,
            volume: 0.0,
            prev_close: None,
            live: true,
            updated_ms: 1.0,
            ext: Default::default(),
        }
    }

    // REQ-WEBB-023.A3: at most 200 shown rows of all panels together, each once; a poll keeps the shown rows' bars only.
    #[test]
    fn shown_rows_are_capped_and_polled_rows_replace_theirs() {
        let mut t = TabRows::default();
        t.visible.insert("a".into(), (0..150).map(|i| format!("NSE:T{i}")).collect());
        t.visible.insert("b".into(), (100..250).map(|i| format!("NSE:T{i}")).collect());
        let shown = t.shown();
        assert_eq!(shown.len(), VISIBLE_MAX);
        assert_eq!(shown.iter().collect::<HashSet<_>>().len(), VISIBLE_MAX, "each row once");
        t.live.insert("NSE:GONE".into(), row("NSE:GONE", 1.0));
        t.polled(vec![row("NSE:T1", 10.0), row("NSE:OTHER", 5.0)]);
        assert_eq!(t.live.keys().collect::<Vec<_>>(), ["NSE:T1"]);
        assert!(t.dirty);
    }
}
