//! An open text buffer.

use std::path::{Path, PathBuf};

use ropey::Rope;

/// An open document. Every edit bumps `version`, which the live preview uses to
/// discard results for outdated snapshots.
#[derive(Debug, Clone)]
pub struct Document {
    path: Option<PathBuf>,
    text: Rope,
    version: u64,
    saved_version: u64,
}

impl Document {
    pub fn new(path: Option<PathBuf>, text: &str) -> Self {
        Self {
            path,
            text: Rope::from_str(text),
            version: 0,
            saved_version: 0,
        }
    }

    pub fn open(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self::new(Some(path.to_path_buf()), &text))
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

    /// Marks the current version as saved, e.g. after writing a copy elsewhere.
    pub fn mark_saved(&mut self) {
        self.saved_version = self.version;
    }

    /// File name for display; `None` for unsaved buffers.
    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        let path = self.path.as_ref().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "document has no path")
        })?;
        std::fs::write(path, self.text.to_string())?;
        self.saved_version = self.version;
        Ok(())
    }

    pub fn save_as(&mut self, path: PathBuf) -> std::io::Result<()> {
        self.path = Some(path);
        self.save()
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
}
