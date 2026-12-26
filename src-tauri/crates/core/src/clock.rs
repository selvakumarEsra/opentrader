/*
 * The server clock (#422): the time of the servers the data comes from, so a computer whose clock is wrong still
 * shows the right countdown, market status and session day, and stamps live data on the right bar.
 *
 * The gateway puts its time on every answer and on its live socket's status messages; the owner's market data hub on
 * every Market API answer (`X-Server-Time`, specs/india-hub-market.md REQ-INHUB-007); a plugin can send its server's
 * (`data.serverTime`). Each server's time is kept apart: from its first one on it runs on the monotonic clock, so a
 * change of the computer's clock does not move it. A later time only moves it forward: a time left its server before
 * it arrived here, so it is behind, never ahead. Ten minutes after it was set, the next time sets it again, so the
 * monotonic clock's drift does not pile up.
 *
 * The time a symbol reads follows the server it reads (specs/upstream-sync.md REQ-UPS-006): an Indian symbol's is the
 * hub's, every other one (and the time not tied to a symbol) the gateway's. When that server has given no time, the
 * other one's is used, then a plugin's, then the computer's clock. A plugin's time counts only when neither server
 * gave one for ten minutes.
 */
use crate::sync::LockExt;
use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Where the time came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Gateway,
    Hub,
    Plugin,
}

/// Whose time a reading follows: the hub's Indian symbols, or everything else (the gateway's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Market {
    India,
    Other,
}

/// The exchanges whose symbols read the hub's time (INDIA-DOC's).
pub const INDIAN_EXCHANGES: [&str; 7] = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];

impl Market {
    /// The market of a symbol (`NSE:RELIANCE`, `NASDAQ:AAPL`, `AAPL`).
    pub fn of(symbol: &str) -> Market {
        match symbol.trim().split_once(':') {
            Some((e, _)) if INDIAN_EXCHANGES.contains(&e.trim().to_ascii_uppercase().as_str()) => Market::India,
            _ => Market::Other,
        }
    }

    /// The servers in the order this market takes their time.
    fn servers(self) -> [Source; 2] {
        match self {
            Market::India => [Source::Hub, Source::Gateway],
            Market::Other => [Source::Gateway, Source::Hub],
        }
    }
}

/// The time of one market: UNIX milliseconds, how far the computer's clock is behind it, and where its time came
/// from (none: the computer's clock).
#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MarketReading {
    pub now: f64,
    pub offset: f64,
    pub source: Option<Source>,
}

/// The clock now: the time of US and other symbols (and of what is tied to no symbol), and `india` the time of the
/// Indian symbols.
#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub now: f64,
    pub offset: f64,
    pub source: Option<Source>,
    pub india: MarketReading,
}

/// How long a set time stands before the next one sets it again, and how long a server's time keeps plugins' out.
const HOLD: Duration = Duration::from_secs(600);
/// The smallest change of the offset that listeners hear of.
const NOTICE_MS: f64 = 1000.0;
/// Times before 2017: not a clock (a test value, seconds sent as milliseconds).
const EARLIEST_MS: f64 = 1.5e12;

#[derive(Clone, Copy)]
struct Set {
    /// The server's time at `at`.
    ms: f64,
    at: Instant,
    /// When it was last set (not moved forward).
    since: Instant,
    /// When the server last gave its time.
    heard: Instant,
}

impl Set {
    fn now(&self, at: Instant) -> f64 {
        self.ms + at.saturating_duration_since(self.at).as_secs_f64() * 1000.0
    }
}

#[derive(Default)]
struct Clock {
    /// One per source: gateway, hub, plugin.
    sets: [Option<Set>; 3],
    /// The offsets listeners last heard of: other symbols', Indian symbols'.
    told: [Option<f64>; 2],
}

fn slot(source: Source) -> usize {
    match source {
        Source::Gateway => 0,
        Source::Hub => 1,
        Source::Plugin => 2,
    }
}

