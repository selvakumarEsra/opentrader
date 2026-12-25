---
id: DAILY-SERIES-DOC
title: Daily bars kept in one compressed file per stock
owner: data [needs user confirmation]
priority: medium
---

<!-- id: DAILY-SERIES-DOC -->
# Daily bars kept in one compressed file per stock

A chart on a daily interval (and the detailed page's daily figures) read a stock's closed sessions from the disk
cache, one file per session: about 6,800 files for a stock listed since 2000, about one second for each load even
when the files are in the system's memory. The closed daily sessions of a stock are kept instead in one file, read
in one go.

Non-goals: minute and second bars keep their per-session files (a chart reads a few days of them); no database
engine is added (a scan over the screener's 21,583 stocks takes under 4 ms already).

<!-- id: REQ-DSER-001 -->
## The closed daily bars of a stock MUST be read from one file

The file holds the stock's closed daily bars over a range of sessions (its coverage), exactly as downloaded
(lossless: each column's 64-bit values XOR the previous one, split into byte planes, compressed with zstd), under the
stock's split epoch and basis (adjusted or raw), so a new split or the other basis never reads it. A load whose
range lies in the coverage reads no other file and makes no request but the live session's. A load that starts in the
coverage and ends after it downloads only the sessions after the coverage and extends the file. Any other load
downloads its range as before and writes the file over that range. A stock whose per-session files are all on disk
gets the file from them, without a download. "Clear cache" deletes the files, and a stock's files of its past split
epochs are deleted when a new split is seen. The Blbr Trend reads the same files (specs/blbr.md REQ-BLBR-012).

implementations:
  - src-tauri/crates/core/src/data/market_rest/series.rs:Series
  - src-tauri/crates/core/src/data/market_rest/series.rs:plan
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:fetch_aggs_cached

verifies:
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_series_reads_back_exactly
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_corrupt_file_reads_as_none
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_load_in_the_coverage_is_served
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_later_session_downloads_only_the_tail
  - src-tauri/crates/core/src/data/market_rest/series.rs:file_names_keep_case_apart

## Acceptance
<!-- id: REQ-DSER-001.A1 -->
- A series of 7,000 daily bars written and read back equals the original bar for bar, every value bit for bit.
<!-- id: REQ-DSER-001.A2 -->
- A file that is cut short, of another format or empty reads as no file, and the load downloads its range.
<!-- id: REQ-DSER-001.A3 -->
- A load whose sessions all lie in the coverage is served from the file without a download.
<!-- id: REQ-DSER-001.A4 -->
- A load ending one session after the coverage downloads from the session after the coverage only.
<!-- id: REQ-DSER-001.A5 -->
- A load starting before the coverage downloads its whole range.
<!-- id: REQ-DSER-001.A6 -->
- Tickers that differ only by case (BACpB, BACPB) have different files.

<!-- id: REQ-DSER-002 -->
## Each new closed session MUST be appended to the stored daily bars without a request

When the screener's daily state of a new session arrives (one download for every stock), each stored series that
ends on the session before is extended with that stock's bar of the session from the state: its open, high, low and
close are the gateway's daily bar's; its volume is the consolidated volume, which can be a few percent below the
daily bar's. A series whose last close differs from the session's previous close (a split since) or that ends
earlier is not extended: it downloads its missing sessions when it is read. A state already appended changes
nothing.

implementations:
  - src-tauri/crates/core/src/data/market_rest/series.rs:append_sessions
  - src-tauri/crates/core/src/screener/mod.rs:append_sessions

verifies:
  - src-tauri/crates/core/src/data/market_rest/series.rs:the_next_session_is_appended
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_gap_or_a_split_is_not_appended
  - src-tauri/crates/core/src/data/market_rest/series.rs:stored_files_are_extended

## Acceptance
<!-- id: REQ-DSER-002.A1 -->
- A series ending on the session before the state's gets the state's bar at New York midnight of its session, once; a second pass changes nothing.
<!-- id: REQ-DSER-002.A2 -->
- A series ending two sessions before, or whose last close differs from the state's previous close by more than 0.2 %, is left as it is.

<!-- id: REQ-DSER-003 -->
## The app MUST count the gateway's daily symbols as one allowance and keep background reads 100 short of it

The gateway reads at most 5,000 different symbols per UTC day for a copy of the app, every part of the app together.
Every request naming one ticker (bars, splits, dividends, news, details, fundamentals, filings) counts that ticker
once a day; a request over the whole market counts none. The count is kept on disk across restarts and is full when
the gateway answers that the limit is reached. Background work (the Blbr seeder) reads a new symbol only while the
count is under 4,900; a symbol already read that day costs nothing. The chart is never stopped by the count.

implementations:
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:Allowance
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:symbol_of

verifies:
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:a_symbol_counts_once_a_day
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:background_work_leaves_the_reserve
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:the_count_survives_a_restart_and_the_gateway_fills_it
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:requests_name_their_ticker

## Acceptance
<!-- id: REQ-DSER-003.A1 -->
- A ticker asked several times on one UTC day, by the chart and the seeder, counts once; the next UTC day starts at zero.
<!-- id: REQ-DSER-003.A2 -->
- With 4,900 symbols counted, background work reads no new symbol, and still reads a symbol counted that day.
<!-- id: REQ-DSER-003.A3 -->
- After a restart the day's count is the same; after the gateway answers that the limit is reached, the count is full.
<!-- id: REQ-DSER-003.A4 -->
- A market-wide request (the snapshot of every ticker, the daily state, a search) counts no symbol.
