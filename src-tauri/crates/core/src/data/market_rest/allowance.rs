//! The gateway's daily symbol allowance (specs/daily-series-cache.md REQ-DSER-003): a copy of the app reads at most
//! `LIMIT` different symbols per UTC day, every part of the app together (`DAILY_TICKER_LIMIT`). Each request naming
//! one ticker (bars, splits, dividends, news, details, fundamentals…) counts its ticker once a day here; requests over
//! the whole market (the snapshot, the daily state) name none. The count is kept in a file, so a restart keeps it, and
//! it is full when the gateway says the limit is reached. Background work (the Blbr seeder) reads a new symbol only
//! while the count is `RESERVE` short of the limit: the rest is the chart's.
use crate::sync::LockExt;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Different symbols per UTC day.
pub const LIMIT: usize = 5_000;
/// Symbols background work leaves to the chart.
pub const RESERVE: usize = 100;
const FILE: &str = "gateway_symbols.json";
/// The file is written at most this often while symbols are counted (and at every `flush`).
const WRITE_EVERY: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    day: Option<NaiveDate>,
    symbols: Vec<String>,
    #[serde(default)]
    reached: bool,
}

/// One UTC day's count.
pub struct Allowance {
    path: Option<PathBuf>,
    day: Option<NaiveDate>,
    symbols: BTreeSet<String>,
    reached: bool,
    loaded: bool,
    dirty: bool,
    written: Option<Instant>,
}

impl Allowance {
    pub const fn new(path: Option<PathBuf>) -> Allowance {
        Allowance { path, day: None, symbols: BTreeSet::new(), reached: false, loaded: false, dirty: false, written: None }
    }

    /// The count of `today`: read from the file once, emptied on a new day.
    fn roll(&mut self, today: NaiveDate) {
        if !self.loaded {
            self.loaded = true;
            if self.path.is_none() {
                self.path = Some(crate::data::cache_root().join(FILE));
            }
            let saved = self
                .path
                .as_ref()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
                .unwrap_or_default();
            if saved.day == Some(today) {
                self.symbols = saved.symbols.into_iter().collect();
                self.reached = saved.reached;
                self.day = Some(today);
            }
        }
        if self.day != Some(today) {
            self.day = Some(today);
            self.symbols.clear();
            self.reached = false;
            self.dirty = true;
        }
    }

    /// A request for `symbol` goes out.
    pub fn note(&mut self, today: NaiveDate, symbol: &str) {
        self.roll(today);
        if self.symbols.insert(symbol.to_string()) {
            self.dirty = true;
            if self.written.is_none_or(|w| w.elapsed() >= WRITE_EVERY) {
                self.flush();
            }
        }
    }

    /// The gateway said the day's symbols are used up.
    pub fn reached(&mut self, today: NaiveDate) {
        self.roll(today);
        if !self.reached {
            self.reached = true;
            self.dirty = true;
            self.flush();
        }
    }

    /// Different symbols read today (the limit once the gateway said it is reached).
    pub fn used(&mut self, today: NaiveDate) -> usize {
        self.roll(today);
        if self.reached {
            LIMIT
        } else {
            self.symbols.len()
        }
    }

    /// Background work may read `symbol` today: it was read already (no new symbol), or the count is `RESERVE`
    /// short of the limit.
    pub fn may_read(&mut self, today: NaiveDate, symbol: &str) -> bool {
        self.roll(today);
        self.symbols.contains(symbol) || self.used(today) < LIMIT - RESERVE
    }

    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = &self.path else { return };
        let saved = Saved { day: self.day, symbols: self.symbols.iter().cloned().collect(), reached: self.reached };
        let Ok(bytes) = serde_json::to_vec(&saved) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok() {
            self.dirty = false;
        }
        self.written = Some(Instant::now());
    }
}

static TODAY: Mutex<Allowance> = Mutex::new(Allowance::new(None));

fn utc_today() -> NaiveDate {
    chrono::Utc::now().date_naive()
}

