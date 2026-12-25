---
id: BLBR-DOC
title: Blbr screen (BL/BR trend column, records and chart marks)
owner: screener [needs user confirmation]
priority: medium
depends_on: [SCREEN-MKT-DOC]
---

<!-- id: BLBR-DOC -->
# Blbr screen

A screen, **Blbr**, opened from its own right-rail button beside "Screeners". It is the Stock Screener with one
more column, **Trend**: a stock's BL/BR label (`Bl9`, `Br2`), green for a BL series and red for a BR series,
filterable by series and count (`BL > 5`, `BR < 3`). Picking a row shows the stock on the chart. Under the chart, a
**Blbr records** panel lists the chart's bars with their Trend, Bull and Bear. On the chart, the signal bars carry
their labels and the Bull and Bear levels are drawn as step lines.

Design: the design canvas "Blbr screen" (artboards "Blbr screen" and "Trend filter") and `blbr-design.md`.
Decisions (owner, 23/12/2026): India first; a row's Trend is the latest signal carried forward, with its age; the
screen has its own rail button; the records list every bar the chart has loaded; the chart marks are in the first
version.

The rule is computed in two places: in Rust for the whole market's Trend column (one crate, `opentrader-blbr`, used by
the plugin kit for India and by the app for USA), and in the window for the one stock of the chart. One fixture checks
both (REQ-BLBR-001). The market's Trend is kept as each stock's saved rule state at its last closed session, seeded
once from its daily history and stepped one session at a time after it (REQ-BLBR-009 to REQ-BLBR-011): a closed
daily bar does not change, so the history is not read again.

Update (owner, 23/12/2026): USA rows get the Trend too, from daily bars downloaded from the gateway on first load and
a state kept on this computer; India keeps the same saved state in the plugin.

Update (owner, 25/12/2026): the records panel also shows RSI (14) and the gain, loss and averages it is computed
from, and an average shows the 14 gains or losses of its window (REQ-BLBR-013).

Non-goals:
- Trend for USA (moomoo): the field is "not available" there (REQ-SCREEN-MKT-002.A2). [needs review: moomoo rows
  with stored daily bars could get it later]
- Alerts on a Trend change.
- ATR and SuperTrend columns in the records panel (the chart's own indicators show them). RSI is in (REQ-BLBR-013).

<!-- id: REQ-BLBR-001 -->
## The BL/BR rule MUST give the same labels and levels in the plugin kit and in the window

State: two levels, Bull and Bear, the side of the active series, both sides' counts and the last signal bar.

1. Until the first signal: a bar whose close is above the previous bar's high is a BL signal, below its low a BR
   signal.
2. After it: a close above Bull is a BL signal, below Bear a BR signal; otherwise no signal and the levels stay.
3. Levels after a signal of the same side as the last signal: a BL sets Bull to its high and Bear to the last signal
   bar's low; a BR sets Bear to its low and Bull to the last signal bar's high. After the first signal or a signal of
   the other side: Bull is the bar's high and Bear its low.
4. Numbering: the first signal starts its side's series at 1. A signal of the active side adds one to its count. A
   signal of the other side is a counter-signal: if the previous signal was of that side too it adds one to that
   side's count, else it is numbered 1; it does not end the active series. A counter-side count that reaches 2 makes
   that side the active series and resets the other side's count to 0. (Checked on the HINDZINC sheet: this
   numbering gives all of its labels.)
5. Bull % = 100 × (Bull − close) / close, Bear % = 100 × (Bear − close) / close, 2 decimals; 0 when the close is 0.

A bar's Trend is the latest signal's label carried forward; its age is the number of bars since that signal (0 on
the signal bar). Bars before the first signal have none.

implementations:
  - plugins/kit/src/blbr.rs:blbr
  - src/data/blbr.ts:blbr

verifies:
  - src/data/__tests__/blbr.test.ts:reproducesTheSheet
  - src/data/__tests__/blbr.test.ts:aLoneCounterSignalKeepsTheSeries
  - src/data/__tests__/blbr.test.ts:twoCounterSignalsFlipTheSeries
  - src/data/__tests__/blbr.test.ts:fewBarsGiveNothing
  - src/data/__tests__/blbr.test.ts:theRandomSeriesMatchesTheKit
  - plugins/kit/src/blbr.rs:reproduces_the_sheet
  - plugins/kit/src/blbr.rs:the_random_series_matches_the_window

