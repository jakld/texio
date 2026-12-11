//! Finding the root (main) file of a LaTeX project.

use std::path::{Path, PathBuf};

use crate::latex::find_begin_document;

/// How many leading lines are searched for a `% !TEX root` magic comment.
const MAGIC_COMMENT_LINES: usize = 20;

/// Parses a `% !TEX root = path` (or `%!TeX root=path`) magic comment from the top of a file.
pub fn magic_root(src: &str) -> Option<&str> {
    src.lines().take(MAGIC_COMMENT_LINES).find_map(|line| {
        let rest = line.trim_start().strip_prefix('%')?.trim_start();
        let rest = rest.strip_prefix('!')?.trim_start();
        let (key, value) = rest.split_once('=')?;
        let mut words = key.split_whitespace();
        let is_tex = words.next()?.eq_ignore_ascii_case("tex");
        let is_root = words.next()?.eq_ignore_ascii_case("root");
        (is_tex && is_root && words.next().is_none())
            .then(|| value.trim())
            .filter(|v| !v.is_empty())
    })
}

/// Whether `src` is a root document: it contains `\begin{document}` outside comments.
///
/// The document class may come from an `\input` preamble file, so `\documentclass` alone
/// says nothing: a preamble file has a class but no `\begin{document}`.
pub fn is_root_document(src: &str) -> bool {
    find_begin_document(src).is_some()
}

/// Determines the root file to compile for the file at `path` with contents `src`.
///
/// Order: magic comment, then the file itself if it is a root document.
/// Returns `None` for fragments (chapters, preamble files) without a magic comment.
pub fn resolve_root(path: &Path, src: &str) -> Option<PathBuf> {
    if let Some(rel) = magic_root(src) {
        let base = path.parent().unwrap_or(Path::new(""));
        return Some(base.join(rel));
    }
    is_root_document(src).then(|| path.to_path_buf())
}

const MAX_SEARCH_DEPTH: usize = 4;
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "out",
    "_minted",
    "svg-inkscape",
];

fn collect_tex(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, usize)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            if depth < MAX_SEARCH_DEPTH && !SKIP_DIRS.contains(&name.as_str()) {
                collect_tex(&path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|x| x == "tex") {
            out.push((path, depth));
        }
    }
}

/// Text of build scripts that may name the main file (`FILENAME = thesis` in a Makefile,
/// `@default_files` in a latexmkrc).
fn build_scripts(dir: &Path) -> String {
    [
        "Makefile",
        "makefile",
        "GNUmakefile",
        "latexmkrc",
        ".latexmkrc",
        "build.sh",
    ]
    .iter()
    .filter_map(|n| std::fs::read_to_string(dir.join(n)).ok())
    .collect::<Vec<_>>()
    .join("\n")
}

fn mentions_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        let boundary =
            |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
        boundary(before) && boundary(after)
    })
}

