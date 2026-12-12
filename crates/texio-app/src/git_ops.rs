//! Marks for what changed since the last commit: colours in the sidebar and on tabs, bars
//! next to the lines. Git runs on a thread of its own and is only read from.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use texio_core::git::{Baselines, FileState, Status, line_changes, same_text};

use crate::workspace::{OpenDoc, WorkspaceRust, qobject};

#[derive(Default)]
pub struct GitState {
    status: Status,
    base: Baselines,
    /// A look at the repository is under way; `again` if something happened meanwhile.
    running: bool,
    again: bool,
}

impl WorkspaceRust {
    /// Open files count with their unsaved text, the others as they are on disk.
    pub(crate) fn file_state(&self, path: &Path) -> Option<FileState> {
        let on_disk = self.git.status.files.get(path).copied();
        if on_disk == Some(FileState::Deleted) {
            return on_disk;
        }
        let doc = self.docs.iter().find(|d| d.doc.path() == Some(path));
        match doc.and_then(|d| Some((self.git.base.get(path)?, d))) {
            Some((base, d)) => {
                (!same_text(base, &d.doc.text().to_string())).then_some(FileState::Changed)
            }
            None => on_disk,
        }
    }

    pub(crate) fn folder_state(&self, folder: &Path) -> Option<FileState> {
        let edited = |d: &OpenDoc| {
            d.doc.is_dirty()
                && d.doc
                    .path()
                    .is_some_and(|p| p.starts_with(folder) && self.file_state(p).is_some())
        };
        match self.git.status.folder_state(folder) {
            None if self.git.status.in_repository() && self.docs.iter().any(edited) => {
                Some(FileState::Changed)
            }
            state => state,
        }
    }

    pub(crate) fn deleted_files(&self) -> Vec<PathBuf> {
        let files = self.git.status.files.iter();
        files
            .filter(|(_, state)| **state == FileState::Deleted)
            .map(|(path, _)| path.clone())
            .collect()
    }
}

pub(crate) fn state_name(state: Option<FileState>) -> &'static str {
    match state {
        Some(FileState::New) => "new",
        Some(FileState::Changed) => "changed",
        Some(FileState::Deleted) => "deleted",
        None => "",
    }
}

impl qobject::Workspace {
    /// Looks at the repository again, in the background.
    pub fn refresh_git(mut self: Pin<&mut Self>) {
        let Some(folder) = self.rust().root.clone() else {
            return;
        };
        let open: Vec<PathBuf> = self
            .rust()
            .docs
            .iter()
            .filter_map(|d| Some(d.doc.path()?.to_path_buf()))
            .collect();
        let mut base = {
            let mut rust = self.as_mut().rust_mut();
            if std::mem::replace(&mut rust.git.running, true) {
                rust.git.again = true;
                return;
            }
            rust.git.base.clone()
        };
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let status = Status::of(&folder);
            base.update(&open, &folder, status.head.clone());
            let _ = qt.queue(move |obj| obj.apply_git(folder, status, base));
        });
    }

    fn apply_git(mut self: Pin<&mut Self>, folder: PathBuf, status: Status, base: Baselines) {
        let (again, current) = {
            let mut rust = self.as_mut().rust_mut();
            rust.git.running = false;
            let current = rust.root.as_ref() == Some(&folder);
            if current {
                rust.git.status = status;
                rust.git.base = base;
            }
            (std::mem::take(&mut rust.git.again), current)
        };
        if current {
            self.as_mut().show_git_states();
        }
        if again {
            self.refresh_git();
        }
    }

    /// The folder changed: what is known belongs to the old one.
    pub(crate) fn forget_git(mut self: Pin<&mut Self>) {
        let mut rust = self.as_mut().rust_mut();
        rust.git.status = Status::default();
        rust.git.base = Baselines::default();
    }

    /// Brings sidebar, tabs and editors up to date.
    pub(crate) fn show_git_states(mut self: Pin<&mut Self>) {
        self.as_mut().refresh_tree();
        let revision = *self.git_revision() + 1;
        self.set_git_revision(revision);
    }

    /// Called every few seconds: notices commits and checkouts made elsewhere.
    pub fn poll_git(self: Pin<&mut Self>) {
        if self.rust().git.status.outdated() {
            self.refresh_git();
        }
    }

    pub fn git_state(&self, id: i32) -> QString {
        let path = self.rust().doc(id).and_then(|d| d.doc.path());
        QString::from(state_name(path.and_then(|p| self.rust().file_state(p))))
    }

    pub fn line_changes(&self, id: i32) -> QString {
        let changes = self.rust().doc(id).and_then(|d| {
            let base = self.rust().git.base.get(d.doc.path()?)?;
            Some(line_changes(base, &d.doc.text().to_string()))
        });
        QString::from(&serde_json::to_string(&changes.unwrap_or_default()).unwrap_or_default())
    }
}