## Acceptance
<!-- id: REQ-BLBR-001.A1 -->
- On the HINDZINC fixture (249 daily bars, 14/05/2025 to 14/05/2026), the kit and the window each give the sheet's 65 Trend labels on the same bars, and every Bull and Bear level of the sheet.
<!-- id: REQ-BLBR-001.A2 -->
- `Bl2`, `Br1`, `Bl3`: a lone counter-signal keeps the BL series' count.
<!-- id: REQ-BLBR-001.A3 -->
- `Bl3`, `Br1`, `Br2`, then a BL signal: two counter-signals in a row make BR the active series, and the next BL is `Bl1`.
<!-- id: REQ-BLBR-001.A4 -->
- Fewer than 2 bars, or no close ever outside the previous range: no label, no levels, no error.
<!-- id: REQ-BLBR-001.A5 -->
- A random series of 5 000 bars gives identical labels, levels and ages in the kit and the window.

<!-- id: REQ-BLBR-002 -->
## India rows MUST carry each stock's BL/BR values from its stored daily bars

For each India row, the plugin gives the rule's values from the stock's saved state (REQ-BLBR-011), stepped with the
live session as its other technical columns are (REQ-SCREEN-MKT-004): the fields `blbr.signed` (the count, negative for
BR), `blbr.count` (the count without its sign, so a filter on any series is one clause), `blbr.bars_ago`, `blbr.bull`, `blbr.bear`, `blbr.bull_pct` and `blbr.bear_pct`. The bar store already holds the
history; reading 500 bars must not add requests to the broker. The fields are described in `plugins/PROTOCOL.md`.

implementations:
  - plugins/kit/src/blbr.rs:fields
  - plugins/kit/src/feed.rs:screen_rows
  - src-tauri/crates/core/src/screener/fields.rs:STATE

verifies:
  - plugins/kit/src/blbr.rs:a_br3_two_bars_ago
  - plugins/kit/src/blbr.rs:no_signal_gives_no_field
  - plugins/kit/src/blbr.rs:the_newest_500_bars_count

## Acceptance
<!-- id: REQ-BLBR-002.A1 -->
- A stock whose newest signal is `Br3`, two bars ago, has `blbr.signed` −3, `blbr.count` 3 and `blbr.bars_ago` 2.
<!-- id: REQ-BLBR-002.A2 -->
- A stock whose stored bars give no signal, or that has fewer than 2 bars, has none of the `blbr.*` fields.
<!-- id: REQ-BLBR-002.A3 -->
- During the session, a live price that breaks Bull changes the row's Trend at the next refresh, with `blbr.bars_ago` 0.
<!-- id: REQ-BLBR-002.A4 -->
- With more than 500 daily bars stored, a stock's first values equal the rule run over the newest 500 (with the live session); later sessions step from there (REQ-BLBR-011).

<!-- id: REQ-BLBR-003 -->
## A Blbr rail button MUST open the screener as the Blbr screen

A right-rail button "Blbr" sits after "Screeners". It opens the screener panel as a third screener beside the Stock
and Script Screeners, in the panel's current place (right, bottom or own window). The Blbr screen has its own
current screen, saved screens, undo, CSV export and row pick, as the Stock Screener does. A new Blbr screen opens on
India when the India market is available (REQ-SCREEN-MKT-001), else on USA. Picking a row sets the chart's symbol.

implementations:
  - src/data/right-rail-tabs.ts:TOP_TABS
  - src/data/screener-store.ts:screenerStore
  - src/data/screener-catalog.ts:defaultBlbrScreen
  - src/window/shell/app-dialogs.ts:onRailTabSelect
  - src/window/screener/ScreenerPanel.tsx:ScreenerPanel
  - src/App.tsx:App

verifies:
  - src/data/__tests__/blbr-screen.test.ts:aNewBlbrScreenOpensOnIndia
  - src/data/__tests__/blbr-screen.test.ts:theBlbrScreenKeepsItsOwnScreen

## Acceptance
<!-- id: REQ-BLBR-003.A1 -->
- Clicking "Blbr" opens the panel titled Blbr; clicking it again closes it. Switching to Stock Screener and back brings the Blbr screen's own filters back.
<!-- id: REQ-BLBR-003.A2 -->
- A saved Blbr screen opens as a Blbr screen, with its Trend filter.
<!-- id: REQ-BLBR-003.A3 -->
- Clicking a row sets the chart's symbol.
<!-- id: REQ-BLBR-003.A4 -->
- The button label, panel title and every new text are translated in each shipped language.
<!-- id: REQ-BLBR-003.A5 -->
- Without the India market (Zerodha plugin not enabled), a new Blbr screen opens on USA and shows the USA Trend (REQ-BLBR-010).

