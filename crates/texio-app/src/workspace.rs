//! `Workspace`: the open project folder, its file tree, open documents (tabs) and outline.
//!
//! Tabs are addressed by stable ids so QML can keep one editor per tab alive.
//! Lists for QML (tree, outline) are passed as JSON strings.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde::Serialize;
use texio_core::git::FileState;
use texio_core::outline::{BufferedSources, outline};
use texio_core::project::{find_main_file, resolve_root};
use texio_core::tree::list_tree;
use texio_core::{Document, Settings, paths};

use crate::git_ops::state_name;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, root_path, cxx_name = "rootPath")]
        #[qproperty(QString, root_url, cxx_name = "rootUrl")]
        #[qproperty(QString, root_name, cxx_name = "rootName")]
        #[qproperty(QString, main_file, cxx_name = "mainFile")]
        #[qproperty(QString, tree_json, cxx_name = "treeJson")]
        #[qproperty(QString, outline_json, cxx_name = "outlineJson")]
        #[qproperty(i32, current_id, cxx_name = "currentId")]
        /// Bumped whenever tab titles or dirty flags change.
        #[qproperty(i32, revision)]
        /// Bumped whenever it is known anew what changed since the last commit.
        #[qproperty(i32, git_revision, cxx_name = "gitRevision")]
        /// The branch of the git remote that has new commits, e.g. “origin/main”, or "".
        #[qproperty(QString, remote_news, cxx_name = "remoteNews")]
        // ── Build state (see build_ops.rs) ──
        /// A full build is running.
        #[qproperty(bool, building)]
        /// A live preview build is running.
        #[qproperty(bool, previewing)]
        /// The last finished build was a live build.
        #[qproperty(bool, live_build, cxx_name = "liveBuild")]
        /// "idle" | "running" | "ok" | "warnings" | "errors" | "failed"
        #[qproperty(QString, build_state, cxx_name = "buildState")]
        #[qproperty(QString, build_summary, cxx_name = "buildSummary")]
        /// Pages to display: JSON list of `{src, first, count}`, `count` -1 for a whole file.
        #[qproperty(QString, pages_json, cxx_name = "pagesJson")]
        /// The PDF of the first page (a private copy); empty when there is no preview.
        #[qproperty(QString, pdf_url, cxx_name = "pdfUrl")]
        /// The preview can be updated region by region (see texio-build's `exact`).
        #[qproperty(bool, preview_ready, cxx_name = "previewReady")]
        /// Contents lists or page references in the preview are out of date (see `settle`).
        #[qproperty(bool, preview_stale, cxx_name = "previewStale")]
        /// The real-time engine follows every edit (see realtime_ops.rs).
        #[qproperty(bool, realtime_ready, cxx_name = "realtimeReady")]
        /// The pages on screen come from the real-time engine, not from an exact build.
        #[qproperty(bool, realtime_shown, cxx_name = "realtimeShown")]
        /// Bumped whenever the displayed pages change.
        #[qproperty(i32, pdf_serial, cxx_name = "pdfSerial")]
        #[qproperty(QString, diagnostics_json, cxx_name = "diagnosticsJson")]
        #[qproperty(QString, build_log, cxx_name = "buildLog")]
        #[qproperty(i32, error_count, cxx_name = "errorCount")]
        #[qproperty(i32, warning_count, cxx_name = "warningCount")]
        #[qproperty(i32, build_millis, cxx_name = "buildMillis")]
        type Workspace = super::WorkspaceRust;

        #[qinvokable]
        #[cxx_name = "openFolder"]
        fn open_folder(self: Pin<&mut Workspace>, path: &QString) -> bool;

        /// Opens a folder, or a file together with its folder (command-line argument).
        #[qinvokable]
        #[cxx_name = "openPath"]
        fn open_path(self: Pin<&mut Workspace>, path: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "restoreLastFolder"]
        fn restore_last_folder(self: Pin<&mut Workspace>) -> bool;

        #[qinvokable]
        #[cxx_name = "toggleFolder"]
        fn toggle_folder(self: Pin<&mut Workspace>, path: &QString);

        #[qinvokable]
        #[cxx_name = "refreshTree"]
        fn refresh_tree(self: Pin<&mut Workspace>);

        // ── Changes since the last commit (see git_ops.rs) ──
        #[qinvokable]
        #[cxx_name = "refreshGit"]
        fn refresh_git(self: Pin<&mut Workspace>);

        #[qinvokable]
        #[cxx_name = "pollGit"]
        fn poll_git(self: Pin<&mut Workspace>);

        /// Asks the git remote, in the background, whether it has new commits.
        #[qinvokable]
        #[cxx_name = "checkRemote"]
        fn check_remote(self: Pin<&mut Workspace>);

        /// Takes the notice about them away.
        #[qinvokable]
        #[cxx_name = "dismissRemote"]
        fn dismiss_remote(self: Pin<&mut Workspace>);

        /// "new" | "changed" | "deleted" | ""
        #[qinvokable]
        #[cxx_name = "gitState"]
        fn git_state(self: &Workspace, id: i32) -> QString;

        /// JSON list of `{first, count, kind}`, `first` counted from 0.
        #[qinvokable]
        #[cxx_name = "lineChanges"]
        fn line_changes(self: &Workspace, id: i32) -> QString;

        /// Opens (or focuses) a file; returns its tab id, or 0 on failure.
        #[qinvokable]
        #[cxx_name = "openFile"]
        fn open_file(self: Pin<&mut Workspace>, path: &QString) -> i32;

        #[qinvokable]
        #[cxx_name = "newFile"]
        fn new_file(self: Pin<&mut Workspace>) -> i32;

        #[qinvokable]
        #[cxx_name = "closeTab"]
        fn close_tab(self: Pin<&mut Workspace>, id: i32);

        #[qinvokable]
        fn activate(self: Pin<&mut Workspace>, id: i32);

        #[qinvokable]
        fn text(self: &Workspace, id: i32) -> QString;

        #[qinvokable]
        #[cxx_name = "setText"]
        fn set_text(self: Pin<&mut Workspace>, id: i32, text: &QString);

        /// Saves a tab; returns false if it has no path yet (QML then asks for one).
        #[qinvokable]
        fn save(self: Pin<&mut Workspace>, id: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "saveAs"]
        fn save_as(self: Pin<&mut Workspace>, id: i32, path: &QString) -> bool;

        /// The path a file chosen in “Save As” is saved to: with an ending.
        #[qinvokable]
        #[cxx_name = "saveTarget"]
        fn save_target(self: &Workspace, chosen: &QString) -> QString;

        /// Whether that is another file than the one chosen and exists: nobody asked then
        /// whether it may be replaced.
        #[qinvokable]
        #[cxx_name = "replacesUnasked"]
        fn replaces_unasked(self: &Workspace, chosen: &QString) -> bool;

        /// Where “Save As” starts: the file of the tab, or its name in the project folder.
        #[qinvokable]
        #[cxx_name = "saveSuggestion"]
        fn save_suggestion(self: &Workspace, id: i32) -> QString;

        /// Saves every dirty tab that has a path; returns false if any could not be saved.
        #[qinvokable]
        #[cxx_name = "saveAll"]
        fn save_all(self: Pin<&mut Workspace>) -> bool;

        #[qinvokable]
        #[cxx_name = "tabTitle"]
        fn tab_title(self: &Workspace, id: i32) -> QString;

        #[qinvokable]
        #[cxx_name = "tabPath"]
        fn tab_path(self: &Workspace, id: i32) -> QString;

        #[qinvokable]
        #[cxx_name = "isDirty"]
        fn is_dirty(self: &Workspace, id: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "hasPath"]
        fn has_path(self: &Workspace, id: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "hasUnsaved"]
        fn has_unsaved(self: &Workspace) -> bool;

        #[qinvokable]
        #[cxx_name = "idForPath"]
        fn id_for_path(self: &Workspace, path: &QString) -> i32;

        #[qinvokable]
        #[cxx_name = "useAsMainFile"]
        fn use_as_main_file(self: Pin<&mut Workspace>, path: &QString);

        #[qinvokable]
        #[cxx_name = "refreshOutline"]
        fn refresh_outline(self: Pin<&mut Workspace>);

        /// Path relative to the project folder, for display.
        #[qinvokable]
        #[cxx_name = "displayPath"]
        fn display_path(self: &Workspace, path: &QString) -> QString;

        /// Full build (latexmk / tectonic) of the current root document.
        #[qinvokable]
        fn build(self: Pin<&mut Workspace>, engine: &QString);

        /// Live preview build from the current (unsaved) buffers.
        #[qinvokable]
        #[cxx_name = "liveUpdate"]
        fn live_update(self: Pin<&mut Workspace>, engine: &QString);

        /// Updates contents lists and page references; call it when nobody is typing.
        #[qinvokable]
        fn settle(self: Pin<&mut Workspace>, engine: &QString);

        /// Switches the real-time preview; `alone` if no exact builds follow it.
        #[qinvokable]
        #[cxx_name = "configureRealtime"]
        fn configure_realtime(self: Pin<&mut Workspace>, enabled: bool, alone: bool);

        /// Pages (0-based) on screen: they are updated first.
        #[qinvokable]
        #[cxx_name = "setVisiblePages"]
        fn set_visible_pages(self: &Workspace, first: i32, last: i32);

        /// The line being edited, for when the exact preview is on screen.
        #[qinvokable]
        #[cxx_name = "expectEdit"]
        fn expect_edit(self: &Workspace, path: &QString, line: i32);

        /// Forward search: JSON list of rectangles `{page, x, y, width, height}` (PDF points).
        #[qinvokable]
        #[cxx_name = "forwardSearch"]
        fn forward_search(self: Pin<&mut Workspace>, path: &QString, line: i32) -> QString;

        /// Inverse search: JSON `{path, line}` or an empty string.
        #[qinvokable]
        #[cxx_name = "inverseSearch"]
        fn inverse_search(self: Pin<&mut Workspace>, page: i32, x: f64, y: f64) -> QString;

        /// Completion for the current line up to the cursor: JSON `{start, items}` or "".
        #[qinvokable]
        fn complete(self: &Workspace, before: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "cancelBuild"]
        fn cancel_build(self: Pin<&mut Workspace>);

        // ── Files changed by other programs (see disk_ops.rs) ──
        /// Looks at the open files: takes changes over, or marks a conflict with unsaved ones.
        /// Text that is still on its way from an editor has to be here before.
        #[qinvokable]
        #[cxx_name = "followDisk"]
        fn follow_disk(self: Pin<&mut Workspace>);

        /// The file of this tab was changed while there were unsaved changes in it.
        #[qinvokable]
        #[cxx_name = "hasConflict"]
        fn has_conflict(self: &Workspace, id: i32) -> bool;

        /// The first tab with a conflict, or 0.
        #[qinvokable]
        #[cxx_name = "firstConflict"]
        fn first_conflict(self: &Workspace) -> i32;

        /// Ends a conflict: with the text of the file, or with the one in the editor.
        #[qinvokable]
        #[cxx_name = "resolveConflict"]
        fn resolve_conflict(self: Pin<&mut Workspace>, id: i32, use_disk: bool);

        /// Turns `shown` into the text of the tab: JSON `{start, end, insert, cursor}`.
        #[qinvokable]
        #[cxx_name = "patchFor"]
        fn patch_for(self: &Workspace, id: i32, shown: &QString, cursor: i32) -> QString;

        /// The text of a tab was replaced by what is on disk.
        #[qsignal]
        #[cxx_name = "textReplaced"]
        fn text_replaced(self: Pin<&mut Workspace>, id: i32);

        /// The repository is at another commit: files may have changed that are not open.
        #[qsignal]
        #[cxx_name = "headMoved"]
        fn head_moved(self: Pin<&mut Workspace>);

        #[qsignal]
        #[cxx_name = "tabOpened"]
        fn tab_opened(self: Pin<&mut Workspace>, id: i32);

        #[qsignal]
        #[cxx_name = "tabClosed"]
        fn tab_closed(self: Pin<&mut Workspace>, id: i32);

        /// A user-facing message (errors, confirmations).
        #[qsignal]
        fn message(self: Pin<&mut Workspace>, text: &QString, error: bool);
    }

    impl cxx_qt::Threading for Workspace {}
}

