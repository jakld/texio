//! Turns single-page XDV documents into PDF files with `xdvipdfmx`.
//!
//! `xdvipdfmx` needs about 200 ms for a page, almost all of it for reading font maps and
//! file databases before it looks at the document. Every worker therefore keeps one process
//! waiting that has that behind it and only misses its input, like the one `xelatex` pipes
//! its output to. A page then takes about 35 ms.
//!
//! Finished pages stay in the cache folder under the hash of their content.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::Event;

/// Hash of everything that determines the look of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageHash([u8; 16]);

impl PageHash {
    pub(crate) fn new(hash: blake3::Hash) -> Self {
        let mut short = [0; 16];
        short.copy_from_slice(&hash.as_bytes()[..16]);
        PageHash(short)
    }
}

impl std::fmt::Display for PageHash {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

/// A page of the preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PageOut {
    /// 0-based position in the document.
    pub index: usize,
    /// A PDF file with just this page. It is never changed, but may be deleted once the page
    /// has been replaced.
    pub pdf_path: PathBuf,
    pub hash: PageHash,
    /// Page size in PDF points.
    pub w: f32,
    pub h: f32,
}

/// Pages this close to the visible ones are rendered with the same urgency.
const NEARBY: usize = 1;
/// Workers that only take such pages, so they never have to wait for the rest.
const RESERVED_WORKERS: usize = 2;
/// Other pages wait until there was no edit for this long: the next one often changes them
/// again.
const QUIET: Duration = Duration::from_millis(400);
/// Pages kept in the cache besides those in use.
const SPARE_PAGES: usize = 500;

#[derive(Debug, Clone)]
struct Rendered {
    path: PathBuf,
    size: (f32, f32),
    used: u64,
}

impl Rendered {
    fn page(&self, index: usize, hash: PageHash) -> PageOut {
        PageOut {
            index,
            pdf_path: self.path.clone(),
            hash,
            w: self.size.0,
            h: self.size.1,
        }
    }
}

#[derive(Clone, Default)]
struct Job {
    xdv: Arc<Vec<u8>>,
    index: usize,
    version: u64,
}

#[derive(Default)]
struct State {
    /// Content of every page as the engine last produced it.
    pages: Vec<PageHash>,
    /// What was last reported for every page.
    shown: Vec<Option<PageHash>>,
    /// [`State::version`] of what was last reported.
    shown_version: Vec<u64>,
    /// Counts the calls of [`Renderer::set_pages`].
    version: u64,
    /// Waiting for a worker.
    queue: HashMap<PageHash, Job>,
    running: HashSet<PageHash>,
    failed: HashSet<PageHash>,
    done: HashMap<PageHash, Rendered>,
    visible: Range<usize>,
    quiet_until: Option<Instant>,
    clock: u64,
    quit: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    events: Sender<Event>,
    program: PathBuf,
    /// Image names in the document are relative to this folder.
    project_dir: PathBuf,
    dir: PathBuf,
}

pub struct Renderer {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

/// A started `xdvipdfmx` that waits for its input.
struct Converter {
    child: Child,
    output: PathBuf,
    log: PathBuf,
}

impl Converter {
    fn start(shared: &Shared, worker: usize) -> io::Result<Self> {
        let name = format!("{}-{worker}", std::process::id());
        let output = shared.dir.join(format!("{name}.part"));
        let log = shared.dir.join(format!("{name}.log"));
        let child = Command::new(&shared.program)
            .current_dir(&shared.project_dir)
            // light compression; page dictionaries in plain text, for `page_size`
            .args(["-q", "-z", "1", "-C", "0x0040", "-o"])
            .arg(&output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(&log)?)
            .spawn()?;
        Ok(Converter { child, output, log })
    }

