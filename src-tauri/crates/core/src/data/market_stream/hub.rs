/*
 * Live data of the hub's symbols (FORK specs/hub-live-stream.md, HLS-DOC): the Indian listings the owner's market
 * data hub serves (specs/india-hub-market.md REQ-INHUB-001).
 *
 * One task per app, beside the gateway's live task. With a hub token that holds `stream:rt` it keeps one session to
 * `<hub>/market/v1/stream/rt` (the hub's only stream route, market-data-hub STR-DOC) with this module's parent's
 * protocol: the token in the first `auth` message, subscribe diffing, pings, reconnects. Without `stream:rt` (or once
 * the hub refused it: `NOT_ENTITLED`, `downgraded`) it opens no stream and polls the hub's snapshots, as INHUB-DOC
 * does, until the token changes.
 *
 * Hub channels name the symbol in its full form (`trade:BSE:RELIANCE`): the same symbol trades on several Indian
 * exchanges, so a message's `ticker` maps back by that form, not by the gateway's exchange-stripped ticker.
 *
 * The token comes from the host (`HubSource`) and goes only in an `auth` message: never in a URL, a log line, an
 * event or an error text (REQ-HLS-001, REQ-INHUB-006).
 */
use super::events::{parse_minute, parse_quote, parse_trade, Pending, BAR_FLUSH};
use super::{error_text, field, messages, send_op, AuthRefused, ChartAggregate, ChartQuote, SubscribeMsg, SubscriptionState, TradeTick};
use crate::data::market_rest::Candle;
use crate::host::{event, Event, HostRef};
use anyhow::{anyhow, Context, Result};
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep_until, Instant};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::Message;

/// The exchanges the hub serves (INDIA-DOC's).
pub const HUB_EXCHANGES: [&str; 7] = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];
/// The hub's only stream route.
pub const STREAM_RT_PATH: &str = "/market/v1/stream/rt";
/// Channels a session asks for: under the hub's 500 per connection (REQ-HLS-002).
pub const MAX_CHANNELS: usize = 490;
/// Snapshots of one bulk request at most (the hub's cap).
pub const SNAPSHOT_BATCH: usize = 100;

/// Where the hub's live data stands, which the title-bar badge shows for a hub symbol (REQ-HLS-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum HubTier {
    /// The first real-time session is being made (at most `Timing::connect_wait`): no tier shown.
    Connecting,
    /// A real-time session is up.
    Realtime,
    /// No hub stream runs: the hub's snapshots are polled.
    Polled,
}

/// The hub tier changed (REQ-HLS-005): every window follows it.
#[derive(Clone, Serialize, Deserialize, specta::Type)]
#[cfg_attr(feature = "tauri", derive(tauri_specta::Event))]
pub struct HubLiveTier {
    pub tier: HubTier,
}

event!(HubLiveTier, "hub-live-tier");

/// What the host knows of the hub: its address and what the token may do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HubConfig {
    /// The checked hub address (`https://…`, or `http://` on this computer); None: no hub, or no token for it.
    pub address: Option<String>,
    /// The token holds `stream:rt` (`Some(true)`), does not (`Some(false)`), or its scopes are not known (`None`: a
    /// pasted token, tried once).
    pub stream_rt: Option<bool>,
    /// Changes when the token does (sign-in, sign-out, another account, a pasted token saved or forgotten, new
    /// scopes): a refused token is not tried again until then.
    pub epoch: u64,
}

/// One snapshot of the hub (`GET <hub>/market/v1/snapshot?tickers=`), shaped for the views.
#[derive(Clone, Debug, PartialEq)]
pub struct HubSnap {
    /// The hub's form, `NSE:NIFTY_50`.
    pub ticker: String,
    pub last: f64,
    pub change: f64,
    pub change_percent: f64,
    /// The previous session's close: a streamed trade's change is against it (REQ-HLS-003).
    pub prev_close: Option<f64>,
    pub day_high: f64,
    pub day_low: f64,
    pub volume: f64,
    /// The newest minute bar of today, when there is one.
    pub minute: Option<Candle>,
    /// The best bid and ask stored for today, a side the hub leaves empty as 0 (the page clears it).
    pub quote: Option<ChartQuote>,
}

/// What the task needs from the program: the hub's config, its token and its snapshots.
pub trait HubSource: Send + Sync + 'static {
    fn config(&self) -> watch::Receiver<HubConfig>;
    /// The token for `address` now (refreshed when due); None: none any more.
    fn token(&self, address: &str) -> BoxFuture<'static, Option<String>>;
    /// Snapshots of up to `SNAPSHOT_BATCH` hub tickers.
    fn snapshots(&self, tickers: Vec<String>) -> BoxFuture<'static, Result<Vec<HubSnap>, String>>;
    /// The level 1 quote of a hub ticker (`GET quote/{T}`, REQ-INHUB-008), an empty side as 0.
    fn quote(&self, ticker: String) -> BoxFuture<'static, Result<ChartQuote, String>>;
}

/// The spec's timings; tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub ping_every: Duration,
    /// Once the hub answered a ping, this long with no frame at all ends the session (REQ-HLS-004).
    pub silence: Duration,
    /// Connection and `auth` answer, at most.
    pub connect_wait: Duration,
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    /// Snapshot polls without a stream.
    pub poll_every: Duration,
    /// Snapshot polls beside a stream: the previous close of the trades' change.
    pub stream_poll_every: Duration,
    /// How often the session asks the host for its token, to send a renewed one on the open socket.
    pub renew_every: Duration,
}

pub const TIMING: Timing = Timing {
    ping_every: Duration::from_secs(20),
    silence: Duration::from_secs(50),
    connect_wait: Duration::from_secs(20),
    backoff_start: Duration::from_secs(1),
    backoff_max: Duration::from_secs(30),
    poll_every: Duration::from_secs(5),
    stream_poll_every: Duration::from_secs(60),
    renew_every: Duration::from_secs(30),
};

/// The hub task's handle: subscription changes in, the tier out.
pub struct HubLive {
    pub tx: mpsc::Sender<SubscribeMsg>,
    pub tier: watch::Receiver<HubTier>,
}

/// An Indian exchange's symbol, which the hub serves when no data plugin does.
pub fn is_hub_symbol(symbol: &str) -> bool {
    symbol
        .trim()
        .split_once(':')
        .is_some_and(|(e, t)| HUB_EXCHANGES.contains(&e.trim().to_ascii_uppercase().as_str()) && !t.trim().is_empty())
}

/// The hub's form of a symbol: upper case, `_` for a space (`nse:nifty 50` → `NSE:NIFTY_50`).
pub fn hub_ticker(symbol: &str) -> String {
    let (e, t) = symbol.trim().split_once(':').unwrap_or(("", symbol));
    format!("{}:{}", e.trim().to_ascii_uppercase(), t.trim().to_ascii_uppercase().replace(' ', "_"))
}

