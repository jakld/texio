//! Builds for the `Workspace` QObject: one job at a time on a worker thread, results queued
//! back to the Qt thread. The live preview (live.rs) uses the same machinery.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Serialize;
use texio_build::live::{LiveSpec, run_live};
use texio_build::log::{Severity, counts};
use texio_build::runner::{self, BuildOutcome, BuildRequest};
use texio_build::{BuildMode, Engine};
use texio_core::paths;

use crate::sync_ops::SyncSource;
use crate::workspace::qobject;

pub enum JobKind {
    Full(BuildRequest),
    Live(LiveSpec),
}

/// A build to run.
pub struct Job {
    pub kind: JobKind,
    /// The project the job belongs to (for display paths and the cache).
    pub project_dir: PathBuf,
}

impl Job {
    fn live(&self) -> bool {
        matches!(self.kind, JobKind::Live(_))
    }
}

/// What a finished job produced.
pub struct JobResult {
    out: BuildOutcome,
    pages: Option<u32>,
}

struct Running {
    cancel: Arc<AtomicBool>,
    live: bool,
}

#[derive(Default)]
pub struct BuildState {
    running: Option<Running>,
    pending: Option<Job>,
    view_serial: i32,
    /// Pages of the last PDF shown from a live build without errors.
    last_good_pages: u32,
}

