---
id: SCREEN-MKT-DOC
title: Screener markets from data plugins (India from Zerodha, USA from moomoo)
owner: screener [needs user confirmation]
priority: medium
---

<!-- id: SCREEN-MKT-DOC -->
# Screener markets from data plugins

The Stock Screener serves one market, USA, from the app's own full-market data: live quotes, the reference list
(name, type, exchange) and a nightly state file with fundamentals and technicals
(`src-tauri/crates/core/src/screener/`). Its Market pill (`src/window/screener/FilterPills.tsx`) lists USA only.

This document adds markets served by data plugins:
- **India**, from the Zerodha plugin: NSE and BSE cash-market stocks.
- **USA (moomoo)**, from the moomoo plugin: moomoo's US stock list.

The existing USA market stays as it is, on the app's own data. A plugin market holds the columns its plugin can give.
The others are empty for it. Zerodha's API has quotes but no fundamentals (no market cap, P/E, EPS or sector). So
India's technical columns are computed on this computer from the daily bars in the Zerodha plugin's bar store
(REQ-INDIA-003). moomoo's snapshot has quotes and some fundamentals.

Update (owner, 25/12/2026): the filters follow the chosen market. For India, Mkt cap uses AMFI's official
categories in ₹ crore and Index offers the NSE and BSE indexes, all from the owner's market data hub (market-data-hub
`specs/india-screener-reference.md`, ISR-DOC); two India
filters are added, Segment (NSE, BSE, SME) and Instrument (equity, ETF, bond/debenture, REIT/InvIT). The India
market stays cash-only (REQ-SCREEN-MKT-006 to REQ-SCREEN-MKT-010).

Out of scope:
- Fundamentals for India, except the market cap the India filters need (REQ-SCREEN-MKT-007).
- Technical ratings (Recommend.*) and candlestick patterns for plugin markets.
- Markets of other plugins (dhan).
- Alerts and watchlist pages built on a plugin market.

<!-- id: REQ-SCREEN-MKT-001 -->
## The Market picker MUST list the plugin markets that can be served, beside USA

The Market popover lists USA first. India follows when the Zerodha plugin is installed and enabled for chart data,
and USA (moomoo) when the moomoo plugin is. Each entry has its flag and name. Choosing an entry shows that market's
rows. The pill then shows its flag and name. The choice is saved with the screen and restored when the screen
opens again. A saved screen whose market's plugin is no longer enabled opens on USA and says why. "Primary listing"
stays in the popover for every market (REQ-SCREEN-MKT-003).

implementations:
  - src/window/screener/FilterPills.tsx:FilterPills
  - src/window/screener/plugin-markets.ts:pluginMarkets
  - src/window/screener/plugin-markets.ts:activeMarket
  - src/window/screener/plugin-markets.ts:missingMarketNotice

verifies:
  - src/window/screener/__tests__/plugin-markets.test.ts:lists USA, then India, then USA (moomoo)
  - src/window/screener/__tests__/plugin-markets.test.ts:falls back to USA when the plugin is no longer enabled

## Acceptance
<!-- id: REQ-SCREEN-MKT-001.A1 -->
- With both plugins enabled, the popover lists USA, India and USA (moomoo), in that order. With neither enabled, it lists USA only, as today.
<!-- id: REQ-SCREEN-MKT-001.A2 -->
- Choosing India shows Indian stocks. The pill reads "India" with the Indian flag. Closing and reopening the saved screen keeps India.
<!-- id: REQ-SCREEN-MKT-001.A3 -->
- Disabling the Zerodha plugin, then opening a screen saved on India, opens it on USA with a notice that the India market needs the Zerodha plugin.
<!-- id: REQ-SCREEN-MKT-001.A4 -->
- The names "India" and "USA (moomoo)" and the notice are translated in every language the app ships.

<!-- id: REQ-SCREEN-MKT-002 -->
## A data plugin MUST be able to serve a screener market's rows

