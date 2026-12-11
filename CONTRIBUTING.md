# Contributing to texio

## Code

- Logic lives in plain Rust crates (`texio-core`, `texio-build`, …) that build and test without Qt.
  `texio-app` only glues them to QML through cxx-qt.
- `cargo fmt`, `cargo clippy --workspace -- -D warnings` and `cargo test` must pass.

## Design rules

The interface borrows **shapes, spacing, typography and layout patterns** from the macOS Human
Interface Guidelines. All values live in `crates/texio-app/qml/theme/Theme.qml` — use the tokens,
never literal numbers or colors in views.

- **Solid surfaces only.** No translucency, no blur, no vibrancy, no "glass" materials.
  Layers are separated by 1 px hairlines and slight tonal steps.
- **Shadows** only on floating elements (popovers, menus, tooltips).
- **Spacing** on the 4 pt grid: 4 / 8 / 12 / 16 / 20 / 24 / 32.
- **Radii:** controls and text fields 6, cards and popovers 10, panels 12. Content that touches a
  window edge stays square.
- **Control heights:** 22 (small), 28 (regular), 32 (large).
- **Accent** `#0D9488` (from the logo); semantic red / orange / green for error / warning / success.
- **Motion** 120–200 ms ease-out, and none when "reduce motion" is on.

### Assets

Do **not** add Apple assets (SF Pro, SF Symbols, system cursors, UI kit files): their licenses limit
them to Apple platforms. Use Inter, JetBrains Mono and the stroke icons in `assets/icons/`
(24 × 24 grid, 2 px stroke, round caps and joins).
