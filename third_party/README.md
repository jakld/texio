# Third-party code

texio itself is GPL-3.0-or-later (`LICENSE`). It uses, and its packages contain, the following.

## Real-time engine

`third_party/texpresso` is a submodule of [TeXpresso](https://github.com/let-def/texpresso).
`scripts/build-engine.sh` applies the patches in `texpresso-patches/` to a copy and builds
`texpresso-xetex`, a program of its own that texio starts and talks to over a socket. It is made of:

| Part | Copyright | License |
|---|---|---|
| TeXpresso | © 2023 Frédéric Bour | MIT |
| XeTeX in C, from [Tectonic](https://tectonic-typesetting.github.io/) | © 2016–2022 The Tectonic Project | MIT |
| XeTeX extensions and layout | © SIL International, Jonathan Kew, Khaled Hosny, Jiang Jiang | MIT |
| SyncTeX | © 2008–2017 Jérôme Laurens | MIT |
| TECkit | © 2002–2016 SIL International | CPL or LGPL |
| dvipdfmx | © 1998–1999 Mark A. Wicks, © 2002–2020 Jin-Hwan Cho, Shunsaku Hirata and the dvipdfmx project team | GPL-2.0-or-later |
| MT19937 (in dvipdfmx) | © 1997–2002 Makoto Matsumoto and Takuji Nishimura | BSD-3-Clause |
| picohash | Kazuho Oku | public domain |

As a whole the engine is therefore distributed under the GPL, version 3 or later. Its complete
source is the pinned submodule commit plus the patches. The patches are under the license of the
files they change.

## Fonts

Inter and JetBrains Mono, SIL Open Font License 1.1; see `assets/fonts/`.

## Libraries

The packages include Qt (LGPL-3.0; Qt PDF contains PDFium, BSD-3-Clause and Apache-2.0). The Rust
crates are listed in `Cargo.lock`; all are under MIT, Apache-2.0, Zlib, MPL-2.0, Unicode-3.0 or
similar licenses that allow use under the GPL.
