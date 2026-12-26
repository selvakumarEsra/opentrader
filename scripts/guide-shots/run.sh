#!/usr/bin/env bash
# The hub site's user-guide screenshots, taken in this repo's browser version against a market data hub of its own.
# See README.md here. Brings the hub's e2e stack up (native processes), seeds NSE bars (seed.mjs), runs the web server
# binary behind a local TLS front (env.mjs), drives Chrome through each screen (shots.mjs + recipes.mjs), writes WebP
# files and tears everything down.
#
#   scripts/guide-shots/run.sh [name ...]       (no name: every screenshot)
#
# Settings (environment):
#   MDH_HUB_DIR          the market-data-hub checkout (default: ../../market-data-hub-supertrader from this repo)
#   GUIDE_DEST           where the WebP files go (default: $MDH_HUB_DIR/webapp/site/src/assets/guide)
#   GUIDE_SOURCE_URL     a hub to read real NSE bars from, with GUIDE_SOURCE_TOKEN (an mdh_live_ token, rest:read IN);
#                        without them the bars are a synthetic walk
#   GUIDE_TO             the last day of bars (default: yesterday, India time)
#   GUIDE_WORK           scratch folder (default: a new temporary one, removed at the end)
#   GUIDE_STACK          the stack script (default: $MDH_HUB_DIR/deploy/tests/e2e/stack.sh); its ports must match
#                        GUIDE_PORTAL/GUIDE_GATEWAY/GUIDE_CH/GUIDE_PG_DSN (defaults: the stack's 25088/25089/25123/25432)
#   GUIDE_KEEP=1         leave the stack, the server and the scratch folder in place
#   CARGO_TARGET_DIR     where the server binary is built (default: the repo's src-tauri/target)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
FORK=$(cd "$HERE/../.." && pwd)
HUB=${MDH_HUB_DIR:-$(cd "$FORK/../.." && pwd)/market-data-hub-supertrader}
STACK=${GUIDE_STACK:-$HUB/deploy/tests/e2e/stack.sh}
[[ -x $STACK ]] || { echo "guide-shots: no stack script at $STACK (set MDH_HUB_DIR)" >&2; exit 2; }
DEST=${GUIDE_DEST:-$HUB/webapp/site/src/assets/guide}
WORK=${GUIDE_WORK:-$(mktemp -d "${TMPDIR:-/tmp}/ot-guide-shots.XXXXXX")}
mkdir -p "$WORK"
export GUIDE_WORK=$WORK MDH_E2E_NATIVE=1 MDH_E2E_WORK=$WORK/hub GUIDE_USER_EMAIL=${GUIDE_USER_EMAIL:-trader@example.com}
export GUIDE_PORTAL=${GUIDE_PORTAL:-http://127.0.0.1:25088} GUIDE_GATEWAY=${GUIDE_GATEWAY:-http://127.0.0.1:25089}
export GUIDE_CH=${GUIDE_CH:-http://127.0.0.1:25123} GUIDE_PG_DSN=${GUIDE_PG_DSN:-postgres://mdh:mdh@127.0.0.1:25432/mdh?sslmode=disable}
TARGET=${CARGO_TARGET_DIR:-$FORK/src-tauri/target}
export GUIDE_SERVER_BIN=$TARGET/release/opentrader-server GUIDE_STATIC_DIR=$WORK/dist-web
log() { echo "guide-shots: $*"; }

ENV_PID=
cleanup() {
  [[ -n $ENV_PID ]] && kill "$ENV_PID" 2>/dev/null || true
  [[ ${GUIDE_KEEP:-0} == 1 ]] && { log "kept: stack up, scratch $WORK"; return; }
  bash "$STACK" down >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

[[ -d $HERE/node_modules/playwright ]] || (cd "$HERE" && npm install --no-audit --no-fund --no-package-lock --silent)
log "building the web server"
(cd "$FORK/src-tauri" && CARGO_TARGET_DIR=$TARGET cargo build --release -p opentrader-server)
# the web build with its alerts switch on (REQ-WEBB-019): the guide's Alerts page shows the same alerts as the desktop app
log "building the web app (alerts on) into $WORK/dist-web"
(cd "$FORK" && VITE_ALERTS_ENABLED=1 node --max-old-space-size=6144 node_modules/vite/bin/vite.js build --mode web --outDir "$WORK/dist-web" --emptyOutDir >"$WORK/web-build.log" 2>&1)

log "hub stack up"
bash "$STACK" up
node "$HERE/seed.mjs"

node "$HERE/env.mjs" >"$WORK/env.log" 2>&1 &
ENV_PID=$!
for _ in $(seq 1 120); do [[ -f $WORK/session.json ]] && break; kill -0 $ENV_PID 2>/dev/null || { cat "$WORK/env.log"; exit 1; }; sleep 0.5; done
[[ -f $WORK/session.json ]] || { cat "$WORK/env.log"; exit 1; }

status=0
GUIDE_OUT=$WORK/shots node "$HERE/shots.mjs" "$@" || status=1

log "WebP into $DEST"
mkdir -p "$DEST"
for f in "$WORK"/shots/*.png; do
  n=$(basename "$f" .png)
  [[ $n == _failed-* ]] && continue
  w=$(sips -g pixelWidth "$f" 2>/dev/null | awk '/pixelWidth/ {print $2}' || true)
  # a whole window (2912 px at the 2x scale) is kept at 1456 px wide; a part keeps its 2x pixels
  if [[ ${w:-0} -gt 2000 ]]; then cwebp -quiet -q 82 -resize 1456 0 "$f" -o "$DEST/$n.webp"; else cwebp -quiet -q 86 "$f" -o "$DEST/$n.webp"; fi
done
[[ $status == 0 ]] && log "done" || log "some screenshots FAILED (see above)"
exit $status
