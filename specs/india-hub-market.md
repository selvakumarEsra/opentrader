---
id: INHUB-DOC
title: Indian market data from the owner's market data hub
owner: "@selvakumar"
priority: high
version: 3
depends_on: [FUND-VIEW-DOC, INDIA-DOC, SCREEN-MKT-DOC, DAILY-SERIES-DOC]
---

<!-- id: INHUB-DOC -->
# Indian market data from the owner's market data hub

The app reads US listings from its own gateway's Market API. For Indian listings it reads the owner's market data
hub, which serves the same Market API contract under `<hub address>/market/v1` (market-data-hub
`specs/market-api.md`, MKT-DOC): columnar bars with Unix-ms times, `tickers`, `snapshot`, empty `splits` and
`dividends`, and the `{"code","error","ref"}` error body. The address and token are the ones of Settings > Market
data hub (REQ-FUND-VIEW-001). Nothing new is asked of the user: once the hub is set, Indian charts, quotes, details
and search come from it.

The Indian exchanges are those of INDIA-DOC: `NSE`, `BSE`, `NFO`, `BFO`, `MCX`, `CDS` and `BCD`. Symbols keep the
app's form `<EXCH>:<SYM>`, a space written `_` (`NSE:NIFTY_50`).

The order of sources for a symbol is: an enabled data plugin serving its exchange (INDIA-DOC), then the hub for an
Indian exchange, then the app's gateway. So a user with the broker plugin keeps it, and a US listing never reaches
the hub.

Like a data plugin's bars, the hub's are the owner's: they are shown on the owner's charts as any other bars are, and
the token stays in the keychain (REQ-FUND-VIEW-001).