<!-- id: REQ-BLBR-004 -->
## The Blbr screen MUST show a Trend column with a coloured badge

The Blbr screen has the Stock Screener's column sets with Trend after Chg % (Overview: before Vol), and "Since"
(bars since the signal) after it. Trend cannot be removed from the Blbr screen; Since and the other columns are
added, removed and reordered as in the screener. The cell is a badge: `Bl<n>` with the chart's up colour, `Br<n>`
with its down colour. A row without the value shows "—". Further columns that can be added: Bull, Bear, Bull %,
Bear %. A market that does not give the fields shows them as not available and the status says "The Trend is not
available for this market: choose India or USA."; otherwise the status says how many rows have a Trend.

implementations:
  - src/data/screener-catalog.ts:BLBR_COLUMNS
  - src/data/screener-catalog.ts:BLBR_COLUMN_SETS
  - src/data/screener-format.ts:formatCell
  - src/window/screener/ScreenerTable.tsx:ScreenerTable

verifies:
  - src/data/__tests__/blbr-screen.test.ts:trendCellsAreBadges
  - src/data/__tests__/blbr-screen.test.ts:trendSitsAfterChange

## Acceptance
<!-- id: REQ-BLBR-004.A1 -->
- A row with `blbr.signed` 9 shows a green `Bl9`; −2 shows a red `Br2`; no value shows "—".
<!-- id: REQ-BLBR-004.A2 -->
- The column menu offers no "Remove" for Trend in the Blbr screen; the Stock Screener does not show Trend unless added.
<!-- id: REQ-BLBR-004.A3 -->
- On India the status reads, for example, "Trend from daily bars · 1 834 of 1 902 stocks"; on USA the count grows while the history loads, for example "Trend from daily bars · 1 200 of 5 971 stocks".

<!-- id: REQ-BLBR-005 -->
## The Trend filter MUST match by series and count

The Trend pill opens a filter with Series (Any, BL, BR), a condition (above, above or equal, below, below or equal,
equal, between) and a count. A row with no Trend is never matched. The pill reads its condition (`BL > 5`).

implementations:
  - src/data/screener-query.ts:filterClauses
  - src/data/screener-query.ts:pillTexts
  - src/window/screener/FilterEditor.tsx:ManualSetup

verifies:
  - src/data/__tests__/blbr-screen.test.ts:filtersMatchBySeriesAndCount
  - src/data/__tests__/blbr-screen.test.ts:pillsReadTheirCondition
  - src-tauri/src/plugins/screener.rs:trend_filters_match_by_series_and_count

## Acceptance
<!-- id: REQ-BLBR-005.A1 -->
- "BL > 5" matches Bl6 and higher and no BR row; "BR < 3" matches Br1 and Br2.
<!-- id: REQ-BLBR-005.A2 -->
- "Any >= 4" matches Bl4 and Br4 and higher; "BL between 2 and 4" matches Bl2, Bl3, Bl4.
<!-- id: REQ-BLBR-005.A3 -->
- Rows with "—" match no Trend filter; Reset removes the filter.

<!-- id: REQ-BLBR-006 -->
## Sorting on Trend MUST order by the signed count

Ascending puts the longest BR series first and the longest BL series last; descending the reverse. Rows without a
Trend come last in both directions.

implementations:
  - src/data/screener-catalog.ts:BLBR_COLUMNS

verifies:
  - src-tauri/src/plugins/screener.rs:trend_sorts_by_the_signed_count

## Acceptance
<!-- id: REQ-BLBR-006.A1 -->
- Descending order of Bl12, Br8, —, Bl1, Br1 is Bl12, Bl1, Br1, Br8, —.
<!-- id: REQ-BLBR-006.A2 -->
- Ascending order of the same rows is Br8, Br1, Bl1, Bl12, —: a row without a Trend is never sorted first.

<!-- id: REQ-BLBR-007 -->
## While the Blbr screen is open, a Blbr records panel MUST list the chart's bars with their BL/BR values

