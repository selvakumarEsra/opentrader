# End to end against a running market data hub

`run.sh` checks the fork's hub features against the real hub, both sides running on this computer:

1. The hub's e2e stack (`market-data-hub` `deploy/tests/e2e/stack.sh up`, native mode: Postgres, ClickHouse,
   NATS and a fake S3 as local processes, the portal on `:25088`, the gateway on `:25089`), seeded.
2. `web.mjs`: makes users through the portal's admin API (with and without the `web`, `stream:rt`,
   `community:rw` and `sync:rw` app scopes), makes the server's own hub token (`rest:read`, IN), and starts this
   repo's web server binary with the environment names of the hub's
   `deploy/docker-compose.opentrader-web.prod.yml`. Its public origin is `https://app.e2e.test`, registered at the
   hub as the `opentrader-web` redirect `https://app.e2e.test/auth/callback`; the scripted browser (cookies, no
   redirects followed) maps it to the server's local address, as the hub's tunnel maps `app.<hub host>`. It checks:
   sign-in through the portal's OAuth and consent (and a user without `web` refused); `/hub/market/v1/…` for
   `NSE:RELIANCE` (details, snapshot with quote, quote, bars, splits `corrected`, `X-Server-Time`); the India
   screener state with ETag and 304, and the Stock Screener's India market `hub:IN` (listed, scanned, its shown rows
   live, REQ-WEBB-023); `/hub-stream/rt` receiving a trade, bar and quote published to NATS on
   `mdh.rt.dhan.2885.<kind>` (and 403 without `stream:rt`); account sync between two sessions of one user and the
   account's copy deleted; the Community through `/api/community` (post, reply, the live room, the hub's 4401); usage
   events landing in ClickHouse `app_events.events`; an admin deleting a user (their web session ends, their post
   shows "deleted user"); sign-out.
   The company page's owner-only reads (`fundamentals` area, specs/fundamentals-view.md REQ-FUND-VIEW-014): the
   stack's admin (its `MDH_SCREENER_OWNERS`) reads a company and the Markets list through `/hub/v1/…`, a user who is
   not the owner gets the hub's 404 `not_found`, no session 401. Before it, `seed-fundamentals.sh` copies a few real
   companies' rows (NSE:ABB, ADANIPORTS, APOLLOHOSP), read only, from the owner's hub ClickHouse on this computer
   (`E2E_FUNDAMENTALS_SOURCE`, a Docker container) into the stack, never into this repository; without it the seed's
   NSE:RELIANCE is checked.
3. `src-tauri/crates/server/src/india_e2e.rs` (ignored, run with `--ignored` and the server's hub token web.mjs made):
   the hub's search rows, a closed listing's daily bars and the bulk snapshot as the browser version reads them.
4. `src-tauri/src/hub_e2e.rs` (an ignored test run with `--ignored`): the desktop app's hub client — loopback sign-in
   with the portal's login and consent scripted, the Market API client, account sync's calls and the live task on
   the hub's real-time stream fed through NATS.

Everything it starts is stopped at the end, and its scratch folder removed (`E2E_KEEP=1` keeps them).

```sh
scripts/e2e-hub/run.sh                     # needs: the hub checkout beside this one (or MDH_HUB_DIR), Go, goose,
                                           # Postgres 18 binaries (PG_BIN), clickhouse, nats-server, Node, cargo
```

## The image in a container

```sh
docker build -f src-tauri/crates/server/Dockerfile -t opentrader-web:e2e .    # after npm run build:web
MDH_E2E_NATIVE=0 E2E_WEB_IMAGE=opentrader-web:e2e scripts/e2e-hub/run.sh
```

The hub's stores in Docker (its `mdh-e2e-net` network), and the web server as the image in a container
`ot-e2e-web-<run>` on that network, with the settings of the hub's compose file (the image's static folder, a named
cache volume on `/data`, metrics on `0.0.0.0:9467`, ports published on 127.0.0.1). It reaches the gateway's Market API
at `host.docker.internal` (the hub's binaries run on this computer), as `http://gateway:8089` in production. The hub's
public origin must equal the portal's issuer (`http://127.0.0.1:25088` in this stack) for the browser and the server
alike: a forwarder container (`alpine:3.20` + socat) in the server container's network namespace makes it reach the
portal. Five more checks: the image's user, allocator setting and ports, the server process not root, and the compose
file's health check. Containers and volume are removed at the end.

## Real Indian data

The hub's `deploy/tests/e2e/dhan-batch.sh` loads real Dhan bars into the same stack (no seed). With
`DHAN_BATCH_KEEP=1` it leaves the stack up, and this suite runs against it:

```bash
E2E_HUB_RUNNING=1 E2E_HUB_DATA=real MDH_E2E_WORK=<the hub run's folder> scripts/e2e-hub/run.sh
```

`E2E_HUB_RUNNING=1` uses the running stack and neither starts nor stops it. `E2E_HUB_DATA=real` checks the seed's
own values by shape instead: the seeded quote (a closed day has none), INFY's correction time, the closed XYZ and
the Muhurat row. The NATS checks publish on RELIANCE's token as the stack holds it (200002885). The browser
version's headless check runs on the same stack: `GUIDE_WORK=<dir> node scripts/guide-shots/env.mjs &`, then
`GUIDE_WORK=<dir> node scripts/guide-shots/check-india.mjs`.

## US listings

```sh
OT_GATEWAY_TOKEN=... scripts/e2e-hub/run.sh       # with or without the container mode
```

With the OpenTrader gateway's token, `/api/health` is expected to answer 200 (and the compose health check to pass),
and the web server's US listings are checked against the real gateway as alice: search, ticker details of AAPL, daily,
1-, 5- and 60-minute bars, the snapshot, the events socket with a chart and a watchlist of AAPL — the server subscribes
the stream's `quote:AAPL` and bar channels and no `trade:` channel (REQ-UPS-015) — and the token in no answer nor the
server's log. Then the desktop crate's gated test (`src-tauri/crates/core/src/data/gateway_us_e2e.rs`) runs the same
against the gateway: `OT_GATEWAY_TOKEN=... cargo test -p opentrader-core --lib gateway_us_e2e -- --ignored`.

The token goes only through the environment: the server gets it as `OPENTRADER_GATEWAY_TOKEN` (`-e NAME` without a
value for the container), and cargo always runs without that name, which build.rs would compile into the binary. An
install's token (`oti1.…`) given as the server's token is used as is: the server registers no new install with it.

Not covered: the desktop app's windows (no GUI).
