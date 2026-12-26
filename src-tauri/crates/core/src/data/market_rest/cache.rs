//! Disk cache of the aggregate bars: one file per closed session, the
//! no-trade sentinels, the legacy roots and "Clear cache".
use super::corporate_actions::{DIVIDENDS, SPLITS};
use super::prior_close::PRIOR_CLOSES;
use super::reference::{LISTING_DATES, TICKER_CHANGES};
use super::Candle;
use crate::data::{ticker_case, trading_calendar};
use chrono::NaiveDate;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

// ── REST-aggregate disk cache (closed sessions only) ─────────────────────
//
// The REST aggregate path (minute fast path + second bars + scroll-back) was
// the one market-data route with no caching: every intraday/second symbol or
// interval switch re-hit the network. We now persist *closed* sessions per
// (ticker, timespan, mult, date) under `<cache_dir>/opentrader/rest_aggs/…`
// and only ever re-fetch the live tail.
//
// Glitch-safety rests on one rule: a session strictly before today's (UTC) date
// is immutable, so it is cached indefinitely; today's session is mutable
// (forming bars, late/corrected prints) and is ALWAYS fetched fresh, never
// persisted. The cached (days < today) and live (days >= today) segments are
// stitched on a half-open day boundary, so no bar is duplicated or dropped.
//
// Split-adjustment is handled by folding the ticker's latest executed-split
// date into the cache namespace (see `split_epoch`): `adjusted=true` rescales
// ALL historical bars when a split executes, so a fresh split changes the epoch
// and transparently invalidates every prior cached session.
//
// The epoch also holds the revision of the corrections of the ticker's bars
// (`corrected` of the splits answer), so a corrected session is read again.
//
// A ticker's pre-split epoch directory is reclaimed by `prune_stale_epochs` the
// next time its splits are resolved (once per ticker per day).
//
// No-trade sessions (sparse/illiquid tickers, halts) are persisted as empty
// sentinel files so they count as cache hits rather than forcing a full-range
// refetch every load (see `persist_closed_days`).
//
// Known limitation (fast-follow — see the feasibility assessment):
//  • Truncation: a cold range exceeding the 50k base-unit cap of one request
//    (`truncated`) drops its oldest days (order=desc keeps the most recent), which therefore never cache
//    — and their no-trade days can't be sentineled (can't prove they're empty
//    rather than dropped), so a truncated range stays on the cold path.

/// Cache root folder. `rest_aggs` (before 29/09/2026) detected truncation
/// from `resultsCount`, so the days cut from a truncated multi-minute range
/// were cached as empty no-trade days and the cut oldest day as a full day:
/// scroll-back and time sync stopped there ("history exhausted"). It also
/// keyed days by UTC date (see `bar_date`); `rest_aggs_v2` (dev builds of
/// 29-30/09/2026) still did. The new root drops those files; the old roots
/// are deleted once per run.
pub(super) const REST_CACHE_DIR: &str = "rest_aggs_v3";
const LEGACY_REST_CACHE_DIRS: &[&str] = &["rest_aggs", "rest_aggs_v2"];

pub(crate) fn rest_cache_root() -> PathBuf {
    crate::data::cache_root()
}

/// Market-data folders under the cache root that "Clear cache" deletes: the
/// REST aggregate cache, its legacy roots, the older per-day caches and the
/// daily archive files, the listings index and the symbol catalog. The
/// root itself is never deleted (on Windows it is also the install folder).
const CLEARABLE_CACHE_DIRS: &[&str] =
    &[REST_CACHE_DIR, "rest_aggs", "rest_aggs_v2", "day_aggs", "day_ticker", "minute_aggs", super::series::CACHE_DIR, crate::data::daily_archive::CACHE_DIR, crate::data::listings::CACHE_DIR, super::catalog::CACHE_DIR, super::economics::CACHE_DIR];

/// Settings > Service > "Clear cache": delete the market-data disk cache and
/// forget the in-memory splits, dividends and prior-close memos. Bars are
/// fetched again on the next load.
pub async fn clear_market_data_cache() -> crate::error::Result<()> {
    remove_clearable(&rest_cache_root()).await?;
    SPLITS.clear();
    DIVIDENDS.clear();
    LISTING_DATES.clear();
    TICKER_CHANGES.clear();
    if let Some(m) = PRIOR_CLOSES.get() {
        *m.lock().await = None;
    }
    Ok(())
}