    fn convert(mut self, xdv: &[u8], target: &Path) -> io::Result<(f32, f32)> {
        let written = self
            .child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(xdv);
        let status = self.child.wait()?;
        let fail = |what: String| {
            let log = std::fs::read_to_string(&self.log).unwrap_or_default();
            Err(io::Error::other(format!("{what}: {}", log.trim())))
        };
        if !status.success() {
            return fail(format!("xdvipdfmx failed ({status})"));
        }
        written?;
        let size = page_size(&std::fs::read(&self.output)?);
        let Some(size) = size else {
            return fail("xdvipdfmx wrote no page".into());
        };
        std::fs::rename(&self.output, target)?;
        Ok(size)
    }
}

impl Drop for Converter {
    fn drop(&mut self) {
        // Does nothing if it has finished.
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.output);
        let _ = std::fs::remove_file(&self.log);
    }
}

/// Width and height of the page in a one-page PDF written by `xdvipdfmx`.
fn page_size(pdf: &[u8]) -> Option<(f32, f32)> {
    const KEY: &[u8] = b"/MediaBox";
    let boxes: Vec<(usize, [f32; 4])> = pdf
        .windows(KEY.len())
        .enumerate()
        .filter(|(_, w)| *w == KEY)
        .filter_map(|(i, _)| {
            let rest = &pdf[i + KEY.len()..];
            let open = rest.iter().take(8).position(|&b| b == b'[')?;
            let close = rest.iter().take(80).position(|&b| b == b']')?;
            let text = std::str::from_utf8(rest.get(open + 1..close)?).ok()?;
            let mut n = text.split_ascii_whitespace().map(|n| n.parse().ok());
            Some((i, [n.next()??, n.next()??, n.next()??, n.next()??]))
        })
        .collect();
    // The page tree has a default that the page itself may override.
    let is_default = |at: usize| {
        let start = pdf[..at].windows(3).rposition(|w| w == b"obj").unwrap_or(0);
        pdf[start..at].windows(6).any(|w| w == b"/Pages")
    };
    let (_, b) = boxes
        .iter()
        .find(|(at, _)| !is_default(*at))
        .or(boxes.first())?;
    Some((b[2] - b[0], b[3] - b[1]))
}

/// Distance of page `index` to the visible pages.
fn distance(index: usize, visible: &Range<usize>) -> usize {
    if index < visible.start {
        visible.start - index
    } else {
        (index + 1).saturating_sub(visible.end.max(visible.start + 1))
    }
}

