//! The thread that serves the engine: answers its queries, applies edits by going back to
//! a snapshot, and passes finished pages on to the renderer.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::Event;
use crate::engine::{Messages, Process};
use crate::protocol::{Answer, Channel, Kind, Query, STDOUT};
use crate::render::{PageHash, Renderer};
use crate::snapshots::{History, ReadAction, Target};
use crate::vfs::{Change, EVERYTHING, FileId, Opened, Output, Run, UNOPENED, Vfs};
use crate::xdv::{ImageSubstitute, Xdv};

/// TeX files are handed out in pieces of this size: the engine can only be forked when it
/// asks for more.
const TEX_CHUNK: u32 = 256;
/// How long the engine may take to reach its next query while an edit waits for it. After
/// that it is cheaper to go back to the last snapshot, or the engine is in an endless loop.
const PATIENCE: Duration = Duration::from_millis(30);
/// The same if there is no snapshot, so that everything would have to start over.
const PATIENCE_WITHOUT_SNAPSHOT: Duration = Duration::from_secs(3);
/// How long an edit waits for the first page that shows the edit before it. Otherwise no page
/// would ever be finished while somebody types fast.
const HOLD: Duration = Duration::from_millis(250);

pub enum Command {
    SetBuffer(PathBuf, Vec<u8>),
    CloseBuffer(PathBuf),
    Rescan,
    Quit,
}

/// SyncTeX data of the last complete run.
pub type SharedSynctex = Arc<Mutex<Option<Arc<str>>>>;

pub struct Driver {
    pub engine: PathBuf,
    pub dir: PathBuf,
    /// Root document, relative to `dir`.
    pub main: String,
    pub vfs: Vfs,
    pub renderer: Renderer,
    pub events: Sender<Event>,
    pub commands: Receiver<Command>,
    /// Becomes readable when there are commands.
    pub wake: UnixStream,
    pub synctex: SharedSynctex,

    pub messages: Option<Messages>,
    pub history: History<Process, Run>,
    pub xdv: Xdv,
    /// Pages handed to the renderer since the last rollback.
    pub published: usize,
    /// Run time of the topmost process, not counting the time it waits for us.
    pub clock: Duration,
    pub resumed: Instant,
    /// Edits wait until then, unless a page is published before.
    pub hold: Option<Instant>,
}

enum Synced {
    /// The engine waits for an answer.
    Waiting,
    Ended,
    Stuck,
}

impl Driver {
    pub fn run(mut self) {
        self.start_engine();
        loop {
            let mut commands: Vec<Command> = if self.hold_left().is_none() {
                self.commands.try_iter().collect()
            } else {
                Vec::new()
            };
            if !commands.is_empty() {
                // Only the latest text of every buffer counts.
                let mut latest: HashMap<PathBuf, usize> = HashMap::new();
                for (i, c) in commands.iter().enumerate() {
                    match c {
                        Command::SetBuffer(p, _) | Command::CloseBuffer(p) => {
                            latest.insert(p.clone(), i);
                        }
                        Command::Quit => return,
                        Command::Rescan => {}
                    }
                }
                let mut changes = Vec::new();
                for (i, c) in commands.drain(..).enumerate() {
                    match c {
                        Command::SetBuffer(p, text) if latest[&p] == i => {
                            changes.extend(self.vfs.set_buffer(&p, text));
                        }
                        Command::CloseBuffer(p) if latest[&p] == i => {
                            changes.extend(self.vfs.close_buffer(&p));
                        }
                        Command::Rescan => changes.extend(self.vfs.rescan()),
                        _ => {}
                    }
                }
                self.apply(&changes);
            }
            self.step();
        }
    }

    /// Answers one query, or waits for one or for a command.
    fn step(&mut self) {
        let Some(top) = self.history.top().filter(|p| p.is_running()) else {
            self.wait(None);
            return;
        };
        if let Some(query) = top.pending.take() {
            self.handle(query);
            return;
        }
        match top.channel.next_query() {
            Ok(Some(query)) => {
                top.silent = false;
                self.handle(query);
            }
            Ok(None) => {
                let hold = self.hold_left();
                self.wait(hold);
            }
            Err(e) => {
                tracing::warn!("real-time engine: {e}");
                self.ended();
            }
        }
    }

