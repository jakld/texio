//! Document outline (sectioning structure) across `\input` / `\include` files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::latex::strip_comment;

const LEVELS: &[&str] = &[
    "part",
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];
const INCLUDES: &[&str] = &["input", "include", "subfile"];
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineEntry {
    /// 0 = \part … 6 = \subparagraph
    pub level: u8,
    pub title: String,
    pub file: PathBuf,
    /// 1-based line number.
    pub line: u32,
}

/// Source for a file: an open buffer if there is one, else the file on disk.
pub trait SourceProvider {
    fn source(&self, path: &Path) -> Option<String>;
}

/// Reads from open buffers first, then from disk.
pub struct BufferedSources<'a> {
    pub buffers: &'a HashMap<PathBuf, String>,
}

impl SourceProvider for BufferedSources<'_> {
    fn source(&self, path: &Path) -> Option<String> {
        self.buffers
            .get(path)
            .cloned()
            .or_else(|| std::fs::read_to_string(path).ok())
    }
}

/// Builds the outline of `root`, following includes relative to the root's directory.
pub fn outline(root: &Path, sources: &dyn SourceProvider) -> Vec<OutlineEntry> {
    let base = root.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    walk(root, &base, sources, &mut out, &mut seen, 0);
    out
}

/// Resolves an `\input{name}` argument to a file path.
pub fn resolve_include(base: &Path, name: &str) -> PathBuf {
    let p = base.join(name.trim());
    if p.extension().is_some() {
        p
    } else {
        p.with_extension("tex")
    }
}

fn walk(
    file: &Path,
    base: &Path,
    sources: &dyn SourceProvider,
    out: &mut Vec<OutlineEntry>,
    seen: &mut HashSet<PathBuf>,
    depth: usize,
) {
    if depth > MAX_DEPTH || !seen.insert(file.to_path_buf()) {
        return;
    }
    let Some(src) = sources.source(file) else {
        return;
    };
    for (idx, raw) in src.lines().enumerate() {
        let line = strip_comment(raw);
        let mut rest = line;
        while let Some(pos) = rest.find('\\') {
            rest = &rest[pos + 1..];
            let name_len = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            let name = &rest[..name_len];
            let mut after = &rest[name_len..];
            if let Some(level) = LEVELS.iter().position(|l| *l == name) {
                after = after.strip_prefix('*').unwrap_or(after);
                after = skip_optional(after);
                if let Some(title) = group(after) {
                    out.push(OutlineEntry {
                        level: level as u8,
                        title: clean_title(title),
                        file: file.to_path_buf(),
                        line: idx as u32 + 1,
                    });
                }
            } else if INCLUDES.contains(&name)
                && let Some(arg) = group(after)
            {
                let child = resolve_include(base, arg);
                walk(&child, base, sources, out, seen, depth + 1);
            }
            rest = after;
        }
    }
}

pub(crate) fn skip_optional(s: &str) -> &str {
    let t = s.trim_start();
    if t.starts_with('[')
        && let Some(end) = t.find(']')
    {
        return &t[end + 1..];
    }
    s
}

/// Content of a balanced `{…}` group at the start of `s` (after whitespace).
pub(crate) fn group(s: &str) -> Option<&str> {
    let t = s.trim_start();
    if !t.starts_with('{') {
        return None;
    }
    let mut depth = 0;
    let mut escaped = false;
    for (i, c) in t.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&t[1..i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn clean_title(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(HashMap<PathBuf, String>);
    impl SourceProvider for Mem {
        fn source(&self, path: &Path) -> Option<String> {
            self.0.get(path).cloned()
        }
    }

    #[test]
    fn follows_includes_and_ignores_comments() {
        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/p/main.tex"),
            "\\documentclass{book}\n\\begin{document}\n\\chapter{Intro}\n% \\section{Hidden}\n\\input{parts/a}\n\\section*[S]{Ende  \\emph{x}}\n\\end{document}\n".to_string(),
        );
        files.insert(
            PathBuf::from("/p/parts/a.tex"),
            "\\section{A}\n\\input{main}\n\\subsection{A.1}\n".to_string(),
        );
        let o = outline(Path::new("/p/main.tex"), &Mem(files));
        let got: Vec<_> = o
            .iter()
            .map(|e| (e.level, e.title.as_str(), e.line))
            .collect();
        assert_eq!(
            got,
            vec![
                (1, "Intro", 3),
                (2, "A", 1),
                (3, "A.1", 3),
                (2, "Ende \\emph{x}", 6)
            ]
        );
        assert_eq!(o[1].file, PathBuf::from("/p/parts/a.tex"));
    }

    #[test]
    fn resolves_include_names() {
        assert_eq!(
            resolve_include(Path::new("/p"), "ch/a"),
            PathBuf::from("/p/ch/a.tex")
        );
        assert_eq!(
            resolve_include(Path::new("/p"), "x.tikz"),
            PathBuf::from("/p/x.tikz")
        );
    }
}
