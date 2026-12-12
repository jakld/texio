<p align="center">
  <img src="assets/logo/texio-icon-light.svg" width="128" alt="texio logo">
</p>

<h1 align="center">texio</h1>

<p align="center">A modern LaTeX editor with live preview — written in Rust and Qt (cxx-qt).</p>

---

texio aims for the feature set people know from Kile and TeXstudio — editor and PDF side by side,
document structure, build log, SyncTeX — with a calm, modern interface and a preview that follows
you while you type.

> **Status:** preview (0.1). The core workflow works; expect rough edges.

## Features

- **Live preview** — after a short typing pause (250 ms by default) the document is rebuilt
  from your *unsaved* buffers in a private cache directory: the preamble is precompiled once
  (mylatexformat), each update is a single engine pass, and a second pass only runs when
  labels or the table of contents changed. Typical latency on a small document is
  0.5–1 s from keystroke to updated PDF. A half-typed command never blanks the preview;
  the last good PDF stays until the document compiles again. The preview starts from the
  last full build's bibliography, glossaries and cross-references, and reads flattened
  stand-ins of PNGs with transparency (pdfTeX re-encodes those on every run; a 144-page
  thesis with ~50 screenshots updates in about 5 s instead of 13 s).
- **Builds** — pdfLaTeX, XeLaTeX and LuaLaTeX through `latexmk` (bibliography with biber or
  BibTeX, `makeglossaries` for the `glossaries` package), or Tectonic. PSTricks drawings for
  `pst-pdf` are made with latex → dvips → ps2pdf before a pdfLaTeX build when they changed.
  Errors and warnings appear in a problems list that jumps to the source line.
- **Projects** — the main document need not be called `main.tex` and may sit in a subfolder
  (`docs/thesis.tex`) with its preamble in an `\input` file: texio picks the root document
  (one with `\begin{document}`) that a Makefile or latexmkrc names or that was built
  before. `% !TEX root = …` and “Use as Main File” (remembered per project) override it.
- **SyncTeX** — Ctrl+click (or Ctrl+Alt+J) in the editor shows the line in the PDF;
  Ctrl+click or double-click in the PDF opens the source.
- **Completion** — commands, environments (`\begin` adds the matching `\end`), labels in
  `\ref`-like commands, BibTeX keys in `\cite`-like commands and glossary/acronym keys in
  `\gls`/`\acrshort`-like commands, including your own `\newcommand`s.
- **Editor** — tabs, LaTeX highlighting, line numbers, auto-indent, comment toggle, brace
  pairing, find and replace, project tree, outline across `\input`/`\include`.
- **Design** — shapes, spacing and typography follow the macOS Human Interface Guidelines;
  surfaces are solid (no translucency, no blur, no glass effects). Light and dark appearance.
- **Linux and Windows** — native builds for both; AppImage, Flatpak and a Windows installer.

### Keyboard shortcuts

| Action | Shortcut |
|---|---|
| Build (saves first) / stop | Ctrl+B / Ctrl+Shift+B |
| Show line in PDF | Ctrl+Alt+J or Ctrl+click |
| Complete | Ctrl+Space |
| Find / replace | Ctrl+F / Ctrl+H |
| Comment line | Ctrl+/ |
| Open folder / file / new file | Ctrl+Shift+O / Ctrl+O / Ctrl+N |
| Save / save as / close tab | Ctrl+S / Ctrl+Shift+S / Ctrl+W |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Sidebar / problems panel / preview | Ctrl+Alt+S / Ctrl+J / Ctrl+Alt+P |
| Settings | Ctrl+, |

## Repository layout

| Path | Contents |
|---|---|
| `crates/texio-core` | Document model, project/root-file detection, settings (no Qt) |
| `crates/texio-build` | Build runner, live builds (shadow dir, preamble format), log parser (no Qt) |
| `crates/texio-synctex` | SyncTeX reader for forward and inverse search (no Qt) |
| `crates/texio-realtime` | Real-time preview on Linux and macOS: drives TeXpresso's XeTeX (no Qt, not used by the app yet) |
| `crates/texio-app` | The Qt Quick application: cxx-qt bridges and QML |
| `assets/` | Logo, bundled fonts (Inter, JetBrains Mono), icons |
| `third_party/` | TeXpresso (MIT, submodule) and our patches for it |
| `packaging/` | Flatpak manifest, AppImage script, AppStream data, Windows installer |
| `tests/fixtures/` | Sample project and SyncTeX data used by tests |

## Building

### Requirements

- Rust (stable, ≥ 1.88)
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

The engine of the real-time preview is built separately (Linux and macOS; needs the
development files of FreeType, HarfBuzz, Graphite2, Fontconfig, libpng and ICU):

```bash
scripts/build-engine.sh       # → target/engine/texpresso-xetex
cargo test -p texio-realtime --test engine -- --ignored   # needs the engine and TeX Live
```

## Packaging

- **AppImage** — `packaging/linux/build-appimage.sh` (uses linuxdeploy and its Qt plugin).
- **Flatpak** — `packaging/linux/io.github.jakld.texio.yml`; generate `cargo-sources.json` with
  flatpak-cargo-generator first. TeX comes from the `org.freedesktop.Sdk.Extension.texlive`
  extension.
- **Windows** — `windeployqt` into `dist\`, then `iscc packaging\windows\texio.iss`.

The release workflow (`.github/workflows/release.yml`) builds the AppImage and the Windows
installer for every `v*` tag and attaches them to a draft release.

## License

texio is free software under the [GNU General Public License v3.0 or later](LICENSE).
Bundled fonts are licensed under the SIL Open Font License 1.1 (see `assets/fonts/`).

## Development aids

```bash
texio path/to/project            # open a folder (or a file with its folder)
TEXIO_SELFTEST=1 texio <copy-of-tests/fixtures/sample-project>   # scripted UI self-test
TEXIO_SELFTEST=thesis texio <copy-of-tests/fixtures/thesis-project>   # biber, glossaries, PSTricks
TEXIO_BENCH_MAIN=/path/root.tex cargo test -p texio-build --release bench_ -- --ignored --nocapture
TEXIO_SCREENSHOT=out.png TEXIO_COLOR_SCHEME=dark QT_QPA_PLATFORM=offscreen texio <project>
```

The self-test edits and saves files, so always run it on a copy of the fixture.
