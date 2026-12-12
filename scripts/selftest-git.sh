#!/usr/bin/env bash
# Runs the "git" UI self-test: makes a repository from the sample project, changes a few files,
# starts texio on it and commits when the test asks for it.
# Usage: scripts/selftest-git.sh [path/to/texio]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
texio="${1:-$root/target/debug/texio}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
project="$work/project"
cp -r "$root/tests/fixtures/sample-project" "$project"
mkdir "$work/config" "$work/cache"

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git() { command git -C "$project" -c user.name=texio -c user.email=texio@example.org "$@"; }
printf 'An old chapter.\n' > "$project/chapters/old.tex"
git init -q
git add .
git commit -qm "First"
rm "$project/chapters/old.tex"
printf 'Not added yet.\n' > "$project/notes.tex"

# the test saves this file to ask for a commit
(
  until [ -e "$project/commit-now.tex" ]; do sleep 0.2; [ -d "$project" ] || exit 0; done
  git add -A && git commit -qm "Second"
) &

# (Qt on Windows writes its messages to the debugger otherwise)
export QT_FORCE_STDERR_LOGGING=1
TEXIO_SELFTEST=git XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
  QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}" timeout 120 "$texio" "$project"