A data plugin declares the screener markets it serves in its manifest. While a screener panel shows such a market,
the app asks the plugin for the market's rows: every listed instrument with the fields the plugin has. Each field
uses the screener's existing field id where one exists. The plugin says which fields it gives, and when each row's
values were taken. Rows are asked for again at the plugin's refresh interval. The plugin stays within its broker's
rate limits, leaving room for the charts' own requests. A plugin that fails to answer leaves the last rows shown,
with the error and its time in the screener's status. When no panel shows the market, the app stops asking.
The protocol change is written in `plugins/PROTOCOL.md`.

implementations:
  - src-tauri/src/plugins/screener.rs:PluginMarkets
  - src-tauri/src/plugins/screener.rs:table_of
  - src-tauri/src/plugins/screener.rs:catalog_of
  - plugins/kit/src/feed.rs:Feed
  - plugins/kit/src/screen.rs:State
  - plugins/PROTOCOL.md
  - src/window/screener/scan-controller.ts:firstLoad
  - src/data/screener-query.ts:planScreen

verifies:
  - src-tauri/src/plugins/screener.rs:a_plugin_answer_scans_like_the_market
  - src/window/screener/__tests__/plugin-market-loading.test.ts:rowsWithAnErrorLoadTheTable
  - src/window/screener/__tests__/plugin-market-loading.test.ts:aFilterTheRowsDoNotHoldMatchesNothing
  - src-tauri/src/plugins/screener.rs:a_field_not_given_is_unavailable
  - plugins/kit/src/screen.rs:the_refresh_runs_while_the_app_asks

## Acceptance
<!-- id: REQ-SCREEN-MKT-002.A1 -->
- A plugin whose manifest declares market `IN` is asked for its rows only while a panel shows India. It is not asked again after the last such panel closes.
<!-- id: REQ-SCREEN-MKT-002.A2 -->
- A field the plugin does not give is empty in every row of its market. Filtering or sorting on it matches nothing, and the field's pill and column show it is not available for this market.
<!-- id: REQ-SCREEN-MKT-002.A3 -->
- A refresh that fails keeps the previous rows. The status shows the error and when the rows were last updated (dd/mm/yyyy, time).
<!-- id: REQ-SCREEN-MKT-002.A4 -->
- Filtering, sorting and scrolling a plugin market read rows the app already holds. They never wait on the plugin.
<!-- id: REQ-SCREEN-MKT-002.A5 -->
- When the plugin's rows come with an error (its broker login failed, its last quote refresh failed), the panel still treats them as loaded: a filter that matches none of them shows no results at once, never the loading wheel.
<!-- id: REQ-SCREEN-MKT-002.A6 -->
- A filter on a field the market's rows do not hold (India's Index, Mkt cap category, Segment or Instrument before the hub serves them) matches nothing, and its pill reads "Index: no data for India" (the filter, then the market), so an empty result is explained.

<!-- id: REQ-SCREEN-MKT-003 -->
## The India market MUST list NSE and BSE stocks with live quotes from the Zerodha plugin

The rows are every cash-market listing of Zerodha's NSE and BSE instrument lists (equities, ETFs, bonds and
debentures, REITs and InvITs) and the two exchanges' indices; no futures, options, commodities or currencies. No
listing is left out: the Instrument and Segment filters choose what the user sees (owner, 26/12/2026). Each row has: symbol (`NSE:RELIANCE`), name, exchange, price, change, change %, volume, the day's open,
high and low, and the previous close. Values are in INR. Quotes are refreshed at least every 30 s while the market
is open. Outside market hours, the last session's values stay. With "Primary listing" on, a company listed on both
exchanges shows once, as its NSE row. A company listed on BSE only keeps its BSE row. Without Zerodha credentials,
the rows list the instruments with empty quote fields, and the status says to log in to Zerodha
(Settings > Plugins > Zerodha).

implementations:
  - plugins/zerodha/src/lib.rs:Zerodha
  - plugins/zerodha/src/screen.rs:member
  - plugins/zerodha/src/screen.rs:quotes
  - plugins/kit/src/screen.rs:listing_kinds
  - plugins/kit/src/screen.rs:row

