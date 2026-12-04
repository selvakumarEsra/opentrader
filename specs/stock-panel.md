---
id: STOCK-PANEL-DOC
title: Stock panel (moomoo-style quote, money flow, analysis and sectors)
owner: "[needs user confirmation]"
priority: medium
---

<!-- id: STOCK-PANEL-DOC -->
# Stock panel

A right-rail tab, **Stock**, that shows everything moomoo shows of a stock for the active chart's symbol: a header of
quote and valuation values, the extended-hours and news lines, and four tabs (Quotes, Money Flow, Analysis, Sectors).
Its values come from the data plugin that serves the symbol, through new `data.*` requests that moomoo OpenD answers.
What OpenD has no API for comes from elsewhere: news from the app's news feed, short volume and short interest from
FINRA's public files. Values no source gives yet (IV, IV Rank, Beta, forward P/E, futures and premium) keep their
rows and read "—".

The existing Details widget below the watchlist (`src/window/right-rail/WatchlistDetail.tsx`) stays as it is.

Purpose: moomoo's stock page in OpenTrader, without losing any of its details (the user's request).

Non-goals:

- The header's favourite, alert and close buttons, and the market badges row of the screenshots (the app has its own
  watchlist and alert actions).
- moomoo's Block Trade money flow, and a whole day's trades: OpenD has no request for them.
- Trading from the panel.

<!-- id: REQ-STOCK-001 -->
## The Stock tab MUST show the active chart's symbol and follow it

The right rail gets a **Stock** tab, placed, hidden and reordered like its other tabs. The panel shows the symbol of
the active chart and changes when that symbol or the active chart changes. A symbol whose data plugin doesn't answer
the panel's requests (REQ-STOCK-009) still shows the parts that come from other sources (news, Analysis) and says,
once, that its plugin gives no quote details.

implementations:
  - src/data/right-rail-tabs.ts:TOP_TABS
  - src/window/right-rail/RightRail.tsx:RightRail
  - src/window/right-rail/stock/StockPanel.tsx:StockPanel

## Acceptance
<!-- id: REQ-STOCK-001.A1 -->
- With the Stock tab open, switching the active chart from US:NVDA to US:AAPL shows AAPL's values within 2 s and no NVDA value stays on screen.
<!-- id: REQ-STOCK-001.A2 -->
- For a symbol of a plugin without the panel's requests, the header reads "This symbol's data plugin gives no quote details." and the Analysis tab still shows the US symbol's short data.
<!-- id: REQ-STOCK-001.A3 -->
- The Stock tab can be hidden and moved in the rail, and its place is kept after restart, like the other tabs.

<!-- id: REQ-STOCK-002 -->
## The header MUST show the stock's quote and valuation values, live

Top line: code, name, last price with an up/down arrow, change and change %, coloured by sign; below it the time of
the values, "As of <date> <time> <exchange zone>" (`As of Dec 2 16:00:00 ET`). Then a grid of label/value rows, in this order, three columns:

| Column 1 | Column 2 | Column 3 |
|---|---|---|
| High | Open | Mkt Cap |
| Low | Prev Close | Float Mkt Cap |
| Volume | P/E TTM | Total Shares |
| Turnover | P/E LFY | Free Float |
| 52wk High | P/E FWD | Vol Ratio |
| 52wk Low | P/B | Turnover % |
| Highest | Dividend TTM | Range % |
| Lowest | Div Yield TTM | Avg Price |
| Bid/Ask % | IV Rank | Beta |
| Lot Size | IV | |

Collapsed (the default), only the first three rows show; a chevron expands and collapses the rest, and the choice is
kept. Prices are coloured against the previous close (above green, below red, equal neutral); High, Open, Avg Price
and the 52-week and all-time values follow that rule. Large numbers are shortened (`206.44M`, `31.33B`, `3.66T`),
ratios and percentages keep two decimals (`16.30`, `0.89%`), prices keep the symbol's price precision.