impl Clock {
    /// The set a market reads at `at`: its own server's, else the other server's, else a plugin's. A plugin's time
    /// taken after the servers went quiet for ten minutes is newer than theirs and wins.
    fn chosen(&self, market: Market) -> Option<(Source, &Set)> {
        let server = market.servers().into_iter().find_map(|s| self.sets[slot(s)].as_ref().map(|set| (s, set)));
        let plugin = self.sets[slot(Source::Plugin)].as_ref().map(|set| (Source::Plugin, set));
        match (server, plugin) {
            (Some(s), Some(p)) if p.1.heard > s.1.heard => Some(p),
            (Some(s), _) => Some(s),
            (None, p) => p,
        }
    }

    fn now_for(&self, market: Market, at: Instant, system: f64) -> f64 {
        self.chosen(market).map_or(system, |(_, s)| s.now(at))
    }

    fn now(&self, at: Instant, system: f64) -> f64 {
        self.now_for(Market::Other, at, system)
    }

    /// Take a server's time `ms` that arrived at `at`, when the computer's clock read `system`. True when an offset
    /// moved enough to tell the listeners.
    fn observe(&mut self, ms: f64, source: Source, at: Instant, system: f64) -> bool {
        if !(ms.is_finite() && ms >= EARLIEST_MS) {
            return false;
        }
        if source == Source::Plugin {
            let server_heard = [Source::Gateway, Source::Hub]
                .into_iter()
                .filter_map(|s| self.sets[slot(s)].map(|set| set.heard))
                .any(|h| at.saturating_duration_since(h) < HOLD);
            if server_heard {
                return false;
            }
        }
        let kept = &mut self.sets[slot(source)];
        match kept {
            Some(s) if at.saturating_duration_since(s.since) < HOLD => {
                if ms > s.now(at) {
                    (s.ms, s.at) = (ms, at);
                }
                s.heard = at;
            }
            _ => *kept = Some(Set { ms, at, since: at, heard: at }),
        }
        let mut tell = false;
        for (i, market) in [Market::Other, Market::India].into_iter().enumerate() {
            let offset = self.now_for(market, at, system) - system;
            if self.told[i].is_none_or(|t| (offset - t).abs() >= NOTICE_MS) {
                self.told[i] = Some(offset);
                tell = true;
            }
        }
        tell
    }

    fn market_reading(&self, market: Market, at: Instant, system: f64) -> MarketReading {
        let now = self.now_for(market, at, system);
        MarketReading { now, offset: now - system, source: self.chosen(market).map(|(s, _)| s) }
    }

    fn reading(&self, at: Instant, system: f64) -> Reading {
        let other = self.market_reading(Market::Other, at, system);
        Reading { now: other.now, offset: other.offset, source: other.source, india: self.market_reading(Market::India, at, system) }
    }
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock { sets: [None, None, None], told: [None, None] });
static LISTENER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// The computer's clock, UNIX milliseconds.
pub fn system_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// The server time of what is tied to no Indian symbol, UNIX milliseconds.
pub fn now_ms() -> f64 {
    CLOCK.locked().now(Instant::now(), system_ms())
}

/// The server time a market's symbols read, UNIX milliseconds.
pub fn now_ms_for(market: Market) -> f64 {
    CLOCK.locked().now_for(market, Instant::now(), system_ms())
}

/// The server time as a date-time.
pub fn utc() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(now_ms() as i64).unwrap_or_else(chrono::Utc::now)
}

/// A market's server time as a date-time.
pub fn utc_for(market: Market) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(now_ms_for(market) as i64).unwrap_or_else(chrono::Utc::now)
}

/// The server time, whole UNIX seconds.
pub fn now() -> f64 {
    (now_ms() / 1000.0).floor()
}

/// A market's server time, whole UNIX seconds.
pub fn now_for(market: Market) -> f64 {
    (now_ms_for(market) / 1000.0).floor()
}

pub fn reading() -> Reading {
    CLOCK.locked().reading(Instant::now(), system_ms())
}