    fn hold_left(&self) -> Option<Duration> {
        self.hold?
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    }

    /// Waits for input from the engine or, without a `timeout`, also for a command.
    /// Returns whether the engine said something.
    fn wait(&mut self, timeout: Option<Duration>) -> bool {
        let timeout = timeout.map(|t| Timespec {
            tv_sec: t.as_secs() as _,
            tv_nsec: t.subsec_nanos() as _,
        });
        let top = self.history.top().filter(|p| p.is_running());
        let (mut engine, mut command) = (false, false);
        {
            let mut fds = vec![PollFd::new(&self.wake, PollFlags::IN)];
            if let Some(p) = &top {
                fds.push(PollFd::from_borrowed_fd(p.channel.as_fd(), PollFlags::IN));
            }
            let fds = if timeout.is_some() {
                &mut fds[1..]
            } else {
                &mut fds[..]
            };
            if poll(fds, timeout.as_ref()).is_ok() {
                let ready: Vec<bool> = fds.iter().map(|f| !f.revents().is_empty()).collect();
                if timeout.is_some() {
                    engine = ready.first() == Some(&true);
                } else {
                    command = ready[0];
                    engine = ready.get(1) == Some(&true);
                }
            }
        }
        if command {
            let mut buf = [0; 64];
            let _ = (&self.wake).read(&mut buf);
        }
        if !engine {
            return false;
        }
        let now = Instant::now();
        self.clock += now - self.resumed;
        self.resumed = now;
        let top = self.history.top().expect("checked above");
        match top.channel.fill() {
            Ok(true) => {}
            Ok(false) => self.ended(),
            Err(e) => {
                tracing::warn!("real-time engine: {e}");
                self.ended();
            }
        }
        true
    }

    fn time(&self) -> u32 {
        self.clock.as_millis() as u32
    }

    // --- edits -------------------------------------------------------------------------

    fn target(&self, changes: &[Change]) -> Option<Target> {
        self.history.target(|f| self.vfs.seen(f), changes)
    }

    fn apply(&mut self, changes: &[Change]) {
        if changes.is_empty() {
            return;
        }
        self.renderer.edited();
        if self.history.top().is_none() {
            // the last start has failed; maybe this helps
            self.start_engine();
            return;
        }
        let mut target = self.target(changes);
        if target.is_none() && changes.iter().any(|&c| self.vfs.may_be_buffered(c)) {
            // The engine has the old text. Let it get to its next query, to find out how
            // much of it has been used.
            let synced = self.synchronize();
            target = self.target(changes);
            if target.is_none() {
                match synced {
                    Synced::Waiting => {
                        if let Some(top) = self.history.top() {
                            let _ = top.channel.drop_buffers();
                        }
                    }
                    Synced::Ended => {}
                    Synced::Stuck => {
                        let state = self.history.fall_back();
                        self.adopt(state);
                    }
                }
                return;
            }
        }
        let Some(target) = target else { return };
        let vfs = &self.vfs;
        let fences = self
            .history
            .plan_fences(target, |f| vfs.seen(f) != EVERYTHING);
        let state = self.history.roll_back(target.trace_len);
        tracing::debug!(
            file = self.vfs.path(target.change.file),
            offset = target.change.offset,
            from_ms = self.time(),
            to_ms = state.as_ref().map_or(0, |(_, time)| *time),
            snapshots = self.history.snapshots(),
            "going back for an edit"
        );
        self.adopt(state);
        self.history.set_fences(fences);
        // (pages of the snapshot itself do not count)
        self.hold = Some(Instant::now() + HOLD);
    }

