/*
 * The BL/BR Trend of the USA rows (specs/blbr.md REQ-BLBR-010, REQ-BLBR-012), from a state kept on this computer.
 *
 * The daily state file holds no history the rule can use, so each stock's rule state is seeded from its daily bars,
 * read from the store the daily chart reads (one compressed file per stock, specs/daily-series-cache.md): a stock
 * already opened on a daily chart is not downloaded again, and a stock the seeder downloaded opens on the chart from
 * disk. The rule is seeded from the newest 500 bars up to the state's session D and saved with D, D's close and the
 * seed's first session (`Store`, a file in the cache folder). When the state moves one session on and the snapshot
 * shows that session closed, the saved state is stepped with the snapshot's bar: no bars read. Otherwise (several
 * sessions on, a split, another rule version) the state is computed again from the store, which downloads only the
 * sessions it lacks (all of them after a split).
 *
 * The seeder runs in the background while a screen asks for a `blbr.*` field (`Seeder::want`), a few stocks at a
 * time, and only for the screen's stocks (the rows its other filters match, the largest companies first): the daily
 * state lists every USA ticker, OTC and funds included, four times the stock screen. The gateway lets a copy of the
 * app read 5,000 different symbols a day (`DAILY_TICKER_LIMIT`), every part of the app together: the seeder reads a
 * new symbol only while the app's count of the day (market_rest/allowance.rs, the chart's symbols included) is 100
 * short of it, a stock in the store reaching the state's session needs none. The rest are seeded the next days, the
 * stocks without a Trend first. Each new daily state appends its session's bar to the stored bars (series.rs), so
 * they stay current without a request.
 *
 * Each table carries the values at D (`Trend`); `value` steps a copy of a row's state with its live bar for a row
 * showing the session after D, as the other daily columns are (`fields.rs`).
 */
use crate::data::market_rest::{self, Candle};
use crate::screener::state::StateFile;
use crate::screener::table::{Join, Row, Table};
use crate::sync::LockExt;
use chrono::NaiveDate;
use opentrader_blbr::State;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The newest daily bars a stock is seeded from (REQ-BLBR-002).
pub const HISTORY: usize = 500;
/// Sessions asked before the daily chart's window (calendars that differ by a day still find the file).
const WINDOW_MARGIN: usize = 5;
/// Stocks read at the same time.
const PARALLEL: usize = 4;
/// A saved close within this ratio of the state's close is the same bar (the snapshot's close and the bars' can
/// differ by a late print; a split is a factor of 1.5 at least).
const SAME_CLOSE: f64 = 0.002;
/// A screen asked for the Trend in the last … : the seeder keeps going.
const WANTED_FOR: Duration = Duration::from_secs(5 * 60);
/// Wait before trying a failed stock again.
const RETRY: Duration = Duration::from_secs(10 * 60);
/// The saved file, in the market-data cache folder. "Clear cache" leaves it (it deletes the stored bars): a state
/// that no longer matches the history is computed again on its own.
const FILE: &str = "screener_blbr.json";

/// One stock's saved state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The session the state ends on and its close.
    pub date: NaiveDate,
    pub close: f64,
    /// `State::to_saved`.
    pub state: Vec<f64>,
    /// The session the rule was seeded from: the state is the rule over the stored bars from it to `date`.
    #[serde(default)]
    pub seed_from: Option<NaiveDate>,
    /// The state was seeded from the stored daily bars shared with the chart (false: from the 500 bars downloaded
    /// before the store was shared; computed again from the store after the stocks without a Trend).
    #[serde(default)]
    pub archived: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    version: u32,
    stocks: HashMap<String, Entry>,
}

/// The saved states, by the state file's ticker (the source's spelling).
#[derive(Default)]
pub struct Store {
    path: Option<PathBuf>,
    pub stocks: HashMap<String, Entry>,
}