/// The ticker a request names: the segment after `bars/`, `snapshot/`, `tickers/`, `fundamentals/`, `filings/` or
/// `segments/`, else its `ticker` parameter; none for the whole market.
pub fn symbol_of(path: &str, query: &[(&str, String)]) -> Option<String> {
    const PER_TICKER: [&str; 6] = ["bars", "snapshot", "tickers", "fundamentals", "filings", "segments"];
    let mut parts = path.split('/');
    let head = parts.next()?;
    if PER_TICKER.contains(&head) {
        let t = parts.next().filter(|t| !t.is_empty())?;
        let t = percent_encoding::percent_decode_str(t).decode_utf8_lossy().into_owned();
        return Some(t);
    }
    query.iter().find(|(k, _)| *k == "ticker").map(|(_, v)| v.clone()).filter(|v| !v.is_empty())
}

/// Count the request's ticker (none for a market-wide request).
pub fn note(path: &str, query: &[(&str, String)]) {
    if let Some(t) = symbol_of(path, query) {
        TODAY.locked().note(utc_today(), &t);
    }
}

pub fn reached() {
    TODAY.locked().reached(utc_today());
}

pub fn used() -> usize {
    TODAY.locked().used(utc_today())
}

pub fn may_read(symbol: &str) -> bool {
    TODAY.locked().may_read(utc_today(), symbol)
}

pub fn flush() {
    TODAY.locked().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("allowance-{name}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    /// REQ-DSER-003.A1: a ticker counts once a day, whatever asks for it; a new UTC day starts at zero.
    #[test]
    fn a_symbol_counts_once_a_day() {
        let mut a = Allowance::new(Some(temp("once")));
        a.note(d(23), "AAPL");
        a.note(d(23), "AAPL");
        a.note(d(23), "MSFT");
        assert_eq!(a.used(d(23)), 2);
        assert_eq!(a.used(d(24)), 0);
    }

    /// REQ-DSER-003.A2: background work stops `RESERVE` short of the limit, except for symbols already read today.
    #[test]
    fn background_work_leaves_the_reserve() {
        let mut a = Allowance::new(Some(temp("reserve")));
        for i in 0..LIMIT - RESERVE - 1 {
            a.note(d(23), &format!("T{i}"));
        }
        assert!(a.may_read(d(23), "NEW1"));
        a.note(d(23), "NEW1");
        assert!(!a.may_read(d(23), "NEW2"));
        assert!(a.may_read(d(23), "T5"));
        assert!(a.may_read(d(24), "NEW2"));
    }

    /// REQ-DSER-003.A3: the gateway's "limit reached" fills the count; a restart keeps the day's count.
    #[test]
    fn the_count_survives_a_restart_and_the_gateway_fills_it() {
        let p = temp("restart");
        let mut a = Allowance::new(Some(p.clone()));
        a.note(d(23), "AAPL");
        a.note(d(23), "MSFT");
        a.flush();
        let mut b = Allowance::new(Some(p.clone()));
        assert_eq!(b.used(d(23)), 2);
        b.reached(d(23));
        assert_eq!(Allowance::new(Some(p.clone())).used(d(23)), LIMIT);
        assert!(!Allowance::new(Some(p.clone())).may_read(d(23), "NEW"));
        assert!(Allowance::new(Some(p.clone())).may_read(d(23), "AAPL"));
        let _ = std::fs::remove_file(p);
    }

    /// REQ-DSER-003.A4: single-ticker requests name their ticker; market-wide ones none.
    #[test]
    fn requests_name_their_ticker() {
        assert_eq!(symbol_of("bars/AAPL", &[]), Some("AAPL".into()));
        assert_eq!(symbol_of("tickers/BRK.B/renames", &[]), Some("BRK.B".into()));
        assert_eq!(symbol_of("splits", &[("ticker", "NVDA".into())]), Some("NVDA".into()));
        assert_eq!(symbol_of("snapshot", &[("tickers", "A,B".into())]), None);
        assert_eq!(symbol_of("tickers", &[("search", "app".into())]), None);
        assert_eq!(symbol_of("daily/2026-12-22", &[]), None);
    }
}
