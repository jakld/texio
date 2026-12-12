//! Real-time preview: typesets a document while it is being edited.
//!
//! A [`Session`] runs TeXpresso's `texpresso-xetex`, a XeTeX that takes snapshots of itself
//! with `fork()`. After an edit it goes back to the last snapshot before the changed text and
//! carries on from there, so a change is on the page within a fraction of a second, however
//! long the document is. The pages it produces are turned into PDF files of one page each.
//!
//! ```no_run
//! # fn main() -> Result<(), texio_realtime::Error> {
//! use std::path::Path;
//! use texio_realtime::{Event, Session};
//!
//! let (session, events) = Session::start(
//!     Path::new("thesis.tex"),
//!     Path::new("/home/me/thesis"),
//!     Some(Path::new("/home/me/.cache/texio/thesis/build")),
//!     Path::new("/home/me/.cache/texio/thesis/realtime"),
//! )?;
//! session.set_visible(4..6);
//! session.update_buffer(Path::new("chapters/intro.tex"), "New text");
//! for event in events {
//!     if let Event::PagesChanged(pages) = event {
//!         println!("{pages:?}");
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! The output is a preview: it is typeset by XeTeX, and references, citations and the table
//! of contents are those of the last full build in the seed folder. Nothing is written to
//! the project.
//!
//! Only for Unix; the crate is empty on Windows, which has no `fork()`.
#![cfg(unix)]

pub mod engine;
mod packages;
pub mod protocol;
pub mod render;
mod session;
pub mod snapshots;
pub mod vfs;
pub mod xdv;

use std::io::{self, Write};
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use engine::find_engine;
pub use render::{PageHash, PageOut};
pub use vfs::ImageRedirect;

use render::{Renderer, Visibility};
use session::{Command, Driver, SharedSynctex};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the real-time engine ({}) is not installed", engine::ENGINE)]
    NoEngine,
    #[error("xdvipdfmx is not installed")]
    NoConverter,
    #[error("{} is not inside of {}", .0.display(), .1.display())]
    OutsideProject(PathBuf, PathBuf),
    #[error("cannot start the real-time preview: {0}")]
    Io(#[from] io::Error),
}

/// What happens in a [`Session`].
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Pages look different than before, or are new.
    PagesChanged(Vec<PageOut>),
    /// Number of pages in the document. It grows while the engine runs and only shrinks when
    /// it has finished.
    PageCount(usize),
    /// The complete TeX log of a run that has ended.
    Log(String),
    /// The engine has reached the end of the document; pages may still be on their way.
    /// `complete` is false if it crashed.
    Finished { complete: bool },
    /// There is no preview. The session tries again after the next edit.
    Fatal(String),
}

/// Settings for [`Session::with_options`].
pub struct Options<'a> {
    /// Root document, absolute or relative to `project_dir`.
    pub main: &'a Path,
    /// The folder TeX runs in; paths in the document are relative to it.
    pub project_dir: &'a Path,
    /// Folder with the `.aux`, `.bbl`, … files of the last full build.
    pub seed_dir: Option<&'a Path>,
    /// Folder for rendered pages. Can be kept between sessions.
    pub cache_dir: &'a Path,
    /// `texpresso-xetex`; looked up with [`find_engine`] if `None`.
    pub engine: Option<&'a Path>,
    /// Stand-ins for images that are slow to embed. Only PNG stand-ins may differ from the
    /// original in their natural size.
    pub image_redirect: Option<ImageRedirect>,
}

/// A running real-time preview. Dropping it stops all processes.
pub struct Session {
    commands: Sender<Command>,
    wake: UnixStream,
    synctex: SharedSynctex,
    visibility: Visibility,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// Starts the preview of `main`. See [`Options`] for the arguments.
    pub fn start(
        main: &Path,
        project_dir: &Path,
        seed_dir: Option<&Path>,
        cache_dir: &Path,
    ) -> Result<(Session, Receiver<Event>), Error> {
        Self::with_options(Options {
            main,
            project_dir,
            seed_dir,
            cache_dir,
            engine: None,
            image_redirect: None,
        })
    }

    pub fn with_options(options: Options) -> Result<(Session, Receiver<Event>), Error> {
        let dir = std::path::absolute(options.project_dir)?;
        let cache_dir = std::path::absolute(options.cache_dir)?;
        let seed_dir = options.seed_dir.map(std::path::absolute).transpose()?;
        let main = options.main.strip_prefix(&dir).unwrap_or(options.main);
        if main.is_absolute() || !dir.join(main).starts_with(&dir) {
            return Err(Error::OutsideProject(main.to_owned(), dir));
        }
        let engine = match options.engine {
            Some(p) => std::path::absolute(p)?,
            None => find_engine().ok_or(Error::NoEngine)?,
        };
        let converter = engine::in_path("xdvipdfmx").ok_or(Error::NoConverter)?;
        std::fs::create_dir_all(&cache_dir)?;

        let mut vfs = vfs::Vfs::new(dir.clone(), seed_dir, options.image_redirect);
        vfs.add_packages(packages::collect(&cache_dir.join("packages"))?);

        let (event_sender, events) = channel();
        let (commands, command_receiver) = channel();
        let (wake, wake_receiver) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        let renderer = Renderer::new(converter, dir.clone(), &cache_dir, event_sender.clone())?;
        let visibility = renderer.visibility();
        let synctex = SharedSynctex::default();
        let driver = Driver {
            engine,
            main: main.to_string_lossy().into_owned(),
            messages: None,
            vfs,
            dir,
            renderer,
            events: event_sender,
            commands: command_receiver,
            wake: wake_receiver,
            synctex: synctex.clone(),
            history: Default::default(),
            xdv: Default::default(),
            published: 0,
            clock: Duration::ZERO,
            resumed: Instant::now(),
            hold: None,
        };
        let thread = std::thread::Builder::new()
            .name("texio-realtime".into())
            .spawn(move || driver.run())?;
        let session = Session {
            commands,
            wake,
            synctex,
            visibility,
            thread: Some(thread),
        };
        Ok((session, events))
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            // If the socket is full, the thread will wake up anyway.
            let _ = (&self.wake).write(&[0]);
        }
    }

    /// Sets the text of a file that is open in the editor, saved or not. `path` is absolute
    /// or relative to the project folder.
    pub fn update_buffer(&self, path: &Path, text: impl Into<String>) {
        self.send(Command::SetBuffer(path.into(), text.into().into_bytes()));
    }

    /// The file is not open in the editor any more: use what is on disk.
    pub fn close_buffer(&self, path: &Path) {
        self.send(Command::CloseBuffer(path.into()));
    }

    /// Looks for changes on disk, for example after a full build or when an image was
    /// replaced.
    pub fn rescan(&self) {
        self.send(Command::Rescan);
    }

    /// Tells which pages (0-based) are on screen. They are rendered first.
    pub fn set_visible(&self, pages: Range<usize>) {
        self.visibility.set(pages);
    }

    /// SyncTeX data (uncompressed) of the last run that was completed. Paths in it are
    /// relative to the project folder.
    pub fn synctex(&self) -> Option<Arc<str>> {
        self.synctex
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
