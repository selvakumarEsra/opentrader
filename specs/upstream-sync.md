---
id: UPS-DOC
title: Upstream merge, what the fork does differently
owner: selvakumarEsra
priority: high
version: 2
depends_on: [PERF-DOC, DAILY-SERIES-DOC, INHUB-DOC, FORK-RELEASE-DOC]
---

<!-- id: UPS-DOC -->
# Upstream merge, what the fork does differently

The fork takes upstream's commits (deepentropy/opentrader) in upstream order, as planned in
`merge-review/MERGE-REVIEW.md` and `merge-review/assessment.tsv`. Most picks behave as upstream does and need no spec
here. This document is the contract for the picks the fork does **not** take as they are: where the fork keeps its
own code, carries upstream's behaviour into that code, or guards a fork-only case (Indian and plugin symbols, the
fork's release key, the fork's brokers). Upstream commits are named by their short hash.

Scope: the plugin quote batch, the server clock and study/script run keys, the daily series cache, the plugin
catalog and its signing, broker order changes, watchlist metric columns, community and sign-in in releases, the
script libraries, formula symbols and screener fields.

Non-goals: picks taken as they are (they follow upstream and their own tests); the hub's replacement of upstream's
community and account servers (hub specs); the optional groups (Scalping Desk, Themes, Script Lab) beyond what
REQ-UPS-004 says of the Desk.

<!-- id: REQ-UPS-001 -->
## Plugin quotes MUST keep reaching the windows through the fork's one quote batch

The fork keeps its quote batch (`src-tauri/src/plugins/quote_batch.rs`, REQ-PERF-003); upstream's outbox
(`plugins/outbox.rs`, 239b4549) is not taken, and no second batching path is added. Every event a data plugin's quote
makes for the windows (bar, trade of a seconds chart, bid/ask, last price) goes out through the batch, and the batch
keeps REQ-PERF-003's rules: the newest bar per symbol about once a display frame, a bar whose time is over sent at
once with its last values, last prices every 100 ms. The host's alert engine still gets every quote as it comes.
Only a charted symbol's quote queues a bar; any quote's last price goes to the watchlists.

implementations:
  - src-tauri/src/plugins/quote_batch.rs:QuoteBatch
  - src-tauri/src/plugins/quote_batch.rs:flush
  - src-tauri/src/plugins/data.rs:quote_events
  - src-tauri/src/plugins/data.rs:queue_quote
  - src-tauri/src/plugins/data.rs:on_quote

verifies:
  - src-tauri/src/plugins/data.rs:a_hundred_quotes_of_one_minute_send_one_bar_one_trade_and_one_bid_ask
  - src-tauri/src/plugins/data.rs:a_quote_of_a_new_minute_sends_the_minute_before_at_once_with_its_last_close
  - src-tauri/src/plugins/data.rs:the_quote_batch_is_the_only_plugin_quote_batcher
  - src-tauri/src/plugins/quote_batch.rs:quotes_are_sent_newest_per_symbol_per_flush_closed_bars_at_once
  - src-tauri/src/plugins/quote_batch.rs:a_bar_goes_to_the_windows_that_chart_its_symbol
  - src-tauri/src/plugins/data.rs:a_quote_of_a_symbol_no_window_charts_sends_its_last_price_only

**Acceptance**
<!-- id: REQ-UPS-001.A1 -->
- 100 quotes of one symbol within one flush, all of one minute, send the windows one bar, at most one trade and at most one bid/ask event, each the newest.
<!-- id: REQ-UPS-001.A2 -->
- A quote of a new minute sends the previous minute's bar at once, with that minute's last close, before the next flush.
<!-- id: REQ-UPS-001.A3 -->
- The app's source holds no module that batches plugin quotes besides the quote batch, and the REQ-PERF-003 tests still pass.
<!-- id: REQ-UPS-001.A4 -->
- A quote of a symbol no window charts sends no bar and no seconds-chart trade; its last price still reaches the watchlists.

<!-- id: REQ-UPS-002 -->
## The quotes of one second of a charted plugin symbol MUST reach seconds charts as one trade that keeps their open, high and low

Upstream's seconds bars from plugin quotes (20279e63) and their per-second merge (239b4549) are carried into the
quote batch. For a symbol a chart shows, each quote becomes a trade of the quote's time, price and the volume its
minute bar (else its day bar) gained since the quote before. Within one flush, the trades of one symbol in the same
second join into one: the first price is its open, the highest its high, the lowest its low, the last its price and
time, the volumes summed. Seconds charts, compared symbols and scripts' lower-timeframe bars take these trades in.

implementations:
  - src-tauri/src/plugins/quote_batch.rs:QuoteBatch::second_trade
  - src-tauri/src/plugins/data.rs:traded_since
  - src-tauri/src/plugins/data.rs:quote_events
  - src/data/datafeed-live.ts

verifies:
  - src-tauri/src/plugins/quote_batch.rs:the_quotes_of_one_second_join_into_one_trade_that_keeps_their_range
  - src-tauri/src/plugins/quote_batch.rs:two_seconds_or_two_symbols_send_two_trades_in_time_order
  - src-tauri/src/plugins/data.rs:a_minute_bar_with_less_volume_than_the_quote_before_adds_no_negative_volume
  - src-tauri/src/plugins/data.rs:a_quote_trades_the_volume_its_bar_gained_since_the_one_before
  - src/data/__tests__/plugin-trades.test.ts:takes the range of one second's quotes sent together (REQ-UPS-002)

