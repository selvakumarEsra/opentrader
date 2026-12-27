//! Bars: the ranged request, the per-resolution fetchers, the entitlement
//! probe and the cached ranged fetch (closed sessions from disk, the live
//! tail from the network).
use super::cache::{bar_date, persist_closed_days, read_day_cache, remove_legacy_cache_once, rest_cache_root};
use super::series::{self, Plan, Series};
use super::corporate_actions::split_epoch;
use super::{get_json, seg, Candle};
use crate::data::trading_calendar;
use anyhow::Result;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate};
use serde::Deserialize;
use std::collections::HashMap;

/// Most bars one request returns (the gateway's `limit` cap).
const MAX_BARS: u32 = 50_000;

/// A `bars/<T>` answer: columnar, one entry per bar in every array.
#[derive(Deserialize)]
struct BarsAnswer {
    /// The data is delayed (the plan's 15 minutes).
    #[serde(default)]
    delayed: bool,
    /// The range holds more bars than were returned: with `order=desc` the
    /// oldest part was cut. The cap applies to the base units read
    /// (minutes), not to the bars returned, so a coarse range is cut too
    /// (measured 29/09/2026: 30-minute AAPL 05/01-15/05/2026 came back cut
    /// at 2175 bars).
    #[serde(default)]
    truncated: bool,
    /// Bar start, Unix **milliseconds**.
    #[serde(default)]
    t: Vec<Option<i64>>,
    #[serde(default)]
    o: Vec<Option<f64>>,
    #[serde(default)]
    h: Vec<Option<f64>>,
    #[serde(default)]
    l: Vec<Option<f64>>,
    #[serde(default)]
    c: Vec<Option<f64>>,
    #[serde(default)]
    v: Vec<Option<f64>>,
}

impl BarsAnswer {
    /// The bars as candles, in the answer's order. A bar without its time or
    /// a price is dropped (nothing to draw); a missing volume reads 0.
    fn candles(&self) -> Vec<Candle> {
        let at = |col: &[Option<f64>], i: usize| col.get(i).copied().flatten();
        self.t
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                Some(Candle {
                    time: ((*t)? / 1000) as f64,
                    open: at(&self.o, i)?,
                    high: at(&self.h, i)?,
                    low: at(&self.l, i)?,
                    close: at(&self.c, i)?,
                    volume: at(&self.v, i).unwrap_or(0.0),
                })
            })
            .collect()
    }
}

/// The `tf` of a bar request: `mult` and the unit letter of `timespan`.
fn timeframe(mult: u32, timespan: &str) -> String {
    let unit = match timespan {
        "second" => "s",
        "minute" => "m",
        "hour" => "h",
        "week" => "w",
        _ => "d",
    };
    format!("{}{unit}", mult.max(1))
}

/// Older pages followed when a seconds answer comes back cut: one extended
/// session of 1-second bars is at most 57 600 bars, so two pages cover it.
const MAX_SECOND_PAGES: usize = 4;

