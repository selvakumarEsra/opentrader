# Hub API audit (27/12/2026, updated the same day)

This audit lists every market data hub endpoint the fork calls and checks each against the hub. It was first made on
market-data-hub `origin/main` at 94f8cf1, then checked again at fd24deb (hub PR #26, which closed the hub-side gaps
below) after the fork's follow-up (REQ-COMC-020, REQ-COMC-021). It lives with the end-to-end scripts, not in `docs/`,
which is the published website. For each call it compares the route, the method, the auth and scope, the
parameters, and the fields the fork reads.

Where the fork's calls come from:

- the Rust core and server crates (`src-tauri/src`, `src-tauri/crates/core`, `src-tauri/crates/server`);
- the TypeScript in `src/`;
- `plugins/`, which calls no hub routes.

The hub side was read from `webapp/internal/{gateway,portal,community}` and `webapp/API.md`.

## How one address reaches the hub

The fork knows one hub address. The portal serves `/oauth/*`, `/.well-known/*` and `/app/v1/*` itself. It forwards
`/v1/*`, `/market/*` and `/community*` to the gateway (`portal/forward.go`).

The browser version's page has no hub token. It calls its own web server, which relays `/hub/<path>` for the prefixes
`market/v1/`, `v1/`, `app/v1/`, `community/` and `oauth/userinfo`, attaching the visitor's session token
(`crates/server/src/hub_auth.rs` `proxy`).

## Scopes

| Hub routes | Needs |
|---|---|
| gateway `/v1`, `/market/v1` | `rest:read` |
| `/app/v1/sync` | `sync:rw` |
| community | `community:rw` |
| `/market/v1/stream/rt` | `stream:rt` and market IN |
| `POST /v1/app-events` | an app client's token |

The desktop app asks for `rest:read sync:rw community:rw stream:rt`. The web server asks for
`web sync:rw community:rw stream:rt`, and the hub always adds `rest:read`.

## Endpoints

| Method and path | Fork caller | Hub route | Verdict |
|---|---|---|---|
| GET `/.well-known/oauth-authorization-server` | `core/hub_oauth.rs` `metadata`, `server/community.rs` | `portal/oauth.go` | OK. The issuer must equal the configured hub origin. |
| GET `/oauth/authorize` (in the browser) | `hub_oauth.rs` `authorize_url`, `server/hub_auth.rs` `start` | `portal/oauth.go` | OK. The PKCE S256 parameters, the client ids `opentrader-desktop` and `opentrader-web`, and the loopback redirect match. The web redirect must be listed in `MDH_APP_WEB_REDIRECT_URIS`. |
| POST `/oauth/token` (code, refresh) | `hub_oauth.rs` `redeem`, `refresh` | `portal/oauth.go` | OK |
| POST `/oauth/revoke` | `hub_oauth.rs` `revoke` | `portal/oauth.go` | OK |
| GET `/oauth/userinfo` | `hub_oauth.rs`, web relay | `portal/app_signin.go` | OK |
| GET `/v1/instruments?q=A&limit=1` | `src-tauri/src/hub.rs` `hub_test` | `gateway/server.go` `search` | OK. Any refusal other than 401 is reported as "unreachable". |
| GET `/v1/listings/{listing}/fundamentals/company` | `hub.rs` `fetch`; browser version: `src/data/hub/fundamentals.ts` through the relay | `gateway/fundamentals_company.go` | OK. Owner only: any other token gets 404 `not_found`, the same answer as no data. Every field matches `HubFundamentals`, and `listing_id` (a u64 above 2^53) is kept as text. |
| GET `/v1/fundamentals/companies` | `hub.rs` `fetch_companies`; `fundamentals.ts` | `gateway/fundamentals_companies.go` | OK. Owner only. Matches `HubListedCompany`. |
| GET `/v1/screener/india/state` (`If-None-Match`, `?tickers=`) | `src-tauri/src/hub_screener.rs`, `server/hub_screener.rs`, web relay | `gateway/screener_state.go` | OK. A non-owner gets the body without `market_cap` and `shares`, and the fork reads both bodies. |
| POST `/v1/app-events` | `src-tauri/src/app_events.rs`, `src/data/analytics.ts` | `gateway/app_events.go` | OK. The catalogue is identical on both sides. |
| GET, POST, DELETE `/app/v1/sync`; GET `/app/v1/sync/state` | `src/data/cloud-sync/hub.ts` through `hub_sync.rs` or `hubFetch` | `portal/app.go`, `sync.go` | OK |
| GET `/market/v1/bars/{t}` | `src-tauri/src/hub_market.rs`, `server/hub_market.rs` | `gateway/market.go` | OK |
| GET `/market/v1/snapshot/{t}`, `/market/v1/snapshot?tickers=` | `hub_market.rs`, `core/data/market_stream/hub.rs`, `src/web/hub-live.ts` | `gateway/market.go` | OK. The hub refuses more than 100 tickers (`too_many_tickers`). The desktop's live task (`src-tauri/src/hub_live.rs` `snapshots`) is called by the shared poller once per chunk of `SNAPSHOT_BATCH` = 100 (`core/data/market_stream/hub.rs`), the India screener's rows chunk by the same constant, and the browser version's `hub-live.ts` by `BATCH` = 100. |
| GET `/market/v1/quote/{t}` | `hub_market.rs` | `gateway/market_parity.go` | OK |
| GET `/market/v1/tickers/{t}` | `hub_market.rs` `shape_info`, `server/hub_market.rs` `shape_info` | `gateway/market.go`, `market_parity.go` | **Fixed in the fork** (see below). |
| GET `/market/v1/tickers?search=` | `hub_market.rs`, `server/hub_market.rs` | `gateway/market.go` | OK |
| GET `/market/v1/splits?ticker=` | `hub_market.rs` | `gateway/market.go` | OK |
| GET `/market/v1/calendar/{exchange}` | `hub_market.rs`, `server/hub_market.rs` | `gateway/market_calendar.go` | OK |
| WS `/market/v1/stream/rt` | `core/data/market_stream/hub.rs`, `server/hub_stream.rs` | `gateway/stream.go` | OK. The auth message, the channels, the frames and the close codes 4401, 4403, 4008 and 4429 all match. |
| About 50 community REST calls; WS `/community/posts/{id}/live` | `src/data/community/api.ts` | `community/server.go` | OK. A new idea on a listing the hub does not price sends `idea.ref_price` and is answered `price_source: "client"` (see below). |
| GET `/community/me/plan`, POST `/auth/pass`, `/billing/checkout`, `/billing/portal` | `src/data/paid/plan.ts` | none | Absent on purpose: the owner decided "no billing", and the fork calls them only with `VITE_PAID_ENABLED=1`, which is off. Not a gap. |