**Acceptance**
<!-- id: REQ-UPS-002.A1 -->
- Quotes at 10.0, 10.3, 9.8 and 10.1 within one second, with volume gains 5, 2, 0 and 3, send one trade: open 10.0, high 10.3, low 9.8, price 10.1, volume 10.
<!-- id: REQ-UPS-002.A2 -->
- Quotes in two different seconds within one flush send two trades, in time order.
<!-- id: REQ-UPS-002.A3 -->
- Quotes of two symbols in the same second send one trade per symbol; neither takes the other's prices.
<!-- id: REQ-UPS-002.A4 -->
- A quote whose minute bar has less volume than the quote before (a new minute, or the source corrected it) adds no negative volume.

<!-- id: REQ-UPS-003 -->
## A plugin quote's bid and ask MUST be batched, the newest per symbol per flush

Upstream's bid and ask of plugin quotes (328fc9e2, Plugin API 11: `bid`, `ask`, `bidSize`, `askSize` in
`data.quote`) go through the quote batch, not one event per quote. A quote that carries a bid or an ask, of a symbol
a chart shows (or a level 1 view, REQ-UPS-004), replaces that symbol's waiting bid/ask; each flush sends what is
waiting. The fork's data plugins (Zerodha, Dhan, moomoo) send the bid and ask their broker's stream gives. The fork's
own Plugin API additions are renumbered so the app's API version and `plugins/PROTOCOL.md` name one consistent number
for each addition (API 12, both). Zerodha takes the best level of a full packet's depth, Dhan streams full packets
for theirs, and moomoo subscribes OpenD's order book in a request of its own (refused, prices still stream). The
plugins' manifests keep their `api`: the app reads `bid` and `ask` of any plugin.

implementations:
  - src-tauri/src/plugins/data.rs:quote_events
  - src-tauri/src/plugins/quote_batch.rs:QuoteBatch::chart_quote
  - plugins/kit/src/live.rs:Minutes::tick
  - plugins/zerodha/src/ticker.rs:parse
  - plugins/zerodha/src/ticker.rs:tick_of
  - plugins/dhan/src/feed.rs:parse
  - plugins/moomoo/src/stream.rs:Quotes::book_push
  - plugins/moomoo/src/stream.rs:quote_of
  - plugins/PROTOCOL.md

verifies:
  - src-tauri/src/plugins/quote_batch.rs:the_bids_and_asks_of_a_flush_send_the_newest_per_symbol
  - src-tauri/src/plugins/data.rs:a_quote_without_bid_and_ask_makes_no_bid_ask_event
  - plugins/kit/src/live.rs:a_quote_carries_the_bid_and_ask_only_when_the_tick_has_them
  - plugins/zerodha/src/ticker.rs:a_full_packets_depth_gives_the_best_bid_and_ask
  - plugins/zerodha/tests/app_protocol.rs:logs_in_lists_fetches_history_and_streams
  - plugins/dhan/src/feed.rs:a_full_packets_depth_gives_the_best_bid_and_ask
  - plugins/dhan/tests/app_protocol.rs:makes_a_token_lists_fetches_history_and_streams
  - plugins/moomoo/src/stream.rs:order_book_pushes_give_the_quotes_their_bid_and_ask
  - plugins/moomoo/tests/app_protocol.rs:the_order_book_gives_the_quotes_their_bid_and_ask
  - src/data/__tests__/bid-ask.test.ts:keeps the newest quote; an older one (a snapshot behind the stream) does not replace it

**Acceptance**
<!-- id: REQ-UPS-003.A1 -->
- 50 quotes of one charted symbol with changing bid/ask within one flush send one bid/ask event, carrying the last quote's bid, ask and sizes.
<!-- id: REQ-UPS-003.A2 -->
- A quote without bid and ask sends no bid/ask event and leaves the chart's last bid and ask lines as they were.
<!-- id: REQ-UPS-003.A3 -->
- With the Zerodha plugin streaming NSE:RELIANCE in full mode, a chart of NSE:RELIANCE with "Bid and ask" on draws both lines within one second of a quote.
<!-- id: REQ-UPS-003.A4 -->
- A plugin that declares an API version before bid/ask works unchanged: its quotes draw no bid/ask lines and raise no error.

<!-- id: REQ-UPS-004 -->
## When the Scalping Desk is taken, its level 1 views MUST get plugin quotes through the quote batch

Upstream's Desk (643e6e87) adds level 1 subscriptions: the symbols a desk window shows. In the fork these symbols are
subscribed to the serving plugin like a chart's, and their bid/ask and trades are sent through the quote batch to the
windows that show them, so Zerodha, Dhan and moomoo bid and ask reach the desk windows. A closed window drops its
level 1 symbols. If the Desk group is not taken, this requirement does not apply. (It is taken.)

implementations:
  - src-tauri/src/plugins/data.rs:set_level1
  - src-tauri/src/plugins/data.rs:drop_owner
  - src-tauri/src/plugins/data.rs:stream_sets
  - src-tauri/src/plugins/data.rs:quote_events
  - src-tauri/src/plugins/quote_batch.rs:level1_windows

verifies:
  - src-tauri/src/plugins/data.rs:a_level_1_symbol_no_chart_shows_gets_its_bid_and_ask_only
  - src-tauri/src/plugins/data.rs:a_closed_desk_window_drops_its_level_1_symbols_from_the_stream
  - src-tauri/src/plugins/quote_batch.rs:a_bid_and_ask_also_go_to_the_windows_that_show_level_1_of_its_symbol

