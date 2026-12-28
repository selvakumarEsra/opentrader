#!/usr/bin/env bash
# The desktop app's GUI test on macOS against a market data hub on this computer. See README.md here.
#
#   scripts/desktop-e2e/run.sh [steps.mjs args]
#
# Needs a running hub e2e stack seeded with NSE bars (scripts/guide-shots: stack.sh up + seed.mjs; portal :25088),
# its gateway started with MDH_COMMUNITY_ORIGINS=http://localhost:1420 (the dev server's origin calls the Community).
# Builds the app (debug, identifier com.opentrader.e2e), starts the Vite dev server on :1420 and the app with its test
# driver (OPENTRADER_E2E_DRIVER) in a home folder of its own, so the user's app data, settings, web view storage and
# keychain are never read or written. Runs steps.mjs, quits the app and removes the folder.
#
# Settings (environment):
#   DESKTOP_E2E_WORK   scratch folder (default: a new temporary one; removed at the end unless DESKTOP_E2E_KEEP=1)
#   DESKTOP_E2E_PORT   the driver's port (default 9231)
#   DESKTOP_E2E_HUB    the hub's portal (default http://127.0.0.1:25088)
#   OT_GATEWAY_TOKEN   the OpenTrader gateway's token (US listings); given to the app's process only, never written
#   CARGO_TARGET_DIR   where the app is built (default: the repo's src-tauri/target-e2e)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
FORK=$(cd "$HERE/../.." && pwd)
WORK=${DESKTOP_E2E_WORK:-$(mktemp -d "${TMPDIR:-/tmp}/ot-desktop-e2e.XXXXXX")}
PORT=${DESKTOP_E2E_PORT:-9231}
TARGET=${CARGO_TARGET_DIR:-$FORK/src-tauri/target-e2e}
APP_HOME=$WORK/home
export DESKTOP_E2E_WORK=$WORK DESKTOP_E2E_PORT=$PORT DESKTOP_E2E_HUB=${DESKTOP_E2E_HUB:-http://127.0.0.1:25088} DESKTOP_E2E_HOME=$APP_HOME
log() { echo "desktop-e2e: $*"; }
mkdir -p "$APP_HOME"

APP_PID= VITE_PID=
cleanup() {
  [[ -n $APP_PID ]] && kill "$APP_PID" 2>/dev/null || true
  [[ -n $VITE_PID ]] && kill "$VITE_PID" 2>/dev/null || true
  [[ ${DESKTOP_E2E_KEEP:-0} == 1 ]] && { log "kept: $WORK"; return; }
  rm -rf "$WORK"
}
trap cleanup EXIT

[[ $(uname) == Darwin ]] || { echo "desktop-e2e: macOS only (elsewhere the web view has a DevTools protocol)" >&2; exit 2; }
curl -fsS "$DESKTOP_E2E_HUB/.well-known/oauth-authorization-server" >/dev/null || { echo "desktop-e2e: no hub at $DESKTOP_E2E_HUB" >&2; exit 2; }
curl -fsS -o /dev/null -D - -X OPTIONS -H "Origin: http://localhost:1420" -H "Access-Control-Request-Method: GET" "$DESKTOP_E2E_HUB/community/me" | grep -qi "access-control-allow-origin: http://localhost:1420" ||
  { echo "desktop-e2e: the hub's Community does not allow http://localhost:1420 (restart its stack with MDH_COMMUNITY_ORIGINS=http://localhost:1420)" >&2; exit 2; }

log "building the app (debug, identifier com.opentrader.e2e)"
# The gateway token never reaches cargo (build.rs would compile it in).
(cd "$FORK/src-tauri" && env -u OPENTRADER_GATEWAY_TOKEN TAURI_CONFIG='{"identifier":"com.opentrader.e2e"}' CARGO_TARGET_DIR=$TARGET cargo build)

curl -fsS -o /dev/null http://localhost:1420/ 2>/dev/null && { echo "desktop-e2e: something already serves :1420" >&2; exit 2; }
log "dev server on :1420"
# The Community on, at the hub (REQ-HSI-010).
(cd "$FORK" && VITE_COMMUNITY_ENABLED=1 VITE_COMMUNITY_URL="$DESKTOP_E2E_HUB/community" exec npx vite --port 1420 --strictPort) >"$WORK/vite.log" 2>&1 &
VITE_PID=$!
for _ in $(seq 1 60); do curl -fsS -o /dev/null http://localhost:1420/ && break; sleep 0.5; done

# The app's saved state (its store file): past the first-run tips, the hub set, NSE and US symbols in the watchlist.
node "$HERE/seed-store.mjs"

log "the app (driver on 127.0.0.1:$PORT)"
# A debug build writes its bindings to ../src from where it starts: inside WORK, never the repo.
mkdir -p "$WORK/cwd"
cd "$WORK/cwd"
env -u OPENTRADER_GATEWAY_TOKEN HOME="$APP_HOME" CFFIXED_USER_HOME="$APP_HOME" OPENTRADER_CACHE_DIR="$APP_HOME/cache" \
  OPENTRADER_E2E_DRIVER=$PORT ${OT_GATEWAY_TOKEN:+OPENTRADER_GATEWAY_TOKEN="$OT_GATEWAY_TOKEN"} \
  "$TARGET/debug/opentrader" >"$WORK/app.log" 2>&1 &
APP_PID=$!

status=0
node "$HERE/steps.mjs" "$@" || status=1
[[ $status == 0 ]] && log "all green" || log "FAILED (app log: $WORK/app.log)"
exit $status
