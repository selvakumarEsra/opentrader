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
   screener state with ETag and 304; `/hub-stream/rt` receiving a trade, bar and quote published to NATS on
   `mdh.rt.dhan.2885.<kind>` (and 403 without `stream:rt`); account sync between two sessions of one user and the
   account's copy deleted; the Community through `/api/community` (post, reply, the live room, the hub's 4401); usage
   events landing in ClickHouse `app_events.events`; an admin deleting a user (their web session ends, their post
   shows "deleted user"); sign-out.
3. `src-tauri/src/hub_e2e.rs` (an ignored test run with `--ignored`): the desktop app's hub client — loopback sign-in
   with the portal's login and consent scripted, the Market API client, account sync's calls and the live task on
   the hub's real-time stream fed through NATS.

Everything it starts is stopped at the end, and its scratch folder removed (`E2E_KEEP=1` keeps them).

```sh
scripts/e2e-hub/run.sh                     # needs: the hub checkout beside this one (or MDH_HUB_DIR), Go, goose,
                                           # Postgres 18 binaries (PG_BIN), clickhouse, nats-server, Node, cargo
```

Not covered: US listings (the OpenTrader gateway's token is not part of the run; set `OPENTRADER_GATEWAY_TOKEN` to
include it, and `/api/health` is then expected to answer 200), and the desktop app's windows (no GUI).
