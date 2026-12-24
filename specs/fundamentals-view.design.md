# specs — design reference

## Source

- `specs/fundamentals-view.design.html` (html)

## Fidelity rules

- The Generated reference is authoritative. Build the structure exactly as the Element outline nests it, with its classes, inline styles, text and SVG. The authored sections explain it; where they disagree with the outline, the outline wins.
- Keep the stylesheet rules in the order Style rules lists them. A later rule overrides an earlier one, so reordering `.border-white` and `.border-t-transparent` changes what renders.
- Use every value in this file verbatim: colors, sizes, spacing, radii, shadows, font stacks, weights, durations and easings. Never round, approximate or substitute a "close" value.
- Reuse an existing project token only when its value is exactly equal to the value here; otherwise add the value as written.
- Build every state listed under Components & states — default, hover, focus-visible, active, disabled, loading, empty and error where listed.
- When this file and the source disagree, the source wins: run `specship design extract --update` and re-read.
- Do not invent anything this file does not state. A missing value is a question for the designer, not a guess.
- Add no CSS the design does not have: no resets, normalizers, or "fixes". An element this file leaves unstyled keeps the browser default, because the design was rendered with that default.

## Screens & layout

One screen, the **Company** page, on a 1440 × 2790 px artboard. The page root has `min-height: 2790px`, background `#0f0f0f`, text `#d1d4dc`, font `Inter, system-ui, sans-serif` at `13px`.

From top to bottom:

1. **Top bar.** Full width, flex row with wrap, `align-items: center`, `gap: 12px`, `padding: 0 20px`, `min-height: 44px`, background `#1a1b1e`, `border-bottom: 1px solid #222429`.
2. **Content column.** `max-width: 1240px`, centred (`margin: 0 auto`), `padding: 24px 20px 48px`, flex column, `gap: 16px`. It holds these, in order:
   - **Company header**: flex row with wrap, `align-items: flex-end`, `gap: 16px`.
   - **Section nav**: a `nav[aria-label="Sections"]`.
   - **Summary card**: `section#summary`.
   - **Price chart card**: `section#chart`.
   - **Statement table cards**, in this order: `section#quarters`, `section#pl`, `section#bs`, `section#cf`, `section#ratios`.

## Components & states

- **Top bar**
  - Its children, in order:
    - a "← Chart" back button: `color: #7aa7ff`, `padding: 12px 0`;
    - a "Company" label: `color: #9096a1`;
    - the symbol, for example "BSE:506906": `font-weight: 600`;
    - a source badge that reads "From your database": `margin-left: auto`, `padding: 3px 8px`, `border-radius: 4px`, background `#23252a`, `color: #9096a1`, `font-size: 12px`.
- **Company header**
  - **Left block**: flex column, `gap: 6px`.
    - The `h1` holds the company name: `margin: 0`, `font-size: 26px`, `font-weight: 600`.
    - Under it is a baseline row with `gap: 10px`. It shows:
      - the price: `font-size: 22px`, `font-weight: 600`, tabular numbers;
      - the meta text "BSE: … · Face value ₹ …": `color: #9096a1`.
  - **Actions**: `margin-left: auto`, flex row with wrap, `gap: 8px`.
    - **Secondary buttons** ("Add to watchlist", "Export to Excel"): `height: 44px`, `padding: 0 16px`, `border: 1px solid #2e3138`, `border-radius: 6px`.
    - **Primary button** ("Open chart"): `height: 44px`, `padding: 0 18px`, `border-radius: 6px`, background `#2962ff`, `color: #ffffff`, `font-weight: 600`.
- **Section nav**
  - Flex row, `gap: 22px`, `overflow-x: auto`, `border-bottom: 1px solid #222429`.
  - Each link has `padding: 12px 2px`, no underline and `white-space: nowrap`.
  - The links are Summary, Chart, Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios.
  - Active link: `color: #d1d4dc`, `font-weight: 600`, `border-bottom: 2px solid #7aa7ff`.
  - Inactive link: `color: #9096a1`.
- **Card** (every `section`)
  - Background `#131416`, `border: 1px solid #222429`, `border-radius: 8px`.
  - The chart and table cards have `padding: 20px 24px`, flex column and `gap: 12px`.
  - The card head is a baseline row with wrap and `gap: 12px`.
    - The `h2` has `margin: 0`, `font-size: 18px` and `font-weight: 600`.
    - The caption is `color: #9096a1`.
    - In the P&L, Balance Sheet, Cash Flows and Ratios cards, the caption ends with a "View Standalone" button: `color: #7aa7ff`, `padding: 0`.
