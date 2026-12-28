#!/usr/bin/env bash
# The browser version and the desktop app's hub client against a running market data hub, end to end.
# See README.md here. Brings the hub's e2e stack up (native processes by default), runs the web server binary and
# drives it (web.mjs), runs the desktop client's test (src-tauri/src/hub_e2e.rs), and tears everything down.
#
#   scripts/e2e-hub/run.sh
#
# Settings (environment):
#   MDH_HUB_DIR      the market-data-hub checkout (default: ../../market-data-hub-supertrader from this repo)
#   MDH_E2E_NATIVE   1 (default): the hub's stores as local processes; 0: its Docker containers
#   E2E_WORK         scratch folder (default: a new temporary one, removed at the end)
#   E2E_KEEP=1       leave the stack running and the scratch folder in place
#   E2E_BUILD=1      rebuild the server binary and the web app even when built
#   E2E_WEB_IMAGE    the web server as this image in a container (e.g. opentrader-web:e2e, built from
#                    src-tauri/crates/server/Dockerfile) instead of the binary; needs MDH_E2E_NATIVE=0 (the hub's
#                    Docker network). See README.md.
#   E2E_HUB_RUNNING=1 use the hub stack already up on the e2e ports (MDH_E2E_WORK its scratch folder): no up/down here
#   E2E_HUB_DATA     seed (default): the checks of the stack's seed values; real: the stack holds real data
#                    (market-data-hub deploy/tests/e2e/dhan-batch.sh with DHAN_BATCH_KEEP=1), so the seed-only values
#                    (the seeded quote, INFY's correction time, the closed XYZ, the Muhurat row) are checked by shape
#   E2E_FUNDAMENTALS_SOURCE  the owner's hub ClickHouse container whose fundamentals rows are copied, read only, into
#                    the stack for the company page's checks (default market-data-clickhouse-1; absent: skipped)
#   E2E_FUNDAMENTALS_SEED=0  do not copy them
#   OT_GATEWAY_TOKEN the OpenTrader gateway's token: US listings checked too (the web server's against the real gateway,
#                    and the desktop crate's gated test). Passed through the environment only; cargo never sees it
#                    under the name build.rs would compile in.
set -euo pipefail
FORK=$(cd "$(dirname "$0")/../.." && pwd)
HUB=${MDH_HUB_DIR:-$(cd "$FORK/../.." && pwd)/market-data-hub-supertrader}
[[ -x $HUB/deploy/tests/e2e/stack.sh ]] || { echo "e2e-hub: no hub checkout at $HUB (set MDH_HUB_DIR)" >&2; exit 2; }
WORK=${E2E_WORK:-$(mktemp -d "${TMPDIR:-/tmp}/ot-e2e-hub.XXXXXX")}
mkdir -p "$WORK"
RUNNING=${E2E_HUB_RUNNING:-0}
export E2E_HUB_DATA=${E2E_HUB_DATA:-seed}
[[ $E2E_HUB_DATA == seed || $E2E_HUB_DATA == real ]] || { echo "e2e-hub: E2E_HUB_DATA must be seed or real" >&2; exit 2; }
if [[ $RUNNING == 1 ]]; then
  [[ -n ${MDH_E2E_WORK:-} ]] || { echo "e2e-hub: E2E_HUB_RUNNING=1 needs MDH_E2E_WORK (the running stack's folder)" >&2; exit 2; }
  export MDH_E2E_NATIVE=${MDH_E2E_NATIVE:-1}
else
  export MDH_E2E_NATIVE=${MDH_E2E_NATIVE:-1} MDH_E2E_WORK=$WORK/hub
fi
log() { echo "e2e-hub: $*"; }