#[derive(Serialize)]
struct DiagItem {
    severity: Severity,
    path: String,
    display: String,
    line: u32,
    message: String,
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
            project_dir,
        };
        self.as_mut().start_job(job);
    }

    /// Rebuilds the preview from the current buffers (debounced by the caller).
    pub fn live_update(mut self: Pin<&mut Self>, engine: &QString) {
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
        let job = Job {
            kind: JobKind::Live(LiveSpec {
                engine,
                main,
                cache_dir: project_cache_dir(&project_dir),
                buffers,
                use_format: true,
            }),
            project_dir,
        };
        self.as_mut().start_job(job);
    }

    pub fn cancel_build(mut self: Pin<&mut Self>) {
        let mut rust = self.as_mut().rust_mut();
        rust.build.pending = None;
        if let Some(r) = &rust.build.running {
            r.cancel.store(true, Ordering::Relaxed);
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
                    && full
                {
                    running.cancel.store(true, Ordering::Relaxed);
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
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut rust = self.as_mut().rust_mut();
            rust.build.running = Some(Running {
                cancel: cancel.clone(),
                live: job.live(),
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
        std::thread::spawn(move || {
            let result = match &job.kind {
                JobKind::Full(req) => JobResult {
                    out: runner::run_full(
                        req,
                        &project_cache_dir(&job.project_dir).join("full"),
                        &cancel,
                    ),
                    pages: None,
                },
                JobKind::Live(spec) => {
                    let live = run_live(spec, &cancel);
                    JobResult {
                        out: live.build,
                        pages: live.pages,
                    }
                }
            };
            let _ = qt.queue(move |obj| obj.finish_job(job, result));
        });
    }

    fn finish_job(mut self: Pin<&mut Self>, job: Job, result: JobResult) {
        let out = result.out;
        let pending = {
            let mut rust = self.as_mut().rust_mut();
            rust.build.running = None;
            rust.build.pending.take()
        };

        if job.live() {
            self.as_mut().set_previewing(false);
        } else {
            self.as_mut().set_building(false);
        }
        if out.cancelled {
            if !job.live() {
                self.as_mut().set_build_state(qs("idle"));
                self.as_mut().set_build_summary(qs("Build cancelled"));
            }
        } else {
            self.as_mut().apply_outcome(&job, &out, result.pages);
        }
        if let Some(next) = pending {
            self.start_job(next);
        }
    }

    fn apply_outcome(mut self: Pin<&mut Self>, job: &Job, out: &BuildOutcome, pages: Option<u32>) {
        if let Some(err) = &out.spawn_error {
            self.as_mut().set_build_state(qs("failed"));
            self.as_mut().set_build_summary(qs("Build could not start"));
            self.as_mut().set_build_log(qs(err));
            self.as_mut().set_diagnostics_json(qs("[]"));
            self.as_mut().message(&qs(err), true);
            return;
        }

        let items: Vec<DiagItem> = out
            .diagnostics
            .iter()
            .map(|d| {
                let path = d.file.clone().unwrap_or_default();
                let display = path
                    .strip_prefix(&job.project_dir)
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
        let (errors, warnings, _badboxes) = counts(&out.diagnostics);
        let ms = out.duration.as_millis();

        let state = if errors > 0 || (!out.exit_ok && out.pdf.is_none()) {
            if out.pdf.is_some() {
                "errors"
            } else {
                "failed"
            }
        } else if warnings > 0 {
            "warnings"
        } else {
            "ok"
        };
        let mut summary = match state {
            "failed" => format!("Build failed after {}", seconds(ms)),
            _ if job.live() => format!("Preview updated in {}", seconds(ms)),
            _ => format!("Built in {}", seconds(ms)),
        };
        if errors > 0 {
            summary.push_str(&format!(
                " · {errors} error{}",
                if errors == 1 { "" } else { "s" }
            ));
        }
        if warnings > 0 {
            summary.push_str(&format!(
                " · {warnings} warning{}",
                if warnings == 1 { "" } else { "s" }
            ));
        }

        self.as_mut().set_diagnostics_json(qs(
            &serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
        ));
        self.as_mut().set_build_log(qs(&out.log));
        self.as_mut().set_error_count(errors as i32);
        self.as_mut().set_warning_count(warnings as i32);
        self.as_mut().set_build_millis(ms as i32);
        self.as_mut().set_live_build(job.live());
        self.as_mut().set_build_state(qs(state));
        self.as_mut().set_build_summary(qs(&summary));

        // A live build with errors is shown only if it got at least as far as the last good
        // one, so a half-typed command never blanks the preview.
        let show = if job.live() {
            let last = self.rust().build.last_good_pages;
            let pages = pages.unwrap_or(0);
            let ok = errors == 0 || pages >= last;
            if errors == 0 && pages > 0 {
                self.as_mut().rust_mut().build.last_good_pages = pages;
            }
            ok && pages > 0
        } else {
            self.as_mut().rust_mut().build.last_good_pages = 0;
            true
        };
        if show && let Some(pdf) = &out.pdf {
            let sync = out.synctex.as_ref().map(|file| match &job.kind {
                JobKind::Full(req) => SyncSource {
                    file: file.clone(),
                    cwd: req.cwd.clone(),
                    remap: None,
                },
                JobKind::Live(spec) => {
                    let base = spec
                        .main
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_default();
                    SyncSource {
                        file: file.clone(),
                        cwd: base.clone(),
                        remap: Some((spec.cache_dir.join("shadow"), base)),
                    }
                }
            });
            self.as_mut().show_pdf(pdf, &job.project_dir, sync);
        }
    }

    /// Copies `pdf` (and its SyncTeX data) to fresh files in the cache and points the viewer
    /// at them, so the next build can overwrite the originals while they are displayed.
    pub(crate) fn show_pdf(
        mut self: Pin<&mut Self>,
        pdf: &Path,
        project_dir: &Path,
        sync: Option<SyncSource>,
    ) {
        let serial = {
            let mut rust = self.as_mut().rust_mut();
            rust.build.view_serial += 1;
            rust.build.view_serial
        };
        let view_dir = project_cache_dir(project_dir).join("view");
        let _ = std::fs::create_dir_all(&view_dir);
        let target = view_dir.join(format!("{serial}.pdf"));
        if let Err(e) = std::fs::copy(pdf, &target) {
            self.message(&qs(&format!("Could not read {}: {e}", pdf.display())), true);
            return;
        }
        let sync = sync.and_then(|mut s| {
            let copy = view_dir.join(format!("{serial}.synctex.gz"));
            std::fs::copy(&s.file, &copy).ok()?;
            s.file = copy;
            Some(s)
        });
        {
            let mut rust = self.as_mut().rust_mut();
            rust.synctex = sync;
            rust.synctex_parsed = None;
        }
        // Remove copies the viewer no longer needs (ignore failures: they may still be open).
        if let Ok(entries) = std::fs::read_dir(&view_dir) {
            for e in entries.flatten() {
                let old = e
                    .file_name()
                    .to_str()
                    .and_then(|s| s.split('.').next())
                    .and_then(|s| s.parse::<i32>().ok())
                    .is_some_and(|n| n < serial - 2);
                if old {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        self.as_mut().set_pdf_url(qs(&paths::to_url(&target)));
        self.as_mut().set_pdf_serial(serial);
    }

    /// Shows the PDF of the main file if one exists already (e.g. from an earlier build).
    pub(crate) fn show_existing_pdf(mut self: Pin<&mut Self>) {
        let main = self.main_file().to_string();
        if main.is_empty() {
            self.as_mut().set_pdf_url(QString::default());
            return;
        }
        let main = PathBuf::from(main);
        let pdf = main.with_extension("pdf");
        let synctex = main.with_extension("synctex.gz");
        if pdf.is_file() {
            let project = self.project_dir().unwrap_or_default();
            let sync = synctex.is_file().then(|| SyncSource {
                file: synctex,
                cwd: main.parent().map(Path::to_path_buf).unwrap_or_default(),
                remap: None,
            });
            self.as_mut().show_pdf(&pdf, &project, sync);
        } else {
            self.as_mut().set_pdf_url(QString::default());
        }
    }
}
