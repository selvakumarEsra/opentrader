/*
 * The BL/BR rule (specs/blbr.md REQ-BLBR-001, REQ-BLBR-009) as a state stepped one bar at a time, for the screener's
 * Trend column: the plugin kit's India rows and the app's USA rows. The window computes the same rule for one chart
 * (src/data/blbr.ts); one fixture (src/data/__tests__/fixtures/blbr-hindzinc.json) checks both.
 *
 *   Until the first signal, a close above the previous bar's high is a BL signal, below its low a BR one. After it,
 *   a close above Bull is BL, below Bear BR; otherwise the levels stay.
 *   Levels after a signal of the same side as the last one: BL sets Bull to its high and Bear to the last signal
 *   bar's low (BR: Bear to its low, Bull to the last signal bar's high). After the first signal or a change of side:
 *   the bar's high and low.
 *   Numbering: the active side's signal adds one. The other side's is a counter-signal: it continues that side's
 *   count when the previous signal was of that side too, else it is numbered 1; at 2 that side becomes the active
 *   series and the other side's count goes back to 0.
 *
 * A closed bar never changes, so a caller keeps the state at its last closed bar (`to_saved`) and steps only the
 * bars after it; a copy stepped with the live bar gives the row's values during the session.
 */

/// The version of the rule and of its saved form: a saved state of another version is not read.
pub const VERSION: u32 = 1;

/// The rule's state after the bars stepped so far.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    /// Bars stepped.
    pub bars: u64,
    /// The previous bar's high and low (the first signal's test).
    pub prev_high: f64,
    pub prev_low: f64,
    /// The levels; meaningful once `last_side` is not 0.
    pub bull: f64,
    pub bear: f64,
    /// The series counts, BL and BR.
    pub count_bl: i32,
    pub count_br: i32,
    /// The active series: 1 BL, -1 BR, 0 before the first signal.
    pub active: i32,
    /// The last signal's side (0: none yet) and its bar's high and low.
    pub last_side: i32,
    pub last_high: f64,
    pub last_low: f64,
    /// The latest signal's signed count (BL positive) and the bars since it (0 on the signal bar).
    pub latest: i32,
    pub since: u64,
}

/// One bar's result.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    /// The signal on this bar: its signed count (BL positive, BR negative).
    pub signal: Option<i32>,
    /// The latest signal at this bar, carried forward, and the bars since it.
    pub latest: Option<(i32, u64)>,
    /// The levels after this bar; none before the first signal.
    pub bull: Option<f64>,
    pub bear: Option<f64>,
}

/// The length of the saved form (`to_saved`): the version, then the fields.
pub const SAVED_LEN: usize = 14;

impl State {
    /// Step one bar; returns its point.
    pub fn step(&mut self, high: f64, low: f64, close: f64) -> Point {
        let side = if self.bars == 0 {
            0
        } else {
            let (up, down) = if self.last_side != 0 { (self.bull, self.bear) } else { (self.prev_high, self.prev_low) };
            if close > up {
                1
            } else if close < down {
                -1
            } else {
                0
            }
        };
        let mut signal = None;
        if side != 0 {
            if self.last_side == side {
                if side == 1 {
                    (self.bull, self.bear) = (high, self.last_low);
                } else {
                    (self.bull, self.bear) = (self.last_high, low);
                }
            } else {
                (self.bull, self.bear) = (high, low);
            }
            let continues = self.last_side == side;
            if self.active == 0 {
                self.active = side;
                *self.count(side) = 1;
            } else if side == self.active {
                *self.count(side) += 1;
            } else {
                let c = self.count(side);
                *c = if continues { *c + 1 } else { 1 };
                if *c >= 2 {
                    self.active = side;
                    *self.count(-side) = 0;
                }
            }
            let signed = side * *self.count(side);
            signal = Some(signed);
            self.last_side = side;
            self.last_high = high;
            self.last_low = low;
            self.latest = signed;
            self.since = 0;
        } else if self.latest != 0 {
            self.since += 1;
        }
        self.prev_high = high;
        self.prev_low = low;
        self.bars += 1;
        Point { signal, latest: self.trend(), bull: self.levels().map(|l| l.0), bear: self.levels().map(|l| l.1) }
    }

    fn count(&mut self, side: i32) -> &mut i32 {
        if side == 1 {
            &mut self.count_bl
        } else {
            &mut self.count_br
        }
    }

    /// The latest signal and the bars since it; none before the first signal.
    pub fn trend(&self) -> Option<(i32, u64)> {
        (self.latest != 0).then_some((self.latest, self.since))
    }

    /// Bull and Bear; none before the first signal.
    pub fn levels(&self) -> Option<(f64, f64)> {
        (self.last_side != 0).then_some((self.bull, self.bear))
    }

    /// The saved form: the version, then every field, as numbers.
    pub fn to_saved(&self) -> [f64; SAVED_LEN] {
        [
            VERSION as f64,
            self.bars as f64,
            self.prev_high,
            self.prev_low,
            self.bull,
            self.bear,
            self.count_bl as f64,
            self.count_br as f64,
            self.active as f64,
            self.last_side as f64,
            self.last_high,
            self.last_low,
            self.latest as f64,
            self.since as f64,
        ]
    }