- **Summary card**
  - `padding: 10px 24px 14px`.
  - Grid with `grid-template-columns: repeat(auto-fit, minmax(240px, 1fr))` and `column-gap: 40px`.
  - Each row has `justify-content: space-between`, `gap: 12px`, `padding: 10px 0` and `border-bottom: 1px solid #222429`.
    - The label is `color: #9096a1`.
    - The value has `font-weight: 600` and tabular numbers.
  - The rows are Market Cap, Current Price, Face Value, Stock P/E, Net Profit (TTM), Net Worth, Borrowings, and Cash & Bank. Net Worth, Borrowings, and Cash & Bank show their year-end date.
  - **Empty value** state: the value shows "—".
- **Price chart**
  - An SVG with `viewBox="0 0 1000 250"`, `width: 100%` and `height: auto`.
  - **Grid lines**: stroke `#1c1e22`, from x 60 to 960.
  - **Axis labels**: `#9096a1` at `font-size="11"`.
  - **Line**: stroke `#7aa7ff`, `stroke-width="2"`.
  - **Points**: `r="3"`, filled `#7aa7ff`.
  - **Point labels**: fill `#d1d4dc`, with a `#131416` stroke 3 px wide drawn under them (`paint-order="stroke"`).
  - The last point is labelled "Now".
- **Statement table** (`.t`)
  - Wrapped in `overflow-x: auto`, with a `min-width: 900px` table.
  - **Cells**: `padding: 9px 8px`, `border-bottom: 1px solid #222429`, `white-space: nowrap`.
  - **Header cells**: `color: #9096a1`, `font-weight: 500`, `font-size: 12px`.
  - **Column widths**: the first column is 20% and left-aligned. The period columns share the rest equally and are right-aligned.
  - **Rows**: a total row has `font-weight: 600`; any other row has `font-weight: 400`.
  - The last body row has no bottom border.
  - **Empty cell** state: a "—" in `color: #9096a1`.
- **Links**
  - Default: `a` color `#7aa7ff`.
  - Hover: `#a9c5ff`.
- **States the design does not show**: hover for buttons, focus-visible, active, disabled, loading and error. These are open questions for the designer.

## Interactions & motion

None in this design. The section nav links jump to their section anchors (`#summary`, `#chart`, `#quarters`, `#pl`, `#bs`, `#cf`, `#ratios`).

## Responsive behaviour

Single fixed layout. There are no media queries. The layout is fluid in these places:

- The top bar, the header and the actions wrap.
- The summary grid uses `auto-fit` columns of at least 240px.
- The tables and the section nav scroll horizontally.

## Assets

- **Font**: Inter, weights 400, 500 and 600, from Google Fonts (`https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&display=swap`).
- There are no images or icon files. The "←" is a text glyph, and the chart is inline SVG.

## Generated reference

<!-- design-md:generated:start -->
Sources: `specs/fundamentals-view.design.html` sha256:d379625e34a9ae13a2eb782f91d8726cc7b0ebe4222ef27800959a32890fc352

_Extracted by `specship design extract`. Do not edit by hand — re-run with `--update`. Every value below is verbatim from the source._

### Design tokens (custom properties)

None declared.

### Value inventories

#### Colors

| Value | Uses | Used by |
|---|---|---|
| `#9096a1` | 88 | `.t thead th`, `inline a`, `inline span`, `svg-1` |
| `#222429` | 18 | `.t th, .t td`, `inline div`, `inline nav[aria-label="Sections"]`, `inline section#bs`, `inline section#cf`, `inline section#chart` +4 more |
| `#7aa7ff` | 18 | `a`, `inline a`, `inline button`, `svg-1` |
| `#131416` | 17 | `inline section#bs`, `inline section#cf`, `inline section#chart`, `inline section#pl`, `inline section#quarters`, `inline section#ratios` +2 more |
| `#d1d4dc` | 12 | `inline a`, `inline div`, `svg-1` |
| `#1c1e22` | 6 | `svg-1` |
| `#2e3138` | 2 | `inline button` |
| `#0f0f0f` | 1 | `inline div` |
| `#1a1b1e` | 1 | `inline div` |
| `#23252a` | 1 | `inline span` |
| `#2962ff` | 1 | `inline button` |
| `#a9c5ff` | 1 | `a:hover` |
| `#ffffff` | 1 | `inline button` |

