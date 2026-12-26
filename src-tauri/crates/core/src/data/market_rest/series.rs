//! A stock's closed daily bars in one compressed file (specs/daily-series-cache.md REQ-DSER-001): a daily chart
//! reads one file instead of one file per session (about 6,800 for a stock listed since 2000).
//!
//! Format: `OTS1`, the coverage's first and last session (days since 1970, i32 LE), the bar count (u32 LE), then
//! zstd of the six columns (time, open, high, low, close, volume). Each column's f64 bits are XORed with the previous
//! bar's and written as eight byte planes: lossless, and the equal high bytes of neighbouring values compress to
//! almost nothing.
use super::Candle;
use chrono::NaiveDate;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"OTS1";
const HEADER: usize = 16;
/// The folder under the cache root ("Clear cache" deletes it).
pub(super) const CACHE_DIR: &str = "rest_series_v1";

/// The closed daily bars over sessions `from..=to`, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub bars: Vec<Candle>,
}

impl PartialEq for Candle {
    fn eq(&self, o: &Self) -> bool {
        [self.time, self.open, self.high, self.low, self.close, self.volume].map(f64::to_bits)
            == [o.time, o.open, o.high, o.low, o.close, o.volume].map(f64::to_bits)
    }
}

fn epoch_day(d: NaiveDate) -> i32 {
    (d - NaiveDate::default()).num_days() as i32
}

fn day(n: i32) -> Option<NaiveDate> {
    NaiveDate::default().checked_add_signed(chrono::Duration::days(n as i64))
}

pub fn encode(s: &Series) -> Vec<u8> {
    let n = s.bars.len();
    let cols: [fn(&Candle) -> f64; 6] = [|b| b.time, |b| b.open, |b| b.high, |b| b.low, |b| b.close, |b| b.volume];
    let mut raw = vec![0u8; n * 6 * 8];
    for (c, get) in cols.iter().enumerate() {
        let mut prev = 0u64;
        for (i, b) in s.bars.iter().enumerate() {
            let bits = get(b).to_bits();
            let x = bits ^ prev;
            prev = bits;
            for k in 0..8 {
                raw[(c * 8 + k) * n + i] = (x >> (8 * k)) as u8;
            }
        }
    }
    let mut out = Vec::with_capacity(HEADER + raw.len() / 4);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&epoch_day(s.from).to_le_bytes());
    out.extend_from_slice(&epoch_day(s.to).to_le_bytes());
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&zstd::encode_all(&raw[..], 9).unwrap_or_default());
    out
}

/// The series of a file; none when it is cut short, of another format or does not decompress.
pub fn decode(b: &[u8]) -> Option<Series> {
    if b.len() < HEADER || &b[..4] != MAGIC {
        return None;
    }
    let i32_at = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let (from, to) = (day(i32_at(4))?, day(i32_at(8))?);
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let raw = zstd::decode_all(&b[HEADER..]).ok()?;
    if raw.len() != n * 6 * 8 || from > to {
        return None;
    }
    let mut cols = [const { Vec::new() }; 6];
    for (c, col) in cols.iter_mut().enumerate() {
        let mut prev = 0u64;
        *col = (0..n)
            .map(|i| {
                let mut x = 0u64;
                for k in 0..8 {
                    x |= (raw[(c * 8 + k) * n + i] as u64) << (8 * k);
                }
                prev ^= x;
                f64::from_bits(prev)
            })
            .collect::<Vec<f64>>();
    }
    let bars = (0..n)
        .map(|i| Candle { time: cols[0][i], open: cols[1][i], high: cols[2][i], low: cols[3][i], close: cols[4][i], volume: cols[5][i] })
        .collect();
    Some(Series { from, to, bars })
}

/// A ticker as a file name that keeps case apart on a case-insensitive disk: a lowercase letter is written as `_`
/// and the letter in upper case, any other character but A-Z, 0-9, `.` and `-` as `~` and its hex.
pub fn file_name(ticker: &str) -> String {
    let mut s = String::new();
    for ch in ticker.chars() {
        match ch {
            'a'..='z' => {
                s.push('_');
                s.push(ch.to_ascii_uppercase());
            }
            'A'..='Z' | '0'..='9' | '.' | '-' => s.push(ch),
            _ => s.push_str(&format!("~{:x}", ch as u32)),
        }
    }
    // A company whose per-session folder was shared with another one's preferred share (market_rest/cache.rs
    // ONCE_SHARED): its series may have been seeded with the other's sessions, so it is built again once.
    if super::cache::ONCE_SHARED.contains(&s.as_str()) {
        s.push_str("_2");
    }
    s
}