/// The stream URL of a hub address: `wss` for `https`, `ws` for an `http` address on this computer.
pub fn stream_url(address: &str) -> Option<String> {
    let a = address.trim().trim_end_matches('/');
    if let Some(rest) = a.strip_prefix("https://") {
        return Some(format!("wss://{rest}{STREAM_RT_PATH}"));
    }
    a.strip_prefix("http://").map(|rest| format!("ws://{rest}{STREAM_RT_PATH}"))
}

/// The task. `source` gives the hub; events go to `host`.
pub fn spawn_hub(host: HostRef, source: Arc<dyn HubSource>, timing: Timing) -> HubLive {
    let (tx, rx) = mpsc::channel::<SubscribeMsg>(64);
    let (tier_tx, tier) = watch::channel(HubTier::Polled);
    crate::rt::spawn(async move {
        Task::new(host, source, timing, tier_tx).run(rx).await;
    });
    HubLive { tx, tier }
}

/// The channels of a session (REQ-HLS-002): a chart's `bar1m`, `trade` and `quote`, a level 1 symbol's `quote`, a
/// watchlist's `trade`, in that order, each group sorted, at most `MAX_CHANNELS`, without the refused ones.
pub fn hub_channels(state: &SubscriptionState, refused: &HashSet<String>) -> Vec<String> {
    let sorted = |set: HashSet<String>| {
        let mut v: Vec<String> = set.iter().filter(|s| is_hub_symbol(s)).map(|s| hub_ticker(s)).collect::<HashSet<_>>().into_iter().collect();
        v.sort();
        v
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |ch: String, out: &mut Vec<String>| {
        if out.len() < MAX_CHANNELS && !refused.contains(&ch) && seen.insert(ch.clone()) {
            out.push(ch);
        }
    };
    for t in sorted(state.chart_symbols()) {
        for kind in ["bar1m", "trade", "quote"] {
            add(format!("{kind}:{t}"), &mut out);
        }
    }
    for t in sorted(state.level1_symbols()) {
        add(format!("quote:{t}"), &mut out);
    }
    for t in sorted(state.watch_union()) {
        add(format!("trade:{t}"), &mut out);
    }
    out
}

/// Something of the hub's to show.
fn has_work(state: &SubscriptionState) -> bool {
    state.all_symbols().iter().any(|s| is_hub_symbol(s))
}

/// Full names of `names` whose hub form is `ticker`.
fn named(names: HashSet<String>, ticker: &str) -> Vec<String> {
    let mut v: Vec<String> = names.into_iter().filter(|s| is_hub_symbol(s) && hub_ticker(s) == ticker).collect();
    v.sort();
    v
}

/// A trade's change against the previous close (REQ-HLS-003.A3); none while the close is not known (A5).
fn change_of(price: f64, prev: Option<f64>) -> (Option<f64>, Option<f64>) {
    match prev.filter(|p| *p > 0.0) {
        Some(p) => (Some(price - p), Some((price - p) / p * 100.0)),
        None => (None, None),
    }
}

/// A log line of the hub's live data. Nothing that holds the token reaches it (REQ-HLS-001.A4).
fn note(line: String) {
    eprintln!("[hub_stream] {line}");
    #[cfg(test)]
    tests::LOG.lock().unwrap().push(line);
}

enum Exit {
    ShuttingDown,
    /// Nothing to stream any more, or the hub's config changed: back to the gate at once.
    Idle,
    /// Closed by the hub, or silent: reconnect.
    Closed,
    /// `NOT_ENTITLED` or `downgraded`: polled until the token changes.
    Refused,
}

struct Task {
    host: HostRef,
    source: Arc<dyn HubSource>,
    timing: Timing,
    tier_tx: watch::Sender<HubTier>,
    state: SubscriptionState,
    /// Previous close per hub ticker, from the snapshots.
    prev: HashMap<String, f64>,
    /// Hub tickers polled at least once.
    polled: HashSet<String>,
    /// Hub tickers the open session sent a trade of: the snapshots no longer give their last price.
    streamed: HashSet<String>,
}

impl Task {
    fn new(host: HostRef, source: Arc<dyn HubSource>, timing: Timing, tier_tx: watch::Sender<HubTier>) -> Self {
        Task { host, source, timing, tier_tx, state: SubscriptionState::default(), prev: HashMap::new(), polled: HashSet::new(), streamed: HashSet::new() }
    }

    fn set_tier(&self, tier: HubTier) {
        if *self.tier_tx.borrow() != tier {
            self.tier_tx.send_replace(tier);
            let _ = HubLiveTier { tier }.emit(&self.host);
        }
    }

    fn apply(&mut self, msg: SubscribeMsg) {
        self.state.apply(msg);
    }

    fn hub_tickers(&self) -> HashSet<String> {
        self.state.all_symbols().iter().filter(|s| is_hub_symbol(s)).map(|s| hub_ticker(s)).collect()
    }

    async fn run(mut self, mut rx: mpsc::Receiver<SubscribeMsg>) {
        let mut cfg_rx = self.source.config();
        let mut backoff = self.timing.backoff_start;
        let mut next_try = Instant::now();
        // The config the tier was last decided for, and the epoch of a refusal.
        let mut decided_for: Option<HubConfig> = None;
        let mut refused_epoch: Option<u64> = None;
        let mut poll = tokio::time::interval(self.timing.poll_every);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let cfg = cfg_rx.borrow_and_update().clone();
            let streamable = cfg.address.is_some() && cfg.stream_rt != Some(false) && refused_epoch != Some(cfg.epoch);
            if decided_for.as_ref().is_some_and(|d| d.address != cfg.address || d.epoch != cfg.epoch || d.stream_rt != cfg.stream_rt) {
                decided_for = None;
                backoff = self.timing.backoff_start;
                next_try = Instant::now();
            }
            self.set_tier(if streamable && decided_for.is_none() { HubTier::Connecting } else { HubTier::Polled });
            if streamable && has_work(&self.state) && Instant::now() >= next_try {
                let exit = self.session(&cfg, &mut rx, &mut cfg_rx).await;
                self.streamed.clear();
                decided_for = Some(cfg.clone());
                self.set_tier(HubTier::Polled);
                match exit {
                    Ok(Exit::ShuttingDown) => return,
                    Ok(Exit::Idle) => {
                        backoff = self.timing.backoff_start;
                        continue;
                    }
                    Ok(Exit::Refused) => {
                        refused_epoch = Some(cfg.epoch);
                        // Polled from the next poll on (REQ-HLS-001.A3).
                        self.poll(true).await;
                        continue;
                    }
                    Ok(Exit::Closed) => {
                        note("closed; reconnecting".into());
                        backoff = self.timing.backoff_start;
                    }
                    Err(e) => note(format!("session error: {e:#}; reconnecting in {} ms", backoff.as_millis())),
                }
                next_try = Instant::now() + backoff;
                backoff = (backoff * 2).min(self.timing.backoff_max);
                continue;
            }
            let retry = streamable && has_work(&self.state);
            tokio::select! {
                msg = rx.recv() => {
                    let Some(msg) = msg else { return };
                    self.apply(msg);
                    while let Ok(m) = rx.try_recv() {
                        self.apply(m);
                    }
                    // A symbol not polled yet: now, so its row fills without waiting a poll.
                    if !self.hub_tickers().is_subset(&self.polled) && !(retry && decided_for.is_none()) {
                        self.poll(true).await;
                    }
                }
                _ = poll.tick() => {
                    if !(retry && decided_for.is_none()) {
                        self.poll(true).await;
                    }
                }
                r = cfg_rx.changed() => {
                    if r.is_err() {
                        return;
                    }
                }
                _ = sleep_until(next_try), if retry => {}
            }
        }
    }

    /// Polls the hub's snapshots of the subscribed hub symbols. `emit`: the views get them (no stream runs); else
    /// only the previous closes are kept, and a symbol the stream has sent no trade of yet gets its snapshot.
    async fn poll(&mut self, emit: bool) {
        let tickers: Vec<String> = {
            let mut v: Vec<String> = self.hub_tickers().into_iter().collect();
            v.sort();
            v
        };
        self.polled = tickers.iter().cloned().collect();
        self.prev.retain(|t, _| self.polled.contains(t));
        for chunk in tickers.chunks(SNAPSHOT_BATCH) {
            let snaps = match self.source.snapshots(chunk.to_vec()).await {
                Ok(s) => s,
                Err(e) => {
                    note(format!("snapshot poll failed: {e}"));
                    continue;
                }
            };
            for s in snaps {
                if let Some(p) = s.prev_close.filter(|p| *p > 0.0) {
                    self.prev.insert(s.ticker.clone(), p);
                }
                if emit || !self.streamed.contains(&s.ticker) {
                    self.emit_snapshot(&s);
                }
            }
        }
        // Level 1 views read the quote route, when they open and at each poll, while no stream runs (REQ-INHUB-008).
        if emit {
            let mut level1: Vec<String> = self.state.level1_symbols().iter().filter(|s| is_hub_symbol(s)).map(|s| hub_ticker(s)).collect();
            level1.sort();
            level1.dedup();
            for t in level1 {
                match self.source.quote(t.clone()).await {
                    Ok(q) => {
                        for symbol in named(self.state.level1_symbols(), &t) {
                            let _ = ChartQuote { symbol, ..q.clone() }.emit(&self.host);
                        }
                    }
                    Err(e) => note(format!("level 1 quote failed: {e}")),
                }
            }
        }
    }

    fn emit_snapshot(&self, s: &HubSnap) {
        let host = &self.host;
        if s.last > 0.0 {
            for symbol in named(self.state.all_symbols(), &s.ticker) {
                host.on_quote(&symbol, s.last, s.minute.as_ref());
                let _ = TradeTick {
                    symbol,
                    price: s.last,
                    change: Some(s.change),
                    change_percent: Some(s.change_percent),
                    ext_change_percent: None,
                    volume: Some(s.volume),
                    source: Some("live".into()),
                    trade_price: s.minute.as_ref().map(|m| m.close),
                    trade_time: s.minute.as_ref().map(|m| m.time),
                    trade_high: s.minute.as_ref().map(|m| m.high),
                    trade_low: s.minute.as_ref().map(|m| m.low),
                    day_high: Some(s.day_high),
                    day_low: Some(s.day_low),
                }
                .emit(host);
            }
        }
        if let Some(m) = &s.minute {
            for symbol in named(self.state.chart_symbols(), &s.ticker) {
                let _ = ChartAggregate { symbol, time: m.time, open: m.open, high: m.high, low: m.low, close: m.close, volume: m.volume, day: None }.emit(host);
            }
        }
        if let Some(q) = &s.quote {
            let level1 = self.state.level1_symbols();
            let charts: HashSet<String> = self.state.chart_symbols().into_iter().filter(|c| !level1.contains(c)).collect();
            for symbol in named(charts, &s.ticker) {
                let _ = ChartQuote { symbol, ..q.clone() }.emit(host);
            }
        }
    }

    /// One real-time session: connect, authenticate, subscribe, then relay until it ends.
    async fn session(&mut self, cfg: &HubConfig, rx: &mut mpsc::Receiver<SubscribeMsg>, cfg_rx: &mut watch::Receiver<HubConfig>) -> Result<Exit> {
        let address = cfg.address.clone().ok_or_else(|| anyhow!("no hub"))?;
        let url = stream_url(&address).ok_or_else(|| anyhow!("the hub address is not http(s)"))?;
        let Some(token) = self.source.token(&address).await else {
            return Ok(Exit::Refused);
        };
        let ws = match tokio::time::timeout(self.timing.connect_wait, connect(&url, &token)).await {
            Err(_) => return Err(anyhow!("no session after {} s", self.timing.connect_wait.as_secs())),
            Ok(Err(e)) => {
                if let Some(refused) = e.downcast_ref::<AuthRefused>() {
                    if refused.0.contains("NOT_ENTITLED") {
                        note("real-time refused (NOT_ENTITLED): polled snapshots".into());
                        return Ok(Exit::Refused);
                    }
                }
                return Err(e);
            }
            Ok(Ok(ws)) => ws,
        };
        let (mut write, mut read) = ws.split();
        note("connected + authenticated (real-time)".into());
        self.set_tier(HubTier::Realtime);
        let mut sent = token;
        let mut refused: HashSet<String> = HashSet::new();
        let mut subscribed: Vec<String> = hub_channels(&self.state, &refused);
        send_op(&mut write, "subscribe", &subscribed).await?;

        let mut pending = Pending::new(&self.host);
        let mut flush = tokio::time::interval(BAR_FLUSH);
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut ping = tokio::time::interval(self.timing.ping_every);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut renew = tokio::time::interval_at(Instant::now() + self.timing.renew_every, self.timing.renew_every);
        let mut snaps = tokio::time::interval(self.timing.stream_poll_every);
        snaps.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut answers = false;
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                _ = flush.tick(), if !pending.is_empty() => pending.flush(),
                _ = ping.tick() => write.send(Message::Ping(Vec::new())).await.context("send ping")?,
                _ = sleep_until(heard + self.timing.silence), if answers => {
                    note(format!("silent for {} s", self.timing.silence.as_secs()));
                    return Ok(Exit::Closed);
                }
                _ = renew.tick() => {
                    match self.source.token(&address).await {
                        // A renewed token: on this socket, no reconnect (REQ-HLS-004.A3).
                        Some(t) if t != sent => {
                            let auth = serde_json::json!({ "op": "auth", "token": t });
                            write.send(Message::Text(auth.to_string())).await.context("send renewal")?;
                            note("token renewed on the open session".into());
                            sent = t;
                        }
                        Some(_) => {}
                        None => return Ok(Exit::Idle),
                    }
                }
                _ = snaps.tick() => self.poll(false).await,
                sub = rx.recv() => {
                    let Some(sub) = sub else { return Ok(Exit::ShuttingDown) };
                    self.apply(sub);
                    while let Ok(m) = rx.try_recv() {
                        self.apply(m);
                    }
                    if !has_work(&self.state) {
                        return Ok(Exit::Idle);
                    }
                    let next = hub_channels(&self.state, &refused);
                    send_changes(&mut write, &subscribed, &next).await?;
                    subscribed = next;
                    // The new symbols' snapshots: their row and the previous close of their trades.
                    if !self.hub_tickers().is_subset(&self.polled) {
                        self.poll(false).await;
                    }
                }
                r = cfg_rx.changed() => {
                    if r.is_err() {
                        return Ok(Exit::ShuttingDown);
                    }
                    let next = cfg_rx.borrow_and_update().clone();
                    if next.address != cfg.address || next.epoch != cfg.epoch || next.stream_rt == Some(false) {
                        return Ok(Exit::Idle);
                    }
                }
                frame = read.next() => {
                    let Some(frame) = frame else { return Ok(Exit::Closed) };
                    let frame = frame.context("stream read error")?;
                    heard = Instant::now();
                    match frame {
                        Message::Text(txt) => {
                            if let Some(exit) = self.handle(&mut pending, &txt, &mut refused, &mut subscribed) {
                                return Ok(exit);
                            }
                        }
                        Message::Close(c) => {
                            return Ok(match c.map(|c| c.code) {
                                Some(CloseCode::Library(4403)) => Exit::Refused,
                                _ => Exit::Closed,
                            });
                        }
                        Message::Pong(_) => answers = true,
                        _ => {}
                    }
                }
            }
        }
    }

    /// One text frame of the hub. `Some`: the session ends.
    fn handle(&mut self, pending: &mut Pending, txt: &str, refused: &mut HashSet<String>, subscribed: &mut Vec<String>) -> Option<Exit> {
        for m in messages(txt) {
            match field(&m, "type").unwrap_or("") {
                "bar" if field(&m, "tf") == Some("1m") => {
                    if let Some(agg) = parse_minute(&m) {
                        for symbol in named(self.state.chart_symbols(), &agg.symbol) {
                            pending.minute(ChartAggregate { symbol, ..agg.clone() });
                        }
                    }
                }
                "trade" => {
                    if let Some(tick) = parse_trade(&m) {
                        let (change, change_percent) = change_of(tick.price, self.prev.get(&tick.symbol).copied());
                        self.streamed.insert(tick.symbol.clone());
                        for symbol in named(self.state.all_symbols(), &tick.symbol) {
                            pending.trade(TradeTick { symbol, change, change_percent, ..tick.clone() });
                        }
                    }
                }
                "quote" => {
                    if let Some(ticker) = field(&m, "ticker") {
                        // The hub's quote is all of the symbol's bid and ask: an empty side goes as 0, which clears
                        // that side only (as the polled quote, REQ-INHUB-008).
                        let mut quote = parse_quote(&m).map(|(_, q)| q).unwrap_or_else(|| ChartQuote {
                            symbol: String::new(),
                            time: m.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            bid: None,
                            ask: None,
                            bid_size: None,
                            ask_size: None,
                            bid_exchange: None,
                            ask_exchange: None,
                        });
                        quote.bid = Some(quote.bid.unwrap_or(0.0));
                        quote.ask = Some(quote.ask.unwrap_or(0.0));
                        let mut quoted = self.state.chart_symbols();
                        quoted.extend(self.state.level1_symbols());
                        for symbol in named(quoted, ticker) {
                            pending.quote(ChartQuote { symbol, ..quote.clone() });
                        }
                    }
                }
                "error" => {
                    let channel = field(&m, "channel").unwrap_or("-").to_string();
                    note(format!("{channel}: {}", error_text(&m)));
                    // A refused channel is left out for this session; the others stay (REQ-HLS-002.A4).
                    if matches!(field(&m, "code"), Some("INVALID_CHANNEL" | "SUBSCRIPTION_LIMIT")) && channel != "-" {
                        refused.insert(channel.clone());
                        subscribed.retain(|c| *c != channel);
                    }
                }
                "status" => match field(&m, "status") {
                    Some("downgraded") => {
                        note(format!("real-time ended ({}): polled snapshots", field(&m, "reason").unwrap_or("downgraded")));
                        return Some(Exit::Refused);
                    }
                    Some(s) => note(format!("status {s}")),
                    None => {}
                },
                _ => {}
            }
        }
        None
    }
}

