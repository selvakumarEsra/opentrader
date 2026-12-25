/*
 * The BL/BR Trend of the screener's India rows (specs/blbr.md REQ-BLBR-002, REQ-BLBR-011). The rule is the shared
 * crate's (`opentrader-blbr`, also the app's for USA); the window computes it for one chart (src/data/blbr.ts) and one
 * fixture (src/data/__tests__/fixtures/blbr-hindzinc.json) checks both.
 *
 * A closed daily bar does not change, so each stock's rule state is kept at its last closed bar (`Saved`), with that
 * bar's time and close, and written to the plugin's folder: a refresh steps only the closed bars after it, then a
 * copy of it with the live session for the row's values. A stock without one, or whose stored bar at the saved time
 * has another close (a correction, an adjusted history), is seeded again from its newest `HISTORY` bars.
 */
use crate::Bar;
use opentrader_blbr::State;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

pub use opentrader_blbr::{pct, random_bars, FIELDS};

/// How many of the newest daily bars a stock's Trend is seeded from (REQ-BLBR-002).
pub const HISTORY: usize = 500;

/// One bar's result.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    /// The signal on this bar: its signed count (BL positive, BR negative).
    pub signal: Option<i32>,
    /// The latest signal at this bar, carried forward, and the bars since it (0 on the signal bar).
    pub latest: Option<(i32, usize)>,
    /// The levels after this bar; none before the first signal.
    pub bull: Option<f64>,
    pub bear: Option<f64>,
}

/// The rule over `bars` (`[time, open, high, low, close, volume]`, oldest first): one point per bar.
pub fn blbr(bars: &[Bar]) -> Vec<Point> {
    opentrader_blbr::blbr(bars.iter().map(hlc))
        .into_iter()
        .map(|p| Point { signal: p.signal, latest: p.latest.map(|(s, a)| (s, a as usize)), bull: p.bull, bear: p.bear })
        .collect()
}

fn hlc(b: &Bar) -> (f64, f64, f64) {
    (b[2], b[3], b[4])
}

fn to_map(s: &State, close: f64) -> BTreeMap<String, f64> {
    opentrader_blbr::fields(s, close).into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// The Trend fields of one instrument from its session bars, the rule run over the newest `HISTORY` of them: none
/// when they give no signal (REQ-BLBR-002.A2).
pub fn fields(bars: &[Bar]) -> BTreeMap<String, f64> {
    let bars = &bars[bars.len().saturating_sub(HISTORY)..];
    let Some(last) = bars.last() else { return BTreeMap::new() };
    to_map(&opentrader_blbr::run(bars.iter().map(hlc)), last[4])
}

/// A stock's state at its last closed bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// The bar's start time (seconds) and close.
    time: i64,
    close: f64,
    /// `State::to_saved`.
    state: Vec<f64>,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    stocks: HashMap<String, Entry>,
}

/// The saved states of the market's stocks (REQ-BLBR-011), kept in memory and in `path`.
pub struct Saved {
    path: Option<PathBuf>,
    stocks: Mutex<HashMap<String, Entry>>,
    dirty: Mutex<bool>,
}

