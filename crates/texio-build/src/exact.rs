//! The exact live preview: a document put together from regions.
//!
//! A run over the whole document splits its pages at the checkpoints it logged (see
//! [`crate::regions`]). After an edit only the regions whose input changed are set again.
//! A region's input is the LaTeX state it starts in, the setup commands before it and its
//! own text, so a change that shifts page numbers or counters reaches the following regions
//! by itself, and stops where the state is the same as before.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use texio_core::latex::{find_begin_document, strip_comment};

use crate::Engine;
use crate::live::{LiveOutcome, LiveSpec, Scope, copy_seeds, pages_from_log, run_live, run_scope};
use crate::log::{Diagnostic, Severity};
use crate::regions::{
    Checkpoint, FlatLine, LoggedRun, candidates, filter_setup, flatten, parse_log,
};
use crate::runner::BuildOutcome;

/// A PDF kept for display, with its SyncTeX data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub pdf: PathBuf,
    pub synctex: Option<PathBuf>,
    /// Shadow directory its SyncTeX paths point into, if it was built from one.
    pub shadow: Option<PathBuf>,
}

/// Source lines that moved since a sheet was made: lines `from..=to` (1-based, in today's
/// text) were `delta` lines further up (negative: further down) when it was built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineRange {
    pub file: PathBuf,
    pub from: u32,
    pub to: u32,
    pub delta: i64,
}

/// Consecutive pages of the preview: `count` pages of `sheet` from page `first` (0-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRun {
    pub sheet: Sheet,
    pub first: u32,
    pub count: u32,
    /// The source lines these pages were set from.
    pub lines: Vec<LineRange>,
}

impl PageRun {
    /// Today's line for a line in the SyncTeX data of this run.
    pub fn line_now(&self, file: &Path, built: u32) -> u32 {
        self.lines
            .iter()
            .filter(|r| r.file == file)
            .find(|r| {
                let b = i64::from(built);
                (i64::from(r.from) - r.delta..=i64::from(r.to) - r.delta).contains(&b)
            })
            .map_or(built, |r| (i64::from(built) + r.delta).max(1) as u32)
    }

    /// The line in this run's SyncTeX data for one of today's lines, and how far that line is
    /// from the text of the run (0: inside). `None` when the run has no text of that file.
    pub fn line_built(&self, file: &Path, now: u32) -> Option<(u32, u32)> {
        self.lines
            .iter()
            .filter(|r| r.file == file)
            .map(|r| {
                let near = now.clamp(r.from, r.to);
                let built = (i64::from(near) - r.delta).max(1) as u32;
                (built, now.abs_diff(near))
            })
            .min_by_key(|(_, distance)| *distance)
    }
}

#[derive(Debug, Clone)]
struct Segment {
    /// State at the start; `None` for the beginning of the document.
    start: Option<String>,
    /// Hash of the setup commands between `\begin{document}` and the start.
    setup: blake3::Hash,
    /// The source lines it covers.
    lines: Vec<(PathBuf, String)>,
    /// Their line numbers (1-based) when the pages were made, and in today's text.
    built: Vec<u32>,
    now: Vec<u32>,
    /// State at the end; `None` when it runs to the end of the document.
    end: Option<String>,
    sheet: Option<Sheet>,
    first: u32,
    count: u32,
    diagnostics: Vec<Diagnostic>,
}

impl Segment {
    fn matches(&self, start: &Option<String>, setup: &blake3::Hash, at: &[FlatLine]) -> bool {
        self.start == *start
            && self.setup == *setup
            && self.lines.len() <= at.len()
            && (self.end.is_some() || self.lines.len() == at.len())
            && self
                .lines
                .iter()
                .zip(at)
                .all(|((f, t), l)| *f == l.file && *t == l.text)
    }
}

impl Segment {
    fn run(&self) -> Option<PageRun> {
        let mut lines: Vec<LineRange> = Vec::new();
        for ((file, _), (built, now)) in self.lines.iter().zip(self.built.iter().zip(&self.now)) {
            let delta = i64::from(*now) - i64::from(*built);
            match lines.last_mut() {
                Some(r) if r.file == *file && r.to + 1 == *now && r.delta == delta => r.to = *now,
                _ => lines.push(LineRange {
                    file: file.clone(),
                    from: *now,
                    to: *now,
                    delta,
                }),
            }
        }
        Some(PageRun {
            sheet: self.sheet.clone()?,
            first: self.first,
            count: self.count,
            lines,
        })
        .filter(|r| r.count > 0)
    }
}

/// Stops a running update from another thread.
#[derive(Debug, Default)]
pub struct Control {
    /// Kills the running pass.
    pub cancel: AtomicBool,
    /// Newer text is waiting: finish the running pass, then leave the rest for that update.
    /// (Cancelling on every keystroke would never show anything while someone types.)
    pub superseded: AtomicBool,
}

/// What an update produced so far.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub runs: Vec<PageRun>,
    pub diagnostics: Vec<Diagnostic>,
    /// Engine log of the last pass.
    pub log: String,
    /// Everything is up to date with the source.
    pub done: bool,
    pub cancelled: bool,
    /// No PDF could be made.
    pub failed: bool,
    pub spawn_error: Option<String>,
    /// Passes over single regions and over the whole document.
    pub region_passes: u32,
    pub whole_passes: u32,
    pub duration: Duration,
}

