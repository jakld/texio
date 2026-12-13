//! What changed since the last commit: files and lines, for marking them in the sidebar and
//! the editor. Uses the installed `git` and only ever reads; without git or outside a
//! repository nothing is marked.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use crate::tree::is_listed;

/// How a file differs from the last commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileState {
    New,
    Changed,
    Deleted,
}

/// The state of a project folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Files that differ from the last commit, by full path.
    pub files: BTreeMap<PathBuf, FileState>,
    /// The last commit; `None` outside a repository and before the first commit.
    pub head: Option<String>,
    git_dir: Option<PathBuf>,
    stamp: Stamp,
}

type Stamp = [Option<SystemTime>; 3];

/// `git` in `dir`, reading only.
pub(crate) fn command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    // No lock on the index (somebody may be committing), and no file monitor that stays behind.
    cmd.args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        // nor does looking for a commit fetch it
        .env("GIT_NO_LAZY_FETCH", "1");
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        cmd.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub(crate) fn git<S: AsRef<OsStr>>(
    dir: &Path,
    args: impl IntoIterator<Item = S>,
) -> Option<Vec<u8>> {
    let out = command(dir).args(args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

pub(crate) fn line(out: Vec<u8>) -> String {
    let text = String::from_utf8_lossy(&out);
    text.trim_end_matches(['\n', '\r']).to_string()
}

/// Changes whenever something is committed, staged or checked out.
fn stamp(git_dir: &Path) -> Stamp {
    ["index", "HEAD", "logs/HEAD"].map(|f| git_dir.join(f).metadata().ok()?.modified().ok())
}

impl Status {
    /// Compares the files below `folder` with the last commit.
    pub fn of(folder: &Path) -> Self {
        let Some(git_dir) = git(folder, ["rev-parse", "--absolute-git-dir"]).map(line) else {
            return Self::default();
        };
        let git_dir = PathBuf::from(git_dir);
        // before the rest: what happens in between is noticed by `outdated`
        let stamp = stamp(&git_dir);
        // where `folder` lies in the repository, because git names files from the top
        let prefix = git(folder, ["rev-parse", "--show-prefix"])
            .map(line)
            .unwrap_or_default();
        let args = "status --porcelain=v1 -z --untracked-files=all --no-renames -- .";
        let listing = git(folder, args.split(' ')).unwrap_or_default();
        Self {
            files: parse_status(&String::from_utf8_lossy(&listing), &prefix)
                .into_iter()
                // files of TeX runs that nobody told git to ignore are no news
                .filter(|(name, state)| *state != FileState::New || is_listed(name.as_ref()))
                .map(|(name, state)| (folder.join(name), state))
                .collect(),
            head: git(folder, ["rev-parse", "--verify", "--quiet", "HEAD"]).map(line),
            git_dir: Some(git_dir),
            stamp,
        }
    }

    /// Something was committed, staged or checked out since. Cheap: looks at three files.
    pub fn outdated(&self) -> bool {
        self.git_dir
            .as_ref()
            .is_some_and(|dir| stamp(dir) != self.stamp)
    }

    pub fn in_repository(&self) -> bool {
        self.git_dir.is_some()
    }

    /// A folder is new if it holds nothing but new files among those that differ.
    pub fn folder_state(&self, folder: &Path) -> Option<FileState> {
        let mut below = self
            .files
            .range(folder.to_path_buf()..)
            .skip_while(|(path, _)| path.as_path() == folder)
            .take_while(|(path, _)| path.starts_with(folder))
            .map(|(_, state)| *state);
        let first = below.next()?;
        if first == FileState::New && below.all(|s| s == FileState::New) {
            Some(FileState::New)
        } else {
            Some(FileState::Changed)
        }
    }
}

fn parse_status(listing: &str, prefix: &str) -> BTreeMap<String, FileState> {
    let mut files = BTreeMap::new();
    for entry in listing.split('\0').filter(|e| e.len() > 3) {
        let (code, name) = entry.split_at(3);
        let Some(name) = name.strip_prefix(prefix).filter(|n| !n.is_empty()) else {
            continue;
        };
        let (index, work) = (code.as_bytes()[0], code.as_bytes()[1]);
        let state = match (index, work) {
            (b'!', _) => continue,
            (b'?', _) | (b'A', b' ' | b'M' | b'T') => FileState::New,
            (b'A', b'D') => continue,
            (b'D', b' ' | b'D') | (_, b'D') => FileState::Deleted,
            _ => FileState::Changed,
        };
        files
            .entry(name.trim_end_matches('/').to_string())
            // taken out of the index, but still (or again) there
            .and_modify(|s| *s = FileState::Changed)
            .or_insert(state);
    }
    files
}

/// The text of `file` in the last commit; `None` if it is not part of it.
pub fn committed_text(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?;
    let object = format!("HEAD:./{name}");
    // --filters: as it would be checked out (line ends, encoding)
    let text = git(file.parent()?, ["cat-file", "--filters", &object])?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineChangeKind {
    New,
    Changed,
    /// Lines are missing before line `first`.
    Deleted,
}

/// A run of lines that differs from the last commit; `first` counts from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LineChange {
    pub first: usize,
    pub count: usize,
    pub kind: LineChangeKind,
}

fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// The same lines, whatever their line ends.
pub fn same_text(a: &str, b: &str) -> bool {
    a == b || lines(a) == lines(b)
}

/// Compares the lines of two versions of a text.
pub fn line_changes(old: &str, new: &str) -> Vec<LineChange> {
    if old == new {
        return Vec::new();
    }
    // Runs while somebody types: a rough answer is better than a late one.
    let deadline = Instant::now() + Duration::from_millis(40);
    let (old, new) = (lines(old), lines(new));
    capture_diff_slices_deadline(Algorithm::Myers, &old, &new, Some(deadline))
        .into_iter()
        .filter_map(|op| {
            let (first, count, kind) = match op {
                DiffOp::Equal { .. } => return None,
                DiffOp::Insert {
                    new_index, new_len, ..
                } => (new_index, new_len, LineChangeKind::New),
                DiffOp::Replace {
                    new_index, new_len, ..
                } => (new_index, new_len, LineChangeKind::Changed),
                DiffOp::Delete { new_index, .. } => (new_index, 0, LineChangeKind::Deleted),
            };
            Some(LineChange { first, count, kind })
        })
        .collect()
}

/// The committed texts of open files, read once per commit.
#[derive(Debug, Clone, Default)]
pub struct Baselines {
    texts: HashMap<PathBuf, Option<String>>,
    head: Option<String>,
}

impl Baselines {
    /// Makes sure the texts of `files` are there and those of the last commit, `head`.
    pub fn update(&mut self, files: &[PathBuf], folder: &Path, head: Option<String>) {
        let mut old = std::mem::take(&mut self.texts);
        // files outside the folder may belong to another repository
        let keep = head.is_some() && self.head == head;
        for file in files {
            let known = old
                .remove(file)
                .filter(|_| keep && file.starts_with(folder));
            let text = known.unwrap_or_else(|| committed_text(file));
            self.texts.insert(file.clone(), text);
        }
        self.head = head;
    }

    pub fn get(&self, file: &Path) -> Option<&str> {
        self.texts.get(file)?.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(old: &str, new: &str) -> Vec<(usize, usize, LineChangeKind)> {
        line_changes(old, new)
            .into_iter()
            .map(|c| (c.first, c.count, c.kind))
            .collect()
    }

    #[test]
    fn finds_new_changed_and_deleted_lines() {
        use LineChangeKind::*;
        let old = "a\nb\nc\nd\ne\n";
        assert_eq!(changes(old, old), []);
        assert_eq!(changes(old, "a\r\nb\r\nc\r\nd\r\ne\r\n"), []);
        assert_eq!(changes(old, "a\nb\nx\ny\nc\nd\ne\n"), [(2, 2, New)]);
        assert_eq!(changes(old, "a\nB\nc\nd\ne\n"), [(1, 1, Changed)]);
        assert_eq!(changes(old, "a\nd\ne\n"), [(1, 0, Deleted)]);
        assert_eq!(changes(old, "b\nc\nd\ne\n"), [(0, 0, Deleted)]);
        assert_eq!(
            changes(old, "new\na\nb\nC\nd\n"),
            [(0, 1, New), (3, 1, Changed), (5, 0, Deleted)]
        );
        assert_eq!(changes("", "a"), [(0, 1, Changed)]);
    }

    #[test]
    fn a_large_rewrite_does_not_block() {
        let text = |k: usize| {
            (0..20_000)
                .map(|i| format!("{}\n", i * k))
                .collect::<String>()
        };
        let start = Instant::now();
        assert!(!line_changes(&text(3), &text(7)).is_empty());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn reads_the_status_listing() {
        let listing = " M docs/a.tex\0D  docs/b.tex\0?? docs/ö c.tex\0A  docs/d.tex\0AM docs/e.tex\0\
                       D  docs/f.tex\0?? docs/f.tex\0UU docs/g.tex\0 D docs/h.tex\0M  other.tex\0";
        let files = parse_status(listing, "docs/");
        let of = |name: &str| files.get(name).copied();
        assert_eq!(of("a.tex"), Some(FileState::Changed));
        assert_eq!(of("b.tex"), Some(FileState::Deleted));
        assert_eq!(of("ö c.tex"), Some(FileState::New));
        assert_eq!(of("d.tex"), Some(FileState::New));
        assert_eq!(of("e.tex"), Some(FileState::New));
        assert_eq!(of("f.tex"), Some(FileState::Changed));
        assert_eq!(of("g.tex"), Some(FileState::Changed));
        assert_eq!(of("h.tex"), Some(FileState::Deleted));
        assert_eq!(files.len(), 8);
    }

    #[test]
    fn follows_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let docs = top.join("docs");
        std::fs::create_dir_all(docs.join("chapters")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(docs.join(name), text).unwrap();
        write("main.tex", "one\ntwo\n");
        write("gone.tex", "x\n");
        write("chapters/a.tex", "a\n");
        assert_eq!(Status::of(&docs), Status::default());

        let run = |args: &[&str]| {
            let id = ["-c", "user.name=t", "-c", "user.email=t@example.org"];
            let more = [
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/nonexistent",
            ];
            git(top, id.iter().chain(&more).chain(args)).is_some()
        };
        if !run(&["init", "-q"]) {
            return; // no git here
        }
        let status = Status::of(&docs);
        assert!(status.in_repository() && status.head.is_none());
        assert_eq!(status.files.len(), 3);
        assert!(run(&["add", "."]) && run(&["commit", "-qm", "first"]));
        assert!(status.outdated());

        let clean = Status::of(&docs);
        assert!(clean.files.is_empty() && clean.head.is_some() && !clean.outdated());

        write("main.tex", "one\nTWO\n");
        write("chapters/new file.tex", "");
        write("chapters/a.aux", "");
        std::fs::remove_file(docs.join("gone.tex")).unwrap();
        let status = Status::of(&docs);
        let of = |name: &str| status.files.get(&docs.join(name)).copied();
        assert_eq!(of("main.tex"), Some(FileState::Changed));
        assert_eq!(of("gone.tex"), Some(FileState::Deleted));
        assert_eq!(of("chapters/new file.tex"), Some(FileState::New));
        assert_eq!(status.files.len(), 3);
        let chapters = docs.join("chapters");
        assert_eq!(status.folder_state(&chapters), Some(FileState::New));
        assert_eq!(status.folder_state(&docs), Some(FileState::Changed));
        assert_eq!(status.folder_state(&docs.join("chap")), None);

        let files = [docs.join("main.tex"), docs.join("chapters/new file.tex")];
        let mut base = Baselines::default();
        base.update(&files, &docs, status.head.clone());
        assert!(
            base.get(&files[0])
                .is_some_and(|t| same_text(t, "one\ntwo\n"))
        );
        assert_eq!(base.get(&files[1]), None);
        assert!(run(&["commit", "-qam", "second"]));
        base.update(&files, &docs, Status::of(&docs).head);
        assert!(
            base.get(&files[0])
                .is_some_and(|t| same_text(t, "one\nTWO\n"))
        );
    }
}