## Fixed in the fork

- **`marketCap` of `/market/v1/tickers/{t}`.** The hub sends the stored value, in ₹ crore, for an owner token only
  (market-data-hub REQ-ISR-004 and REQ-MKT-008, `market_parity.go` `ownerFigures`). The desktop app and the web server
  passed it on as rupees, so a company worth ₹19 lakh crore showed as about 1.9M. Both now multiply it by 10^7:
  `src-tauri/src/hub_market.rs` and `src-tauri/crates/server/src/hub_market.rs` `shape_info`, with tests, and
  specs/india-hub-market.md updated.
- **The company page in the browser version.** It called the desktop-only commands `hub_company_fundamentals` and
  `hub_fundamentals_companies`, which the web server does not serve. It now reads the two endpoints through the
  web server's relay with the visitor's session (REQ-FUND-VIEW-014).
- **The desktop app's company page.** It reads with the hub sign-in session before any pasted token, and reports
  `signed_out` instead of a misleading "set the token" when no session and no token are set.

## Hub-side gaps, closed

Each gap the first audit found, and how it was closed (hub PR #26 at fd24deb, and the fork's follow-up):

1. **Community ideas needed a Market API quote.** An idea on a non-Indian ticker always got 503 "No price". The hub
   (REQ-COM-023) now takes the price the client states for a listing it does not price: `idea.ref_price`, a number
   above 0 and at most 10,000,000, else 400; missing, 503. Such an idea is answered `price_source: "client"`, stays
   pending, ends `untriggered` after its expiry and never counts in a track record. Indian listings stay priced by the
   hub (`price_source: "hub"`). The fork (REQ-COMC-020): the Community panel and the website send `ref_price` for a
   listing outside the hub's exchanges (`src/community-shared/idea-price.ts`). The panel fills it with the listing's
   last daily close when the app has its bars (`private-ideas.ts` `lastDailyClose`, the price a private idea reads);
   the website, which has no bars for those listings, asks for it. Both check it as the hub does, show such an idea
   as "price stated by the author, not tracked", and word the hub's 400 and 503 plainly.
2. **A backtest's `files_version` was never returned.** The hub now answers it on `post.backtest` (REQ-COM-031), and
   the fork already sends it with each file request.
3. **Configuration risk of `MDH_PUBLIC_URL`.** The hub documents the cookie's `Origin` rule and its gateway warns at
   start when `MDH_PUBLIC_URL` is unset or not an origin.
4. **Out-of-date comment** on `/v1/screener/india/state`: corrected on the hub.
5. **Small type differences.** `Profile.curve[].result` is `number | null` in the fork's contract, and a point
   without a result is drawn grey on the profile page instead of as a loss. The fork checks a picture as the hub's
   `parseImage` does (WebP, PNG or JPEG, at most 1.5 MB decoded) before sending it, in the Community panel, the post
   editor, the snapshot upload (`chart-share.ts` `pictureUpload`) and `scripts/community-post.mjs` (REQ-COMC-021).

## Checked since the first audit

- **`src-tauri/src/hub_live.rs` and the snapshot cap.** It sends the list it is given; the shared poller gives it at
  most `SNAPSHOT_BATCH` (100) tickers per call, the hub's limit. No change needed.
- **Readers of `TickerInfo.market_cap`.** It is filled by `shape_info` in `src-tauri/src/hub_market.rs` and
  `crates/server/src/hub_market.rs` (₹ crore × 10^7, owner token only), by the US gateway in the currency's units, and
  left empty by the other sources. The one reader is the watchlist's details (`WatchlistDetail.tsx`, a compact
  number). The company page and the Markets list read the fundamentals' `market_cap`, which is ₹ crore and shown as
  crore (`croreText`); the stock panel's market cap comes from a broker plugin's quote, not from the hub. Every reader
  gets the unit it expects.