cleanup() {
  [[ ${E2E_KEEP:-0} == 1 ]] && { log "kept: stack up, scratch $WORK"; return; }
  [[ $RUNNING == 1 ]] || bash "$HUB/deploy/tests/e2e/stack.sh" down >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

if [[ -n ${E2E_WEB_IMAGE:-} ]]; then
  [[ $MDH_E2E_NATIVE == 0 ]] || { echo "e2e-hub: E2E_WEB_IMAGE needs MDH_E2E_NATIVE=0 (the hub's Docker network)" >&2; exit 2; }
  docker image inspect "$E2E_WEB_IMAGE" >/dev/null 2>&1 || { echo "e2e-hub: no image $E2E_WEB_IMAGE (docker build -f src-tauri/crates/server/Dockerfile -t $E2E_WEB_IMAGE .)" >&2; exit 2; }
elif [[ ${E2E_BUILD:-0} == 1 || ! -x $FORK/src-tauri/target/release/opentrader-server ]]; then
  log "building the web server"
  (cd "$FORK/src-tauri" && env -u OPENTRADER_GATEWAY_TOKEN cargo build --release -p opentrader-server)
fi
if [[ -z ${E2E_WEB_IMAGE:-} ]] && [[ ${E2E_BUILD:-0} == 1 || ! -f $FORK/dist-web/index.html ]]; then
  log "building the web app"
  (cd "$FORK" && npm run build:web)
fi

if [[ $RUNNING == 1 ]]; then
  curl -sf http://127.0.0.1:25089/healthz >/dev/null && curl -sf http://127.0.0.1:25088/healthz >/dev/null \
    || { echo "e2e-hub: E2E_HUB_RUNNING=1 but no hub stack answers on 25088/25089" >&2; exit 2; }
  log "the running hub stack ($E2E_HUB_DATA data)"
else
  log "hub stack up ($HUB)"
  bash "$HUB/deploy/tests/e2e/stack.sh" up
fi
# Real companies' fundamentals for the company page's checks (seed-fundamentals.sh): copied read-only from the owner's
# hub ClickHouse when it is on this computer (E2E_FUNDAMENTALS_SOURCE); else those checks use the seed's RELIANCE.
export E2E_FUNDAMENTALS=0
if [[ ${E2E_FUNDAMENTALS_SEED:-1} == 1 ]]; then
  if PG_BIN=${PG_BIN:-/Library/PostgreSQL/18/bin} bash "$FORK/scripts/e2e-hub/seed-fundamentals.sh" http://127.0.0.1:25123 "postgres://mdh:mdh@127.0.0.1:25432/mdh?sslmode=disable"; then
    E2E_FUNDAMENTALS=1
  else
    log "fundamentals: SKIPPED the real companies (no source ClickHouse); the seed's NSE:RELIANCE is checked instead"
  fi
fi
# RELIANCE's instrument token on the stack (the seed's 2885, Dhan's real 200002885): the subject the NATS checks publish on
RELIANCE_TOKEN=$(curl -sf http://127.0.0.1:25123/ --data-binary "SELECT instrument_token FROM ohlcv_in.instruments_latest WHERE exchange = 'NSE' AND tradingsymbol = 'RELIANCE'" || true)
export E2E_RELIANCE_TOKEN=${RELIANCE_TOKEN:-2885}

status=0
log "web: the server against the hub"
E2E_WORK=$WORK node "$FORK/scripts/e2e-hub/web.mjs" || status=1

if [[ -f $WORK/desktop-user.json ]]; then
  log "desktop: the app's hub client against the hub"
  user=$(node -p "require('$WORK/desktop-user.json').email")
  pass=$(node -p "require('$WORK/desktop-user.json').password")
  (cd "$FORK/src-tauri" && OPENTRADER_E2E_HUB=http://127.0.0.1:25088 OPENTRADER_E2E_USER=$user OPENTRADER_E2E_PASSWORD=$pass \
    OPENTRADER_E2E_NATS=127.0.0.1:25422 OPENTRADER_E2E_DATA=$E2E_HUB_DATA OPENTRADER_E2E_RELIANCE_TOKEN=$E2E_RELIANCE_TOKEN \
    OPENTRADER_E2E_OWNER=admin@e2e.test OPENTRADER_E2E_OWNER_PASSWORD=admin-password-e2e-22 \
    OPENTRADER_E2E_COMPANY=$([[ $E2E_FUNDAMENTALS == 1 ]] && echo NSE:ABB || echo NSE:RELIANCE) env -u OPENTRADER_GATEWAY_TOKEN cargo test --lib hub_e2e -- --ignored --nocapture) || status=1
else
  log "desktop: skipped (the web run made no user)"; status=1
fi
if [[ -f $WORK/market-token ]]; then
  log "web server crate: the hub's Market API as the browser version reads it (india_e2e.rs)"
  (cd "$FORK/src-tauri" && OPENTRADER_E2E_MARKET=http://127.0.0.1:25089 OPENTRADER_E2E_MARKET_TOKEN=$(cat "$WORK/market-token") \
    OPENTRADER_E2E_DATA=$E2E_HUB_DATA env -u OPENTRADER_GATEWAY_TOKEN cargo test -p opentrader-server india_e2e -- --ignored --nocapture) || status=1
fi
if [[ -n ${OT_GATEWAY_TOKEN:-} ]]; then
  log "desktop: US listings through the real gateway"
  (cd "$FORK/src-tauri" && env -u OPENTRADER_GATEWAY_TOKEN cargo test -p opentrader-core --lib gateway_us_e2e -- --ignored --nocapture) || status=1
fi
[[ $status == 0 ]] && log "all green" || log "FAILED"
exit $status
