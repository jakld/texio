//! Builds for the `Workspace` QObject: one job at a time on a worker thread, results queued
//! back to the Qt thread. The live preview (live.rs) uses the same machinery.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Serialize;
use texio_build::exact::{Control, ExactDoc, PageRun, Progress, Sheet};
use texio_build::live::LiveSpec;
use texio_build::log::{Diagnostic, Severity, counts};
use texio_build::runner::{self, BuildOutcome, BuildRequest};
use texio_build::{BuildMode, Engine};
use texio_core::paths;

use crate::workspace::qobject;

pub enum JobKind {
    Full(BuildRequest),
    Live(LiveSpec),
    /// Brings contents lists and page references up to date while nobody types.
    Settle(LiveSpec),
}

/// A build to run.
pub struct Job {
    pub kind: JobKind,
    /// Number of edits its text contains (see `realtime::Chooser`).
    pub edits: u64,
    /// The project the job belongs to (for display paths and the cache).
    pub project_dir: PathBuf,
}

impl Job {
    fn live(&self) -> bool {
        !matches!(self.kind, JobKind::Full(_))
    }
}

/// What a finished job produced.
pub enum JobResult {
    /// A full build and the pages to show (none when there is no PDF).
    Full(BuildOutcome, Vec<PageRun>),
    Live(Progress),
}

struct Running {
    control: Arc<Control>,
    live: bool,
    settling: bool,
}

#[derive(Default)]
pub struct BuildState {
    running: Option<Running>,
    pending: Option<Job>,
    /// The document as the exact preview knows it. Locked by the worker during a job.
    exact: Arc<Mutex<ExactDoc>>,
    /// What the preview shows.
    pub(crate) shown: Vec<PageRun>,
}

/// A run of pages for the PDF view; `count` is -1 for all pages of the file.
#[derive(Serialize)]
struct RunItem {
    src: String,
    first: u32,
    count: i64,
    /// Page size in points; 0 if it is only known to the PDF.
    w: f32,
    h: f32,
}

/// A PDF of unknown length, shown as a whole.
const ALL_PAGES: u32 = u32::MAX;

/// Copies a PDF (and its SyncTeX data) into the cache, so the next build can overwrite the
/// originals while they are displayed.
fn whole_pdf(pdf: &Path, synctex: Option<&Path>, cache: &Path) -> Option<PageRun> {
    let dir = cache.join("view");
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // Copies from earlier builds (ignore failures: they may still be open).
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut old: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        old.sort();
        for p in old.iter().rev().skip(4) {
            let _ = std::fs::remove_file(p);
        }
    }
    let target = dir.join(format!("{stamp}.pdf"));
    std::fs::copy(pdf, &target).ok()?;
    let synctex = synctex.and_then(|s| {
        let copy = dir.join(format!("{stamp}.synctex.gz"));
        std::fs::copy(s, &copy).ok().map(|_| copy)
    });
    Some(PageRun {
        sheet: Sheet {
            pdf: target,
            synctex,
            shadow: None,
        },
        first: 0,
        count: ALL_PAGES,
        lines: vec![],
    })
}

fn lock(doc: &Mutex<ExactDoc>) -> std::sync::MutexGuard<'_, ExactDoc> {
    doc.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize)]
struct DiagItem {
    severity: Severity,
    path: String,
    display: String,
    line: u32,
    message: String,
}

/// The outcome of a build for the status bar and the problems panel.
pub(crate) struct Status<'a> {
    pub live: bool,
    pub diagnostics: &'a [Diagnostic],
    pub log: &'a str,
    /// 0 if unknown.
    pub millis: u128,
    pub failed: bool,
    /// Nothing new can be shown.
    pub no_pdf: bool,
    pub spawn_error: Option<&'a str>,
}

