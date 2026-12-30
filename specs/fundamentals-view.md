---
id: FUND-DOC
title: Company fundamentals page (from the owner's market-data hub)
owner: "@selvakumar"
priority: medium
design: specs/fundamentals-view.design.md
---

<!-- id: FUND-DOC -->
# Company fundamentals page

A full-width **Company** page for an Indian stock, built to the owner's design "Company fundamentals" (snapshot: `specs/fundamentals-view.design.html`, a 1440 px artboard). From top to bottom it has:

- a top bar;
- the company header with three actions;
- a section nav;
- the Summary values;
- the Price chart;
- Quarterly Results;
- Profit & Loss;
- Balance Sheet;
- Cash Flows;
- Ratios.

Its data is the company's **raw fundamentals** from the owner's market-data hub (`market-data-hub` REQ-SCR-001, served to the owner's token only by REQ-SCR-009 at `GET /v1/listings/{listing}/fundamentals/company`). The data is:

- the company row: name, face value, current price and market cap in ₹ crore;
- line items by statement and period;
- year-end prices.

The page computes every derived line itself (Operating Profit, OPM %, Tax %, TTM, P/E, Net Worth, Debtor Days) from those raw values, by the formulas below.

Purpose: the owner's request of 2026-12-25 to see their stored fundamentals as this designed page inside OpenTrader.

Visual tokens (from the design):

| Element | Value |
|---|---|
| page background | `#0f0f0f` |
| top bar | `#1a1b1e` |
| cards | `#131416` |
| borders | `#222429` |
| text | `#d1d4dc` |
| muted text | `#9096a1` |
| links and the chart line | `#7aa7ff` |
| primary button | `#2962ff` |

The content column is 1240 px at most, the font is the app's UI font, and numbers use tabular figures. Where the app's own theme tokens already match these, the page uses the app's tokens.

Non-goals:

- Shareholding, peers, pros and cons, and documents. They are not in the data.
- Valuation models or the source workbook's analysis sheets. They are not stored.
- US or other non-Indian symbols.
- Naming the hub's upstream data provider anywhere in code, texts or docs (AGENTS.md).

<!-- id: REQ-FUND-001 -->
## The Company page MUST open full-width for an Indian symbol and return to the chart

A **Company** command opens the page for the active chart's symbol when it is an NSE or BSE stock (`NSE:…` or `BSE:…`). The command is in the main menu, the chart's symbol menu and the Stock panel header. The page replaces the chart area at full width.

Its top bar has:

- **← Chart**, which returns to the charts exactly as they were;
- the label "Company";
- the ticker (for example `BSE:506906`);
- a badge reading "From your database" at the end.

For any other symbol, the command says, once, that company pages are available for Indian stocks only, and sends no request. Changing the active chart's symbol while the page is open shows the new company, with nothing of the previous one left on screen.

implementations:
  - src/window/company/CompanyPage.tsx:CompanyPage
  - src/data/company-store.ts:companyStore
  - src/data/company-store.ts:isIndianSymbol
  - src/data/company-store.ts:openCompany
  - src/data/company-store.ts:closeCompany
  - src/data/company-store.ts:followSymbol
  - src/data/company-store.ts:connectCompanyCommand
  - src/window/company/types.ts:parseCompany
  - src/window/company/CompanyArea.tsx:CompanyArea
  - src/window/chart/view/menus.tsx:companyRow
  - src/window/header/ProfileMenu.tsx:rows
  - src/window/header/ProfileMenu.tsx:ProfileMenu
  - src/window/right-rail/stock/StockHeader.tsx:StockHeader

verifies:
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund001A1
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund001A2
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund001A3

## Acceptance
<!-- id: REQ-FUND-001.A1 -->
- With `BSE:506906` on the active chart, the command opens the page with the top bar showing "Company", `BSE:506906` and "From your database". **← Chart** restores the previous layout.
<!-- id: REQ-FUND-001.A2 -->
- With `US:NVDA` active, the command shows the "Indian stocks only" message and the stub hub receives no request.
<!-- id: REQ-FUND-001.A3 -->
- Switching the chart from `NSE:POLYCAB` to `BSE:506906` while the page is open shows Saptak's name and figures, and no POLYCAB value remains.

<!-- id: REQ-FUND-002 -->
## The hub connection MUST be set in Settings, with the token kept out of the page

**Settings › Company data** holds the hub's base URL and an API token. The token is stored in the OS keychain, as the proxy password is (`src-tauri/src/network.rs`), never in `kv` storage or the webview. The Rust side makes the requests:

1. it resolves the symbol to the hub's listing (`GET /v1/instruments`);
2. it fetches the company (`GET /v1/listings/{listing}/fundamentals/company`).

A **Test** button checks the connection with one request. Failures are reported plainly:

- "not set up": no URL or token;
- "the token was refused": 401;
- "no company data for this stock": 404;
- "the hub is unreachable".

There are no retry loops.

implementations:
  - src-tauri/src/company_data.rs:fetch_company
  - src-tauri/src/company_data.rs:fetch_company_from
  - src-tauri/src/company_data.rs:hub_get
  - src-tauri/src/company_data.rs:pick_listing
  - src-tauri/src/company_data.rs:HubError
  - src-tauri/src/company_data.rs:get_company_data_settings
  - src-tauri/src/company_data.rs:set_company_data_settings
  - src-tauri/src/company_data.rs:test_company_data
  - src-tauri/src/company_data.rs:reset_company_data
  - src-tauri/src/company_data.rs:CompanyDataSettings
  - src-tauri/src/company_data.rs:Keychain
  - src-tauri/src/company_data.rs:save
  - src-tauri/src/company_data.rs:connection
  - src-tauri/src/company_data.rs:test_from
  - src/window/header/app-settings/io.ts:loadCompanyData
  - src/window/header/app-settings/io.ts:saveCompanyData
  - src/window/header/app-settings/io.ts:testCompanyData
  - src/window/header/app-settings/CompanyDataTab.tsx:CompanyDataSettings
  - src/window/header/app-settings/company-data-form.ts:createCompanyDataForm
  - src/window/header/app-settings/io.ts:hubErrorMessage
  - src/window/company/company-data.ts:fetchCompanyData
  - src/window/company/company-data.ts:companyDataNotice
  - src/window/company/CompanyDataNotice.tsx:CompanyDataNotice

verifies:
  - src-tauri/src/company_data.rs:req_fund_002_a1_token_not_in_file_or_dto
  - src-tauri/src/company_data.rs:req_fund_002_a2_401
  - src-tauri/src/company_data.rs:req_fund_002_a2_404
  - src-tauri/src/company_data.rs:req_fund_002_a2_closed_port
  - src-tauri/src/company_data.rs:req_fund_002_a3_not_set_up_no_request
  - src/window/header/app-settings/__tests__/company-data.test.ts:reqFund002A1
  - src/window/header/app-settings/__tests__/company-data.test.ts:reqFund002A2
  - src/window/header/app-settings/__tests__/company-data.test.ts:reqFund002A3

## Acceptance
<!-- id: REQ-FUND-002.A1 -->
- After saving a URL and token, the token is in the keychain. It is not in `kv` storage, the settings file, or any value returned to the webview.
<!-- id: REQ-FUND-002.A2 -->
- Against a stub hub, these show their messages with exactly one request each:
  - a 401 shows "the token was refused";
  - a 404 shows "no company data for this stock";
  - a closed port shows "the hub is unreachable".
<!-- id: REQ-FUND-002.A3 -->
- With no URL or token set, the page shows "not set up" with a link to Settings › Company data, and makes no request.

<!-- id: REQ-FUND-003 -->
## The header and Summary MUST show the company's key values

**Header.** It shows:

- the company name, as a 26 px heading;
- the current price (`₹ 32.62`) and, beside it in muted text, `BSE: 506906 · Face value ₹ 10.00`;
- at the end, three buttons: **Add to watchlist**, **Export to Excel**, and the primary **Open chart**.

**Section nav.** It lists Summary, Chart, Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios. Each entry scrolls to its section. The section in view is shown bold with a `#7aa7ff` underline.

**Summary.** A card of label and value pairs, in a grid of columns at least 240 px wide:

| Label | Value |
|---|---|
| Market Cap | `₹ x Cr` |
| Current Price | price |
| Face Value | face value |
| Stock P/E | market cap ÷ TTM net profit |
| Net Profit (TTM) | the sum of the latest four quarters' net profit |
| Net Worth (Mar 2026) | equity share capital + reserves, latest year |
| Borrowings (Mar 2026) | latest year |
| Cash & Bank (Mar 2026) | latest year |

The month and year in a label are the latest annual period's. Stock P/E shows "—" when TTM net profit is zero or negative. Any value whose inputs are missing shows "—", never 0.

implementations:
  - src/window/company/CompanyHeader.tsx:CompanyHeader
  - src/window/company/SummaryCard.tsx:SummaryCard
  - src/window/company/derive.ts:summaryValues
  - src/window/company/SectionNav.tsx:SectionNav
  - src/window/company/derive.ts:summaryText
  - src/window/company/derive.ts:companyRow
  - src/window/company/derive.ts:openingBasis
  - src/window/company/derive.ts:ttmColumn
  - src/window/company/CompanyPage.tsx:CompanyPage

verifies:
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund003A1
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund003A2
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund003A3

## Acceptance
<!-- id: REQ-FUND-003.A1 -->
- For the Saptak fixture, the Summary shows:
  - Market Cap ₹ 10.02 Cr;
  - Current Price ₹ 32.62;
  - Face Value ₹ 10.00;
  - Stock P/E —;
  - Net Profit (TTM) ₹ -0.29 Cr;
  - Net Worth (Mar 2026) ₹ -1.51 Cr;
  - Borrowings (Mar 2026) ₹ 2.65 Cr;
  - Cash & Bank (Mar 2026) ₹ 0.25 Cr.
<!-- id: REQ-FUND-003.A2 -->
- For a fixture with market cap 1000 and TTM net profit 50, Stock P/E is 20.00.
<!-- id: REQ-FUND-003.A3 -->
- Scrolling the Balance Sheet into view marks "Balance Sheet" as the current nav entry.

<!-- id: REQ-FUND-004 -->
## The Price card MUST chart the year-end prices and the current price

The **Price** card is headed "Price", with the subtitle "Year-end price, {first} to {last}, and the current price (₹)". It draws a line chart in an SVG of the card's width:

- one point per stored year-end price, oldest first, labelled with its value and its month and year;
- a last point, "Now", at the current price;
- a value axis from 0, with a few round gridlines;
- an `aria-label` describing the series.

Years without a price are left out. A company with no year-end prices shows only the "Now" point.

implementations:
  - src/window/company/PriceCard.tsx:PriceCard
  - src/window/company/derive.ts:pricePoints
  - src/window/company/derive.ts:priceAxis

verifies:
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund004A1
  - src/window/company/__tests__/company-page.e2e.test.ts:reqFund004A2

## Acceptance
<!-- id: REQ-FUND-004.A1 -->
- For the Saptak fixture, the chart has 10 points: Mar 2018 14.87 … Mar 2026 44.03, then Now 32.62. The subtitle reads "Year-end price, Mar 2018 to Mar 2026, and the current price (₹)".
<!-- id: REQ-FUND-004.A2 -->
- No point is drawn for a year with no price. The first stored year, Mar 2017 for Saptak, has none.

<!-- id: REQ-FUND-005 -->
## The statement tables MUST show each period as a column, computed from the raw lines

Each table:

- has a "₹ crore" first column of row labels;
- has one column per period, oldest first, headed `Mon YYYY` through `src/i18n/format.ts`;
- scrolls sideways below 900 px.

A period with no value for any of the table's lines shows a muted "—" in every row. Inside a period that has values, a line with no value counts as 0 (the data leaves zero lines out), as the design shows for Saptak's 2018 Other Income and Interest. Totals rows (Operating Profit, Net Profit, Total Liabilities, Total Assets, Net Cash Flow) are bold. All money values have 2 decimals and percentages are whole.

- **Quarterly Results** has the latest 10 quarters and the rows Sales, Expenses, **Operating Profit**, OPM %, Other Income, Interest, Depreciation, Profit before tax, Tax %, **Net Profit**.
- **Profit & Loss** has one column per year plus **TTM**, and the same rows plus Dividend Payout %. The annual rows are computed as:
  - Expenses = raw material cost − change in inventory + power and fuel + other mfr. exp + employee cost + selling and admin + other expenses;
  - Operating Profit = Sales − Expenses.

  TTM is the sum of the latest four quarters for each money row.
- **Balance Sheet** rows: Equity Capital, Reserves, Borrowings, Other Liabilities, **Total Liabilities**, Fixed Assets (net block), CWIP, Investments, Other Assets, **Total Assets**.
- **Cash Flows** rows: Cash from Operating, Investing and Financing Activity, and **Net Cash Flow**.
- **Ratios** rows:
  - Debtor Days = Receivables ÷ Sales × 365, rounded to a whole number;
  - Receivables;
  - Inventory;
  - Cash & Bank;
  - Year-end price (₹).

The percentages and ratios are:

- OPM % = Operating Profit ÷ Sales;
- Tax % = Tax ÷ Profit before tax;
- Dividend Payout % = Dividend Amount ÷ Net Profit.

A ratio shows "—" when its denominator is zero or, for OPM % and Debtor Days, when Sales is negative. Tax % and Dividend Payout % show 0% when the numerator is 0, even when the denominator is 0 too. Year-end price is not a line that adds up: a year with no stored price shows "—" in Ratios. The TTM Dividend Payout is "—".

The Profit & Loss, Balance Sheet, Cash Flows and Ratios headers read "{Consolidated|Standalone} Figures in Rs. Crores" for the basis shown. When the hub has the other basis too, a "View Standalone" (or "View Consolidated") link beside the header switches every table to it.

implementations:
  - src/window/company/StatementTable.tsx:StatementTable
  - src/window/company/derive.ts:quarterlyRows
  - src/window/company/derive.ts:annualRows
  - src/window/company/derive.ts:balanceRows
  - src/window/company/derive.ts:cashFlowRows
  - src/window/company/derive.ts:ratioRows
  - src/window/company/derive.ts:statementTables
  - src/window/company/derive.ts:cellText
  - src/window/company/derive.ts:ratio
  - src/window/company/derive.ts:availableBases
  - src/window/company/derive.ts:periodHeader
  - src/window/company/derive.ts:basisText
  - src/window/company/derive.ts:switchText
  - src/window/company/statement-basis.ts:createStatementBasis
  - src/window/company/StatementSections.tsx:StatementSections

verifies:
  - src/window/company/__tests__/statement-tables.test.ts:reqFund005A1
  - src/window/company/__tests__/statement-tables.test.ts:reqFund005A2
  - src/window/company/__tests__/statement-tables.test.ts:reqFund005A3
  - src/window/company/__tests__/statement-tables.test.ts:reqFund005A4
  - src/window/company/__tests__/statement-tables.test.ts:reqFund005A5

## Acceptance
<!-- id: REQ-FUND-005.A1 -->
- For the Saptak fixture, Profit & Loss Mar 2018 shows:
  - Sales 1.33, Expenses 1.22 and Operating Profit 0.11;
  - OPM % 8%;
  - TTM Expenses 0.29 and TTM Net Profit -0.29.

  Mar 2026 shows Sales -0.06 and OPM % —.
<!-- id: REQ-FUND-005.A2 -->
- For the Saptak fixture, Ratios shows Debtor Days 319 for Mar 2017 and — for Mar 2020, where Sales is 0.
<!-- id: REQ-FUND-005.A3 -->
- For the POLYCAB fixture, Profit & Loss Sales for Mar 2026 is 28,883.79 and Quarterly Sales for Sep 2026 is 9,898.90.
<!-- id: REQ-FUND-005.A5 -->
- For the Saptak fixture, Quarterly Results shows "—" in every row for Jun, Sep and Dec 2024, which have no data. Profit & Loss Mar 2018 shows Other Income 0.00, a line absent from that year's data.
<!-- id: REQ-FUND-005.A4 -->
- A fixture with only standalone data shows "Standalone Figures in Rs. Crores" and no "View Consolidated" link. A fixture with both bases switches every table when the link is used.
<!-- id: REQ-FUND-005.A5 -->
- A period with no value for any line of a table shows — in every row of that table. Inside a period that has values, a missing line counts as 0. For Saptak, Profit & Loss Mar 2018 Other Income shows 0.00, and the quarters Jun, Sep and Dec 2024 show — everywhere.

<!-- id: REQ-FUND-006 -->
## The header actions MUST add to the watchlist, export the tables, and open the chart

- **Add to watchlist** adds the ticker to the active watchlist through the watchlist store. When the ticker is already there, it says so.
- **Export to Excel** saves an `.xlsx` workbook through the app's existing xlsx writer (`src/window/strategy-tester/xlsx-writer.ts`) and a save dialog. The workbook has one sheet per table on the page (Summary, Quarterly Results, Profit & Loss, Balance Sheet, Cash Flows, Ratios), with the same rows, periods and computed values. The file name is `{ticker} fundamentals.xlsx`.
- **Open chart** returns to the chart area with the company's ticker on the active chart.

implementations:
  - src/window/company/CompanyHeader.tsx:CompanyHeader
  - src/window/company/export-xlsx.ts:companyWorkbook

## Acceptance
<!-- id: REQ-FUND-006.A1 -->
- **Add to watchlist** adds `BSE:506906` to the active watchlist once. A second press adds nothing and shows that it is already there.
<!-- id: REQ-FUND-006.A2 -->
- The exported workbook for the Saptak fixture has 6 sheets, and its Profit & Loss sheet's Mar 2018 Sales cell is 1.33.
<!-- id: REQ-FUND-006.A3 -->
- **Open chart** leaves the page with `BSE:506906` on the active chart.

<!-- id: REQ-FUND-007 -->
## The page's texts MUST be translatable and its data MUST NOT be translated

Every interface text goes through the i18n catalog, as AGENTS.md describes: run `npm run i18n:extract` and add dictionary entries. Company names, tickers and numbers are shown with `data-no-translate`. No text, code or doc names the hub's upstream data provider.

implementations:
  - src/window/company/CompanyPage.tsx:CompanyPage

## Acceptance
<!-- id: REQ-FUND-007.A1 -->
- In the pseudo-language, every interface text on the page is shown accented between ⟦…⟧. The company name, ticker and figures are not.
<!-- id: REQ-FUND-007.A2 -->
- A case-insensitive search of the changed files finds no name of an upstream data provider.