impl Store {
    /// The states of the saved file; none when it is missing, unreadable or of another version.
    pub fn open(path: Option<PathBuf>) -> Store {
        let f = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<File>(&b).ok())
            .filter(|f| f.version == opentrader_blbr::VERSION)
            .unwrap_or_default();
        Store { path, stocks: f.stocks }
    }

    fn write(&self) {
        let Some(path) = &self.path else { return };
        let file = File { version: opentrader_blbr::VERSION, stocks: self.stocks.clone() };
        let Ok(bytes) = serde_json::to_vec(&file) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Written aside, then moved: a crash leaves the old file whole.
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// A saved state that is good for session `d` with close `close`.
fn usable(e: &Entry, d: NaiveDate, close: Option<f64>) -> Option<State> {
    let s = State::from_saved(&e.state)?;
    (e.date == d && close.is_none_or(|c| same_close(e.close, c))).then_some(s)
}

fn same_close(a: f64, b: f64) -> bool {
    b > 0.0 && ((a - b) / b).abs() <= SAME_CLOSE
}

/// The Trend values a table joins: per state row, the state at D and D's close.
pub struct Trend {
    pub asof: NaiveDate,
    rows: Vec<Option<(State, f64)>>,
}

impl Trend {
    /// The values of the stocks of `state` whose saved state is at its session.
    pub fn of(state: &StateFile, store: &Store) -> Trend {
        let rows = state
            .tickers
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let e = store.stocks.get(t)?;
                Some((usable(e, state.asof, state.num("close", i))?, e.close))
            })
            .collect();
        Trend { asof: state.asof, rows }
    }

    /// Stocks with a Trend.
    pub fn count(&self) -> usize {
        self.rows.iter().filter(|r| r.is_some_and(|(s, _)| s.trend().is_some())).count()
    }
}

/// The value of field `key` (`blbr.signed` …) for `row`: the saved state at D for a row showing D, a copy stepped
/// with the live bar for a row showing the session after D (REQ-BLBR-010.A4).
pub fn value(t: &Table, row: &Row, key: &str) -> Option<f64> {
    let trend = t.blbr.as_ref()?;
    let &(state, close) = trend.rows.get(row.st?)?.as_ref()?;
    let (s, close) = match row.join {
        Join::Missing => return None,
        Join::AtClose => (state, close),
        Join::Step => {
            let m = &row.m;
            if m.high <= 0.0 || m.low <= 0.0 || m.last <= 0.0 {
                (state, close)
            } else {
                let mut s = state;
                s.step(m.high, m.low, m.last);
                (s, m.last)
            }
        }
    };
    opentrader_blbr::fields(&s, close).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// The snapshot's bar of session D for a row that shows it closed, and the session before's close.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapBar {
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub prev_close: Option<f64>,
}

/// What one stock needs to be at session `d`.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Its saved state is good.
    Nothing,
    /// One session on: its saved state stepped with the snapshot's bar, no bars read.
    Step(SnapBar),
    /// The state from the stored daily bars (read from the shared store; downloaded first when they are not there).
    Load,
}

/// What `entry` needs to reach session `d` whose close (from the daily state) is `close`; `snap` is the snapshot's
/// bar of `d` when it shows `d` closed.
fn plan(entry: Option<&Entry>, d: NaiveDate, close: Option<f64>, snap: Option<SnapBar>) -> Plan {
    let Some(e) = entry.filter(|e| e.archived) else { return Plan::Load };
    if usable(e, d, close).is_some() {
        return Plan::Nothing;
    }
    match snap {
        // The previous session's state, the same units (no split since: the snapshot's previous close is the saved
        // close), and the snapshot's close is the state's.
        Some(b)
            if e.date < d
                && crate::screener::clock::prev_trading_day(d) == Some(e.date)
                && b.prev_close.is_none_or(|pc| same_close(e.close, pc))
                && close.is_none_or(|c| same_close(b.c, c))
                && State::from_saved(&e.state).is_some() =>
        {
            Plan::Step(b)
        }
        _ => Plan::Load,
    }
}

/// `e`'s state stepped with the snapshot's bar of `d`.
fn stepped(e: &Entry, b: SnapBar, d: NaiveDate) -> Option<Entry> {
    let mut s = State::from_saved(&e.state)?;
    s.step(b.h, b.l, b.c);
    Some(Entry { date: d, close: b.c, state: s.to_saved().to_vec(), seed_from: e.seed_from, archived: true })
}