The values move with the live quote: price, change, High, Low and Volume update at most 1 s after the plugin sends
them (`data.quote`). The others are read when the symbol is shown and again every 5 s while the window is visible.

IV, IV Rank, Beta and P/E FWD read "—" until a source for them exists [needs review: no OpenD API gives them].

Implementation note [needs review]: OpenD's security snapshot (proto 3203) gives every other value: `highPrice`,
`lowPrice`, `openPrice`, `lastClosePrice`, `volume`, `turnover`, `highest52WeeksPrice`, `lowest52WeeksPrice`,
`highestHistoryPrice`, `lowestHistoryPrice`, `bidAskRatio`, `lotSize`, `volumeRatio`, `turnoverRate`, `amplitude`,
`avgPrice`, and from `equityExData` `peTTMRate`, `peRate`, `pbRate`, `dividendTTM`, `dividendRatioTTM`,
`issuedMarketVal`, `outstandingMarketVal`, `issuedShares`, `outstandingShares`.

implementations:
  - plugins/moomoo/src/detail.rs:quote_detail
  - src-tauri/src/plugins/detail.rs:plugin_quote_detail
  - src/window/right-rail/stock/StockHeader.tsx:StockHeader
  - src/window/right-rail/stock/StockPanel.tsx:withLive

verifies:
  - plugins/moomoo/src/detail.rs:a_snapshot_gives_every_value_opend_has
  - plugins/moomoo/src/detail.rs:a_value_opend_leaves_out_or_zeroes_is_not_sent
  - src-tauri/src/plugins/detail.rs:a_quote_detail_keeps_what_was_sent
  - src/window/right-rail/__tests__/stock-panel.test.ts:stockPanelHeader

## Acceptance
<!-- id: REQ-STOCK-002.A1 -->
- For US:NVDA every row of the table shows a value from OpenD except IV, IV Rank, Beta and P/E FWD, which read "—".
<!-- id: REQ-STOCK-002.A2 -->
- A live quote that moves the price from 151.72 to 151.80 changes the price, change, change % and (when exceeded) High in the header within 1 s.
<!-- id: REQ-STOCK-002.A3 -->
- Collapsed, the grid shows the High, Low and Volume rows only; expanded, all ten rows; the state survives switching symbols and restarting.
<!-- id: REQ-STOCK-002.A4 -->
- 206 440 000 shows as `206.44M`, 3 660 000 000 000 as `3.66T`, a turnover rate of 0.0089 as `0.89%`.
<!-- id: REQ-STOCK-002.A5 -->
- A value OpenD leaves out (an ETF without P/E) reads "—", not 0.

<!-- id: REQ-STOCK-003 -->
## The extended-hours and futures lines MUST show outside the regular session

Below the header, while the US stock's pre-market, after-hours or overnight session is on, or until the next regular
open after it: one line "Pre Mkt" / "After Hrs" / "Overnight", its price, change and change % against the regular
close, coloured by sign, and its time with the exchange zone (`04:07 ET`), updated live. During the regular session
the line is hidden.

A second line, "Futures <price> <change> <change %>  Premium <value>", shows when a source gives the stock's futures
price; until then it is hidden [needs review: no OpenD API found for it].

Implementation note [needs review]: OpenD's snapshot carries `preMarket`, `afterMarket` and `overnight` (price, high,
low, volume, turnover, change, change rate).

implementations:
  - plugins/moomoo/src/detail.rs:extended_session
  - plugins/moomoo/src/detail.rs:quote_detail
  - src/window/right-rail/stock/StockHeader.tsx:ExtendedLines

verifies:
  - plugins/moomoo/src/detail.rs:the_extended_session_follows_the_new_york_clock
  - plugins/moomoo/src/detail.rs:pre_market_values_come_with_the_pre_market_session