verifies:
  - plugins/zerodha/src/screen.rs:the_market_is_the_cash_stocks_of_nse_and_bse
  - plugins/zerodha/src/screen.rs:an_answer_gives_each_symbol_its_quote
  - plugins/kit/src/screen.rs:a_second_listing_is_secondary
  - src/window/screener/__tests__/plugin-markets.test.ts:scans a plugin market's stocks, and its second listings with Primary listing off

## Acceptance
<!-- id: REQ-SCREEN-MKT-003.A1 -->
- India lists `NSE:RELIANCE`, `BSE:RELIANCE`, `NSE:NIFTY_50` (an index) and `BSE:0360OPL27` (a bond), and no `NFO:` row. With Primary listing on, it lists `NSE:RELIANCE` only.
<!-- id: REQ-SCREEN-MKT-003.A2 -->
- A BSE-only stock is listed with Primary listing on.
<!-- id: REQ-SCREEN-MKT-003.A3 -->
- During market hours, a stock's price and change % in the screener are at most 30 s older than Kite's quote.
<!-- id: REQ-SCREEN-MKT-003.A4 -->
- Price columns of India rows show INR.
<!-- id: REQ-SCREEN-MKT-003.A5 -->
- With no Zerodha credentials, India lists the instruments, the quote columns are empty, and the status names Settings > Plugins > Zerodha.

<!-- id: REQ-SCREEN-MKT-011 -->
## India's rows MUST carry the hub's daily state, with the broker's live quotes on top

Update (owner, 26/12/2026): India must work as the US market does, even when the broker's login fails. While the
market data hub is set (Settings > Market data hub), or the user is signed in to it, the India market reads the
hub's India screener state (market-data-hub REQ-ISR-004, REQ-ISR-005), the copy the app downloads in the background
and checks every 15 minutes with its ETag (specs/india-hub-market.md REQ-INHUB-013): per listing, the last daily bar,
the technical columns under the US screener's keys, the market cap, the AMFI category, the indexes, the sector, the
segment and the instrument kind. It is joined to the plugin's rows by ticker (REQ-INHUB-012):
- a row whose plugin quote has no price shows the hub's last close, change, change %, volume and day's range;
- a row with a live quote shows the plugin's price, and the hub's columns are stepped with that live bar;
- the hub's columns give the US filters and columns (Index, Sector, Mkt cap, RSI, moving averages, performance…) for
  India;
- a listing the hub serves and the plugin does not list is still a row; a plugin row the hub does not know (an
  index) keeps its own quote, and an index row reads instrument Index and its exchange as segment.
A hub that fails keeps the last state, and the market's status names the hub's error beside the plugin's.
As merged (27/12/2026): the state is the one copy of REQ-INHUB-013, not a second download per panel, and a live
row's columns are the hub's stepped ones (REQ-INHUB-012) rather than the plugin's own values.
Without the hub, the rows are the plugin's alone, as before (REQ-SCREEN-MKT-002.A6).

implementations:
  - src-tauri/src/plugins/screener.rs:india_table
  - src-tauri/src/plugins/screener.rs:india_view
  - src-tauri/src/plugins/screener.rs:catalog_of
  - src-tauri/src/hub_screener.rs:error
  - src-tauri/crates/core/src/screener/india.rs:with_listings
  - src-tauri/crates/core/src/screener/fields.rs:STATE

verifies:
  - src-tauri/src/plugins/screener.rs:the_hub_state_fills_rows_the_plugin_cannot_price
  - src-tauri/src/plugins/screener.rs:a_live_quote_wins_over_the_hub
  - src-tauri/src/plugins/screener.rs:no_listing_is_left_out
  - src-tauri/crates/core/src/screener/india.rs:listings_add_the_plugins_index_and_fold_invits