/// The document's source as the region logic sees it.
struct Source {
    flat: Vec<FlatLine>,
    /// Index of the `\begin{document}` line.
    body: usize,
    /// Setup commands per line (empty when the line has none).
    setup: Vec<String>,
    /// Lines where a region can start.
    starts: Vec<bool>,
    preamble: blake3::Hash,
}

impl Source {
    fn read(main: &Path, engine: Engine, read: &dyn Fn(&Path) -> Option<String>) -> Option<Self> {
        let base = main.parent()?;
        let mut flat = flatten(main, base, read);
        let body = flat
            .iter()
            .position(|l| l.file == main && find_begin_document(&l.text).is_some())?;
        if let Some(end) = flat
            .iter()
            .skip(body)
            .position(|l| strip_comment(&l.text).contains("\\end{document}"))
        {
            flat.truncate(body + end + 1);
        }
        let mut files: HashMap<PathBuf, (Vec<String>, Vec<usize>)> = HashMap::new();
        for l in &flat[body..] {
            if !files.contains_key(&l.file) {
                let text = read(&l.file).unwrap_or_default();
                let kept = filter_setup(&text.lines().collect::<Vec<_>>(), &|_| false);
                files.insert(l.file.clone(), (kept, candidates(&text)));
            }
        }
        let mut setup = vec![String::new(); flat.len()];
        let mut starts = vec![false; flat.len()];
        for (i, l) in flat.iter().enumerate().skip(body + 1) {
            let (kept, marks) = &files[&l.file];
            let k = strip_comment(kept.get(l.line).map_or("", String::as_str)).trim();
            setup[i] = k.to_string();
            starts[i] = marks.contains(&l.line);
        }
        let mut h = blake3::Hasher::new();
        h.update(engine.binary().as_bytes());
        for l in &flat[..body] {
            h.update(strip_comment(&l.text).trim_end().as_bytes());
            h.update(b"\n");
        }
        Some(Self {
            flat,
            body,
            setup,
            starts,
            preamble: h.finalize(),
        })
    }

    fn setup_before(&self, pos: usize) -> blake3::Hash {
        let mut h = blake3::Hasher::new();
        for s in self.setup[..pos].iter().filter(|s| !s.is_empty()) {
            h.update(s.as_bytes());
            h.update(b"\n");
        }
        h.finalize()
    }

    fn find(&self, from: usize, c: &Checkpoint) -> Option<usize> {
        (from..self.flat.len())
            .find(|&i| self.flat[i].line + 1 == c.line as usize && self.flat[i].file == c.file)
    }

    fn lines(&self, from: usize, to: usize) -> Vec<(PathBuf, String)> {
        self.flat[from..to]
            .iter()
            .map(|l| (l.file.clone(), l.text.clone()))
            .collect()
    }
}

impl Source {
    fn numbers(&self, from: usize, to: usize) -> Vec<u32> {
        self.flat[from..to]
            .iter()
            .map(|l| l.line as u32 + 1)
            .collect()
    }
}

/// Keeps the pages of one document between updates.
#[derive(Debug, Default)]
pub struct ExactDoc {
    main: PathBuf,
    cache_dir: PathBuf,
    preamble: Option<blake3::Hash>,
    segments: Vec<Segment>,
    /// How long passes take, to pick between many regions and one whole run.
    whole_time: Duration,
    region_time: Duration,
    serial: u64,
    /// Contents lists or page references elsewhere in the document are out of date.
    stale: bool,
}

impl ExactDoc {
    /// Whether the document can be updated region by region (a run was split before).
    pub fn is_ready(&self) -> bool {
        !self.segments.is_empty()
    }

    pub fn runs(&self) -> Vec<PageRun> {
        self.segments.iter().filter_map(Segment::run).collect()
    }

    /// A region changed headings, captions or page numbers that other regions print (table of
    /// contents, `\pageref`). [`ExactDoc::settle`] brings those up to date.
    pub fn needs_settling(&self) -> bool {
        self.stale
    }

    /// Runs over the whole document. Meant for idle moments after [`ExactDoc::update`].
    pub fn settle(&mut self, spec: &LiveSpec, cancel: &AtomicBool) -> Progress {
        let started = Instant::now();
        self.bind(&spec.main, &spec.cache_dir);
        let mut p = Progress::default();
        let source = Source::read(&spec.main, spec.engine, &|f| spec.read(f));
        self.update_whole(spec, source.as_ref(), cancel, &mut p);
        p.duration = started.elapsed();
        p
    }

    fn bind(&mut self, main: &Path, cache_dir: &Path) {
        if self.main != main || self.cache_dir != cache_dir {
            *self = Self {
                main: main.to_path_buf(),
                cache_dir: cache_dir.to_path_buf(),
                ..Self::default()
            };
        }
    }

