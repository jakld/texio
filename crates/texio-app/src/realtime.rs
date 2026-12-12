//! The real-time preview as the window sees it: which pages the engine has delivered, and
//! whether they or the exact pages are on screen. The engine itself runs in `texio-realtime`
//! on a thread of its own; this module also starts it and passes messages back and forth.

// Where there is no engine, most of this is never used.
#![cfg_attr(not(unix), allow(dead_code))]

use std::path::PathBuf;
use std::sync::Arc;

use texio_build::log::{Diagnostic, Severity};
use texio_synctex::Synctex;

/// A PDF file with a single page.
#[derive(Debug, Clone, PartialEq)]
pub struct RtPage {
    pub pdf: PathBuf,
    pub w: f32,
    pub h: f32,
}

/// What the engine's thread reports.
#[derive(Debug)]
pub enum RtEvent {
    Page(usize, RtPage),
    Count(usize),
    Log {
        diagnostics: Vec<Diagnostic>,
        log: String,
    },
    Finished(bool),
    Synctex(Arc<Synctex>),
    Fatal(String),
}

/// To the engine's thread. It stops when the sending half is dropped.
pub enum RtCommand {
    Buffer(PathBuf, String),
    Close(PathBuf),
    Rescan,
    Visible(usize, usize),
}

/// The document as the real-time engine sees it.
#[derive(Default)]
pub struct RtDoc {
    /// `None`: not rendered yet.
    pub pages: Vec<Option<RtPage>>,
    pub synctex: Option<Arc<Synctex>>,
    /// The engine has been through the whole document once, so its pages can be used.
    pub ready: bool,
    /// Page count of the run in progress.
    count: usize,
    errors: usize,
    aborted: bool,
    /// Errors in the last run whose end was taken over.
    accepted_errors: usize,
}

impl RtDoc {
    pub fn apply(&mut self, event: RtEvent) {
        match event {
            RtEvent::Page(index, page) => {
                if index >= self.pages.len() {
                    self.pages.resize(index + 1, None);
                }
                self.pages[index] = Some(page);
            }
            RtEvent::Count(n) => {
                self.count = n;
                if n > self.pages.len() {
                    self.pages.resize(n, None);
                }
            }
            RtEvent::Log { diagnostics, log } => {
                self.errors = diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count();
                // (the engine does not stop after 100 errors)
                self.aborted = ["Emergency stop", "Fatal error occurred"]
                    .iter()
                    .any(|s| log.contains(s));
            }
            RtEvent::Finished(complete) => {
                if !complete {
                    self.ready = false;
                } else if !self.ready {
                    self.ready = !self.aborted && !self.pages.is_empty();
                    self.accept_end();
                } else if !self.aborted && self.errors <= self.accepted_errors {
                    self.accept_end();
                }
                // Otherwise half a command has swallowed the rest of the document: keep the
                // pages behind it until it is finished.
            }
            RtEvent::Synctex(s) => self.synctex = Some(s),
            RtEvent::Fatal(_) => self.ready = false,
        }
    }

    fn accept_end(&mut self) {
        self.pages.truncate(self.count);
        self.accepted_errors = self.errors;
    }
}

/// Decides between real-time and exact pages. Edits are counted; a build knows how many its
/// text had.
#[derive(Default)]
pub struct Chooser {
    pub edits: u64,
    /// The exact pages on screen (or ready to be) contain this many edits.
    exact: u64,
    exact_errors: usize,
    /// The engine has delivered pages since the last edit of an exactly shown document.
    news: bool,
    pub realtime: bool,
}

impl Chooser {
    pub fn edited(&mut self) {
        self.edits += 1;
        if !self.realtime {
            self.news = false;
        }
    }

    pub fn page_arrived(&mut self) {
        self.news = true;
    }