## Acceptance
<!-- id: REQ-SCREEN-MKT-011.A1 -->
- With the hub set and the broker's login failing, `NSE:RELIANCE` shows the hub's last close, change % and volume, its RSI and SMA50, a Mkt cap in ₹, sector, and NIFTY 50 in its Index cell; the NIFTY 50 filter matches the hub's members.
<!-- id: REQ-SCREEN-MKT-011.A2 -->
- With a live quote of 1,560 for `NSE:RELIANCE`, its price reads 1,560, while its SMA50 is still the hub's.
<!-- id: REQ-SCREEN-MKT-011.A3 -->
- A listing in the hub's state and not in the plugin's rows is listed; `NSE:NIFTY_50`, which the hub does not serve, keeps the plugin's row and reads instrument Index.
<!-- id: REQ-SCREEN-MKT-011.A4 -->
- When the hub cannot be reached after a state was read, the rows keep that state's values and the status names the error.

<!-- id: REQ-SCREEN-MKT-012 -->
## A row's Symbol MUST show its ticker without the exchange, and sort by it

As the US market's rows do, India's Symbol cell shows `7SEASL`, not `BSE:7SEASL`; the exchange stays in the row's
tooltip and its Exchange column. Sorting by Symbol orders rows by that ticker, so a company's NSE and BSE rows sit
together and NSE rows are not pushed after every BSE row.

implementations:
  - src/window/screener/ScreenerTable.tsx:ScreenerTable
  - src-tauri/crates/core/src/screener/scan.rs:run

verifies:
  - src-tauri/crates/core/src/screener/scan.rs:sorting_by_ticker_ignores_the_exchange

## Acceptance
<!-- id: REQ-SCREEN-MKT-012.A1 -->
- `BSE:7SEASL`'s Symbol cell reads `7SEASL`; its tooltip reads `BSE:7SEASL − 7SEAS ENTERTAINMENT`.
<!-- id: REQ-SCREEN-MKT-012.A2 -->
- Sorted by Symbol ascending, `BSE:ABB` and `NSE:ABB` are next to each other, before `NSE:ACC`; USA's order is unchanged.

<!-- id: REQ-SCREEN-MKT-013 -->
## A saved screen MUST keep its market when another plugin now serves it

A screen saves its market with the plugin that served it (`zerodha:IN`). When that plugin no longer serves the
market but another enabled plugin does (`dhan:IN`), the screen opens on that plugin's market instead of on USA. Only
when no enabled plugin serves the market does REQ-SCREEN-MKT-001's fallback to USA apply.

implementations:
  - src/window/screener/plugin-markets.ts:activeMarket

verifies:
  - src/window/screener/__tests__/plugin-markets.test.ts:aScreenFollowsItsMarketToAnotherPlugin

## Acceptance
<!-- id: REQ-SCREEN-MKT-013.A1 -->
- A screen saved on `zerodha:IN`, with only `dhan:IN` served, shows `dhan:IN`.
<!-- id: REQ-SCREEN-MKT-013.A2 -->
- A screen saved on `zerodha:IN`, with no India market served, shows USA.

<!-- id: REQ-SCREEN-MKT-004 -->
## India's technical columns MUST be computed from the daily bars in the Zerodha plugin's bar store

For each India row, the plugin computes from its stored daily bars, stepped with the live quote:
- performance % over 1 week, 1 month, 3 months, 6 months, year to date and 1 year,
- simple and exponential moving averages of 10, 20, 50, 100 and 200 days,
- RSI (14), average volume over 10, 30 and 90 days, relative volume,
- the 52-week high and low.

Missing daily history is fetched in the background, within Kite's history rate limit, starting with NSE rows.
While it fills, the status shows how many stocks have their history. A stock's technical columns stay empty until
it has enough bars for that value. Each day after the close, the new daily bar is added for every row.

implementations:
  - plugins/kit/src/screen.rs:technicals
  - plugins/kit/src/screen.rs:session_bars
  - plugins/kit/src/feed.rs:Feed