The panel sits under the chart, where the Strategy Tester report shows, with a resizable height. It lists every bar
the chart has loaded for its symbol at its interval, oldest first, with Date, Open, High, Low, Close, Volume, Trend,
Bull, Bear, Bull % and Bear %. Signal rows show the badge. Changing the chart's symbol or interval, or more history
loading, recomputes the rows. The header names the symbol and interval and the latest Trend with its age
("Bl9 · 1 bar ago"), and offers "Download as CSV". Dates are dd/mm/yyyy, intraday rows with the time. The panel
opens scrolled to the newest bar.

implementations:
  - src/window/blbr/BlbrRecordsPanel.tsx:BlbrRecordsPanel
  - src/window/blbr/blbr-records.ts:recordsOf
  - src/window/blbr/blbr-records.ts:recordsCsv
  - src/App.tsx:App

verifies:
  - src/window/blbr/__tests__/blbr-records.test.ts:theNewestRowsReadAsTheSheet
  - src/window/blbr/__tests__/blbr-records.test.ts:anotherIntervalsBarsGiveTheirOwnRows
  - src/window/blbr/__tests__/blbr-records.test.ts:theCsvIsTheTable

## Acceptance
<!-- id: REQ-BLBR-007.A1 -->
- With HINDZINC 1D loaded, the 13/05/2026 row reads Bl9, Bull 676.80, Bear 639.20, and the 14/05/2026 row has no label, the same levels and Bull % 1.13.
<!-- id: REQ-BLBR-007.A2 -->
- Switching the chart to 1W recomputes the rows on weekly bars; switching the symbol shows the new symbol's rows.
<!-- id: REQ-BLBR-007.A3 -->
- The CSV has the same rows and columns as the table, in the same order.
<!-- id: REQ-BLBR-007.A4 -->
- Closing the Blbr screen hides the panel; the Strategy Tester report shows again if it was open.

<!-- id: REQ-BLBR-008 -->
## While the Blbr screen is open, the chart MUST show the BL/BR signals and levels

On the chart's price pane: each signal bar carries its label (`Bl` labels above the bar in the up colour, `Br`
labels below it in the down colour), Bull and Bear are drawn as step lines with their price labels on the scale, and
the legend shows "Blbr" with the latest label, Bull and Bear. They follow the chart's symbol and interval and are
gone when the Blbr screen closes. They are not drawings: they are not saved with the layout or undone.

implementations:
  - src/window/blbr/blbr-overlay.ts:BlbrOverlay
  - src/window/chart/ChartView.tsx:ChartView
  - src/window/chart/view/legend.tsx:createLegend

## Acceptance
<!-- id: REQ-BLBR-008.A1 -->
- With HINDZINC 1D, the 13/05/2026 bar carries `Bl9`, and the legend reads "Blbr Bl9 Bull 676.80 Bear 639.20".
<!-- id: REQ-BLBR-008.A2 -->
- Closing the Blbr screen removes the labels, lines and legend entry; reopening it brings them back.
<!-- id: REQ-BLBR-008.A3 -->
- The marks are not in the object tree, not in a saved layout and not affected by undo.
<!-- id: REQ-BLBR-008.A4 -->
- A chart whose loaded bars give no signal shows no labels or lines, and the legend reads "Blbr —".

<!-- id: REQ-BLBR-009 -->
## The rule MUST step one bar at a time from a saved state

