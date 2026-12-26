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
5. `shots.mjs` + `recipes.mjs`: Chrome (Playwright, `GUIDE_CHROME_CHANNEL`, default `chrome`) at 1456 x 900 CSS pixels
   and scale 2 drives each screen from a known saved state (`state.mjs`: NSE watchlists, RELIANCE on the chart) and
   keeps the window or the part the guide shows. The journal and CSV-import screens read files made from the seeded
   bars (`files.mjs`);
6. writes WebP (`cwebp`): a whole window at 1456 px wide, a part at its 2x pixels; then stops every process and
   removes the scratch folder (`GUIDE_KEEP=1` keeps them).

Settings are listed at the top of `run.sh` (`MDH_HUB_DIR`, `GUIDE_DEST`, `GUIDE_TO`, the stack's ports, ...).
Needs Node, Rust, Go (the hub's binaries), `/Library/PostgreSQL/18/bin` (or `PG_BIN`), `clickhouse`, `nats-server`,
`cwebp` and Google Chrome.

## What the browser version cannot show

This run has no OpenTrader gateway token (`OPENTRADER_GATEWAY_TOKEN`), and the browser version has no desktop-only
screens, so some pictures are the closest the browser version gets. `screenshots.json` in the hub notes each one:

- watchlist and symbol-search rows of Indian listings have no last price (the web server's quote poll and symbol search
  ask the OpenTrader gateway); the details panel, the charts and the order ticket read the hub;
- the Stock Screener and Themes need the gateway (India's screener market needs the Zerodha plugin there);
- there is no Scalping Desk and no Market data hub settings tab in the browser version.

Adding a screenshot: add its entry to the hub's `screenshots.json` and the guide page, then a recipe here.
