---
id: FUND-VIEW-DOC
title: Company fundamentals page (India), from the owner's market data hub
owner: "@selvakumar"
priority: medium
version: 1
depends_on: [SCREEN-MKT-DOC]
---

<!-- id: FUND-VIEW-DOC -->
# Company fundamentals page

A company page for Indian stocks: the company's profile, ten years of profit and loss, balance sheet, cash flow and
ratios, ten quarters of results, and the year-end price history. The layout follows the Claude Design artboard
"Company fundamentals" (exported as `Company fundamentals-project.zip`, artboard `Artboard-h1e1.dc.html`, 1440 px
wide). Its parts are:

- a header with the company name, the current price, the exchange code and the face value, and the buttons Add to
  watchlist, Export to Excel and Open chart;
- section tabs: Summary, Chart, Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios;
- the summary tiles and a price chart;
- one table per statement, with a Consolidated / Standalone switch.

The page is opened from the main menu's **Markets**: pick a market (India), then click a company's name
(REQ-FUND-VIEW-011). A stock's name in the Stock Screener's India market opens it too (REQ-FUND-VIEW-003). The page
opens in its own tab, named after the stock, next to the chart tabs (REQ-FUND-VIEW-013); the chart tabs stay as they
were.

Update (owner, 25/12/2026): the page moved from the chart's place to its own app tab. Decisions: the tab reads the
ticker; company tabs are restored with the window's tabs; a company tab keeps the screener and right rail of the tab
it was opened from; Open chart shows the stock in the chart tab the page was opened from.

**Data.** The values come from the owner's market data hub. The hub fetches them weekly into its tables
`fundamentals_company` and `fundamentals_financials` (market-data-hub `specs/screener-fundamentals.md`,
REQ-SCR-001). It serves them through its owner-only endpoint `GET /v1/listings/{listing}/fundamentals/company`
(REQ-SCR-009). The hub stores **raw values only**. Every derived line the page shows is computed in the app,
from those raw values (REQ-FUND-VIEW-005): Expenses, Operating Profit, OPM %, Tax %, Dividend Payout %, TTM, Net
Worth, P/E and the ratios.

Update (owner, 27/12/2026): the page reads the hub with the **hub sign-in** (specs/hub-sign-in.md). While signed in,
its calls carry the session's token and the token pasted in Settings is not used; the pasted token serves only while
signed out (REQ-HSI-008). The browser version reads the two endpoints through its web server, which attaches the
visitor's session token; the page never holds a hub token (REQ-FUND-VIEW-014).

**Personal use.** The data is licensed for the owner's personal use (REQ-SCR-009). The app shows it only to whoever
holds the hub token. It never passes the data on: no MCP tool, agent guide, community post or shared layout carries
it. Following AGENTS.md, the code and the interface text never name the hub's upstream source. The page's source
badge reads "From your database".

Non-goals:
- US and other non-India companies. The hub answers `market_not_enabled` for them.
- Peer comparison, shareholding, pros and cons, documents: the hub does not store them.
- Editing or refreshing the hub's data from the app. The hub refreshes weekly on its own.
- Opening the page from places other than Markets and the Screener's India rows (the watchlist, the Stock panel,
  symbol search). That is a later decision.

<!-- id: REQ-FUND-VIEW-001 -->
## The hub's address and token MUST be set in Settings, with the token kept in the OS keychain

Settings gets a **Market data hub** section with two fields:
- the hub's address, an `https://` URL;
- an access token, a `mdh_live_…` token with the `rest:read` scope.

The token is stored in the OS keychain, the way plugin secrets are. It is never kept in the settings file, in
`kv`, in logs or in error messages. The field shows only that a token is set, with its last 4 characters, and offers
Replace and Forget.

A **Test** button checks the address and the token against the hub and shows the result:
- **Connected.** The hub accepted the token.
- **Token rejected.** The hub answered 401.
- **Hub not reachable.** The request failed or timed out.

Until an address and a token are set, the company page says how to set them (REQ-FUND-VIEW-003.A4).

The pasted token is the signed-out path only: while the app is signed in to the hub at this address, the session's
token is used instead (REQ-FUND-VIEW-014, REQ-HSI-008). The browser version has no token field (REQ-HSI-009).

implementations:
  - src/window/header/app-settings/HubTab.tsx:HubTab
  - src/window/header/AppSettingsDialog.tsx:AppSettingsDialog
  - src-tauri/src/hub.rs:hub_set_token
  - src-tauri/src/hub.rs:hub_forget_token
  - src-tauri/src/hub.rs:hub_status
  - src-tauri/src/hub.rs:hub_test
  - src-tauri/src/hub.rs:checked_address
  - src/data/company-page.ts:hubAddressOk

verifies:
  - src-tauri/src/hub.rs:only_https_or_this_computer
  - src-tauri/src/hub.rs:token_hint_and_errors_hold_no_token

