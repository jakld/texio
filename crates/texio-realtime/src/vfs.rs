//! The files the engine sees.
//!
//! A file is looked up among the unsaved buffers first, then in the seed folder (`.aux`,
//! `.bbl`, `.gls`, … of the last full build) and then in the project. Anything else is left
//! to the engine, which knows the TeX distribution. Files the engine writes never reach the
//! disk; they are kept in memory and shadow everything else once written, because LaTeX
//! reads its `.aux` file back at the end of a run.
//!
//! What one engine run has done so far ([`Run`]) is separate from the files themselves, so a
//! snapshot is a cheap clone and going back to it is an assignment.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::protocol::{Fid, Kind, PictureKey};

/// Maps the absolute path of an image to a stand-in that is faster to embed.
pub type ImageRedirect = Arc<dyn Fn(&Path) -> Option<PathBuf> + Send + Sync>;

/// Index of a file in the [`Vfs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId(pub usize);

/// [`Run::seen`] of a file the engine has not asked for.
pub const UNOPENED: i64 = -1;
/// [`Run::seen`] of a file that was missing or observed as a whole.
pub const EVERYTHING: i64 = i64::MAX;
/// Far more than any of the files of a real document.
const MAX_OUTPUT: usize = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    size: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Stamp> {
        let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        Some(Stamp {
            modified: m.modified().ok(),
            size: m.len(),
        })
    }
}

#[derive(Debug)]
struct DiskFile {
    stamp: Stamp,
    data: Arc<Vec<u8>>,
}

#[derive(Debug, Default)]
struct File {
    /// Normalised path, relative to the project if it is inside.
    path: String,
    buffer: Option<Arc<Vec<u8>>>,
    disk: Option<DiskFile>,
    pictures: HashMap<PictureKey, [f32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    None,
    Read,
    /// Written by this run: index into [`Vfs::outputs`] and length.
    Written(usize, usize),
}

#[derive(Debug, Clone, Copy)]
struct FileRun {
    seen: i64,
    /// End of the part that was sent to the engine, or [`EVERYTHING`] after its end was.
    sent: i64,
    access: Access,
    /// `seen` when the run began to write the file, as LaTeX does with its `.aux` file after
    /// reading it. What it sees later is its own output.
    read: i64,
}

const FRESH: FileRun = FileRun {
    seen: UNOPENED,
    sent: 0,
    access: Access::None,
    read: UNOPENED,
};

/// State of one engine run; cloned for every snapshot.
#[derive(Debug, Clone, Default)]
pub struct Run {
    files: Vec<FileRun>,
    open: HashMap<Fid, (FileId, Kind)>,
    outputs: usize,
    document: Option<FileId>,
    synctex: Option<FileId>,
    log: Option<FileId>,
    /// Files that were open when the engine last opened a file of its own.
    /// See [`Vfs::can_fork`].
    unsafe_until: Option<Vec<FileId>>,
}

/// A file differs from what the engine was given, from this offset on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub file: FileId,
    pub offset: i64,
}

/// What an `APND` query added to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Document,
    Other,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// Found under this name.
    File(FileId, String),
    /// Not a file of the project. `FileId` remembers that it was asked for.
    Missing(Option<FileId>),
}

pub struct Vfs {
    project_dir: PathBuf,
    seed_dir: Option<PathBuf>,
    redirect: Option<ImageRedirect>,
    /// Files that are found by their name alone, after those of the project.
    packages: HashMap<String, PathBuf>,
    files: Vec<File>,
    names: HashMap<String, FileId>,
    outputs: Vec<Vec<u8>>,
    run: Run,
}

/// Length of the part both have in common from the start.
pub fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 64;
    let blocks = a
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .zip(b.as_chunks::<BLOCK>().0)
        .take_while(|(x, y)| x == y)
        .count()
        * BLOCK;
    blocks
        + a[blocks..]
            .iter()
            .zip(&b[blocks..])
            .take_while(|(x, y)| x == y)
            .count()
}

