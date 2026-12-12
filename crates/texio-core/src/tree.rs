//! Project file tree for the sidebar.

use std::collections::{BTreeMap, HashMap, HashSet};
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
    /// Not there anymore (see `gone` of [`list_tree`]).
    pub deleted: bool,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("_minted") || name == "node_modules"
}

fn is_artifact(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ARTIFACT_SUFFIXES.iter().any(|s| lower.ends_with(s))
}

/// Whether the tree shows a file, given by its path below the project folder.
pub(crate) fn is_listed(file: &Path) -> bool {
    let mut names = file.iter().map(|n| n.to_string_lossy());
    !names.any(|n| is_hidden(&n))
        && !file
            .file_name()
            .is_some_and(|n| is_artifact(&n.to_string_lossy()))
}

/// Lists the visible entries below `root`: folders first, then files, alphabetically;
/// children of folders are only listed when the folder is in `expanded`. Files in `gone` are
/// listed where they used to be; a folder that went with its files is listed itself.
pub fn list_tree(root: &Path, expanded: &HashSet<PathBuf>, gone: &[PathBuf]) -> Vec<TreeEntry> {
    let mut deleted: HashMap<PathBuf, BTreeMap<PathBuf, bool>> = HashMap::new();
    for file in gone.iter().filter(|f| f.starts_with(root) && !f.exists()) {
        let (mut path, mut dir) = (file.as_path(), false);
        while let Some(parent) = path.parent() {
            if parent.is_dir() {
                deleted
                    .entry(parent.to_path_buf())
                    .or_default()
                    .insert(path.to_path_buf(), dir);
                break;
            }
            (path, dir) = (parent, true);
        }
    }
    let mut out = Vec::new();
    walk(root, 0, expanded, &deleted, &mut out);
    out
}

fn walk(
    dir: &Path,
    depth: u32,
    expanded: &HashSet<PathBuf>,
    deleted: &HashMap<PathBuf, BTreeMap<PathBuf, bool>>,
    out: &mut Vec<TreeEntry>,
) {
    if depth as usize > MAX_DEPTH || out.len() >= MAX_ENTRIES {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let there = read
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.path(), e.file_type().ok()?.is_dir(), false)));
    let gone = deleted
        .get(dir)
        .into_iter()
        .flatten()
        .map(|(path, dir)| (path.clone(), *dir, true));
    let mut entries: Vec<(String, PathBuf, bool, bool)> = there
        .chain(gone)
        .filter_map(|(path, dir, gone)| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            (!is_hidden(&name) && (dir || !is_artifact(&name))).then_some((name, path, dir, gone))
        })
        .collect();
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    for (name, path, is_dir, gone) in entries {
        if out.len() >= MAX_ENTRIES {
            return;
        }
        let open = is_dir && !gone && expanded.contains(&path);
        out.push(TreeEntry {
            path: path.clone(),
            name,
            depth,
            dir: is_dir,
            expanded: open,
            deleted: gone,
        });
        if open {
            walk(&path, depth + 1, expanded, deleted, out);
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

        let collapsed = list_tree(root, &HashSet::new(), &[]);
        let names: Vec<_> = collapsed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["chapters", "main.tex", "Refs.bib"]);

        let expanded: HashSet<_> = [root.join("chapters")].into_iter().collect();
        let open = list_tree(root, &expanded, &[]);
        assert_eq!(open[1].name, "a.tex");
        assert_eq!(open[1].depth, 1);
        assert!(open[0].expanded);
    }

    #[test]
    fn lists_deleted_files_where_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("chapters")).unwrap();
        for f in ["main.tex", "chapters/a.tex"] {
            std::fs::write(root.join(f), "").unwrap();
        }
        let gone = [
            "chapters/b.tex",
            "chapters/old.aux",
            "intro.tex",
            "main.tex",
            "parts/1/x.tex",
            "parts/y.tex",
        ]
        .map(|f| root.join(f));
        let expanded: HashSet<_> = [root.join("chapters"), root.join("parts")].into();
        let tree: Vec<_> = list_tree(root, &expanded, &gone)
            .into_iter()
            .map(|e| (e.name, e.dir, e.deleted))
            .collect();
        let want = [
            ("chapters", true, false),
            ("a.tex", false, false),
            ("b.tex", false, true),
            ("parts", true, true),
            ("intro.tex", false, true),
            ("main.tex", false, false),
        ]
        .map(|(n, d, x)| (n.to_string(), d, x));
        assert_eq!(tree, want);
    }
}