pub struct OpenDoc {
    pub id: i32,
    pub doc: Document,
    pub untitled: Option<String>,
}

pub struct WorkspaceRust {
    root_path: QString,
    root_url: QString,
    root_name: QString,
    main_file: QString,
    tree_json: QString,
    outline_json: QString,
    current_id: i32,
    revision: i32,
    git_revision: i32,
    remote_news: QString,
    building: bool,
    previewing: bool,
    live_build: bool,
    build_state: QString,
    build_summary: QString,
    pages_json: QString,
    preview_ready: bool,
    preview_stale: bool,
    realtime_ready: bool,
    realtime_shown: bool,
    pdf_url: QString,
    pdf_serial: i32,
    diagnostics_json: QString,
    build_log: QString,
    error_count: i32,
    warning_count: i32,
    build_millis: i32,
    pub(crate) build: crate::build_ops::BuildState,
    pub(crate) realtime: crate::realtime_ops::RealtimeState,
    pub(crate) git: crate::git_ops::GitState,
    /// SyncTeX data of the PDFs on screen by file, parsed on first use.
    pub(crate) synctex: HashMap<PathBuf, Option<texio_synctex::Synctex>>,
    /// Labels, citations and definitions for completion (refreshed with the outline).
    pub(crate) index: texio_core::completion::ProjectIndex,

