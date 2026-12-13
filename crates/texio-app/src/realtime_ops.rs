//! The real-time preview of the `Workspace`: keeps the engine's document in step with the
//! editor and shows its pages until exact ones arrive.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc::{Sender, channel};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use texio_build::log::Severity;

use crate::build_ops::{Status, project_cache_dir};
use crate::realtime::{self, Chooser, RtCommand, RtDoc, RtEvent};
use crate::workspace::qobject;

#[derive(Default)]
pub struct RealtimeState {
    enabled: bool,
    /// Real-time diagnostics are shown, as no exact build follows.
    alone: bool,
    /// The document the engine runs on, and the way to reach it.
    session: Option<(PathBuf, Sender<RtCommand>)>,
    /// Events of earlier sessions are dropped.
    generation: u64,
    complained: bool,
    /// The references of an exact run of the whole document have been passed on.
    referenced: bool,
    pub(crate) doc: RtDoc,
    pub(crate) chooser: Chooser,
}

impl RealtimeState {
    pub(crate) fn send(&self, command: RtCommand) {
        if let Some((_, sender)) = &self.session {
            let _ = sender.send(command);
        }
    }
}

impl qobject::Workspace {
    /// Switches the real-time preview on or off. `alone`: no exact build follows it.
    pub fn configure_realtime(mut self: Pin<&mut Self>, enabled: bool, alone: bool) {
        {
            let mut rust = self.as_mut().rust_mut();
            rust.realtime.enabled = enabled;
            rust.realtime.alone = alone;
        }
        self.ensure_realtime();
    }

    /// Starts the engine for the current root document, or stops it.
    pub(crate) fn ensure_realtime(mut self: Pin<&mut Self>) {
        let enabled = self.rust().realtime.enabled;
        let main = self.rust().effective_root().filter(|_| enabled);
        if self.rust().realtime.session.as_ref().map(|s| &s.0) == main.as_ref() {
            return;
        }
        let generation = {
            let mut rust = self.as_mut().rust_mut();
            let rt = &mut rust.realtime;
            rt.generation += 1;
            rt.session = None;
            rt.complained = false;
            rt.referenced = false;
            rt.doc = RtDoc::default();
            rt.generation
        };
        self.as_mut().set_realtime_ready(false);
        if let Some(main) = main {
            let project = self
                .rust()
                .root
                .clone()
                .or_else(|| main.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let cache = project_cache_dir(&project);
            let (sender, commands) = channel();
            for (path, text) in self.rust().buffers() {
                let _ = sender.send(RtCommand::Buffer(path, text));
            }
            self.as_mut().rust_mut().realtime.session = Some((main.clone(), sender));
            let qt = self.qt_thread();
            std::thread::spawn(move || {
                realtime::run(&main, &cache, commands, move |events| {
                    let _ = qt.queue(move |obj| obj.apply_realtime(generation, events));
                });
            });
        }
        self.refresh_view();
    }

    fn apply_realtime(mut self: Pin<&mut Self>, generation: u64, events: Vec<RtEvent>) {
        if self.rust().realtime.generation != generation {
            return;
        }
        let mut log = None;
        for event in events {
            match &event {
                RtEvent::Fatal(e) => {
                    eprintln!("texio: real-time preview: {e}");
                    let first = {
                        let mut rust = self.as_mut().rust_mut();
                        !std::mem::replace(&mut rust.realtime.complained, true)
                    };
                    if first {
                        let text = "The real-time preview is not available for this document. \
                                    The exact preview is used instead.";
                        self.as_mut().message(&QString::from(text), false);
                    }
                }
                RtEvent::Page(..) => self.as_mut().rust_mut().realtime.chooser.page_arrived(),
                RtEvent::Log {
                    diagnostics,
                    log: text,
                } => log = Some((diagnostics.clone(), text.clone())),
                _ => {}
            }
            self.as_mut().rust_mut().realtime.doc.apply(event);
        }
        let ready = self.rust().realtime.doc.ready;
        if *self.realtime_ready() != ready {
            self.as_mut().set_realtime_ready(ready);
        }
        self.as_mut().refresh_view();
        if let Some((diagnostics, log)) = log
            && self.rust().realtime.alone
            && *self.realtime_shown()
        {
            let dir = self.rust().root.clone().unwrap_or_default();
            let errors = diagnostics.iter().any(|d| d.severity == Severity::Error);
            self.apply_status(
                &dir,
                &Status {
                    live: true,
                    diagnostics: &diagnostics,
                    log: &log,
                    millis: 0,
                    failed: errors,
                    no_pdf: false,
                    spawn_error: None,
                },
            );
        }
    }

    /// The text of an open file has changed.
    pub(crate) fn buffer_edited(mut self: Pin<&mut Self>, path: PathBuf, text: String) {
        self.as_mut().ensure_realtime();
        let mut rust = self.as_mut().rust_mut();
        rust.realtime.chooser.edited();
        rust.realtime.send(RtCommand::Buffer(path, text));
    }

    pub(crate) fn buffer_closed(&self, path: PathBuf) {
        self.rust().realtime.send(RtCommand::Close(path));
    }

    /// An exact run of the whole document has ended: there may be new references, citations
    /// and contents. The engine has to start over for them, so later live builds (`full` is
    /// false) do not interrupt it again; the exact pages that follow have them right.
    pub(crate) fn exact_run_ended(mut self: Pin<&mut Self>, full: bool) {
        let mut rust = self.as_mut().rust_mut();
        if full || !rust.realtime.referenced {
            rust.realtime.referenced = true;
            rust.realtime.send(RtCommand::Rescan);
        }
    }

    /// Pages on screen; they are set first.
    pub fn set_visible_pages(&self, first: i32, last: i32) {
        let first = first.max(0) as usize;
        let last = (last.max(0) as usize).max(first);
        self.rust().realtime.send(RtCommand::Visible(first, last));
    }

    /// While exact pages are on screen, their numbers may differ from the engine's: tells it
    /// where the line being edited is.
    pub fn expect_edit(&self, path: &QString, line: i32) {
        let rt = &self.rust().realtime;
        let Some(sync) = rt.doc.synctex.as_ref().filter(|_| rt.session.is_some()) else {
            return;
        };
        let path = PathBuf::from(path.to_string());
        if let Some(r) = sync.forward(&path, line.max(1) as u32).first() {
            let page = r.page as usize;
            rt.send(RtCommand::Visible(page, page + 1));
        }
    }
}