impl State {
    /// The most urgent page in the queue, and how long to wait if none may start yet.
    fn pick(&self, reserved: bool, now: Instant) -> Result<PageHash, Option<Duration>> {
        let best = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, hash)| self.queue.contains_key(hash))
            .map(|(i, hash)| (distance(i, &self.visible), i, *hash))
            .min();
        let Some((distance, _, hash)) = best else {
            return Err(None);
        };
        if distance > NEARBY {
            if reserved {
                return Err(None);
            }
            if let Some(wait) = self
                .quiet_until
                .and_then(|t| t.checked_duration_since(now))
                .filter(|d| !d.is_zero())
            {
                return Err(Some(wait));
            }
        }
        Ok(hash)
    }

    /// Reports the pages with content `hash` that are not shown yet.
    fn show(&mut self, hash: PageHash) -> Vec<PageOut> {
        self.clock += 1;
        let Some(r) = self.done.get_mut(&hash) else {
            return Vec::new();
        };
        r.used = self.clock;
        let mut out = Vec::new();
        for (index, _) in self.pages.iter().enumerate().filter(|(_, h)| **h == hash) {
            if self.shown[index] != Some(hash) {
                self.shown[index] = Some(hash);
                self.shown_version[index] = self.version;
                out.push(r.page(index, hash));
            }
        }
        out
    }

    /// Reports a page that has changed again while it was rendered. Without this, nothing
    /// would move on screen as long as somebody types faster than pages are rendered.
    fn show_interim(&mut self, hash: PageHash, job: &Job) -> Option<PageOut> {
        let i = job.index;
        let outdated = self.shown.get(i).is_some_and(|s| *s != Some(self.pages[i]));
        if !outdated || job.version <= self.shown_version[i] {
            return None;
        }
        let page = self.done.get(&hash)?.page(i, hash);
        self.shown[i] = Some(hash);
        self.shown_version[i] = job.version;
        Some(page)
    }

    /// Forgets queued content that no page has any more.
    fn drop_stale(&mut self) {
        let used: HashSet<PageHash> = self.pages.iter().copied().collect();
        self.queue.retain(|h, _| used.contains(h));
    }

    /// Pages that have been out of use for longest, if there are too many.
    fn expired(&mut self) -> Vec<PathBuf> {
        if self.done.len() <= self.pages.len() + SPARE_PAGES {
            return Vec::new();
        }
        let used: HashSet<PageHash> = self
            .pages
            .iter()
            .copied()
            .chain(self.shown.iter().copied().flatten())
            .collect();
        let mut spare: Vec<(u64, PageHash)> = self
            .done
            .iter()
            .filter(|(h, _)| !used.contains(h))
            .map(|(h, r)| (r.used, *h))
            .collect();
        spare.sort_unstable();
        // some more than necessary, so this does not happen for every page
        let n = spare.len().saturating_sub(SPARE_PAGES * 4 / 5);
        spare[..n]
            .iter()
            .filter_map(|(_, h)| self.done.remove(h).map(|r| r.path))
            .collect()
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn page_path(&self, hash: PageHash) -> PathBuf {
        self.dir.join(format!("{hash}.pdf"))
    }

    fn work(&self, worker: usize, reserved: bool) {
        let mut standby = Converter::start(self, worker).ok();
        loop {
            let (hash, job) = {
                let mut state = self.lock();
                loop {
                    if state.quit {
                        return;
                    }
                    match state.pick(reserved, Instant::now()) {
                        Ok(hash) => {
                            let job = state.queue.remove(&hash).expect("picked from the queue");
                            state.running.insert(hash);
                            break (hash, job);
                        }
                        Err(Some(wait)) => {
                            state = self
                                .wake
                                .wait_timeout(state, wait)
                                .unwrap_or_else(|e| e.into_inner())
                                .0;
                        }
                        Err(None) => {
                            state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                        }
                    }
                }
            };
            let target = self.page_path(hash);
            let convert = |converter: io::Result<Converter>| {
                converter.and_then(|c| c.convert(&job.xdv, &target))
            };
            let result = match standby.take() {
                // A standby may have died while it waited.
                Some(c) => convert(Ok(c)).or_else(|_| convert(Converter::start(self, worker))),
                None => convert(Converter::start(self, worker)),
            };
            let mut state = self.lock();
            state.running.remove(&hash);
            let mut expired = Vec::new();
            match result {
                Ok(size) => {
                    let used = state.clock;
                    state.done.insert(
                        hash,
                        Rendered {
                            path: target,
                            size,
                            used,
                        },
                    );
                    let mut pages = state.show(hash);
                    if pages.is_empty() {
                        pages.extend(state.show_interim(hash, &job));
                    }
                    if !pages.is_empty() {
                        // sent under the lock: events have to arrive in order
                        let _ = self.events.send(Event::PagesChanged(pages));
                    }
                    expired = state.expired();
                }
                Err(e) => {
                    tracing::warn!("cannot render a page of the preview: {e}");
                    state.failed.insert(hash);
                }
            }
            drop(state);
            for path in expired {
                let _ = std::fs::remove_file(path);
            }
            standby = Converter::start(self, worker).ok();
        }
    }
}