/// Subscribe and unsubscribe what changed, keeping the order of `next`.
async fn send_changes<W>(write: &mut W, prev: &[String], next: &[String]) -> Result<()>
where
    W: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let p: HashSet<&String> = prev.iter().collect();
    let n: HashSet<&String> = next.iter().collect();
    let drops: Vec<String> = prev.iter().filter(|c| !n.contains(c)).cloned().collect();
    let adds: Vec<String> = next.iter().filter(|c| !p.contains(c)).cloned().collect();
    send_op(write, "unsubscribe", &drops).await?;
    send_op(write, "subscribe", &adds).await
}

/// Connect and authenticate: the token is the first message, never in the URL.
async fn connect(url: &str, token: &str) -> Result<crate::net::WsStream> {
    let mut ws = crate::net::connect_ws(url).await.map_err(|e| anyhow!("stream connect failed: {}", e.root_cause()))?;
    let auth = serde_json::json!({ "op": "auth", "token": token });
    ws.send(Message::Text(auth.to_string())).await.context("send auth")?;
    super::wait_for_auth(&mut ws).await?;
    Ok(ws)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::sync::LockExt;
    use std::sync::Mutex;
    use tokio::net::TcpListener;

    pub(crate) static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// The tests that connect (through the app's proxy setting) and read LOG, one at a time.
    use crate::net::tests::PROXY_IN_USE as TURN;

    const TOKEN: &str = "mdh_app_SECRET_tok";

    fn fast() -> Timing {
        Timing {
            ping_every: Duration::from_millis(50),
            silence: Duration::from_millis(400),
            connect_wait: Duration::from_secs(2),
            backoff_start: Duration::from_millis(100),
            backoff_max: Duration::from_secs(2),
            poll_every: Duration::from_millis(100),
            stream_poll_every: Duration::from_secs(60),
            renew_every: Duration::from_millis(100),
        }
    }

    /// Events by name and payload, and the alert quotes.
    #[derive(Default)]
    struct Rec(Mutex<Vec<(&'static str, serde_json::Value)>>);
    impl crate::host::Host for Rec {
        fn emit_value(&self, name: &'static str, payload: serde_json::Value) {
            self.0.locked().push((name, payload));
        }
    }
    impl Rec {
        fn of(&self, name: &str) -> Vec<serde_json::Value> {
            self.0.locked().iter().filter(|(n, _)| *n == name).map(|(_, v)| v.clone()).collect()
        }
    }

    struct Fake {
        cfg: watch::Sender<HubConfig>,
        token: Mutex<String>,
        snaps: Mutex<Vec<HubSnap>>,
        asked: Mutex<Vec<Vec<String>>>,
    }
    impl Fake {
        fn new(address: &str, rt: Option<bool>) -> Arc<Self> {
            Arc::new(Fake {
                cfg: watch::channel(HubConfig { address: Some(address.into()), stream_rt: rt, epoch: 1 }).0,
                token: Mutex::new(TOKEN.into()),
                snaps: Mutex::new(Vec::new()),
                asked: Mutex::new(Vec::new()),
            })
        }
    }
    impl HubSource for Fake {
        fn config(&self) -> watch::Receiver<HubConfig> {
            self.cfg.subscribe()
        }
        fn token(&self, _: &str) -> BoxFuture<'static, Option<String>> {
            let t = self.token.locked().clone();
            Box::pin(async move { Some(t) })
        }
        fn snapshots(&self, tickers: Vec<String>) -> BoxFuture<'static, Result<Vec<HubSnap>, String>> {
            self.asked.locked().push(tickers.clone());
            let out = self.snaps.locked().iter().filter(|s| tickers.contains(&s.ticker)).cloned().collect();
            Box::pin(async move { Ok(out) })
        }
        fn quote(&self, ticker: String) -> BoxFuture<'static, Result<ChartQuote, String>> {
            self.asked.locked().push(vec![format!("quote/{ticker}")]);
            let q = ChartQuote { symbol: String::new(), time: 1.0, bid: Some(100.5), ask: Some(100.6), bid_size: Some(200.0), ask_size: Some(150.0), bid_exchange: Some("XNSE".into()), ask_exchange: Some("XNSE".into()) };
            Box::pin(async move { Ok(q) })
        }
    }

    fn snap(ticker: &str, last: f64, prev: f64) -> HubSnap {
        HubSnap {
            ticker: ticker.into(),
            last,
            change: last - prev,
            change_percent: (last - prev) / prev * 100.0,
            prev_close: Some(prev),
            day_high: last,
            day_low: last,
            volume: 10.0,
            minute: None,
            quote: None,
        }
    }

    /// What a test hub saw of one connection.
    #[derive(Default)]
    struct Seen {
        paths: Vec<String>,
        texts: Vec<String>,
        connects: Vec<Instant>,
    }

    /// How the test hub answers a connection after the auth.
    #[derive(Clone)]
    enum Script {
        /// Accepts, answers subscribes, then sends these frames once something is subscribed, then reads (and so
        /// answers pings) for `talk`, then holds the socket silent.
        Accept { frames: Vec<String>, talk: Duration },
        /// Refuses the auth with this code and close code.
        Refuse(&'static str, u16),
        /// Drops the connection at once.
        Drop,
    }

    async fn hub(script: Script) -> (String, Arc<Mutex<Seen>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Seen::default()));
        let s2 = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else { return };
                s2.locked().connects.push(Instant::now());
                let seen = s2.clone();
                let script = script.clone();
                tokio::spawn(async move {
                    if matches!(script, Script::Drop) {
                        drop(tcp);
                        return;
                    }
                    let path = Arc::new(Mutex::new(String::new()));
                    let p2 = path.clone();
                    let cb = move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| {
                        *p2.locked() = req.uri().to_string();
                        Ok(res)
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, cb).await else { return };
                    seen.locked().paths.push(path.locked().clone());
                    let Some(Ok(Message::Text(auth))) = ws.next().await else { return };
                    seen.locked().texts.push(auth);
                    match script {
                        Script::Refuse(code, close) => {
                            let _ = ws.send(Message::Text(format!(r#"[{{"type":"error","code":"{code}","error":"no"}}]"#))).await;
                            let _ = ws.send(Message::Close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame { code: CloseCode::from(close), reason: "".into() }))).await;
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                        Script::Accept { frames, talk } => {
                            ws.send(Message::Text(r#"[{"type":"status","status":"authenticated","serverTime":1}]"#.into())).await.unwrap();
                            let mut frames = Some(frames);
                            let until = Instant::now() + talk;
                            while let Ok(Some(Ok(msg))) = tokio::time::timeout_at(until, ws.next()).await {
                                if let Message::Text(t) = msg {
                                    seen.locked().texts.push(t.clone());
                                    let v: serde_json::Value = serde_json::from_str(&t).unwrap();
                                    if v["op"] == "subscribe" {
                                        let replies: Vec<serde_json::Value> = v["channels"]
                                            .as_array()
                                            .unwrap()
                                            .iter()
                                            .map(|c| {
                                                if c.as_str().unwrap().starts_with("trade:NSE:NOSUCH") {
                                                    serde_json::json!({"type":"error","code":"INVALID_CHANNEL","channel":c,"error":"unknown ticker"})
                                                } else {
                                                    serde_json::json!({"type":"subscribed","channel":c})
                                                }
                                            })
                                            .collect();
                                        let _ = ws.send(Message::Text(serde_json::Value::Array(replies).to_string())).await;
                                        for f in frames.take().unwrap_or_default() {
                                            let _ = ws.send(Message::Text(f)).await;
                                        }
                                    }
                                }
                            }
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                        Script::Drop => {}
                    }
                });
            }
        });
        (addr, seen)
    }

    fn chart(owner: &str, sym: Option<&str>) -> SubscribeMsg {
        SubscribeMsg::SetChart { owner: owner.into(), symbol: sym.map(str::to_string) }
    }
    fn watch(owner: &str, syms: &[&str]) -> SubscribeMsg {
        SubscribeMsg::SetWatchlist { owner: owner.into(), symbols: syms.iter().map(|s| s.to_string()).collect() }
    }

    async fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < until, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn subscribes(seen: &Mutex<Seen>) -> Vec<String> {
        seen.locked()
            .texts
            .iter()
            .filter_map(|t| serde_json::from_str::<serde_json::Value>(t).ok())
            .filter(|v| v["op"] == "subscribe")
            .flat_map(|v| v["channels"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect::<Vec<_>>())
            .collect()
    }

    // REQ-HLS-001.A1: with stream:rt, a chart on NSE:RELIANCE opens /market/v1/stream/rt with the token in the first
    // message; NASDAQ:AAPL adds nothing.
    #[tokio::test]
    async fn a_stream_rt_token_opens_the_real_time_route_with_the_auth_message_first() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_secs(10) }).await;
        assert_eq!(stream_url(&addr).unwrap(), format!("ws{}/market/v1/stream/rt", &addr[4..]));
        assert_eq!(stream_url("https://hub.example/").as_deref(), Some("wss://hub.example/market/v1/stream/rt"));
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the subscribe", || subscribes(&seen).len() == 3).await;
        {
            let s = seen.locked();
            assert_eq!(s.paths, vec!["/market/v1/stream/rt".to_string()]);
            assert_eq!(s.texts[0], format!(r#"{{"op":"auth","token":"{TOKEN}"}}"#));
        }
        assert_eq!(subscribes(&seen), vec!["bar1m:NSE:RELIANCE", "trade:NSE:RELIANCE", "quote:NSE:RELIANCE"]);
        assert_eq!(*live.tier.borrow(), HubTier::Realtime);
        live.tx.send(chart("main:1", Some("NASDAQ:AAPL"))).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(subscribes(&seen).len(), 3, "a US symbol is not the hub's");
        assert_eq!(seen.locked().connects.len(), 1);
    }

    // REQ-HLS-001.A2: without stream:rt, no connection; the watchlist's NSE:RELIANCE is polled.
    #[tokio::test]
    async fn without_stream_rt_no_stream_opens_and_snapshots_are_polled() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_secs(10) }).await;
        let src = Fake::new(&addr, Some(false));
        src.snaps.locked().push(snap("NSE:RELIANCE", 105.0, 100.0));
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        live.tx.send(watch("main", &["NSE:RELIANCE"])).await.unwrap();
        wait_for("two polls", || rec.of("trade-tick").len() >= 2).await;
        let t = &rec.of("trade-tick")[0];
        assert_eq!((t["symbol"].as_str(), t["price"].as_f64(), t["change"].as_f64()), (Some("NSE:RELIANCE"), Some(105.0), Some(5.0)));
        assert!(seen.locked().connects.is_empty(), "no hub stream");
        assert_eq!(*live.tier.borrow(), HubTier::Polled);
    }

    // REQ-HLS-001.A3, REQ-HLS-005.A3: downgraded ends the session; polled from the next poll; no reconnect.
    #[tokio::test]
    async fn downgraded_ends_the_session_and_polls_without_reconnecting() {
        let _turn = TURN.lock().await;
        let frames = vec![r#"[{"type":"status","status":"downgraded","reason":"revoked"}]"#.to_string()];
        let (addr, seen) = hub(Script::Accept { frames, talk: Duration::from_secs(10) }).await;
        let src = Fake::new(&addr, Some(true));
        src.snaps.locked().push(snap("NSE:RELIANCE", 105.0, 100.0));
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the polled tier", || rec.of("hub-live-tier").iter().any(|t| t["tier"] == "realtime") && *live.tier.borrow() == HubTier::Polled).await;
        let polled = rec.of("trade-tick").len();
        wait_for("polled snapshots", || rec.of("trade-tick").len() >= polled + 2).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(seen.locked().connects.len(), 1, "no reconnect to any hub stream route");
        let tiers: Vec<String> = rec.of("hub-live-tier").iter().map(|t| t["tier"].as_str().unwrap().to_string()).collect();
        assert_eq!(tiers.last().map(String::as_str), Some("polled"));
    }

    // REQ-HLS-001 (NOT_ENTITLED): a refused token is polled until it changes, then tried again.
    #[tokio::test]
    async fn not_entitled_polls_until_the_token_changes() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Refuse("NOT_ENTITLED", 4403)).await;
        let src = Fake::new(&addr, None);
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the refusal", || *live.tier.borrow() == HubTier::Polled && seen.locked().connects.len() == 1).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(seen.locked().connects.len(), 1);
        src.cfg.send_modify(|c| c.epoch += 1);
        wait_for("a new try", || seen.locked().connects.len() == 2).await;
    }

    // REQ-HLS-001.A4: no log line or event of the hub stream holds the token.
    #[tokio::test]
    async fn no_log_line_or_event_holds_the_token() {
        let _turn = TURN.lock().await;
        LOG.lock().unwrap().clear();
        let frames = vec![
            format!(r#"[{{"type":"error","code":"INVALID_CHANNEL","channel":"trade:NSE:X","error":"bad"}},{{"type":"status","status":"downgraded","reason":"revoked"}}]"#),
        ];
        let (addr, _seen) = hub(Script::Accept { frames, talk: Duration::from_secs(10) }).await;
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the end", || LOG.lock().unwrap().iter().any(|l| l.contains("real-time ended"))).await;
        let (refused, _) = hub(Script::Refuse("UNAUTHORIZED", 4401)).await;
        let live2 = spawn_hub(rec.clone(), Fake::new(&refused, Some(true)), fast());
        live2.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the refusal", || LOG.lock().unwrap().iter().any(|l| l.contains("UNAUTHORIZED"))).await;
        let logs = LOG.lock().unwrap().join("\n");
        assert!(!logs.contains("SECRET"), "{logs}");
        let events = format!("{:?}", rec.0.locked());
        assert!(!events.contains("SECRET"));
    }

    // REQ-HLS-002.A1, A2, A3: full tickers, order, the cap.
    #[test]
    fn channels_name_full_tickers_charts_first_within_the_cap() {
        let mut s = SubscriptionState::default();
        s.apply(chart("main:0", Some("NSE:RELIANCE")));
        s.apply(watch("main", &["BSE:RELIANCE", "NASDAQ:AAPL"]));
        let none = HashSet::new();
        assert_eq!(hub_channels(&s, &none), vec!["bar1m:NSE:RELIANCE", "trade:NSE:RELIANCE", "quote:NSE:RELIANCE", "trade:BSE:RELIANCE"]);
        // one chart and 1 000 watchlist symbols: 490, the chart's three included, always the same
        let many: Vec<String> = (0..1000).map(|i| format!("NSE:S{i:04}")).collect();
        s.apply(SubscribeMsg::SetWatchlist { owner: "main".into(), symbols: many });
        let ch = hub_channels(&s, &none);
        assert_eq!(ch.len(), MAX_CHANNELS);
        assert_eq!(&ch[..3], ["bar1m:NSE:RELIANCE", "trade:NSE:RELIANCE", "quote:NSE:RELIANCE"]);
        assert_eq!(ch, hub_channels(&s, &none));
        // the last chart closes: its bar1m and quote go, the watchlist's trade stays
        let mut s = SubscriptionState::default();
        s.apply(chart("main:0", Some("NSE:RELIANCE")));
        s.apply(watch("main", &["NSE:RELIANCE"]));
        s.apply(chart("main:0", None));
        assert_eq!(hub_channels(&s, &none), vec!["trade:NSE:RELIANCE"]);
        // level 1: quotes; spellings fold into the hub's form
        s.apply(SubscribeMsg::SetLevel1 { owner: "main:desk".into(), symbols: vec!["nse:nifty 50".into()] });
        assert_eq!(hub_channels(&s, &none), vec!["quote:NSE:NIFTY_50", "trade:NSE:RELIANCE"]);
    }

    // REQ-HLS-002.A1: a trade of BSE:RELIANCE updates only the BSE row. REQ-HLS-002.A4: a refused channel is not
    // retried, nothing else is unsubscribed, the session goes on.
    #[tokio::test]
    async fn messages_map_back_by_full_ticker_and_a_refused_channel_is_left_out() {
        let _turn = TURN.lock().await;
        let frames = vec![r#"[{"type":"trade","ticker":"BSE:RELIANCE","t":1792000061000,"p":101.5,"h":101.5,"l":101.5,"size":5}]"#.to_string()];
        let (addr, seen) = hub(Script::Accept { frames, talk: Duration::from_secs(10) }).await;
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(watch("main", &["NSE:RELIANCE", "BSE:RELIANCE", "NSE:NOSUCH"])).await.unwrap();
        wait_for("the trade", || !rec.of("trade-tick").is_empty()).await;
        let ticks = rec.of("trade-tick");
        assert!(ticks.iter().all(|t| t["symbol"] == "BSE:RELIANCE"), "{ticks:?}");
        // another change: the refused channel is not asked again, and nothing is unsubscribed
        live.tx.send(watch("main", &["NSE:RELIANCE", "BSE:RELIANCE", "NSE:NOSUCH", "NSE:TCS"])).await.unwrap();
        wait_for("the new subscribe", || subscribes(&seen).contains(&"trade:NSE:TCS".to_string())).await;
        let subs = subscribes(&seen);
        assert_eq!(subs.iter().filter(|c| *c == "trade:NSE:NOSUCH").count(), 1, "{subs:?}");
        assert!(!seen.locked().texts.iter().any(|t| t.contains("unsubscribe")));
        assert_eq!(seen.locked().connects.len(), 1);
        assert_eq!(*live.tier.borrow(), HubTier::Realtime);
    }

    fn pending_of(rec: &Arc<Rec>) -> Pending {
        let host: HostRef = rec.clone();
        Pending::new(&host)
    }

    fn task_of(rec: &Arc<Rec>, src: Arc<Fake>) -> Task {
        Task::new(rec.clone(), src, fast(), watch::channel(HubTier::Polled).0)
    }

    // REQ-HLS-003.A1, A2: twenty bar1m messages in one flush are one bar, to a chart of the symbol only; a new
    // minute sends the previous one at once.
    #[test]
    fn bars_reach_their_chart_once_per_flush() {
        let rec = Arc::new(Rec::default());
        let mut task = task_of(&rec, Fake::new("http://127.0.0.1:9", Some(true)));
        task.apply(chart("main:0", Some("NSE:RELIANCE")));
        task.apply(watch("main", &["NSE:TCS"]));
        let mut p = pending_of(&rec);
        let (mut refused, mut subs) = (HashSet::new(), Vec::new());
        for i in 0..20 {
            let bar = format!(r#"[{{"type":"bar","tf":"1m","ticker":"NSE:RELIANCE","t":1792000020000,"end":1792000080000,"o":100,"h":{h},"l":99,"c":{h},"v":{i},"vw":null}},{{"type":"bar","tf":"1m","ticker":"NSE:TCS","t":1792000020000,"o":1,"h":1,"l":1,"c":1,"v":1}}]"#, h = 100 + i);
            task.handle(&mut p, &bar, &mut refused, &mut subs);
        }
        assert!(rec.of("chart-aggregate").is_empty());
        p.flush();
        let bars = rec.of("chart-aggregate");
        assert_eq!(bars.len(), 1, "one bar, and none for a symbol no chart shows");
        assert_eq!((bars[0]["symbol"].as_str(), bars[0]["close"].as_f64(), bars[0]["time"].as_f64()), (Some("NSE:RELIANCE"), Some(119.0), Some(1_792_000_020.0)));
        task.handle(&mut p, r#"[{"type":"bar","tf":"1m","ticker":"NSE:RELIANCE","t":1792000020000,"o":1,"h":1,"l":1,"c":120,"v":1}]"#, &mut refused, &mut subs);
        task.handle(&mut p, r#"[{"type":"bar","tf":"1m","ticker":"NSE:RELIANCE","t":1792000080000,"o":1,"h":1,"l":1,"c":121,"v":1}]"#, &mut refused, &mut subs);
        let bars = rec.of("chart-aggregate");
        assert_eq!(bars.len(), 2, "the minute that ended goes at once");
        assert_eq!(bars[1]["close"].as_f64(), Some(120.0));
    }

    // REQ-HLS-003.A3, A5: trades within one trade flush send one event with the last price and its change against
    // the snapshot's previous close; without a snapshot, no change.
    #[test]
    fn trades_carry_their_change_against_the_previous_close() {
        let rec = Arc::new(Rec::default());
        let mut task = task_of(&rec, Fake::new("http://127.0.0.1:9", Some(true)));
        task.apply(watch("main", &["NSE:RELIANCE", "NSE:TCS"]));
        task.prev.insert("NSE:RELIANCE".into(), 100.0);
        let mut p = pending_of(&rec);
        let (mut refused, mut subs) = (HashSet::new(), Vec::new());
        for price in [101.0, 102.0, 103.0, 104.0, 105.0] {
            let t = format!(r#"[{{"type":"trade","ticker":"NSE:RELIANCE","t":1792000061000,"p":{price},"size":1}},{{"type":"trade","ticker":"NSE:TCS","t":1792000061000,"p":7,"size":1}}]"#);
            task.handle(&mut p, &t, &mut refused, &mut subs);
        }
        drop(p); // the trade interval is over
        let ticks = rec.of("trade-tick");
        assert_eq!(ticks.len(), 2, "one per symbol");
        let rel = ticks.iter().find(|t| t["symbol"] == "NSE:RELIANCE").unwrap();
        assert_eq!((rel["price"].as_f64(), rel["change"].as_f64(), rel["changePercent"].as_f64()), (Some(105.0), Some(5.0), Some(5.0)));
        let tcs = ticks.iter().find(|t| t["symbol"] == "NSE:TCS").unwrap();
        assert_eq!((tcs["price"].as_f64(), tcs["change"].is_null(), tcs["changePercent"].is_null()), (Some(7.0), true, true));
    }

    // REQ-HLS-003.A4: a quote reaches the chart and the level 1 view; a null side clears that side only.
    #[test]
    fn quotes_reach_charts_and_level_1_with_their_sides() {
        let rec = Arc::new(Rec::default());
        let mut task = task_of(&rec, Fake::new("http://127.0.0.1:9", Some(true)));
        task.apply(chart("main:0", Some("NSE:RELIANCE")));
        task.apply(SubscribeMsg::SetLevel1 { owner: "main:desk".into(), symbols: vec!["NSE:INFY".into()] });
        let mut p = pending_of(&rec);
        let (mut refused, mut subs) = (HashSet::new(), Vec::new());
        task.handle(&mut p, r#"[{"type":"quote","ticker":"NSE:RELIANCE","t":5,"bid":100.5,"bidSize":200,"ask":100.6,"askSize":150,"bidExchange":"XNSE","askExchange":"XNSE"},{"type":"quote","ticker":"NSE:INFY","t":5,"bid":null,"bidSize":null,"ask":10,"askSize":3,"bidExchange":"XNSE","askExchange":"XNSE"}]"#, &mut refused, &mut subs);
        p.flush();
        let quotes = rec.of("chart-quote");
        let rel = quotes.iter().find(|q| q["symbol"] == "NSE:RELIANCE").unwrap();
        assert_eq!((rel["bid"].as_f64(), rel["ask"].as_f64(), rel["bidExchange"].as_str()), (Some(100.5), Some(100.6), Some("XNSE")));
        let infy = quotes.iter().find(|q| q["symbol"] == "NSE:INFY").unwrap();
        assert_eq!((infy["bid"].as_f64(), infy["ask"].as_f64(), infy["bidSize"].is_null()), (Some(0.0), Some(10.0), true));
    }

    // REQ-HLS-004.A1: a hub that answered pings and goes silent ends the session; the next one subscribes the same.
    #[tokio::test]
    async fn a_silent_hub_ends_the_session_and_the_next_replays_the_channels() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_millis(300) }).await;
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("a second session", || seen.locked().connects.len() >= 2 && subscribes(&seen).len() >= 6).await;
        let s = subscribes(&seen);
        assert_eq!(s[..3], s[3..6]);
    }

    // REQ-HLS-004.A2: a quiet market whose pings are answered keeps one session.
    #[tokio::test]
    async fn a_quiet_market_keeps_one_session() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_secs(30) }).await;
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        // many silence windows (400 ms) long
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(seen.locked().connects.len(), 1);
        assert_eq!(*live.tier.borrow(), HubTier::Realtime);
    }

    // REQ-HLS-004.A3: a refreshed token goes as one auth message on the open socket, without a reconnect.
    #[tokio::test]
    async fn a_refreshed_token_is_sent_on_the_open_socket() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_secs(30) }).await;
        let src = Fake::new(&addr, Some(true));
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("the session", || subscribes(&seen).len() == 3).await;
        *src.token.locked() = "mdh_app_RENEWED".into();
        let auths = |seen: &Mutex<Seen>| seen.locked().texts.iter().filter(|t| t.contains(r#""op":"auth""#)).cloned().collect::<Vec<_>>();
        wait_for("the renewal", || auths(&seen).len() == 2).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(auths(&seen), vec![format!(r#"{{"op":"auth","token":"{TOKEN}"}}"#), r#"{"op":"auth","token":"mdh_app_RENEWED"}"#.to_string()]);
        assert_eq!(seen.locked().connects.len(), 1);
    }

    // REQ-HLS-004.A4: three failed connects wait 1, 2 and 4 backoff steps (here 100, 200, 400 ms).
    #[tokio::test]
    async fn failed_connects_back_off_doubling() {
        let _turn = TURN.lock().await;
        let (addr, seen) = hub(Script::Drop).await;
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), Fake::new(&addr, Some(true)), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("four connects", || seen.locked().connects.len() >= 4).await;
        let c = seen.locked().connects.clone();
        let gaps: Vec<u128> = c.windows(2).map(|w| (w[1] - w[0]).as_millis()).collect();
        for (gap, want) in gaps.iter().zip([100u128, 200, 400]) {
            assert!(*gap >= want && *gap < want + 150, "gaps {gaps:?}");
        }
        // the first session's tier was never decided as real-time: polled while it retries
        assert_eq!(*live.tier.borrow(), HubTier::Polled);
    }

    // REQ-HLS-005: the tier starts as "connecting" while the first session is made, then follows it.
    #[tokio::test]
    async fn the_tier_follows_the_session() {
        let _turn = TURN.lock().await;
        let (addr, _seen) = hub(Script::Accept { frames: vec![], talk: Duration::from_secs(30) }).await;
        let rec = Arc::new(Rec::default());
        let src = Fake::new(&addr, Some(true));
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        wait_for("connecting", || *live.tier.borrow() == HubTier::Connecting).await;
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        wait_for("real-time", || *live.tier.borrow() == HubTier::Realtime).await;
        // the scope is taken away: polled at once
        src.cfg.send_modify(|c| {
            c.stream_rt = Some(false);
            c.epoch += 1;
        });
        wait_for("polled", || *live.tier.borrow() == HubTier::Polled).await;
    }

    // REQ-INHUB-008 with HLS-DOC: one poll for the hub's symbols. Without a stream, a chart's bid and ask come from
    // the bulk snapshot and a level 1 view's from the quote route; nothing else polls them.
    #[tokio::test]
    async fn the_polled_quotes_come_from_one_poll() {
        let _turn = TURN.lock().await;
        let src = Fake::new("http://127.0.0.1:9", Some(false));
        let mut s = snap("NSE:RELIANCE", 105.0, 100.0);
        s.quote = Some(ChartQuote { symbol: String::new(), time: 1.0, bid: Some(100.5), ask: Some(0.0), bid_size: Some(200.0), ask_size: None, bid_exchange: Some("XNSE".into()), ask_exchange: None });
        src.snaps.locked().push(s);
        let rec = Arc::new(Rec::default());
        let live = spawn_hub(rec.clone(), src.clone(), fast());
        live.tx.send(chart("main:0", Some("NSE:RELIANCE"))).await.unwrap();
        live.tx.send(SubscribeMsg::SetLevel1 { owner: "main:desk".into(), symbols: vec!["NSE:INFY".into()] }).await.unwrap();
        wait_for("both quotes", || {
            let q = rec.of("chart-quote");
            q.iter().any(|q| q["symbol"] == "NSE:RELIANCE") && q.iter().any(|q| q["symbol"] == "NSE:INFY")
        })
        .await;
        let q = rec.of("chart-quote");
        let rel = q.iter().find(|q| q["symbol"] == "NSE:RELIANCE").unwrap();
        assert_eq!((rel["bid"].as_f64(), rel["ask"].as_f64()), (Some(100.5), Some(0.0)), "the empty ask clears its side");
        let infy = q.iter().find(|q| q["symbol"] == "NSE:INFY").unwrap();
        assert_eq!((infy["bid"].as_f64(), infy["bidExchange"].as_str()), (Some(100.5), Some("XNSE")));
        let asked = src.asked.locked().clone();
        assert!(asked.iter().any(|a| a == &vec!["quote/NSE:INFY".to_string()]));
        assert!(!asked.iter().any(|a| a == &vec!["quote/NSE:RELIANCE".to_string()]), "a chart's quote comes with its snapshot");
    }
}