## Acceptance
<!-- id: REQ-STOCK-003.A1 -->
- At 04:07 ET on a trading day, NVDA's line reads "Pre Mkt 150.460 -1.260 -0.83%  04:07 ET" from OpenD's pre-market values.
<!-- id: REQ-STOCK-003.A2 -->
- At 10:00 ET the line is hidden; at 16:30 ET it reads "After Hrs …".
<!-- id: REQ-STOCK-003.A3 -->
- The futures line is not shown while no source gives a futures price.

<!-- id: REQ-STOCK-004 -->
## The news lines MUST show the symbol's latest headlines

Under the extended-hours lines: the symbol's newest headline with a chevron that expands the list to the ten newest,
each with its age, from the app's news feed (the same one the chart's news uses). Clicking a headline opens the
article in the browser. A headline that is a live stream or video is marked with a play icon. The list is read when
the symbol is shown and again every 5 minutes; with no news in the last 7 days the lines are hidden.

implementations:
  - src/data/datafeed-rest.ts:getLatestNews
  - src/window/right-rail/stock/StockNews.tsx:StockNews
  - src/window/right-rail/stock/StockNews.tsx:recentNews

verifies:
  - src/window/right-rail/__tests__/stock-panel.test.ts:stockPanelNews

## Acceptance
<!-- id: REQ-STOCK-004.A1 -->
- For NVDA the newest headline shows, truncated with an ellipsis to one line; expanding shows up to ten, newest first.
<!-- id: REQ-STOCK-004.A2 -->
- Clicking a headline opens its URL in the system browser.
<!-- id: REQ-STOCK-004.A3 -->
- A symbol without news in 7 days shows no news line and no empty box.

<!-- id: REQ-STOCK-005 -->
## The Quotes tab MUST show a small chart and the day's ticks and price summary

**Chart.** Ranges 5D, 1M, 3M, YTD, 1Y, 5Y and a bar interval menu (D, W, M; 5m and 1m for 5D), candles over a volume
pane with its 5-period moving average, the visible range's highest and lowest prices labelled on the chart, the change
% scale on the left. Zoom in and out buttons; double-click opens the symbol in the active chart. Bars come from the
same `data.bars` the charts use; the last bar moves with the live quote.

**Ticks.** Trades, newest first (two columns when the panel is 420 px wide or more): time, a mark for trades outside
the regular matching (`x`), price, size, and the direction (buy green, sell red, neutral grey). New trades are added
live as they come; scrolling down shows older ones.

**Summary.** Volume by price, highest price first by default: price, active buy, active sell, total size, a bar split
into buy, sell and neutral, and % of the volume. Sortable by every column. Built from the trades and their direction.

Ticks and Summary cover the trades the plugin keeps when the tab opens (OpenD keeps the newest 1000) and every trade
after it, and say since when ("Since 09:41 ET"): OpenD has no request for a whole day's trades.

Implementation note: OpenD's ticker (proto 3010 to read, 3011 pushed after subscribing the Ticker type).

implementations:
  - plugins/moomoo/src/detail.rs:read_trades
  - plugins/moomoo/src/detail.rs:trades
  - src-tauri/src/plugins/detail.rs:plugin_trades
  - src-tauri/src/plugins/detail.rs:on_trades
  - src/window/right-rail/stock/QuotesTab.tsx:QuotesTab
  - src/window/right-rail/stock/price-summary.ts:summarize

verifies:
  - plugins/moomoo/src/detail.rs:trades_carry_their_direction_oldest_first
  - src-tauri/src/plugins/detail.rs:trades_are_valid_rows_oldest_first
  - src/window/right-rail/__tests__/stock-panel.test.ts:quotesTab

## Acceptance
<!-- id: REQ-STOCK-005.A1 -->
- Choosing 1Y with D shows about 252 daily candles with volume and the year's high and low labelled.
<!-- id: REQ-STOCK-005.A2 -->
- A trade OpenD pushes appears at the top of Ticks within 1 s, coloured by its direction.
<!-- id: REQ-STOCK-005.A3 -->
- Summary's rows add up: for every price, active buy + active sell + neutral = size, and the % Vol column sums to 100% (±0.1).
<!-- id: REQ-STOCK-005.A4 -->
- Summary updates as new trades come, without losing the chosen sort.