    pub(crate) root: Option<PathBuf>,
    expanded: HashSet<PathBuf>,
    pub(crate) docs: Vec<OpenDoc>,
    next_id: i32,
    untitled_count: u32,
}

impl Default for WorkspaceRust {
    fn default() -> Self {
        Self {
            root_path: QString::default(),
            root_url: QString::default(),
            root_name: QString::default(),
            main_file: QString::default(),
            tree_json: QString::from("[]"),
            outline_json: QString::from("[]"),
            current_id: 0,
            revision: 0,
            git_revision: 0,
            remote_news: QString::default(),
            building: false,
            previewing: false,
            live_build: false,
            build_state: QString::from("idle"),
            build_summary: QString::default(),
            pages_json: QString::from("[]"),
            preview_ready: false,
            preview_stale: false,
            realtime_ready: false,
            realtime_shown: false,
            pdf_url: QString::default(),
            pdf_serial: 0,
            diagnostics_json: QString::from("[]"),
            build_log: QString::default(),
            error_count: 0,
            warning_count: 0,
            build_millis: 0,
            build: Default::default(),
            realtime: Default::default(),
            git: Default::default(),
            synctex: HashMap::new(),
            index: Default::default(),
            root: None,
            expanded: HashSet::new(),
            docs: Vec::new(),
            next_id: 1,
            untitled_count: 0,
        }
    }
}

