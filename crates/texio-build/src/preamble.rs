//! Splitting a root document into preamble and body, and keying the precompiled format.
//!
//! The live preview dumps the preamble into a TeX format once and reuses it for every
//! keystroke until the preamble's hash changes.

use std::path::{Path, PathBuf};

use texio_core::latex::{find_begin_document, strip_comment};
use texio_core::outline::resolve_include;

use crate::Engine;
use crate::regions::LOAD_HOOK;

/// Commands that open files while the preamble runs. TeX cannot dump a format with open
/// files, so the dump has to stop before the first line that runs one of these.
const NOT_DUMPABLE: &[&str] = &[
    "\\makeglossaries",
    "\\makenoidxglossaries",
    "\\makeindex",
    "\\makenomenclature",
    "\\openout",
    "\\immediate\\write",
];

/// Marker that ends the dumped part of a preamble (understood by `mylatexformat`).
pub const END_OF_DUMP: &str = "\\csname endofdump\\endcsname";

/// Code placed right after [`END_OF_DUMP`]; it runs only when the format is used (TeX stops
/// at the marker while dumping, and without a format the condition is false).
///
/// A document class runs `\clearpage` in the preamble (`\onecolumn`). In a normal run the
/// output routine leaves a `\write` node on the page; while a format is made, the same
/// material stays in LaTeX's `\@holdpg` box and is dumped with it. Left alone, it reappears
/// as an empty line at the top of the first page that holds a float (a 144-page thesis came
/// out one page longer). This empties the box and restores the page state of a normal run.
pub const AFTER_DUMP_FIX: &str = concat!(
    "\\expandafter\\ifvoid\\csname @holdpg\\endcsname\\else",
    "\\global\\expandafter\\setbox\\csname @holdpg\\endcsname\\box\\csname voidb@x\\endcsname",
    "\\write-1{}\\prevdepth=0pt\\fi",
);

/// Which part of a root document's preamble goes into the format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpPlan {
    /// Byte offset where the dumped part ends: `\begin{document}`, or the start of the first
    /// line that cannot be dumped.
    pub end: usize,
    /// The dump stops early, before a line that cannot be dumped.
    pub stops_early: bool,
    /// Project files read by the dumped part (`\input` files and local packages), whose
    /// contents belong to the format and so to its key.
    pub deps: Vec<PathBuf>,
}

/// Arguments of `\name{...}` occurrences in `line` (outside comments), split at commas.
fn args_of<'a>(line: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find(name) {
        rest = &rest[pos + name.len()..];
        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue; // \inputencoding, \usepackagefoo
        }
        let mut t = rest.trim_start();
        if t.starts_with('[')
            && let Some(close) = t.find(']')
        {
            t = t[close + 1..].trim_start();
        }
        if let Some(body) = t.strip_prefix('{')
            && let Some(close) = body.find('}')
        {
            out.extend(
                body[..close]
                    .split(',')
                    .map(str::trim)
                    .filter(|a| !a.is_empty()),
            );
        }
    }
    out
}

/// Project files a preamble line reads: `\input`/`\include` files and packages or classes
/// that live in the project folder.
fn line_deps(line: &str, base: &Path) -> Vec<PathBuf> {
    let mut deps: Vec<PathBuf> = ["\\input", "\\include"]
        .iter()
        .flat_map(|cmd| args_of(line, cmd))
        .map(|a| resolve_include(base, a))
        .collect();
    for (cmd, ext) in [
        ("\\usepackage", "sty"),
        ("\\RequirePackage", "sty"),
        ("\\documentclass", "cls"),
    ] {
        for a in args_of(line, cmd) {
            let p = base.join(format!("{a}.{ext}"));
            if p.is_file() {
                deps.push(p);
            }
        }
    }
    deps
}