    /// A saved state; none when it is of another version or length (REQ-BLBR-009.A2).
    pub fn from_saved(v: &[f64]) -> Option<State> {
        if v.len() != SAVED_LEN || v[0] != VERSION as f64 || v.iter().any(|x| !x.is_finite()) {
            return None;
        }
        Some(State {
            bars: v[1] as u64,
            prev_high: v[2],
            prev_low: v[3],
            bull: v[4],
            bear: v[5],
            count_bl: v[6] as i32,
            count_br: v[7] as i32,
            active: v[8] as i32,
            last_side: v[9] as i32,
            last_high: v[10],
            last_low: v[11],
            latest: v[12] as i32,
            since: v[13] as u64,
        })
    }
}

/// The rule over bars given as (high, low, close), oldest first: one point per bar.
pub fn blbr(bars: impl IntoIterator<Item = (f64, f64, f64)>) -> Vec<Point> {
    let mut s = State::default();
    bars.into_iter().map(|(h, l, c)| s.step(h, l, c)).collect()
}

/// The state after `bars` (high, low, close), oldest first.
pub fn run(bars: impl IntoIterator<Item = (f64, f64, f64)>) -> State {
    let mut s = State::default();
    for (h, l, c) in bars {
        s.step(h, l, c);
    }
    s
}

/// 100 × (level − close) / close, 2 decimals; 0 when the close is 0.
pub fn pct(level: f64, close: f64) -> f64 {
    if close == 0.0 {
        0.0
    } else {
        (10000.0 * (level - close) / close).round() / 100.0
    }
}

/// The screener fields of a state whose last bar closed at `close` (plugins/PROTOCOL.md, data.screen): none before
/// the first signal (REQ-BLBR-002.A2).
pub fn fields(s: &State, close: f64) -> Vec<(&'static str, f64)> {
    let (Some((signed, ago)), Some((bull, bear))) = (s.trend(), s.levels()) else { return Vec::new() };
    vec![
        ("blbr.signed", signed as f64),
        ("blbr.count", signed.unsigned_abs() as f64),
        ("blbr.bars_ago", ago as f64),
        ("blbr.bull", bull),
        ("blbr.bear", bear),
        ("blbr.bull_pct", pct(bull, close)),
        ("blbr.bear_pct", pct(bear, close)),
    ]
}

/// The field ids `fields` gives.
pub const FIELDS: &[&str] = &["blbr.signed", "blbr.count", "blbr.bars_ago", "blbr.bull", "blbr.bear", "blbr.bull_pct", "blbr.bear_pct"];

/// The random bars of the cross-checks (REQ-BLBR-001.A5): a walk of whole cents from an LCG, the same as
/// `randomBars` in src/data/blbr.ts. `[time, open, high, low, close, volume]`.
pub fn random_bars(seed: u32, n: usize) -> Vec<[f64; 6]> {
    let mut s = seed;
    let mut next = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        s
    };
    let mut out = Vec::with_capacity(n);
    let mut close: i64 = 10000;
    for i in 0..n {
        let open = close;
        close = (close + ((next() >> 8) % 201) as i64 - 100).max(100);
        let high = open.max(close) + ((next() >> 8) % 50) as i64;
        let low = (open.min(close) - ((next() >> 8) % 50) as i64).max(1);
        out.push([86400.0 * i as f64, open as f64 / 100.0, high as f64 / 100.0, low as f64 / 100.0, close as f64 / 100.0, 1000.0]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hlc(b: &[[f64; 6]]) -> Vec<(f64, f64, f64)> {
        b.iter().map(|b| (b[2], b[3], b[4])).collect()
    }

    /// REQ-BLBR-009.A1: saving after any bar, reading back and stepping the rest equals one run.
    #[test]
    fn stepping_from_a_saved_state_equals_one_run() {
        let bars = hlc(&random_bars(20261223, 5000));
        let whole = blbr(bars.iter().copied());
        for cut in [0, 1, 2, 17, 499, 2500, 4999, 5000] {
            let saved = run(bars[..cut].iter().copied()).to_saved();
            let mut s = State::from_saved(&saved).expect("reads back");
            let rest: Vec<Point> = bars[cut..].iter().map(|&(h, l, c)| s.step(h, l, c)).collect();
            assert_eq!(rest, whole[cut..], "cut at {cut}");
        }
    }

    /// REQ-BLBR-009.A2: another version or length reads as none.
    #[test]
    fn a_state_of_another_version_is_not_read() {
        let mut v = run(hlc(&random_bars(1, 50))).to_saved();
        assert!(State::from_saved(&v).is_some());
        assert!(State::from_saved(&v[..SAVED_LEN - 1]).is_none());
        v[0] = (VERSION + 1) as f64;
        assert!(State::from_saved(&v).is_none());
    }

    #[test]
    fn fields_need_a_signal() {
        assert!(fields(&run([(1.0, 0.5, 0.8)]), 0.8).is_empty());
        let s = run([(11.0, 9.0, 10.0), (13.0, 11.0, 12.0)]);
        assert_eq!(fields(&s, 12.0)[0], ("blbr.signed", 1.0));
    }
}