**Acceptance**
<!-- id: REQ-UPS-004.A1 -->
- A desk quote window on NSE:INFY, with no chart of NSE:INFY open, shows the Zerodha plugin's bid and ask, updated at most once per flush.
<!-- id: REQ-UPS-004.A2 -->
- Closing the last desk window of a symbol that no chart or watchlist shows unsubscribes it from the plugin.
<!-- id: REQ-UPS-004.A3 -->
- A level 1 symbol no plugin serves is returned to the caller as not served (for the app's own stream), not subscribed to any plugin.

<!-- id: REQ-UPS-005 -->
## Studies and scripts MUST NOT recalculate when only the clock moved

The server clock (7333ed79) puts the current time (`now`) in the chart context of studies and scripts. It is taken
only together with b68baad2, f293cb50 and 91c23d45: the job key of a built-in study, and the run key shared by user
scripts and strategies, leave the clock out, while the job still carries it. A study runs again on new bars, new
inputs or a new chart context other than the clock. Until the server clock is in, later picks that read
`crate::clock` read the computer's clock instead. The four commits are on the branch, all of wave 2. A3 is measured
by hand on a release build (Activity Monitor or Task Manager over a minute of idle); no automated check.

implementations:
  - src/window/chart/indicators/symbol-requests.ts:chartContextKey
  - src/window/chart/indicators/indicator-layer.ts:studyJobKey

verifies:
  - src/window/chart/indicators/__tests__/clock-run-keys.test.ts:REQ-UPS-005.A1 contexts that differ only in now give the same study job key and script run key
  - src/window/chart/indicators/__tests__/clock-run-keys.test.ts:REQ-UPS-005.A1 a context of another symbol, interval or session gives another key
  - src/window/chart/indicators/__tests__/strategy-run-key.test.ts:does not run the backtest again when only the clock moved: a report drawn asks for no other run (#249)
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-005.A4 the four commits are of one wave
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-005.A4 the branch that takes the clock takes the three key commits

**Acceptance**
<!-- id: REQ-UPS-005.A1 -->
- Two chart contexts that differ only in `now` give the same study job key and the same script run key; a context that differs in symbol, interval or session gives a different key.
<!-- id: REQ-UPS-005.A2 -->
- A strategy's backtest does not start again when only the clock moved, and does on a new bar.
<!-- id: REQ-UPS-005.A3 -->
- A release build with one chart of 5-minute bars, Pivot Points Standard and the same source saved as a user script, no data arriving, uses under 10% of one core over a minute of idle.
<!-- id: REQ-UPS-005.A4 -->
- No commit in the merge takes 7333ed79 without the three key commits in the same wave checkpoint.

<!-- id: REQ-UPS-006 -->
## The server clock MUST take its time from the fork's data servers, and the fork's own time reads MUST use it

Besides upstream's sources (the gateway's `X-Server-Time`, then a plugin's `data.serverTime`), the hub's Market API
answers carry `X-Server-Time` (HUB REQ-MKT-007) and count as a data server's reading. The source follows the symbol
(owner decision, 26/12/2026): a US symbol's time is the gateway's, an Indian symbol's the hub's, and anything else
(not tied to a symbol, or of another market) the gateway's. When the server a symbol reads has given no time, the
other server's reading is used, then a plugin's `data.serverTime`, then the computer's clock (REQ-INHUB-007). The
fork's own reads of the current time that upstream has not seen (Blbr, the hub's Indian symbols' sessions, the Stock
panel) read the server clock of their symbol instead of the computer's clock.

implementations:
  - src-tauri/crates/core/src/clock.rs:Clock
  - src-tauri/crates/core/src/clock.rs:Market
  - src-tauri/crates/core/src/clock.rs:now_ms_for
  - src-tauri/crates/core/src/data/calendar.rs:SessionCalendar
  - src-tauri/src/hub_market.rs:observe_time
  - src/data/server-clock.ts:serverNow
  - src/data/market-session.ts:marketSession

verifies:
  - src-tauri/crates/core/src/clock.rs:the_hubs_time_sets_the_clock
  - src-tauri/crates/core/src/clock.rs:no_server_time_is_the_computers_clock
  - src-tauri/crates/core/src/clock.rs:each_market_reads_its_own_server
  - src-tauri/crates/core/src/data/calendar.rs:an_indian_session_reads_the_indian_clock
  - src/data/__tests__/server-clock-markets.test.ts:reads the hub's time for an Indian symbol and the gateway's for the others

**Acceptance**
<!-- id: REQ-UPS-006.A1 -->
- With no gateway token set and the hub set, a hub answer stamped 3 000 ms ahead of the computer's clock moves the app's clock 3 000 ms ahead, and the Diagnostics Clock line says so.
<!-- id: REQ-UPS-006.A2 -->
- With neither gateway, hub nor plugin server time, the clock is the computer's clock.
<!-- id: REQ-UPS-006.A3 -->
- With the computer's clock set 10 minutes wrong and the hub answering, the NSE session state of the Stock panel and Blbr equals the one of the hub's time.
<!-- id: REQ-UPS-006.A4 -->
- With both the gateway and the hub answering, 2 s apart, a US symbol's countdown never reads the hub's time and an Indian symbol's never reads the gateway's.

<!-- id: REQ-UPS-007 -->
## The fork's one-file-per-stock daily series MUST stay the only daily bar cache

Upstream's daily bars packed in one file per symbol (6374a587) are not taken: the fork's daily series
(REQ-DSER-001, REQ-DSER-002) already keeps a stock's closed daily bars in one file, and a second daily cache would
let two copies disagree. Later upstream picks that touch the daily cache path are re-expressed on the series.
A daily download writes the series file only, never files per session, even when nothing closed is left.

implementations:
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:fetch_aggs_cached
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:downloaded_series
  - src-tauri/crates/core/src/data/market_rest/cache.rs:clear_market_data_cache
  - src-tauri/crates/core/src/data/market_rest/cache.rs:remove_clearable

verifies:
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:a_daily_download_makes_the_series_of_its_closed_sessions
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:the_daily_path_writes_its_series_only
  - src-tauri/crates/core/src/data/market_rest/cache.rs:clear_cache_leaves_no_daily_bar_file
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_series_reads_back_exactly
  - src-tauri/crates/core/src/data/market_rest/series.rs:the_next_session_is_appended

**Acceptance**
<!-- id: REQ-UPS-007.A1 -->
- After a daily chart load of a stock with no cached data, its closed daily bars are on disk in its series file only; no other per-symbol daily file is written.
<!-- id: REQ-UPS-007.A2 -->
- "Clear cache" leaves no daily bar file of any stock.
<!-- id: REQ-UPS-007.A3 -->
- The REQ-DSER-001 and REQ-DSER-002 tests pass after the merge.

<!-- id: REQ-UPS-008 -->
## A history window that reaches today MUST ask its live tail from its own start, not from today

Upstream's fix of out-of-order bars (123b8e6c) applies to both of the fork's paths that add a live tail: the warm
per-session path and the daily series' served path. A window `[from, to]` with `to` on or after today asks the live
part from the later of `from` and today, to `to`; a window that ends before today asks none. Chunk pages are joined
in time order, one bar per time.

implementations:
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:live_tail_window
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:fetch_aggs_cached
  - src-tauri/crates/core/src/history/span.rs:join_pages

verifies:
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:a_chunk_after_today_does_not_ask_today_again
  - src-tauri/crates/core/src/data/market_rest/aggs.rs:chunks_of_a_series_served_load_ask_today_once
  - src-tauri/crates/core/src/history/tests.rs:overlapping_chunks_join_once

**Acceptance**
<!-- id: REQ-UPS-008.A1 -->
- With today Monday 14/12/2026: window 12–14/12 asks 14–14/12; window 15–15/12 asks 15–15/12; window 08–11/12 asks none; window 08–15/12 asks 14–15/12.
<!-- id: REQ-UPS-008.A2 -->
- A daily load served from the series with a live tail, cut into chunks that end after today, gives today's session once.
<!-- id: REQ-UPS-008.A3 -->
- No bar reaching the chart from a chunked load is older than or equal in time to the bar before it.

<!-- id: REQ-UPS-009 -->
## A preferred share and another company MUST NOT share stored bars, in the per-session cache or the daily series

Upstream's cache key fix (84b42729) names a ticker's per-session cache folder so a share class (T/PC, the source's
`TpC`) and another company (TPC) keep two folders on a case-insensitive disk. In the fork, the per-session folders
and the corporate-action prune use that name. Because the fork built daily series files from per-session folders, the
series of the companies that shared a folder (BCPC, INNPF, TPC) and of the preferred shares that shared it with them
are not served again: they are loaded again once. Every other stock keeps its stored bars and series.

implementations:
  - src-tauri/crates/core/src/data/market_rest/cache.rs:ticker_folder
  - src-tauri/crates/core/src/data/market_rest/cache.rs:ONCE_SHARED
  - src-tauri/crates/core/src/data/market_rest/series.rs:file_name

verifies:
  - src-tauri/crates/core/src/data/market_rest/tests.rs:each_ticker_has_its_own_cache_folder
  - src-tauri/crates/core/src/data/market_rest/series.rs:a_series_seeded_from_a_shared_folder_is_loaded_again_once
  - src-tauri/crates/core/src/data/market_rest/series.rs:file_names_keep_case_apart

**Acceptance**
<!-- id: REQ-UPS-009.A1 -->
- The per-session cache folders of `TpC` and `TPC` differ on a case-insensitive file system.
<!-- id: REQ-UPS-009.A2 -->
- A series file of TPC written before the merge is not served after it: the first daily load of TPC downloads its range, and the second is served from the new file.
<!-- id: REQ-UPS-009.A3 -->
- A series file of AAPL written before the merge is served after it without a download.

<!-- id: REQ-UPS-010 -->
## The fork's plugin catalog MUST list only packages signed with the fork's release key

The fork's app checks a catalog package against the fork's release key (REQ-FORK-001), which differs from
upstream's. Upstream's catalog entries and bumps for IBKR and MetaTrader 5 (dacd429b, 65474ab5 and later) carry
upstream's signatures and cannot install: today's ibkr 0.5.0 and mt5 0.3.0 entries point at upstream's zips. Each
catalog entry points at a package released in selvakumarEsra/opentrader, with the checksum and signature of that
package as the fork's workflow made them. An entry whose package is not fork-signed is left out of the catalog.
The repository's `plugins/catalog.json` no longer lists upstream's ibkr and mt5 packages; the app's release merges the
catalog from its plugin jobs' entries (REQ-UPS-011 adds IBKR and MT5 back) and `scripts/check-plugin-catalog.mjs`
checks every entry's address, checksum and signature against `tauri.conf.json`'s pubkey before the catalog is
uploaded: one failure fails the release before it is published.

implementations:
  - plugins/catalog.json
  - scripts/check-plugin-catalog.mjs:catalogProblems
  - scripts/check-plugin-catalog.mjs:minisignProblem
  - .github/workflows/release.yml
  - src-tauri/src/app_update.rs:verify_with

verifies:
  - src/release/__tests__/plugin-catalog.test.ts:every catalog url is a download of a selvakumarEsra/opentrader release
  - src/release/__tests__/plugin-catalog.test.ts:checks a package's checksum and its signature against the release key
  - src/release/__tests__/plugin-catalog.test.ts:refuses a package signed with upstream's key: the fork's release key is another
  - src/release/__tests__/plugin-workflows.test.ts:checks the plugin catalog before uploading it
  - src-tauri/src/app_update.rs:a_package_signed_with_upstreams_key_is_refused

**Acceptance**
<!-- id: REQ-UPS-010.A1 -->
- Every `url` in the published catalog is a download of a selvakumarEsra/opentrader release.
<!-- id: REQ-UPS-010.A2 -->
- For every catalog entry, the downloaded package matches its `sha256` and its `signature` verifies against the fork's `tauri.conf.json` pubkey.
<!-- id: REQ-UPS-010.A3 -->
- Installing IBKR and MT5 from Settings > Plugins on Windows succeeds in a fork release.
<!-- id: REQ-UPS-010.A4 -->
- A catalog entry signed with upstream's key is refused at install with the signature error, and the catalog check fails the release workflow before publishing it.

<!-- id: REQ-UPS-011 -->
## The IBKR and MT5 plugins MUST be built and signed by fork workflows

Upstream's IBKR workflow (ef9b8beb) is reworked for the fork, like `plugin-moomoo.yml`: it builds the Windows
program on a Windows runner, signs the package with the fork's release key from the repository's secrets, and
releases it, its `.sig`, checksums and catalog entry to selvakumarEsra/opentrader only. The MT5 plugin is built,
signed and released by a GitHub workflow of the same kind (owner decision, 26/12/2026), never packaged by hand.
`plugin-ibkr.yml` and `plugin-mt5.yml` follow `plugin-moomoo.yml` (tag, app-release call and manual run; the secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; `plugins/package.py` for the catalog entry), but
fail at once without the signing secrets instead of packaging unsigned. The MT5 run installs a portable MetaTrader 5
terminal on the runner for its MetaEditor (`plugins/mt5/build.ps1 -Include … -NoSign`). The app's release calls both,
so its catalog lists their packages.

implementations:
  - .github/workflows/plugin-ibkr.yml
  - .github/workflows/plugin-mt5.yml
  - .github/workflows/release.yml
  - plugins/package.py:catalog_entry
  - plugins/mt5/build.ps1
  - plugins/ibkr/build.ps1

verifies:
  - src/release/__tests__/plugin-workflows.test.ts:signs with the fork's release key from the secrets, and fails without it before packaging
  - src/release/__tests__/plugin-workflows.test.ts:releases only in selvakumarEsra/opentrader
  - src/release/__tests__/plugin-workflows.test.ts:adds the IBKR and MT5 packages to the release, in the fork only, and waits for them

implementations:
  - .github/workflows/plugin-ibkr.yml
  - .github/workflows/plugin-mt5.yml
  - plugins/ibkr/build.ps1
  - plugins/mt5/build.ps1

**Acceptance**
<!-- id: REQ-UPS-011.A1 -->
- A tag `plugin-ibkr-v<version>` in selvakumarEsra/opentrader releases `ibkr-<version>.zip` with its `.sig` and a catalog entry; the zip verifies against the fork's pubkey.
<!-- id: REQ-UPS-011.A2 -->
- The workflow run in any other repository (upstream) does not release.
<!-- id: REQ-UPS-011.A3 -->
- Without the signing secrets the run fails and releases nothing unsigned to the catalog.
<!-- id: REQ-UPS-011.A4 -->
- A tag `plugin-mt5-v<version>` in selvakumarEsra/opentrader releases `mt5-<version>.zip` with its `.sig` and a catalog entry from the workflow; the zip verifies against the fork's pubkey, and the run in any other repository releases nothing.

<!-- id: REQ-UPS-012 -->
## A broker order change MUST send the order's whole quantity and its filled quantity

Upstream's Plugin protocol change (bfb1d56d): `qty` of `broker.modify` is the order's whole quantity, as in
`orders[].qty` (filled part included), and `filledQty` is what the app had seen filled, always sent (0 when nothing
is). The window still shows and edits what is left to fill. The fork's `plugins/PROTOCOL.md` takes this rule with its
own sections kept.

implementations:
  - src/data/trading/plugin-broker.ts:modify
  - src/data/trading/order-total.ts:wholeOf
  - src-tauri/crates/core/src/plugins/broker.rs:OrderTicket
  - plugins/PROTOCOL.md

verifies:
  - src/data/trading/__tests__/plugin-broker-partly-filled.test.ts
  - src/data/trading/__tests__/plugin-broker-pending.test.ts
  - src-tauri/crates/core/src/plugins/broker.rs:the_filled_part_goes_with_a_modified_order

**Acceptance**
<!-- id: REQ-UPS-012.A1 -->
- For an order of 100 with 40 filled, a new price alone sends `"qty":100,"filledQty":40`.
<!-- id: REQ-UPS-012.A2 -->
- For the same order, the user asking for 80 left to fill sends `"qty":120,"filledQty":40`.
<!-- id: REQ-UPS-012.A3 -->
- For an order with nothing filled, `filledQty` is `0`, never absent.

<!-- id: REQ-UPS-013 -->
## The fork's broker plugins MUST apply a change to a partly filled order to its whole quantity, and refuse one already filled

The fork's moomoo plugin sends moomoo's order change (Trd_ModifyOrder), whose quantity is the order's whole
quantity, so it passes `qty` as it is. It refuses a change when the broker has already filled `qty` or more, with an
error. When `filledQty` is absent (an older app sent what was left), it keeps the order's whole quantity if `qty`
equals what is left at the broker, and refuses otherwise when part is filled. Zerodha and Dhan serve data only
today; a broker capability added to them, or a shared helper in `plugins/kit`, follows the same rule.

moomoo has no brackets (`brackets` and `positionBrackets` are false: a take profit or stop loss is an order of its
own), so A4's exit is a working order changed through the same `broker.modify` path and keeps its whole quantity there.

implementations:
  - plugins/moomoo/src/trade/map.rs:modify_qty
  - plugins/moomoo/src/trade/map.rs:modify_request
  - plugins/moomoo/src/trade/mod.rs:modify
  - plugins/template/plugin.py

verifies:
  - plugins/moomoo/src/trade/map.rs:a_partly_filled_order_changed_keeps_its_whole_quantity
  - plugins/moomoo/tests/app_protocol.rs:a_partly_filled_order_changed_keeps_its_whole_quantity

**Acceptance**
<!-- id: REQ-UPS-013.A1 -->
- moomoo, order of 100 with 40 filled, `"qty":100,"filledQty":40` with a new price: Trd_ModifyOrder carries qty 100 and the new price.
<!-- id: REQ-UPS-013.A2 -->
- moomoo, order of 100 with 100 filled at the broker by the time the change arrives: the change is refused with an error and no Trd_ModifyOrder is sent.
<!-- id: REQ-UPS-013.A3 -->
- moomoo, no `filledQty`, `qty` 60, broker shows 40 of 100 filled: the request carries qty 100. Same, broker shows 50 filled: refused.
<!-- id: REQ-UPS-013.A4 -->
- A moomoo bracket order's take-profit or stop changed while the entry is partly filled keeps the entry's whole quantity.

<!-- id: REQ-UPS-014 -->
## Watchlist metric columns MUST read a symbol's values by its full EXCHANGE:SYMBOL

Upstream's metric columns (5901f3ad) and the existing Rel Vol column read the screener's US market table by bare
ticker, so NSE:INFY would show US INFY's values. In the fork a metric value belongs to the full symbol: a US gateway
symbol reads the US table, a symbol of a plugin's screener market reads that market's table, and any other symbol
(a hub symbol with no such table, a formula, a local series) shows a dash. Since REQ-INHUB-014 the hub's India screener state is such a
table: while the hub serves India (`hub:IN`, or a plugin's India market joined with it), an NSE or BSE symbol reads it
by its full EXCHANGE:SYMBOL; A3 holds while no India state is held.

implementations:
  - src/data/watchlist-metrics.ts:metricRoute
  - src/data/watchlist-metrics.ts:readMarkets
  - src/data/watchlist-metrics.ts:takeRows

verifies:
  - src/data/__tests__/watchlist-metrics.test.ts:REQ-UPS-014.A1 NSE:INFY never reads the US row of INFY
  - src/data/__tests__/watchlist-metrics-hub.test.ts:reads NSE:RELIANCE from the plugin's India table
  - src/data/__tests__/watchlist-metrics.test.ts:REQ-UPS-014.A3 a symbol no screener market serves, a formula or a future has no table
  - src/data/__tests__/watchlist-metrics.test.ts:REQ-UPS-014.A4 a US listing reads the US table by its ticker

**Acceptance**
<!-- id: REQ-UPS-014.A1 -->
- A watchlist holding NYSE:INFY and NSE:INFY: NSE:INFY never shows NYSE:INFY's Rel Vol or metric values.
<!-- id: REQ-UPS-014.A2 -->
- With the Zerodha plugin serving the India screener market, NSE:RELIANCE's metric column shows the India table's value for that column, or a dash when the India table lacks the column.
<!-- id: REQ-UPS-014.A3 -->
- A hub-served NSE symbol with no plugin screener market shows a dash in every metric column.
<!-- id: REQ-UPS-014.A4 -->
- NASDAQ:AAPL shows the same value as the screener's US row for AAPL.

<!-- id: REQ-UPS-015 -->
## A release build MUST NOT call any upstream server except the market-data gateway

A release build makes no request to any upstream server (owner decision, 26/12/2026): not to the community or account
servers (`community.opentrader.markets`, `/auth/*`, `/me`, posts, notifications, account sync), not to upstream's
analytics (`demo.opentrader.markets/ingest`), nor to any other `*.opentrader.markets` host. The one exception is the
market-data gateway `api.opentrader.markets`, which the fork uses for US data. Upstream's community and community
sign-in are off by default in release builds (`VITE_COMMUNITY_ENABLED` unset or `0`) until the hub's community
replaces them; only a build that sets it to `1` and points `VITE_COMMUNITY_URL` at `<hub>/community` (REQ-HSI-010)
shows them. Off, the Community tab, share actions, notifications, community sign-in and the suggestions link are
absent. Hub sign-in (HSI-DOC) is not upstream's and stays. The paid plan stays off as well (`VITE_PAID_ENABLED`
unset). With community off, the community client sends nothing (`request` refuses before any fetch) and a session
token saved by an earlier build is neither read from the credential store nor sent. Usage events go only to the
owner's hub, opt-in and while signed in (USEC-DOC), never to upstream or an analytics service.
The fork's market stream opens no TRADES (`trade:`) channels, which come with upstream's paid tier; nor does its
stream entitlement check, which measures the bar and level 1 quote channels only.

implementations:
  - src/data/community/api.ts:COMMUNITY_ENABLED
  - src/data/community/api.ts:request
  - src/data/community/session.ts:initSession
  - src/data/community/session.ts:signIn
  - src/community-shared/post-thread.ts
  - src/data/analytics.ts:flush
  - src-tauri/crates/core/src/data/provider/gateway.rs:stream_probe_channels

verifies:
  - src-tauri/crates/core/src/data/provider/gateway.rs:req_ups_015_the_stream_entitlement_check_opens_no_trades_channel
  - src/release/__tests__/upstream-hosts.test.ts:names no *.opentrader.markets host but api.opentrader.markets outside the gated spots
  - src/release/__tests__/upstream-hosts.test.ts:the release workflow's builds set no upstream host and leave community off
  - src/data/community/__tests__/community-off.test.ts:is off when unset or 0
  - src/data/community/__tests__/community-off.test.ts:does not read nor send a saved session token, and calls no server
  - src/data/community/__tests__/community-off.test.ts:is on and restores the saved session from the credential store
  - src/data/__tests__/deep-link.test.ts:opens no post, charts still

**Acceptance**
<!-- id: REQ-UPS-015.A1 -->
- The release workflow's frontend build leaves `VITE_COMMUNITY_ENABLED` unset or `0`, and with it unset `COMMUNITY_ENABLED` is false.
<!-- id: REQ-UPS-015.A2 -->
- A release build started, with a chart, the right rail, the script editor and the strategy report opened, sends no request to a `*.opentrader.markets` community or account path over 5 minutes.
<!-- id: REQ-UPS-015.A3 -->
- An existing community session token in the credential store is not sent anywhere when community is off.
<!-- id: REQ-UPS-015.A4 -->
- A dev build with `VITE_COMMUNITY_ENABLED=1` shows the Community tab.
<!-- id: REQ-UPS-015.A5 -->
- Over the run of A2, with usage events opted in, no request goes to `demo.opentrader.markets` or any `*.opentrader.markets` host other than `api.opentrader.markets`, while US charts still load from `api.opentrader.markets`.
<!-- id: REQ-UPS-015.A6 -->
- The stream entitlement check at start subscribes to `bar1m:`, `bar1s:` and `quote:` channels of its probe ticker and to no `trade:` channel; trades read as not granted.

<!-- id: REQ-UPS-016 -->
## The fork MUST stay on its newer script and drawing libraries when upstream bumps them

The fork is on oakscriptjs 0.29 or later, lightweight-charts-indicators 0.30 or later and the drawing core v0.12.2.
Upstream's version-bump commits and the package hunks of feature commits are not taken; no merge step lowers a
version. `npm test` is the wave checkpoint's gate: it fails on a `package.json` or lock file below these versions, and
(in a whole checkout) on any step since the sync point that lowered one.

implementations:
  - package.json
  - package-lock.json

verifies:
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-016.A1 package.json asks the floors or later and the lock file resolves to them
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-016.A3 a package.json that lowers a version is refused
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-016.A3 a step that lowers a version from the one before it is refused
  - src/__tests__/upstream-merge.test.ts:REQ-UPS-016.A3 no step since the sync with upstream lowered a version in package.json

**Acceptance**
<!-- id: REQ-UPS-016.A1 -->
- After every wave, `package.json` asks oakscriptjs ≥ 0.29.0, lightweight-charts-indicators ≥ 0.30.0 and `drawingRef` v0.12.2 or later, and the lock file resolves to them.
<!-- id: REQ-UPS-016.A2 -->
- `npm test` and `npx tsc --noEmit` pass on those versions at each wave checkpoint.
<!-- id: REQ-UPS-016.A3 -->
- A merge step whose `package.json` or lock file lowers any of these versions fails the wave checkpoint and is not merged.

<!-- id: REQ-UPS-017 -->
## The app MUST use the script library features the fork's library versions provide

Upstream's app-side code for the library features (51e65e93, d2559edb, 88bd1209, 66397bb4, 83dea290, a61e3387,
ad75143e, 5af5b62b) is taken without their package bumps: scripts read every `syminfo` field the symbol has
(including from the fork's plugins and the hub), the bars in view and the chart type, dividends, splits and
earnings; script settings get the new input kinds and confirm inputs; the editor shows the API help; a declared
scale and `yloc.pane` drawings are honoured. A dividend reads on the same session for an Indian stock as for a US one
(the script library's `lookahead_off` placement, upstream's).

implementations:
  - src/window/chart/indicators/script-events.ts:scriptEvents
  - src/window/chart/indicators/other-symbols.ts
  - src/window/chart/confirm-inputs.ts:confirmStudyInputs
  - src/window/chart/point-request.ts:askPoints
  - src/window/chart/indicators/indicator-layer.ts:noScaleMargins
  - src/window/chart/indicators/study-scales.ts
  - src/window/oakscript/oakscript-worker.ts
  - src/window/chart/indicators/script-chart.ts:scriptSymbolFields

verifies:
  - src/window/chart/indicators/__tests__/script-dividends-india.test.ts:charts each dividend of the chart's events once, on the same session as a US stock's of the same ex-date
  - src/window/chart/indicators/__tests__/script-events.test.ts:an exchange east of UTC: local midnight the evening before is the same calendar day
  - src/window/chart/__tests__/confirm-inputs.test.ts:a script without confirm inputs is added with its values, nothing asked
  - src/window/chart/__tests__/confirm-inputs.test.ts:other confirm inputs are asked in the Confirm Inputs dialog; Apply gives its values, cancel adds nothing
  - src/window/chart/__tests__/confirm-inputs.test.ts:confirm time and price inputs are clicked on a chart that takes points, then the dialog asks the rest
  - src/window/chart/indicators/__tests__/script-scale-pane.test.ts:a script declaring no margins keeps the pane's, over the series or in a pane
  - src/window/chart/indicators/__tests__/script-scale-pane.test.ts:declared margins apply over the series only, a side left out keeps the pane's
  - src/window/chart/indicators/__tests__/script-scale-pane.test.ts:a yloc.pane label reaches the drawings at its pane position (a percent of the pane's height)
  - src/window/chart/indicators/__tests__/study-scales.test.ts:a script's declared scale: no scale over the series, the left scale; a pin wins
  - src/window/chart/indicators/__tests__/script-symbol-fields.test.ts:a plugin symbol's ISIN and sector; an index has none

**Acceptance**
<!-- id: REQ-UPS-017.A1 -->
- A script printing `syminfo.isin` and `syminfo.sector` on a Zerodha plugin symbol whose info carries them shows those values; on a symbol whose type has no sector, `syminfo.sector` reads as na.
<!-- id: REQ-UPS-017.A2 -->
- A script reading `request.dividends` on NSE:ITC charts the dividends the chart's events hold.
<!-- id: REQ-UPS-017.A3 -->
- A script with `confirm=true` inputs asks for them when added to a chart.
<!-- id: REQ-UPS-017.A4 -->
- A script declaring no scale keeps the pane's margins, and a `yloc.pane` label draws at its pane position.

<!-- id: REQ-UPS-018 -->
## A full symbol of one listing MUST NOT be read as a formula

Upstream's formula symbols (85ac319b) read a symbol with an operator as a formula. The fork's listings use `-` and
`&` in names (NSE:BAJAJ-AUTO, NSE:M&M, NSE:MCDOWELL-N) and its closed listings carry a suffix: a stored full name of
one listing of any exchange the fork serves stays one symbol everywhere (charts, watchlists, alerts, the Stock panel,
the company page, Blbr, the India hub and the assistant's tools). Fork-only consumers of the chart symbol treat a
formula as no single stock: the Stock panel, Blbr's records and its marks read it through `singleStock`; the company
page opens only from a listing's row.

implementations:
  - src/data/spread-symbol.ts:isSpreadSymbol
  - src/data/spread-symbol.ts:singleStock
  - src/window/right-rail/stock/StockPanel.tsx:StockPanel
  - src/window/blbr/BlbrRecordsPanel.tsx:BlbrRecordsPanel
  - src/window/chart/ChartView.tsx

verifies:
  - src/data/__tests__/spread-symbol.test.ts:REQ-UPS-018.A1 reads Indian names with - and & as one listing, a formula of two as a formula
  - src/data/__tests__/spread-symbol.test.ts:REQ-UPS-018.A2 keeps a dash followed by digits in a stored name
  - src/data/__tests__/formula-single-stock.test.ts:the stock read of a formula is none; a listing's is itself
  - src/data/__tests__/formula-single-stock.test.ts:the Stock panel reads the chart symbol as a single stock, and asks nothing without one
  - src/data/__tests__/formula-single-stock.test.ts:Blbr's records and marks show nothing for a formula
  - src/data/__tests__/formula-single-stock.test.ts:the company page opens from listing rows only

**Acceptance**
<!-- id: REQ-UPS-018.A1 -->
- NSE:BAJAJ-AUTO, NSE:M&M, NSE:MCDOWELL-N, BSE:500325 and NFO:NIFTY26DECFUT are not formulas; NSE:TCS/NSE:INFY is.
<!-- id: REQ-UPS-018.A2 -->
- An NSE name with a dash followed by digits, stored as a full name, opens as that listing, not as a subtraction.
<!-- id: REQ-UPS-018.A3 -->
- With NSE:TCS/NSE:INFY on the chart, the Stock panel, company page and Blbr show their no-symbol state and make no request for a ticker named "NSE:TCS/NSE:INFY".

<!-- id: REQ-UPS-019 -->
## The screener's new US-only fields MUST NOT show as filters or columns of the fork's other markets

Upstream's screener field additions (2f5fca6d to 46ccda58, fde8b61e) are computed from the US market table. In the
fork they are listed for the US market only; the India and plugin US markets keep the fields their tables have
(SCREEN-MKT-DOC), with the fork's own fields kept beside upstream's.

implementations:
  - src/data/screener-catalog.ts:filterOffered
  - src/data/screener-catalog.ts:isOffered
  - src/data/screener-catalog.ts:marketFilters
  - src/data/screener-catalog.ts:BLBR_COLUMNS

verifies:
  - src/data/__tests__/screener-upstream-fields.test.ts:REQ-UPS-019.A1 the India market lists none of them as a filter, nor as a column its table cannot fill
  - src/data/__tests__/screener-market-filters.test.ts:REQ-UPS-019.A1 India and a plugin's USA do not offer them as filters
  - src/data/__tests__/screener-upstream-fields.test.ts:REQ-UPS-019.A2 the US gateway market lists every one of them as a filter
  - src/data/__tests__/screener-market-filters.test.ts:REQ-UPS-019.A2 the USA offers them, and adds none of them to a screen
  - src/data/__tests__/screener-upstream-fields.test.ts:REQ-UPS-019.A3 the Blbr fields are still listed for every market, as before the merge (0.4.42)

**Acceptance**
<!-- id: REQ-UPS-019.A1 -->
- With the India market picked, the filter and column lists hold no field the India table cannot fill.
<!-- id: REQ-UPS-019.A2 -->
- With the US gateway market picked, upstream's new fields are listed and filter as upstream's tests expect.
<!-- id: REQ-UPS-019.A3 -->
- The fork's blbr fields are still listed for the markets that had them before the merge.