/// Plans the format for `src` (a root document in `base`). `read` returns a project file's
/// text, preferring unsaved editor buffers.
pub fn plan_dump(
    src: &str,
    base: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<DumpPlan> {
    let begin = find_begin_document(src)?;
    let mut deps = Vec::new();
    let mut offset = 0;
    for line in src[..begin].split_inclusive('\n') {
        let code = strip_comment(line);
        let mut files = line_deps(code, base);
        let mut blocked = NOT_DUMPABLE.iter().any(|c| code.contains(c));
        // follow \input chains a few levels deep
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut i = 0;
        while i < files.len() && !blocked && seen.len() < 64 {
            let f = files[i].clone();
            i += 1;
            if seen.contains(&f) {
                continue;
            }
            seen.push(f.clone());
            let Some(text) = read(&f) else { continue };
            for l in text.lines().map(strip_comment) {
                if NOT_DUMPABLE.iter().any(|c| l.contains(c)) {
                    blocked = true;
                    break;
                }
                files.extend(line_deps(l, base));
            }
        }
        if blocked {
            return Some(DumpPlan {
                end: offset,
                stops_early: true,
                deps,
            });
        }
        deps.extend(seen);
        offset += line.len();
    }
    Some(DumpPlan {
        end: begin,
        stops_early: false,
        deps,
    })
}

impl DumpPlan {
    /// Cache key of the format: the engine, the dumped text and the contents of the files it
    /// reads, so editing `preamble.tex` or a local `.sty` rebuilds the format.
    pub fn format_key(
        &self,
        src: &str,
        engine: Engine,
        read: &dyn Fn(&Path) -> Option<String>,
    ) -> String {
        let mut h = blake3::Hasher::new();
        h.update(engine.binary().as_bytes());
        h.update(&[0]);
        h.update(&src.as_bytes()[..self.end]);
        for d in &self.deps {
            h.update(&[0]);
            h.update(d.to_string_lossy().as_bytes());
            h.update(&[0]);
            h.update(read(d).unwrap_or_default().as_bytes());
        }
        h.finalize().to_hex()[..16].to_string()
    }

    /// `src` with [`END_OF_DUMP`], [`AFTER_DUMP_FIX`] and the checkpoint hook inserted where
    /// the dump ends. They go at the start of that line, so line numbers stay the same.
    pub fn marked(&self, src: &str) -> String {
        format!(
            "{}{END_OF_DUMP}{AFTER_DUMP_FIX}{LOAD_HOOK}{}",
            &src[..self.end],
            &src[self.end..]
        )
    }
}

/// `src` with only the checkpoint hook, for runs without a precompiled preamble.
pub fn with_hook(src: &str) -> String {
    match find_begin_document(src) {
        Some(at) => format!("{}{LOAD_HOOK}{}", &src[..at], &src[at..]),
        None => src.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preamble<'a> {
    /// Everything before `\begin{document}`.
    pub text: &'a str,
    /// `\begin{document}` and everything after it.
    pub body: &'a str,
}

impl<'a> Preamble<'a> {
    /// Splits `src`; `None` when the file has no `\begin{document}` (e.g. a chapter fragment).
    pub fn split(src: &'a str) -> Option<Self> {
        let at = find_begin_document(src)?;
        Some(Self {
            text: &src[..at],
            body: &src[at..],
        })
    }

    /// Cache key for the dumped format: depends on the preamble text and the engine.
    /// Comment-only and whitespace-only edits still change the key; that is intentional,
    /// as comments can carry `%!TEX` directives and rebuilding the format is cheap enough.
    pub fn format_key(&self, engine: Engine) -> String {
        let mut h = blake3::Hasher::new();
        h.update(engine.binary().as_bytes());
        h.update(&[0]);
        h.update(self.text.as_bytes());
        h.finalize().to_hex()[..16].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nHallo\n\\end{document}\n";

    #[test]
    fn dump_stops_before_glossaries_and_tracks_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        std::fs::write(
            base.join("preambel.tex"),
            "\\documentclass{scrreprt}\n\\usepackage{mypkg}\n",
        )
        .unwrap();
        std::fs::write(base.join("mypkg.sty"), "\\RequirePackage{amsmath}\n").unwrap();
        std::fs::write(
            base.join("glossary.tex"),
            "\\makeglossaries\n\\newacronym{a}{A}{Aa}\n",
        )
        .unwrap();
        let src = "% intro\n\\input{preambel}\n\\addbibresource{x.bib}\n\\input{glossary.tex}\n\\begin{document}\nx\n\\end{document}\n";
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let plan = plan_dump(src, base, &read).unwrap();
        assert!(plan.stops_early);
        assert!(src[plan.end..].starts_with("\\input{glossary"));
        assert_eq!(
            plan.deps,
            vec![base.join("preambel.tex"), base.join("mypkg.sty")]
        );
        let marked = plan.marked(src);
        assert!(marked.contains(&format!(
            "{END_OF_DUMP}{AFTER_DUMP_FIX}{LOAD_HOOK}\\input{{glossary.tex}}"
        )));
        assert_eq!(marked.lines().count(), src.lines().count());

        // the key follows the contents of input files, not only the main file
        let key = plan.format_key(src, Engine::Pdflatex, &read);
        std::fs::write(base.join("mypkg.sty"), "\\RequirePackage{amssymb}\n").unwrap();
        assert_ne!(key, plan.format_key(src, Engine::Pdflatex, &read));

        // a plain preamble is dumped up to \begin{document}
        let plain = plan_dump(DOC, base, &read).unwrap();
        assert!(!plain.stops_early);
        assert!(DOC[plain.end..].starts_with("\\begin{document}"));
    }

    #[test]
    fn splits_at_begin_document() {
        let p = Preamble::split(DOC).unwrap();
        assert!(p.text.ends_with("\\usepackage{amsmath}\n"));
        assert!(p.body.starts_with("\\begin{document}"));
        assert_eq!(format!("{}{}", p.text, p.body), DOC);
        assert!(Preamble::split("\\section{Only a fragment}").is_none());
    }

    #[test]
    fn key_ignores_body_but_tracks_preamble_and_engine() {
        let a = Preamble::split(DOC).unwrap();
        let edited_body = DOC.replace("Hallo", "Hallo Welt");
        let b = Preamble::split(&edited_body).unwrap();
        assert_eq!(
            a.format_key(Engine::Pdflatex),
            b.format_key(Engine::Pdflatex)
        );
        assert_ne!(
            a.format_key(Engine::Pdflatex),
            a.format_key(Engine::Xelatex)
        );

        let edited_preamble = DOC.replace("amsmath", "amssymb");
        let c = Preamble::split(&edited_preamble).unwrap();
        assert_ne!(
            a.format_key(Engine::Pdflatex),
            c.format_key(Engine::Pdflatex)
        );
    }
}
