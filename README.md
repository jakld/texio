<p align="center">
  <img src="assets/logo/texio-icon-light.svg" width="128" alt="texio logo">
</p>

<h1 align="center">texio</h1>

<p align="center">A modern LaTeX editor with live preview — written in Rust and Qt (cxx-qt).</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png">
    <img src="docs/screenshot-light.png" width="860" alt="texio: project files, LaTeX source and the typeset page side by side">
  </picture>
</p>

texio aims for the feature set people know from Kile and TeXstudio — editor and PDF side by side,
document structure, build log, SyncTeX — with a calm, modern interface and a preview that follows
you while you type.

> **Status:** preview (0.1), developed and used on Linux. The core workflow works; expect rough
> edges. The Windows version passes the automatic tests but has hardly been used by hand; macOS is
> untested.

## Download

The [latest release](https://github.com/jakld/texio/releases/latest) has

- **Linux** — `texio-x86_64.AppImage`: make it executable (`chmod +x`) and start it. The
  real-time engine is inside.
- **Windows** — `texio-…-setup.exe`. It is not signed, so Windows asks before it runs it.

Both need a TeX distribution: TeX Live or MiKTeX with `latexmk`, or Tectonic. Or
[build it from source](#building).

### Set it up as an app on Ubuntu or Debian

The AppImage runs on Ubuntu 22.04 and Debian 12 or newer. These steps put texio into the
application menu, so you never need the terminal to start it. Copy the blocks into a terminal once.

**1. What it needs** — a TeX distribution, and FUSE to open AppImages (most desktops have it):

```bash
sudo apt install fuse3 desktop-file-utils latexmk biber ghostscript lmodern \
  texlive-latex-recommended texlive-latex-extra texlive-fonts-recommended \
  texlive-xetex texlive-luatex texlive-bibtex-extra texlive-science texlive-pstricks
```

For languages other than English add their package, for example `texlive-lang-german`. If you
would rather have everything (several GB), install `texlive-full` instead.

**2. Install texio** — after downloading `texio-x86_64.AppImage` to `~/Downloads`
(in a localized system the folder may have another name):

```bash
install -D -m 755 ~/Downloads/texio-x86_64.AppImage ~/.local/bin/texio
```

**3. Menu entry and icon** — both are inside the AppImage:

```bash
cd "$(mktemp -d)"
~/.local/bin/texio --appimage-extract 'usr/share/*' > /dev/null
mkdir -p ~/.local/share/applications ~/.local/share/icons
cp -r squashfs-root/usr/share/icons/hicolor ~/.local/share/icons/
sed "s|^Exec=texio|Exec=$HOME/.local/bin/texio|" \
  squashfs-root/usr/share/applications/io.github.jakld.texio.desktop \
  > ~/.local/share/applications/io.github.jakld.texio.desktop
update-desktop-database ~/.local/share/applications
cd ~
```

texio is now in the application menu: press the Super key and type “texio”. Right-click the icon
to pin it to the dock. If it does not show up at once, log out and in again.

**4. Open `.tex` files with a double-click** (optional):

```bash
xdg-mime default io.github.jakld.texio.desktop text/x-tex
```

**Update** — texio tells you in the status bar when a new version is out. Download it, close texio
and repeat step 2; the menu entry stays. (Step 3 again brings a new icon along, if there is one.)

**Remove**:

```bash
rm ~/.local/bin/texio ~/.local/share/applications/io.github.jakld.texio.desktop
rm ~/.local/share/icons/hicolor/*/apps/io.github.jakld.texio.png
rm -r ~/.config/texio ~/.cache/texio   # settings and preview cache
```

## Features

- **Real-time preview** (Linux) — every keystroke is on the page within about 0.15 s,
  also deep inside a 144-page thesis. A XeTeX that takes snapshots of itself
  ([TeXpresso](https://github.com/let-def/texpresso)) goes back to the last snapshot before
  the edit and sets only what follows. When you stop typing for 1.5 s, the exact pages of the
  project's own engine replace them; the line you are editing stays where it is. A badge shows
  which of the two you are looking at.
- **Preview in its own window** — for a second screen: the button at the top right of the preview
  (or Ctrl+Shift+P) moves it out and back. The next start keeps your choice.
- **Exact preview** — sets only the chapter that was edited, from your *unsaved* buffers in a
  private cache directory, with the state (page number, counters, running heads, used
  acronyms, …) the last run had there; the rest of the document follows only if that state
  changes. The preamble is precompiled. A chapter of that thesis takes 0.6–1.6 s instead of
  5 s for the whole document. Contents lists and page references follow when you pause. This is
  also the live preview on Windows and wherever the real-time engine is missing. A half-typed
  command never blanks the preview.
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
- **Git marks** — new, changed and deleted lines since the last commit are marked beside the
  line numbers, also before you save; names of new, changed and deleted files are coloured in
  the project tree and on tabs. texio only reads the repository (with the installed `git`);
  committing and pushing stay in the tool you use for that.
- **News from the git remote** — when you open a project, texio asks its remote whether the branch
  has commits you do not have yet and says so in the status bar. Nothing is fetched or pulled.
  Without a network, or where git would have to ask for a password, nothing happens. Can be
  switched off in the settings.
- **Works beside other programs** — files that change on disk, after a `git pull` for example, are
  read again; the cursor stays in its line and undo brings the old text back. If you have unsaved
  changes in such a file, texio asks which version you want instead of overwriting either.
- **Design** — spacing and typography follow the macOS Human Interface Guidelines. Buttons and
  fields are pills, panes are rounded cards; soft shadows and tone separate them, not lines.
  Surfaces are solid (no translucency, no blur, no glass effects). Light and dark appearance.
- **Update notice** — once a day texio asks GitHub for the latest release and mentions a newer one
  in the status bar; a click opens its page. Nothing about you or your documents is sent, nothing
  is installed by itself, and the check can be switched off in the settings.
- **Linux and Windows** — native on both, with the title bar and the file dialogs of the system
  (on Linux through the desktop portal: Files in GNOME, the KDE dialog in Plasma).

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
| Preview in its own window and back | Ctrl+Shift+P |
| Settings | Ctrl+, |

## Repository layout

| Path | Contents |
|---|---|
| `crates/texio-core` | Document model, project/root-file detection, settings (no Qt) |
| `crates/texio-build` | Build runner, live builds (shadow dir, preamble format), log parser (no Qt) |
| `crates/texio-synctex` | SyncTeX reader for forward and inverse search (no Qt) |
| `crates/texio-realtime` | Real-time preview (Unix): drives TeXpresso's XeTeX (no Qt) |
| `crates/texio-app` | The Qt Quick application: cxx-qt bridges and QML |
| `assets/` | Logo, bundled fonts (Inter, JetBrains Mono), icons |
| `third_party/` | TeXpresso (submodule), our patches for it, licenses of third-party code |
| `docs/` | Screenshots |
| `packaging/` | Flatpak manifest, AppImage script, AppStream data, Windows installer |
| `tests/fixtures/` | Sample project and SyncTeX data used by tests |

## Building

```bash
git clone https://github.com/jakld/texio
cd texio
```

### Requirements

- Rust (stable, ≥ 1.88)
- Qt ≥ 6.8 with Qt Quick / QML development files
- A C++17 compiler
- For compiling documents: TeX Live or MiKTeX (`latexmk`), or Tectonic

**Debian / Ubuntu**

```bash
sudo apt install qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools qmake6 \
  qml6-module-qtquick-controls qml6-module-qtquick-layouts qml6-module-qtquick-templates \
  qml6-module-qtquick-dialogs qml6-module-qtquick-pdf \
  qt6-svg-plugins qt6-xdgdesktopportal-platformtheme libgl-dev
```

**Windows** — install Qt 6.8 (MSVC 2022 64-bit) with the Qt Online Installer or
[`aqtinstall`](https://github.com/miurahr/aqtinstall), then point `QMAKE` at its `qmake.exe`.

### Run

```bash
cargo test                    # core crates, no Qt required
cargo run --release -p texio-app   # the application
```

If `qmake` is not on your `PATH`, set `QMAKE=/path/to/qmake6`.

The engine of the real-time preview is built separately (not on Windows). Without it texio uses
the exact preview only.

```bash
sudo apt install pkg-config libfreetype-dev libharfbuzz-dev libgraphite2-dev \
  libfontconfig-dev libpng-dev libicu-dev
scripts/build-engine.sh       # fetches the submodule, builds target/engine/texpresso-xetex
```

A texio started from the build folder finds it there. Otherwise it looks next to itself and in
`PATH`, or takes the path in `TEXIO_RT_ENGINE`. It also needs `xdvipdfmx` (part of TeX Live).

#### Limits of the real-time pages

They are typeset by XeTeX, so line and page breaks can differ from pdfLaTeX until the exact
pages arrive. References, citations and contents are those of the last full build, and large
PNGs are shown at a reduced resolution. Documents that XeTeX cannot typeset get the exact
preview only. Both stages can be switched off in the settings.

## Packaging

Releases have the AppImage and the Windows installer; the Flatpak has not been published yet.

- **AppImage** — `packaging/linux/build-appimage.sh` (uses linuxdeploy and its Qt plugin).
- **Flatpak** — `packaging/linux/io.github.jakld.texio.yml`; generate `cargo-sources.json` with
  flatpak-cargo-generator first. TeX comes from the `org.freedesktop.Sdk.Extension.texlive`
  extension.
- **Windows** — `windeployqt` into `dist\`, then `iscc packaging\windows\texio.iss`.

The release workflow (`.github/workflows/release.yml`) builds the AppImage and the Windows
installer for every `v*` tag and attaches them to a draft release.

## License

texio is free software under the [GNU General Public License v3.0 or later](LICENSE).
The bundled fonts are under the SIL Open Font License 1.1 (see `assets/fonts/`). The real-time
engine combines [TeXpresso](https://github.com/let-def/texpresso) by Frédéric Bour (MIT) with
XeTeX, dvipdfmx (GPL-2.0-or-later) and others; [`third_party/README.md`](third_party/README.md)
lists them all.

## Development aids

```bash
texio path/to/project            # open a folder (or a file with its folder)
TEXIO_SELFTEST=1 texio <copy-of-tests/fixtures/sample-project>   # scripted UI self-test
TEXIO_SELFTEST=thesis texio <copy-of-tests/fixtures/thesis-project>   # biber, glossaries, PSTricks
TEXIO_SELFTEST=realtime texio <copy-of-tests/fixtures/thesis-project>   # typing, then exact pages
scripts/selftest-window.sh       # preview in a window of its own
scripts/selftest-update.sh       # notice of a new version, with a local server as GitHub
scripts/selftest-git.sh          # marks for changes, in a repository made for the test
scripts/selftest-remote.sh       # news from the git remote, files changed on disk
TEXIO_RT_ENGINE=$PWD/target/engine/texpresso-xetex cargo test -p texio-realtime -- --ignored
TEXIO_BENCH_MAIN=/path/root.tex cargo test -p texio-build --release bench_ -- --ignored --nocapture
TEXIO_SCREENSHOT=out.png TEXIO_COLOR_SCHEME=dark QT_QPA_PLATFORM=offscreen texio <project>
```

The self-test edits and saves files, so always run it on a copy of the fixture.