Non-goals: seconds bars (the hub stores none), a live stream (the panel's snapshot is polled), news, filings and
logos for Indian listings, dividend and split markers (the hub answers none yet), US listings from the hub.

<!-- id: REQ-INHUB-001 -->
## An Indian symbol MUST be served by the hub when it is set and no data plugin serves its exchange

The page passes the hub address to the backend at start and whenever it changes. A symbol is routed to the hub when
its exchange is Indian, the address is valid (`https`, or `http` on this computer, as REQ-FUND-VIEW-001) and a token
is saved. A data plugin serving the exchange takes it first; a bare ticker or another exchange goes to the gateway as
before. Saving or forgetting the token takes effect at once.

implementations:
  - src-tauri/src/hub_market.rs:route_for
  - src-tauri/src/hub_market.rs:hub_use_market
  - src-tauri/src/commands/history.rs:get_daily_history
  - src-tauri/src/commands/ticker.rs:get_ticker_info
  - src/App.tsx:App

verifies:
  - src-tauri/src/hub_market.rs:routes_indian_exchanges_only

**Acceptance**
<!-- id: REQ-INHUB-001.A1 -->
- With an address and a token, `NSE:RELIANCE`, `nse:nifty_50` and `MCX:CRUDEOIL` route to the hub; `NASDAQ:AAPL` and `AAPL` do not.
<!-- id: REQ-INHUB-001.A2 -->
- Without a token, or with an empty or `http://` remote address, no symbol routes to the hub.

<!-- id: REQ-INHUB-002 -->
## Chart history MUST come from the hub's bars at the chart's interval

Daily, minute and scroll-back history of a hub symbol is read with `GET <hub>/market/v1/bars/{T}?tf=&from=&to=&order=desc&limit=`:
`tf` is `1d` for days and `<n>m` for `n` minutes (the hub builds widths it does not store), `from` and `to` are Unix
ms, and the window is sized by the symbol's trading calendar as for a data plugin. Bars come back oldest first, with
times in Unix seconds. Seconds intervals answer no bars.

implementations:
  - src-tauri/src/hub_market.rs:bars
  - src-tauri/src/hub_market.rs:recent
  - src-tauri/src/hub_market.rs:before
  - src-tauri/src/commands/history.rs:get_minute_history

verifies:
  - src-tauri/src/hub_market.rs:reads_bars_with_the_token

**Acceptance**
<!-- id: REQ-INHUB-002.A1 -->
- A 15-minute read of `NSE:NIFTY_50` asks `GET /market/v1/bars/NSE:NIFTY_50` with `tf=15m`, `order=desc` and the token as a Bearer header, and turns `{"t":[1766030100000],"o":[1],"h":[2],"l":[0.5],"c":[1.5],"v":[10]}` into one candle at time 1766030100.
<!-- id: REQ-INHUB-002.A2 -->
- A seconds interval asks nothing and answers no bars.

<!-- id: REQ-INHUB-003 -->
## A hub symbol's trading session MUST be its exchange's, in India time

`Asia/Kolkata`, weekdays, regular hours `0915-1530` for NSE, BSE, NFO and BFO, `0900-2330` for MCX, `0900-1700` for
CDS and BCD; served intervals 1, 3, 5, 10, 15, 30, 60 minutes and 1 day; price scale 100 (10 000 for currencies).

Added 2026-12-26: the session follows the hub's calendar of the symbol's exchange (`GET <hub>/market/v1/calendar/{E}`,
market-data-hub REQ-MKT-012): its holidays are the session's holidays (`YYYYMMDD,…`) and its special sessions
(Muhurat, a weekend session) the session's corrections (`HHMM-HHMM:YYYYMMDD,…`). The calendar is read once per India
day per hub and exchange, when the symbol's session is asked, and kept; the bar windows use the kept one without asking.
When the hub cannot be asked, the last calendar kept serves (asked again after 5 minutes); with none kept, every weekday
is a session, as before.

implementations:
  - src-tauri/src/hub_market.rs:session
  - src-tauri/src/hub_market.rs:weekday_session
  - src-tauri/src/hub_market.rs:kept_session
  - src-tauri/src/hub_market.rs:calendar
  - src-tauri/src/hub_market.rs:calendar_in
  - src-tauri/src/hub_market.rs:shape_calendar
  - src-tauri/src/commands/ticker.rs:get_symbol_session

verifies:
  - src-tauri/src/hub_market.rs:sessions_per_exchange
  - src-tauri/src/hub_market.rs:the_session_follows_the_hub_calendar
  - src-tauri/src/hub_e2e.rs:the_desktop_hub_client_against_a_running_hub

**Acceptance**
<!-- id: REQ-INHUB-003.A1 -->
- `NSE:RELIANCE` has session `0915-1530`, `MCX:CRUDEOIL` `0900-2330` and `CDS:USDINR` `0900-1700`, each in `Asia/Kolkata`, with no seconds interval.
<!-- id: REQ-INHUB-003.A2 -->
- With the hub's NSE calendar holding 25/12/2026 and 26/01/2027 and a Muhurat session on 08/11/2026 18:00–19:15, `NSE:RELIANCE`'s session has holidays `20261225,20270126` and corrections `1800-1915:20261108`.
<!-- id: REQ-INHUB-003.A3 -->
- A second session asked the same India day sends no calendar request.
<!-- id: REQ-INHUB-003.A4 -->
- When the calendar request fails (503) the next day, the kept calendar still serves; with no hub reachable and none kept, the session has no holidays and no corrections, every weekday a session.

<!-- id: REQ-INHUB-004 -->
## Quotes and details MUST come from the hub's snapshot and ticker answers

The panel's snapshot reads `GET <hub>/market/v1/snapshot/{T}`: the last price is the day's close, or the previous
session's when the day has none yet, with the hub's change and change %. Details read `GET <hub>/market/v1/tickers/{T}`:
name, exchange, type and currency.

implementations:
  - src-tauri/src/hub_market.rs:snapshot
  - src-tauri/src/hub_market.rs:ticker_info
  - src-tauri/src/commands/ticker.rs:get_ticker_snapshot

verifies:
  - src-tauri/src/hub_market.rs:shapes_snapshot_and_details

**Acceptance**
<!-- id: REQ-INHUB-004.A1 -->
- A snapshot with `day.c` 105, `prev.c` 100, `change` 5 reads last 105, change 5; one with `day.c` 0 and `prev.c` 100 reads last 100.
<!-- id: REQ-INHUB-004.A2 -->
- Details of `NSE:RELIANCE` carry its name, exchange `NSE`, currency `INR` and type `stock`.

<!-- id: REQ-INHUB-005 -->
## Symbol search MUST include the hub's Indian listings

While the hub is set, the search adds the rows of `GET <hub>/market/v1/tickers?search=<query>&limit=50` to the
gateway's and the plugins' rows, each as `<SYM>` on exchange `<EXCH>` (`NIFTY_50` on `NSE`). A query naming an Indian
exchange (`NSE:RELI`) asks the hub for that exchange's symbols only. A hub that fails leaves the other rows.

implementations:
  - src-tauri/src/hub_market.rs:search
  - src-tauri/src/commands/ticker.rs:search_tickers

verifies:
  - src-tauri/src/hub_market.rs:search_rows

In the browser version the web server's search does the same, with the signed-in user's hub token (WEBB-DOC
REQ-WEBB-021); its page reads the Indian symbols' quotes and live data from the hub (REQ-WEBB-022).

**Acceptance**
<!-- id: REQ-INHUB-005.A1 -->
- The hub's row `{"ticker":"NSE:NIFTY_50","name":"NIFTY 50","market":"indices","type":"index"}` becomes ticker `NIFTY_50`, exchange `NSE`, market `indices`, type `index`.
<!-- id: REQ-INHUB-005.A2 -->
- An unreachable hub gives no rows and no error.

<!-- id: REQ-INHUB-006 -->
## A hub error MUST be told without the token

A hub error reads `<what>: <the hub's message> (ref <ref>)`; a hub that cannot be reached reads `hub not reachable`.
Neither carries the token or the address's credentials.

implementations:
  - src-tauri/src/hub_market.rs:get

verifies:
  - src-tauri/src/hub_market.rs:errors_carry_the_ref_not_the_token

**Acceptance**
<!-- id: REQ-INHUB-006.A1 -->
- A 404 `{"code":"NOT_FOUND","error":"no such listing","ref":"ab12"}` reads `bars: no such listing (ref ab12)` and does not contain the token.

<!-- id: REQ-INHUB-007 -->
## The app's market clock MUST take the hub's time from its answers' X-Server-Time

Added 26/12/2026 (merge of upstream 7333ed79, #67): upstream keeps one app clock set from its gateway's
`X-Server-Time` (its `clock.rs`): it runs on the monotonic clock between readings, only moves forward, is set again
after ten minutes, and takes a plugin's server time only when no server time came for ten minutes. Every hub answer
under `/market/v1` carries `X-Server-Time` in Unix ms (market-data-hub REQ-MKT-007). The source of the time follows
the symbol (owner decision, 26/12/2026; REQ-UPS-006): an Indian symbol's countdowns, session day in India time
(REQ-INHUB-003), alerts and the India screener's session read the hub's time, with source `hub` shown in Diagnostics;
a US symbol's, and everything not tied to an Indian symbol, read the gateway's. When the server a symbol reads has
given no time, the other server's reading is used, then a plugin's, then the computer's clock. So a user who reads
only Indian symbols from the hub still gets the hub's time. A missing, non-numeric or pre-2017 value is ignored, as
upstream ignores one.

implementations:
  - src-tauri/crates/core/src/clock.rs:Clock
  - src-tauri/crates/core/src/clock.rs:Market
  - src-tauri/crates/core/src/clock.rs:header_ms
  - src-tauri/crates/core/src/data/calendar.rs:SessionCalendar
  - src-tauri/src/hub_market.rs:observe_time
  - src/data/server-clock.ts:serverNow
  - src/data/diagnostics.ts:formatDiagnostics
  - src/window/chart/view/decorations.ts:createDecorations
  - src/data/alert-engine.ts:onTick
  - src/data/market-session.ts:marketSession

verifies:
  - src-tauri/crates/core/src/clock.rs:the_hubs_time_sets_the_clock
  - src-tauri/crates/core/src/clock.rs:bad_hub_headers_are_left_out
  - src-tauri/crates/core/src/clock.rs:a_hub_time_keeps_plugins_out
  - src-tauri/crates/core/src/clock.rs:each_market_reads_its_own_server
  - src-tauri/src/hub_market.rs:a_hub_answer_sets_the_indian_clock
  - src/data/__tests__/server-clock-markets.test.ts:reads the hub's time for an Indian symbol and the gateway's for the others
  - src/data/__tests__/server-clock-markets.test.ts:tells the Indian symbols' clock in Diagnostics

**Acceptance**
<!-- id: REQ-INHUB-007.A1 -->
- With this computer's clock 5 minutes slow, a hub answer with `X-Server-Time` T makes the app clock read T (within the request's round trip), and Diagnostics names `hub` as the source.
<!-- id: REQ-INHUB-007.A2 -->
- A hub answer without the header, or with `abc` or `1700000` in it, leaves the clock unchanged.
<!-- id: REQ-INHUB-007.A3 -->
- A data plugin's server time is not taken while a hub or gateway time came less than ten minutes before.
<!-- id: REQ-INHUB-007.A4 -->
- With the gateway stamping T and the hub stamping T + 4 s, an `NSE:RELIANCE` bar countdown uses the hub's time and a `NASDAQ:AAPL` countdown the gateway's; neither takes the other server's time while its own server answers.

<!-- id: REQ-INHUB-008 -->
## A hub symbol's bid and ask MUST come from the hub's quote: chart lines, Buy / Sell spread and level 1

Upstream draws the best bid and ask as chart lines (328fc9e2, #66), shows them with the spread on the chart's Buy /
Sell buttons (11a3d824, #18) and in level 1 windows (643e6e87, `level1.rs`). For a hub symbol with no data plugin
(REQ-INHUB-001) they come from the hub (market-data-hub REQ-MKT-010):
- the snapshot poll's `quote` gives the chart's Bid and Ask lines and labels, refreshed at each poll (the hub has no
  stream yet);
- a level 1 window reads `GET <hub>/market/v1/quote/{T}` (`{"quote":{"t","bid","bidSize","ask","askSize",
  "bidExchange","askExchange"}}`) when it opens and at each poll, as upstream's `level1.rs` reads its gateway's;
- the Buy / Sell buttons show the hub's bid, ask and their spread when the connected broker gives none; a broker's
  quote, when there is one, wins.
A `quote` of `null`, a price that is not above 0, or a side without a price leaves that side empty: no line, no label
and no spread (never a 0 spread from the last price).

implementations:
  - src-tauri/src/hub_market.rs:chart_quote
  - src-tauri/src/hub_market.rs:live_snapshots
  - src-tauri/src/hub_market.rs:quote
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.poll
  - src-tauri/src/commands/realtime.rs:set_level1_subscription
  - src/data/bid-ask.ts:takeQuote
  - src/data/level1.ts:takeLevel1
  - src/window/chart/view/buy-sell-quote.ts:buySellQuote

verifies:
  - src-tauri/src/hub_market.rs:quotes_shape_bid_and_ask
  - src-tauri/src/hub_market.rs:level1_reads_the_quote_route
  - src-tauri/crates/core/src/data/market_stream/hub.rs:the_polled_quotes_come_from_one_poll
  - src-tauri/src/hub_market.rs:polls_bulk_snapshots_for_the_live_views
  - src/data/__tests__/bid-ask.test.ts:clears a side the hub's quote leaves empty
  - src/data/__tests__/level1.test.ts:takes the hub's quote, an empty side left empty
  - src/window/chart/view/__tests__/buy-sell-quote.test.ts:shows a hub symbol's bid and ask when no broker quotes it
  - src/window/chart/view/__tests__/buy-sell-quote.test.ts:shows the broker's quote over the hub's
  - src/window/chart/view/__tests__/buy-sell-quote.test.ts:gives no spread for an empty side

**Acceptance**
<!-- id: REQ-INHUB-008.A1 -->
- A snapshot of `NSE:RELIANCE` with `quote` bid 100.5 × 200 and ask 100.6 × 150 draws Bid at 100.5 and Ask at 100.6, and the Buy / Sell buttons show a spread of 0.1.
<!-- id: REQ-INHUB-008.A2 -->
- A level 1 window on `NSE:RELIANCE` asks `GET /market/v1/quote/NSE:RELIANCE` with the token and shows bid, ask, sizes and `XNSE`.
<!-- id: REQ-INHUB-008.A3 -->
- `{"quote":null}`, or an ask of 0, shows no Ask line and no spread; the Bid line stays when the bid is valid.
<!-- id: REQ-INHUB-008.A4 -->
- With a broker connected that quotes the symbol, the Buy / Sell buttons show the broker's bid and ask, not the hub's.

<!-- id: REQ-INHUB-009 -->
## Scripts MUST read a hub symbol's syminfo fields from the hub's ticker details

Upstream d2559edb (#37) lets scripts read every `syminfo.*` field from the reference data, `na` where the symbol has
none. For a hub symbol the details of REQ-INHUB-004 also read the hub's `isin`, `sector`, `industry`,
`sharesOutstanding`, `listDate`, `root` and `expiration` (market-data-hub REQ-MKT-008): they give `syminfo.isin`,
`syminfo.sector`, `syminfo.industry`, `syminfo.shares_outstanding_total`, `syminfo.root` and
`syminfo.expiration_date`; `syminfo.country` is `IN`, `syminfo.currency` `INR` and `syminfo.timezone`
`Asia/Kolkata`. A field the hub answers `null` (or leaves out) reads `na`; a script never stops on a hub symbol for a
field of this list. `marketCap` is shown only when the hub gives it (owner token); the hub sends it in ₹ crore, and it
is read as rupees (× 10^7), the unit the other markets' market cap has (found by scripts/e2e-hub/HUB-API-AUDIT.md, 27/12/2026).

implementations:
  - src-tauri/src/hub_market.rs:shape_info
  - src-tauri/src/hub_market.rs:script_type
  - src/window/chart/indicators/script-chart.ts:scriptSymbolFields

verifies:
  - src-tauri/src/hub_market.rs:details_carry_the_syminfo_fields
  - src/window/chart/indicators/__tests__/script-symbol-fields.test.ts:an Indian listing of the hub: its ISIN, India, India time
  - src/window/chart/indicators/__tests__/script-symbol-fields.test.ts:an NFO future of the hub: its root and its expiry
  - src/window/chart/indicators/__tests__/script-symbol-fields.test.ts:a null field, or details that failed, read na

**Acceptance**
<!-- id: REQ-INHUB-009.A1 -->
- A script on `NSE:RELIANCE` reads `syminfo.isin` `INE002A01018`, `syminfo.country` `IN` and `syminfo.timezone` `Asia/Kolkata`.
<!-- id: REQ-INHUB-009.A2 -->
- A script on an NFO NIFTY future reads `syminfo.root` `NIFTY` and its expiry as `syminfo.expiration_date`.
<!-- id: REQ-INHUB-009.A3 -->
- For a listing whose details answer `sector` `null`, `syminfo.sector` is `na` and the script runs on.
<!-- id: REQ-INHUB-009.A4 -->
- When the hub's ticker-details request fails (503 or no network), every field of the list reads `na` and the script does not stop with an error.

<!-- id: REQ-INHUB-010 -->
## A closed Indian listing of a reused symbol MUST be its own symbol in search and on charts

Upstream 1a8e0693 (#183) shows a closed listing of a reused ticker as its own search line with a closed sign and its
last session (`NASDAQ:DRAM~20170623`), daily bars only, with no live data. The hub addresses a closed Indian listing
as `EXCHANGE:SYMBOL~YYYYMMDD` and lists it with `closed` (market-data-hub REQ-MKT-009). The fork:
- routes a symbol with that suffix to the hub as its exchange is routed (REQ-INHUB-001);
- shows each search row with `closed` after the active one, with the closed sign and the date;
- charts it from the hub's daily bars only, never joined with the active listing's bars, and asks no snapshot poll,
  quote or minute bars for it.

implementations:
  - src-tauri/src/hub_market.rs:closed_day
  - src-tauri/src/hub_market.rs:search_rows
  - src-tauri/src/hub_market.rs:bars
  - src-tauri/src/hub_market.rs:recent
  - src-tauri/src/hub_market.rs:poll_sets

verifies:
  - src-tauri/src/hub_market.rs:closed_listings

**Acceptance**
<!-- id: REQ-INHUB-010.A1 -->
- The hub's rows `NSE:XYZ` (`closed` `null`) and `NSE:XYZ~20190315` (`closed` `2019-03-15`) give two search lines, the second with the closed sign and 15/03/2019.
<!-- id: REQ-INHUB-010.A2 -->
- `NSE:XYZ~20190315` routes to the hub; its chart asks only `tf=1d` bars, none after 2019-03-15, and no snapshot.
<!-- id: REQ-INHUB-010.A3 -->
- The chart of `NSE:XYZ` holds none of the closed listing's bars.

<!-- id: REQ-INHUB-011 -->
## Cached daily bars of a hub symbol MUST be read again when the hub's `corrected` changes

Upstream 121e6e91 (#7) puts the gateway's `corrected` (splits answer) into the daily-bar cache's epoch, so a stock
whose bars were corrected is read again. The hub's `GET /market/v1/splits?ticker=` answers `corrected` (RFC 3339, or
`null`; market-data-hub REQ-MKT-011). Any cache that keeps a hub symbol's closed daily bars (the one file per stock
of DAILY-SERIES-DOC, or a memo) is kept under that value, read at most once a day per symbol: when it changes, the
cached bars are dropped and read from the hub again. `null` keeps the cache. A splits request that fails keeps the
cache and does not hold the chart back.

implementations:
  - src-tauri/src/hub_market.rs:daily
  - src-tauri/src/hub_market.rs:daily_in
  - src-tauri/src/hub_market.rs:take_corrected
  - src-tauri/src/hub_market.rs:settle_corrected
  - src-tauri/src/commands/history.rs:get_daily_history

verifies:
  - src-tauri/src/hub_market.rs:corrected_drops_the_kept_daily_bars

**Acceptance**
<!-- id: REQ-INHUB-011.A1 -->
- With cached daily bars of `NSE:RELIANCE` under `corrected` `null`, an answer of `2026-12-20T10:00:00Z` drops them and the next daily load asks the hub for the full range.
<!-- id: REQ-INHUB-011.A2 -->
- The same `corrected` on the next day keeps the cache and asks only the sessions after it.
<!-- id: REQ-INHUB-011.A3 -->
- A splits request answering 503 leaves the cached bars served.
<!-- id: REQ-INHUB-011.A4 -->
- A `corrected` of `null`, or a value equal to the one the cache is kept under, never drops the cached bars and causes no full-range request.

<!-- id: REQ-INHUB-012 -->
## The India screener MUST read its columns from the hub's India screener state

When the hub is set, the India market of the Stock Screener (SCREEN-MKT-DOC) reads its daily columns from
`GET <hub>/v1/screener/india/state` (market-data-hub REQ-ISR-004) as the US market reads its gateway's state: each
state key is the field id the screener already uses, and the stepped values (`<id>|next`…, REQ-ISR-011) are stepped
with the India row's live bar (the data plugin's quote, else the hub snapshot). This covers upstream #415's columns
for India: price × average volume, change from open, New high / New low, Last trade time (the latest NSE session that
opened at 09:15 India time, by the NSE calendar), Symbol type (`type`), Primary listing (`listing` `primary`), the
technicals (REQ-ISR-010), VWAP (the session's typical price from the live bar) and, for the owner's token, the `f.`
fundamentals (REQ-ISR-009). A field whose key the answer lacks is not offered for India, as upstream offers only held
keys. Without the hub, India keeps REQ-SCREEN-MKT-004's columns from the plugin's bar store.

As built (26/12/2026): with a data plugin serving India, its market (`zerodha:IN`) takes its columns from the hub's
state and each row's live bar from the plugin's row; with no plugin, the hub's own market `hub:IN` lists the state's
rows, and a screen saved on India shows whichever serves it. In `hub:IN` the rows a panel shows on screen are live:
the panel tells the app which rows those are, and while a panel shows the market the app polls the hub's bulk
snapshots of those rows only (all panels together at most 200 tickers, in requests of at most 100, the hub's cap) every
10 s; with a `stream:rt` token it gives them to the hub's live task (specs/hub-live-stream.md), whose trades move their
prices between polls, and polls every 60 s for the day's bar. Rows off screen show the state's last bar; the whole
market's snapshot is not polled. The NSE calendar is the hub's (REQ-INHUB-003: weekdays without the hub's NSE
holidays, read when the market opens), the session opening 09:15 India time. The state's `listing` and `type` give the
screener's listing (`secondary` for the BSE row of a dual listing).

implementations:
  - src-tauri/crates/core/src/screener/india.rs:build
  - src-tauri/crates/core/src/screener/india.rs:last_opened_session
  - src-tauri/src/plugins/screener.rs:india_table
  - src-tauri/src/plugins/screener.rs:hub_market
  - src-tauri/src/plugins/screener.rs:catalog_for
  - src-tauri/src/plugins/screener.rs:hub_table
  - src-tauri/src/plugins/screener.rs:hub_poll
  - src-tauri/src/plugins/screener.rs:HubLiveRows
  - src-tauri/src/plugins/screener.rs:on_hub_quote
  - src-tauri/src/plugins/screener.rs:plugin_screener_visible
  - src-tauri/src/plugins/screener.rs:plugin_screener_open
  - src-tauri/src/hub_market.rs:screener_live
  - src-tauri/src/hub_market.rs:screener_row
  - src-tauri/src/hub_market.rs:nse_holidays
  - src-tauri/src/host.rs:DesktopHost.on_quote
  - src-tauri/crates/core/src/screener/india.rs:build_with
  - src/window/screener/scan-controller.ts:createScanController
  - src/window/screener/ScreenerPanel.tsx:ScreenerPanel
  - src/window/screener/plugin-markets.ts:activeMarket

verifies:
  - src-tauri/crates/core/src/screener/india.rs:lists_the_states_columns_one_listing_per_company
  - src-tauri/crates/core/src/screener/india.rs:last_trade_time_follows_the_nse_open
  - src-tauri/crates/core/src/screener/india.rs:no_donchian_without_its_carry_over
  - src-tauri/src/plugins/screener.rs:hub_fields_follow_the_state_held
  - src-tauri/src/plugins/screener.rs:india_joins_the_hub_state_with_the_plugins_live_bar
  - src/window/screener/__tests__/plugin-markets.test.ts:shows India from the hub when no plugin serves it
  - src-tauri/crates/core/src/screener/india.rs:holidays_of_the_hub_calendar_have_no_session
  - src-tauri/src/hub_market.rs:screener_live_rows_poll_the_shown_tickers_in_batches
  - src-tauri/src/plugins/screener.rs:hub_live_rows_are_the_shown_rows
  - src-tauri/src/plugins/screener.rs:the_hub_market_shows_the_live_price
  - src-tauri/src/plugins/screener.rs:visible_rows_need_an_open_hub_panel
  - src/window/screener/__tests__/scan-controller.test.ts:gives the tickers of the rows on screen

**Acceptance**
<!-- id: REQ-INHUB-012.A1 -->
- With the hub set and the broker logged out, India lists `NSE:RELIANCE` with RSI, `AvgValue.Traded_30d` and `Aroon.Up` from the state, and the Primary listing filter leaves out `BSE:RELIANCE`.
<!-- id: REQ-INHUB-012.A2 -->
- At 09:10 India time on a trading day, Last trade time "Yes" matches the rows with `active_symbol` 1 of the previous session; from 09:15 a row matches only once it has traded today.
<!-- id: REQ-INHUB-012.A3 -->
- A non-owner token's state has no `f.revenue_ttm`, and the India filters offer no Revenue; the owner's offer it.
<!-- id: REQ-INHUB-012.A4 -->
- A row with `DonchCh20|h19` `null` shows no Donchian value during the session, not one from the live bar alone.
<!-- id: REQ-INHUB-012.A5 -->
- With the hub's NSE calendar holding Friday 25/12/2026, Last trade time at noon that day reads the session of 24/12, and a state of 24/12 steps with Monday 28/12's live bar; without the calendar 28/12's row does not step.
<!-- id: REQ-INHUB-012.A6 -->
- In `hub:IN`, with rows 98 to 102 on screen, the app asks the hub's bulk snapshots of those five rows only (150 rows on screen: two requests of 100 and 50; never more than 200 rows); a shown row shows the snapshot's price over the state's last close, a streamed trade of it moves it, and a row the hub has no bar of today for, or a row not shown, keeps the state's last bar.

<!-- id: REQ-INHUB-013 -->
## The India screener state MUST download in the background and be checked with its ETag

As upstream 03349998 (#45) does for the US state, the India state is fetched 30 s after launch and checked every
15 minutes while no screener is open, and a screener opened during a download reads the copy that download writes.
The app keeps the hub answer's `ETag` with its copy and sends it as `If-None-Match` (not upstream's quoted `asof`,
which the hub does not answer): a 304 keeps the copy (market-data-hub REQ-ISR-012). 403 `market_not_allowed` means
no India state for this token: India keeps its plugin columns and the check is not retried until the token changes.
503 `not_ready` is retried after its `Retry-After`. Saving or forgetting the token drops the copy. Signed in to the
hub (REQ-HSI-008), the account's session token reads the state, with or without a pasted token, and the India market
is offered: the copy is the account's, and signing in, out or as another account drops it as a new token does (fixed
27/12/2026, found in the desktop GUI test: signed in without a pasted token, the screener offered no India market).

implementations:
  - src-tauri/src/hub_screener.rs:check_as
  - src-tauri/src/hub_screener.rs:credentials
  - src-tauri/src/hub_screener.rs:who
  - src-tauri/src/hub_screener.rs:session_changed
  - src-tauri/src/plugins/screener.rs:hub_market
  - src-tauri/src/hub_screener.rs:init
  - src-tauri/src/hub_screener.rs:token_changed
  - src-tauri/src/hub_screener.rs:settled
  - src-tauri/src/hub_market.rs:token_changed

verifies:
  - src-tauri/src/hub_screener.rs:an_unchanged_state_is_a_304
  - src-tauri/src/hub_screener.rs:refusals_and_retries
  - src-tauri/src/hub_screener.rs:a_new_token_asks_afresh
  - src-tauri/src/hub_screener.rs:a_signed_in_account_owns_the_copy
  - scripts/desktop-e2e/steps.mjs:india screener

**Acceptance**
<!-- id: REQ-INHUB-013.A1 -->
- The second check of an unchanged state sends the first answer's ETag, gets 304, and the screener opens without a download.
<!-- id: REQ-INHUB-013.A2 -->
- A 403 `market_not_allowed` stops the checks until the token is saved again; a 503 with `Retry-After: 60` is asked again 60 s later.
<!-- id: REQ-INHUB-013.A3 -->
- After the token changes, the next check sends no `If-None-Match`.
<!-- id: REQ-INHUB-013.A4 -->
- Signed in with `rest:read` and no pasted token, the Stock Screener offers India and lists the hub's NSE rows.

<!-- id: REQ-INHUB-014 -->
## Watchlist metric columns MUST read an Indian symbol's values by its full EXCHANGE:SYMBOL

Upstream 5901f3ad (#76) adds the screener's metrics as watchlist columns (and the fork's Rel Vol column already reads
one), looking rows up by bare ticker: `NSE:INFY` would show the US `INFY`'s values. A watchlist symbol on an Indian
exchange is read from the India state by its full ticker (`NSE:INFY`), from the copy of REQ-INHUB-013 or, for a few
symbols, from `?tickers=` (market-data-hub REQ-ISR-013); a US symbol or a bare ticker reads the US market as
before. An Indian symbol the state does not hold, or any symbol while no India state is held, shows a dash, never a
US value.

implementations:
  - src/data/watchlist-metrics.ts:readMarkets
  - src/data/watchlist-metrics.ts:metricRoute
  - src/data/watchlist-metrics.ts:takeRows
  - src-tauri/src/hub_screener.rs:subset
  - src-tauri/src/plugins/screener.rs:plugin_screener_scan

verifies:
  - src/data/__tests__/watchlist-metrics-hub.test.ts:reads an Indian symbol from the hub's India state by its full ticker
  - src/data/__tests__/watchlist-metrics-hub.test.ts:has no value for an Indian symbol while no India market is served
  - src/data/__tests__/watchlist-metrics-hub.test.ts:leaves a dash for a row or a value the state does not hold
  - src-tauri/src/hub_screener.rs:rows_of_a_few_symbols

**Acceptance**
<!-- id: REQ-INHUB-014.A1 -->
- A watchlist with `NSE:INFY` and the US `INFY` shows India's relative volume for the first and the US one for the second.
<!-- id: REQ-INHUB-014.A2 -->
- `BSE:RELIANCE` shows the `BSE:RELIANCE` row's values, not `NSE:RELIANCE`'s.
<!-- id: REQ-INHUB-014.A3 -->
- With the hub not set, `NSE:INFY`'s metric cells show a dash.
<!-- id: REQ-INHUB-014.A4 -->
- An Indian symbol the India state does not hold shows a dash in every metric cell, never the US row of the same bare ticker, and a `?tickers=` request that fails leaves the cells as dashes.

<!-- id: REQ-INHUB-015 -->
## A data plugin that cannot answer MUST give way to the hub for an Indian symbol

A data plugin serving an Indian exchange still comes first. When its answer for a chart's bars, scroll-back, the symbol's session or details, or the
panel's snapshot fails (its broker login failed), or has no bars or no price, or does not answer within 8 seconds, and the hub serves the
symbol, the hub answers instead, so the chart is never empty while the hub has the bars. Without the hub, the plugin's answer and its
error stand as before.

implementations:
  - src-tauri/src/hub_market.rs:keep_plugin
  - src-tauri/src/hub_market.rs:keep_plugin_snapshot
  - src-tauri/src/hub_market.rs:plugin_first
  - src-tauri/src/hub_market.rs:plugin_answer
  - src-tauri/src/commands/ticker.rs:get_symbol_session
  - src-tauri/src/commands/history.rs:get_daily_history
  - src-tauri/src/commands/ticker.rs:get_ticker_snapshot

verifies:
  - src-tauri/src/hub_market.rs:a_plugin_that_cannot_answer_gives_way_to_the_hub

**Acceptance**
<!-- id: REQ-INHUB-015.A1 -->
- With the plugin failing ("Kite login: no request token"), answering no bars, or not answering, `NSE:POLYCAB`'s daily chart reads the hub's bars within 10 seconds.
<!-- id: REQ-INHUB-015.A2 -->
- Without the hub, the plugin's error is shown as before; a plugin answer with bars is kept and the hub is not asked.
