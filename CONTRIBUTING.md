# Contributing to texio

## Code

- Logic lives in plain Rust crates (`texio-core`, `texio-build`, …) that build and test without Qt.
  `texio-app` only glues them to QML through cxx-qt.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test` must pass.

## Design rules

Spacing, typography and layout patterns follow the macOS Human Interface Guidelines; shapes are
softer and nothing is outlined. All values live in `crates/texio-app/qml/theme/Theme.qml` — use the tokens,
never literal numbers or colors in views.

- **Solid surfaces only.** No translucency, no blur, no vibrancy, no "glass" materials.
- **No outlines, no divider lines.** Buttons, fields, tabs and list rows are filled pills (radius =
  half the height). Layers are told apart by tone and a soft shadow. Only keyboard focus draws a ring.
- **Panes** are cards on the window (editor, problems) or lie on the window itself (sidebar, tabs,
  preview), with a gap of 12 between them.
- **Shadows** come from `Shadow.qml`: `small` for thumbs and tabs, `card`, and `floating` for menus
  and dialogs. `scripts/make-shadows.py` draws their images.
- **Spacing** on the 4 pt grid: 4 / 8 / 12 / 16 / 20 / 24 / 32.
- **Radii:** menu entries 9, cards and menus 14, dialogs 22.
- **Control heights:** 24 (small), 30 (regular). Icon buttons are round.
- **Accent** `#0D9488` (from the logo); semantic red / orange / green for error / warning / success.
- **Motion** 120–200 ms ease-out, and none when "reduce motion" is on.

### Assets

Do **not** add Apple assets (SF Pro, SF Symbols, system cursors, UI kit files): their licenses limit
them to Apple platforms. Use Inter, JetBrains Mono and the stroke icons in `assets/icons/`
(24 × 24 grid, 2 px stroke, round caps and joins).
