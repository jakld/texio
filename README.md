<p align="center">
  <img src="assets/logo/texio-icon-light.svg" width="128" alt="texio logo">
</p>

<h1 align="center">texio</h1>

<p align="center">A modern LaTeX editor with live preview — written in Rust and Qt (cxx-qt).</p>

---

texio aims for the feature set people know from Kile and TeXstudio — editor and PDF side by side,
document structure, build log, SyncTeX — with a calm, modern interface and a preview that follows
you while you type.

> **Status:** early development. Editing works; building and the live preview are in progress.

## Goals

- **Live preview** — debounced background compiles with a cached, precompiled preamble; only
  changed pages are re-rendered, the last good PDF stays visible when a build fails.
- **Modern, functional design** — shapes, spacing and typography follow the macOS Human Interface
  Guidelines; surfaces are solid (no translucency, no blur, no glass effects).
- **Linux and Windows** — native builds for both.
- **Your TeX** — uses your TeX Live / MiKTeX installation via `latexmk`, with
  [Tectonic](https://tectonic-typesetting.github.io/) as a bundled fallback.

## Repository layout

| Path | Contents |
|---|---|
| `crates/texio-core` | Document model, project/root-file detection, settings (no Qt) |
| `crates/texio-build` | Engine profiles, preamble cache, build drivers, log parser (no Qt) |
| `crates/texio-app` | The Qt Quick application: cxx-qt bridges and QML |
| `assets/` | Logo, bundled fonts (Inter, JetBrains Mono), icons |

## Building

### Requirements

- Rust (stable, ≥ 1.85)
- Qt ≥ 6.8 with Qt Quick / QML development files
- A C++17 compiler
- For compiling documents: TeX Live or MiKTeX (`latexmk`), or Tectonic

**Debian / Ubuntu**

```bash
sudo apt install qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools qmake6 \
  qml6-module-qtquick-controls qml6-module-qtquick-layouts qml6-module-qtquick-templates qml6-module-qtquick-pdf \
  qt6-svg-plugins libgl-dev
```

**Windows** — install Qt 6.8 (MSVC 2022 64-bit) with the Qt Online Installer or
[`aqtinstall`](https://github.com/miurahr/aqtinstall), then point `QMAKE` at its `qmake.exe`.

### Run

```bash
cargo test                    # core crates, no Qt required
cargo run -p texio-app        # the application
```

If `qmake` is not on your `PATH`, set `QMAKE=/path/to/qmake6`.

## License

texio is free software under the [GNU General Public License v3.0 or later](LICENSE).
Bundled fonts are licensed under the SIL Open Font License 1.1 (see `assets/fonts/`).

## Development aids

```bash
texio path/to/project            # open a folder (or a file with its folder)
TEXIO_SELFTEST=1 texio <copy-of-tests/fixtures/sample-project>   # scripted UI self-test
TEXIO_SCREENSHOT=out.png TEXIO_COLOR_SCHEME=dark QT_QPA_PLATFORM=offscreen texio <project>
```

The self-test edits and saves files, so always run it on a copy of the fixture.
