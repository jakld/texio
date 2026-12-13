//! Files that other programs change while they are open here, `git pull` for example: they are
//! read again, unless that would cost unsaved changes. Then the user chooses.

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use texio_core::document::patch;

use crate::workspace::qobject;

impl qobject::Workspace {
    pub fn follow_disk(mut self: Pin<&mut Self>) {
        let mut replaced = Vec::new();
        let mut marked = false;
        for d in &mut self.as_mut().rust_mut().docs {
            let before = (d.doc.is_dirty(), d.doc.has_conflict());
            if d.doc.follow_disk() {
                replaced.push(d.id);
            }
            marked |= before != (d.doc.is_dirty(), d.doc.has_conflict());
        }
        if marked {
            self.as_mut().bump_revision();
        }
        self.texts_replaced(&replaced);
    }

    /// Tells everybody who works with the text.
    fn texts_replaced(mut self: Pin<&mut Self>, ids: &[i32]) {
        for &id in ids {
            let text: Option<(PathBuf, String)> = self
                .rust()
                .doc(id)
                .and_then(|d| Some((d.doc.path()?.to_path_buf(), d.doc.text().to_string())));
            self.as_mut().text_replaced(id);
            if let Some((path, text)) = text {
                self.as_mut().buffer_edited(path, text);
            }
        }
        if !ids.is_empty() {
            self.as_mut().refresh_outline();
            self.refresh_git();
        }
    }

    pub fn has_conflict(&self, id: i32) -> bool {
        self.rust().doc(id).is_some_and(|d| d.doc.has_conflict())
    }

    pub fn first_conflict(&self) -> i32 {
        let mut docs = self.rust().docs.iter();
        docs.find(|d| d.doc.has_conflict()).map_or(0, |d| d.id)
    }

    pub fn resolve_conflict(mut self: Pin<&mut Self>, id: i32, use_disk: bool) {
        let failed = {
            let mut rust = self.as_mut().rust_mut();
            let Some(d) = rust.doc_mut(id) else { return };
            if use_disk {
                d.doc.use_disk().err().map(|e| e.to_string())
            } else {
                d.doc.keep_mine();
                None
            }
        };
        self.as_mut().bump_revision();
        match failed {
            Some(e) => self.notify(&format!("Could not read the file: {e}"), true),
            None if use_disk => self.texts_replaced(&[id]),
            None => {}
        }
    }

    pub fn patch_for(&self, id: i32, shown: &QString, cursor: i32) -> QString {
        let patch = self.rust().doc(id).map(|d| {
            let cursor = cursor.max(0) as usize;
            patch(&shown.to_string(), &d.doc.text().to_string(), cursor)
        });
        QString::from(&serde_json::to_string(&patch).unwrap_or_default())
    }
}