    /// Exact pages of a text with `edits` edits have arrived. `force`: show them in any case
    /// if they are up to date.
    pub fn exact_arrived(&mut self, edits: u64, errors: usize, force: bool) {
        // After an error (often half a command) the exact preview keeps the old page; the
        // real-time page shows more of what was typed.
        if edits >= self.edits && (force || errors <= self.exact_errors || !self.realtime) {
            self.exact = edits;
            self.exact_errors = errors;
        }
    }

    /// Whether real-time pages should be on screen now.
    pub fn choose(&mut self, rt: &RtDoc, have_exact: bool) -> bool {
        self.realtime = if have_exact {
            rt.ready && self.edits > self.exact && (self.news || self.realtime)
        } else {
            rt.pages.iter().any(Option::is_some)
        };
        self.realtime
    }
}

#[cfg(unix)]
mod engine {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::sync::{Arc, Weak};
    use std::time::Duration;

    use texio_build::log::parse_log;
    use texio_realtime::{Event, Options, Session};
    use texio_synctex::Synctex;

    use super::{RtCommand, RtEvent, RtPage};

    /// SyncTeX data is read once the engine has been quiet for this long.
    const IDLE: Duration = Duration::from_millis(150);

    pub fn available() -> bool {
        texio_realtime::find_engine().is_some()
            && texio_build::runner::find_program("xdvipdfmx").is_some()
    }

    /// Runs the engine on `main` until the sender of `commands` is gone.
    pub fn run(
        main: &Path,
        cache: &Path,
        commands: Receiver<RtCommand>,
        send: impl Fn(Vec<RtEvent>) + Send + 'static,
    ) {
        let dir = main.parent().unwrap_or(Path::new("/")).to_path_buf();
        let images = cache.join("img");
        let base = dir.clone();
        let started = Session::with_options(Options {
            main,
            project_dir: &dir,
            // references, citations and contents as the exact preview knows them
            seed_dir: Some(&cache.join("seeds")),
            cache_dir: &cache.join("realtime"),
            engine: None,
            image_redirect: Some(Arc::new(move |path: &Path| {
                let stand_in = images.join(path.strip_prefix(&base).ok()?);
                stand_in.is_file().then_some(stand_in)
            })),
        });
        let (session, events) = match started {
            Ok((session, events)) => (Arc::new(session), events),
            Err(e) => return send(vec![RtEvent::Fatal(e.to_string())]),
        };
        let weak = Arc::downgrade(&session);
        let forward = std::thread::spawn(move || follow(&events, &weak, &dir, send));
        for c in commands {
            match c {
                RtCommand::Buffer(path, text) => session.update_buffer(&path, text),
                RtCommand::Close(path) => session.close_buffer(&path),
                RtCommand::Rescan => session.rescan(),
                RtCommand::Visible(first, last) => session.set_visible(first..last + 1),
            }
        }
        drop(session);
        let _ = forward.join();
    }