    fn job(&self) -> String {
        self.main
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "texput".into())
    }

    fn seeds(&self) -> PathBuf {
        self.cache_dir.join("seeds")
    }

    /// Copies a PDF to a name of its own: the next pass overwrites the original while this
    /// one may still be on screen.
    fn keep(
        &mut self,
        pdf: &Path,
        synctex: Option<&Path>,
        shadow: Option<PathBuf>,
    ) -> Option<Sheet> {
        let dir = self.cache_dir.join("pages");
        std::fs::create_dir_all(&dir).ok()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64);
        self.serial = now.max(self.serial + 1);
        let target = dir.join(format!("{}.pdf", self.serial));
        std::fs::copy(pdf, &target).ok()?;
        let synctex = synctex.and_then(|s| {
            let t = dir.join(format!("{}.synctex.gz", self.serial));
            std::fs::copy(s, &t).ok().map(|_| t)
        });
        Some(Sheet {
            pdf: target,
            synctex,
            shadow,
        })
    }

    /// Deletes kept PDFs that no page uses any more, except the newest few, which the viewer
    /// may still show until it has loaded the new ones.
    fn clean_up(&self) {
        let Ok(entries) = std::fs::read_dir(self.cache_dir.join("pages")) else {
            return;
        };
        let used: Vec<&Path> = self
            .segments
            .iter()
            .filter_map(|s| s.sheet.as_ref())
            .map(|s| s.pdf.as_path())
            .collect();
        let mut old: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "pdf") && !used.contains(&p.as_path()))
            .collect();
        old.sort();
        for p in old.iter().rev().skip(8) {
            let _ = std::fs::remove_file(p);
            let _ = std::fs::remove_file(p.with_extension("synctex.gz"));
        }
    }

    /// Splits a run over the whole document into regions.
    #[allow(clippy::too_many_arguments)]
    fn adopt(
        &mut self,
        source: &Source,
        logged: &LoggedRun,
        pages: u32,
        sheet: Sheet,
        diagnostics: &[Diagnostic],
    ) {
        // the checkpoints where a region can start, in reading order
        let mut cuts: Vec<(usize, &Checkpoint)> = Vec::new();
        for c in &logged.checkpoints {
            let last = cuts.last().map_or(source.body, |(i, _)| *i);
            if let Some(i) = source.find(last + 1, c)
                && source.starts[i]
            {
                cuts.push((i, c));
            }
        }
        let mut segments = Vec::with_capacity(cuts.len() + 1);
        for k in 0..=cuts.len() {
            let (from, start, first) = match k.checked_sub(1).map(|j| cuts[j]) {
                Some((i, c)) => (i, Some(c.state.clone()), c.page),
                None => (source.body, None, 0),
            };
            let (to, end, next) = match cuts.get(k) {
                Some((i, c)) => (*i, Some(c.state.clone()), c.page),
                None => (source.flat.len(), None, pages),
            };
            segments.push(Segment {
                start,
                setup: source.setup_before(from),
                lines: source.lines(from, to),
                built: source.numbers(from, to),
                now: source.numbers(from, to),
                end,
                sheet: Some(sheet.clone()),
                first,
                count: next.saturating_sub(first),
                diagnostics: Vec::new(),
            });
        }
        for d in diagnostics {
            let at = d.file.as_ref().zip(d.line).and_then(|(f, l)| {
                source
                    .flat
                    .iter()
                    .position(|x| x.file == *f && x.line + 1 == l as usize)
            });
            let k = at.map_or(0, |at| cuts.iter().filter(|(i, _)| *i <= at).count());
            segments[k].diagnostics.push(d.clone());
        }
        self.segments = segments;
        self.preamble = Some(source.preamble);
        self.stale = false;
        self.clean_up();
    }

    /// Takes over a PDF that an earlier full build left next to `main`, if it was made with
    /// the checkpoint hook and no source file has changed since.
    pub fn adopt_existing(&mut self, main: &Path, cache_dir: &Path) -> bool {
        let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let pdf = main.with_extension("pdf");
        let synctex = main.with_extension("synctex.gz");
        let Ok(log) = std::fs::read(main.with_extension("log")) else {
            return false;
        };
        let log = String::from_utf8_lossy(&log).into_owned();
        let engine = match log.lines().next() {
            Some(l) if l.contains("XeTeX") => Engine::Xelatex,
            Some(l) if l.contains("Lua") => Engine::Lualatex,
            _ => Engine::Pdflatex,
        };
        let Some(built) = modified(&pdf) else {
            return false;
        };
        let base = main.parent().unwrap_or(Path::new(""));
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let changed = flatten(main, base, &read)
            .iter()
            .filter(|l| l.line == 0)
            .any(|l| modified(&l.file).is_none_or(|t| t > built));
        if changed || parse_log(&log, main, &[]).checkpoints.is_empty() {
            return false;
        }
        let out = BuildOutcome {
            diagnostics: crate::log::parse_log(&log, base),
            pdf: Some(pdf),
            synctex: Some(synctex).filter(|s| s.is_file()),
            log,
            ..Default::default()
        };
        self.adopt_full_build(engine, main, cache_dir, &out)
    }

    /// Takes over a finished full build of `main` (its source files are the saved ones).
    /// Returns false when the PDF could not be read.
    pub fn adopt_full_build(
        &mut self,
        engine: Engine,
        main: &Path,
        cache_dir: &Path,
        out: &BuildOutcome,
    ) -> bool {
        self.bind(main, cache_dir);
        let base = main.parent().map(Path::to_path_buf).unwrap_or_default();
        let Some(pdf) = &out.pdf else { return false };
        let Some(pages) = pages_from_log(&out.log) else {
            return false;
        };
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let Some(source) = Source::read(main, engine, &read) else {
            return false;
        };
        let Some(sheet) = self.keep(pdf, out.synctex.as_deref(), None) else {
            return false;
        };
        let _ = std::fs::create_dir_all(self.seeds());
        copy_seeds(&base, &self.seeds(), &self.job(), true);
        let logged = parse_log(&out.log, main, &[]);
        self.adopt(&source, &logged, pages, sheet, &out.diagnostics);
        true
    }

    /// Brings the pages up to date with `spec`. `progress` is called after every pass that
    /// changed something; the final state is returned.
    pub fn update(
        &mut self,
        spec: &LiveSpec,
        ctl: &Control,
        progress: &mut dyn FnMut(&Progress),
    ) -> Progress {
        let started = Instant::now();
        self.bind(&spec.main, &spec.cache_dir);
        let mut p = Progress::default();
        let read = |f: &Path| spec.read(f);
        match Source::read(&spec.main, spec.engine, &read) {
            Some(source)
                if self.is_ready()
                    && self.preamble == Some(source.preamble)
                    && spec.engine != Engine::Tectonic =>
            {
                self.update_regions(spec, &source, ctl, &mut p, started, progress);
            }
            source => self.update_whole(spec, source.as_ref(), &ctl.cancel, &mut p),
        }
        p.duration = started.elapsed();
        p
    }

    fn update_whole(
        &mut self,
        spec: &LiveSpec,
        source: Option<&Source>,
        cancel: &AtomicBool,
        p: &mut Progress,
    ) {
        let out = run_live(spec, cancel);
        p.whole_passes += out.passes;
        self.finish_whole(spec, source, out, p);
    }

    fn finish_whole(
        &mut self,
        spec: &LiveSpec,
        source: Option<&Source>,
        out: LiveOutcome,
        p: &mut Progress,
    ) {
        p.log = out.build.log.clone();
        p.spawn_error = out.build.spawn_error.clone();
        if out.build.cancelled {
            p.cancelled = true;
            p.runs = self.runs();
            return;
        }
        let sheet = out.build.pdf.as_ref().and_then(|pdf| {
            let shadow = spec.cache_dir.join("shadow");
            self.keep(pdf, out.build.synctex.as_deref(), Some(shadow))
        });
        p.diagnostics = out.build.diagnostics.clone();
        let (Some(sheet), Some(source), Some(pages)) = (sheet, source, out.pages) else {
            p.failed = true;
            p.runs = self.runs();
            return;
        };
        if out.format_time.is_none() {
            self.whole_time = out.build.duration / out.passes.max(1);
        }
        let _ = std::fs::create_dir_all(self.seeds());
        copy_seeds(
            &spec.cache_dir.join("live"),
            &self.seeds(),
            &self.job(),
            true,
        );
        self.adopt(source, &out.logged, pages, sheet, &out.build.diagnostics);
        p.runs = self.runs();
        p.done = true;
    }

    fn update_regions(
        &mut self,
        spec: &LiveSpec,
        source: &Source,
        ctl: &Control,
        p: &mut Progress,
        started: Instant,
        progress: &mut dyn FnMut(&Progress),
    ) {
        let old = std::mem::take(&mut self.segments);
        // old[next..] has not been looked at yet
        let mut next = 0;
        let mut pos = source.body;
        let mut state: Option<String> = None;
        while pos < source.flat.len() {
            let setup = source.setup_before(pos);
            let at = &source.flat[pos..];
            if let Some(hit) = old[next..]
                .iter()
                .position(|s| s.matches(&state, &setup, at))
            {
                let mut s = old[next + hit].clone();
                next += hit + 1;
                s.now = source.numbers(pos, pos + s.lines.len());
                pos += s.lines.len();
                state = s.end.clone();
                self.segments.push(s);
                continue;
            }
            // Many regions left to set: one run over the whole document is faster.
            let left = (old.len() - next) as u32;
            if ctl.cancel.load(Ordering::Relaxed)
                || (p.region_passes > 0 && ctl.superseded.load(Ordering::Relaxed))
            {
                p.cancelled = true;
            } else if p.region_passes >= 2
                && self.region_time * left > self.whole_time
                && !self.whole_time.is_zero()
            {
                let out = run_live(spec, &ctl.cancel);
                p.whole_passes += out.passes;
                if !out.build.cancelled && out.build.pdf.is_some() {
                    self.finish_whole(spec, Some(source), out, p);
                    return;
                }
                p.cancelled = true;
            }
            if p.cancelled {
                break;
            }
            let start = (pos != source.body).then(|| Checkpoint {
                file: source.flat[pos].file.clone(),
                line: source.flat[pos].line as u32 + 1,
                page: 0,
                state: state.clone().unwrap_or_default(),
            });
            let (out, passes) = self.run_region(spec, start.as_ref(), &ctl.cancel);
            p.region_passes += passes;
            if out.build.cancelled {
                p.cancelled = true;
                break;
            }
            p.log = out.build.log.clone();
            p.spawn_error = out.build.spawn_error.clone();
            let at_start = state.clone();
            let replaced = old.get(next).cloned();
            let stop = out
                .logged
                .stopped
                .then(|| out.logged.checkpoints.last().cloned())
                .flatten();
            let end = match &stop {
                Some(c) => source.find(pos + 1, c),
                None => Some(source.flat.len()),
            };
            let pages = out.pages.unwrap_or(0);
            let errors = out
                .build
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error);
            // Where the region should end if the edit did not add or remove one.
            let usual_end = match old.get(next + 1).and_then(|n| n.lines.first()) {
                Some((f, t)) => (pos + 1..source.flat.len()).find(|&i| {
                    source.starts[i] && source.flat[i].file == *f && source.flat[i].text == *t
                }),
                None => Some(source.flat.len()),
            };
            let broken = end.is_none()
                || (stop.is_none() && out.build.log.contains("Fatal error occurred"))
                || (stop.is_none() && pages == 0)
                || (errors && replaced.as_ref().is_some_and(|r| pages < r.count));
            if broken || p.spawn_error.is_some() {
                // A half-typed command: keep the pages of the last good version and show what
                // went wrong. The rest of the document is taken as unaffected.
                let (Some(old), Some(end), None) = (replaced, usual_end, &p.spawn_error) else {
                    p.failed = true;
                    break;
                };
                state = old.end.clone();
                self.segments.push(Segment {
                    setup,
                    start: at_start,
                    lines: source.lines(pos, end),
                    built: source.numbers(pos, end),
                    now: source.numbers(pos, end),
                    diagnostics: out.build.diagnostics,
                    ..old
                });
                pos = end;
                next += 1;
                continue;
            }
            // With errors the state at the end means little; go on as before the edit.
            let end_state = match &replaced {
                Some(r) if errors && end == usual_end => r.end.clone(),
                _ => stop.as_ref().map(|c| c.state.clone()),
            };
            let end = end.unwrap_or(source.flat.len());
            let sheet = out
                .build
                .pdf
                .as_ref()
                .filter(|_| pages > 0)
                .and_then(|pdf| {
                    let shadow = spec.cache_dir.join("rshadow");
                    self.keep(pdf, out.build.synctex.as_deref(), Some(shadow))
                });
            self.segments.push(Segment {
                start: at_start,
                setup,
                lines: source.lines(pos, end),
                built: source.numbers(pos, end),
                now: source.numbers(pos, end),
                end: end_state.clone(),
                sheet,
                first: 0,
                count: pages,
                diagnostics: out.build.diagnostics,
            });
            state = end_state;
            pos = end;
            // Skip the old regions this one replaces.
            let key = source.flat.get(pos).map(|l| (&l.file, &l.text));
            let same_start =
                |s: &Segment| s.lines.first().map(|(f, t)| (f, t)) == key && key.is_some();
            next = match old[next..].iter().position(same_start) {
                Some(0) if replaced.as_ref().is_some_and(same_start) => {
                    // the text before the old region's start moved in front of it
                    next
                }
                Some(k) => next + k,
                None if pos >= source.flat.len() => old.len(),
                None => (next + 1).min(old.len()),
            };
            if pos < source.flat.len() {
                p.runs = self.runs();
                p.runs.extend(old[next..].iter().filter_map(Segment::run));
                p.diagnostics = diagnostics_of(&self.segments, &old[next..]);
                p.duration = started.elapsed();
                progress(p);
            }
        }
        if p.cancelled || p.failed {
            self.segments.extend_from_slice(&old[next..]);
        } else {
            p.done = true;
        }
        self.clean_up();
        p.runs = self.runs();
        p.diagnostics = diagnostics_of(&self.segments, &[]);
    }

    /// Sets one region. When it defines labels the rest of the document does not know yet,
    /// they are added to the seeds and the region is set once more.
    fn run_region(
        &mut self,
        spec: &LiveSpec,
        start: Option<&Checkpoint>,
        cancel: &AtomicBool,
    ) -> (LiveOutcome, u32) {
        let seeds = self.seeds();
        let scope = Scope::Region {
            start,
            seeds: &seeds,
        };
        let mut out = run_scope(spec, &scope, cancel);
        let mut passes = 1;
        if out.build.cancelled || out.build.spawn_error.is_some() {
            return (out, passes);
        }
        if out.format_time.is_none() {
            self.region_time = if self.region_time.is_zero() {
                out.build.duration
            } else {
                (self.region_time + out.build.duration) / 2
            };
        }
        let merged = merge_labels(&spec.cache_dir.join("region"), &seeds, &self.job());
        self.stale |= merged.elsewhere;
        if merged.numbers && out.build.duration < Duration::from_secs(2) {
            let again = run_scope(spec, &scope, cancel);
            if !again.build.cancelled {
                passes += 1;
                out = again;
            }
        }
        drop_false_alarms(&mut out.build.diagnostics);
        (out, passes)
    }
}

