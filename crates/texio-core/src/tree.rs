//! Project file tree for the sidebar.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Files produced by TeX runs; hidden from the tree.
const ARTIFACT_SUFFIXES: &[&str] = &[
    ".aux",
    ".log",
    ".out",
    ".toc",
    ".lof",
    ".lot",
    ".fls",
    ".fdb_latexmk",
    ".synctex.gz",
    ".synctex",
    ".bbl",
    ".blg",
    ".bcf",
    ".run.xml",
    ".nav",
    ".snm",
    ".vrb",
    ".xdv",
    ".idx",
    ".ilg",
    ".ind",
    ".glo",
    ".gls",
    ".ist",
];
const MAX_ENTRIES: usize = 5000;
const MAX_DEPTH: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: u32,
    pub dir: bool,
    pub expanded: bool,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("_minted") || name == "node_modules"
}

fn is_artifact(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ARTIFACT_SUFFIXES.iter().any(|s| lower.ends_with(s))
}

/// Lists the visible entries below `root`: folders first, then files, alphabetically;
/// children of folders are only listed when the folder is in `expanded`.
pub fn list_tree(root: &Path, expanded: &HashSet<PathBuf>) -> Vec<TreeEntry> {
    let mut out = Vec::new();
    walk(root, 0, expanded, &mut out);
    out
}

fn walk(dir: &Path, depth: u32, expanded: &HashSet<PathBuf>, out: &mut Vec<TreeEntry>) {
    if depth as usize > MAX_DEPTH || out.len() >= MAX_ENTRIES {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(String, PathBuf, bool)> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let dir = e.file_type().ok()?.is_dir();
            (!is_hidden(&name) && (dir || !is_artifact(&name))).then(|| (name, e.path(), dir))
        })
        .collect();
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    for (name, path, is_dir) in entries {
        if out.len() >= MAX_ENTRIES {
            return;
        }
        let open = is_dir && expanded.contains(&path);
        out.push(TreeEntry {
            path: path.clone(),
            name,
            depth,
            dir: is_dir,
            expanded: open,
        });
        if open {
            walk(&path, depth + 1, expanded, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_first_and_hides_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("chapters")).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        for f in [
            "main.tex",
            "main.aux",
            "main.synctex.gz",
            "Refs.bib",
            "chapters/a.tex",
        ] {
            std::fs::write(root.join(f), "").unwrap();
        }

        let collapsed = list_tree(root, &HashSet::new());
        let names: Vec<_> = collapsed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["chapters", "main.tex", "Refs.bib"]);

        let expanded: HashSet<_> = [root.join("chapters")].into_iter().collect();
        let open = list_tree(root, &expanded);
        assert_eq!(open[1].name, "a.tex");
        assert_eq!(open[1].depth, 1);
        assert!(open[0].expanded);
    }
}