#### Font families

| Value | Uses | Used by |
|---|---|---|
| `Inter, sans-serif` | 1 | `inline svg[role="img"][aria-label="Year-end share price, March 2018 to March 2026, and the current price"]` |
| `Inter, system-ui, sans-serif` | 1 | `inline div` |

#### Font sizes

| Value | Uses | Used by |
|---|---|---|
| `18px` | 6 | `inline h2` |
| `12px` | 2 | `.t thead th`, `inline span` |
| `13px` | 1 | `inline div` |
| `22px` | 1 | `inline span` |
| `26px` | 1 | `inline h1` |

#### Font weights

| Value | Uses | Used by |
|---|---|---|
| `400` | 372 | `inline td`, `inline th` |
| `600` | 98 | `inline a`, `inline button`, `inline h1`, `inline h2`, `inline span`, `inline td` +1 more |
| `500` | 1 | `.t thead th` |

#### Spacing

| Value | Uses | Used by |
|---|---|---|
| `12px` | 21 | `inline div`, `inline section#bs`, `inline section#cf`, `inline section#chart`, `inline section#pl`, `inline section#quarters` +1 more |
| `0` | 12 | `body`, `inline button`, `inline h1`, `inline h2` |
| `10px 0` | 8 | `inline div` |
| `12px 2px` | 7 | `inline a` |
| `20px 24px` | 6 | `inline section#bs`, `inline section#cf`, `inline section#chart`, `inline section#pl`, `inline section#quarters`, `inline section#ratios` |
| `0 16px` | 2 | `inline button` |
| `16px` | 2 | `inline div` |
| `auto` | 2 | `inline div`, `inline span` |
| `0 18px` | 1 | `inline button` |
| `0 20px` | 1 | `inline div` |
| `0 auto` | 1 | `inline div` |
| `10px` | 1 | `inline div` |
| `10px 24px 14px` | 1 | `inline section#summary` |
| `12px 0` | 1 | `inline button` |
| `22px` | 1 | `inline nav[aria-label="Sections"]` |
| `24px 20px 48px` | 1 | `inline div` |
| `3px 8px` | 1 | `inline span` |
| `40px` | 1 | `inline section#summary` |
| `6px` | 1 | `inline div` |
| `8px` | 1 | `inline div` |
| `9px 8px` | 1 | `.t th, .t td` |

#### Sizes

| Value | Uses | Used by |
|---|---|---|
| `8.00%` | 40 | `inline th` |
| `7.27%` | 11 | `inline th` |
| `20%` | 5 | `inline th` |
| `900px` | 5 | `inline table.t` |
| `44px` | 4 | `inline button`, `inline div` |
| `100%` | 2 | `.t`, `inline svg[role="img"][aria-label="Year-end share price, March 2018 to March 2026, and the current price"]` |
| `1240px` | 1 | `inline div` |
| `2790px` | 1 | `inline div` |
| `auto` | 1 | `inline svg[role="img"][aria-label="Year-end share price, March 2018 to March 2026, and the current price"]` |

#### Radii

| Value | Uses | Used by |
|---|---|---|
| `8px` | 7 | `inline section#bs`, `inline section#cf`, `inline section#chart`, `inline section#pl`, `inline section#quarters`, `inline section#ratios` +1 more |
| `6px` | 3 | `inline button` |
| `4px` | 1 | `inline span` |

#### Borders

| Value | Uses | Used by |
|---|---|---|
| `1px solid #222429` | 18 | `.t th, .t td`, `inline div`, `inline nav[aria-label="Sections"]`, `inline section#bs`, `inline section#cf`, `inline section#chart` +4 more |
| `0` | 2 | `.t tbody tr:last-child td, .t tbody tr:last-child th`, `button` |
| `1px solid #2e3138` | 2 | `inline button` |
| `2px solid #7aa7ff` | 1 | `inline a` |

### Font loading

- `https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&amp;display=swap`

### Element outline

_One element per line, nested by indentation, with its inline style in braces; quoted lines are text in document order; an `svg … = <svg …>` line carries that icon's exact markup — paste it as is._

