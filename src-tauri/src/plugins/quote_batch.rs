/*
 * The data plugins' live quotes, batched for the views (specs/performance.md REQ-PERF-003).
 *
 * A busy symbol would send the views one event per quote, each a JSON message every page parses. The quotes are
 * kept here, the newest per symbol, and sent once per flush: bars about once a display frame, trades every 100 ms.
 * A bar of another time first sends the one it follows, so a closed bar keeps its last values. A bar goes only to the
 * windows whose charts show its symbol (their charts are its one reader); trades go to every window.
 *
 * A charted symbol's quotes are also its seconds bars' trades (#421): those of one symbol within one second join into
 * one that keeps their open, high and low, its volume their sum (specs/upstream-sync.md REQ-UPS-002), and go with the
 * bars to the windows that chart the symbol, as does its newest bid and ask (REQ-UPS-003).
 *
 * Kept apart from data.rs, which only queues a quote (`QuoteBatch::add`) and names a symbol's chart windows.
 */
use super::data::PluginTrade;
use crate::data::types::{ChartAggregate, ChartQuote, TradeTick};
use opentrader_core::sync::LockExt;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;

/// How often the plugins' bars go to the charts: about one display frame (the app's own stream's flush).
pub const BAR_FLUSH: Duration = Duration::from_millis(16);
/// How often their trades go to the views: the watchlist and the panels read the last price.
pub const TRADE_FLUSH: Duration = Duration::from_millis(100);

/// The quotes since the last flush, the newest per symbol.
#[derive(Default)]
pub struct QuoteBatch {
    bars: HashMap<String, ChartAggregate>,
    trades: HashMap<String, TradeTick>,
    /// The seconds bars' trades, in time order; one per symbol and second.
    seconds: Vec<PluginTrade>,
    /// The newest bid and ask of each charted symbol.
    quotes: HashMap<String, ChartQuote>,
    /// When the trades were last sent (None: never).
    trades_sent: Option<Instant>,
}

impl QuoteBatch {
    /// Queue a quote's bar and trade; the bar it closes, to send now.
    pub fn add(&mut self, bar: Option<ChartAggregate>, trade: TradeTick) -> Option<ChartAggregate> {
        self.trades.insert(trade.symbol.clone(), trade);
        let bar = bar?;
        let time = bar.time;
        self.bars.insert(bar.symbol.clone(), bar).filter(|prev| prev.time != time)
    }

    /// Queue a seconds bars' trade: within the same second as the symbol's trade waiting, it joins it (the first
    /// price its open, the range kept, the last price and time its own, the volumes added).
    pub fn second_trade(&mut self, t: PluginTrade) {
        let second = t.time.floor();
        if let Some(last) = self.seconds.iter_mut().rev().find(|x| x.symbol == t.symbol) {
            if last.time.floor() == second {
                last.high = last.high.max(t.high);
                last.low = last.low.min(t.low);
                last.price = t.price;
                last.time = t.time;
                last.volume += t.volume;
                return;
            }
        }
        self.seconds.push(t);
    }

    /// Queue a bid and ask: it replaces the symbol's waiting one.
    pub fn chart_quote(&mut self, q: ChartQuote) {
        self.quotes.insert(q.symbol.clone(), q);
    }

    /// What goes out now: the bars, seconds trades and bids/asks, and the trades when their interval is over.
    pub fn take(&mut self, now: Instant) -> Out {
        let mut out = Out {
            bars: self.bars.drain().map(|(_, b)| b).collect(),
            seconds: std::mem::take(&mut self.seconds),
            quotes: self.quotes.drain().map(|(_, q)| q).collect(),
            trades: Vec::new(),
        };
        let due = self.trades_sent.is_none_or(|t| now.duration_since(t) >= TRADE_FLUSH);
        if due && !self.trades.is_empty() {
            self.trades_sent = Some(now);
            out.trades = self.trades.drain().map(|(_, t)| t).collect();
        }
        out
    }
}

/// One flush of the batch.
#[derive(Default)]
pub struct Out {
    pub bars: Vec<ChartAggregate>,
    pub seconds: Vec<PluginTrade>,
    pub quotes: Vec<ChartQuote>,
    pub trades: Vec<TradeTick>,
}