/// At the end of every run LaTeX and biblatex compare what the document refers to with the
/// files of the last run. In a run that skips most of the text these reports mean nothing,
/// unless a reference in the region itself is undefined.
fn drop_false_alarms(diagnostics: &mut Vec<Diagnostic>) {
    let summary = |d: &Diagnostic| {
        let m = d.message.to_lowercase();
        [
            "there were undefined",
            "rerun to get",
            "(re)run",
            "may have changed",
        ]
        .iter()
        .any(|s| m.contains(s))
    };
    if !diagnostics
        .iter()
        .any(|d| !summary(d) && d.message.contains("undefined"))
    {
        diagnostics.retain(|d| !summary(d));
    }
}

fn diagnostics_of(segments: &[Segment], rest: &[Segment]) -> Vec<Diagnostic> {
    let mut all: Vec<Diagnostic> = Vec::new();
    for d in segments.iter().chain(rest).flat_map(|s| &s.diagnostics) {
        if !all.contains(d) {
            all.push(d.clone());
        }
    }
    all
}

/// The label name and its number in a `\newlabel{name}{{number}{page}…}` line.
fn label(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("\\newlabel{")?;
    let (name, rest) = rest.split_once("}{{")?;
    let mut depth = 1;
    for (i, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some((name, &rest[..i]));
        }
    }
    None
}