/// The file of `ticker`'s series under its split epoch, basis (`timespan_ns`: "day" or "day-raw") and multiplier.
pub fn path(root: &Path, ticker: &str, epoch: &str, timespan_ns: &str, mult: u32) -> PathBuf {
    root.join(CACHE_DIR).join(file_name(ticker)).join(epoch).join(format!("{timespan_ns}{mult}.ots"))
}

pub async fn read(path: &Path) -> Option<Series> {
    let b = tokio::fs::read(path).await.ok()?;
    tokio::task::spawn_blocking(move || decode(&b)).await.ok().flatten()
}

/// Write `s` in the background (aside, then moved: a crash leaves the old file whole).
pub fn write_later(path: PathBuf, s: Series) {
    tokio::task::spawn_blocking(move || {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        let bytes = encode(&s);
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            super::disk::written(bytes.len());
        }
    });
}

/// A stock's bar of one closed session from the daily state (one download for every stock).
#[derive(Debug, Clone)]
pub struct SessionBar {
    pub ticker: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    /// The session before's close (split-adjusted): a stored last close that differs means a split since.
    pub prev_close: Option<f64>,
}

/// A stored last close within this ratio of the session's previous close is the same price (a split is a factor of
/// 1.5 at least).
const SAME_CLOSE: f64 = 0.002;

/// The time of session `d`'s daily bar: New York midnight, as the gateway gives it.
fn session_time(d: NaiveDate) -> Option<f64> {
    use chrono::TimeZone;
    let t = chrono_tz::America::New_York.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).single()?;
    Some(t.timestamp() as f64)
}

/// The coverage of a series file from its header alone; none when it is not one.
fn coverage(path: &Path) -> Option<(NaiveDate, NaiveDate)> {
    use std::io::Read;
    let mut h = [0u8; HEADER];
    std::fs::File::open(path).ok()?.read_exact(&mut h).ok()?;
    if &h[..4] != MAGIC {
        return None;
    }
    let at = |o: usize| i32::from_le_bytes(h[o..o + 4].try_into().unwrap());
    Some((day(at(4))?, day(at(8))?))
}

/// `s` with session `d`'s bar `b` appended when it ends on `prev` (the session before `d`) with the same price units
/// (its last close is `b`'s previous close); else untouched (false).
pub fn append(s: &mut Series, d: NaiveDate, prev: NaiveDate, b: &SessionBar, date: impl Fn(&Candle) -> Option<NaiveDate>) -> bool {
    let Some(last) = s.bars.last() else { return false };
    if s.to != prev || date(last) != Some(prev) {
        return false;
    }
    if b.prev_close.is_some_and(|pc| pc <= 0.0 || ((last.close - pc) / pc).abs() > SAME_CLOSE) {
        return false;
    }
    if !(b.high > 0.0 && b.low > 0.0 && b.close > 0.0) {
        return false;
    }
    let Some(time) = session_time(d) else { return false };
    let open = if b.open > 0.0 { b.open } else { b.close };
    s.bars.push(Candle { time, open, high: b.high, low: b.low, close: b.close, volume: b.volume.max(0.0) });
    s.to = d;
    true
}

/// Append session `d`'s bars (from the daily state) to every stored series (split-adjusted and raw, every split
/// epoch) that ends on `prev`, the session before (REQ-DSER-002): no request. Files that end earlier are left to
/// download their missing sessions when read. Returns the files extended.
pub fn append_sessions(root: &Path, d: NaiveDate, prev: NaiveDate, bars: &[SessionBar], date: impl Fn(&Candle) -> Option<NaiveDate>) -> usize {
    let mut n = 0;
    for b in bars {
        let dir = root.join(CACHE_DIR).join(file_name(&b.ticker));
        let Ok(epochs) = std::fs::read_dir(&dir) else { continue };
        for epoch in epochs.flatten() {
            for name in ["day1.ots", "day-raw1.ots"] {
                let path = epoch.path().join(name);
                // Most files: the header says there is nothing to do.
                if coverage(&path).is_none_or(|(_, to)| to != prev) {
                    continue;
                }
                let Some(mut s) = std::fs::read(&path).ok().and_then(|b| decode(&b)) else { continue };
                if append(&mut s, d, prev, b, &date) {
                    let tmp = path.with_extension("tmp");
                    if std::fs::write(&tmp, encode(&s)).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
                        n += 1;
                    }
                }
            }
        }
    }
    n
}

