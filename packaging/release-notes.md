A preview release of texio, a LaTeX editor with a preview that follows you while you type.

**New in 0.1.2:** texio mentions a new version in the status bar. It asks GitHub at most once a day,
and you can switch that off in the settings. The README explains how to
[set the AppImage up as an app](https://github.com/jakld/texio#set-it-up-as-an-app-on-ubuntu-or-debian)
on Ubuntu and Debian.

- **Real-time preview** (Linux): every keystroke is on the page within about 0.15 s, also in long
  documents. When you pause, the exact pages of your own TeX engine take over.
- **Exact preview** (Linux and Windows): sets only the chapter that was edited.
- Builds with pdfLaTeX, XeLaTeX and LuaLaTeX through `latexmk`, or Tectonic; problems list.
- SyncTeX in both directions, completion for commands, labels, citations and glossary entries.
- Project tree, outline, find and replace, marks for lines and files changed since the last git
  commit. Light and dark appearance.

### Downloads

- **Linux** (x86-64): `texio-x86_64.AppImage`. Make it executable (`chmod +x`) and start it, or
  [add it to the application menu](https://github.com/jakld/texio#set-it-up-as-an-app-on-ubuntu-or-debian).
- **Windows** (64-bit): the `setup.exe`. It is not signed, so Windows asks before it runs it.

A TeX distribution is needed: TeX Live or MiKTeX with `latexmk`, or Tectonic.

### Known limits

- texio is developed and used on Linux. The Windows version has hardly been used by hand.
- The real-time preview is not available on Windows; the exact preview does its work there.
- Real-time pages come from XeTeX, so line breaks can differ until the exact pages arrive.