impl Renderer {
    pub fn new(
        program: PathBuf,
        project_dir: PathBuf,
        cache_dir: &Path,
        events: Sender<Event>,
    ) -> io::Result<Self> {
        let dir = cache_dir.join("pages");
        std::fs::create_dir_all(&dir)?;
        clean(&dir);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                visible: 0..1,
                ..State::default()
            }),
            wake: Condvar::new(),
            events,
            program,
            project_dir,
            dir,
        });
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let workers = (0..RESERVED_WORKERS + (cores / 2).clamp(1, 6))
            .map(|i| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name(format!("texio-page-{i}"))
                    .spawn(move || shared.work(i, i < RESERVED_WORKERS))
            })
            .collect::<io::Result<_>>()?;
        Ok(Renderer { shared, workers })
    }

    /// A handle for [`set_visible`] that outlives borrows of the renderer.
    pub fn visibility(&self) -> Visibility {
        Visibility(self.shared.clone())
    }

    /// The document is being edited: leave pages that are out of sight alone for a moment.
    pub fn edited(&self) {
        self.shared.lock().quiet_until = Some(Instant::now() + QUIET);
    }

    /// The engine has produced pages; `pages` starts at `first`.
    pub fn set_pages(&self, first: usize, pages: Vec<(PageHash, Vec<u8>)>) {
        let mut guard = self.shared.lock();
        let state = &mut *guard;
        let old_count = state.pages.len();
        state.version += 1;
        let mut out = Vec::new();
        for (index, (hash, xdv)) in (first..).zip(pages) {
            match index.cmp(&state.pages.len()) {
                std::cmp::Ordering::Less => state.pages[index] = hash,
                std::cmp::Ordering::Equal => {
                    state.pages.push(hash);
                    state.shown.push(None);
                    state.shown_version.push(0);
                }
                std::cmp::Ordering::Greater => {
                    debug_assert!(false, "pages arrive in order");
                    return;
                }
            }
            if !state.done.contains_key(&hash) {
                // maybe an earlier session has made it
                let path = self.shared.page_path(hash);
                if let Some(size) = std::fs::read(&path).ok().and_then(|pdf| page_size(&pdf)) {
                    let used = state.clock;
                    state.done.insert(hash, Rendered { path, size, used });
                }
            }
            if state.done.contains_key(&hash) {
                out.extend(state.show(hash));
            } else if !state.running.contains(&hash) && !state.failed.contains(&hash) {
                let job = Job {
                    xdv: Arc::new(xdv),
                    index,
                    version: state.version,
                };
                state.queue.insert(hash, job);
            }
        }
        state.drop_stale();
        if state.pages.len() > old_count {
            let _ = self.shared.events.send(Event::PageCount(state.pages.len()));
        }
        if !out.is_empty() {
            let _ = self.shared.events.send(Event::PagesChanged(out));
        }
        drop(guard);
        self.shared.wake.notify_all();
    }

    /// The engine has finished: the document has exactly `count` pages.
    pub fn finish(&self, count: usize) {
        let mut state = self.shared.lock();
        if count < state.pages.len() {
            state.pages.truncate(count);
            state.shown.truncate(count);
            state.shown_version.truncate(count);
            state.drop_stale();
            let _ = self.shared.events.send(Event::PageCount(count));
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.wake.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

/// Tells the renderer which pages are on screen.
#[derive(Clone)]
pub struct Visibility(Arc<Shared>);

impl Visibility {
    pub fn set(&self, visible: Range<usize>) {
        self.0.lock().visible = visible;
        self.0.wake.notify_all();
    }
}

/// Removes leftovers of crashed sessions and the oldest pages.
fn clean(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    let mut pages = Vec::new();
    for e in entries.flatten() {
        let Ok(modified) = e.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        let path = e.path();
        if path.extension().is_some_and(|x| x == "pdf") {
            pages.push((modified, path));
        } else if modified < hour_ago {
            let _ = std::fs::remove_file(path);
        }
    }
    pages.sort();
    for (_, path) in &pages[..pages.len().saturating_sub(2 * SPARE_PAGES)] {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(n: u8) -> PageHash {
        PageHash([n; 16])
    }

    fn state(pages: &[u8], queued: &[u8]) -> State {
        State {
            pages: pages.iter().map(|&n| hash(n)).collect(),
            shown: vec![None; pages.len()],
            shown_version: vec![0; pages.len()],
            queue: queued.iter().map(|&n| (hash(n), Job::default())).collect(),
            visible: 0..1,
            ..State::default()
        }
    }

    #[test]
    fn outdated_pages_are_shown_until_newer_ones_are_ready() {
        let mut s = state(&[1], &[]);
        s.version = 3;
        let rendered = |s: &mut State, n| {
            s.done.insert(
                hash(n),
                Rendered {
                    path: PathBuf::new(),
                    size: (1.0, 1.0),
                    used: 0,
                },
            );
        };
        let job = |version| Job {
            version,
            ..Job::default()
        };
        // typed on while versions 1 and 2 were rendered; 2 is ready first
        rendered(&mut s, 12);
        rendered(&mut s, 11);
        assert!(s.show_interim(hash(12), &job(2)).is_some());
        assert_eq!(s.show_interim(hash(11), &job(1)), None);
        rendered(&mut s, 1);
        assert_eq!(s.show(hash(1)).len(), 1);
        assert_eq!(s.show_interim(hash(12), &job(2)), None);
    }

    #[test]
    fn visible_pages_go_first() {
        let now = Instant::now();
        let mut s = state(&[0, 1, 2, 3, 4, 5, 6, 7], &[0, 1, 2, 3, 7]);
        s.visible = 5..7;
        assert_eq!(s.pick(false, now), Ok(hash(7)));
        assert_eq!(s.pick(true, now), Ok(hash(7)));
        s.queue.remove(&hash(7));
        // two pages away: not for reserved workers
        assert_eq!(s.pick(false, now), Ok(hash(3)));
        assert_eq!(s.pick(true, now), Err(None));
        // and not while the user is typing
        s.quiet_until = Some(now + QUIET);
        assert_eq!(s.pick(false, now), Err(Some(QUIET)));
        assert_eq!(s.pick(false, now + QUIET), Ok(hash(3)));
        s.visible = 1..3;
        assert_eq!(s.pick(false, now), Ok(hash(1)));
        s.queue.clear();
        assert_eq!(s.pick(false, now), Err(None));
    }

    #[test]
    fn pages_are_reported_once() {
        let mut s = state(&[1, 2, 1], &[]);
        assert!(s.show(hash(1)).is_empty());
        s.done.insert(
            hash(1),
            Rendered {
                path: "x".into(),
                size: (1.0, 2.0),
                used: 0,
            },
        );
        let shown: Vec<usize> = s.show(hash(1)).iter().map(|p| p.index).collect();
        assert_eq!(shown, [0, 2]);
        assert!(s.show(hash(1)).is_empty());
    }

    #[test]
    fn old_pages_expire() {
        let mut s = state(&[0], &[]);
        for i in 0..SPARE_PAGES + 2 {
            let mut h = [1; 16];
            h[..8].copy_from_slice(&(i as u64).to_le_bytes());
            s.done.insert(
                if i == 0 { hash(0) } else { PageHash(h) },
                Rendered {
                    path: i.to_string().into(),
                    size: (1.0, 1.0),
                    used: i as u64,
                },
            );
        }
        let expired = s.expired();
        assert_eq!(expired.len(), SPARE_PAGES / 5 + 1);
        // oldest first, but never one in use
        assert_eq!(expired[0], Path::new("1"));
        assert!(s.expired().is_empty());
    }

    #[test]
    fn finds_the_page_size() {
        let pdf = b"1 0 obj <</Type/Page/MediaBox[0 0 300 400]/Parent 2 0 R>> endobj
            2 0 obj <</Type/Pages/Kids[1 0 R]/MediaBox[0 0 612 792]>> endobj";
        assert_eq!(page_size(pdf), Some((300.0, 400.0)));
        let pdf = b"2 0 obj <</Type/Pages/Kids[1 0 R]/MediaBox[0 0 595.28 841.89]>> endobj";
        assert_eq!(page_size(pdf), Some((595.28, 841.89)));
        assert_eq!(page_size(b"%PDF"), None);
    }
}
