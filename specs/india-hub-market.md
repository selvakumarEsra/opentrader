---
id: INHUB-DOC
title: Indian market data from the owner's market data hub
owner: "@selvakumar"
priority: high
version: 1
depends_on: [FUND-VIEW-DOC, INDIA-DOC]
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

implementations:
  - src-tauri/src/hub_market.rs:session

verifies:
  - src-tauri/src/hub_market.rs:sessions_per_exchange

**Acceptance**
<!-- id: REQ-INHUB-003.A1 -->
- `NSE:RELIANCE` has session `0915-1530`, `MCX:CRUDEOIL` `0900-2330` and `CDS:USDINR` `0900-1700`, each in `Asia/Kolkata`, with no seconds interval.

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
<!-- id: REQ-INHUB-007.A1 -->
- With the plugin failing ("Kite login: no request token"), answering no bars, or not answering, `NSE:POLYCAB`'s daily chart reads the hub's bars within 10 seconds.
<!-- id: REQ-INHUB-007.A2 -->
- Without the hub, the plugin's error is shown as before; a plugin answer with bars is kept and the hub is not asked.