verifies:
  - plugins/kit/src/screen.rs:technicals_follow_the_closes
  - plugins/kit/src/screen.rs:a_young_stock_has_the_values_its_bars_allow
  - plugins/kit/src/screen.rs:the_live_session_is_the_newest_bar

## Acceptance
<!-- id: REQ-SCREEN-MKT-004.A1 -->
- For a stock with 250 stored daily closes, SMA 50, EMA 20, RSI 14 and 1-month performance equal the values computed from those closes with the live price as the newest close, to the cent.
<!-- id: REQ-SCREEN-MKT-004.A2 -->
- A stock listed 30 sessions ago has SMA 20 and 1-month performance, and empty SMA 50/200 and 1-year performance.
<!-- id: REQ-SCREEN-MKT-004.A3 -->
- On a first run with an empty store, the status counts the stocks with history up to all of them. The history requests never exceed Kite's 3 per second.
<!-- id: REQ-SCREEN-MKT-004.A4 -->
- After a market close, the next refresh has that session's daily bar in the store for every listed stock that traded.

<!-- id: REQ-SCREEN-MKT-005 -->
## USA (moomoo) MUST list moomoo's US stocks with its snapshot values

The rows are the US stocks of the moomoo plugin's US list (REQ-MOOMOO-016). Each row has: symbol, name, exchange,
price, change, change %, volume, the day's open, high and low, the previous close, market cap, P/E (TTM), P/B,
EPS (TTM), dividend yield, and the 52-week high and low, as OpenD's snapshot gives them, in USD. Values are
refreshed at least every 60 s while a US session (pre-market, regular or post-market) is open. OpenD's snapshot
requests stay at most half of its limit. When OpenD is down, the last rows stay and the status says OpenD is not
connected.

implementations:
  - plugins/moomoo/src/screen.rs:rows
  - plugins/moomoo/src/screen.rs:snapshot
  - plugins/moomoo/src/screen.rs:run
  - plugins/moomoo/src/lib.rs:Plugin

verifies:
  - plugins/moomoo/src/screen.rs:a_snapshot_gives_quote_and_fundamentals
  - plugins/moomoo/src/screen.rs:a_stock_without_a_snapshot_has_an_empty_row

## Acceptance
<!-- id: REQ-SCREEN-MKT-005.A1 -->
- USA (moomoo) lists `US:AAPL` with price, market cap and P/E filled in. Filtering Mkt cap 10 B to 200 B USD matches the moomoo rows in that range.
<!-- id: REQ-SCREEN-MKT-005.A2 -->
- Over 30 s of refreshes, OpenD's snapshot requests stay at or under half of its limit.
<!-- id: REQ-SCREEN-MKT-005.A3 -->
- With OpenD closed, the last rows stay and the status says OpenD is not connected. When OpenD is back, the rows refresh without reopening the screener.
<!-- id: REQ-SCREEN-MKT-005.A4 -->
- The existing USA market's rows and columns are unchanged with the moomoo plugin enabled.

<!-- id: REQ-SCREEN-MKT-006 -->
## The filters MUST offer the chosen market's own choices

A filter whose choices depend on the market (Mkt cap's bands, Index's list, Segment, Instrument) shows the choices
of the market picked in the Market pill. USA keeps today's choices. A filter with no choice in a market, such as
Index for USA (moomoo), is not offered there. Switching the market drops a filter value that the new market does not
have, and the filter row says it was cleared; a value both markets have (a Price range, Chg %) stays. Money values
show the market's currency.