fn day_of(c: &Candle) -> Option<NaiveDate> {
    // A daily bar starts at New York midnight: its New York date is the session's.
    crate::data::trading_calendar::ny_date(c.time as i64)
}

/// The state over the daily `candles` (oldest first) up to session `d`: from `seed_from` when given, else from the
/// newest `HISTORY` bars. A series that ends before `d` (the store holds closed sessions; `d` can be today after the
/// close) takes the snapshot's bar of `d`; none without it, or without a bar.
fn trend_from(candles: &[Candle], seed_from: Option<NaiveDate>, d: NaiveDate, snap: Option<SnapBar>) -> Option<Entry> {
    let mut bars: Vec<(NaiveDate, f64, f64, f64)> =
        candles.iter().filter_map(|c| Some((day_of(c)?, c.high, c.low, c.close))).filter(|b| b.0 <= d).collect();
    if bars.last().is_none_or(|b| b.0 < d) {
        let b = snap?;
        bars.push((d, b.h, b.l, b.c));
    }
    let end = bars.len();
    let start = match seed_from {
        Some(s) => bars.partition_point(|b| b.0 < s),
        None => end.saturating_sub(HISTORY),
    }
    .min(end - 1);
    let s = opentrader_blbr::run(bars[start..].iter().map(|b| (b.1, b.2, b.3)));
    Some(Entry { date: d, close: bars[end - 1].3, state: s.to_saved().to_vec(), seed_from: Some(bars[start].0), archived: true })
}

/// The first session the seeder asks for: a few sessions before the daily chart's window (`DIVIDEND_BASIS_DAYS`
/// sessions to yesterday), so the chart's later loads lie in the file the seeder writes, and the gateway's floor.
async fn window_from() -> NaiveDate {
    let end = crate::data::trading_calendar::ny_today() - chrono::Duration::days(1);
    let days = crate::data::trading_calendar::trading_days_before(end, crate::history::DIVIDEND_BASIS_DAYS as usize + WINDOW_MARGIN);
    let first = days.first().copied().unwrap_or(end);
    let floor = crate::data::provider::entitlements::history_floor(crate::data::interval::BarUnit::Day).await;
    floor.map_or(first, |f| first.max(f))
}

/// The background seeder and the saved states (one per app).
pub struct Seeder {
    store: Mutex<Store>,
    /// When a screen last asked for the Trend, and its stocks (the source's spelling, largest first): the only ones
    /// seeded. Several screens' lists add up while they ask.
    wanted: Mutex<Option<Instant>>,
    universe: Mutex<(Option<Instant>, Vec<String>)>,
    running: AtomicBool,
    /// Bumped when saved states change: the table takes a new `Trend`.
    version: AtomicU32,
    failed: Mutex<HashMap<String, Instant>>,
}

impl Default for Seeder {
    fn default() -> Self {
        Seeder {
            store: Mutex::new(Store::default()),
            wanted: Mutex::new(None),
            universe: Mutex::new((None, Vec::new())),
            running: AtomicBool::new(false),
            version: AtomicU32::new(0),
            failed: Mutex::new(HashMap::new()),
        }
    }
}