## Acceptance
<!-- id: REQ-FUND-VIEW-001.A1 -->
- After a token is saved and the app is restarted, `hub_status` reports a token set, with its last 4 characters. The token's full text is not found in the settings file, the `kv` store or the app log.
<!-- id: REQ-FUND-VIEW-001.A2 -->
- Test against a stub hub shows "Connected" for a stub that answers 200, "Token rejected" for one that answers 401, and "Hub not reachable" for a closed port.
<!-- id: REQ-FUND-VIEW-001.A3 -->
- An address that is not an `https://` URL is refused when saved, with a message naming the field. `http://localhost` and `http://127.0.0.1` are allowed, for a hub on the same machine.
<!-- id: REQ-FUND-VIEW-001.A4 -->
- Forget removes the token from the keychain. The next company page shows the setup message.

<!-- id: REQ-FUND-VIEW-002 -->
## The app MUST read a company's raw fundamentals from the hub and report each failure plainly

A Tauri command, `hub_company_fundamentals(listing)`, calls `GET <address>/v1/listings/{listing}/fundamentals/company`
with the session's token (signed in) or the pasted token (signed out) as a Bearer header (REQ-FUND-VIEW-014). It returns the hub's answer, typed as REQ-SCR-009 fixes it:
- `listing_id`;
- `as_of`;
- `companies[]`, each with `basis`, `company_name`, `face_value`, `current_price` and `market_cap`;
- `financials`, grouped by basis and then by statement, with each entry's `item`, `period_end`, `value` and `unit`.

`{listing}` is the screener row's ticker in `EXCHANGE:SYMBOL` form (`NSE:POLYCAB`, `BSE:506906`).

An answer is kept in memory for 30 minutes per listing. The hub refreshes weekly, so a page opened again
within 30 minutes does not call the hub. [needs review: 30 minutes]

The command maps each failure to one of these outcomes, never to an empty page:

