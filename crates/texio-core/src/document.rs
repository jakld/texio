//! An open text buffer.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ropey::Rope;
use serde::Serialize;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use crate::git::same_text;

/// A file changed this recently may still be being written.
const SETTLED: Duration = Duration::from_millis(200);

/// Tells whether a file was written, without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        Some(Self {
            modified: m.modified().ok(),
            len: m.len(),
        })
    }

    fn settled(&self) -> bool {
        // (a time in the future says nothing about now)
        self.modified
            .and_then(|t| t.elapsed().ok())
            .is_none_or(|age| age > SETTLED)
    }
}

/// An open document. Every edit bumps `version`, which the live preview uses to
/// discard results for outdated snapshots.
#[derive(Debug, Clone)]
pub struct Document {
    path: Option<PathBuf>,
    text: Rope,
    version: u64,
    saved_version: u64,
    /// What the file held when it was last read or written, and its stamp then.
    base: Rope,
    stamp: Option<Stamp>,
    conflict: bool,
}

impl Document {
    pub fn new(path: Option<PathBuf>, text: &str) -> Self {
        let text = Rope::from_str(text);
        Self {
            path,
            base: text.clone(),
            text,
            version: 0,
            saved_version: 0,
            stamp: None,
            conflict: false,
        }
    }

    pub fn open(path: &Path) -> std::io::Result<Self> {
        // before reading: a write in between is then noticed later
        let stamp = Stamp::of(path);
        let text = std::fs::read_to_string(path)?;
        let mut doc = Self::new(Some(path.to_path_buf()), &text);
        doc.stamp = stamp;
        Ok(doc)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn text(&self) -> &Rope {
        &self.text
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    /// Replaces the characters in `start..end` (char indices) with `insert`.
    pub fn replace(&mut self, start: usize, end: usize, insert: &str) {
        self.text.remove(start..end);
        self.text.insert(start, insert);
        self.version += 1;
    }

    /// Replaces the whole content. Returns `false` (and keeps the version) when nothing changed.
    pub fn set_text(&mut self, text: &str) -> bool {
        if self.text == text {
            return false;
        }
        self.text = Rope::from_str(text);
        self.version += 1;
        true
    }

    /// File name for display; `None` for unsaved buffers.
    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    }

    /// Writes the text to the file, unless another program changed that meanwhile: then it is
    /// left alone and the document is in [conflict](Self::has_conflict).
    pub fn save(&mut self) -> std::io::Result<()> {
        let path = self.target()?;
        if let Some(stamp) = Stamp::of(&path)
            && self.stamp != Some(stamp)
            && !std::fs::read(&path).is_ok_and(|disk| self.knows(&String::from_utf8_lossy(&disk)))
        {
            self.conflict = true;
            return Err(std::io::Error::other("another program changed it"));
        }
        self.write(&path)
    }

    /// Writes to another file, whatever that holds.
    pub fn save_as(&mut self, path: PathBuf) -> std::io::Result<()> {
        self.path = Some(path.clone());
        self.write(&path)
    }

    fn target(&self) -> std::io::Result<PathBuf> {
        self.path.clone().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "document has no path")
        })
    }

    fn write(&mut self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.text.to_string())?;
        self.base = self.text.clone();
        self.in_step(Stamp::of(path));
        Ok(())
    }

    /// Text and file are the same.
    fn in_step(&mut self, stamp: Option<Stamp>) {
        self.saved_version = self.version;
        self.stamp = stamp;
        self.conflict = false;
    }

    /// Nothing is lost if this is overwritten.
    fn knows(&self, disk: &str) -> bool {
        self.base == disk || same_text(&self.text.to_string(), disk)
    }

    /// The file was changed by another program while there were unsaved changes here.
    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    /// Takes over what another program wrote. Returns whether the text was replaced; with
    /// unsaved changes it never is, the document is then in [conflict](Self::has_conflict).
    pub fn follow_disk(&mut self) -> bool {
        let Some(path) = &self.path else { return false };
        // A deleted file comes back with the next save, as before.
        let Some(stamp) = Stamp::of(path) else {
            self.conflict = false;
            return false;
        };
        if self.stamp == Some(stamp) {
            self.conflict = false;
            return false;
        }
        if !stamp.settled() {
            return false; // next time
        }
        // not a text file (any more): left to `save`
        let Ok(disk) = std::fs::read_to_string(path) else {
            return false;
        };
        let mine = self.text.to_string();
        if same_text(&mine, &disk) {
            self.base = Rope::from_str(&disk);
            self.in_step(Some(stamp));
            false
        } else if self.base == disk.as_str() {
            self.stamp = Some(stamp);
            self.conflict = false;
            false
        } else if self.is_dirty() && !same_text(&mine, &self.base.to_string()) {
            self.conflict = true;
            false
        } else {
            self.take(&disk, stamp);
            true
        }
    }

    fn take(&mut self, disk: &str, stamp: Stamp) {
        self.set_text(disk);
        self.base = self.text.clone();
        self.in_step(Some(stamp));
    }

    /// Ends a conflict with the text of the file.
    pub fn use_disk(&mut self) -> std::io::Result<()> {
        let path = self.target()?;
        let stamp = Stamp::of(&path).ok_or(std::io::ErrorKind::NotFound)?;
        let disk = std::fs::read_to_string(&path)?;
        self.take(&disk, stamp);
        Ok(())
    }

    /// Ends a conflict with the text here: it stays unsaved, and saving overwrites the file as
    /// it is now.
    pub fn keep_mine(&mut self) {
        self.stamp = self.path.as_deref().and_then(Stamp::of);
        self.conflict = false;
    }
}