    /// Waits until the engine needs an answer. Only then is everything known that it has
    /// used, and it cannot use more.
    fn synchronize(&mut self) -> Synced {
        let patience = if self.history.snapshots() > 0 {
            PATIENCE
        } else {
            PATIENCE_WITHOUT_SNAPSHOT
        };
        let deadline = Instant::now() + patience;
        loop {
            let Some(top) = self.history.top().filter(|p| p.is_running()) else {
                return Synced::Ended;
            };
            if top.pending.is_some() {
                return Synced::Waiting;
            }
            match top.channel.next_query() {
                Ok(Some(query @ (Query::Seen { .. } | Query::Child { .. }))) => {
                    top.silent = false;
                    self.handle(query);
                }
                Ok(Some(query)) => {
                    top.silent = false;
                    top.pending = Some(query);
                }
                Ok(None) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if !self.wait(Some(left)) && left.is_zero() {
                        return Synced::Stuck;
                    }
                }
                Err(_) => return Synced::Stuck,
            }
        }
    }

    /// Continues with the state of a snapshot, or from the start if there is none.
    fn adopt(&mut self, state: Option<(Run, u32)>) {
        let Some((run, time)) = state else {
            self.start_engine();
            return;
        };
        self.vfs.restore(run);
        self.clock = Duration::from_millis(time.into());
        self.resumed = Instant::now();
        if let Some(top) = self.history.top() {
            top.silent = true;
        }
        self.read_document();
    }

    fn start_engine(&mut self) {
        self.history.clear();
        self.vfs.restore(Run::default());
        self.xdv = Xdv::default();
        self.published = 0;
        self.clock = Duration::ZERO;
        match Process::start(&self.engine, &self.dir, &self.main) {
            Ok((process, messages)) => {
                self.messages = Some(messages);
                self.history.restart(process);
            }
            Err(e) => {
                let message = format!("cannot start {}: {e}", self.engine.display());
                let _ = self.events.send(Event::Fatal(message));
            }
        }
        self.resumed = Instant::now();
    }

    // --- queries -----------------------------------------------------------------------

    fn answer(&mut self, answer: Answer) {
        if let Some(top) = self.history.top() {
            // If it is gone, the next read notices.
            let _ = top.channel.answer(answer);
        }
        self.resumed = Instant::now();
    }

    fn see(&mut self, file: FileId, pos: i64) {
        let before = self.vfs.seen(file);
        if pos > before {
            self.history.record(file, before, self.time());
            self.vfs.set_seen(file, pos);
        }
    }

    fn handle(&mut self, query: Query) {
        match query {
            Query::OpenRead { fid, path, kind } => match self.vfs.open_read(fid, &path, kind) {
                Opened::File(file, path) => {
                    if self.vfs.seen(file) == UNOPENED {
                        self.see(file, 0);
                    }
                    self.answer(Answer::Open(&path));
                }
                Opened::Missing(file) => {
                    if let Some(file) = file {
                        self.see(file, EVERYTHING);
                    }
                    self.answer(Answer::Pass);
                }
            },
            Query::OpenWrite { fid, path } => {
                self.vfs.open_write(fid, &path);
                self.answer(Answer::Open(&path));
            }
            Query::Read { fid, pos, size } => self.read(fid, pos, size),
            Query::Append { fid, data } => {
                let output = self.vfs.append(fid, &data);
                if self.vfs.is_flooded() {
                    tracing::warn!("real-time engine: stopped, the document has no end");
                    if let Some(top) = self.history.top() {
                        top.kill();
                    }
                    return;
                }
                // Let the engine go on while we look at the page.
                self.answer(Answer::Done);
                match output {
                    Some(Output::Document) => self.read_document(),
                    Some(Output::Other) => {}
                    None => debug_assert!(fid == STDOUT, "write to unknown file {fid}"),
                }
            }
            Query::Close { fid } => {
                self.vfs.close(fid);
                self.answer(Answer::Done);
            }
            Query::Size { fid } => {
                let size = self.vfs.open_file(fid).map_or(0, |(file, kind)| {
                    // LaTeX asks for the size of every file it inputs, but only to find out
                    // whether it exists. Anything else depends on the whole file.
                    if kind != Kind::TEX {
                        self.see(file, EVERYTHING);
                    }
                    self.vfs.contents(file).len()
                });
                self.answer(Answer::Size(size as u32));
            }
            Query::Mtime { fid } => {
                let time = self
                    .vfs
                    .open_file(fid)
                    .map_or(0, |(file, _)| self.vfs.mtime(file));
                self.answer(Answer::Mtime(time));
            }
            Query::Seen { fid, pos } => {
                if let Some((file, _)) = self.vfs.open_file(fid) {
                    self.vfs.progressed(file);
                    self.see(file, pos.into());
                }
            }
            Query::GetPicture { path, key } => match self.vfs.picture(&path, key) {
                Some(bounds) => self.answer(Answer::Picture(bounds)),
                None => self.answer(Answer::Pass),
            },
            Query::SetPicture { path, key, bounds } => {
                self.vfs.set_picture(&path, key, bounds);
                self.answer(Answer::Done);
            }
            Query::Child { pid, socket } => {
                // The parent reads this when the child is gone.
                self.answer(Answer::Done);
                let child = Process::forked(pid, Channel::resume(socket));
                let time = self.time();
                self.history.forked(child, self.vfs.snapshot(), time);
            }
        }
    }

    fn read(&mut self, fid: i32, pos: u32, size: u32) {
        let Some((file, kind)) = self.vfs.open_file(fid) else {
            self.answer(Answer::Read(&[]));
            return;
        };
        self.vfs.progressed(file);
        let size = if kind == Kind::TEX {
            size.min(TEX_CHUNK)
        } else {
            size
        };
        // macOS cannot load system fonts in a forked process. Wait until there is a page;
        // most fonts have been loaded then.
        let can_fork =
            self.vfs.can_fork() && (!cfg!(target_os = "macos") || self.xdv.page_count() > 0);
        let time = self.time();
        match self.history.on_read(file, pos.into(), size, time, can_fork) {
            ReadAction::Fork => self.answer(Answer::Fork),
            ReadAction::Serve(n) => {
                let data = self.vfs.read(file, pos, n);
                if let Some(top) = self.history.top() {
                    let _ = top.channel.answer(Answer::Read(data));
                }
                self.resumed = Instant::now();
            }
        }
    }

    // --- output ------------------------------------------------------------------------

    /// Looks for new pages in the XDV file.
    fn read_document(&mut self) {
        let data = self.vfs.document();
        if let Err(e) = self.xdv.update(data) {
            tracing::warn!("real-time engine: {e}");
            return;
        }
        let count = self.xdv.page_count();
        self.published = self.published.min(count);
        if self.published == count {
            return;
        }
        let first = self.published;
        let pages = (first..count)
            .filter_map(|i| {
                let mut hasher = blake3::Hasher::new();
                let page = self.xdv.page(data, i, |name| {
                    let (substitute, key) = resolve_image(&self.vfs, name);
                    hasher.update(key.as_bytes());
                    substitute
                })?;
                hasher.update(&page);
                Some((PageHash::new(hasher.finalize()), page))
            })
            .collect();
        self.hold = None;
        self.renderer.set_pages(first, pages);
        self.published = count;
    }

    /// The topmost process has closed its connection.
    fn ended(&mut self) {
        self.hold = None;
        let snapshots = self.history.snapshots();
        let Some(top) = self.history.top() else {
            return;
        };
        let (silent, greeted) = (top.silent, top.channel.greeted());
        top.ended();
        if !greeted {
            let messages = self.messages.take();
            let tail = messages.map_or_else(String::new, |m| m.last_lines(5));
            let message = format!("the real-time engine did not start:\n{tail}");
            self.history.clear();
            let _ = self.events.send(Event::Fatal(message));
            return;
        }
        if silent && snapshots > 0 {
            // A snapshot that died in its sleep.
            let state = self.history.fall_back();
            self.adopt(state);
            return;
        }
        let complete = self.xdv.is_complete();
        if complete {
            self.renderer.finish(self.xdv.page_count());
            let text: Arc<str> = String::from_utf8_lossy(self.vfs.synctex()).into();
            *self.synctex.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
        }
        let log = String::from_utf8_lossy(self.vfs.log()).into_owned();
        let _ = self.events.send(Event::Log(log));
        let _ = self.events.send(Event::Finished { complete });
    }
}