| Hub answer | Outcome shown |
|---|---|
| no hub address set (desktop) | `not_configured` |
| not signed in and no pasted token; or the hub ended the session (desktop: the app signs out, REQ-HSI-007); browser version: the web server answers 401 (no session) | `signed_out` |
| 401 to the pasted token (missing, invalid, expired or revoked) | `token_rejected` |
| 404 `not_found` (also what a signed-in user who is not the hub's owner gets: the hub does not tell them apart) | `no_data` ("No fundamentals stored for this company yet.") |
| 404 `market_not_enabled` | `market_not_enabled` |
| other status, timeout, unreadable body | `unavailable`, with the hub's `ref` when it gives one |

implementations:
  - src-tauri/src/hub.rs:fetch
  - src-tauri/src/hub.rs:failure_of
  - src-tauri/src/hub.rs:company
  - src-tauri/src/hub.rs:HubFundamentals
  - src-tauri/src/hub.rs:HubFailure
  - src-tauri/src/hub.rs:hub_company_fundamentals

verifies:
  - src-tauri/src/hub.rs:reads_the_company_with_the_token
  - src-tauri/src/hub.rs:each_failure_has_its_outcome
  - src-tauri/src/hub.rs:a_fresh_answer_is_reused

## Acceptance
<!-- id: REQ-FUND-VIEW-002.A1 -->
- Against a stub hub serving the POLYCAB answer of REQ-SCR-009.A1, the command returns `results_annual`/`sales` 2026-03-31 = 28883.79 and `market`/`year_end_price` 2026-03-31 = 6843.5. The stub saw `Authorization: Bearer <token>` on the path `/v1/listings/NSE:POLYCAB/fundamentals/company`.
<!-- id: REQ-FUND-VIEW-002.A2 -->
- Each row of the outcome table, played by the stub, yields its outcome. For example, a 404 with code `not_found` yields `no_data`, and a 404 with code `market_not_enabled` yields `market_not_enabled`.
<!-- id: REQ-FUND-VIEW-002.A3 -->
- Two calls for the same listing within 30 minutes make one hub request. A call after 30 minutes makes a new one.
<!-- id: REQ-FUND-VIEW-002.A4 -->
- A `null` company value (for example `market_cap`) arrives as `null`, never as 0.

<!-- id: REQ-FUND-VIEW-003 -->
## Clicking a stock's name in the Screener's India market MUST open its company page in a tab of its own

In the Stock Screener table, when the market is India (REQ-SCREEN-MKT-001), a stock's **name text** opens its
company page. It is styled as a link: underlined on hover, with a pointer cursor. A click anywhere else on the row
keeps today's behaviour, switching the chart to that symbol. In USA and the other markets the name is plain text,
as it is today.

The page opens in a new tab of the window's tab strip, placed right after the tab the click came from, and that tab
becomes the active one. The chart tab the click came from is not changed: same symbol, interval, drawings and
indicators, its bars not reloaded. A company already open in a tab of this window is not opened twice: its tab
becomes the active one. Another company opens another tab.

The page states the loading and failure outcomes of REQ-FUND-VIEW-002 in place, never as a blank page.

implementations:
  - src/window/screener/ScreenerTable.tsx:ScreenerTable
  - src/window/screener/ScreenerPanel.tsx:ScreenerPanel
  - src/data/company-page.ts:openCompanyPage
  - src/window/shell/app-tabs.ts:createAppTabs
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/App.tsx:App
  - src/window/shell/tabs.ts:CompanyTabLink
  - src/data/company-page.ts:bindCompanyTabs
  - src/data/company-page.ts:nameOpensCompany
  - src/data/company-page.ts:failureNote
  - src/data/company-page.ts:companyHeaderName
  - src/window/shell/TabPanel.tsx:TabPanel
  - src/window/shell/tabs.ts:companyTabLabel

verifies:
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView003A1
  - src/data/__tests__/company-page.test.ts:reqFundView003A2
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView003A3
  - src/data/__tests__/company-page.test.ts:reqFundView003A4
  - src/data/__tests__/company-page.test.ts:reqFundView003A5
  - src/data/__tests__/company-page.test.ts:reqFundView003A6
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView003A6

## Acceptance
<!-- id: REQ-FUND-VIEW-003.A1 -->
- With the Screener on India, clicking "Polycab India Ltd" opens a new tab "POLYCAB" right after the current tab, showing Polycab's company page. Clicking the same row's price cell switches the chart to NSE:POLYCAB and opens no tab.
<!-- id: REQ-FUND-VIEW-003.A2 -->
- With the Screener on USA, a row's name is not a link, and clicking it switches the chart as before.
<!-- id: REQ-FUND-VIEW-003.A3 -->
- After opening Polycab's tab, the tab the click came from still shows the same symbol, interval, drawings and indicators, with no reload of its bars. Clicking "Polycab India Ltd" again switches to the existing POLYCAB tab: the window has one POLYCAB tab. Clicking another India name opens a second company tab.
<!-- id: REQ-FUND-VIEW-003.A4 -->
- Each outcome of REQ-FUND-VIEW-002 shows its own message in the page:
  - `not_configured` says to set the hub in Settings, with a button that opens that section;
  - `signed_out` says to sign in to the market data hub, with a Sign in button (REQ-FUND-VIEW-014);
  - `token_rejected` says the hub refused the token;
  - `no_data` says no fundamentals are stored yet;
  - `market_not_enabled` says fundamentals are for Indian companies only;
  - `unavailable` shows the hub's reference.
<!-- id: REQ-FUND-VIEW-003.A5 -->
- While the data loads, the page shows its header with the name from the screener row and a loading state in each section.
<!-- id: REQ-FUND-VIEW-003.A6 -->
- The page has no "← Chart" link and Esc does not close it: the tab closes like any tab (REQ-FUND-VIEW-013).

<!-- id: REQ-FUND-VIEW-004 -->
## The header and Summary MUST show the company's profile and key figures

**Header.** It shows:
- the source badge "From your database";
- the company name;
- the current price, in ₹ with 2 decimals;
- the line `<EXCHANGE>: <code> · Face value ₹ <face value>`;
- the hub data's age: "Data as of dd/mm/yyyy", taken from `as_of`.

**Section tabs.** Summary, Chart, Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios. They scroll the page
to their section. The tab of the section in view is highlighted.

**Summary tiles**, from the shown basis (REQ-FUND-VIEW-009), in the design's order:

| Tile | Value |
|---|---|
| Market Cap | `market_cap`, ₹ crore |
| Current Price | `current_price`, ₹ |
| Face Value | `face_value`, ₹ |
| Stock P/E | Market Cap ÷ Net Profit (TTM); "—" when the TTM profit is ≤ 0 or missing |
| Net Profit (TTM) | REQ-FUND-VIEW-005 |
| Net Worth (<latest year>) | Equity Capital + Reserves of the latest balance sheet year |
| Borrowings (<latest year>) | `borrowings` of that year |
| Cash & Bank (<latest year>) | `cash_and_bank` of that year |

Money in crore is written `₹ 10.02 Cr`, with 2 decimals; a negative value is written `₹ -0.29 Cr`. A missing value
is "—", never 0.

implementations:
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/data/company-fundamentals.ts:summaryFigures
  - src/data/company-page.ts:croreText

verifies:
  - src/data/__tests__/company-fundamentals.test.ts:match the design's sample
  - src/data/__tests__/company-fundamentals.test.ts:keeps a missing value missing

## Acceptance
<!-- id: REQ-FUND-VIEW-004.A1 -->
- For the design's sample (BSE:506906, Saptak Chem & Business Ltd), the tiles read:
  - Market Cap ₹ 10.02 Cr, Current Price ₹ 32.62, Face Value ₹ 10.00;
  - Stock P/E "—", Net Profit (TTM) ₹ -0.29 Cr;
  - Net Worth (Mar 2026) ₹ -1.51 Cr, Borrowings (Mar 2026) ₹ 2.65 Cr, Cash & Bank (Mar 2026) ₹ 0.25 Cr.
<!-- id: REQ-FUND-VIEW-004.A2 -->
- For POLYCAB, Stock P/E is 107682.31 ÷ its TTM net profit, shown with 1 decimal.
<!-- id: REQ-FUND-VIEW-004.A3 -->
- A company whose `market_cap` is `null` shows Market Cap "—" and Stock P/E "—". No tile shows 0 for a missing value.
<!-- id: REQ-FUND-VIEW-004.A4 -->
- Clicking the Balance Sheet tab scrolls the Balance Sheet section to the top of the page. Scrolling by hand to Cash Flow highlights the Cash Flow tab.

<!-- id: REQ-FUND-VIEW-005 -->
## Derived lines MUST be computed from the raw values by fixed rules

A pure module computes every derived line from the hub's raw rows. A derived value whose inputs are missing is
missing ("—"). A ratio whose divisor is 0 or missing is missing.

**Profit & Loss (annual, `results_annual`).**
- Expenses = `raw_material_cost` + `power_and_fuel` + `other_mfr_exp` + `employee_cost` + `selling_and_admin` +
  `other_expenses` − `change_in_inventory`.
- Operating Profit = Sales − Expenses.
- OPM % = Operating Profit ÷ Sales, missing when Sales is 0 or below.
- Tax % = `tax` ÷ `profit_before_tax`.
- Dividend Payout % = `dividend_amount` ÷ `net_profit`.

Shown items: Sales, Expenses, Operating Profit, OPM %, Other Income, Interest, Depreciation, Profit before tax,
Tax %, Net Profit and Dividend Payout %.

Checked on real data (2026-12-25): for 20 MICRONS LTD, FY26's Operating Profit by this rule (122.51) equals the sum of its four reported
quarters (122.53), and Sales (953.83) the sum of the quarters' sales (953.82).

**TTM column.** Each of Sales, Expenses, Operating Profit, Other Income, Interest, Depreciation, Profit before tax,
Tax and Net Profit is the sum of the last 4 quarters of `results_quarterly`. OPM % and Tax % are recomputed from
those sums. There is no TTM value when fewer than 4 consecutive quarters are stored.

**Quarters (`results_quarterly`).** The quarters carry `expenses` and `operating_profit` themselves, and those are
shown as stored. OPM % and Tax % are computed as above.

**Balance sheet.**
- Equity Capital = `equity_share_capital`.
- Fixed Assets = `net_block`.
- CWIP = `capital_work_in_progress`.
- The other items are shown as stored.

**Ratios.** For each year:
- Debtor Days = `receivables` ÷ Sales × 365.
- Inventory Days = `inventory` ÷ Sales × 365.
- Both are missing when Sales is 0 or below.
- Receivables, Inventory, Cash & Bank and the year-end price are shown as stored.

implementations:
  - src/data/company-fundamentals.ts:pivotStatement
  - src/data/company-fundamentals.ts:annualResults
  - src/data/company-fundamentals.ts:quarterlyResults
  - src/data/company-fundamentals.ts:ttm
  - src/data/company-fundamentals.ts:balanceSheet
  - src/data/company-fundamentals.ts:cashFlow
  - src/data/company-fundamentals.ts:ratios

verifies:
  - src/data/__tests__/company-fundamentals.test.ts:A1: the Mar 2018 line and the TTM column
  - src/data/__tests__/company-fundamentals.test.ts:A3: fewer than 4 quarters stored gives no TTM

## Acceptance
<!-- id: REQ-FUND-VIEW-005.A1 -->
- For the design's sample:
  - the Mar 2018 annual line gives Sales 1.33, Expenses 1.22, Operating Profit 0.11 and OPM % 8%;
  - the TTM column gives Net Profit -0.29 and OPM % "—" (Sales 0.00), and Mar 2026 gives OPM % "—" (Sales -0.06);
  - Net Worth for Mar 2026 is 1.07 + (-2.58) = -1.51.
<!-- id: REQ-FUND-VIEW-005.A2 -->
- A year with no `dividend_amount` row shows Dividend Payout % as "—", not 0%. The same applies to any missing input.
<!-- id: REQ-FUND-VIEW-005.A3 -->
- With 3 quarters stored, the TTM column shows "—" in every row.
<!-- id: REQ-FUND-VIEW-005.A4 -->
- For POLYCAB, the computed Operating Profit for every stored year equals Sales − Expenses, to the second decimal.

<!-- id: REQ-FUND-VIEW-006 -->
## The statement tables MUST show the stored periods, oldest first, in ₹ crore

Five tables:
- **Quarterly Results**, up to 10 quarters;
- **Profit & Loss**, up to 10 years plus TTM;
- **Balance Sheet**, up to 10 years;
- **Cash Flows**: Cash from Operating, Investing and Financing Activity, and Net Cash Flow, up to 10 years;
- **Ratios**, up to 10 years.

Each table:
- has its period columns, oldest on the start side, headed "Mon yyyy" (Mar 2026, Sep 2026);
- shows "Figures in ₹ crore" for its money rows;
- shows values with 2 decimals and percentages as whole numbers;
- shows negative values in the down colour;
- keeps the row labels fixed while the periods scroll sideways.

The columns are a fixed window: the 10 quarters, or the 10 years, that end with the latest period the shown basis
has in that statement, each 3 or 12 months before the next. A period without a value for an item shows "—".

implementations:
  - src/window/company/StatementTable.tsx:StatementTable
  - src/window/company/CompanyPage.tsx:CompanyPage

## Acceptance
<!-- id: REQ-FUND-VIEW-006.A1 -->
- For the design's sample, the Quarterly Results columns run Jun 2024 … Sep 2026. Jun 2024 to Dec 2024 read "—" in every row.
<!-- id: REQ-FUND-VIEW-006.A2 -->
- For POLYCAB, the Profit & Loss columns run Mar 2017 … Mar 2026 then TTM, and Sales for Mar 2026 reads 28,883.79.
<!-- id: REQ-FUND-VIEW-006.A3 -->
- At a 900 px wide chart pane, each table scrolls sideways with its label column fixed. The page itself never scrolls sideways.

<!-- id: REQ-FUND-VIEW-007 -->
## The price chart MUST show the year-end prices and the current price

The Chart section, headed "Price", shows a line chart captioned "Year-end price, <first> to <last>, and the
current price (₹)". It has:
- one labelled point per `market`/`year_end_price` period, with "Mon yyyy" under it;
- a last point, "Now", for `current_price`;
- a value axis from 0, with grid lines.

It uses the app's theme colours in light and dark themes. A year without a stored price has no point.

implementations:
  - src/window/company/PriceHistoryChart.tsx:PriceHistoryChart

## Acceptance
<!-- id: REQ-FUND-VIEW-007.A1 -->
- For the design's sample, the chart has 9 year points, Mar 2018 (14.87) … Mar 2026 (44.03), and a "Now" point of 32.62.
<!-- id: REQ-FUND-VIEW-007.A2 -->
- A company with no year-end prices shows only the "Now" point, and the caption has no year range.

<!-- id: REQ-FUND-VIEW-008 -->
## The header buttons MUST add the stock to the watchlist, open its chart and export the page to Excel

- **Add to watchlist** adds the listing (`EXCHANGE:SYMBOL`) to the active watchlist, through the watchlist store's
  `addSymbols`. When the listing is already there, the button reads "In watchlist" and is disabled.
- **Open chart** switches to the chart tab the page was opened from and shows the listing there, at that chart's
  interval. When that tab is gone, the window's first chart tab is used. The company tab stays open.
- **Export to Excel** saves an `.xlsx` workbook named `<code> fundamentals.xlsx` through the app's save flow
  (`saveFile`). It has one sheet per section: Summary, Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios.
  Each sheet holds the values the page shows for the shown basis, the derived lines included, as numbers (not
  text), with "—" left as empty cells.

implementations:
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/data/company-export.ts:companyWorkbook
  - src/data/save-file.ts:saveFile
  - src/data/watchlist-store.ts:addSymbols
  - src/window/shell/app-tabs.ts:createAppTabs
  - src/App.tsx:App

verifies:
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView008A2

## Acceptance
<!-- id: REQ-FUND-VIEW-008.A1 -->
- Add to watchlist on NSE:POLYCAB adds one row to the active watchlist. Clicking again is not possible: the button reads "In watchlist".
<!-- id: REQ-FUND-VIEW-008.A2 -->
- Open chart on BSE:506906's tab, opened from a chart tab on 1W, makes that chart tab active showing BSE:506906 on 1W; the BSE:506906 tab is still in the strip.
<!-- id: REQ-FUND-VIEW-008.A3 -->
- The exported workbook for the design's sample has 6 sheets. Its Profit & Loss sheet has Sales for Mar 2018 as the number 1.33, and an empty cell where the page shows "—".

<!-- id: REQ-FUND-VIEW-009 -->
## The page MUST switch between consolidated and standalone figures when both are stored

The hub can store a company on two bases. The page opens on **consolidated** when the hub has it, and otherwise on
standalone.

When both bases are stored, each statement section's caption reads "Consolidated Figures in Rs. Crores / View
Standalone", and the link switches the whole page to the other basis: tiles, tables, chart and export. The caption
then reads "Standalone Figures in Rs. Crores / View Consolidated". With only one basis stored, the caption names it
and has no link.

The choice holds while the page is open and resets when another company is opened.

implementations:
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/data/company-fundamentals.ts:defaultBasis
  - src/data/company-fundamentals.ts:storedBases

## Acceptance
<!-- id: REQ-FUND-VIEW-009.A1 -->
- A company with both bases opens on consolidated. "View Standalone" changes the tiles and every table to the standalone values.
<!-- id: REQ-FUND-VIEW-009.A2 -->
- A company stored only as standalone opens on standalone, and its captions show no switch link.

<!-- id: REQ-FUND-VIEW-010 -->
## The page's text MUST be translated, with values and dates formatted by the app's rules

Every interface text of the page goes through the i18n catalog and is added to each shipped dictionary. That covers
labels, tab names, row names, messages, captions and buttons.

These are data and are shown in `data-no-translate` elements:
- the company name;
- the exchange code;
- tickers.

Numbers go through `src/i18n/format.ts`. Full dates are dd/mm/yyyy. Period headings ("Mar 2026") are formatted
month-and-year dates. Values sit in `ot-value` elements, so right-to-left languages keep them whole. The layout uses
start and end rather than left and right.

implementations:
  - src/i18n/catalog.json
  - src/window/company/CompanyPage.tsx:CompanyPage

## Acceptance
<!-- id: REQ-FUND-VIEW-010.A1 -->
- `npm run i18n:extract` lists the page's texts. In the pseudo-language en-XA, the i18n walk reports no English left on the company page.
<!-- id: REQ-FUND-VIEW-010.A2 -->
- In en-XB (right to left), the period columns run from the right, the label column is on the right, and no value is split.

<!-- id: REQ-FUND-VIEW-011 -->
## The main menu's Markets MUST list each market's companies with stored fundamentals and open a company's page

The main menu has a **Markets** row, in the desktop app and in the browser version (REQ-FUND-VIEW-014). It opens the Markets dialog:
- tabs of the markets, today **India** only: the one market the hub stores fundamentals for;
- a search box that filters the list by name or symbol, every word, in any case;
- the count of companies shown;
- one row per company the hub lists (market-data-hub REQ-SCR-012, `GET /v1/fundamentals/companies`), by name, each
  with its `EXCHANGE:SYMBOL` and its market cap.

Clicking a company closes the dialog and opens its company page (REQ-FUND-VIEW-003) for that listing. The list is
read when the dialog opens. A failure says why in the list, the outcomes of REQ-FUND-VIEW-002:
- `not_configured` and `token_rejected` offer a button that opens Settings > Market data hub;
- `signed_out` offers Sign in;
- `no_data` reads "No companies with stored fundamentals.";
- `unavailable` shows the hub's detail.

implementations:
  - src/window/shell/MainMenu.tsx:MainMenu
  - src/window/company/sign-in.ts:sessionAccount
  - src/window/company/sign-in.ts:signIn
  - src/window/shell/TabPanelActions.tsx:TabPanelActions
  - src/window/markets/MarketsDialog.tsx:MarketsDialog
  - src/data/markets.ts:filterCompanies
  - src/data/markets.ts:openMarkets
  - src-tauri/src/hub.rs:fetch_companies
  - src-tauri/src/hub.rs:hub_fundamentals_companies
  - src/App.tsx:App

verifies:
  - src-tauri/src/hub.rs:lists_the_companies
  - src/data/__tests__/markets.test.ts:matches the name or the symbol, every word, any case

## Acceptance
<!-- id: REQ-FUND-VIEW-011.A1 -->
- Against a hub listing `BSE:ADVPETR-B` and `NSE:POLYCAB`, Markets › India shows "2 companies", ADVANCE PETROCHEMICALS LTD first. Clicking POLYCAB INDIA LTD closes the dialog and opens NSE:POLYCAB's company page in its own tab (REQ-FUND-VIEW-003, REQ-FUND-VIEW-013).
<!-- id: REQ-FUND-VIEW-011.A2 -->
- Typing "poly" leaves POLYCAB INDIA LTD only, and so does "india ltd". Typing "advpetr" leaves ADVANCE PETROCHEMICALS LTD only, and "zzz" reads "Nothing matches this search".
<!-- id: REQ-FUND-VIEW-011.A3 -->
- With no hub token set, the list reads the setup message with an Open Settings button. A hub that answers `404 not_found` (a non-owner token) gives "No companies with stored fundamentals."


<!-- id: REQ-FUND-VIEW-012 -->
## The company page and the Markets list MUST show the exchanges the company is listed on

The hub fetches a company listed on both NSE and BSE once, from NSE, but reports every Indian exchange it is listed on (market-data-hub REQ-SCR-013, `exchanges`, NSE first). The owner wants a company listed on both exchanges to be visible as such (owner request, 2026-12-25).

- **Company page header:** after the `<EXCHANGE>: <code>` line, one badge per exchange in `exchanges`, in the hub's order: `NSE`, `BSE`.
- **Markets list:** each company's row shows the same badges after its `EXCHANGE:SYMBOL`.

The badges are data, shown as the hub gives them and not translated. A hub answer without `exchanges` (a hub older than REQ-SCR-013), or with an empty list, shows no badges and is not a failure. Only `NSE` and `BSE` are shown, NSE first, each once.

implementations:
  - src-tauri/src/hub.rs:HubFundamentals
  - src-tauri/src/hub.rs:HubListedCompany
  - src/data/company-page.ts:exchangeBadges
  - src/window/company/ExchangeBadges.tsx:ExchangeBadges
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/window/markets/MarketsDialog.tsx:MarketsDialog

verifies:
  - src-tauri/src/hub.rs:reads_the_exchanges
  - src/data/__tests__/company-page.test.ts:showsNseThenBseEachOnce

## Acceptance
<!-- id: REQ-FUND-VIEW-012.A1 -->
- For a hub answer with `"exchanges": ["NSE", "BSE"]`, NSE:POLYCAB's company page header shows the badges `NSE` and `BSE`, in that order.
<!-- id: REQ-FUND-VIEW-012.A2 -->
- In Markets › India, the `BSE:ADVPETR-B` row shows one badge, `BSE`, and the `NSE:POLYCAB` row shows `NSE` and `BSE`.
<!-- id: REQ-FUND-VIEW-012.A3 -->
- A hub answer with no `exchanges` field is read without error, and the page and the rows show no badges.
<!-- id: REQ-FUND-VIEW-012.A4 -->
- `["BSE", "NSE"]` is shown as `NSE`, `BSE`. Any other entry, and a repeat, is not shown.

<!-- id: REQ-FUND-VIEW-013 -->
## A company tab MUST read its ticker and behave as a tab of the window

A company tab sits in the window's tab strip with the chart tabs:
- **Label.** The listing's ticker (`POLYCAB`, `506906`), with the company's name as its tooltip. The tab has no chart:
  the header toolbar, drawing toolbar and bottom bar of a chart are not shown for it.
- **Panels.** It opens with the screener and right rail of the tab it was opened from, so the next company is one
  click away. Each tab keeps its own panels after that, as chart tabs do.
- **Close and reopen.** It closes like any tab (its ×, the tab menu, the close-tab hotkey) and comes back with
  "Reopen closed tab".
- **Restore.** The window's company tabs are saved with its tabs and come back when the app starts, in their place,
  each reading its company again from the hub (the 30-minute cache of REQ-FUND-VIEW-002 applies).
- **Not a chart.** A company tab is not duplicated and not moved to another window. [needs review: moving it to
  another window could come later] It is never the window's only chart: closing the last chart tab of a window that
  still has company tabs opens a new chart tab, as for an editor tab.

implementations:
  - src/window/shell/tabs.ts:loadTabs
  - src/window/shell/tabs.ts:saveTabs
  - src/window/shell/app-tabs.ts:createAppTabs
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/App.tsx:App
  - src/window/shell/tabs.ts:migrateTab
  - src/window/shell/tabs.ts:reviveCompanyLink
  - src/window/shell/tabs.ts:companyTabLabel
  - src/window/shell/tabs.ts:isChartTab
  - src/window/shell/tabs.ts:tabTitle
  - src/window/shell/TabPanel.tsx:TabPanel

verifies:
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView013A1
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView013A2
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView013A3
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView013A4
  - src/window/shell/__tests__/company-tabs.test.ts:reqFundView013A5

## Acceptance
<!-- id: REQ-FUND-VIEW-013.A1 -->
- NSE:POLYCAB's tab reads "POLYCAB" and its tooltip "POLYCAB INDIA LTD". The tab shows no chart toolbars.
<!-- id: REQ-FUND-VIEW-013.A2 -->
- Opened from a chart tab with the screener open on India, the POLYCAB tab shows the same screener. Closing the screener in the POLYCAB tab leaves it open in the chart tab.
<!-- id: REQ-FUND-VIEW-013.A3 -->
- Closing the POLYCAB tab and choosing "Reopen closed tab" brings it back in the same place, showing Polycab.
<!-- id: REQ-FUND-VIEW-013.A4 -->
- With tabs [chart, POLYCAB, 506906] open, restarting the app shows the same three tabs in that order, and the active one is the same.
<!-- id: REQ-FUND-VIEW-013.A5 -->
- The tab menu of a company tab offers no Duplicate and no Move to new window, and dragging it out of the strip does not open a window.

<!-- id: REQ-FUND-VIEW-014 -->
## The company page and the Markets list MUST read the hub with the hub sign-in, in the desktop app and the browser version

Owner decision (27/12/2026): when signed in, the session's token replaces the pasted Settings token; the pasted token
is used only while signed out.

**Desktop.** `hub_company_fundamentals` and `hub_fundamentals_companies` send their request through the hub session
(`hub_session::send`): signed in to the hub at Settings' address, the session's access token (refreshed when due, one
retry after a 401); signed out, the pasted token; neither, no request and the outcome `signed_out`. A session the hub
ended is `signed_out` (the app is signed out, REQ-HSI-007), never a fall back to the pasted token (REQ-HSI-008.A4).

**Browser version.** The page reads `GET /hub/v1/listings/{listing}/fundamentals/company` and
`GET /hub/v1/fundamentals/companies` on its own web server, with no `Authorization` header. The web server's hub relay
(REQ-HSI-009) sends them to the hub with the visitor's session token and passes the hub's status and body back
unchanged, a 404 included, so the owner-only semantics of REQ-SCR-009/012 hold: a visitor who is not the owner gets
the hub's 404 `not_found`. The relay never uses the web server's own hub token (`OPENTRADER_HUB_TOKEN`) for these
paths: the data is for the owner's personal use. The page maps the answer to the outcomes of REQ-FUND-VIEW-002 itself
(401 → `signed_out`, the relay's 502 `unreachable` → `unavailable` "hub not reachable") and keeps a company's answer
30 minutes per signed-in account.

**Both.** Signing in, out or into another account reads an open company page and the Markets list again. Markets is
in the main menu of both builds, and a stock's name in the Screener's India market opens the company page in both.

**Clear states:**

| State | Outcome | Page shows |
|---|---|---|
| not signed in (no pasted token on the desktop) | `signed_out` | "Sign in to your market data hub to see company fundamentals." + Sign in |
| signed in, not the hub's owner, or no rows for the company | `no_data` | "No fundamentals stored for this company yet." |
| a non-Indian listing | `market_not_enabled` | "Company fundamentals are for Indian companies only." |
| hub down | `unavailable` | the hub-unavailable text with "hub not reachable" |

implementations:
  - src-tauri/src/hub.rs:get_text
  - src-tauri/src/hub.rs:configured
  - src-tauri/src/hub.rs:hub_company_fundamentals
  - src-tauri/src/hub.rs:hub_fundamentals_companies
  - src/data/hub/fundamentals.ts:companyFundamentals
  - src/data/hub/fundamentals.ts:fundamentalsCompanies
  - src/data/hub/fundamentals.ts:failureOf
  - src/data/company-page.ts:failureNote
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/window/markets/MarketsDialog.tsx:MarketsDialog
  - src/window/shell/MainMenu.tsx:MainMenu
  - src/window/company/sign-in.ts:sessionAccount
  - src/window/company/sign-in.ts:signIn
  - src-tauri/crates/server/src/hub_auth.rs:proxy

verifies:
  - src-tauri/src/hub_session.rs:the_session_token_reads_the_fundamentals
  - src-tauri/src/hub.rs:signed_out_without_a_session_or_a_token
  - src/data/hub/__tests__/fundamentals.test.ts:reqFundView014A3
  - src/data/hub/__tests__/fundamentals.test.ts:reqFundView014A1
  - src/data/__tests__/company-page.test.ts:reqFundView014A2
  - src-tauri/crates/server/src/hub_auth.rs:fundamentals_reach_the_hub_with_the_visitors_token

## Acceptance
<!-- id: REQ-FUND-VIEW-014.A1 -->
- Desktop, signed in with a pasted token also saved: the request for `NSE:ABB` carries the session's access token, not the pasted one. Signed out with the pasted token: it carries the pasted one.
<!-- id: REQ-FUND-VIEW-014.A2 -->
- Desktop, address set but signed out with no pasted token: the page shows the `signed_out` message with a Sign in button, and no request is made. With no address: `not_configured`.
<!-- id: REQ-FUND-VIEW-014.A3 -->
- Browser version: the page asks `/hub/v1/listings/NSE%3AABB/fundamentals/company` with no `Authorization` header; a 404 `not_found` yields `no_data`, a 404 `market_not_enabled` yields `market_not_enabled`, a 401 `missing_session` yields `signed_out` and the relay's 502 yields `unavailable` "hub not reachable".
<!-- id: REQ-FUND-VIEW-014.A4 -->
- The web server relays both fundamentals paths with the visitor's session token, passes a 404 `not_found` body through unchanged, and answers 401 without sending anything to the hub when there is no session; its own hub token is never sent for them.
<!-- id: REQ-FUND-VIEW-014.A5 -->
- Against a local hub seeded with real companies, the owner, signed in, opens NSE:ABB from Markets and from the Screener's India row in both builds, and Summary, Profit & Loss, Balance Sheet and Quarters show the hub's values; the Consolidated / Standalone switch changes them. A signed-in user who is not the owner sees the `no_data` state.