/// How to turn one text into another in an editor: replace `start..end` by `insert`.
/// Positions count UTF-16 units, as Qt does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Patch {
    pub start: usize,
    pub end: usize,
    pub insert: String,
    /// Where the cursor belongs afterwards: in the same line as before.
    pub cursor: usize,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The patch from `old` to `new`; `new` may have Windows line ends, `old` (the text of the
/// editor) has not.
pub fn patch(old: &str, new: &str, cursor: usize) -> Patch {
    let new = new.replace("\r\n", "\n");
    let before: Vec<&str> = old.split_inclusive('\n').collect();
    let after: Vec<&str> = new.split_inclusive('\n').collect();

    let same_start = before.iter().zip(&after).take_while(|(a, b)| a == b);
    let first = same_start.count();
    let rest = before.len().min(after.len()) - first;
    let same_end = before.iter().rev().zip(after.iter().rev());
    let last = same_end.take(rest).take_while(|(a, b)| a == b).count();
    let length = |lines: &[&str]| lines.iter().map(|l| units(l)).sum::<usize>();

    // the line the cursor is in, and how far
    let (mut line, mut column) = (0, cursor);
    while line < before.len() && column >= units(before[line]) && before[line].ends_with('\n') {
        column -= units(before[line]);
        line += 1;
    }
    let deadline = std::time::Instant::now() + Duration::from_millis(200);
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &before, &after, Some(deadline));
    let (new_line, column) = ops
        .iter()
        .find_map(|op| match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } if (old_index..old_index + len).contains(&line) => {
                Some((new_index + line - old_index, column))
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } if (old_index..old_index + old_len).contains(&line) => {
                Some((new_index + (line - old_index).min(new_len - 1), column))
            }
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } if (old_index..old_index + old_len).contains(&line) => Some((new_index, 0)),
            _ => None,
        })
        // in the empty line at the end: stays behind the line before it
        .unwrap_or_else(|| {
            let behind = ops.iter().find_map(|op| match *op {
                DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } if old_index + len == line => Some(new_index + len),
                _ => None,
            });
            let end = if line == 0 { 0 } else { after.len() };
            (behind.unwrap_or(end), 0)
        });
    let room = after
        .get(new_line)
        .map_or(0, |l| units(l.trim_end_matches('\n')));

    Patch {
        start: length(&before[..first]),
        end: length(&before[..before.len() - last]),
        insert: after[first..after.len() - last].concat(),
        cursor: length(&after[..new_line]) + column.min(room),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_bump_version_and_dirty_flag() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = Document::new(None, "Hallo Welt");
        assert!(!doc.is_dirty());
        doc.replace(6, 10, "texio");
        assert_eq!(doc.text().to_string(), "Hallo texio");
        assert_eq!(doc.version(), 1);
        assert!(doc.is_dirty());
        assert!(!doc.set_text("Hallo texio"));
        assert_eq!(doc.version(), 1);

        let path = dir.path().join("a.tex");
        doc.save_as(path.clone()).unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(
            Document::open(&path).unwrap().text().to_string(),
            "Hallo texio"
        );
    }

    /// Another program writes the file; the time tells the writes of a test apart.
    fn write(path: &Path, text: &str, age: u64) {
        std::fs::write(path, text).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn follows_other_programs_while_nothing_is_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.tex");
        write(&path, "one\n", 90);
        let mut doc = Document::open(&path).unwrap();
        assert!(!doc.follow_disk());

        write(&path, "two\n", 80);
        assert!(doc.follow_disk());
        assert_eq!(doc.text().to_string(), "two\n");
        assert!(!doc.is_dirty() && !doc.has_conflict());

        // written again without a change
        write(&path, "two\n", 70);
        assert!(!doc.follow_disk());
        // perhaps only half of it is there yet
        write(&path, "thr", 0);
        assert!(!doc.follow_disk());
        assert_eq!(doc.text().to_string(), "two\n");
        write(&path, "three\n", 60);
        assert!(doc.follow_disk());

        // typed and taken back: nothing to lose
        doc.set_text("three!\n");
        doc.set_text("three\n");
        write(&path, "four\n", 50);
        assert!(doc.follow_disk());
        assert_eq!(doc.text().to_string(), "four\n");

        // a deleted file stays open and can be saved
        std::fs::remove_file(&path).unwrap();
        assert!(!doc.follow_disk());
        doc.set_text("five\n");
        doc.save().unwrap();
        assert_eq!(read(&path), "five\n");
    }

    #[test]
    fn never_overwrites_what_others_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.tex");
        write(&path, "one\n", 90);
        let open = || {
            write(&path, "one\n", 90);
            let mut doc = Document::open(&path).unwrap();
            doc.set_text("mine\n");
            doc
        };

        // noticed by looking, or not before saving
        for look in [true, false] {
            let mut doc = open();
            write(&path, "theirs\n", 80);
            if look {
                assert!(!doc.follow_disk());
                assert!(doc.has_conflict());
            }
            assert!(doc.save().is_err());
            assert!(doc.has_conflict() && doc.is_dirty());
            assert_eq!(read(&path), "theirs\n");
            assert_eq!(doc.text().to_string(), "mine\n");

            doc.keep_mine();
            assert!(!doc.has_conflict() && doc.is_dirty() && !doc.follow_disk());
            doc.save().unwrap();
            assert_eq!(read(&path), "mine\n");
        }

        let mut doc = open();
        write(&path, "theirs\n", 80);
        assert!(doc.save().is_err());
        doc.use_disk().unwrap();
        assert!(!doc.has_conflict() && !doc.is_dirty());
        assert_eq!(doc.text().to_string(), "theirs\n");

        // deciding to keep mine covers what was there then, not what comes later
        let mut doc = open();
        write(&path, "theirs\n", 80);
        doc.keep_mine();
        write(&path, "theirs again\n", 70);
        assert!(doc.save().is_err());
        assert_eq!(read(&path), "theirs again\n");

        // the other program took its change back, or made the same one
        let mut doc = open();
        write(&path, "theirs\n", 80);
        doc.follow_disk();
        write(&path, "one\n", 70);
        assert!(!doc.follow_disk());
        assert!(!doc.has_conflict() && doc.is_dirty());
        write(&path, "mine\r\n", 60);
        assert!(!doc.follow_disk());
        assert!(!doc.has_conflict() && !doc.is_dirty());

        // no text any more
        let mut doc = open();
        std::fs::write(&path, [0xff, 0xfe, 0]).unwrap();
        assert!(doc.save().is_err() && doc.has_conflict());
        assert!(doc.use_disk().is_err() && doc.has_conflict());
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe, 0]);
    }

    /// Applies the patch; `|` marks the cursor.
    fn patched(old: &str, new: &str) -> String {
        let at = units(&old[..old.find('|').unwrap()]);
        let old = old.replace('|', "");
        let p = patch(&old, new, at);
        let mut text: Vec<u16> = old.encode_utf16().collect();
        text.splice(p.start..p.end, p.insert.encode_utf16());
        assert_eq!(
            String::from_utf16(&text).unwrap(),
            new.replace("\r\n", "\n")
        );
        text.splice(p.cursor..p.cursor, "|".encode_utf16());
        String::from_utf16(&text).unwrap()
    }

    #[test]
    fn a_patch_keeps_the_cursor_in_its_line() {
        assert_eq!(patched("a\nb|b\nc\n", "x\na\nbb\nc\n"), "x\na\nb|b\nc\n");
        assert_eq!(
            patched("ä😀\nb|b\nc\n", "ü😀\nnew\nbb\nC\n"),
            "ü😀\nnew\nb|b\nC\n"
        );
        assert_eq!(patched("a\nlong l|ine\nc", "a\nshort\nc"), "a\nshort|\nc");
        assert_eq!(patched("a\ngo|ne\nc\n", "a\nc\n"), "a\n|c\n");
        assert_eq!(patched("a\nb\n|", "a\nb\nc\n"), "a\nb\n|c\n");
        assert_eq!(patched("a\nb|", "a\nb\nc"), "a\nb|\nc");
        assert_eq!(patched("|", "a\r\nb\r\n"), "|a\nb\n");
        assert_eq!(patched("a\nb|\n", ""), "|");
        assert_eq!(patched("a|\na\na\n", "a\na\n"), "a|\na\n");
        let p = patch("a\nb\nc\n", "a\nb\nc\n", 3);
        assert_eq!((p.start, p.end, p.insert.as_str(), p.cursor), (6, 6, "", 3));
    }
}