```text
html
  body
    x-dc
      helmet
      div { min-height: 2790px; background: #0f0f0f; color: #d1d4dc; font-family: Inter, system-ui, sans-serif; font-size: 13px; }
        div { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 0 20px; min-height: 44px; background: #1a1b1e; border-bottom: 1px solid #222429; }
          button { color: #7aa7ff; padding: 12px 0; }
            "← Chart"
          span { color: #9096a1; }
            "Company"
          span { font-weight: 600; }
            "BSE:506906"
          span { margin-left: auto; padding: 3px 8px; border-radius: 4px; background: #23252a; color: #9096a1; font-size: 12px; }
            "From your database"
        div { max-width: 1240px; margin: 0 auto; padding: 24px 20px 48px; display: flex; flex-direction: column; gap: 16px; }
          div { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 16px; }
            div { display: flex; flex-direction: column; gap: 6px; }
              h1 { margin: 0; font-size: 26px; font-weight: 600; }
                "Saptak Chem & Business Ltd"
              div { display: flex; align-items: baseline; gap: 10px; }
                span { font-size: 22px; font-weight: 600; font-variant-numeric: tabular-nums; }
                  "₹ 32.62"
                span { color: #9096a1; }
                  "BSE: 506906 · Face value ₹ 10.00"
            div { margin-left: auto; display: flex; flex-wrap: wrap; gap: 8px; }
              button { height: 44px; padding: 0 16px; border: 1px solid #2e3138; border-radius: 6px; }
                "Add to watchlist"
              button { height: 44px; padding: 0 16px; border: 1px solid #2e3138; border-radius: 6px; }
                "Export to Excel"
              button { height: 44px; padding: 0 18px; border-radius: 6px; background: #2962ff; color: #ffffff; font-weight: 600; }
                "Open chart"
          nav[aria-label="Sections"] { display: flex; gap: 22px; overflow-x: auto; border-bottom: 1px solid #222429; }
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #d1d4dc; font-weight: 600; border-bottom: 2px solid #7aa7ff; }
              "Summary"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Chart"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Quarters"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Profit & Loss"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Balance Sheet"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Cash Flow"
            a { padding: 12px 2px; text-decoration: none; white-space: nowrap; color: #9096a1; }
              "Ratios"
          section#summary { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 10px 24px 14px; display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); column-gap: 40px; }
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Market Cap"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ 10.02 Cr"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Current Price"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ 32.62"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Face Value"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ 10.00"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Stock P/E"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "—"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Net Profit (TTM)"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ -0.29 Cr"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Net Worth (Mar 2026)"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ -1.51 Cr"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Borrowings (Mar 2026)"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ 2.65 Cr"
            div { display: flex; justify-content: space-between; gap: 12px; padding: 10px 0; border-bottom: 1px solid #222429; }
              span { color: #9096a1; }
                "Cash & Bank (Mar 2026)"
              span { font-weight: 600; font-variant-numeric: tabular-nums; }
                "₹ 0.25 Cr"
          section#chart { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Price"
              span { color: #9096a1; }
                "Year-end price, Mar 2018 to Mar 2026, and the current price (₹)"
            svg[role="img"][aria-label="Year-end share price, March 2018 to March 2026, and the current price"] { display: block; width: 100%; height: auto; font-family: Inter, sans-serif; } = <svg viewBox="0 0 1000 250" role="img" aria-label="Year-end share price, March 2018 to March 2026, and the current price" style="display: block; width: 100%; height: auto; font-family: Inter, sans-serif"><path d="M60 210.0H960" stroke="#1c1e22"></path><text x="50" y="214.0" text-anchor="end" fill="#9096a1" font-size="11">0</text><path d="M60 174.0H960" stroke="#1c1e22"></path><text x="50" y="178.0" text-anchor="end" fill="#9096a1" font-size="11">10</text><path d="M60 138.0H960" stroke="#1c1e22"></path><text x="50" y="142.0" text-anchor="end" fill="#9096a1" font-size="11">20</text><path d="M60 102.0H960" stroke="#1c1e22"></path><text x="50" y="106.0" text-anchor="end" fill="#9096a1" font-size="11">30</text><path d="M60 66.0H960" stroke="#1c1e22"></path><text x="50" y="70.0" text-anchor="end" fill="#9096a1" font-size="11">40</text><path d="M60 30.0H960" stroke="#1c1e22"></path><text x="50" y="34.0" text-anchor="end" fill="#9096a1" font-size="11">50</text><path d="M95.0 156.5 L191.1 188.0 L287.2 199.4 L383.3 199.7 L479.4 199.7 L575.6 199.8 L671.7 196.5 L767.8 198.5 L863.9 51.5 L960.0 92.6" fill="none" stroke="#7aa7ff" stroke-width="2"></path><circle cx="95.0" cy="156.5" r="3" fill="#7aa7ff"></circle><text x="95.0" y="147.5" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">14.87</text><text x="95.0" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2018</text><circle cx="191.1" cy="188.0" r="3" fill="#7aa7ff"></circle><text x="191.1" y="179.0" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">6.12</text><text x="191.1" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2019</text><circle cx="287.2" cy="199.4" r="3" fill="#7aa7ff"></circle><text x="287.2" y="190.4" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">2.95</text><text x="287.2" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2020</text><circle cx="383.3" cy="199.7" r="3" fill="#7aa7ff"></circle><text x="383.3" y="190.7" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">2.87</text><text x="383.3" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2021</text><circle cx="479.4" cy="199.7" r="3" fill="#7aa7ff"></circle><text x="479.4" y="190.7" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">2.87</text><text x="479.4" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2022</text><circle cx="575.6" cy="199.8" r="3" fill="#7aa7ff"></circle><text x="575.6" y="190.8" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">2.82</text><text x="575.6" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2023</text><circle cx="671.7" cy="196.5" r="3" fill="#7aa7ff"></circle><text x="671.7" y="187.5" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">3.75</text><text x="671.7" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2024</text><circle cx="767.8" cy="198.5" r="3" fill="#7aa7ff"></circle><text x="767.8" y="189.5" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">3.20</text><text x="767.8" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2025</text><circle cx="863.9" cy="51.5" r="3" fill="#7aa7ff"></circle><text x="863.9" y="42.5" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">44.03</text><text x="863.9" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Mar 2026</text><circle cx="960.0" cy="92.6" r="3" fill="#7aa7ff"></circle><text x="960.0" y="83.6" text-anchor="middle" fill="#d1d4dc" font-size="11" stroke="#131416" stroke-width="3" paint-order="stroke">32.62</text><text x="960.0" y="236" text-anchor="middle" fill="#9096a1" font-size="11">Now</text></svg>
          section#quarters { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Quarterly Results"
              span { color: #9096a1; }
                "Figures in ₹ crore"
            div { overflow-x: auto; }
              table.t { min-width: 900px; }
                thead
                  tr
                    th { width: 20%; text-align: left; }
                      "₹ crore"
                    th { width: 8.00%; text-align: right; }
                      "Jun 2024"
                    th { width: 8.00%; text-align: right; }
                      "Sep 2024"
                    th { width: 8.00%; text-align: right; }
                      "Dec 2024"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2025"
                    th { width: 8.00%; text-align: right; }
                      "Jun 2025"
                    th { width: 8.00%; text-align: right; }
                      "Sep 2025"
                    th { width: 8.00%; text-align: right; }
                      "Dec 2025"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2026"
                    th { width: 8.00%; text-align: right; }
                      "Jun 2026"
                    th { width: 8.00%; text-align: right; }
                      "Sep 2026"
                tbody
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Sales"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Expenses"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "0.06"
                    td { text-align: right; font-weight: 400; }
                      "0.02"
                    td { text-align: right; font-weight: 400; }
                      "0.11"
                    td { text-align: right; font-weight: 400; }
                      "0.12"
                    td { text-align: right; font-weight: 400; }
                      "0.05"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Operating Profit"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      "-0.08"
                    td { text-align: right; font-weight: 600; }
                      "-0.06"
                    td { text-align: right; font-weight: 600; }
                      "-0.02"
                    td { text-align: right; font-weight: 600; }
                      "-0.11"
                    td { text-align: right; font-weight: 600; }
                      "-0.12"
                    td { text-align: right; font-weight: 600; }
                      "-0.05"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "OPM %"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Other Income"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Interest"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Depreciation"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Profit before tax"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "-0.08"
                    td { text-align: right; font-weight: 400; }
                      "-0.06"
                    td { text-align: right; font-weight: 400; }
                      "-0.02"
                    td { text-align: right; font-weight: 400; }
                      "-0.11"
                    td { text-align: right; font-weight: 400; }
                      "-0.12"
                    td { text-align: right; font-weight: 400; }
                      "-0.05"
                    td { text-align: right; font-weight: 400; }
                      "-0.01"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Tax %"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Net Profit"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 600; }
                      "-0.08"
                    td { text-align: right; font-weight: 600; }
                      "-0.06"
                    td { text-align: right; font-weight: 600; }
                      "-0.02"
                    td { text-align: right; font-weight: 600; }
                      "-0.11"
                    td { text-align: right; font-weight: 600; }
                      "-0.12"
                    td { text-align: right; font-weight: 600; }
                      "-0.05"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
          section#pl { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Profit & Loss"
              span { color: #9096a1; }
                "Consolidated Figures in Rs. Crores / "
                button { color: #7aa7ff; padding: 0; }
                  "View Standalone"
            div { overflow-x: auto; }
              table.t { min-width: 900px; }
                thead
                  tr
                    th { width: 20%; text-align: left; }
                      "₹ crore"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2017"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2018"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2019"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2020"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2021"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2022"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2023"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2024"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2025"
                    th { width: 7.27%; text-align: right; }
                      "Mar 2026"
                    th { width: 7.27%; text-align: right; }
                      "TTM"
                tbody
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Sales"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "1.33"
                    td { text-align: right; font-weight: 400; }
                      "0.28"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.04"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "-0.06"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Expenses"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "1.22"
                    td { text-align: right; font-weight: 400; }
                      "0.27"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "0.04"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.03"
                    td { text-align: right; font-weight: 400; }
                      "0.09"
                    td { text-align: right; font-weight: 400; }
                      "0.24"
                    td { text-align: right; font-weight: 400; }
                      "0.29"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Operating Profit"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.11"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.03"
                    td { text-align: right; font-weight: 600; }
                      "-0.09"
                    td { text-align: right; font-weight: 600; }
                      "-0.30"
                    td { text-align: right; font-weight: 600; }
                      "-0.29"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "OPM %"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "8%"
                    td { text-align: right; font-weight: 400; }
                      "4%"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "-14%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "12%"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Other Income"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Interest"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Depreciation"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Profit before tax"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.11"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "-0.01"
                    td { text-align: right; font-weight: 400; }
                      "-0.02"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "-0.03"
                    td { text-align: right; font-weight: 400; }
                      "-0.09"
                    td { text-align: right; font-weight: 400; }
                      "-0.30"
                    td { text-align: right; font-weight: 400; }
                      "-0.29"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Tax %"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Net Profit"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.11"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.02"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.03"
                    td { text-align: right; font-weight: 600; }
                      "-0.09"
                    td { text-align: right; font-weight: 600; }
                      "-0.30"
                    td { text-align: right; font-weight: 600; }
                      "-0.29"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Dividend Payout %"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      "0%"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
          section#bs { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Balance Sheet"
              span { color: #9096a1; }
                "Consolidated Figures in Rs. Crores / "
                button { color: #7aa7ff; padding: 0; }
                  "View Standalone"
            div { overflow-x: auto; }
              table.t { min-width: 900px; }
                thead
                  tr
                    th { width: 20%; text-align: left; }
                      "₹ crore"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2017"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2018"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2019"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2020"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2021"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2022"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2023"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2024"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2025"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2026"
                tbody
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Equity Capital"
                    td { text-align: right; font-weight: 400; }
                      "10.72"
                    td { text-align: right; font-weight: 400; }
                      "10.72"
                    td { text-align: right; font-weight: 400; }
                      "10.72"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "10.73"
                    td { text-align: right; font-weight: 400; }
                      "1.07"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Reserves"
                    td { text-align: right; font-weight: 400; }
                      "-12.97"
                    td { text-align: right; font-weight: 400; }
                      "-12.86"
                    td { text-align: right; font-weight: 400; }
                      "-12.85"
                    td { text-align: right; font-weight: 400; }
                      "-12.86"
                    td { text-align: right; font-weight: 400; }
                      "-12.88"
                    td { text-align: right; font-weight: 400; }
                      "-12.87"
                    td { text-align: right; font-weight: 400; }
                      "-12.87"
                    td { text-align: right; font-weight: 400; }
                      "-12.90"
                    td { text-align: right; font-weight: 400; }
                      "-12.99"
                    td { text-align: right; font-weight: 400; }
                      "-2.58"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Borrowings"
                    td { text-align: right; font-weight: 400; }
                      "2.42"
                    td { text-align: right; font-weight: 400; }
                      "2.76"
                    td { text-align: right; font-weight: 400; }
                      "2.78"
                    td { text-align: right; font-weight: 400; }
                      "2.78"
                    td { text-align: right; font-weight: 400; }
                      "2.78"
                    td { text-align: right; font-weight: 400; }
                      "2.89"
                    td { text-align: right; font-weight: 400; }
                      "2.89"
                    td { text-align: right; font-weight: 400; }
                      "2.33"
                    td { text-align: right; font-weight: 400; }
                      "2.37"
                    td { text-align: right; font-weight: 400; }
                      "2.65"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Other Liabilities"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "1.25"
                    td { text-align: right; font-weight: 400; }
                      "0.94"
                    td { text-align: right; font-weight: 400; }
                      "0.95"
                    td { text-align: right; font-weight: 400; }
                      "0.86"
                    td { text-align: right; font-weight: 400; }
                      "0.85"
                    td { text-align: right; font-weight: 400; }
                      "0.82"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.02"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Total Liabilities"
                    td { text-align: right; font-weight: 600; }
                      "0.18"
                    td { text-align: right; font-weight: 600; }
                      "1.87"
                    td { text-align: right; font-weight: 600; }
                      "1.59"
                    td { text-align: right; font-weight: 600; }
                      "1.60"
                    td { text-align: right; font-weight: 600; }
                      "1.49"
                    td { text-align: right; font-weight: 600; }
                      "1.60"
                    td { text-align: right; font-weight: 600; }
                      "1.57"
                    td { text-align: right; font-weight: 600; }
                      "0.16"
                    td { text-align: right; font-weight: 600; }
                      "0.13"
                    td { text-align: right; font-weight: 600; }
                      "1.15"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Fixed Assets"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "CWIP"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Investments"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Other Assets"
                    td { text-align: right; font-weight: 400; }
                      "0.17"
                    td { text-align: right; font-weight: 400; }
                      "1.86"
                    td { text-align: right; font-weight: 400; }
                      "1.58"
                    td { text-align: right; font-weight: 400; }
                      "1.59"
                    td { text-align: right; font-weight: 400; }
                      "1.49"
                    td { text-align: right; font-weight: 400; }
                      "1.60"
                    td { text-align: right; font-weight: 400; }
                      "1.57"
                    td { text-align: right; font-weight: 400; }
                      "0.16"
                    td { text-align: right; font-weight: 400; }
                      "0.13"
                    td { text-align: right; font-weight: 400; }
                      "1.15"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Total Assets"
                    td { text-align: right; font-weight: 600; }
                      "0.18"
                    td { text-align: right; font-weight: 600; }
                      "1.87"
                    td { text-align: right; font-weight: 600; }
                      "1.59"
                    td { text-align: right; font-weight: 600; }
                      "1.60"
                    td { text-align: right; font-weight: 600; }
                      "1.49"
                    td { text-align: right; font-weight: 600; }
                      "1.60"
                    td { text-align: right; font-weight: 600; }
                      "1.57"
                    td { text-align: right; font-weight: 600; }
                      "0.16"
                    td { text-align: right; font-weight: 600; }
                      "0.13"
                    td { text-align: right; font-weight: 600; }
                      "1.15"
          section#cf { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Cash Flows"
              span { color: #9096a1; }
                "Consolidated Figures in Rs. Crores / "
                button { color: #7aa7ff; padding: 0; }
                  "View Standalone"
            div { overflow-x: auto; }
              table.t { min-width: 900px; }
                thead
                  tr
                    th { width: 20%; text-align: left; }
                      "₹ crore"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2017"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2018"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2019"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2020"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2021"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2022"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2023"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2024"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2025"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2026"
                tbody
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Cash from Operating Activity"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "-0.06"
                    td { text-align: right; font-weight: 400; }
                      "-0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "-0.12"
                    td { text-align: right; font-weight: 400; }
                      "0.13"
                    td { text-align: right; font-weight: 400; }
                      "-0.65"
                    td { text-align: right; font-weight: 400; }
                      "-0.06"
                    td { text-align: right; font-weight: 400; }
                      "-1.09"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Cash from Investing Activity"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Cash from Financing Activity"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.02"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.11"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.54"
                    td { text-align: right; font-weight: 400; }
                      "0.04"
                    td { text-align: right; font-weight: 400; }
                      "1.34"
                  tr
                    th { text-align: left; font-weight: 600; }
                      "Net Cash Flow"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.04"
                    td { text-align: right; font-weight: 600; }
                      "0.00"
                    td { text-align: right; font-weight: 600; }
                      "0.01"
                    td { text-align: right; font-weight: 600; }
                      "-0.01"
                    td { text-align: right; font-weight: 600; }
                      "0.13"
                    td { text-align: right; font-weight: 600; }
                      "-0.12"
                    td { text-align: right; font-weight: 600; }
                      "-0.02"
                    td { text-align: right; font-weight: 600; }
                      "0.24"
          section#ratios { background: #131416; border: 1px solid #222429; border-radius: 8px; padding: 20px 24px; display: flex; flex-direction: column; gap: 12px; }
            div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 12px; }
              h2 { margin: 0; font-size: 18px; font-weight: 600; }
                "Ratios"
              span { color: #9096a1; }
                "Consolidated Figures in Rs. Crores / "
                button { color: #7aa7ff; padding: 0; }
                  "View Standalone"
            div { overflow-x: auto; }
              table.t { min-width: 900px; }
                thead
                  tr
                    th { width: 20%; text-align: left; }
                      br
                    th { width: 8.00%; text-align: right; }
                      "Mar 2017"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2018"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2019"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2020"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2021"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2022"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2023"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2024"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2025"
                    th { width: 8.00%; text-align: right; }
                      "Mar 2026"
                tbody
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Debtor Days"
                    td { text-align: right; font-weight: 400; }
                      "319"
                    td { text-align: right; font-weight: 400; }
                      "332"
                    td { text-align: right; font-weight: 400; }
                      "104"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "365"
                    td { text-align: right; font-weight: 400; }
                      "639"
                    td { text-align: right; font-weight: 400; }
                      "319"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Receivables"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "1.21"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "0.08"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Inventory"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.07"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                    td { text-align: right; font-weight: 400; }
                      "0.00"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Cash & Bank"
                    td { text-align: right; font-weight: 400; }
                      "0.05"
                    td { text-align: right; font-weight: 400; }
                      "0.05"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.02"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.14"
                    td { text-align: right; font-weight: 400; }
                      "0.03"
                    td { text-align: right; font-weight: 400; }
                      "0.01"
                    td { text-align: right; font-weight: 400; }
                      "0.25"
                  tr
                    th { text-align: left; font-weight: 400; }
                      "Year-end price (₹)"
                    td { text-align: right; font-weight: 400; }
                      span { color: #9096a1; }
                        "—"
                    td { text-align: right; font-weight: 400; }
                      "14.87"
                    td { text-align: right; font-weight: 400; }
                      "6.12"
                    td { text-align: right; font-weight: 400; }
                      "2.95"
                    td { text-align: right; font-weight: 400; }
                      "2.87"
                    td { text-align: right; font-weight: 400; }
                      "2.87"
                    td { text-align: right; font-weight: 400; }
                      "2.82"
                    td { text-align: right; font-weight: 400; }
                      "3.75"
                    td { text-align: right; font-weight: 400; }
                      "3.20"
                    td { text-align: right; font-weight: 400; }
                      "44.03"
```

### Style rules (verbatim)

```css
body { margin: 0; }
a { color: #7aa7ff; }
a:hover { color: #a9c5ff; }
button { font: inherit; color: inherit; background: none; border: 0; cursor: pointer; }
.t { width: 100%; border-collapse: separate; border-spacing: 0; overflow: clip; font-variant-numeric: tabular-nums; }
.t th, .t td { padding: 9px 8px; border-bottom: 1px solid #222429; white-space: nowrap; }
.t thead th { color: #9096a1; font-weight: 500; font-size: 12px; }
.t tbody tr:last-child td, .t tbody tr:last-child th { border-bottom: 0; }
```
<!-- design-md:generated:end -->

## Change log

- 2026-12-25: created from `specs/fundamentals-view.design.html`. The authored sections were filled in, and the spec's `design:` key now points here (REQ-FUND-002).
