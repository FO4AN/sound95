#!/usr/bin/env bash
# Runs tools/e2e-signin.js in a real debug build, twice. In between, the saved session
# is deleted. Usage: OUT=/some/dir tools/e2e-signin.sh
set -u
export OUT=${OUT:-$(mktemp -d)} MOCK_PORT=${MOCK_PORT:-17997}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
export E2E_SCRIPT="$ROOT/tools/e2e-signin.js"
node "$ROOT/tools/mock-soundcloud.mjs" > "$OUT.mock.log" 2>&1 &
trap 'kill $! 2>/dev/null' EXIT
export MOCK_LOG="$OUT.mock.log"
sleep 0.5
"$ROOT/tools/e2e.sh" | tee "$OUT.first.log"
rm -f "$OUT/cfg/com.fo4an.sound95/session.json"
[ -n "${APPDATA:-}" ] && rm -f "$(cygpath -u "$APPDATA")/com.fo4an.sound95/session.json"
KEEP=1 "$ROOT/tools/e2e.sh" | tee "$OUT.second.log"
grep -q '^RESULT failures=0' "$OUT.first.log" && grep -q '^RESULT failures=0' "$OUT.second.log"
