#!/usr/bin/env bash
# Builds texio-x86_64.AppImage with linuxdeploy and its Qt plugin.
# Needs: a release build (QMAKE set), the real-time engine (scripts/build-engine.sh), and
# linuxdeploy-x86_64.AppImage plus linuxdeploy-plugin-qt-x86_64.AppImage on PATH or in $TOOLS
# (the release workflow downloads them). Run from the repository root.
set -euo pipefail

ROOT=$(pwd)
APPDIR=${APPDIR:-$ROOT/build/AppDir}
TOOLS=${TOOLS:-$ROOT/build/tools}
export PATH="$TOOLS:$PATH"

rm -rf "$APPDIR"
install -Dm755 target/release/texio "$APPDIR/usr/bin/texio"
# texio looks for the engine next to itself; linuxdeploy adds the libraries it needs.
install -Dm755 target/engine/texpresso-xetex "$APPDIR/usr/bin/texpresso-xetex"
install -Dm644 LICENSE target/engine/LICENSE.texpresso -t "$APPDIR/usr/share/licenses/texio"
install -Dm644 third_party/README.md "$APPDIR/usr/share/licenses/texio/THIRD_PARTY.md"
install -Dm644 assets/fonts/OFL.txt "$APPDIR/usr/share/licenses/texio/OFL-fonts.txt"
install -Dm644 packaging/linux/io.github.jakld.texio.metainfo.xml -t "$APPDIR/usr/share/metainfo"
for s in 16 32 48 64 128 256 512; do
  install -Dm644 "assets/logo/texio-$s.png" "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps/io.github.jakld.texio.png"
done

# The Qt plugin deploys QML imports found in our sources, including QtQuick.Pdf.
export QML_SOURCES_PATHS="$ROOT/crates/texio-app/qml"
export QMAKE=${QMAKE:-qmake6}
# (offscreen: for screenshots and self-tests of the finished AppImage)
export EXTRA_PLATFORM_PLUGINS="libqwayland-egl.so;libqwayland-generic.so;libqoffscreen.so"
# linuxdeploy's Qt plugin leaves out what draws in a Wayland window; without it texio does not
# start there.
EGL=wayland-graphics-integration-client/libqt-plugin-wayland-egl.so
install -Dm755 "$("$QMAKE" -query QT_INSTALL_PLUGINS)/$EGL" "$APPDIR/usr/plugins/$EGL"
export LDAI_OUTPUT=${LDAI_OUTPUT:-texio-x86_64.AppImage}

linuxdeploy-x86_64.AppImage \
  --appdir "$APPDIR" \
  --executable "$APPDIR/usr/bin/texpresso-xetex" \
  --deploy-deps-only "$APPDIR/usr/plugins/$EGL" \
  --desktop-file packaging/linux/io.github.jakld.texio.desktop \
  --icon-file assets/logo/texio-256.png \
  --icon-filename io.github.jakld.texio \
  --plugin qt \
  --output appimage

# the file dialogs of the desktop come through it (see main.rs)
test -e "$APPDIR/usr/plugins/platformthemes/libqxdgdesktopportal.so" ||
  { echo "Qt's desktop portal plugin is missing in the AppImage" >&2; exit 1; }