/// What a load of sessions `from..=last_closed` does with the stored series.
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// All in the coverage: served from the file.
    Serve,
    /// Starts in the coverage, ends after it: download from this session on.
    Tail(NaiveDate),
    /// No file, or the load starts before it: download the whole range.
    Miss,
}

pub fn plan(s: Option<&Series>, from: NaiveDate, last_closed: NaiveDate) -> Plan {
    match s {
        Some(s) if s.from <= from && s.to >= last_closed => Plan::Serve,
        Some(s) if s.from <= from => s.to.succ_opt().map_or(Plan::Miss, Plan::Tail),
        _ => Plan::Miss,
    }
}

impl Series {
    /// The bars of sessions `from..=to` (`date` gives a bar's session).
    pub fn slice(&self, from: NaiveDate, to: NaiveDate, date: impl Fn(&Candle) -> Option<NaiveDate>) -> Vec<Candle> {
        self.bars.iter().filter(|b| date(b).is_some_and(|d| d >= from && d <= to)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn bars(n: usize) -> Vec<Candle> {
        let mut p = 100.0_f64;
        (0..n)
            .map(|i| {
                p *= 1.0 + ((i * 7919 % 200) as f64 - 100.0) / 5000.0;
                Candle { time: 946_872_000.0 + i as f64 * 86_400.0, open: p * 0.995, high: p * 1.013, low: p * 0.987, close: p, volume: (1e6 + (i * 104_729 % 900_000) as f64).round() }
            })
            .collect()
    }

    /// REQ-DSER-001.A1
    #[test]
    fn a_series_reads_back_exactly() {
        let s = Series { from: d(2000, 1, 3), to: d(2026, 12, 22), bars: bars(7000) };
        let b = encode(&s);
        let t = std::time::Instant::now();
        assert_eq!(decode(&b).unwrap(), s);
        eprintln!("decode {:?}", t.elapsed());
        let json = serde_json::to_vec(&s.bars).unwrap().len();
        eprintln!("7,000 bars: {} bytes, JSON {json} bytes", b.len());
        assert!(b.len() < json / 2);
        let empty = Series { from: d(2026, 1, 2), to: d(2026, 1, 2), bars: vec![] };
        assert_eq!(decode(&encode(&empty)).unwrap(), empty);
    }

    /// REQ-DSER-001.A2
    #[test]
    fn a_corrupt_file_reads_as_none() {
        let b = encode(&Series { from: d(2020, 1, 2), to: d(2020, 3, 2), bars: bars(40) });
        assert!(decode(&b[..b.len() - 3]).is_none());
        assert!(decode(&b[..10]).is_none());
        assert!(decode(b"").is_none());
        let mut other = b.clone();
        other[3] = b'9';
        assert!(decode(&other).is_none());
    }

    /// REQ-DSER-001.A3
    #[test]
    fn a_load_in_the_coverage_is_served() {
        let s = Series { from: d(2000, 1, 3), to: d(2026, 12, 22), bars: vec![] };
        assert_eq!(plan(Some(&s), d(2000, 1, 3), d(2026, 12, 22)), Plan::Serve);
        assert_eq!(plan(Some(&s), d(2010, 5, 3), d(2020, 1, 2)), Plan::Serve);
    }

    /// REQ-DSER-001.A4, A5
    #[test]
    fn a_later_session_downloads_only_the_tail() {
        let s = Series { from: d(2000, 1, 3), to: d(2026, 12, 21), bars: vec![] };
        assert_eq!(plan(Some(&s), d(2000, 1, 3), d(2026, 12, 22)), Plan::Tail(d(2026, 12, 22)));
        assert_eq!(plan(Some(&s), d(1995, 1, 3), d(2026, 12, 21)), Plan::Miss);
        assert_eq!(plan(None, d(2000, 1, 3), d(2026, 12, 21)), Plan::Miss);
    }

    fn ny_day(c: &Candle) -> Option<NaiveDate> {
        crate::data::trading_calendar::ny_date(c.time as i64)
    }

    fn sbar(close: f64, prev_close: f64) -> SessionBar {
        SessionBar { ticker: "AAPL".into(), open: close * 0.99, high: close * 1.01, low: close * 0.98, close, volume: 1e6, prev_close: Some(prev_close) }
    }

    fn series_to(to: NaiveDate, close: f64) -> Series {
        let time = session_time(to).unwrap();
        Series { from: d(2026, 1, 2), to, bars: vec![Candle { time, open: close, high: close, low: close, close, volume: 1.0 }] }
    }

    /// REQ-DSER-002.A1: the next session's bar is appended at New York midnight; the coverage moves on.
    #[test]
    fn the_next_session_is_appended() {
        let mut s = series_to(d(2026, 12, 21), 100.0);
        assert!(append(&mut s, d(2026, 12, 22), d(2026, 12, 21), &sbar(101.0, 100.0), ny_day));
        assert_eq!(s.to, d(2026, 12, 22));
        assert_eq!(s.bars.len(), 2);
        assert_eq!(s.bars[1].time, 1_797_915_600.0);
        assert_eq!(ny_day(&s.bars[1]), Some(d(2026, 12, 22)));
        // Once: the series now ends on d.
        assert!(!append(&mut s, d(2026, 12, 22), d(2026, 12, 21), &sbar(101.0, 100.0), ny_day));
    }

    /// REQ-DSER-002.A2: a series that ends earlier, or in other price units (a split), is not extended.
    #[test]
    fn a_gap_or_a_split_is_not_appended() {
        let mut gap = series_to(d(2026, 12, 18), 100.0);
        assert!(!append(&mut gap, d(2026, 12, 22), d(2026, 12, 21), &sbar(101.0, 100.0), ny_day));
        let mut split = series_to(d(2026, 12, 21), 100.0);
        assert!(!append(&mut split, d(2026, 12, 22), d(2026, 12, 21), &sbar(25.5, 25.0), ny_day));
        assert_eq!(split.bars.len(), 1);
    }

    /// REQ-DSER-002.A1: the files of a folder are extended on disk; a second pass changes nothing.
    #[test]
    fn stored_files_are_extended() {
        let root = std::env::temp_dir().join(format!("series-append-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = path(&root, "AAPL", "none", "day", 1);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, encode(&series_to(d(2026, 12, 21), 100.0))).unwrap();
        let bars = vec![sbar(101.0, 100.0), SessionBar { ticker: "ZZZZ".into(), ..sbar(5.0, 5.0) }];
        assert_eq!(append_sessions(&root, d(2026, 12, 22), d(2026, 12, 21), &bars, ny_day), 1);
        assert_eq!(decode(&std::fs::read(&p).unwrap()).unwrap().to, d(2026, 12, 22));
        assert_eq!(append_sessions(&root, d(2026, 12, 22), d(2026, 12, 21), &bars, ny_day), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// REQ-DSER-001.A6
    #[test]
    fn file_names_keep_case_apart() {
        assert_ne!(file_name("BACpB"), file_name("BACPB"));
        assert_eq!(file_name("BRK.B"), "BRK.B");
        assert_eq!(file_name("X/Y"), "X~2fY");
        // Seeded from a folder shared with a preferred share: a new name, read again once.
        assert_eq!(file_name("TPC"), "TPC_2");
        assert_eq!(file_name("TpC"), "T_PC");
    }

    /// specs/upstream-sync.md REQ-UPS-009.A2, A3: a series file of a company that shared its per-session folder with a
    /// preferred share (TPC), written before the merge, is not served after it, and its next file is; another stock's
    /// (AAPL) still is.
    #[tokio::test]
    async fn a_series_seeded_from_a_shared_folder_is_loaded_again_once() {
        let root = std::env::temp_dir().join(format!("opentrader-series-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (lc, s) = (d(2026, 12, 11), Series { from: d(2026, 1, 2), to: d(2026, 12, 11), bars: bars(3) });
        let before = |ticker: &str| root.join(CACHE_DIR).join(ticker).join("none").join("day1.ots");
        for t in ["TPC", "AAPL"] {
            std::fs::create_dir_all(before(t).parent().unwrap()).unwrap();
            std::fs::write(before(t), encode(&s)).unwrap();
        }
        let tpc = path(&root, "TPC", "none", "day", 1);
        assert_ne!(tpc, before("TPC"));
        assert_eq!(plan(read(&tpc).await.as_ref(), d(2026, 1, 2), lc), Plan::Miss, "TPC downloads its range");
        std::fs::create_dir_all(tpc.parent().unwrap()).unwrap();
        std::fs::write(&tpc, encode(&s)).unwrap();
        assert_eq!(plan(read(&tpc).await.as_ref(), d(2026, 1, 2), lc), Plan::Serve, "the second load is served");
        let aapl = path(&root, "AAPL", "none", "day", 1);
        assert_eq!(aapl, before("AAPL"));
        assert_eq!(plan(read(&aapl).await.as_ref(), d(2026, 1, 2), lc), Plan::Serve, "AAPL keeps its series");
        let _ = std::fs::remove_dir_all(&root);
    }
}