#[derive(Serialize)]
struct TreeItem {
    path: String,
    name: String,
    depth: u32,
    dir: bool,
    expanded: bool,
    /// Since the last commit: "new" | "changed" | "deleted" | "".
    state: &'static str,
}

#[derive(Serialize)]
struct OutlineItem {
    level: u8,
    title: String,
    path: String,
    line: u32,
}

pub(crate) fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("texio").join("settings.toml"))
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

impl WorkspaceRust {
    pub(crate) fn doc(&self, id: i32) -> Option<&OpenDoc> {
        self.docs.iter().find(|d| d.id == id)
    }

    pub(crate) fn doc_mut(&mut self, id: i32) -> Option<&mut OpenDoc> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    /// Open buffers keyed by path (for outline, builds and completion).
    pub(crate) fn buffers(&self) -> HashMap<PathBuf, String> {
        self.docs
            .iter()
            .filter_map(|d| Some((d.doc.path()?.to_path_buf(), d.doc.text().to_string())))
            .collect()
    }

    /// The file to compile: the current tab's root (magic comment / own \documentclass),
    /// else the project's main file.
    pub(crate) fn effective_root(&self) -> Option<PathBuf> {
        if let Some(d) = self.doc(self.current_id)
            && let Some(path) = d.doc.path()
            && let Some(root) = resolve_root(path, &d.doc.text().to_string())
        {
            // “../main.tex” seen from a chapter: one file has one path here
            return Some(paths::canonical(&root));
        }
        let main = self.main_file.to_string();
        (!main.is_empty()).then(|| PathBuf::from(main))
    }
}

impl qobject::Workspace {
    pub(crate) fn notify(self: Pin<&mut Self>, text: &str, error: bool) {
        self.message(&qs(text), error);
    }

    pub(crate) fn bump_revision(mut self: Pin<&mut Self>) {
        let r = *self.revision() + 1;
        self.as_mut().set_revision(r);
    }

    fn remember_folder(&self, root: &Path) {
        let Some(path) = settings_path() else { return };
        let mut settings = Settings::load(&path).unwrap_or_default();
        settings.last_folder = Some(root.to_path_buf());
        if let Err(e) = settings.save(&path) {
            eprintln!("texio: {e}");
        }
    }

