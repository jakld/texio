A preview release of texio, a LaTeX editor with a preview that follows you while you type.

**New in 0.1.5:**

- Linux: files and folders are opened and saved with the dialogs of your desktop, in GNOME those of
  Files.
- “Save As” suggests a name, and asks before a name typed without `.tex` replaces a file.
- Fixed: the preview could keep showing old pages if it was interrupted while it prepared the
  preamble, by a full build for example. Damaged files from earlier versions are repaired.

**What texio does:**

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