impl Saved {
    /// The states saved in `path`; none when it is missing, unreadable or of another version (REQ-BLBR-011.A4).
    pub fn open(path: Option<PathBuf>) -> Self {
        let stocks = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<File>(&b).ok())
            .filter(|f| f.version == opentrader_blbr::VERSION)
            .map(|f| f.stocks)
            .unwrap_or_default();
        Saved { path, stocks: Mutex::new(stocks), dirty: Mutex::new(false) }
    }

    /// The Trend fields of `symbol` from its session bars (`closed`: the bars before today, oldest first; `live`:
    /// today's session bar, when it traded). Steps the saved state with the closed bars after it and keeps it at
    /// the last of them; seeds it again when there is none or its bar changed.
    pub fn fields(&self, symbol: &str, closed: &[Bar], live: Option<&Bar>) -> BTreeMap<String, f64> {
        let Some(last) = closed.last() else {
            return live.map_or_else(BTreeMap::new, |b| fields(std::slice::from_ref(b)));
        };
        let mut stocks = self.stocks.lock().unwrap_or_else(|e| e.into_inner());
        let held = stocks.get(symbol).and_then(|e| {
            let state = State::from_saved(&e.state)?;
            // The saved bar must still be the stored one (REQ-BLBR-011.A3).
            let at = closed.binary_search_by(|b| (b[0] as i64).cmp(&e.time)).ok()?;
            (closed[at][4] == e.close).then_some((state, at + 1))
        });
        let state = match held {
            Some((mut s, from)) => {
                for b in &closed[from..] {
                    let (h, l, c) = hlc(b);
                    s.step(h, l, c);
                }
                s
            }
            None => opentrader_blbr::run(closed[closed.len().saturating_sub(HISTORY)..].iter().map(hlc)),
        };
        let entry = Entry { time: last[0] as i64, close: last[4], state: state.to_saved().to_vec() };
        if stocks.get(symbol) != Some(&entry) {
            stocks.insert(symbol.to_string(), entry);
            *self.dirty.lock().unwrap_or_else(|e| e.into_inner()) = true;
        }
        drop(stocks);
        let mut now = state;
        let close = match live {
            Some(b) => {
                let (h, l, c) = hlc(b);
                now.step(h, l, c);
                c
            }
            None => last[4],
        };
        to_map(&now, close)
    }

    /// The start time of `symbol`'s saved bar, when it has one: the bars to read go back to it.
    pub fn time_of(&self, symbol: &str) -> Option<i64> {
        self.stocks.lock().unwrap_or_else(|e| e.into_inner()).get(symbol).map(|e| e.time)
    }

    /// Writes the states when they changed since the last write.
    pub fn flush(&self) {
        let Some(path) = &self.path else { return };
        {
            let mut d = self.dirty.lock().unwrap_or_else(|e| e.into_inner());
            if !*d {
                return;
            }
            *d = false;
        }
        let file = File { version: opentrader_blbr::VERSION, stocks: self.stocks.lock().unwrap_or_else(|e| e.into_inner()).clone() };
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../../../src/data/__tests__/fixtures/blbr-hindzinc.json")).unwrap()
    }

    fn label(signed: i32) -> String {
        format!("{}{}", if signed > 0 { "Bl" } else { "Br" }, signed.abs())
    }

    fn closes(c: &[f64]) -> Vec<Bar> {
        c.iter().enumerate().map(|(i, c)| [i as f64, *c, c + 1.0, c - 1.0, *c, 0.0]).collect()
    }

    fn labels(bars: &[Bar]) -> Vec<String> {
        blbr(bars).iter().filter_map(|p| p.signal.map(label)).collect()
    }

    /// REQ-BLBR-001.A1: the sheet's 65 labels on the same bars, and every Bull and Bear level.
    #[test]
    fn reproduces_the_sheet() {
        let f = fixture();
        let rows = f["bars"].as_array().unwrap();
        let num = |v: &Value| v.as_f64();
        let bars: Vec<Bar> = rows.iter().map(|r| [num(&r["time"]).unwrap(), num(&r["open"]).unwrap(), num(&r["high"]).unwrap(), num(&r["low"]).unwrap(), num(&r["close"]).unwrap(), num(&r["volume"]).unwrap()]).collect();
        let points = blbr(&bars);
        let mut n = 0;
        for (i, (r, p)) in rows.iter().zip(&points).enumerate() {
            assert_eq!(p.signal.map(label), r["trend"].as_str().map(String::from), "label on bar {i}");
            n += usize::from(p.signal.is_some());
            match num(&r["bull"]) {
                None => assert_eq!(p.bull, None, "no levels on bar {i}"),
                Some(bull) => {
                    assert!((p.bull.unwrap() - bull).abs() < 1e-6, "Bull on bar {i}");
                    assert!((p.bear.unwrap() - num(&r["bear"]).unwrap()).abs() < 1e-6, "Bear on bar {i}");
                    assert!((pct(p.bull.unwrap(), bars[i][4]) - num(&r["bullPct"]).unwrap()).abs() < 0.006, "Bull % on bar {i}");
                    assert!((pct(p.bear.unwrap(), bars[i][4]) - num(&r["bearPct"]).unwrap()).abs() < 0.006, "Bear % on bar {i}");
                }
            }
        }
        assert_eq!(n, 65);
        // The newest bar carries Bl9, a bar old (REQ-BLBR-002's fields).
        let v = fields(&bars);
        assert_eq!((v["blbr.signed"], v["blbr.count"], v["blbr.bars_ago"], v["blbr.bull"], v["blbr.bull_pct"]), (9.0, 9.0, 1.0, 676.8, 1.13));
    }

    /// REQ-BLBR-001.A2: a lone counter-signal keeps the BL series' count.
    #[test]
    fn a_lone_counter_signal_keeps_the_series() {
        assert_eq!(labels(&closes(&[10.0, 12.0, 14.0, 10.0, 16.0])), ["Bl1", "Bl2", "Br1", "Bl3"]);
    }

    /// REQ-BLBR-001.A3: two counter-signals in a row make BR the active series; the next BL is Bl1.
    #[test]
    fn two_counter_signals_flip_the_series() {
        assert_eq!(labels(&closes(&[10.0, 12.0, 14.0, 16.0, 12.0, 10.0, 15.0])), ["Bl1", "Bl2", "Bl3", "Br1", "Br2", "Bl1"]);
    }

    /// REQ-BLBR-001.A4 / REQ-BLBR-002.A2: no signal, or fewer than 2 bars, gives no field.
    #[test]
    fn no_signal_gives_no_field() {
        assert!(blbr(&[]).is_empty());
        assert!(fields(&closes(&[10.0])).is_empty());
        assert!(fields(&closes(&[10.0, 10.5, 10.0, 9.5, 10.0])).is_empty());
    }

    /// REQ-BLBR-002.A1: the newest signal Br3, two bars ago.
    #[test]
    fn a_br3_two_bars_ago() {
        // Bl1, then Br1 Br2 Br3, then two quiet bars.
        let v = fields(&closes(&[10.0, 12.0, 9.0, 6.0, 3.0, 3.5, 3.2]));
        assert_eq!((v["blbr.signed"], v["blbr.count"], v["blbr.bars_ago"]), (-3.0, 3.0, 2.0));
    }

    /// REQ-BLBR-002.A4: with more than 500 bars, the values are those of the newest 500.
    #[test]
    fn the_newest_500_bars_count() {
        let bars = random_bars(7, 800);
        assert_eq!(fields(&bars), fields(&bars[300..]));
    }

    /// REQ-BLBR-001.A5: 5 000 random bars give the window's labels, levels and ages (the fixture's digest of them).
    #[test]
    fn the_random_series_matches_the_window() {
        let f = fixture();
        let r = &f["random"];
        let points = blbr(&random_bars(r["seed"].as_u64().unwrap() as u32, r["bars"].as_u64().unwrap() as usize));
        let (mut signals, mut signed_sum, mut weighted, mut ages, mut bulls, mut bears) = (0_i64, 0_i64, 0_i64, 0_i64, 0.0, 0.0);
        for (i, p) in points.iter().enumerate() {
            if let Some(s) = p.signal {
                signals += 1;
                signed_sum += s as i64;
                weighted += (i as i64 + 1) * s as i64;
            }
            ages += p.latest.map_or(0, |(_, a)| a as i64);
            bulls += p.bull.unwrap_or(0.0);
            bears += p.bear.unwrap_or(0.0);
        }
        let d = &r["digest"];
        assert_eq!((signals, signed_sum, weighted, ages), (d["signals"].as_i64().unwrap(), d["signedSum"].as_i64().unwrap(), d["weighted"].as_i64().unwrap(), d["agesSum"].as_i64().unwrap()));
        assert!(((bulls * 100.0_f64).round() / 100.0 - d["bullSum"].as_f64().unwrap()).abs() < 1e-6);
        assert!(((bears * 100.0_f64).round() / 100.0 - d["bearSum"].as_f64().unwrap()).abs() < 1e-6);
    }

    /// REQ-BLBR-011.A1/A2: a saved state steps only the new bars, and reads back after a restart.
    #[test]
    fn a_saved_state_steps_only_the_new_bars() {
        let bars = random_bars(11, 900);
        let dir = std::env::temp_dir().join(format!("blbr-saved-{}", std::process::id()));
        let path = dir.join("blbr-state.json");
        let saved = Saved::open(Some(path.clone()));
        // Seeded at bar 700 (its newest 500), then two more closed bars and a live one.
        let first = saved.fields("NSE:X", &bars[..700], None);
        assert_eq!(first, fields(&bars[..700]));
        saved.flush();
        let again = Saved::open(Some(path.clone()));
        let got = again.fields("NSE:X", &bars[..702], Some(&bars[702]));
        let want = to_map(&opentrader_blbr::run(bars[200..703].iter().map(hlc)), bars[702][4]);
        assert_eq!(got, want);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// REQ-BLBR-011.A3/A4: a stored bar with another close at the saved time seeds again; a bad file is no error.
    #[test]
    fn a_changed_bar_seeds_again() {
        let mut bars = random_bars(12, 800);
        let saved = Saved::open(None);
        saved.fields("NSE:Y", &bars[..600], None);
        // History adjusted: every close halves.
        for b in bars.iter_mut() {
            for v in &mut b[1..5] {
                *v /= 2.0;
            }
        }
        assert_eq!(saved.fields("NSE:Y", &bars[..650], None), fields(&bars[..650]));
        let dir = std::env::temp_dir().join(format!("blbr-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("s.json"), b"not json").unwrap();
        assert!(Saved::open(Some(dir.join("s.json"))).stocks.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
