#!/usr/bin/env bash
# Runs the "update" UI self-tests: a local server plays GitHub and announces version 99.1.0.
# Usage: scripts/selftest-update.sh [path/to/texio]   (Linux; needs python3)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
texio="${1:-$root/target/debug/texio}"
work="$(mktemp -d)"
trap 'kill "${server:-}" 2>/dev/null || true; rm -rf "$work"' EXIT
mkdir -p "$work/config/texio" "$work/cache" "$work/www"
cp -r "$root/tests/fixtures/sample-project" "$work/project"
settings="$work/config/texio/settings.toml"

start_server() {
  python3 -u - "$work/www" > "$work/port" 2> "$work/requests" <<'PY' &
import functools, http.server, sys
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=sys.argv[1])
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
print(server.server_port)
server.serve_forever()
PY
  server=$!
  until [ -s "$work/port" ]; do sleep 0.1; done
  export TEXIO_UPDATE_URL="http://127.0.0.1:$(cat "$work/port")/latest.json"
}
run() { # <suite> <questions expected so far>
  echo "== $1: $3"
  TEXIO_SELFTEST="$1" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
    QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}" timeout 60 "$texio" "$work/project" 2>&1 | tee "$work/out"
  asked="$(grep -c 'GET /latest.json' "$work/requests" || true)"
  [ "$asked" = "$2" ] || { echo "FAIL asked $asked times, expected $2"; exit 1; }
}
tomorrow() { sed -i 's/^update_checked_at = .*/update_checked_at = 1/' "$settings"; }

export QT_FORCE_STDERR_LOGGING=1
start_server
echo '{"tag_name": "v99.1.0"}' > "$work/www/latest.json"
run update 1 "the first start asks"
run update 1 "the next start remembers and does not ask again"
run update:dismiss 1 "the notice is dismissed"
run update:quiet 1 "and stays away"
tomorrow
run update:quiet 2 "also after asking again the next day"
echo '{"tag_name": "v0.0.1"}' > "$work/www/latest.json"
sed -i '/^dismissed_version/d' "$settings"; tomorrow
run update:quiet 3 "an older release is no news"
echo 'not JSON' > "$work/www/latest.json"; tomorrow
run update:quiet 4 "nor is an answer that makes no sense"
tomorrow
kill "$server"; wait "$server" 2>/dev/null || true
run update:quiet 4 "without a network nothing happens"
grep -q "^update_checked_at = 1$" "$settings" || { echo "FAIL being offline counted as an answer"; exit 1; }
# (desktop libraries may have something to say; texio and Qt's network code may not)
if grep -E "^(qml|texio|qt\.network)" "$work/out" | grep -vE "^qml: (PASS|SELFTEST OK)"; then echo "FAIL offline start printed something"; exit 1; fi
echo "update self-tests OK"