The Rust rule is a state (both levels, the active side, both counts, the last signal's side and bar high and low,
the previous bar's high and low, the latest signal and the bars since it) and a step that takes one bar's high, low
and close. The state is saved as a fixed list of numbers with the rule's version; a saved state of another version is
not used.

implementations:
  - src-tauri/crates/blbr/src/lib.rs:State
  - src-tauri/crates/blbr/src/lib.rs:blbr

verifies:
  - src-tauri/crates/blbr/src/lib.rs:stepping_from_a_saved_state_equals_one_run
  - src-tauri/crates/blbr/src/lib.rs:a_state_of_another_version_is_not_read

## Acceptance
<!-- id: REQ-BLBR-009.A1 -->
- On the 5 000 random bars, saving the state after any bar, reading it back and stepping the rest gives the same labels, levels and ages as one run over all of them.
<!-- id: REQ-BLBR-009.A2 -->
- A saved state of another version, or of the wrong length, reads as none.

<!-- id: REQ-BLBR-010 -->
## USA rows MUST carry the BL/BR values from daily bars downloaded once and a state kept on this computer

While a screen shows or filters a `blbr.*` field, the app seeds, for each of the screen's USA stocks without a saved
state, the rule from the newest 500 of its daily bars up to the daily state's session, read from the store the daily
chart reads (REQ-BLBR-012), and saves the state at that session in its cache folder. When the daily state moves one
session on and the market snapshot shows that session closed, the saved state is stepped with the snapshot's bar.
Otherwise (several sessions on, a split, another rule version) the state is computed again from the store, from the
session it was seeded from. Work runs in the background, a few stocks at a time, the screen's stocks first; until a
stock is seeded it has none of the fields. During the session the row's values are the saved state stepped with the
live bar, as the other daily columns are. The status counts the stocks loaded.

implementations:
  - src-tauri/crates/core/src/screener/blbr.rs:Store
  - src-tauri/crates/core/src/screener/blbr.rs:with_trend
  - src-tauri/crates/core/src/screener/fields.rs:state_num
  - src/window/screener/ScreenerPanel.tsx:ScreenerPanel

verifies:
  - src-tauri/crates/core/src/screener/blbr.rs:a_seeded_stock_gets_the_fields
  - src-tauri/crates/core/src/screener/blbr.rs:the_next_session_steps_from_the_snapshot
  - src-tauri/crates/core/src/screener/blbr.rs:a_split_seeds_again
  - src-tauri/crates/core/src/screener/blbr.rs:the_live_bar_steps_the_saved_state
  - src-tauri/crates/core/src/data/market_rest/allowance.rs:background_work_leaves_the_reserve

## Acceptance
<!-- id: REQ-BLBR-010.A1 -->
- On first load with no saved state, each USA stock's state is seeded from the newest 500 stored bars; after a restart on the same session nothing is read again.
<!-- id: REQ-BLBR-010.A2 -->
- When the daily state moves one session on and the snapshot shows that session closed, no bars are read; the values equal the rule run over the seed's bars and that session's bar.
<!-- id: REQ-BLBR-010.A3 -->
- A stock whose saved close differs from the daily state's close of that session, or whose snapshot's previous close differs from the saved close (a split), is computed again from the store.
<!-- id: REQ-BLBR-010.A4 -->
- During the session, a live price above the saved Bull shows the next BL label with `blbr.bars_ago` 0.
<!-- id: REQ-BLBR-010.A5 -->
- A failed download leaves the stock without the fields and is tried again later; the other stocks go on.
<!-- id: REQ-BLBR-010.A6 -->
- The seeder reads a new symbol only while the app's count of the day's gateway symbols (specs/daily-series-cache.md REQ-DSER-003, the chart's included) is under 4,900, the screen's stocks largest first; a stock already in the store or read that day needs none. It stops for the day when the gateway says the limit is reached; the others are seeded the next days.

<!-- id: REQ-BLBR-011 -->
## India rows MUST step a state saved by the plugin instead of reading their history again

The plugin saves each stock's rule state at its last closed daily bar, with that bar's time and close, in its cache
folder. Each refresh steps the saved state with the closed bars after it, then the live session for the row's values.
A stock without a saved state, or whose stored bar at the saved time has another close (a correction, an adjusted
history), is seeded again from its newest 500 stored bars.

implementations:
  - plugins/kit/src/blbr.rs:Saved
  - plugins/kit/src/feed.rs:screen_rows

verifies:
  - plugins/kit/src/blbr.rs:a_saved_state_steps_only_the_new_bars
  - plugins/kit/src/blbr.rs:a_changed_bar_seeds_again

## Acceptance
<!-- id: REQ-BLBR-011.A1 -->
- With a saved state at yesterday's bar, a refresh gives the values of the rule over the seed's bars, yesterday's and the live session.
<!-- id: REQ-BLBR-011.A2 -->
- After a restart the saved state is read from the cache folder; the values do not change.
<!-- id: REQ-BLBR-011.A3 -->
- A stored bar at the saved time with another close seeds the stock again.
<!-- id: REQ-BLBR-011.A4 -->
- A missing or unreadable saved file, or one of another version, is not an error: every stock is seeded again.

<!-- id: REQ-BLBR-012 -->
## The USA daily bars MUST come from the daily chart's store, never downloaded twice

The seeder reads a stock's daily bars from the store the daily chart reads: one compressed file per stock
(specs/daily-series-cache.md REQ-DSER-001), over the chart's window (30 years) and a few sessions before it. A stock
opened on a daily chart is not downloaded for the Trend, and a stock the seeder downloaded opens on the daily chart
from disk. The store downloads only the sessions it lacks (all of them after a split, which changes the stock's
split epoch). The store holds closed sessions: when the daily state's session closed today, its bar is the market
snapshot's.

implementations:
  - src-tauri/crates/core/src/screener/blbr.rs:trend_from
  - src-tauri/crates/core/src/screener/blbr.rs:window_from
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:daily_stored

verifies:
  - src-tauri/crates/core/src/screener/blbr.rs:a_seeded_stock_gets_the_fields
  - src-tauri/crates/core/src/screener/blbr.rs:a_session_closed_today_takes_the_snapshot_bar

## Acceptance
<!-- id: REQ-BLBR-012.A1 -->
- A stock whose stored series reaches the daily state's session is seeded with no download and is not counted in the day's allowance.
<!-- id: REQ-BLBR-012.A2 -->
- A daily state's session that closed today is taken from the snapshot's bar; without it the stock is left for later, not seeded from older bars.
<!-- id: REQ-BLBR-012.A3 -->
- A stock the seeder downloaded opens on a daily chart with no download of its closed sessions.

<!-- id: REQ-BLBR-013 -->
## The Blbr records panel MUST show each bar's RSI (14) with the gain, loss and averages behind it

After Trend, the panel has five more columns: **RSI (14)**, **Gain**, **Loss**, **Avg Gain** and **Avg Loss**, the
same calculation as the chart's RSI 14 on close. A bar's Gain is its close's rise from the previous close (0 when it
fell), its Loss the fall (0 when it rose); the first bar has neither. Avg Gain and Avg Loss are Wilder's averages over
14 bars: the first is the plain mean of the first 14 gains (losses), each later one (previous × 13 + this bar's) / 14.
RSI is 100 − 100 / (1 + Avg Gain / Avg Loss): 100 when Avg Loss is 0, 0 when Avg Gain is 0. A bar before the 15th has
no averages and no RSI. Gains, losses and averages are shown as prices, RSI with two decimals.

Clicking an Avg Gain cell highlights the Gain cells of that bar and the 13 bars before it (the average's window);
clicking an Avg Loss cell does the same for the Loss cells. The clicked cell is marked. Clicking it again, or another
symbol or interval, clears the highlight; clicking another average moves it. The cells are reachable with the
keyboard (Enter or Space). The CSV has the five columns in the same place, at full precision.

implementations:
  - src/window/blbr/blbr-records.ts:rsiOf
  - src/window/blbr/blbr-records.ts:recordsOf
  - src/window/blbr/blbr-records.ts:windowOf
  - src/window/blbr/blbr-records.ts:togglePick
  - src/window/blbr/blbr-records.ts:pickedCells
  - src/window/blbr/blbr-records.ts:recordsCsv
  - src/window/blbr/BlbrRecordsPanel.tsx:BlbrRecordsPanel

verifies:
  - src/window/blbr/__tests__/blbr-records.test.ts:theRsiMatchesTheChartsRsi
  - src/window/blbr/__tests__/blbr-records.test.ts:theAveragesAreWildersOverFourteenBars
  - src/window/blbr/__tests__/blbr-records.test.ts:anAveragesWindowIsItsBarAndTheThirteenBefore
  - src/window/blbr/__tests__/blbr-records.test.ts:clickingAnAverageHighlightsItsWindow

## Acceptance
<!-- id: REQ-BLBR-013.A1 -->
- With HINDZINC 1D loaded, each row's RSI (14) equals the chart's RSI 14 close on that bar (to 1e-9).
<!-- id: REQ-BLBR-013.A2 -->
- The 15th bar's Avg Gain is the mean of the gains of bars 2 to 15; the 16th's is (that × 13 + bar 16's gain) / 14.
<!-- id: REQ-BLBR-013.A3 -->
- The first bar has no Gain or Loss; bars 1 to 14 have no Avg Gain, Avg Loss or RSI.
<!-- id: REQ-BLBR-013.A4 -->
- Clicking the 05/06/2026 Avg Gain cell highlights the Gain cells of 05/06/2026 and the 13 rows above it; clicking it again clears them; clicking its Avg Loss cell then highlights those rows' Loss cells instead.
<!-- id: REQ-BLBR-013.A5 -->
- The CSV header reads Date,Open,High,Low,Close,Volume,Trend,RSI (14),Gain,Loss,Avg Gain,Avg Loss,Bull,Bear,Bull %,Bear %.