/// The windows whose charts show `symbol` (chart owners are "<window label>:<pane>").
pub fn chart_windows(charts: &HashMap<String, String>, symbol: &str) -> BTreeSet<String> {
    charts.iter().filter(|(_, s)| s.as_str() == symbol).map(|(owner, _)| owner.split(':').next().unwrap_or(owner).to_string()).collect()
}

/// The windows whose level 1 views show `symbol` (owners are "<window label>:<key>").
pub fn level1_windows(level1: &HashMap<String, Vec<String>>, symbol: &str) -> BTreeSet<String> {
    level1
        .iter()
        .filter(|(_, list)| list.iter().any(|s| s.eq_ignore_ascii_case(symbol)))
        .map(|(owner, _)| owner.split(':').next().unwrap_or(owner).to_string())
        .collect()
}

/// Send a bar to `windows`.
pub fn send_bar(app: &AppHandle, bar: &ChartAggregate, windows: BTreeSet<String>) {
    for label in windows {
        let _ = bar.emit_to(app, label.as_str());
    }
}

/// Send what the batch holds: each bar and seconds trade to the windows `windows_of` its symbol, each bid/ask to the
/// windows `quote_windows_of` its symbol (charts and level 1 views), the trades when due.
pub fn flush(
    app: &AppHandle,
    batch: &Mutex<QuoteBatch>,
    windows_of: impl Fn(&str) -> BTreeSet<String>,
    quote_windows_of: impl Fn(&str) -> BTreeSet<String>,
) {
    let out = batch.locked().take(Instant::now());
    for bar in &out.bars {
        send_bar(app, bar, windows_of(&bar.symbol));
    }
    for t in &out.seconds {
        for label in windows_of(&t.symbol) {
            let _ = t.emit_to(app, label.as_str());
        }
    }
    for q in &out.quotes {
        for label in quote_windows_of(&q.symbol) {
            let _ = q.emit_to(app, label.as_str());
        }
    }
    for tick in out.trades {
        let _ = tick.emit(app);
    }
}

