#!/usr/bin/env bash
# Runs tools/e2e.js in a real debug build against the mock SoundCloud server.
# Needs Hyprland for screenshots (hyprctl + grim). Usage:
#   OUT=/some/dir tools/e2e.sh
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${OUT:-$(mktemp -d)}
# tools/e2e-signin.sh starts the app a second time with KEEP, against its own mock
# server, whose log is MOCK_LOG.
mkdir -p "$OUT"; [ -n "${KEEP:-}" ] || { rm -rf "$OUT/cfg" "$OUT/data"; rm -f "$OUT"/*.png; }
touch "$OUT/started"
# The app's settings folder: XDG_CONFIG_HOME on Linux, %APPDATA% on Windows.
config=("$OUT/cfg/com.fo4an.sound95")
[ -n "${APPDATA:-}" ] && config+=("$(cygpath -u "$APPDATA" 2>/dev/null || printf '%s' "$APPDATA")/com.fo4an.sound95")
# A 403's reason, written during this run.
refusal_kept() {
  local dir
  for dir in "${config[@]}"; do
    [ "$dir/last-refusal.txt" -nt "$OUT/started" ] && grep -qs 'mock refusal' "$dir/last-refusal.txt" && return 0
  done
  return 1
}
failed=0
LOG=${MOCK_LOG:-$OUT/mock.log}
if [ -z "${MOCK_LOG:-}" ]; then
  node "$ROOT/tools/mock-soundcloud.mjs" > "$LOG" 2>&1 &
  MOCK=$!
  sleep 0.5
fi
trap 'kill ${MOCK:-} ${APP:-} 2>/dev/null' EXIT
BASE=http://127.0.0.1:${MOCK_PORT:-17996}
env XDG_CONFIG_HOME="$OUT/cfg" XDG_DATA_HOME="$OUT/data" SOUND95_API_BASE=$BASE SOUND95_LYRICS_BASE=$BASE SOUND95_SIGNIN_URL=$BASE/signin SOUND95_RENEW_URL=$BASE/robots.txt SOUND95_HOME_URL=$BASE/home \
  SOUND95_NO_BROWSER=1 SOUND95_TRACK_PAGE=$BASE/track-page SOUND95_UPDATE_URL=$BASE/update.json SOUND95_E2E="${E2E_SCRIPT:-$ROOT/tools/e2e.js}" GST_REGISTRY="$OUT/reg.bin" \
  "${SOUND95_BIN:-$ROOT/src-tauri/target/debug/sound95}" > "$OUT/app.log" 2>&1 &
APP=$!
shot() {
  sleep 0.4
  local at
  at=$(hyprctl clients -j | node -e "const c=JSON.parse(require('fs').readFileSync(0)).find(c=>c.pid===$APP);if(c)console.log(c.at[0]+','+c.at[1]+' '+c.size[0]+'x'+c.size[1])")
  [ -n "$at" ] && grim -g "$at" "$OUT/$1.png"
}
seen=${KEEP:+$(grep -c '^E2E ' "$LOG")}
seen=${seen:-0}
for _ in $(seq 1 1800); do
  sleep 0.1
  mapfile -t lines < <(grep '^E2E ' "$LOG" | tail -n +$((seen + 1)))
  for line in "${lines[@]}"; do
    seen=$((seen + 1))
    msg=${line#E2E }
    case $msg in
      SHOT\ *) shot "${msg#SHOT }" ;;
      REFUSAL)
        if refusal_kept; then
          echo 'PASS the reason for a refusal is kept'
        else
          echo 'FAIL the reason for a refusal is kept'
          failed=$((failed + 1))
        fi ;;
      RESULT*)
        # The app's count, plus this script's own checks.
        count=${msg#RESULT failures=}
        echo "RESULT failures=$((${count//[!0-9]/} + failed))"
        curl -s "$BASE/__log" > "$OUT/api.json"
        # tools/e2e-signin.sh starts it again, so it gets to close by itself.
        [ -n "${MOCK_LOG:-}" ] && for _ in $(seq 1 50); do kill -0 "$APP" 2>/dev/null || break; sleep 0.1; done
        exit 0 ;;
      *) echo "$msg" ;;
    esac
  done
done
echo "TIMEOUT"; tail -5 "$OUT/app.log"; curl -s "$BASE/__log" > "$OUT/api.json"
