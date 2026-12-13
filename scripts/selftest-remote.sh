#!/usr/bin/env bash
# Runs the "remote" UI self-test: a project whose remote has a commit more. The test asks for a
# pull and for another change on disk while files are open, one of them with unsaved changes.
# Usage: scripts/selftest-remote.sh [path/to/texio]   (SUITE=remote:realtime: with that engine)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
texio="${1:-$root/target/debug/texio}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
project="$work/project"
mkdir "$work/config" "$work/cache"

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git() { command git -c user.name=texio -c user.email=texio@example.org -c init.defaultBranch=main "$@"; }
cp -r "$root/tests/fixtures/sample-project" "$work/colleague"
git init -q --bare "$work/server"
cd "$work/colleague"
git init -q && git add . && git commit -qm "First"
git remote add origin "$work/server" && git push -qu origin main
git clone -q -b main "$work/server" "$project"
# two lines above the cursor, one in the file with unsaved changes, one in a file nobody opened
sed -i '1i % From a colleague\n% and one line more' main.tex
echo 'Theirs.' >> chapters/math.tex
echo '% new here' > chapters/later.tex
git add . && git commit -qm "Second" && git push -q
cd "$root"

wait_for() { until [ -e "$project/$1-now.tex" ]; do sleep 0.2; [ -d "$project" ] || exit 0; done; }
(
  wait_for pull && git -C "$project" pull -q --ff-only
  wait_for change && echo 'Theirs again.' >> "$project/chapters/math.tex"
  wait_for commit && echo '\newpage One page more.' >> "$project/chapters/math.tex"
  git -C "$project" commit -qam "Third"
) &

# (Qt on Windows writes its messages to the debugger otherwise)
export QT_FORCE_STDERR_LOGGING=1
TEXIO_SELFTEST="${SUITE:-remote}" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
  QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}" timeout 120 "$texio" "$project"