impl Seeder {
    /// The saved file, read once at start.
    pub fn load(&self) {
        let path = crate::data::cache_root().join(FILE);
        *self.store.locked() = Store::open(Some(path));
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    /// A screen asks for the Trend.
    pub fn want(&self) {
        *self.wanted.locked() = Some(Instant::now());
    }

    /// The screen's stocks are due to be listed again (at most once a minute).
    pub fn universe_due(&self) -> bool {
        self.universe.locked().0.is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
    }

    /// The screen's stocks (app spelling, largest first), added to those of the other screens asking.
    pub fn set_universe(&self, tickers: Vec<String>) {
        let mut u = self.universe.locked();
        // A list from before the last pause of all screens is dropped.
        if u.0.is_none_or(|t| t.elapsed() >= WANTED_FOR) {
            u.1.clear();
        }
        let mut have: std::collections::HashSet<String> = u.1.iter().cloned().collect();
        for t in tickers {
            let s = crate::data::ticker_case::to_source(t.rsplit(':').next().unwrap_or(&t));
            if have.insert(s.clone()) {
                u.1.push(s);
            }
        }
        u.0 = Some(Instant::now());
    }

    fn wanted(&self) -> bool {
        self.wanted.locked().is_some_and(|t| t.elapsed() < WANTED_FOR)
    }

    pub fn version(&self) -> u32 {
        self.version.load(Ordering::SeqCst)
    }

    /// The Trend of `state`'s session from the saved states.
    pub fn trend(&self, state: &StateFile) -> Trend {
        Trend::of(state, &self.store.locked())
    }

    /// Start the background work when it is due: a screen asks for the Trend and none is running.
    pub fn start(self: &Arc<Self>, state: Option<Arc<StateFile>>, table: Arc<Table>) {
        let Some(state) = state else { return };
        if !self.wanted() || self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        crate::rt::spawn(async move {
            me.clone().work(state, table).await;
            me.running.store(false, Ordering::SeqCst);
        });
    }

    /// Bring the screen's stocks to the state's session: a step with the snapshot's bar where it does, else the state
    /// from the shared store, `PARALLEL` stocks at a time, downloads within the day's allowance.
    async fn work(self: Arc<Self>, state: Arc<StateFile>, table: Arc<Table>) {
        let d = state.asof;
        // The snapshot's bar of session d, for the rows that show it closed.
        let today = crate::screener::clock::ny_date_ms(chrono::Utc::now().timestamp_millis() as f64);
        let snaps: HashMap<String, SnapBar> = table
            .rows
            .iter()
            .filter(|r| r.day == Some(d) && (today != Some(d) || session_over()) && r.m.high > 0.0 && r.m.low > 0.0 && r.m.last > 0.0)
            .map(|r| {
                let m = &r.m;
                (crate::data::ticker_case::to_source(&m.ticker), SnapBar { h: m.high, l: m.low, c: m.last, prev_close: m.prev_close })
            })
            .collect();
        // Only the screen's stocks, in its order (largest first).
        let universe = self.universe.locked().1.clone();
        let idx = state.index();
        let order: Vec<usize> = universe.iter().filter_map(|t| idx.get(t.as_str()).copied()).collect();

        // (ticker, the seed's first session, already has a Trend).
        let mut loads: Vec<(String, Option<NaiveDate>, bool)> = Vec::new();
        let mut steps = 0usize;
        {
            let mut store = self.store.locked();
            for &i in &order {
                let t = &state.tickers[i];
                let close = state.num("close", i);
                let e = store.stocks.get(t).cloned();
                match plan(e.as_ref(), d, close, snaps.get(t).copied()) {
                    Plan::Nothing => {}
                    Plan::Step(b) => {
                        if let Some(x) = e.as_ref().and_then(|e| stepped(e, b, d)) {
                            store.stocks.insert(t.clone(), x);
                            steps += 1;
                        }
                    }
                    Plan::Load => {
                        let has_trend = e.as_ref().is_some_and(|e| usable(e, d, close).is_some());
                        loads.push((t.clone(), e.filter(|e| e.archived).and_then(|e| e.seed_from), has_trend));
                    }
                }
            }
            if steps > 0 {
                store.write();
            }
        }
        if steps > 0 {
            self.version.fetch_add(1, Ordering::SeqCst);
        }
        let failed_recently = |t: &str| self.failed.locked().get(t).is_some_and(|at| at.elapsed() < RETRY);
        loads.retain(|(t, _, _)| !failed_recently(t));
        // The stocks without a Trend first, then those seeded before the store was shared.
        loads.sort_by_key(|(_, _, has_trend)| *has_trend);

        let from = window_from().await;
        // The newest session the store must hold for no download: d, or the session before when d is not closed
        // yet in New York's calendar (the snapshot's bar gives d).
        let ny_today = crate::data::trading_calendar::ny_today();
        let need = if d < ny_today { Some(d) } else { crate::screener::clock::prev_trading_day(d) };
        // A symbol of today's allowance shared with the chart (REQ-BLBR-010.A6): 100 short of the gateway's limit.
        let take = |t: &str| market_rest::allowance::may_read(t);

        use futures_util::stream::{self, StreamExt};
        let mut done = 0usize;
        let mut results = stream::iter(loads.into_iter().map(|(t, seed_from, _)| {
            let take = &take;
            async move {
                // No file at all: a download, decided without a request.
                if !market_rest::daily_series_on_disk(&t) && !take(&t) {
                    return (t, seed_from, None);
                }
                // The split lookup names the symbol too.
                if !take(&t) {
                    return (t, seed_from, None);
                }
                let stored = market_rest::daily_stored(&t).await;
                let covered = stored.is_some_and(|(_, to)| need.is_some_and(|n| to >= n));
                if !covered && stored.is_some() && !take(&t) {
                    return (t, seed_from, None);
                }
                // From the file's first session when there is one, so the store serves it (or downloads the tail).
                let first = stored.map_or(from, |(f, _)| f.min(from));
                (t.clone(), seed_from, Some(market_rest::fetch_daily_aggs(&t, first, d, true).await))
            }
        }))
        .buffer_unordered(PARALLEL);
        while let Some((t, seed_from, got)) = results.next().await {
            // Left for another day: no allowance.
            let Some(got) = got else { continue };
            if got.as_ref().err().is_some_and(daily_limit) {
                // The gateway's symbols for today are used up (the count is full now): stop, keep the rest queued.
                eprintln!("[screener] trend: the gateway's daily symbol limit is reached; seeding goes on after 00:00 UTC");
                break;
            }
            if !self.wanted() {
                break;
            }
            let candles = match got {
                Ok(c) => c,
                Err(err) => {
                    eprintln!("[screener] trend {t}: {err:#}");
                    self.failed.locked().insert(t, Instant::now());
                    continue;
                }
            };
            let Some(x) = trend_from(&candles, seed_from, d, snaps.get(&t).copied()) else {
                // No bar of d yet (the snapshot does not show it closed): again after RETRY.
                self.failed.locked().insert(t, Instant::now());
                continue;
            };
            self.store.locked().stocks.insert(t, x);
            done += 1;
            // The table picks the new states up every 50 stocks; the file is written as often.
            if done % 50 == 0 {
                self.store.locked().write();
                self.version.fetch_add(1, Ordering::SeqCst);
            }
        }
        if done > 0 {
            self.store.locked().write();
            self.version.fetch_add(1, Ordering::SeqCst);
        }
        market_rest::allowance::flush();
    }
}

/// The gateway refused a download because this copy read its symbols for the day.
fn daily_limit(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<crate::data::gateway::ApiError>().is_some_and(|a| a.code_text == "DAILY_TICKER_LIMIT"))
}

