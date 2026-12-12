#!/usr/bin/env bash
# Runs the "window" UI self-tests: the preview in a window of its own, and whether it is there
# again after the next start. Needs TeX Live like the "thesis" suite.
# Usage: scripts/selftest-window.sh [path/to/texio]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
texio="${1:-$root/target/debug/texio}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -r "$root/tests/fixtures/thesis-project" "$work/project"
mkdir "$work/config" "$work/cache"
# two screens side by side
echo '{"screens": [{"name": "left", "x": 0, "y": 0, "width": 1920, "height": 1080},
  {"name": "right", "x": 1920, "y": 0, "width": 1920, "height": 1080}]}' > "$work/screens.json"
export QT_FORCE_STDERR_LOGGING=1
for suite in window window:restore; do
  echo "== $suite"
  TEXIO_SELFTEST="$suite" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
    QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen:configfile=$work/screens.json}" timeout 170 "$texio" "$work/project" 2>&1 | tee "$work/out"
  grep -q "SELFTEST OK" "$work/out"
done
echo "window self-tests OK"