    fn follow(
        events: &Receiver<Event>,
        session: &Weak<Session>,
        dir: &Path,
        send: impl Fn(Vec<RtEvent>),
    ) {
        let mut synctex_due = false;
        loop {
            let first = if synctex_due {
                match events.recv_timeout(IDLE) {
                    Ok(e) => e,
                    Err(RecvTimeoutError::Timeout) => {
                        synctex_due = false;
                        let text = session.upgrade().and_then(|s| s.synctex());
                        if let Some(s) = text.and_then(|t| Synctex::parse(&t, dir).ok()) {
                            send(vec![RtEvent::Synctex(Arc::new(s))]);
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match events.recv() {
                    Ok(e) => e,
                    Err(_) => return,
                }
            };
            let mut batch = Vec::new();
            for event in std::iter::once(first).chain(events.try_iter()) {
                match event {
                    Event::PagesChanged(pages) => batch.extend(pages.into_iter().map(|p| {
                        let (pdf, w, h) = (p.pdf_path, p.w, p.h);
                        RtEvent::Page(p.index, RtPage { pdf, w, h })
                    })),
                    Event::PageCount(n) => batch.push(RtEvent::Count(n)),
                    Event::Log(log) => batch.push(RtEvent::Log {
                        diagnostics: parse_log(&log, dir),
                        log,
                    }),
                    Event::Finished { complete } => {
                        synctex_due |= complete;
                        batch.push(RtEvent::Finished(complete));
                    }
                    Event::Fatal(e) => batch.push(RtEvent::Fatal(e)),
                }
            }
            send(batch);
        }
    }
}

#[cfg(not(unix))]
mod engine {
    use std::path::Path;
    use std::sync::mpsc::Receiver;

    use super::{RtCommand, RtEvent};

    pub fn available() -> bool {
        false
    }

    pub fn run(
        _main: &Path,
        _cache: &Path,
        _commands: Receiver<RtCommand>,
        send: impl Fn(Vec<RtEvent>) + Send + 'static,
    ) {
        send(vec![RtEvent::Fatal("not available on this system".into())]);
    }
}

pub use engine::{available, run};

#[cfg(test)]
mod tests {
    use super::*;

    fn page(n: u8) -> RtPage {
        RtPage {
            pdf: PathBuf::from(format!("{n}.pdf")),
            w: 595.0,
            h: 842.0,
        }
    }

    fn log(errors: usize, text: &str) -> RtEvent {
        RtEvent::Log {
            diagnostics: vec![
                Diagnostic {
                    severity: Severity::Error,
                    file: None,
                    line: None,
                    message: String::new(),
                };
                errors
            ],
            log: text.into(),
        }
    }

    fn doc(pages: usize) -> RtDoc {
        let mut d = RtDoc::default();
        d.apply(RtEvent::Count(pages));
        for i in 0..pages {
            d.apply(RtEvent::Page(i, page(i as u8)));
        }
        d.apply(log(0, ""));
        d.apply(RtEvent::Finished(true));
        assert!(d.ready);
        d
    }

    #[test]
    fn unfinished_commands_do_not_take_pages_away() {
        let mut d = doc(5);
        for (errors, text, left) in [(1, "", 5), (0, "Emergency stop", 5), (0, "", 2)] {
            d.apply(RtEvent::Count(2));
            d.apply(log(errors, text));
            d.apply(RtEvent::Finished(true));
            assert_eq!(d.pages.len(), left);
            assert!(d.ready);
        }
        d.apply(RtEvent::Finished(false));
        assert!(!d.ready);
    }

    #[test]
    fn a_document_that_aborts_at_once_is_not_usable() {
        let mut d = RtDoc::default();
        d.apply(RtEvent::Count(1));
        d.apply(RtEvent::Page(0, page(0)));
        d.apply(log(1, "! Emergency stop."));
        d.apply(RtEvent::Finished(true));
        assert!(!d.ready);
    }

    #[test]
    fn exact_pages_replace_realtime_pages_when_typing_stops() {
        let rt = doc(3);
        let mut c = Chooser::default();
        assert!(c.choose(&rt, false), "better than nothing");
        c.exact_arrived(0, 0, false);
        assert!(!c.choose(&rt, true));

        c.edited();
        assert!(!c.choose(&rt, true), "nothing has changed yet");
        c.page_arrived();
        assert!(c.choose(&rt, true));
        c.edited();
        assert!(c.choose(&rt, true), "no going back between two edits");
        c.exact_arrived(1, 0, true);
        assert!(c.choose(&rt, true), "older than the text");
        c.exact_arrived(2, 0, false);
        assert!(!c.choose(&rt, true));
        c.page_arrived();
        assert!(!c.choose(&rt, true), "a late page of the same text");

        c.edited();
        c.page_arrived();
        assert!(c.choose(&rt, true));
        c.exact_arrived(3, 1, false);
        assert!(c.choose(&rt, true), "new error: stay");
        c.edited();
        c.exact_arrived(4, 1, true);
        assert!(!c.choose(&rt, true), "a full build");
    }
}
