#!/usr/bin/env bash
# Builds TeXpresso's XeTeX engine, the process behind the real-time preview, and puts it at
# target/engine/texpresso-xetex.
#
# Needs a C/C++ compiler, make, pkg-config and the development files of freetype2, harfbuzz,
# graphite2, fontconfig, libpng and ICU. MuPDF and SDL are only needed by TeXpresso's own
# viewer, which is not built.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
src="$root/third_party/texpresso"
out="${CARGO_TARGET_DIR:-$root/target}/engine"
work="$out/src"

if [ ! -f "$src/Makefile" ]; then
  git -C "$root" submodule update --init third_party/texpresso
fi

# Build in a patched copy, so the submodule stays clean. TeXpresso's makefiles do not track
# headers: start over when the pinned commit or a patch changes.
patches=("$root"/third_party/texpresso-patches/*.patch)
commit="$(git -C "$src" rev-parse HEAD)"
version="$commit $(cat "${patches[@]}" | git hash-object --stdin)"
if [ "$(cat "$work/.texio-version" 2>/dev/null || true)" != "$version" ]; then
  rm -rf "$work"
  mkdir -p "$work"
  git -C "$src" archive "$commit" | tar -x -C "$work"
  for patch in "${patches[@]}"; do
    patch -d "$work" -p1 --batch < "$patch"
  done
  echo "$version" > "$work/.texio-version"
fi

jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
[ -f "$work/Makefile.config" ] || make -C "$work" config
make -C "$work" -j"$jobs" texpresso-xetex

install -m 755 "$work/build/texpresso-xetex" "$out/texpresso-xetex"

# The license of TeXpresso, and the notices of the code it contains (see third_party/README.md).
{
  cat "$work/LICENSE"
  for file in engine/xetex-ext.c engine/xetex-synctex.c engine/teckit-Engine.cpp \
    dpx/dpx-pdfobj.c dpx/dpx-mt19937ar.c; do
    printf '\n\n==== %s ====\n\n' "$file"
    awk '/\/\*/ { seen = 1 } seen { print } seen && /\*\// { exit }' "$work/src/engine/$file"
  done
} > "$out/LICENSE.texpresso"
echo "Built $out/texpresso-xetex"