    pub fn open_folder(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let root = paths::from_qml(&path.to_string());
        if !root.is_dir() {
            self.notify(&format!("“{}” is not a folder.", root.display()), true);
            return false;
        }
        let root = paths::canonical(&root);
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let main = remembered_main(&root).or_else(|| find_main_file(&root));

        {
            let mut rust = self.as_mut().rust_mut();
            rust.root = Some(root.clone());
            rust.expanded.clear();
        }
        let shown = qs(&root.to_string_lossy());
        if *self.root_path() == shown {
            // opened once more: whoever looks at a new project looks again
            self.as_mut().root_path_changed();
        }
        self.as_mut().set_root_path(shown);
        self.as_mut().set_root_url(qs(&paths::to_url(&root)));
        self.as_mut().set_root_name(qs(&name));
        self.as_mut().set_main_file(qs(&main
            .as_ref()
            .map(|m| m.to_string_lossy().into_owned())
            .unwrap_or_default()));
        self.as_mut().forget_git();
        self.as_mut().refresh_tree();
        self.remember_folder(&root);

        if let Some(main) = main {
            self.as_mut().open_file(&qs(&main.to_string_lossy()));
        }
        // after opening the file, so that its lines are compared in the first go
        self.as_mut().refresh_git();
        self.as_mut().refresh_outline();
        self.as_mut().show_existing_pdf();
        true
    }