/// New York's regular session is over for the day (16:00).
fn session_over() -> bool {
    use chrono::Timelike;
    let ny = chrono::Utc::now().with_timezone(&chrono_tz::America::New_York);
    ny.hour() >= 16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Daily candles on New York midnights of the sessions ending at `end`, from the random walk.
    fn candles(end: NaiveDate, n: usize) -> Vec<Candle> {
        let mut days = vec![end];
        while days.len() < n {
            let p = crate::screener::clock::prev_trading_day(*days.last().unwrap()).unwrap();
            days.push(p);
        }
        days.reverse();
        let walk = opentrader_blbr::random_bars(5, n);
        days.iter()
            .zip(walk)
            .map(|(day, b)| {
                let t = day.and_hms_opt(0, 0, 0).unwrap().and_local_timezone(chrono_tz::America::New_York).unwrap().timestamp();
                Candle { time: t as f64, open: b[1], high: b[2], low: b[3], close: b[4], volume: b[5] }
            })
            .collect()
    }

    fn run_on(c: &[Candle]) -> State {
        opentrader_blbr::run(c.iter().map(|c| (c.high, c.low, c.close)))
    }

    fn snap(c: &Candle, prev_close: f64) -> SnapBar {
        SnapBar { h: c.high, l: c.low, c: c.close, prev_close: Some(prev_close) }
    }

    /// REQ-BLBR-010.A1: a stock without a state loads the stored bars; the state from the newest 500; nothing to do
    /// after.
    #[test]
    fn a_seeded_stock_gets_the_fields() {
        let end = d(2026, 12, 22);
        let c = candles(end, 700);
        assert_eq!(plan(None, end, Some(c[699].close), None), Plan::Load);
        let e = trend_from(&c, None, end, None).unwrap();
        assert_eq!((e.date, e.close, e.archived), (end, c[699].close, true));
        assert_eq!(State::from_saved(&e.state).unwrap(), run_on(&c[200..]));
        assert_eq!(plan(Some(&e), end, Some(e.close), None), Plan::Nothing);
    }

    /// REQ-BLBR-010.A2: one session on, the snapshot's closed bar steps the saved state without reading bars; more
    /// sessions on, the state is computed again from the store from the same first session.
    #[test]
    fn the_next_session_steps_from_the_snapshot() {
        let c = candles(d(2026, 12, 22), 700);
        let e = trend_from(&c[..699], None, d(2026, 12, 21), None).unwrap();
        let b = snap(&c[699], c[698].close);
        assert_eq!(plan(Some(&e), d(2026, 12, 22), Some(c[699].close), Some(b)), Plan::Step(b));
        let x = stepped(&e, b, d(2026, 12, 22)).unwrap();
        assert_eq!(State::from_saved(&x.state).unwrap(), run_on(&c[199..]));
        let old = trend_from(&c[..698], None, d(2026, 12, 18), None).unwrap();
        assert_eq!(plan(Some(&old), d(2026, 12, 22), Some(c[699].close), Some(b)), Plan::Load);
        let y = trend_from(&c, old.seed_from, d(2026, 12, 22), None).unwrap();
        assert_eq!(State::from_saved(&y.state).unwrap(), run_on(&c[198..]));
    }

    /// REQ-BLBR-010.A3: a split (the state's close, or the snapshot's previous close, against the saved close) or
    /// another rule version computes the state again from the store.
    #[test]
    fn a_split_seeds_again() {
        let end = d(2026, 12, 22);
        let c = candles(end, 600);
        let e = trend_from(&c, None, end, None).unwrap();
        assert_eq!(plan(Some(&e), end, Some(e.close / 4.0), None), Plan::Load);
        let next = candles(d(2026, 12, 23), 601);
        let b = snap(&next[600], e.close / 2.0);
        assert_eq!(plan(Some(&e), d(2026, 12, 23), None, Some(b)), Plan::Load);
        let mut bad = e.clone();
        bad.state[0] = 99.0;
        assert_eq!(plan(Some(&bad), end, None, None), Plan::Load);
    }

    /// REQ-BLBR-010.A4: during the next session the live bar steps a copy of the saved state.
    #[test]
    fn the_live_bar_steps_the_saved_state() {
        let end = d(2026, 12, 21);
        let e = trend_from(&candles(end, 600), None, end, None).unwrap();
        let s = State::from_saved(&e.state).unwrap();
        let (bull, _) = s.levels().unwrap();
        let mut live = s;
        live.step(bull * 1.05, bull * 0.99, bull * 1.04);
        assert_eq!(live.trend().map(|(_, ago)| ago), Some(0));
        assert!(live.trend().unwrap().0 > 0, "a close above Bull is a BL signal");
    }

    /// REQ-BLBR-012.A2: the store holds closed sessions; a session closed today takes the snapshot's bar, and
    /// without it there is no state yet.
    #[test]
    fn a_session_closed_today_takes_the_snapshot_bar() {
        let c = candles(d(2026, 12, 23), 600);
        let b = snap(&c[599], c[598].close);
        let e = trend_from(&c[..599], None, d(2026, 12, 23), Some(b)).unwrap();
        assert_eq!(State::from_saved(&e.state).unwrap(), run_on(&c[100..]));
        assert!(trend_from(&c[..599], None, d(2026, 12, 23), None).is_none());
    }

    /// A stock seeded before the store was shared keeps its Trend and is computed again from the store later.
    #[test]
    fn a_state_without_bars_downloads_its_history() {
        let e = Entry { date: d(2026, 12, 22), close: 10.0, state: State::default().to_saved().to_vec(), seed_from: None, archived: false };
        assert_eq!(plan(Some(&e), d(2026, 12, 22), Some(10.0), None), Plan::Load);
    }
}
