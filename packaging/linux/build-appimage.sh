#!/usr/bin/env bash
# Builds texio-x86_64.AppImage with linuxdeploy and its Qt plugin.
# Needs: a release build (QMAKE set), and linuxdeploy-x86_64.AppImage plus
# linuxdeploy-plugin-qt-x86_64.AppImage on PATH or in $TOOLS (the release workflow
# downloads them). Run from the repository root.
set -euo pipefail

ROOT=$(pwd)
APPDIR=${APPDIR:-$ROOT/build/AppDir}
TOOLS=${TOOLS:-$ROOT/build/tools}
export PATH="$TOOLS:$PATH"

rm -rf "$APPDIR"
install -Dm755 target/release/texio "$APPDIR/usr/bin/texio"
install -Dm644 packaging/linux/io.github.jakld.texio.metainfo.xml -t "$APPDIR/usr/share/metainfo"
for s in 16 32 48 64 128 256 512; do
  install -Dm644 "assets/logo/texio-$s.png" "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps/io.github.jakld.texio.png"
done

# The Qt plugin deploys QML imports found in our sources, including QtQuick.Pdf.
export QML_SOURCES_PATHS="$ROOT/crates/texio-app/qml"
export QMAKE=${QMAKE:-qmake6}
export EXTRA_PLATFORM_PLUGINS="libqwayland-egl.so;libqwayland-generic.so"
export LDAI_OUTPUT=${LDAI_OUTPUT:-texio-x86_64.AppImage}

linuxdeploy-x86_64.AppImage \
  --appdir "$APPDIR" \
  --desktop-file packaging/linux/io.github.jakld.texio.desktop \
  --icon-file assets/logo/texio-256.png \
  --icon-filename io.github.jakld.texio \
  --plugin qt \
  --output appimage