implementations:
  - src/window/screener/FilterPills.tsx:FilterPills
  - src/window/screener/FilterEditor.tsx:FilterEditor
  - src/window/screener/CategoryMenu.tsx:CategoryMenu
  - src/window/screener/plugin-markets.ts:MarketView
  - src/window/screener/plugin-markets.ts:marketCurrency
  - src/data/screener-catalog.ts:COLUMNS
  - src/data/screener-catalog.ts:INDEXES_IN
  - src/data/screener-catalog.ts:AMFI_CATEGORIES
  - src/data/screener-catalog.ts:filterMarketOf
  - src/data/screener-catalog.ts:filterOffered
  - src/data/screener-catalog.ts:filterConfig
  - src/data/screener-catalog.ts:filterOptions
  - src/data/screener-catalog.ts:filterHolds
  - src/data/screener-catalog.ts:marketFilters
  - src/data/screener-catalog.ts:emptyFilter
  - src/data/screener-query.ts:unitOf
  - src/data/screener-query.ts:pillTexts
  - src/data/screener-query.ts:filterClauses
  - src/data/screener-store.ts:screenerStore
  - src/data/screener-store.ts:screenerStore.setMarket
  - src/data/screener-catalog.ts:FilterMarket

verifies:
  - src/data/__tests__/screener-market-filters.test.ts:reqScreenMkt006A1
  - src/data/__tests__/screener-market-filters.test.ts:reqScreenMkt006A2
  - src/data/__tests__/screener-market-filters.test.ts:reqScreenMkt006A3
  - src/data/__tests__/screener-market-filters.test.ts:reqScreenMkt006A4
  - src/data/__tests__/screener-market-filters.test.ts:aValueTheShownMarketLacksIsNotApplied

## Acceptance
<!-- id: REQ-SCREEN-MKT-006.A1 -->
- With USA picked, Index lists S&P 500 … Russell 1000 and Mkt cap lists Mega … Nano in USD, as today.
<!-- id: REQ-SCREEN-MKT-006.A2 -->
- Picking India changes Index to the India list (REQ-SCREEN-MKT-008) and Mkt cap to its bands (REQ-SCREEN-MKT-007), and shows the Segment and Instrument filters.
<!-- id: REQ-SCREEN-MKT-006.A3 -->
- With Index = S&P 500 and Price ≥ 100 on USA, switching to India clears the Index value (the row says so) and keeps Price ≥ 100, read in INR.
<!-- id: REQ-SCREEN-MKT-006.A4 -->
- A saved India screen reopens with its India filter values.

<!-- id: REQ-SCREEN-MKT-007 -->
## India's Mkt cap filter MUST use AMFI's official cap categories, in ₹ crore

India rows carry each company's market capitalization and its AMFI category, both from the hub's India screener
reference (market-data-hub REQ-ISR-004), read when the India market opens. The Mkt cap column shows the market cap in
₹ crore.

The filter's presets are AMFI's categories from its latest half-yearly list (owner decision, 25/12/2026: AMFI's list,
not a rank computed from live market caps):
- **Large cap**: AMFI's Large Cap (ranks 1 to 100);
- **Mid cap**: AMFI's Mid Cap (101 to 250);
- **Small cap**: AMFI's Small Cap (251 and after).

The filter names the list's period ("AMFI, Jul–Dec 2026"). A company's NSE and BSE rows share its category. A custom
range in ₹ crore stays possible. A row without a category matches no preset; a row without a market cap matches no
range.

implementations:
  - src/data/screener-catalog.ts:COLUMNS
  - src/window/screener/FilterEditor.tsx:FilterEditor
  - src-tauri/src/hub.rs:hub_status

## Acceptance
<!-- id: REQ-SCREEN-MKT-007.A1 -->
- With India picked, Mkt cap offers Large cap, Mid cap and Small cap, names the AMFI period, and offers no Mega, Micro or Nano.
<!-- id: REQ-SCREEN-MKT-007.A2 -->
- Large cap matches exactly the rows the hub marks `large`; with Primary listing off, a company's BSE row matches when its NSE row does.
<!-- id: REQ-SCREEN-MKT-007.A3 -->
- A custom range of ₹20,000 Cr to ₹1,00,000 Cr matches the rows in that range, and the Mkt cap cells read in ₹ crore.
<!-- id: REQ-SCREEN-MKT-007.A4 -->
- A row the hub gives no category is in no preset; a row with no market cap has an empty Mkt cap cell.

<!-- id: REQ-SCREEN-MKT-008 -->
## India's Index filter MUST offer the NSE and BSE indexes, with members from the hub