/// The stand-in for an image, and a key that changes with the file that is embedded.
fn resolve_image(vfs: &Vfs, name: &[u8]) -> (Option<ImageSubstitute>, String) {
    let name = String::from_utf8_lossy(name);
    let (original, stand_in) = vfs.image(&name);
    let substitute = stand_in.as_ref().map(|path| {
        // The engine has laid the original out; scale the stand-in to the same size.
        let scale = match (png_size(&original), png_size(path)) {
            (Some(a), Some(b)) => (a.0 / b.0, a.1 / b.1),
            _ => (1.0, 1.0),
        };
        ImageSubstitute {
            path: path.to_string_lossy().into_owned().into_bytes(),
            scale,
        }
    });
    let used = stand_in.unwrap_or(original);
    let stamp = std::fs::metadata(&used).ok().map(|m| {
        let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        (modified, m.len())
    });
    (substitute, format!("{}\0{stamp:?}\0", used.display()))
}

/// Natural size of a PNG image in inches, the way XeTeX determines it.
fn png_size(path: &Path) -> Option<(f64, f64)> {
    let mut file = File::open(path).ok()?;
    let mut head = [0; 8];
    file.read_exact(&mut head).ok()?;
    if &head != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let number = |b: &[u8]| f64::from(u32::from_be_bytes(b.try_into().expect("four bytes")));
    let mut pixels = None;
    let mut per_inch = (72.0, 72.0);
    loop {
        file.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes(head[..4].try_into().expect("four bytes"));
        match &head[4..] {
            b"IHDR" | b"pHYs" => {
                let mut data = vec![0; len as usize];
                file.read_exact(&mut data).ok()?;
                let (x, y) = (number(data.get(..4)?), number(data.get(4..8)?));
                if &head[4..] == b"IHDR" {
                    pixels = Some((x, y));
                } else if data.get(8) == Some(&1) && x > 0.0 && y > 0.0 {
                    per_inch = (x * 0.0254, y * 0.0254);
                }
                file.seek(SeekFrom::Current(4)).ok()?;
            }
            b"IDAT" | b"IEND" => break,
            _ => {
                file.seek(SeekFrom::Current(i64::from(len) + 4)).ok()?;
            }
        }
    }
    pixels.map(|(w, h)| (w / per_inch.0, h / per_inch.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = (data.len() as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(data);
        v.extend([0; 4]);
        v
    }

    #[test]
    fn png_sizes_respect_the_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(chunk(b"IHDR", &[0, 0, 0, 144, 0, 0, 0, 72, 8, 2, 0, 0, 0]));
        let mut plain = png.clone();
        plain.extend(chunk(b"IDAT", &[]));
        std::fs::write(&path, &plain).unwrap();
        assert_eq!(png_size(&path), Some((2.0, 1.0)));

        png.extend(chunk(b"iCCP", &[0; 99]));
        // 5669 pixels per metre are 144 dpi
        png.extend(chunk(b"pHYs", &[0, 0, 22, 37, 0, 0, 22, 37, 1]));
        png.extend(chunk(b"IDAT", &[]));
        std::fs::write(&path, &png).unwrap();
        let (w, h) = png_size(&path).unwrap();
        assert!((w - 1.0).abs() < 0.001 && (h - 0.5).abs() < 0.001);

        std::fs::write(&path, b"\xff\xd8 not a png").unwrap();
        assert_eq!(png_size(&path), None);
    }
}