/// Fetch bars for `ticker` from `from`..`to` (inclusive, `YYYY-MM-DD` or
/// unix-ms strings). `mult` is the bucket-width multiplier and `timespan` the
/// unit ("second", "minute", "day"). One HTTP call (seconds: more when the
/// answer is cut, see [`MAX_SECOND_PAGES`]); the gateway buckets server-side
/// and returns only this ticker's bars. The returned bool is `true` when the
/// answer was `truncated` (oldest bars cut) — the cache uses it to decide how
/// far back it may safely sentinel no-trade days.
async fn fetch_aggs(
    ticker: &str,
    mult: u32,
    timespan: &str,
    from: &str,
    to: &str,
    adjusted: bool,
) -> Result<(Vec<Candle>, bool)> {
    // A wide range exceeds the cap (the answer is cut to `limit` bars and says
    // `truncated`). Ask newest first and reverse below: `desc` keeps the most
    // recent bars (the series always ends at "now");
    // `asc` would keep the oldest and leave the chart frozen months in the
    // past. Trade-off: very coarse intraday over a long span loses the
    // *oldest* history, never the current price.
    let tf = timeframe(mult, timespan);
    let mut out: Vec<Candle> = Vec::new();
    let mut to = to.to_string();
    let mut pages = 0;
    let truncated = loop {
        let answer: BarsAnswer = get_json(
            "bars",
            &format!("bars/{}", seg(ticker)),
            &[
                ("tf", tf.clone()),
                ("from", from.to_string()),
                ("to", to.clone()),
                ("adjusted", adjusted.to_string()),
                ("order", "desc".into()),
                ("limit", MAX_BARS.to_string()),
            ],
        )
        .await?;
        pages += 1;
        // Newest first (order=desc): older pages append.
        let page = answer.candles();
        let oldest = page.last().map(|b| b.time);
        out.extend(page);
        // Seconds: the next page ends just before the oldest bar received.
        match oldest {
            Some(t) if answer.truncated && timespan == "second" && pages < MAX_SECOND_PAGES => {
                to = ((t as i64) * 1000 - 1).to_string();
            }
            _ => break answer.truncated,
        }
    };
    if truncated {
        eprintln!("[market_rest] {ticker} {tf} bars truncated — older history cut (most-recent bars kept)");
    }
    // The chart wants oldest first.
    out.reverse();
    Ok((out, truncated))
}

/// Fetch second-granularity aggregate bars over `[from, to]` (inclusive calendar
/// dates), served from the per-session disk cache where possible. `mult` is the
/// bucket width in seconds (1, 5, 10, 15, 30, 45…).
pub async fn fetch_second_aggs(
    ticker: &str,
    mult: u32,
    from: NaiveDate,
    to: NaiveDate,
    adjusted: bool,
) -> Result<Vec<Candle>> {
    fetch_aggs_cached(ticker, mult, "second", from, to, true, adjusted).await
}

/// Live-tail fetch: `mult`-second bars strictly newer than `since_sec` (UNIX
/// seconds), straight from the ranged endpoint using millisecond bounds. No
/// disk cache — this only ever covers today's mutable tail (the seconds chart
/// refresh loop), so caching would be wasted writes.
pub async fn fetch_second_tail(
    ticker: &str,
    mult: u32,
    since_sec: f64,
    adjusted: bool,
) -> Result<Vec<Candle>> {
    let from_ms = ((since_sec.max(0.0)) as i64) * 1000;
    let to_ms = crate::clock::utc().timestamp_millis();
    fetch_aggs(
        ticker,
        mult,
        "second",
        &from_ms.to_string(),
        &to_ms.to_string(),
        adjusted,
    )
    .await
    .map(|(bars, _)| bars)
}

/// Fetch minute-granularity aggregate bars over `[from, to]` (inclusive calendar
/// dates), served from the per-session disk cache where possible. `mult` is the
/// bucket width in minutes (1, 5, 15, 30, 60, 120, 240…) — the gateway buckets
/// server-side, so a cold fetch is one small request instead of downloading
/// whole-market minute flat files over S3.
pub async fn fetch_minute_aggs(
    ticker: &str,
    mult: u32,
    from: NaiveDate,
    to: NaiveDate,
    adjusted: bool,
) -> Result<Vec<Candle>> {
    fetch_aggs_cached(ticker, mult, "minute", from, to, true, adjusted).await
}

/// Fetch daily candles over `[from, to]` (inclusive calendar dates), served from
/// the per-session disk cache where possible. One cold REST call returns the
/// whole ticker's daily series (split-adjusted when `adjusted`) — versus the old
/// S3 path's one whole-market flat-file download per trading day.
///
/// `with_live_tail = false`: a warm load returns only closed sessions (through
/// yesterday) and skips the extra ~290ms request for today's still-forming bar —
/// the chart's live poller fills today's daily bar anyway. A cold load still
/// includes today (it comes free in the single ranged fetch).
pub async fn fetch_daily_aggs(
    ticker: &str,
    from: NaiveDate,
    to: NaiveDate,
    adjusted: bool,
) -> Result<Vec<Candle>> {
    fetch_aggs_cached(ticker, 1, "day", from, to, false, adjusted).await
}