<!-- id: REQ-STOCK-006 -->
## The Money Flow tab MUST show the day's flow by order size and the net flow over time

**Trade overview.** "Net Inflow" or "Net Outflow" with its amount and unit (M); a ring of the eight shares
(inflow XL, L, M, S in greens, outflow XL, L, M, S in reds) with each share's %; "Inflow <total>" and
"Outflow <total>"; and four rows XL, L, M, S, each with its inflow and outflow amount and bars to scale.

**Money flow chart.** Intraday, Daily, Weekly and Monthly. Intraday: the day's cumulative net flow by minute, one line
for each order size the plugin gives (XL, L, M, S), or one net line when it gives none. Daily, weekly and monthly: a
bar per period of net inflow (green) or outflow (red), and the close as a line on its own scale. A note explains the
order sizes. moomoo's "Block Trade" view is not offered: OpenD has no request for it.

Refreshed every 60 s while the tab is open and the US day (04:00–20:00 ET) runs.

Implementation note: OpenD's capital distribution (proto 3212) gives the in and out of super, big, mid and small
orders; capital flow (proto 3211) the flow per minute or per day, week and month.

implementations:
  - plugins/moomoo/src/detail.rs:read_money_flow
  - src-tauri/src/plugins/detail.rs:plugin_money_flow
  - src/window/right-rail/stock/MoneyFlowTab.tsx:MoneyFlowTab

verifies:
  - plugins/moomoo/src/detail.rs:money_flow_is_split_by_order_size
  - src-tauri/src/plugins/detail.rs:money_flow_and_sector_parse
  - src/window/right-rail/__tests__/stock-panel.test.ts:moneyFlowTab

## Acceptance
<!-- id: REQ-STOCK-006.A1 -->
- The eight ring shares sum to 100% (±0.1) and Net equals Inflow − Outflow.
<!-- id: REQ-STOCK-006.A2 -->
- Monthly shows one bar per month with the close line, the two scales labelled at their ends.
<!-- id: REQ-STOCK-006.A3 -->
- With the tab closed no money flow request is sent.

<!-- id: REQ-STOCK-007 -->
## The Analysis tab MUST show the US stock's daily short volume and short interest

**Daily short volume.** For about the last 30 trading days: short volume % of total volume as a line on the left
scale, its average over the shown days as a dotted line, the previous close as a line on the right scale, and below,
the day's short volume as stacked bars by venue (Nasdaq, NYSE). A legend names each.

**Short interest.** For about the last 2 years of reports (twice a month): short interest % of float as a line, the
close at the report date as a line on the right scale, and below, short interest as bars, average daily volume as
bars, and days to cover as a line.

Both come from FINRA's public files (Reg SHO daily short sale volume; equity short interest), read by the app, not the
plugin, and kept on disk: a day's file is read once. Not shown for non-US symbols. Info buttons say the source and
what the numbers mean.

implementations:
  - src-tauri/src/short_data.rs:short_volume
  - src-tauri/src/short_data.rs:short_interest
  - src/window/right-rail/stock/AnalysisTab.tsx:AnalysisTab

verifies:
  - src-tauri/src/short_data.rs:a_day_sums_the_facilities
  - src-tauri/src/short_data.rs:us_symbols_only
  - src-tauri/src/short_data.rs:interest_reports_oldest_first
  - src/window/right-rail/__tests__/stock-panel.test.ts:analysisTab

## Acceptance
<!-- id: REQ-STOCK-007.A1 -->
- For NVDA the short volume % of a day equals that day's short volume ÷ total volume from FINRA's file.
<!-- id: REQ-STOCK-007.A2 -->
- Opening the tab a second time the same day reads no file over the network.
<!-- id: REQ-STOCK-007.A3 -->
- For HK:00700 the tab says short data is for US stocks only.
<!-- id: REQ-STOCK-007.A4 -->
- With FINRA unreachable, the kept days show and a note says the newest could not be read.

