//! Finding the root (main) file of a LaTeX project.

use std::path::{Path, PathBuf};

use crate::latex::has_documentclass;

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

/// Determines the root file to compile for the file at `path` with contents `src`.
///
/// Order: magic comment, then the file itself if it declares a document class.
/// Returns `None` when the file is a fragment without a known root.
pub fn resolve_root(path: &Path, src: &str) -> Option<PathBuf> {
    if let Some(rel) = magic_root(src) {
        let base = path.parent().unwrap_or(Path::new(""));
        return Some(base.join(rel));
    }
    has_documentclass(src).then(|| path.to_path_buf())
}

/// Picks the main file of a project folder: `main.tex` if it is a root document, otherwise the
/// alphabetically first `.tex` file in the folder that declares a document class.
pub fn find_main_file(root: &Path) -> Option<PathBuf> {
    let is_root = |p: &Path| {
        std::fs::read_to_string(p)
            .map(|s| has_documentclass(&s))
            .unwrap_or(false)
    };
    let main = root.join("main.tex");
    if is_root(&main) {
        return Some(main);
    }
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "tex"))
        .collect();
    candidates.sort();
    candidates.into_iter().find(|p| is_root(p))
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

    #[test]
    fn finds_main_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.tex"), "\\section{x}").unwrap();
        std::fs::write(dir.path().join("b.tex"), "\\documentclass{article}").unwrap();
        assert_eq!(find_main_file(dir.path()), Some(dir.path().join("b.tex")));
        std::fs::write(dir.path().join("main.tex"), "\\documentclass{book}").unwrap();
        assert_eq!(
            find_main_file(dir.path()),
            Some(dir.path().join("main.tex"))
        );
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
            resolve_root(Path::new("/proj/main.tex"), "\\documentclass{article}"),
            Some(PathBuf::from("/proj/main.tex"))
        );
    }
}