fn aux_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 8 {
                aux_files(&p, out, depth + 1);
            }
        } else if p.extension().is_some_and(|x| x == "aux") {
            out.push(p);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Merged {
    /// A label is new or has a new number.
    numbers: bool,
    /// Contents entries or page numbers changed, which other regions may print.
    elsewhere: bool,
}

/// Copies labels written by a region run into the seeds.
fn merge_labels(region: &Path, seeds: &Path, job: &str) -> Merged {
    let read = |p: &Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned());
    let mut written = Vec::new();
    aux_files(region, &mut written, 0);
    let mut seed_paths = Vec::new();
    aux_files(seeds, &mut seed_paths, 0);
    let mut files: Vec<(PathBuf, Vec<String>, bool)> = seed_paths
        .into_iter()
        .filter_map(|p| {
            let text = read(&p).ok()?;
            Some((p, text.lines().map(str::to_string).collect(), false))
        })
        .collect();
    let mut known: HashMap<String, (usize, usize)> = HashMap::new();
    for (f, (_, lines, _)) in files.iter().enumerate() {
        for (l, line) in lines.iter().enumerate() {
            if let Some((name, _)) = label(line) {
                known.insert(name.to_string(), (f, l));
            }
        }
    }
    let Some(main) = files
        .iter()
        .position(|(p, ..)| *p == seeds.join(format!("{job}.aux")))
    else {
        return Merged::default();
    };
    let mut merged = Merged::default();
    let entries: HashSet<String> = files
        .iter()
        .flat_map(|(_, lines, _)| lines)
        .filter(|l| l.starts_with("\\@writefile{"))
        .cloned()
        .collect();
    for line in written
        .iter()
        .filter_map(|p| read(p).ok())
        .flat_map(|t| t.lines().map(str::to_string).collect::<Vec<_>>())
    {
        if line.starts_with("\\@writefile{") {
            merged.elsewhere |= !entries.contains(&line);
            continue;
        }
        let Some((name, number)) = label(&line) else {
            continue;
        };
        match known.get(name) {
            Some(&(f, l)) => {
                let (_, lines, dirty) = &mut files[f];
                if lines[l] != line {
                    merged.numbers |= label(&lines[l]).is_none_or(|(_, n)| n != number);
                    merged.elsewhere = true;
                    lines[l] = line;
                    *dirty = true;
                }
            }
            None => {
                let name = name.to_string();
                let (_, lines, dirty) = &mut files[main];
                lines.push(line);
                *dirty = true;
                known.insert(name, (main, lines.len() - 1));
                merged.numbers = true;
            }
        }
    }
    for (p, lines, dirty) in &files {
        if *dirty {
            let _ = std::fs::write(p, lines.join("\n") + "\n");
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares every region of a real project with the same pages of a whole run:
    /// `TEXIO_BENCH_MAIN=/path/to/root.tex cargo test -p texio-build exact_regions_bench --
    /// --ignored --nocapture`. Keeps the PDFs in `TEXIO_BENCH_CACHE` for a closer look.
    #[test]
    #[ignore]
    fn exact_regions_bench() {
        let Ok(main) = std::env::var("TEXIO_BENCH_MAIN") else {
            return;
        };
        let cache = PathBuf::from(std::env::var("TEXIO_BENCH_CACHE").unwrap());
        let spec = LiveSpec {
            engine: Engine::Pdflatex,
            main: PathBuf::from(&main),
            cache_dir: cache,
            buffers: vec![],
            use_format: true,
        };
        let ctl = Control::default();
        let mut doc = ExactDoc::default();
        let p = doc.update(&spec, &ctl, &mut |_| {});
        eprintln!(
            "whole: {:?}, {} pages, {} regions",
            p.duration,
            p.runs.iter().map(|r| r.count).sum::<u32>(),
            doc.segments.len()
        );
        for s in &doc.segments {
            eprintln!(
                "  {:>4} +{:<3} {}:{}",
                s.first,
                s.count,
                s.lines[0].0.file_name().unwrap().to_string_lossy(),
                s.lines[0].1
            );
        }
        // set every region again, one at a time
        for k in 0..doc.segments.len() {
            let before = doc.segments[k].clone();
            doc.segments[k].start = Some("stale".into());
            doc.whole_time = Duration::ZERO;
            let p = doc.update(&spec, &ctl, &mut |_| {});
            let after = &doc.segments[k];
            let same = compare(&before, after);
            eprintln!(
                "region {k}{}: {:?}, {} passes, pages {} -> {}, end state {}, errors {}, pages {}",
                if p.failed { " FAILED" } else { "" },
                p.duration,
                p.region_passes,
                before.count,
                after.count,
                if before.end == after.end {
                    "same"
                } else {
                    "DIFFERENT"
                },
                after
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count(),
                same
            );
            if before.end != after.end {
                let (a, b) = (
                    before.end.unwrap_or_default(),
                    after.end.clone().unwrap_or_default(),
                );
                for (x, y) in a.lines().zip(b.lines()).filter(|(x, y)| x != y) {
                    let at = x.bytes().zip(y.bytes()).take_while(|(x, y)| x == y).count();
                    let cut = |s: &str| {
                        s.chars()
                            .skip(at.saturating_sub(30))
                            .take(90)
                            .collect::<String>()
                    };
                    eprintln!("    - {}\n    + {}", cut(x), cut(y));
                }
            }
        }
    }

    fn spec(main: PathBuf, cache_dir: PathBuf, buffers: Vec<(PathBuf, String)>) -> LiveSpec {
        LiveSpec {
            engine: Engine::Pdflatex,
            main,
            cache_dir,
            buffers,
            use_format: true,
        }
    }

    fn count(p: &Progress) -> u32 {
        p.runs.iter().map(|r| r.count).sum()
    }

    /// Pages, page numbering, running heads, counters and macros defined in the text all
    /// depend on what came before a region.
    const REPORT: &str = r"\documentclass[a5paper,twoside]{report}
\usepackage{lipsum}
\usepackage{listings}
\lstset{numbers=left}
\pagestyle{headings}
\begin{document}
\pagenumbering{roman}
\tableofcontents
\clearpage
\pagenumbering{arabic}
\newcommand{\product}{Widget}
\input{one}
\chapter{Two}\label{two}
\lipsum[1-6]
\begin{equation}a=b\label{eq}\end{equation}
\begin{lstlisting}[name=code]
first
second
\end{lstlisting}
\large
\chapter{Three}
The \product{} of chapter~\ref{two}, see \ref{eq}. \lipsum[1-9]
\appendix
\chapter{Four}
\product{} \lipsum[2-5]
\begin{lstlisting}[name=code]
third
\end{lstlisting}
\end{document}
";

    #[test]
    fn edits_set_only_the_regions_they_change() {
        if crate::runner::find_program("pdflatex").is_none()
            || crate::runner::find_program("pdftoppm").is_none()
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("proj");
        std::fs::create_dir_all(&p).unwrap();
        let main = p.join("main.tex");
        let report = REPORT.to_string();
        std::fs::write(&main, &report).unwrap();
        std::fs::write(p.join("one.tex"), "\\chapter{One}\n\\lipsum[1-7]\n").unwrap();
        let cache = dir.path().join("cache");
        let ctl = Control::default();

        let mut doc = ExactDoc::default();
        let s = spec(main.clone(), cache.clone(), vec![]);
        let first = doc.update(&s, &ctl, &mut |_| {});
        assert!(first.done && first.whole_passes > 0, "{}", first.log);
        assert!(doc.segments.len() >= 5, "{}", first.log);
        let total = count(&first);

        // nothing changed: nothing runs
        let same = doc.update(&s, &ctl, &mut |_| {});
        assert!(same.done);
        assert_eq!((same.region_passes, same.whole_passes), (0, 0));
        assert_eq!(same.runs, first.runs);

        // a word in chapter two: one region, the other pages stay the same files
        let edited = report.replace("\\lipsum[1-6]", "Word. \\lipsum[1-6]");
        let s = spec(
            main.clone(),
            cache.clone(),
            vec![(main.clone(), edited.clone())],
        );
        let out = doc.update(&s, &ctl, &mut |_| {});
        assert!(out.done, "{}", out.log);
        assert_eq!((out.region_passes, out.whole_passes), (1, 0));
        assert_eq!(count(&out), total);
        let kept = out.runs.iter().filter(|r| first.runs[0].sheet == r.sheet);
        assert_eq!(kept.count(), out.runs.len() - 1);

        // the result looks like a run over the whole document
        let check = |doc: &ExactDoc, s: &LiveSpec, skip: Option<usize>| {
            let mut fresh = ExactDoc::default();
            let mut s = s.clone();
            s.cache_dir = dir.path().join("fresh");
            fresh.update(&s, &Control::default(), &mut |_| {});
            assert_eq!(fresh.segments.len(), doc.segments.len());
            for (k, (a, b)) in fresh.segments.iter().zip(&doc.segments).enumerate() {
                assert_eq!(a.end, b.end, "state after region {k}");
                if Some(k) == skip || a.count + b.count == 0 {
                    continue;
                }
                let text = |s: &Segment| {
                    let o = std::process::Command::new("pdftotext")
                        .args(["-layout", "-f"])
                        .arg((s.first + 1).to_string())
                        .arg("-l")
                        .arg((s.first + s.count).to_string())
                        .arg(&s.sheet.as_ref().unwrap().pdf)
                        .arg("-")
                        .output();
                    String::from_utf8_lossy(&o.unwrap().stdout).into_owned()
                };
                assert_eq!(text(a), text(b), "region {k}");
                assert_eq!(compare(a, b), "identical", "region {k}");
            }
        };
        check(&doc, &s, None);

        // more pages in chapter one: page numbers of the following chapters change, too
        let one = (
            p.join("one.tex"),
            "\\chapter{One}\n\\lipsum[1-20]\n".to_string(),
        );
        let s = spec(
            main.clone(),
            cache.clone(),
            vec![(main.clone(), edited.clone()), one.clone()],
        );
        let mut steps = 0;
        let out = doc.update(&s, &ctl, &mut |p| {
            steps += 1;
            assert!(!p.runs.is_empty());
        });
        assert!(out.done && steps > 0);
        assert!(count(&out) > total);
        // the table of contents follows in an idle moment
        assert!(doc.needs_settling());
        check(&doc, &s, Some(1));
        assert!(doc.settle(&s, &ctl.cancel).done && !doc.needs_settling());
        check(&doc, &s, None);

        // a new chapter, and one removed
        let moved = edited
            .replace(
                "\\chapter{Three}",
                "\\chapter{New}\nNew text.\n\\chapter{Three}",
            )
            .replace("\\chapter{Four}\n\\product{} \\lipsum[2-5]\n", "");
        let s = spec(
            main.clone(),
            cache.clone(),
            vec![(main.clone(), moved), one],
        );
        assert!(doc.update(&s, &ctl, &mut |_| {}).done);
        assert!(doc.needs_settling());
        check(&doc, &s, Some(1));
        assert!(doc.settle(&s, &ctl.cancel).done);
        check(&doc, &s, None);

        // an error keeps the document on screen and is reported in the right file
        let broken = report.replace("\\lipsum[1-6]", "\\nope \\lipsum[1-6]");
        let s = spec(main.clone(), cache, vec![(main.clone(), broken)]);
        let out = doc.update(&s, &ctl, &mut |_| {});
        assert!(out.done && count(&out) >= total);
        let err = out
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .expect("error reported");
        assert_eq!(err.file.as_deref(), Some(main.as_path()));
        assert_eq!(err.line, Some(14));
        // unchanged text with an error is not set again
        let again = doc.update(&s, &ctl, &mut |_| {});
        assert_eq!((again.region_passes, again.whole_passes), (0, 0));
    }

    #[test]
    fn reports_about_skipped_text_are_dropped() {
        let all = |messages: &[&str]| -> Vec<Diagnostic> {
            messages
                .iter()
                .map(|m| Diagnostic {
                    severity: Severity::Warning,
                    file: None,
                    line: None,
                    message: m.to_string(),
                })
                .collect()
        };
        let mut d = all(&[
            "There were undefined references",
            "Package biblatex Warning: Please (re)run Biber on the file: a",
            "Package pstcol Warning: obsolete",
        ]);
        drop_false_alarms(&mut d);
        assert_eq!(d, all(&["Package pstcol Warning: obsolete"]));
        let real = all(&[
            "Reference `x' on page 1 undefined",
            "There were undefined references",
        ]);
        let mut d = real.clone();
        drop_false_alarms(&mut d);
        assert_eq!(d, real);
    }

    #[test]
    fn maps_lines_that_moved() {
        let run = PageRun {
            sheet: Sheet {
                pdf: "a.pdf".into(),
                synctex: None,
                shadow: None,
            },
            first: 0,
            count: 1,
            lines: vec![LineRange {
                file: "a.tex".into(),
                from: 12,
                to: 20,
                delta: 2,
            }],
        };
        let f = Path::new("a.tex");
        assert_eq!(run.line_now(f, 10), 12);
        assert_eq!(run.line_built(f, 12), Some((10, 0)));
        assert_eq!(run.line_built(f, 25), Some((18, 5)));
        assert_eq!(run.line_built(Path::new("b.tex"), 1), None);
    }

    #[test]
    fn full_builds_are_taken_over() {
        if crate::runner::find_program("latexmk").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("proj");
        std::fs::create_dir_all(&p).unwrap();
        let main = p.join("main.tex");
        std::fs::write(&main, REPORT).unwrap();
        std::fs::write(p.join("one.tex"), "\\chapter{One}\n\\lipsum[1-7]\n").unwrap();
        // options from the project's latexmkrc still apply
        std::fs::write(
            p.join("latexmkrc"),
            "$pdflatex = 'pdflatex -recorder %O %S';\n",
        )
        .unwrap();
        let ctl = Control::default();
        let req = crate::runner::BuildRequest {
            engine: Engine::Pdflatex,
            mode: crate::BuildMode::Full,
            main: main.clone(),
            cwd: p.clone(),
            out_dir: p.clone(),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        let built = crate::runner::run_full(&req, &dir.path().join("scratch"), &ctl.cancel);
        assert!(built.exit_ok, "{}", built.log);
        assert!(p.join("main.pdf").is_file());

        let mut doc = ExactDoc::default();
        let cache = dir.path().join("cache");
        assert!(doc.adopt_full_build(Engine::Pdflatex, &main, &cache, &built));
        assert!(doc.segments.len() >= 5);
        assert!(ExactDoc::default().adopt_existing(&main, &cache));
        let edited = REPORT.replace("\\lipsum[1-6]", "Word. \\lipsum[1-6]");
        let s = spec(main.clone(), cache, vec![(main, edited)]);
        let out = doc.update(&s, &ctl, &mut |_| {});
        assert!(out.done, "{}", out.log);
        assert_eq!((out.region_passes, out.whole_passes), (1, 0));
    }

    /// Renders the pages of two segments and compares the pixels.
    fn compare(a: &Segment, b: &Segment) -> String {
        let render = |s: &Segment| -> Vec<Vec<u8>> {
            let Some(sheet) = &s.sheet else { return vec![] };
            (s.first..s.first + s.count)
                .map(|i| {
                    std::process::Command::new("pdftoppm")
                        .args(["-r", "50", "-gray", "-f"])
                        .arg((i + 1).to_string())
                        .arg("-l")
                        .arg((i + 1).to_string())
                        .arg(&sheet.pdf)
                        .output()
                        .map(|o| o.stdout)
                        .unwrap_or_default()
                })
                .collect()
        };
        let (a, b) = (render(a), render(b));
        let bad: Vec<String> = a
            .iter()
            .zip(&b)
            .enumerate()
            // (the two PDFs hold different subsets of the same fonts, which moves the
            // anti-aliasing of a few glyphs)
            .filter(|(_, (x, y))| {
                x.len() != y.len()
                    || x.iter()
                        .zip(*y)
                        .filter(|(a, b)| a.abs_diff(**b) > 90)
                        .count()
                        > 2
            })
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        if a.len() != b.len() {
            format!("DIFFERENT COUNT, changed {}", bad.join(","))
        } else if bad.is_empty() {
            "identical".into()
        } else {
            format!("DIFFERENT {}", bad.join(","))
        }
    }
}
