# Desktop GUI test (macOS)

Drives the real desktop app (a debug build) against a market data hub running on this computer, as a user does:
clicks and typing in its windows, checked through the page's DOM, the app's answers and snapshots of the window.

macOS's web view (WKWebView) has no DevTools protocol, so debug builds carry a small test driver
(`src-tauri/src/e2e_driver.rs`), on only when the app starts with `OPENTRADER_E2E_DRIVER=<port>` and never in a
release build. It listens on `127.0.0.1:<port>`:

| Endpoint | What it does |
| --- | --- |
| `POST /eval?window=main` | runs the body (an async function's body) in the window's page; answers `{ok}` or `{error}` |
| `GET /snapshot?window=main` | the window's page as PNG (WKWebView's own snapshot: no screen recording permission needed) |
| `POST /size?window=main&w=&h=` | sizes the window |
| `GET /windows` | the open windows' labels |
| `GET /opened` | the URLs the app asked the system browser to open (kept instead of opened) |

`driver.mjs` is its client, with page helpers (`window.__e2e`: find by text or label, click, fill a Solid input,
open a Settings tab, count the price scale's pixels of a colour).

## Running

1. A hub e2e stack seeded with NSE bars, its gateway allowing the dev server's origin for the Community:

   ```sh
   MDH_COMMUNITY_ORIGINS=http://localhost:1420 MDH_E2E_NATIVE=1 MDH_E2E_WORK=/tmp/mdh-e2e \
     bash ../market-data-hub/deploy/tests/e2e/stack.sh up
   node scripts/guide-shots/seed.mjs            # or scripts/guide-shots/env.mjs, which seeds it
   ```

2. The test (builds the app, starts Vite on :1420 with the Community at the hub, then the app):

   ```sh
   OT_GATEWAY_TOKEN=… CARGO_TARGET_DIR=/tmp/ot-desktop-target scripts/desktop-e2e/run.sh [area …]
   ```

   `OT_GATEWAY_TOKEN` (US listings, the `us-chart` area) is handed to the app's process only: never to cargo
   (`build.rs` would compile it in), never written. `DESKTOP_E2E_KEEP=1` keeps the scratch folder and its snapshots.

## Isolation

- The app is built with the identifier `com.opentrader.e2e` (`TAURI_CONFIG`) and runs with `HOME` and
  `CFFIXED_USER_HOME` set to a folder of its own: its store, web view storage and caches are there, never the
  user's. With no keychain in that home the hub session is kept in memory only ("Signed in until the app closes"):
  the user's keychain is never read or written.
- `seed-store.mjs` writes the app's saved state there (first-run tips seen, the hub address, NSE and US symbols in the
  watchlist).
- The app is quit and the folder removed at the end.

## Signing in (scripted loopback OAuth)

Settings > Market data hub > **Sign in**: the app starts its loopback listener and asks for the hub's authorize page
in the system browser; the driver keeps that URL (`/opened`). `hub.mjs` then does what the browser would: the hub
admin makes a user with `sync:rw community:rw stream:rt`, the user signs in to the portal, opens the authorize URL,
allows India on the consent, and fetches the consent's redirect, the app's `http://127.0.0.1:<port>/hub-auth?code=…`.
The app exchanges the code (PKCE) and Settings shows the account.

## Areas

| Area | Checks |
| --- | --- |
| `us-chart` | NASDAQ:AAPL's bars from the OpenTrader gateway; the "Delayed 15 min" badge |
| `sign-in` | the authorize URL with the loopback redirect; Settings shows the account and the granted scopes |
| `settings` | Settings > Sync: the account, the first-sync question, "Up to date" |
| `nse-chart` | NSE:RELIANCE's bars from the hub; the badge reads "Real-time" (`stream:rt`) |
| `live` | trades, bars and best bid/ask published on the hub's NATS: the watchlist's Last follows, the price scale shows the bid and ask lines |
| `clock` | the Indian symbols' clock takes the hub's time, the others the gateway's |
| `closed-listing` | the symbol search lists `NSE:XYZ~20190315` with its last day; its chart loads |
| `india-screener` | signed in without a pasted token, the Stock Screener offers India; the hub's rows, columns and India's own filters |
| `community` | the Community panel as the account's member; a question posted, then read back from the hub |
| `usage` | usage statistics off by default; switched on, the batch lands in the hub's ClickHouse `app_events` (app `desktop`), with no e-mail |

Snapshots of each area go to `$DESKTOP_E2E_WORK/shots/`.

## The guide's desktop screenshots

`guide-shots.mjs` takes the user guide's desktop-only screenshots in the app run the same way (see
`scripts/guide-shots/README.md`): `GUIDE_DEST=<hub>/webapp/site/src/assets/guide node scripts/desktop-e2e/guide-shots.mjs`.