/// Per-project cache directory (live builds, viewer copies of PDFs).
pub fn project_cache_dir(project: &Path) -> PathBuf {
    let hash = blake3::hash(project.to_string_lossy().as_bytes()).to_hex();
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("texio")
        .join(&hash[..16])
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

fn seconds(ms: u128) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

impl qobject::Workspace {
    fn project_dir(&self) -> Option<PathBuf> {
        self.rust().root.clone()
    }

    pub fn build(mut self: Pin<&mut Self>, engine: &QString) {
        let Some(main) = self.rust().effective_root() else {
            self.message(
                &qs("Nothing to build: open a project with a main .tex file first."),
                true,
            );
            return;
        };
        let engine = Engine::from_name(&engine.to_string()).unwrap_or(Engine::Pdflatex);
        let dir = main.parent().map(Path::to_path_buf).unwrap_or_default();
        let project_dir = self.project_dir().unwrap_or_else(|| dir.clone());
        let job = Job {
            kind: JobKind::Full(BuildRequest {
                engine,
                mode: BuildMode::Full,
                main,
                cwd: dir.clone(),
                out_dir: dir,
                jobname: None,
                extra_args: vec![],
                env: vec![],
            }),
            edits: self.rust().realtime.chooser.edits,
            project_dir,
        };
        self.as_mut().start_job(job);
    }

    /// Rebuilds the preview from the current buffers (debounced by the caller).
    pub fn live_update(self: Pin<&mut Self>, engine: &QString) {
        self.start_live(engine, false);
    }

    /// Updates contents lists and page references after a live update left them behind.
    pub fn settle(self: Pin<&mut Self>, engine: &QString) {
        if self.rust().build.running.is_none() {
            self.start_live(engine, true);
        }
    }

    fn start_live(mut self: Pin<&mut Self>, engine: &QString, settle: bool) {
        let Some(main) = self.rust().effective_root() else {
            return;
        };
        let engine = Engine::from_name(&engine.to_string()).unwrap_or(Engine::Pdflatex);
        let project_dir = self
            .project_dir()
            .or_else(|| main.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let buffers = self
            .rust()
            .docs
            .iter()
            .filter(|d| d.doc.is_dirty())
            .filter_map(|d| Some((d.doc.path()?.to_path_buf(), d.doc.text().to_string())))
            .collect();
        let spec = LiveSpec {
            engine,
            main,
            cache_dir: project_cache_dir(&project_dir),
            buffers,
            use_format: true,
        };
        let job = Job {
            kind: if settle {
                JobKind::Settle(spec)
            } else {
                JobKind::Live(spec)
            },
            edits: self.rust().realtime.chooser.edits,
            project_dir,
        };
        self.as_mut().start_job(job);
    }

    pub fn cancel_build(mut self: Pin<&mut Self>) {
        let mut rust = self.as_mut().rust_mut();
        rust.build.pending = None;
        if let Some(r) = &rust.build.running {
            r.control.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Starts `job`, or queues it behind the running one. A full build always preempts a
    /// running live build; a newer job replaces any queued one.
    pub(crate) fn start_job(mut self: Pin<&mut Self>, job: Job) {
        if self.rust().build.running.is_some() {
            let full = !job.live();
            {
                let mut rust = self.as_mut().rust_mut();
                if let Some(running) = &rust.build.running
                    && running.live
                {
                    running.control.superseded.store(true, Ordering::Relaxed);
                    if full || running.settling {
                        running.control.cancel.store(true, Ordering::Relaxed);
                    }
                }
                // A queued full build is never replaced by a live one.
                if full || rust.build.pending.as_ref().is_none_or(Job::live) {
                    rust.build.pending = Some(job);
                }
            }
            if full {
                self.as_mut().set_building(true);
                self.as_mut().set_build_state(qs("running"));
                self.as_mut().set_build_summary(qs("Building…"));
            }
            return;
        }
        let control = Arc::new(Control::default());
        {
            let mut rust = self.as_mut().rust_mut();
            rust.build.running = Some(Running {
                control: control.clone(),
                live: job.live(),
                settling: matches!(job.kind, JobKind::Settle(_)),
            });
        }
        if job.live() {
            self.as_mut().set_previewing(true);
        } else {
            self.as_mut().set_building(true);
            self.as_mut().set_build_state(qs("running"));
            self.as_mut().set_build_summary(qs("Building…"));
        }

        let qt = self.qt_thread();
        let exact = self.rust().build.exact.clone();
        std::thread::spawn(move || {
            let mut doc = lock(&exact);
            let result = match &job.kind {
                JobKind::Full(req) => {
                    let cache = project_cache_dir(&job.project_dir);
                    let out = runner::run_full(req, &cache.join("full"), &control.cancel);
                    let runs = match &out.pdf {
                        _ if out.cancelled => vec![],
                        Some(_) if doc.adopt_full_build(req.engine, &req.main, &cache, &out) => {
                            doc.runs()
                        }
                        Some(pdf) => whole_pdf(pdf, out.synctex.as_deref(), &cache)
                            .into_iter()
                            .collect(),
                        None => vec![],
                    };
                    JobResult::Full(out, runs)
                }
                JobKind::Live(spec) => JobResult::Live(doc.update(spec, &control, &mut |p| {
                    let (p, dir) = (p.clone(), job.project_dir.clone());
                    let edits = job.edits;
                    let _ = qt.queue(move |obj| obj.apply_live(&dir, &p, edits));
                })),
                JobKind::Settle(spec) => JobResult::Live(doc.settle(spec, &control.cancel)),
            };
            let stale = doc.needs_settling();
            let ready = doc.is_ready();
            drop(doc);
            let _ = qt.queue(move |mut obj| {
                obj.as_mut().set_preview_stale(stale);
                obj.as_mut().set_preview_ready(ready);
                obj.finish_job(job, result);
            });
        });
    }

    fn finish_job(mut self: Pin<&mut Self>, job: Job, result: JobResult) {
        let pending = {
            let mut rust = self.as_mut().rust_mut();
            rust.build.running = None;
            rust.build.pending.take()
        };
        if job.live() {
            self.as_mut().set_previewing(false);
        } else {
            self.as_mut().set_building(false);
            self.as_mut().refresh_git();
        }
        match result {
            JobResult::Full(out, _) if out.cancelled => {
                self.as_mut().set_build_state(qs("idle"));
                self.as_mut().set_build_summary(qs("Build cancelled"));
            }
            JobResult::Full(out, runs) => {
                let failed = !out.exit_ok && out.pdf.is_none();
                self.as_mut().apply_status(
                    &job.project_dir,
                    &Status {
                        live: false,
                        diagnostics: &out.diagnostics,
                        log: &out.log,
                        millis: out.duration.as_millis(),
                        failed,
                        no_pdf: out.pdf.is_none(),
                        spawn_error: out.spawn_error.as_deref(),
                    },
                );
                if !runs.is_empty() {
                    let errors = counts(&out.diagnostics).0;
                    self.as_mut().show_exact(runs, job.edits, errors, true);
                }
                self.as_mut().exact_run_ended(true);
            }
            JobResult::Live(p) if p.cancelled && p.region_passes + p.whole_passes == 0 => {}
            JobResult::Live(p) => {
                self.as_mut().apply_live(&job.project_dir, &p, job.edits);
                if p.whole_passes > 0 && !p.failed {
                    self.as_mut().exact_run_ended(false);
                }
            }
        }
        if let Some(next) = pending {
            self.start_job(next);
        }
    }

    /// Shows the state of a live update, finished or not.
    fn apply_live(mut self: Pin<&mut Self>, project_dir: &Path, p: &Progress, edits: u64) {
        // (an update that found nothing to do leaves the status of the last build alone)
        if p.region_passes + p.whole_passes > 0 || p.spawn_error.is_some() {
            self.as_mut().apply_status(
                project_dir,
                &Status {
                    live: true,
                    diagnostics: &p.diagnostics,
                    log: &p.log,
                    millis: p.duration.as_millis(),
                    failed: p.failed,
                    no_pdf: p.failed,
                    spawn_error: p.spawn_error.as_deref(),
                },
            );
        }
        if !p.runs.is_empty() {
            let errors = counts(&p.diagnostics).0;
            self.as_mut()
                .show_exact(p.runs.clone(), edits, errors, false);
        }
    }

    pub(crate) fn apply_status(mut self: Pin<&mut Self>, project_dir: &Path, s: &Status) {
        if let Some(err) = s.spawn_error {
            self.as_mut().set_build_state(qs("failed"));
            self.as_mut().set_build_summary(qs("Build could not start"));
            self.as_mut().set_build_log(qs(err));
            self.as_mut().set_diagnostics_json(qs("[]"));
            self.as_mut().message(&qs(err), true);
            return;
        }

        let items: Vec<DiagItem> = s
            .diagnostics
            .iter()
            .map(|d| {
                let path = d.file.clone().unwrap_or_default();
                let display = path
                    .strip_prefix(project_dir)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                DiagItem {
                    severity: d.severity,
                    path: path.to_string_lossy().into_owned(),
                    display,
                    line: d.line.unwrap_or(0),
                    message: d.message.clone(),
                }
            })
            .collect();
        let (errors, warnings, _badboxes) = counts(s.diagnostics);
        let state = if errors > 0 || s.failed {
            if s.no_pdf { "failed" } else { "errors" }
        } else if warnings > 0 {
            "warnings"
        } else {
            "ok"
        };
        let mut summary = match state {
            _ if s.millis == 0 => "Preview updated".to_owned(),
            "failed" => format!("Build failed after {}", seconds(s.millis)),
            _ if s.live => format!("Preview updated in {}", seconds(s.millis)),
            _ => format!("Built in {}", seconds(s.millis)),
        };
        for (n, what) in [(errors, "error"), (warnings, "warning")] {
            if n > 0 {
                let plural = if n == 1 { "" } else { "s" };
                summary.push_str(&format!(" · {n} {what}{plural}"));
            }
        }

        self.as_mut().set_diagnostics_json(qs(
            &serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
        ));
        self.as_mut().set_build_log(qs(s.log));
        self.as_mut().set_error_count(errors as i32);
        self.as_mut().set_warning_count(warnings as i32);
        self.as_mut().set_build_millis(s.millis as i32);
        self.as_mut().set_live_build(s.live);
        self.as_mut().set_build_state(qs(state));
        self.as_mut().set_build_summary(qs(&summary));
    }

    /// Exact pages of a text with `edits` edits have arrived. They are shown unless there is
    /// something newer from the real-time engine.
    fn show_exact(
        mut self: Pin<&mut Self>,
        runs: Vec<PageRun>,
        edits: u64,
        errors: usize,
        full: bool,
    ) {
        {
            let mut rust = self.as_mut().rust_mut();
            rust.synctex
                .retain(|file, _| runs.iter().any(|r| r.sheet.synctex.as_ref() == Some(file)));
            rust.build.shown = runs;
            let ready = rust.realtime.doc.ready;
            rust.realtime
                .chooser
                .exact_arrived(edits, errors, full || !ready);
        }
        self.refresh_view();
    }

    /// Passes the pages that should be on screen to the PDF view.
    pub(crate) fn refresh_view(mut self: Pin<&mut Self>) {
        let realtime = {
            let mut rust = self.as_mut().rust_mut();
            let rust = &mut *rust;
            let exact = !rust.build.shown.is_empty();
            let rt = &mut rust.realtime;
            rt.chooser.choose(&rt.doc, exact)
        };
        let items: Vec<RunItem> = if realtime {
            let pages = &self.rust().realtime.doc.pages;
            let mut size = pages
                .iter()
                .flatten()
                .next()
                .map_or((595.0, 842.0), |p| (p.w, p.h));
            pages
                .iter()
                .map(|p| {
                    if let Some(p) = p {
                        size = (p.w, p.h);
                    }
                    RunItem {
                        src: p
                            .as_ref()
                            .map(|p| paths::to_url(&p.pdf))
                            .unwrap_or_default(),
                        first: 0,
                        count: 1,
                        w: size.0,
                        h: size.1,
                    }
                })
                .collect()
        } else {
            self.rust()
                .build
                .shown
                .iter()
                .map(|r| RunItem {
                    src: paths::to_url(&r.sheet.pdf),
                    first: r.first,
                    count: if r.count == ALL_PAGES {
                        -1
                    } else {
                        i64::from(r.count)
                    },
                    w: 0.0,
                    h: 0.0,
                })
                .collect()
        };
        if *self.realtime_shown() != realtime {
            self.as_mut().set_realtime_shown(realtime);
        }
        let json = qs(&serde_json::to_string(&items).unwrap_or_else(|_| "[]".into()));
        if *self.pages_json() == json {
            return;
        }
        let url = items.first().map(|i| i.src.clone()).unwrap_or_default();
        self.as_mut().set_pages_json(json);
        self.as_mut().set_pdf_url(qs(&url));
        let serial = *self.pdf_serial() + 1;
        self.as_mut().set_pdf_serial(serial);
    }

    /// Shows the PDF of the main file if one exists already (e.g. from an earlier build).
    pub(crate) fn show_existing_pdf(mut self: Pin<&mut Self>) {
        self.as_mut().set_preview_ready(false);
        self.as_mut().set_preview_stale(false);
        let main = PathBuf::from(self.main_file().to_string());
        let pdf = main.with_extension("pdf");
        let project = self.project_dir().unwrap_or_default();
        let exact = self.rust().build.exact.clone();
        let adopted = exact.try_lock().ok().and_then(|mut doc| {
            doc.adopt_existing(&main, &project_cache_dir(&project))
                .then(|| doc.runs())
        });
        let runs = if let Some(runs) = adopted {
            self.as_mut().set_preview_ready(true);
            runs
        } else if pdf.is_file() {
            let synctex = main.with_extension("synctex.gz");
            whole_pdf(
                &pdf,
                synctex.is_file().then_some(synctex.as_path()),
                &project_cache_dir(&project),
            )
            .into_iter()
            .collect()
        } else {
            vec![]
        };
        let edits = self.rust().realtime.chooser.edits;
        self.as_mut().show_exact(runs, edits, 0, true);
        self.ensure_realtime();
    }
}