    pub fn open_path(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let p = paths::from_qml(&path.to_string());
        if p.is_dir() {
            return self.open_folder(path);
        }
        if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
            self.as_mut().open_folder(&qs(&parent.to_string_lossy()));
        }
        self.open_file(path) > 0
    }

    pub fn restore_last_folder(self: Pin<&mut Self>) -> bool {
        let last = settings_path()
            .and_then(|p| Settings::load(&p).ok())
            .and_then(|s| s.last_folder);
        match last {
            Some(dir) if dir.is_dir() => self.open_folder(&qs(&dir.to_string_lossy())),
            _ => false,
        }
    }

    pub fn toggle_folder(mut self: Pin<&mut Self>, path: &QString) {
        let p = PathBuf::from(path.to_string());
        {
            let mut rust = self.as_mut().rust_mut();
            if !rust.expanded.remove(&p) {
                rust.expanded.insert(p);
            }
        }
        self.refresh_tree();
    }

    pub fn refresh_tree(mut self: Pin<&mut Self>) {
        let json = match &self.rust().root {
            Some(root) => {
                let gone = self.rust().deleted_files();
                let items: Vec<TreeItem> = list_tree(root, &self.rust().expanded, &gone)
                    .into_iter()
                    .map(|e| TreeItem {
                        state: state_name(match (e.deleted, e.dir) {
                            (true, _) => Some(FileState::Deleted),
                            (false, true) => self.rust().folder_state(&e.path),
                            (false, false) => self.rust().file_state(&e.path),
                        }),
                        path: e.path.to_string_lossy().into_owned(),
                        name: e.name,
                        depth: e.depth,
                        dir: e.dir,
                        expanded: e.expanded,
                    })
                    .collect();
                serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
            }
            None => "[]".into(),
        };
        self.as_mut().set_tree_json(qs(&json));
    }

    pub fn open_file(mut self: Pin<&mut Self>, path: &QString) -> i32 {
        let p = paths::from_qml(&path.to_string());
        let p = paths::canonical(&p);
        if let Some(id) = self
            .rust()
            .docs
            .iter()
            .find(|d| d.doc.path() == Some(&p))
            .map(|d| d.id)
        {
            self.activate(id);
            return id;
        }
        match Document::open(&p) {
            Ok(doc) => {
                let id = self.as_mut().add_doc(doc, None);
                self.as_mut().refresh_git();
                self.as_mut().refresh_outline();
                id
            }
            Err(e) => {
                let what = if e.kind() == std::io::ErrorKind::InvalidData {
                    "it is not a text file".to_string()
                } else {
                    e.to_string()
                };
                self.notify(&format!("Could not open {}: {what}", p.display()), true);
                0
            }
        }
    }

    fn add_doc(mut self: Pin<&mut Self>, doc: Document, untitled: Option<String>) -> i32 {
        let id = {
            let mut rust = self.as_mut().rust_mut();
            let id = rust.next_id;
            rust.next_id += 1;
            rust.docs.push(OpenDoc { id, doc, untitled });
            id
        };
        self.as_mut().tab_opened(id);
        self.as_mut().set_current_id(id);
        self.bump_revision();
        id
    }

    pub fn new_file(mut self: Pin<&mut Self>) -> i32 {
        let name = {
            let mut rust = self.as_mut().rust_mut();
            rust.untitled_count += 1;
            format!("untitled-{}.tex", rust.untitled_count)
        };
        self.add_doc(Document::new(None, ""), Some(name))
    }

    pub fn close_tab(mut self: Pin<&mut Self>, id: i32) {
        let (closed, next) = {
            let mut rust = self.as_mut().rust_mut();
            let Some(idx) = rust.docs.iter().position(|d| d.id == id) else {
                return;
            };
            let closed = rust.docs.remove(idx);
            let n = rust.docs.len();
            let next = if n > 0 {
                rust.docs[idx.min(n - 1)].id
            } else {
                0
            };
            (closed, next)
        };
        if let Some(path) = closed.doc.path() {
            self.buffer_closed(path.to_path_buf());
        }
        self.as_mut().tab_closed(id);
        if *self.current_id() == id {
            self.as_mut().set_current_id(next);
        }
        self.bump_revision();
    }

    pub fn activate(self: Pin<&mut Self>, id: i32) {
        if self.rust().doc(id).is_some() {
            self.set_current_id(id);
        }
    }

    pub fn text(&self, id: i32) -> QString {
        self.rust()
            .doc(id)
            .map(|d| qs(&d.doc.text().to_string()))
            .unwrap_or_default()
    }

    pub fn set_text(mut self: Pin<&mut Self>, id: i32, text: &QString) {
        let text = text.to_string();
        let (dirty_changed, edited) = {
            let mut rust = self.as_mut().rust_mut();
            let Some(d) = rust.doc_mut(id) else { return };
            let was_dirty = d.doc.is_dirty();
            let changed = d.doc.text() != text.as_str();
            d.doc.set_text(&text);
            (
                was_dirty != d.doc.is_dirty(),
                d.doc.path().filter(|_| changed).map(Path::to_path_buf),
            )
        };
        if dirty_changed {
            self.as_mut().bump_revision();
            self.as_mut().show_git_states();
        }
        if let Some(path) = edited {
            self.buffer_edited(path, text);
        }
    }

    pub fn save(mut self: Pin<&mut Self>, id: i32) -> bool {
        let result = {
            let mut rust = self.as_mut().rust_mut();
            let Some(d) = rust.doc_mut(id) else {
                return false;
            };
            if d.doc.path().is_none() {
                return false;
            }
            let saved = d.doc.save();
            // the editor then shows the choice, so the message says what to do
            saved.map_err(|e| {
                let path = d.doc.path().unwrap();
                match path.file_name().filter(|_| d.doc.has_conflict()) {
                    Some(name) => format!(
                        "{} changed on disk. Choose a version first.",
                        name.to_string_lossy()
                    ),
                    None => format!("Could not save {}: {e}", path.display()),
                }
            })
        };
        match result {
            Ok(()) => {
                self.as_mut().bump_revision();
                self.as_mut().refresh_outline();
                self.as_mut().refresh_git();
                true
            }
            Err(msg) => {
                self.as_mut().bump_revision();
                self.notify(&msg, true);
                false
            }
        }
    }

    pub fn save_as(mut self: Pin<&mut Self>, id: i32, path: &QString) -> bool {
        let p = paths::from_qml(&path.to_string());
        let result = {
            let mut rust = self.as_mut().rust_mut();
            let Some(d) = rust.doc_mut(id) else {
                return false;
            };
            d.untitled = None;
            d.doc.save_as(p.clone())
        };
        match result {
            Ok(()) => {
                self.as_mut().bump_revision();
                self.as_mut().refresh_tree();
                self.as_mut().refresh_outline();
                self.as_mut().refresh_git();
                true
            }
            Err(e) => {
                self.notify(&format!("Could not save {}: {e}", p.display()), true);
                false
            }
        }
    }

    pub fn save_target(&self, chosen: &QString) -> QString {
        let target = paths::with_tex_ending(&paths::from_qml(&chosen.to_string()));
        qs(&target.to_string_lossy())
    }

    pub fn replaces_unasked(&self, chosen: &QString) -> bool {
        let chosen = paths::from_qml(&chosen.to_string());
        let target = paths::with_tex_ending(&chosen);
        target != chosen && target.exists()
    }

    pub fn save_suggestion(&self, id: i32) -> QString {
        let file = self.rust().doc(id).and_then(|d| match d.doc.path() {
            Some(path) => Some(path.to_path_buf()),
            None => Some(self.rust().root.as_ref()?.join(d.untitled.as_ref()?)),
        });
        file.map(|f| qs(&paths::to_url(&f))).unwrap_or_default()
    }

    pub fn save_all(mut self: Pin<&mut Self>) -> bool {
        let ids: Vec<i32> = self
            .rust()
            .docs
            .iter()
            .filter(|d| d.doc.is_dirty())
            .map(|d| d.id)
            .collect();
        let mut ok = true;
        for id in ids {
            ok &= self.as_mut().save(id);
        }
        ok
    }

    pub fn tab_title(&self, id: i32) -> QString {
        self.rust()
            .doc(id)
            .map(|d| {
                qs(&d
                    .untitled
                    .clone()
                    .or_else(|| d.doc.file_name())
                    .unwrap_or_default())
            })
            .unwrap_or_default()
    }

    pub fn tab_path(&self, id: i32) -> QString {
        self.rust()
            .doc(id)
            .and_then(|d| d.doc.path())
            .map(|p| qs(&p.to_string_lossy()))
            .unwrap_or_default()
    }

    pub fn is_dirty(&self, id: i32) -> bool {
        self.rust().doc(id).is_some_and(|d| d.doc.is_dirty())
    }

    pub fn has_path(&self, id: i32) -> bool {
        self.rust().doc(id).is_some_and(|d| d.doc.path().is_some())
    }

    pub fn has_unsaved(&self) -> bool {
        self.rust().docs.iter().any(|d| d.doc.is_dirty())
    }

    pub fn id_for_path(&self, path: &QString) -> i32 {
        let p = PathBuf::from(path.to_string());
        self.rust()
            .docs
            .iter()
            .find(|d| d.doc.path() == Some(&p))
            .map_or(0, |d| d.id)
    }

    pub fn use_as_main_file(mut self: Pin<&mut Self>, path: &QString) {
        let p = paths::from_qml(&path.to_string());
        if let (Some(root), Some(settings_file)) = (self.rust().root.clone(), settings_path()) {
            let mut settings = Settings::load(&settings_file).unwrap_or_default();
            settings.main_files.insert(
                root.to_string_lossy().into_owned(),
                p.to_string_lossy().into_owned(),
            );
            if let Err(e) = settings.save(&settings_file) {
                eprintln!("texio: {e}");
            }
        }
        self.as_mut().set_main_file(qs(&p.to_string_lossy()));
        self.as_mut().ensure_realtime();
        self.refresh_outline();
    }

    pub fn refresh_outline(mut self: Pin<&mut Self>) {
        let json = match self.rust().effective_root() {
            Some(root) => {
                let buffers = self.rust().buffers();
                self.as_mut().rust_mut().index = texio_core::completion::ProjectIndex::build(
                    &root,
                    &BufferedSources { buffers: &buffers },
                );
                let items: Vec<OutlineItem> =
                    outline(&root, &BufferedSources { buffers: &buffers })
                        .into_iter()
                        .map(|e| OutlineItem {
                            level: e.level,
                            title: e.title,
                            path: e.file.to_string_lossy().into_owned(),
                            line: e.line,
                        })
                        .collect();
                serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
            }
            None => "[]".into(),
        };
        self.as_mut().set_outline_json(qs(&json));
    }

    pub fn display_path(&self, path: &QString) -> QString {
        let p = PathBuf::from(path.to_string());
        let shown = match &self.rust().root {
            Some(root) => p.strip_prefix(root).unwrap_or(&p).to_path_buf(),
            None => p,
        };
        qs(&shown.to_string_lossy())
    }
}

/// The main file the user picked for `root` with “Use as Main File”, if it still exists.
fn remembered_main(root: &Path) -> Option<PathBuf> {
    let settings = Settings::load(&settings_path()?).ok()?;
    let main = PathBuf::from(settings.main_files.get(root.to_string_lossy().as_ref())?);
    main.is_file().then_some(main)
}