/// A server's time (UNIX milliseconds), just received.
pub fn observe(ms: f64, source: Source) {
    let tell = CLOCK.locked().observe(ms, source, Instant::now(), system_ms());
    if tell {
        if let Some(f) = LISTENER.get() {
            f();
        }
    }
}

/// The time an answer's `X-Server-Time` header gives: UNIX milliseconds, None when missing or not a number.
pub fn header_ms(value: Option<&str>) -> Option<f64> {
    value?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Called when the offset moves by a second or more (the desktop app tells its windows and the plugins). Once.
pub fn on_change(f: impl Fn() + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(f));
}

/// The servers' time on an answer (`X-Server-Time`, UNIX milliseconds).
pub const HEADER: &str = "x-server-time";

#[cfg(test)]
mod tests {
    use super::*;

    const T: f64 = 1_800_000_000_000.0;

    #[test]
    fn the_first_time_sets_it_and_it_runs_on() {
        let mut c = Clock::default();
        let at = Instant::now();
        assert_eq!(c.now(at, 5.0), 5.0, "the computer's clock until a time comes");
        assert!(c.observe(T, Source::Gateway, at, T - 120_000.0));
        assert_eq!(c.now(at + Duration::from_secs(3), 0.0), T + 3000.0);
        let r = c.reading(at, T - 120_000.0);
        assert_eq!((r.offset, r.source), (120_000.0, Some(Source::Gateway)));
    }

    #[test]
    fn later_times_only_move_it_forward_until_it_is_set_again() {
        let mut c = Clock::default();
        let at = Instant::now();
        c.observe(T, Source::Gateway, at, T);
        assert!(!c.observe(T - 400.0, Source::Gateway, at + Duration::from_secs(1), T + 1000.0));
        assert_eq!(c.now(at + Duration::from_secs(1), T), T + 1000.0, "an older time does not move it back");
        c.observe(T + 1300.0, Source::Gateway, at + Duration::from_secs(1), T);
        assert_eq!(c.now(at + Duration::from_secs(1), T), T + 1300.0, "a later one moves it forward");
        let later = at + HOLD + Duration::from_secs(1);
        c.observe(T, Source::Gateway, later, T);
        assert_eq!(c.now(later, T), T, "ten minutes on, the next time sets it again");
    }

    #[test]
    fn the_gateway_comes_first() {
        let mut c = Clock::default();
        let at = Instant::now();
        c.observe(T, Source::Plugin, at, T);
        assert_eq!(c.reading(at, T).source, Some(Source::Plugin), "a plugin's time without the gateway");
        c.observe(T + 50.0, Source::Gateway, at, T);
        c.observe(T + 9000.0, Source::Plugin, at + Duration::from_secs(60), T);
        assert_eq!(c.reading(at, T).source, Some(Source::Gateway));
        assert_eq!(c.now(at + Duration::from_secs(60), T), T + 50.0 + 60_000.0, "a plugin's time is left out");
        let later = at + HOLD + Duration::from_secs(1);
        c.observe(T + 9000.0, Source::Plugin, later, T);
        assert_eq!(c.reading(later, T).source, Some(Source::Plugin), "after ten minutes without the gateway");
    }

    #[test]
    fn small_moves_are_not_told_and_bad_times_are_left_out() {
        let mut c = Clock::default();
        let at = Instant::now();
        assert!(!c.observe(f64::NAN, Source::Gateway, at, T));
        assert!(!c.observe(1_800_000_000.0, Source::Gateway, at, T), "seconds, not milliseconds");
        assert!(c.observe(T, Source::Gateway, at, T));
        assert!(!c.observe(T + 500.0, Source::Gateway, at, T));
        assert!(c.observe(T + 1500.0, Source::Gateway, at, T));
    }

