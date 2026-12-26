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
#   OT_GATEWAY_TOKEN the OpenTrader gateway's token: US listings checked too (the web server's against the real gateway,
#                    and the desktop crate's gated test). Passed through the environment only; cargo never sees it
#                    under the name build.rs would compile in.
set -euo pipefail
FORK=$(cd "$(dirname "$0")/../.." && pwd)
HUB=${MDH_HUB_DIR:-$(cd "$FORK/../.." && pwd)/market-data-hub-supertrader}
[[ -x $HUB/deploy/tests/e2e/stack.sh ]] || { echo "e2e-hub: no hub checkout at $HUB (set MDH_HUB_DIR)" >&2; exit 2; }
WORK=${E2E_WORK:-$(mktemp -d "${TMPDIR:-/tmp}/ot-e2e-hub.XXXXXX")}
mkdir -p "$WORK"
export MDH_E2E_NATIVE=${MDH_E2E_NATIVE:-1} MDH_E2E_WORK=$WORK/hub
log() { echo "e2e-hub: $*"; }

cleanup() {
  [[ ${E2E_KEEP:-0} == 1 ]] && { log "kept: stack up, scratch $WORK"; return; }
  bash "$HUB/deploy/tests/e2e/stack.sh" down >/dev/null 2>&1 || true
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

log "hub stack up ($HUB)"
bash "$HUB/deploy/tests/e2e/stack.sh" up

status=0
log "web: the server against the hub"
E2E_WORK=$WORK node "$FORK/scripts/e2e-hub/web.mjs" || status=1

if [[ -f $WORK/desktop-user.json ]]; then
  log "desktop: the app's hub client against the hub"
  user=$(node -p "require('$WORK/desktop-user.json').email")
  pass=$(node -p "require('$WORK/desktop-user.json').password")
  (cd "$FORK/src-tauri" && OPENTRADER_E2E_HUB=http://127.0.0.1:25088 OPENTRADER_E2E_USER=$user OPENTRADER_E2E_PASSWORD=$pass \
    OPENTRADER_E2E_NATS=127.0.0.1:25422 env -u OPENTRADER_GATEWAY_TOKEN cargo test --lib hub_e2e -- --ignored --nocapture) || status=1
else
  log "desktop: skipped (the web run made no user)"; status=1
fi
if [[ -f $WORK/market-token ]]; then
  log "web server crate: the hub's Market API as the browser version reads it (india_e2e.rs)"
  (cd "$FORK/src-tauri" && OPENTRADER_E2E_MARKET=http://127.0.0.1:25089 OPENTRADER_E2E_MARKET_TOKEN=$(cat "$WORK/market-token") \
    env -u OPENTRADER_GATEWAY_TOKEN cargo test -p opentrader-server india_e2e -- --ignored --nocapture) || status=1
fi
if [[ -n ${OT_GATEWAY_TOKEN:-} ]]; then
  log "desktop: US listings through the real gateway"
  (cd "$FORK/src-tauri" && env -u OPENTRADER_GATEWAY_TOKEN cargo test -p opentrader-core --lib gateway_us_e2e -- --ignored --nocapture) || status=1
fi
[[ $status == 0 ]] && log "all green" || log "FAILED"
exit $status