/// Removes `.` and resolves `..` without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.push("..");
                } else {
                    out.pop();
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Files the engine may go on to read itself, with a file handle that is shared between a
/// process and its forks. Forking while one is open would corrupt the parent's position.
fn may_be_distribution_file(name: &str, kind: Kind) -> bool {
    const NEVER: [&str; 16] = [
        "aux", "toc", "lof", "lot", "lol", "out", "bbl", "bcf", "gls", "acr", "ind", "run.xml",
        "gz", "synctex", "brf", "loe",
    ];
    kind == Kind::TEX
        && !name.contains('/')
        && !NEVER
            .iter()
            .any(|e| name.strip_suffix(e).is_some_and(|stem| stem.ends_with('.')))
}

impl Vfs {
    pub fn new(
        project_dir: PathBuf,
        seed_dir: Option<PathBuf>,
        redirect: Option<ImageRedirect>,
    ) -> Self {
        Vfs {
            project_dir,
            seed_dir,
            redirect,
            packages: HashMap::new(),
            files: Vec::new(),
            names: HashMap::new(),
            outputs: Vec::new(),
            run: Run::default(),
        }
    }

    pub fn add_packages(&mut self, packages: HashMap<String, PathBuf>) {
        self.packages.extend(packages);
    }

    fn key(&self, path: &Path) -> String {
        let p = normalize(path);
        let rel = p.strip_prefix(&self.project_dir).unwrap_or(&p);
        rel.to_string_lossy().into_owned()
    }

    fn file_id(&mut self, key: &str) -> FileId {
        if let Some(&id) = self.names.get(key) {
            return id;
        }
        let id = FileId(self.files.len());
        self.files.push(File {
            path: key.to_owned(),
            ..File::default()
        });
        self.names.insert(key.to_owned(), id);
        id
    }

    fn state(&self, file: FileId) -> FileRun {
        self.run.files.get(file.0).copied().unwrap_or(FRESH)
    }

    fn state_mut(&mut self, file: FileId) -> &mut FileRun {
        if self.run.files.len() <= file.0 {
            self.run.files.resize(file.0 + 1, FRESH);
        }
        &mut self.run.files[file.0]
    }

    /// The path under which a file is known, for messages.
    pub fn path(&self, file: FileId) -> &str {
        &self.files[file.0].path
    }

    // --- snapshots ---------------------------------------------------------------------

    pub fn snapshot(&self) -> Run {
        let mut run = self.run.clone();
        run.outputs = self.outputs.len();
        run
    }

    /// Goes back to a snapshot of this run, or to the start of a new run.
    pub fn restore(&mut self, run: Run) {
        self.outputs.truncate(run.outputs);
        for f in &run.files {
            if let Access::Written(output, len) = f.access {
                self.outputs[output].truncate(len);
            }
        }
        self.run = run;
    }

    // --- what the engine has seen ------------------------------------------------------

    /// How much of `file` has influenced the run so far.
    pub fn seen(&self, file: FileId) -> i64 {
        self.state(file).seen
    }

    pub fn set_seen(&mut self, file: FileId, seen: i64) {
        self.state_mut(file).seen = seen;
    }

    /// Whether the engine may still hold bytes of `file` from `offset` on in its buffers.
    pub fn may_be_buffered(&self, change: Change) -> bool {
        self.state(change.file).sent > change.offset
    }

    /// Whether the engine can be forked now. It cannot while it may be reading a file of the
    /// TeX distribution by itself. Such a file is certainly closed once TeX goes on in a file
    /// that was open before.
    pub fn can_fork(&self) -> bool {
        self.run.unsafe_until.is_none()
    }

    /// Notes that TeX reads `file`.
    pub fn progressed(&mut self, file: FileId) {
        if self
            .run
            .unsafe_until
            .as_ref()
            .is_some_and(|open| open.contains(&file))
        {
            self.run.unsafe_until = None;
        }
    }

    // --- changes -----------------------------------------------------------------------

    fn is_written(&self, file: FileId) -> bool {
        matches!(self.state(file).access, Access::Written(..))
    }

    /// How much of the source of `file` the engine has seen.
    fn source_seen(&self, file: FileId) -> i64 {
        let state = self.state(file);
        match state.access {
            Access::Written(..) => state.read,
            _ => state.seen,
        }
    }

    /// Replaces the source of `file` and compares. `None` if the engine cannot notice.
    fn change(&mut self, file: FileId, apply: impl FnOnce(&mut File)) -> Option<Change> {
        let entry = &mut self.files[file.0];
        let source = |f: &File| {
            f.buffer
                .clone()
                .or_else(|| f.disk.as_ref().map(|d| d.data.clone()))
        };
        let old = source(entry);
        apply(entry);
        let new = source(entry);
        let seen = self.source_seen(file);
        if seen == UNOPENED {
            return None;
        }
        let offset = match (&old, &new) {
            (Some(a), Some(b)) => {
                let n = common_prefix(a, b);
                if n == a.len() && n == b.len() {
                    return None;
                }
                n
            }
            (None, None) => return None,
            _ => 0,
        };
        let offset = offset as i64;
        // For a file that is only read, the caller compares: the engine may have more of it
        // in its buffers than it has used.
        if self.is_written(file) && offset > seen {
            return None;
        }
        Some(Change { file, offset })
    }

    /// Sets the text of an open editor buffer.
    pub fn set_buffer(&mut self, path: &Path, text: Vec<u8>) -> Option<Change> {
        let key = self.key(path);
        let file = self.file_id(&key);
        self.change(file, |f| f.buffer = Some(Arc::new(text)))
    }

    /// Forgets an editor buffer: the file on disk counts again.
    pub fn close_buffer(&mut self, path: &Path) -> Option<Change> {
        let key = self.key(path);
        let file = *self.names.get(&key)?;
        let disk = self
            .locate(&key)
            .and_then(|p| Some((Stamp::of(&p)?, std::fs::read(&p).ok()?)));
        self.change(file, |f| {
            f.buffer = None;
            f.disk = disk.map(|(stamp, data)| DiskFile {
                stamp,
                data: Arc::new(data),
            });
        })
    }

    /// Looks for files that were changed, added or removed on disk since they were read.
    pub fn rescan(&mut self) -> Vec<Change> {
        let mut changes = Vec::new();
        for i in 0..self.files.len() {
            let file = FileId(i);
            if self.source_seen(file) == UNOPENED || self.files[i].buffer.is_some() {
                continue;
            }
            let key = self.files[i].path.clone();
            let location = self.locate(&key);
            let stamp = location.as_deref().and_then(Stamp::of);
            if stamp == self.files[i].disk.as_ref().map(|d| d.stamp) {
                continue;
            }
            let disk = location.and_then(|p| {
                Some(DiskFile {
                    stamp: stamp?,
                    data: Arc::new(std::fs::read(p).ok()?),
                })
            });
            changes.extend(self.change(file, |f| {
                f.disk = disk;
                f.pictures.clear();
            }));
        }
        changes
    }

    // --- queries -----------------------------------------------------------------------

    /// Where `key` is on disk: the seed folder goes before the project.
    fn locate(&self, key: &str) -> Option<PathBuf> {
        let rel = Path::new(key);
        if rel.is_relative()
            && let Some(seed) = &self.seed_dir
            && !rel.starts_with("..")
        {
            let p = seed.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
        // Absolute paths outside of the project (mostly system fonts) are for the engine.
        if rel.is_absolute() {
            return None;
        }
        let p = self.project_dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
        self.packages.get(key).filter(|p| p.is_file()).cloned()
    }

    /// Makes the contents of `key` available for reading.
    fn load(&mut self, key: &str) -> Option<FileId> {
        if let Some(&file) = self.names.get(key)
            && (self.files[file.0].buffer.is_some() || self.state(file).access != Access::None)
        {
            return Some(file);
        }
        let path = self.locate(key)?;
        let stamp = Stamp::of(&path)?;
        let file = self.file_id(key);
        let entry = &mut self.files[file.0];
        if entry.disk.as_ref().map(|d| d.stamp) != Some(stamp) {
            entry.disk = Some(DiskFile {
                stamp,
                data: Arc::new(std::fs::read(&path).ok()?),
            });
            entry.pictures.clear();
        }
        Some(file)
    }

    pub fn open_read(&mut self, fid: Fid, name: &str, kind: Kind) -> Opened {
        let key = self.key(Path::new(name));
        let mut found = self.load(&key).map(|f| (f, name.to_owned()));
        if found.is_none()
            && let Some(ext) = kind.extension()
        {
            found = self
                .load(&format!("{key}{ext}"))
                .map(|f| (f, format!("{name}{ext}")));
        }
        let Some((file, path)) = found else {
            if may_be_distribution_file(name, kind) {
                let open = self.run.open.values().map(|(f, _)| *f).collect();
                self.run.unsafe_until = Some(open);
            }
            // Remember the miss, in case the file turns up later.
            let outside = Path::new(&key).is_absolute();
            let file = (!outside).then(|| {
                // it may be a file that has been deleted since
                let file = self.file_id(&key);
                self.files[file.0].disk = None;
                file
            });
            return Opened::Missing(file);
        };
        self.run.open.insert(fid, (file, kind));
        let state = self.state_mut(file);
        if state.access == Access::None {
            state.access = Access::Read;
        }
        Opened::File(file, path)
    }

    pub fn open_write(&mut self, fid: Fid, name: &str) -> FileId {
        let key = self.key(Path::new(name));
        let file = self.file_id(&key);
        let output = self.outputs.len();
        self.outputs.push(Vec::new());
        let state = self.state_mut(file);
        if !matches!(state.access, Access::Written(..)) {
            state.read = state.seen;
        }
        state.access = Access::Written(output, 0);
        self.run.open.insert(fid, (file, Kind(*b"OTHR")));
        match Path::new(&key).extension().and_then(|e| e.to_str()) {
            Some("xdv") => self.run.document = Some(file),
            Some("synctex") => self.run.synctex = Some(file),
            Some("log") if self.run.log.is_none() => self.run.log = Some(file),
            _ => {}
        }
        file
    }

    pub fn open_file(&self, fid: Fid) -> Option<(FileId, Kind)> {
        self.run.open.get(&fid).copied()
    }

    pub fn close(&mut self, fid: Fid) {
        self.run.open.remove(&fid);
    }

    /// Current contents of a file as the engine would read it.
    pub fn contents(&self, file: FileId) -> &[u8] {
        let f = &self.files[file.0];
        match (self.state(file).access, &f.buffer, &f.disk) {
            (Access::Written(output, _), _, _) => &self.outputs[output],
            (_, Some(b), _) => b,
            (_, None, Some(d)) => &d.data,
            _ => &[],
        }
    }

    /// The bytes to answer a `READ` with, at most `max`.
    pub fn read(&mut self, file: FileId, pos: u32, max: u32) -> &[u8] {
        let len = self.contents(file).len();
        let start = (pos as usize).min(len);
        let end = start.saturating_add(max as usize).min(len);
        let state = self.state_mut(file);
        let sent = if start == end && max > 0 {
            EVERYTHING
        } else {
            end as i64
        };
        state.sent = state.sent.max(sent);
        &self.contents(file)[start..end]
    }

    pub fn append(&mut self, fid: Fid, data: &[u8]) -> Option<Output> {
        let (file, _) = self.open_file(fid)?;
        let Access::Written(output, len) = &mut self.state_mut(file).access else {
            return None;
        };
        *len += data.len();
        let output = *output;
        self.outputs[output].extend_from_slice(data);
        Some(if self.run.document == Some(file) {
            Output::Document
        } else {
            Output::Other
        })
    }

    /// Modification time in seconds; buffers count as just changed.
    pub fn mtime(&self, file: FileId) -> u32 {
        let f = &self.files[file.0];
        let time = match (&f.buffer, &f.disk) {
            (None, Some(d)) => d.stamp.modified,
            _ => Some(SystemTime::now()),
        };
        time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as u32)
    }

    pub fn picture(&self, name: &str, key: PictureKey) -> Option<[f32; 4]> {
        let file = *self.names.get(&self.key(Path::new(name)))?;
        // Only when this run has opened it, so a change still leads back here.
        if self.state(file).access != Access::Read {
            return None;
        }
        self.files[file.0].pictures.get(&key).copied()
    }

    pub fn set_picture(&mut self, name: &str, key: PictureKey, bounds: [f32; 4]) {
        if let Some(&file) = self.names.get(&self.key(Path::new(name))) {
            self.files[file.0].pictures.insert(key, bounds);
        }
    }

    // --- outputs -----------------------------------------------------------------------

    /// Whether the document writes without end, as with a half-written loop.
    pub fn is_flooded(&self) -> bool {
        self.outputs.iter().any(|o| o.len() > MAX_OUTPUT)
    }

    fn output(&self, file: Option<FileId>) -> Option<&[u8]> {
        file.map(|f| self.contents(f))
    }

    /// The XDV file as far as it has been written.
    pub fn document(&self) -> &[u8] {
        self.output(self.run.document).unwrap_or_default()
    }

    pub fn log(&self) -> &[u8] {
        self.output(self.run.log).unwrap_or_default()
    }

    pub fn synctex(&self) -> &[u8] {
        self.output(self.run.synctex).unwrap_or_default()
    }

    /// Absolute path of an image named in a special, and its stand-in if there is one.
    pub fn image(&self, name: &str) -> (PathBuf, Option<PathBuf>) {
        let path = self.project_dir.join(name);
        let stand_in = self.redirect.as_ref().and_then(|r| r(&path));
        (path, stand_in)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Vfs) {
        let dir = tempfile::tempdir().unwrap();
        for (p, text) in [
            ("proj/main.tex", "disk main"),
            ("proj/main.aux", "disk aux"),
            ("proj/ch/one.tex", "one"),
            ("seed/main.aux", "seed aux"),
        ] {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let vfs = Vfs::new(dir.path().join("proj"), Some(dir.path().join("seed")), None);
        (dir, vfs)
    }

    fn open(vfs: &mut Vfs, fid: Fid, name: &str) -> FileId {
        match vfs.open_read(fid, name, Kind::TEX) {
            Opened::File(f, _) => {
                vfs.set_seen(f, 0);
                f
            }
            Opened::Missing(_) => panic!("{name} not found"),
        }
    }

    #[test]
    fn lookup_order() {
        let (dir, mut vfs) = setup();
        let main = open(&mut vfs, 0, "main.tex");
        assert_eq!(vfs.contents(main), b"disk main");
        let aux = open(&mut vfs, 1, "./main.aux");
        assert_eq!(vfs.contents(aux), b"seed aux");

        // an unsaved buffer wins, whatever way the path is written
        let abs = dir.path().join("proj/ch/../ch/one.tex");
        assert_eq!(vfs.set_buffer(&abs, b"buffer".to_vec()), None);
        let one = vfs.open_read(2, "ch/one", Kind::TEX);
        let Opened::File(one, name) = one else {
            panic!()
        };
        assert_eq!(name, "ch/one.tex");
        assert_eq!(vfs.contents(one), b"buffer");

        // written files shadow everything
        vfs.open_write(3, "main.aux");
        vfs.append(3, b"new").unwrap();
        assert_eq!(vfs.contents(aux), b"new");

        assert!(matches!(
            vfs.open_read(4, "article.cls", Kind::TEX),
            Opened::Missing(Some(_))
        ));
        assert_eq!(
            vfs.open_read(4, "/usr/share/x.otf", Kind(*b"OTF\0")),
            Opened::Missing(None)
        );
    }

    #[test]
    fn changes_start_at_the_first_different_byte() {
        let (_dir, mut vfs) = setup();
        let main = open(&mut vfs, 0, "main.tex");
        let p = Path::new("main.tex");
        // same text as on disk
        assert_eq!(vfs.set_buffer(p, b"disk main".to_vec()), None);
        let at = |offset| Some(Change { file: main, offset });
        assert_eq!(vfs.set_buffer(p, b"disk mXain".to_vec()), at(6));
        assert_eq!(vfs.set_buffer(p, b"disk mXain and more".to_vec()), at(10));
        assert_eq!(vfs.set_buffer(p, b"disk".to_vec()), at(4));
        assert_eq!(vfs.close_buffer(p), at(4));
        assert_eq!(vfs.contents(main), b"disk main");
    }

    #[test]
    fn missing_files_can_appear() {
        let (dir, mut vfs) = setup();
        let Opened::Missing(Some(f)) = vfs.open_read(0, "new.tex", Kind::TEX) else {
            panic!()
        };
        vfs.set_seen(f, EVERYTHING);
        assert!(vfs.rescan().is_empty());
        std::fs::write(dir.path().join("proj/new.tex"), "now").unwrap();
        assert_eq!(vfs.rescan(), [Change { file: f, offset: 0 }]);
    }

    #[test]
    fn rescan_reports_changed_files_only() {
        let (dir, mut vfs) = setup();
        let main = open(&mut vfs, 0, "main.tex");
        open(&mut vfs, 1, "ch/one.tex");
        assert!(vfs.rescan().is_empty());
        std::fs::write(dir.path().join("proj/main.tex"), "disk mine").unwrap();
        // same length and maybe the same second: make sure the stamp differs
        let f = std::fs::File::options()
            .write(true)
            .open(dir.path().join("proj/main.tex"))
            .unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(
            vfs.rescan(),
            [Change {
                file: main,
                offset: 6
            }]
        );
    }

    #[test]
    fn rescan_notices_files_that_were_read_and_then_written() {
        let (dir, mut vfs) = setup();
        let aux = open(&mut vfs, 0, "main.aux");
        vfs.set_seen(aux, 8);
        vfs.close(0);
        assert_eq!(vfs.open_write(1, "main.aux"), aux);
        vfs.append(1, b"own output");
        vfs.close(1);
        // LaTeX reads its own output at the end
        assert_eq!(open(&mut vfs, 2, "main.aux"), aux);
        vfs.set_seen(aux, EVERYTHING);
        let log = vfs.open_write(3, "main.log");
        assert!(vfs.rescan().is_empty());

        std::fs::write(dir.path().join("seed/main.aux"), "seed new").unwrap();
        std::fs::write(dir.path().join("proj/main.log"), "of a build").unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(dir.path().join("seed/main.aux"))
            .unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(
            vfs.rescan(),
            [Change {
                file: aux,
                offset: 5
            }]
        );
        assert_ne!(aux, log);
        assert_eq!(vfs.contents(aux), b"own output");
    }

    #[test]
    fn snapshots_restore_outputs_and_positions() {
        let (_dir, mut vfs) = setup();
        let main = open(&mut vfs, 0, "main.tex");
        vfs.open_write(1, "main.xdv");
        assert_eq!(vfs.append(1, b"page1"), Some(Output::Document));
        vfs.set_seen(main, 4);
        let snapshot = vfs.snapshot();

        vfs.append(1, b"page2");
        vfs.open_write(2, "main.log");
        vfs.append(2, b"log");
        vfs.set_seen(main, 9);
        vfs.close(0);
        assert_eq!(vfs.document(), b"page1page2");

        vfs.restore(snapshot.clone());
        assert_eq!(vfs.document(), b"page1");
        assert_eq!(vfs.log(), b"");
        assert_eq!(vfs.seen(main), 4);
        assert!(vfs.open_file(0).is_some() && vfs.open_file(2).is_none());
        // and again after different output
        vfs.append(1, b"other");
        vfs.restore(snapshot);
        assert_eq!(vfs.document(), b"page1");
        vfs.restore(Run::default());
        assert_eq!(vfs.seen(main), UNOPENED);
        assert_eq!(vfs.document(), b"");
    }

    #[test]
    fn no_fork_while_the_engine_reads_its_own_files() {
        let (_dir, mut vfs) = setup();
        let main = open(&mut vfs, 0, "main.tex");
        assert!(vfs.can_fork());
        vfs.open_read(1, "chapters/one.aux", Kind::TEX);
        vfs.open_read(1, "main.toc", Kind::TEX);
        assert!(vfs.can_fork());
        vfs.open_read(1, "hyperref.sty", Kind::TEX);
        assert!(!vfs.can_fork());
        // a file opened from within the package changes nothing
        let aux = open(&mut vfs, 2, "main.aux");
        vfs.progressed(aux);
        assert!(!vfs.can_fork());
        vfs.progressed(main);
        assert!(vfs.can_fork());
    }

    #[test]
    fn prefix_lengths() {
        let a = vec![b'x'; 200];
        let mut b = a.clone();
        assert_eq!(common_prefix(&a, &b), 200);
        b[130] = b'y';
        assert_eq!(common_prefix(&a, &b), 130);
        assert_eq!(common_prefix(&a, &b[..100]), 100);
        assert_eq!(common_prefix(b"", b"a"), 0);
    }
}