/// Picks the main file of a project folder (searched up to a few levels deep, so a thesis
/// in `docs/` is found when the repository root is opened).
///
/// Candidates are root documents (with `\begin{document}`). They are ranked by: named in a
/// Makefile/latexmkrc next to it, already built (a PDF, SyncTeX or latexmk file with the same
/// name exists), called `main.tex`, nesting depth, name.
pub fn find_main_file(root: &Path) -> Option<PathBuf> {
    let mut files = Vec::new();
    collect_tex(root, 0, &mut files);
    let mut candidates: Vec<(PathBuf, usize)> = files
        .into_iter()
        .filter(|(p, _)| {
            std::fs::read_to_string(p)
                .map(|s| is_root_document(&s) && magic_root(&s).is_none())
                .unwrap_or(false)
        })
        .collect();
    let score = |p: &Path, depth: usize| {
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = p.parent().unwrap_or(Path::new(""));
        let scripted = mentions_word(&build_scripts(dir), &stem);
        let built = ["pdf", "synctex.gz", "fdb_latexmk", "aux"]
            .iter()
            .any(|ext| dir.join(format!("{stem}.{ext}")).is_file());
        let named_main = stem == "main";
        (!scripted, !built, !named_main, depth)
    };
    candidates.sort_by_cached_key(|(p, depth)| (score(p, *depth), p.clone()));
    candidates.into_iter().next().map(|(p, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_magic_comment_variants() {
        assert_eq!(
            magic_root("% !TEX root = ../main.tex\n"),
            Some("../main.tex")
        );
        assert_eq!(magic_root("%!TeX root=main.tex"), Some("main.tex"));
        assert_eq!(magic_root("% !TEX program = xelatex"), None);
        assert_eq!(magic_root("% !TEX root ="), None);
        assert_eq!(magic_root("\\section{x}"), None);
    }

    const DOC: &str = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";

    #[test]
    fn finds_main_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.tex"), "\\section{x}").unwrap();
        std::fs::write(dir.path().join("b.tex"), DOC).unwrap();
        assert_eq!(find_main_file(dir.path()), Some(dir.path().join("b.tex")));
        std::fs::write(dir.path().join("main.tex"), DOC).unwrap();
        assert_eq!(
            find_main_file(dir.path()),
            Some(dir.path().join("main.tex"))
        );
    }

    /// Layout of a typical thesis template: the class is in an \\input preamble file, the
    /// root has another name and lives in a subfolder, a Makefile names it.
    #[test]
    fn finds_root_with_input_preamble_in_subfolder() {
        let dir = tempfile::tempdir().unwrap();
        let docs = dir.path().join("docs");
        std::fs::create_dir_all(docs.join("chapters")).unwrap();
        std::fs::write(
            docs.join("preambel.tex"),
            "\\documentclass{scrreprt}\n\\usepackage{x}",
        )
        .unwrap();
        std::fs::write(
            docs.join("root_document.tex"),
            "\\input{preambel}\n\\begin{document}\n\\input{chapters/a}\n\\end{document}\n",
        )
        .unwrap();
        std::fs::write(docs.join("chapters/a.tex"), "\\chapter{A}").unwrap();
        // a stray test document that was never built
        std::fs::write(docs.join("chapters/scratch.tex"), DOC).unwrap();
        // without hints the shallower root wins
        assert_eq!(
            find_main_file(dir.path()),
            Some(docs.join("root_document.tex"))
        );

        // a Makefile outranks main.tex
        std::fs::write(docs.join("main.tex"), DOC).unwrap();
        assert_eq!(find_main_file(dir.path()), Some(docs.join("main.tex")));
        std::fs::write(
            docs.join("Makefile"),
            "FILENAME = root_document\nall:\n\tpdflatex $(FILENAME).tex\n",
        )
        .unwrap();
        assert_eq!(
            find_main_file(dir.path()),
            Some(docs.join("root_document.tex"))
        );
    }

    #[test]
    fn preamble_files_are_not_roots() {
        let p = Path::new("/proj/preambel.tex");
        assert_eq!(
            resolve_root(p, "\\documentclass{scrreprt}\n\\usepackage{x}"),
            None
        );
        assert!(is_root_document(
            "\\input{preambel}\n\\begin{document}\n\\end{document}"
        ));
        assert!(!is_root_document("% \\begin{document}\n"));
    }

    #[test]
    fn resolves_root_relative_to_file() {
        let p = Path::new("/proj/chapters/intro.tex");
        assert_eq!(
            resolve_root(p, "% !TEX root = ../thesis.tex\n\\section{Intro}"),
            Some(PathBuf::from("/proj/chapters/../thesis.tex"))
        );
        assert_eq!(resolve_root(p, "\\section{Intro}"), None);
        assert_eq!(
            resolve_root(Path::new("/proj/main.tex"), DOC),
            Some(PathBuf::from("/proj/main.tex"))
        );
    }
}