/// Entitlement probe: the oldest `timespan` bar the plan can read for
/// `ticker`, and whether the data is `delayed`. One request (`order=asc&
/// limit=1` over 30 years up to today), ~0.4 s. Use a ticker listed before any
/// plan's history floor, so the first bar marks the plan floor and not the

/// The sessions of `ticker`'s stored daily series (split-adjusted, under its current split epoch: one lookup of its
/// splits), first and last; none when there is no file (REQ-DSER-001, shared with the Blbr seeder).
pub async fn daily_stored(ticker: &str) -> Option<(NaiveDate, NaiveDate)> {
    let epoch = split_epoch(ticker).await?;
    let s = series::read(&series::path(&rest_cache_root(), ticker, &epoch, "day", 1)).await?;
    Some((s.from, s.to))
}

/// `ticker` has a stored daily series file under some split epoch: no request (a later split's epoch may make it
/// stale, `daily_stored` says).
pub fn daily_series_on_disk(ticker: &str) -> bool {
    std::fs::read_dir(rest_cache_root().join(series::CACHE_DIR).join(series::file_name(ticker)))
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

/// listing date. A range wholly outside the plan answers `NOT_ENTITLED`.
pub async fn probe_oldest_bar(ticker: &str, timespan: &str) -> Result<(Option<NaiveDate>, bool)> {
    let to = crate::clock::utc().date_naive();
    let from = to - ChronoDuration::days(30 * 366);
    let answer: BarsAnswer = get_json(
        "entitlement probe",
        &format!("bars/{}", seg(ticker)),
        &[
            ("tf", timeframe(1, timespan)),
            ("from", from.to_string()),
            ("to", to.to_string()),
            ("adjusted", "true".into()),
            ("order", "asc".into()),
            ("limit", "1".into()),
        ],
    )
    .await?;
    let oldest = answer
        .candles()
        .first()
        .and_then(|b| DateTime::from_timestamp(b.time as i64, 0))
        .map(|dt| dt.date_naive());
    Ok((oldest, answer.delayed))
}

/// Ranged aggregate fetch with per-closed-session disk caching. `from`/`to` are
/// inclusive calendar dates. Returns oldest-first bars across the range.
///
/// Cold path (any closed day missing): one ranged call — as fast as the
/// uncached path — whose closed portion is then split onto disk. Warm path (every
/// closed day cached): closed days are read from disk and only the live tail
/// (today, when the range reaches it) is fetched.
async fn fetch_aggs_cached(
    ticker: &str,
    mult: u32,
    timespan: &str,
    from: NaiveDate,
    to: NaiveDate,
    with_live_tail: bool,
    adjusted: bool,
) -> Result<Vec<Candle>> {
    let mult = mult.max(1);
    // The source's spelling (case-sensitive, see `ticker_case`).
    let ticker = ticker.to_string();
    let today = trading_calendar::ny_today();
    remove_legacy_cache_once();
    // Adjusted and raw bars are different series — namespace them apart so a
    // toggle never reads the other basis's cached sessions.
    let timespan_ns = if adjusted {
        timespan.to_string()
    } else {
        format!("{timespan}-raw")
    };
    let timespan_ns = timespan_ns.as_str();

    // Resolve the split epoch first; a failed lookup bypasses the cache entirely
    // so we never serve bars under the wrong adjustment basis.
    let Some(epoch) = split_epoch(&ticker).await else {
        return fetch_aggs(&ticker, mult, timespan, &from.to_string(), &to.to_string(), adjusted)
            .await
            .map(|(bars, _)| bars);
    };

    let days = trading_calendar::trading_days_in_range(from, to);
    let closed: Vec<NaiveDate> = days.into_iter().filter(|&d| d < today).collect();

    // Daily bars: the closed sessions from one file per stock (REQ-DSER-001), not one file per session.
    let series_path = (timespan == "day").then(|| series::path(&rest_cache_root(), &ticker, &epoch, timespan_ns, mult));
    let last_closed = closed.last().copied();
    if let (Some(path), Some(lc)) = (&series_path, last_closed) {
        let stored = series::read(path).await;
        match series::plan(stored.as_ref(), from, lc) {
            Plan::Serve => {
                let mut out = stored.unwrap().slice(from, lc, bar_date);
                // The live part from the window's own start on, as the warm path (REQ-UPS-008).
                if let Some((a, b)) = live_tail_window(from, to, today).filter(|_| with_live_tail) {
                    let (live, _) = fetch_aggs(&ticker, mult, timespan, &a.to_string(), &b.to_string(), adjusted).await?;
                    out.extend(live);
                }
                return Ok(out);
            }
            Plan::Tail(tail_from) => {
                let (tail, truncated) = fetch_aggs(&ticker, mult, timespan, &tail_from.to_string(), &to.to_string(), adjusted).await?;
                if !truncated {
                    let mut s = stored.unwrap();
                    let (closed_tail, live): (Vec<Candle>, Vec<Candle>) = tail.into_iter().partition(|b| bar_date(b).is_some_and(|d| d < today));
                    s.bars.retain(|b| bar_date(b).is_some_and(|d| d < tail_from));
                    s.bars.extend(closed_tail);
                    s.to = lc;
                    let mut out = s.slice(from, lc, bar_date);
                    out.extend(live);
                    series::write_later(path.clone(), s);
                    return Ok(out);
                }
            }
            Plan::Miss => {}
        }
    }

    // Read every closed (< today) trading day from cache. A long daily range is
    // ~1254 tiny files; reading them sequentially was the bulk of a warm load,
    // so fan the reads out (per-day files are independent) and reassemble in
    // date order afterwards.
    let mut set = tokio::task::JoinSet::new();
    for d in closed.iter().copied() {
        let (t, e, ts) = (ticker.clone(), epoch.clone(), timespan_ns.to_string());
        set.spawn(async move { (d, read_day_cache(&t, &e, &ts, mult, d).await) });
    }
    let mut by_day: HashMap<NaiveDate, Option<Vec<Candle>>> = HashMap::new();
    while let Some(joined) = set.join_next().await {
        if let Ok((d, bars)) = joined {
            by_day.insert(d, bars);
        }
    }
    let mut cached: Vec<Candle> = Vec::new();
    let mut missing_closed = false;
    for d in &closed {
        match by_day.remove(d) {
            Some(Some(bars)) => cached.extend(bars),
            _ => missing_closed = true,
        }
    }
    if missing_closed {
        let (all, truncated) =
            fetch_aggs(&ticker, mult, timespan, &from.to_string(), &to.to_string(), adjusted)
                .await?;
        // Daily bars go to the stock's series file only, never to files per session (REQ-UPS-007.A1).
        if let Some(path) = &series_path {
            if let Some(s) = last_closed.and_then(|lc| downloaded_series(&all, from, lc, truncated, today)) {
                series::write_later(path.clone(), s);
            }
            return Ok(all);
        }
        // Populate the per-day disk cache in the background: the bars are already
        // in hand, so blocking the chart on ~1254 sequential file writes
        // (~600-900ms) just to warm a cache for *next* time is wasted latency.
        let (t, e, ts, to_persist) =
            (ticker.clone(), epoch.clone(), timespan_ns.to_string(), all.clone());
        tokio::spawn(async move {
            persist_closed_days(&t, &e, &ts, mult, &to_persist, from, to, truncated, today).await;
        });
        return Ok(all);
    }

    // Every session's file is on disk: the stock's series file from them, without a download.
    if let (Some(path), Some(lc)) = (&series_path, last_closed) {
        series::write_later(path.clone(), Series { from, to: lc, bars: cached.clone() });
    }

    // Warm path: serve closed days from disk; fetch only the live tail. `cached`
    // is all dated < today and `live` all >= today, so concatenation stays
    // oldest-first with no overlap. Callers that have a live feed for today
    // (the daily family) skip this extra request and let the poller fill today.
    if let Some((a, b)) = live_tail_window(from, to, today).filter(|_| with_live_tail) {
        let (live, _) =
            fetch_aggs(&ticker, mult, timespan, &a.to_string(), &b.to_string(), adjusted).await?;
        cached.extend(live);
    }
    Ok(cached)
}

/// The series file of a daily download of `[from, …]` whose last closed session is `lc`: its closed sessions. A
/// truncated answer cut its oldest session, so the file starts after it; None when nothing closed is left.
fn downloaded_series(all: &[Candle], from: NaiveDate, lc: NaiveDate, truncated: bool, today: NaiveDate) -> Option<Series> {
    let first = if truncated { all.first().and_then(bar_date).and_then(|d| d.succ_opt()) } else { Some(from) };
    let first = first.filter(|f| *f <= lc)?;
    let bars = all.iter().filter(|b| bar_date(b).is_some_and(|d| d >= first && d < today)).cloned().collect();
    Some(Series { from: first, to: lc, bars })
}

/// The dates of `[from, to]` not closed yet (today on), fetched live; none when the window ended before today. A
/// window that starts after today (a chunk of a window ending on the UTC date, past New York's today in its
/// evening) asks from its own start: from today on, it asked today's session again, and a seconds chart split into
/// one-session chunks got the session twice.
pub(crate) fn live_tail_window(from: NaiveDate, to: NaiveDate, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    (to >= today).then(|| (from.max(today), to))
}

#[cfg(test)]
mod live_tail_tests {
    use super::{downloaded_series, live_tail_window};
    use crate::data::market_rest::Candle;
    use chrono::NaiveDate;

    #[test]
    fn a_chunk_after_today_does_not_ask_today_again() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        // New York's today is Monday 14/12; the window ends on the UTC date, Tuesday 15/12, cut into one-session
        // chunks [12-14] and [15-15].
        assert_eq!(live_tail_window(d(12), d(14), d(14)), Some((d(14), d(14))));
        assert_eq!(live_tail_window(d(15), d(15), d(14)), Some((d(15), d(15))));
        assert_eq!(live_tail_window(d(8), d(11), d(14)), None);
        assert_eq!(live_tail_window(d(8), d(15), d(14)), Some((d(14), d(15))));
    }

    /// specs/upstream-sync.md REQ-UPS-008.A2: a daily load served from the series (its closed sessions) with its live
    /// tail, cut into chunks that end after today, asks today's session once.
    #[test]
    fn chunks_of_a_series_served_load_ask_today_once() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let today = d(14);
        let mut asked = Vec::new();
        for (from, to) in [(d(7), d(11)), (d(12), d(14)), (d(15), d(15))] {
            if let Some((a, b)) = live_tail_window(from, to, today) {
                asked.extend(a.iter_days().take_while(|x| *x <= b));
            }
        }
        assert_eq!(asked, vec![d(14), d(15)]);
    }

    /// specs/upstream-sync.md REQ-UPS-007.A1: a daily download's closed sessions make the stock's series file.
    #[test]
    fn a_daily_download_makes_the_series_of_its_closed_sessions() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let at = |day: u32| {
            let t = d(day).and_hms_opt(14, 30, 0).unwrap().and_utc().timestamp() as f64;
            Candle { time: t, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 }
        };
        let all = vec![at(8), at(9), at(10), at(11), at(14)];
        let s = downloaded_series(&all, d(8), d(11), false, d(14)).unwrap();
        assert_eq!((s.from, s.to, s.bars.len()), (d(8), d(11), 4));
        // Truncated: the oldest session may be cut, the file starts after it.
        let s = downloaded_series(&all, d(1), d(11), true, d(14)).unwrap();
        assert_eq!((s.from, s.bars.len()), (d(9), 3));
        assert!(downloaded_series(&[at(14)], d(14), d(11), true, d(14)).is_none());
    }

    /// specs/upstream-sync.md REQ-UPS-007.A1: a daily download writes no file per session.
    #[test]
    fn the_daily_path_writes_its_series_only() {
        let src = include_str!("aggs.rs");
        let body = &src[src.find("async fn fetch_aggs_cached(").unwrap()..src.find("fn downloaded_series(").unwrap()];
        let series_branch = &body[body.find("if let Some(path) = &series_path {").unwrap()..];
        let series_branch = &series_branch[..series_branch.find("persist_closed_days").unwrap()];
        assert!(series_branch.contains("return Ok(all);"), "a daily download returns before the per-session files");
    }
}
