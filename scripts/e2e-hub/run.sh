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

if [[ ${E2E_BUILD:-0} == 1 || ! -x $FORK/src-tauri/target/release/opentrader-server ]]; then
  log "building the web server"
  (cd "$FORK/src-tauri" && cargo build --release -p opentrader-server)
fi
if [[ ${E2E_BUILD:-0} == 1 || ! -f $FORK/dist-web/index.html ]]; then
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
    OPENTRADER_E2E_NATS=127.0.0.1:25422 cargo test --lib hub_e2e -- --ignored --nocapture) || status=1
else
  log "desktop: skipped (the web run made no user)"; status=1
fi
[[ $status == 0 ]] && log "all green" || log "FAILED"
exit $status