<!-- id: REQ-STOCK-008 -->
## The Sectors tab MUST list the stock's sector members ranked by change

A chip with the stock's industry (its first industry plate; a menu lists its other plates). A table of the plate's
members: Symbol, Name, Price, % Chg, Volume, Turnover, sorted by % Chg, highest first; every column sortable. The
current stock's row is outlined. Clicking a row opens that symbol in the active chart. "More" shows the rest when
the table shows its first 50. The members' values are read again every 30 s while the tab is shown, and a member the
app already streams (in a watchlist or a chart) moves with its live quote; the tab subscribes nothing itself, so it
uses none of OpenD's subscription quota. A plate's first 400 members are read; "The first 400 of N members" says so.

Implementation note: OpenD's owner plate (proto 3207) gives the stock's plates; plate security (proto 3205) the
members; snapshots (3203) their values, at most 400 a request.

implementations:
  - plugins/moomoo/src/detail.rs:read_sector
  - src-tauri/src/plugins/detail.rs:plugin_sector
  - src/window/right-rail/stock/SectorsTab.tsx:SectorsTab

verifies:
  - plugins/moomoo/src/detail.rs:industries_come_first_and_members_get_their_change
  - src-tauri/src/plugins/detail.rs:money_flow_and_sector_parse
  - src/window/right-rail/__tests__/stock-panel.test.ts:sectorsTab

## Acceptance
<!-- id: REQ-STOCK-008.A1 -->
- For NVDA the chip reads "Semiconductors" and the rows are in descending % Chg.
<!-- id: REQ-STOCK-008.A2 -->
- Clicking LAES opens US:LAES in the active chart.
<!-- id: REQ-STOCK-008.A3 -->
- Sorting by Volume and back keeps the outlined row on the current stock.
<!-- id: REQ-STOCK-008.A4 -->
- For a symbol whose plugin doesn't answer `data.sector`, the tab says "This symbol's data plugin gives no sectors." and lists nothing.

<!-- id: REQ-STOCK-009 -->
## The panel's data MUST come through documented plugin requests within OpenD's limits

The panel's plugin data is new requests in `plugins/PROTOCOL.md`, answered by moomoo and open to any data plugin:
the quote detail (REQ-STOCK-002, 003), the day's ticks and their live push (REQ-STOCK-005), money flow
(REQ-STOCK-006) and sector members (REQ-STOCK-008). A plugin that doesn't know a request answers "unknown method";
the app then doesn't ask that plugin again until it connects again (as for `data.events`), and the panel leaves those
parts out.

The moomoo plugin keeps within OpenD's rate limits for each request (by waiting, never by failing the request) and
its subscription quota (a ticker subscription is dropped when the panel no longer shows the symbol). A request OpenD
refuses gives the panel OpenD's reason, which the part shows in place of its values.

implementations:
  - plugins/PROTOCOL.md
  - plugins/moomoo/src/lib.rs:Plugin.request
  - plugins/moomoo/src/lib.rs:Plugin.hold_trades
  - plugins/moomoo/src/detail.rs:Paces
  - src-tauri/src/plugins/detail.rs:ask
  - src-tauri/src/plugins/detail.rs:plugin_watch_trades

## Acceptance
<!-- id: REQ-STOCK-009.A1 -->
- Every request the panel sends is described in PROTOCOL.md with its parameters and answer.
<!-- id: REQ-STOCK-009.A2 -->
- Switching symbols 40 times in 30 s makes no OpenD request fail for its rate limit; the last symbol's values show.
<!-- id: REQ-STOCK-009.A3 -->
- After closing the Stock tab, the plugin holds no ticker subscription for the panel's symbol.
<!-- id: REQ-STOCK-009.A4 -->
- A plugin answering "unknown method" for money flow is asked once per connection, and the Money Flow tab says the plugin doesn't give it.