/// Run `flush` every bar flush, for the app's life.
pub fn spawn_flusher(app: &AppHandle, flush: fn(&AppHandle)) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut every = tokio::time::interval(BAR_FLUSH);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            flush(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(symbol: &str, time: f64, close: f64) -> (Option<ChartAggregate>, TradeTick) {
        let bar = ChartAggregate { symbol: symbol.into(), time, open: close, high: close, low: close, close, volume: 1.0, day: None };
        let trade = TradeTick {
            symbol: symbol.into(),
            price: close,
            change: None,
            change_percent: None,
            ext_change_percent: None,
            volume: None,
            source: None,
            trade_price: Some(close),
            trade_time: Some(time),
            trade_high: None,
            trade_low: None,
            day_high: None,
            day_low: None,
        };
        (Some(bar), trade)
    }

    // specs/performance.md REQ-PERF-003.A1, A2
    #[test]
    fn quotes_are_sent_newest_per_symbol_per_flush_closed_bars_at_once() {
        let mut b = QuoteBatch::default();
        let t0 = Instant::now();
        for (i, close) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            let (bar, trade) = quote("US:AAPL", 60.0, close);
            assert!(b.add(bar, trade).is_none(), "quote {i} of the same minute closes nothing");
        }
        let (bar, trade) = quote("HK:00700", 60.0, 9.0);
        b.add(bar, trade);
        let Out { bars, trades, .. } = b.take(t0);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars.iter().find(|x| x.symbol == "US:AAPL").unwrap().close, 3.0);
        assert_eq!(trades.len(), 2);
        // A minute later: the bar it follows is sent at once, with its last values.
        let (bar, trade) = quote("US:AAPL", 60.0, 4.0);
        b.add(bar, trade);
        let (bar, trade) = quote("US:AAPL", 120.0, 5.0);
        let closed = b.add(bar, trade).expect("the minute's last bar");
        assert_eq!((closed.time, closed.close), (60.0, 4.0));
        // Trades wait for their interval; bars go every flush.
        let Out { bars, trades, .. } = b.take(t0 + Duration::from_millis(16));
        assert_eq!((bars.len(), trades.len()), (1, 0));
        let Out { trades, .. } = b.take(t0 + TRADE_FLUSH);
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].price, 5.0);
    }

    // specs/performance.md REQ-PERF-003.A3
    #[test]
    fn a_bar_goes_to_the_windows_that_chart_its_symbol() {
        let charts: HashMap<String, String> = [("main:p1", "US:AAPL"), ("main:p2", "US:AAPL"), ("chart-2:p1", "US:AAPL"), ("chart-3:p1", "HK:00700")]
            .into_iter()
            .map(|(o, s)| (o.to_string(), s.to_string()))
            .collect();
        assert_eq!(chart_windows(&charts, "US:AAPL").into_iter().collect::<Vec<_>>(), vec!["chart-2".to_string(), "main".to_string()]);
        assert!(chart_windows(&charts, "US:MSFT").is_empty());
    }

    #[test]
    fn a_bid_and_ask_also_go_to_the_windows_that_show_level_1_of_its_symbol() {
        let level1 = HashMap::from([
            ("main:desk".to_string(), vec!["US:AAPL".to_string(), "US:IBM".to_string()]),
            ("chart-2:desk".to_string(), vec!["us:aapl".to_string()]),
        ]);
        assert_eq!(level1_windows(&level1, "US:AAPL").into_iter().collect::<Vec<_>>(), vec!["chart-2".to_string(), "main".to_string()]);
        assert!(level1_windows(&level1, "US:MSFT").is_empty());
    }

    fn second(symbol: &str, time: f64, price: f64, volume: f64) -> PluginTrade {
        PluginTrade { symbol: symbol.into(), time, price, open: price, high: price, low: price, volume }
    }

    // specs/upstream-sync.md REQ-UPS-002.A1
    #[test]
    fn the_quotes_of_one_second_join_into_one_trade_that_keeps_their_range() {
        let mut b = QuoteBatch::default();
        for (i, (price, volume)) in [(10.0, 5.0), (10.3, 2.0), (9.8, 0.0), (10.1, 3.0)].into_iter().enumerate() {
            b.second_trade(second("NSE:TCS", 100.0 + i as f64 * 0.2, price, volume));
        }
        let seconds = b.take(Instant::now()).seconds;
        assert_eq!(seconds.len(), 1);
        let t = &seconds[0];
        assert_eq!((t.open, t.high, t.low, t.price, t.volume), (10.0, 10.3, 9.8, 10.1, 10.0));
        assert!((t.time - 100.6).abs() < 1e-9);
    }

    // specs/upstream-sync.md REQ-UPS-002.A2, A3
    #[test]
    fn two_seconds_or_two_symbols_send_two_trades_in_time_order() {
        let mut b = QuoteBatch::default();
        b.second_trade(second("NSE:TCS", 100.2, 10.0, 1.0));
        b.second_trade(second("NSE:INFY", 100.4, 20.0, 1.0));
        b.second_trade(second("NSE:TCS", 101.1, 11.0, 1.0));
        b.second_trade(second("NSE:INFY", 100.9, 21.0, 1.0));
        let seconds = b.take(Instant::now()).seconds;
        let got: Vec<(&str, f64, f64, f64)> = seconds.iter().map(|t| (t.symbol.as_str(), t.open, t.price, t.volume)).collect();
        assert_eq!(got, vec![("NSE:TCS", 10.0, 10.0, 1.0), ("NSE:INFY", 20.0, 21.0, 2.0), ("NSE:TCS", 11.0, 11.0, 1.0)]);
        assert!(b.take(Instant::now()).seconds.is_empty());
    }

    // specs/upstream-sync.md REQ-UPS-003.A1
    #[test]
    fn the_bids_and_asks_of_a_flush_send_the_newest_per_symbol() {
        let mut b = QuoteBatch::default();
        for i in 0..50 {
            let x = i as f64;
            b.chart_quote(ChartQuote { symbol: "NSE:TCS".into(), time: x, bid: Some(10.0 + x), ask: Some(11.0 + x), bid_size: Some(x), ask_size: None, bid_exchange: None, ask_exchange: None });
        }
        let quotes = b.take(Instant::now()).quotes;
        assert_eq!(quotes.len(), 1);
        assert_eq!((quotes[0].bid, quotes[0].ask, quotes[0].bid_size), (Some(59.0), Some(60.0), Some(49.0)));
        // REQ-UPS-003.A2: nothing waiting, nothing sent.
        assert!(b.take(Instant::now()).quotes.is_empty());
    }
}