/// Deletes the market-data folders of the cache root `root` (`CLEARABLE_CACHE_DIRS`): every stock's daily series and
/// per-session files with them (specs/upstream-sync.md REQ-UPS-007.A2).
async fn remove_clearable(root: &std::path::Path) -> crate::error::Result<()> {
    for dir in CLEARABLE_CACHE_DIRS {
        let path = root.join(dir);
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            tokio::fs::remove_dir_all(&path).await.map_err(|e| crate::error::Error::io(format!("{}: {e}", path.display())))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod clear_tests {
    /// specs/upstream-sync.md REQ-UPS-007.A2: "Clear cache" leaves no daily bar file of any stock.
    #[tokio::test]
    async fn clear_cache_leaves_no_daily_bar_file() {
        let root = std::env::temp_dir().join(format!("opentrader-clear-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let series = super::super::series::path(&root, "AAPL", "none", "day", 1);
        let session = root.join(super::REST_CACHE_DIR).join("TPC_2").join("none").join("day1").join("2026-12-11.json");
        let archive = root.join(crate::data::daily_archive::CACHE_DIR).join("AAPL.json");
        for f in [&series, &session, &archive] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        }
        std::fs::write(root.join("settings.json"), b"{}").unwrap();
        super::remove_clearable(&root).await.unwrap();
        for f in [&series, &session, &archive] {
            assert!(!f.exists(), "{} left", f.display());
        }
        // The root itself and what is not market data stay.
        assert!(root.join("settings.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Delete the legacy cache roots in the background, once per process.
pub(super) fn remove_legacy_cache_once() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        tokio::spawn(async {
            for dir in LEGACY_REST_CACHE_DIRS {
                let _ = tokio::fs::remove_dir_all(rest_cache_root().join(dir)).await;
            }
        });
    });
}

/// Companies whose folder was shared with another one's preferred share by the versions up to 0.6.14, which named the
/// folders in upper case (the source's TPC and TpC; symbol list of 22/12/2026): their sessions may be the other's, so
/// they are read again once under a new name.
pub(super) const ONCE_SHARED: [&str; 3] = ["BCPC", "INNPF", "TPC"];

/// Cache folder of a ticker in the source's spelling. A lower-case letter is a share class (`ticker_case`) and reads
/// as in the app with `_` for the slash ("TpC" is `T_PC`, "TPC" is another company), so that two tickers keep two
/// folders on a file system that ignores case too. Any other ticker is its own name.
pub(super) fn ticker_folder(ticker: &str) -> String {
    let name = ticker_case::to_app(ticker).replace('/', "_");
    if ONCE_SHARED.contains(&name.as_str()) {
        format!("{name}_2")
    } else {
        name
    }
}

fn rest_cache_path(
    ticker: &str,
    epoch: &str,
    timespan: &str,
    mult: u32,
    date: NaiveDate,
) -> PathBuf {
    rest_cache_root()
        .join(REST_CACHE_DIR)
        .join(ticker_folder(ticker))
        .join(epoch)
        .join(format!("{timespan}{mult}"))
        .join(format!("{}.json", date.format("%Y-%m-%d")))
}

pub(super) async fn read_day_cache(
    ticker: &str,
    epoch: &str,
    timespan: &str,
    mult: u32,
    date: NaiveDate,
) -> Option<Vec<Candle>> {
    let path = rest_cache_path(ticker, epoch, timespan, mult, date);
    let bytes = tokio::fs::read(&path).await.ok()?;
    serde_json::from_slice::<Vec<Candle>>(&bytes).ok()
}

async fn write_day_cache(
    ticker: &str,
    epoch: &str,
    timespan: &str,
    mult: u32,
    date: NaiveDate,
    bars: &[Candle],
) {
    let path = rest_cache_path(ticker, epoch, timespan, mult, date);
    if let Ok(json) = serde_json::to_vec(bars) {
        if let Some(parent) = path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        if tokio::fs::write(&path, &json).await.is_ok() {
            super::disk::written(json.len());
        }
    }
}

/// Session (New York) date of a bar (its bucket start is unix seconds): the
/// cache key of a day. The UTC date split a winter session (its 19:00-20:00
/// post-market is 00:00-01:00 UTC next day), so a range ending on day D wrote a
/// "D+1" file holding only those bars, which could replace D+1's full file.
pub(super) fn bar_date(bar: &Candle) -> Option<NaiveDate> {
    trading_calendar::ny_date(bar.time as i64)
}

/// Persist each *closed* day's slice of an oldest-first ranged response. Bars
/// are sorted ascending, so same-date bars are contiguous; days dated today or
/// later are skipped (the live tail is never cached).
#[allow(clippy::too_many_arguments)]
pub(super) async fn persist_closed_days(
    ticker: &str,
    epoch: &str,
    timespan: &str,
    mult: u32,
    bars: &[Candle],
    from: NaiveDate,
    to: NaiveDate,
    truncated: bool,
    today: NaiveDate,
) {
    // Write each closed day that has bars. A truncated response cuts its
    // oldest returned day part way (only the newest minutes of it came back),
    // so that day is not written: caching it would serve the partial day as
    // complete.
    let partial = if truncated { bars.first().and_then(bar_date) } else { None };
    let mut i = 0;
    while i < bars.len() {
        let Some(d) = bar_date(&bars[i]) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < bars.len() && bar_date(&bars[j]) == Some(d) {
            j += 1;
        }
        if d < today && Some(d) != partial {
            write_day_cache(ticker, epoch, timespan, mult, d, &bars[i..j]).await;
        }
        i = j;
    }

    // Sentinel the genuinely no-trade closed days so they read as cache hits
    // instead of forcing a full-range refetch every load.
    for d in empty_sentinel_days(bars, from, to, truncated, today) {
        write_day_cache(ticker, epoch, timespan, mult, d, &[]).await;
    }
}

/// Closed trading days in `[from, to]` that returned no bars and can be safely
/// cached as empty sentinels. The floor is the lowest date provably inside the
/// response: `from` when the response wasn't truncated, else the oldest returned
/// bar — truncation drops the OLDEST days (bars are asked newest first), so earlier
/// no-bar days are ambiguous (dropped vs no-trade) and are left unpersisted. An
/// empty response anchors nothing, so it yields no sentinels. Pure (no I/O).
pub(super) fn empty_sentinel_days(
    bars: &[Candle],
    from: NaiveDate,
    to: NaiveDate,
    truncated: bool,
    today: NaiveDate,
) -> Vec<NaiveDate> {
    let present: HashSet<NaiveDate> = bars.iter().filter_map(bar_date).collect();
    let Some(oldest) = present.iter().min().copied() else {
        return Vec::new();
    };
    let floor = if truncated { oldest } else { from };
    trading_calendar::trading_days_in_range(floor, to)
        .into_iter()
        .filter(|&d| d < today && !present.contains(&d))
        .collect()
}
