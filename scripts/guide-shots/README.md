# Guide screenshots

Takes the screenshots of the user guide on the hub's public site (market-data-hub `webapp/site`, list in
`webapp/site/src/assets/guide/screenshots.json`) in this repo's **browser version**, against a market data hub of its
own, and writes them as WebP files into the site's `src/assets/guide/`.

```sh
scripts/guide-shots/run.sh                    # every screenshot
scripts/guide-shots/run.sh overview alerts-create   # some of them
```

What it does:

1. builds the web server (`cargo build --release -p opentrader-server`) and the web app (`vite build --mode web`,
   with `VITE_ALERTS_ENABLED=1` so the Alerts pages show the same alerts as the desktop app) into a scratch folder;
2. brings up the hub's e2e stack natively (`deploy/tests/e2e/stack.sh up` with `MDH_E2E_NATIVE=1`: Postgres,
   ClickHouse, NATS and a fake S3 as local processes; no Docker);
3. `seed.mjs`: about 20 liquid NSE listings and the NIFTY 50 with two years of daily bars, six months of hourly and
   15-minute bars, a month of 5-minute and the last sessions of 1-minute bars. With `GUIDE_SOURCE_URL` and
   `GUIDE_SOURCE_TOKEN` (any hub's public origin and an `mdh_live_` token with `rest:read` for `IN`) the bars are real
   historical NSE bars read from that hub's Market API; without them they are a synthetic random walk;
4. `env.mjs`: a hub user (`Trader`, `trader@example.com`) with the `web`, `stream:rt` and `sync:rw` scopes, the
   server's own hub token, the web server binary, and a local TLS front (`proxy.mjs`) for its public origin
   `https://app.e2e.test` (the origin the stack registers for the fork's web server). The user signs in through the
   hub's OAuth exactly as `scripts/e2e-hub/web.mjs` does; the session cookie goes to the browser;
5. `shots.mjs` + `recipes.mjs` (the browser version's screenshots): Chrome (Playwright, `GUIDE_CHROME_CHANNEL`, default `chrome`) at 1456 x 900 CSS pixels
   and scale 2 drives each screen from a known saved state (`state.mjs`: NSE watchlists, RELIANCE on the chart) and
   keeps the window or the part the guide shows. The journal and CSV-import screens read files made from the seeded
   bars (`files.mjs`);
6. writes WebP (`cwebp`): a whole window at 1456 px wide, a part at its 2x pixels; then stops every process and
   removes the scratch folder (`GUIDE_KEEP=1` keeps them).

Settings are listed at the top of `run.sh` (`MDH_HUB_DIR`, `GUIDE_DEST`, `GUIDE_TO`, the stack's ports, ...).
Needs Node, Rust, Go (the hub's binaries), `/Library/PostgreSQL/18/bin` (or `PG_BIN`), `clickhouse`, `nats-server`,
`cwebp` and Google Chrome.

## The desktop app's screenshots and the gateway

Three screenshots are the desktop app's, taken by `scripts/desktop-e2e/guide-shots.mjs` in the app run by
`scripts/desktop-e2e/run.sh` (its test driver): `desk-overview` (the Scalping Desk), `settings-hub` (Settings > Market
data hub, signed in) and `your-data-hours` (the Import CSV dialog's trading hours). The others are the browser
version's.

The Stock Screener's US market, the Themes screen and the Scalping Desk's quotes are US listings from the OpenTrader
gateway: run with `GUIDE_GATEWAY_TOKEN` (given to the web server only, never written) and `OT_GATEWAY_TOKEN` for the
desktop app. Without them those screens stay empty.

Adding a screenshot: add its entry to the hub's `screenshots.json` and the guide page, then a recipe here.

## The company page in the browser

`check-company.mjs` (like `check-india.mjs`) drives the company page in headless Chrome: `env.mjs` started with
`GUIDE_OWNER_SESSION=1` also signs the stack's admin (the hub's fundamentals owner) in, and the stack holds real
companies' rows (`scripts/e2e-hub/seed-fundamentals.sh`). The owner opens NSE:ABB from Markets and an India row of the
Screener; Summary, Profit & Loss, Balance Sheet and Quarters are compared with the stack's ClickHouse, and the
Consolidated / Standalone switch; a user who is not the owner sees the not-available states.

## Public ideas in the browser

`check-ideas.mjs` posts ideas in headless Chrome (specs/hub-community.md REQ-COMC-020): with `env.mjs` serving a web
build made with `VITE_COMMUNITY_ENABLED=1` (`GUIDE_STATIC_DIR`), and the stack's community website folder
(`$MDH_E2E_WORK/community-site`) holding this repo's `dist-community`. In the browser version's Community panel and on
the website, an idea on NASDAQ:AAPL states its price ("Price now") and shows "price stated by the author, not
tracked"; an idea on NSE:RELIANCE is priced by the hub and asks for no price. The hub allows a new account three posts
a day: run it once per `env.mjs` start (the website's member is new on each run).