    // specs/india-hub-market.md REQ-INHUB-007.A1, specs/upstream-sync.md REQ-UPS-006.A1: the hub's time alone (no
    // gateway token) moves the clock, and names `hub` as the source.
    #[test]
    fn the_hubs_time_sets_the_clock() {
        let mut c = Clock::default();
        let at = Instant::now();
        let system = T - 300_000.0;
        assert!(c.observe(T, Source::Hub, at, system));
        let r = c.reading(at, system);
        assert_eq!((r.india.now, r.india.source), (T, Some(Source::Hub)));
        assert_eq!((r.now, r.offset, r.source), (T, 300_000.0, Some(Source::Hub)), "no gateway time: the hub's");
        let mut c = Clock::default();
        c.observe(T + 3000.0, Source::Hub, at, T);
        assert_eq!(c.reading(at, T).offset, 3000.0);
    }

    // REQ-INHUB-007.A2: a missing, non-numeric or pre-2017 header leaves the clock as it is.
    #[test]
    fn bad_hub_headers_are_left_out() {
        assert_eq!(header_ms(None), None);
        assert_eq!(header_ms(Some("abc")), None);
        assert_eq!(header_ms(Some(" 1800000000000 ")), Some(T));
        let mut c = Clock::default();
        let at = Instant::now();
        assert!(!c.observe(header_ms(Some("1700000")).unwrap(), Source::Hub, at, T));
        assert_eq!(c.reading(at, 5.0).india.source, None);
        assert_eq!(c.now_for(Market::India, at, 5.0), 5.0);
    }

    // REQ-INHUB-007.A3: a plugin's time is not taken while a hub or gateway time came less than ten minutes before.
    #[test]
    fn a_hub_time_keeps_plugins_out() {
        let mut c = Clock::default();
        let at = Instant::now();
        c.observe(T, Source::Hub, at, T);
        assert!(!c.observe(T + 9000.0, Source::Plugin, at + Duration::from_secs(60), T));
        assert_eq!(c.reading(at, T).india.source, Some(Source::Hub));
        let later = at + HOLD + Duration::from_secs(1);
        c.observe(T + 9000.0, Source::Plugin, later, T);
        assert_eq!(c.reading(later, T).india.source, Some(Source::Plugin), "ten minutes without a server's time");
    }

    // REQ-INHUB-007.A4, REQ-UPS-006.A4: each market reads its own server while it answers, never the other's.
    #[test]
    fn each_market_reads_its_own_server() {
        let mut c = Clock::default();
        let at = Instant::now();
        c.observe(T, Source::Gateway, at, T);
        c.observe(T + 4000.0, Source::Hub, at, T);
        let later = at + Duration::from_secs(5);
        c.observe(T + 5000.0, Source::Gateway, later, T);
        c.observe(T + 9000.0, Source::Hub, later, T);
        assert_eq!(c.now_for(Market::of("NSE:RELIANCE"), later, 0.0), T + 9000.0);
        assert_eq!(c.now_for(Market::of("NASDAQ:AAPL"), later, 0.0), T + 5000.0);
        assert_eq!(c.now_for(Market::of("AAPL"), later, 0.0), T + 5000.0);
        let r = c.reading(later, T);
        assert_eq!((r.source, r.india.source), (Some(Source::Gateway), Some(Source::Hub)));
        // The gateway alone: Indian symbols read it until the hub answers.
        let mut c = Clock::default();
        c.observe(T, Source::Gateway, at, T);
        assert_eq!((c.now_for(Market::India, at, 0.0), c.reading(at, T).india.source), (T, Some(Source::Gateway)));
    }

    // REQ-UPS-006.A2: neither server nor plugin: the computer's clock.
    #[test]
    fn no_server_time_is_the_computers_clock() {
        let c = Clock::default();
        let at = Instant::now();
        let r = c.reading(at, T);
        assert_eq!((r.now, r.offset, r.source, r.india.now, r.india.source), (T, 0.0, None, T, None));
    }

    #[test]
    fn markets_of_symbols() {
        assert_eq!(Market::of("nse:nifty_50"), Market::India);
        assert_eq!(Market::of("MCX:CRUDEOIL"), Market::India);
        assert_eq!(Market::of("NSE:XYZ~20190315"), Market::India);
        assert_eq!(Market::of("NYSE:INFY"), Market::Other);
        assert_eq!(Market::of("INFY"), Market::Other);
    }
}