For India, Index lists, in this order: NIFTY 50, NIFTY Next 50, NIFTY 100, NIFTY 200, NIFTY 500, NIFTY Midcap 150,
NIFTY Smallcap 250, SENSEX, BSE 100 and BSE 500. Each index's members are read from the hub's India screener
reference (market-data-hub REQ-ISR-003, REQ-ISR-004). A stock matches the indexes it is a member of; checking several
indexes matches a member of any of them. The Index column lists a row's indexes by name. With the hub not set, the
filter says to set it in Settings > Market data hub and matches nothing.

implementations:
  - src/data/screener-catalog.ts:COLUMNS
  - src/window/screener/FilterEditor.tsx:FilterEditor
  - src-tauri/src/hub.rs:hub_status

## Acceptance
<!-- id: REQ-SCREEN-MKT-008.A1 -->
- With India picked, Index lists the ten indexes above, and no US index.
<!-- id: REQ-SCREEN-MKT-008.A2 -->
- Checking NIFTY 50 matches the 50 members the hub lists; checking NIFTY 50 and SENSEX matches the members of either.
<!-- id: REQ-SCREEN-MKT-008.A3 -->
- NSE:RELIANCE's Index cell reads its indexes, NIFTY 50 among them.
<!-- id: REQ-SCREEN-MKT-008.A4 -->
- With no hub token, the Index filter shows the setup message with an Open Settings button.

<!-- id: REQ-SCREEN-MKT-009 -->
## India MUST offer a Segment filter: NSE, BSE and SME

For India, a **Segment** filter (and column) gives each row's segment: **NSE** or **BSE** for the main boards, **SME**
for a stock on an exchange's SME platform (NSE Emerge, BSE SME). Checking several segments matches any of them.
The segment comes from the hub's India screener reference: its exchange, and its board `sme` (market-data-hub
REQ-ISR-001). The filter is offered for
India only.

implementations:
  - src/data/screener-catalog.ts:COLUMNS
  - plugins/zerodha/src/screen.rs:member

## Acceptance
<!-- id: REQ-SCREEN-MKT-009.A1 -->
- Segment = NSE matches `NSE:RELIANCE` and not `BSE:RELIANCE`; Segment = SME matches only SME-platform stocks.
<!-- id: REQ-SCREEN-MKT-009.A2 -->
- The Segment filter is not offered with USA or USA (moomoo) picked.

<!-- id: REQ-SCREEN-MKT-010 -->
## India MUST offer an Instrument filter by kind of security

For India, an **Instrument** filter (and column) gives each row's kind: **Equity**, **ETF**, **Bond / debenture**,
**REIT / InvIT** or **Index** (an exchange's index, such as NIFTY 50). The kind comes from the hub's India screener reference (market-data-hub REQ-ISR-001, its `kind`;
REIT and InvIT both show as REIT / InvIT). A row of unknown kind, or one the hub does not list, shows "—" and matches no kind. Rows are matched to the
hub's by exchange and symbol (`symbol` on NSE, `bse_symbol` on BSE). The India market still lists cash
instruments only: no futures, options, commodities or currency (REQ-SCREEN-MKT-003).

implementations:
  - src/data/screener-catalog.ts:COLUMNS
  - plugins/zerodha/src/screen.rs:member

## Acceptance
<!-- id: REQ-SCREEN-MKT-010.A1 -->
- Instrument = Equity matches `NSE:RELIANCE` and not `NSE:NIFTYBEES` (an ETF).
<!-- id: REQ-SCREEN-MKT-010.A2 -->
- Instrument = Bond / debenture matches `BSE:0360OPL27`; Instrument = Equity does not.
<!-- id: REQ-SCREEN-MKT-010.A3 -->
- No `NFO:`, `MCX:` or `CDS:` row is listed whatever the Instrument filter.
<!-- id: REQ-SCREEN-MKT-010.A4 -->
- Instrument = Index matches `NSE:NIFTY_50` and no stock.
