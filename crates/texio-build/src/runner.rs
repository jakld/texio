//! Running a TeX build as a child process, with cancellation.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::log::{Diagnostic, parse_log, parse_tectonic_output};
use crate::{BuildMode, Engine};

#[derive(Debug, Clone)]
pub struct BuildRequest {
    pub engine: Engine,
    pub mode: BuildMode,
    /// The root `.tex` file (absolute).
    pub main: PathBuf,
    /// Working directory of the engine (relative paths in the log resolve against it).
    pub cwd: PathBuf,
    pub out_dir: PathBuf,
    /// Job name; defaults to the main file's stem.
    pub jobname: Option<String>,
    /// Extra arguments placed before the file name (e.g. `-fmt=…`).
    pub extra_args: Vec<String>,
    pub env: Vec<(OsString, OsString)>,
}

#[derive(Debug, Clone, Default)]
pub struct BuildOutcome {
    /// The process exited with status 0.
    pub exit_ok: bool,
    /// The PDF written by this run, if any (TeX often writes one despite errors).
    pub pdf: Option<PathBuf>,
    pub synctex: Option<PathBuf>,
    /// The engine's `.log` file, or the console output when there is none.
    pub log: String,
    pub diagnostics: Vec<Diagnostic>,
    pub duration: Duration,
    pub cancelled: bool,
    /// Set when the program could not be started at all.
    pub spawn_error: Option<String>,
}

impl BuildRequest {
    pub fn jobname(&self) -> String {
        self.jobname.clone().unwrap_or_else(|| {
            self.main
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "texput".into())
        })
    }

    /// Program and arguments for this request.
    pub fn command_line(&self) -> (String, Vec<String>) {
        let (program, mut args) = self.engine.command(self.mode, &self.main, &self.out_dir);
        let mut extra = self.extra_args.clone();
        if self.jobname.is_some() && self.engine != Engine::Tectonic {
            extra.push(format!("-jobname={}", self.jobname()));
        }
        let at = args.len().saturating_sub(1);
        args.splice(at..at, extra);
        (program, args)
    }
}

/// Looks up `program` on `PATH` (adding `.exe` on Windows).
pub fn find_program(program: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{program}.exe")
    } else {
        program.to_string()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&exe))
        .find(|p| p.is_file())
}

fn modified_since(path: &Path, since: SystemTime) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t + Duration::from_secs(1) >= since)
}

/// Runs the build. Polls `cancel` and kills the process when it becomes true.
pub fn run(req: &BuildRequest, cancel: &AtomicBool) -> BuildOutcome {
    let (program, args) = req.command_line();
    run_program(req, &program, &args, cancel)
}

/// A full build: the steps latexmk cannot do by itself (PSTricks drawings for `pst-pdf`), then
/// latexmk. `scratch_dir` takes intermediate files of those extra steps.
pub fn run_full(req: &BuildRequest, scratch_dir: &Path, cancel: &AtomicBool) -> BuildOutcome {
    let started = Instant::now();
    let mut pre_failure = None;
    if matches!(req.engine, Engine::Pdflatex | Engine::Lualatex)
        && crate::pstpdf::needs_pictures(req)
        && let Some(failed) = crate::pstpdf::make_pictures(req, scratch_dir, cancel)
    {
        if failed.cancelled {
            return failed;
        }
        pre_failure = Some(failed);
    }
    let mut out = match with_checkpoints(req, scratch_dir) {
        Some(req) => run(&req, cancel),
        None => run(req, cancel),
    };
    if let Some(failed) = pre_failure {
        let reason = failed
            .spawn_error
            .clone()
            .unwrap_or_else(|| "latex, dvips or ps2pdf reported an error".into());
        out.diagnostics.insert(
            0,
            Diagnostic {
                severity: crate::log::Severity::Warning,
                file: Some(req.main.clone()),
                line: None,
                message: format!("PSTricks drawings (pst-pdf) could not be made: {reason}"),
            },
        );
        out.log = format!("{}\n\n{}", failed.log, out.log);
    }
    out.duration = started.elapsed();
    out
}

/// The request with the checkpoint hook loaded, so the live preview can split the PDF into
/// regions (see `exact`). The hook only writes to the log; the PDF is the same.
fn with_checkpoints(req: &BuildRequest, scratch_dir: &Path) -> Option<BuildRequest> {
    if req.engine == Engine::Tectonic {
        return None;
    }
    std::fs::create_dir_all(scratch_dir).ok()?;
    std::fs::write(
        scratch_dir.join(crate::regions::HOOK_FILE),
        crate::regions::HOOK,
    )
    .ok()?;
    let mut req = req.clone();
    req.extra_args.extend([
        "-e".into(),
        crate::engine::LATEXMK_HOOK.into(),
        format!("-jobname={}", req.jobname()),
    ]);
    // (the trailing separator stands for the default search path)
    let mut paths = scratch_dir.as_os_str().to_owned();
    paths.push(if cfg!(windows) { ";" } else { ":" });
    if let Some(old) = std::env::var_os("TEXINPUTS") {
        paths.push(old);
    }
    req.env.push(("TEXINPUTS".into(), paths));
    Some(req)
}

/// Runs `program args` with the request's directories and environment, and collects the
/// results the same way as [`run`].
pub fn run_program(
    req: &BuildRequest,
    program: &str,
    args: &[String],
    cancel: &AtomicBool,
) -> BuildOutcome {
    let started = Instant::now();
    let started_wall = SystemTime::now();
    let _ = std::fs::create_dir_all(&req.out_dir);

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&req.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Never wrap log lines; texio's log parser relies on that. (BibTeX rejects values
        // above 10000 and would then fail inside latexmk.)
        .env("max_print_line", "10000")
        .env("error_line", "254")
        .env("half_error_line", "238");
    for (k, v) in &req.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let hint = if e.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "“{program}” was not found. Install TeX Live or MiKTeX, or choose Tectonic."
                )
            } else {
                format!("Could not start {program}: {e}")
            };
            return BuildOutcome {
                spawn_error: Some(hint),
                duration: started.elapsed(),
                ..Default::default()
            };
        }
    };

    let reader = |stream: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut s) = stream {
                let _ = s.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out_thread = reader(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let err_thread = reader(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );

    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    cancelled = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break None,
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();

    let job = req.jobname();
    let pdf = req.out_dir.join(format!("{job}.pdf"));
    let synctex = req.out_dir.join(format!("{job}.synctex.gz"));
    let log_path = req.out_dir.join(format!("{job}.log"));

    let console = format!("{stdout}{stderr}");
    let (log, diagnostics) = if req.engine == Engine::Tectonic {
        let log = std::fs::read_to_string(&log_path)
            .ok()
            .filter(|_| modified_since(&log_path, started_wall))
            .unwrap_or_else(|| console.clone());
        let mut diags = parse_tectonic_output(&console, &req.cwd);
        if diags.is_empty() {
            diags = parse_log(&log, &req.cwd);
        }
        (log, diags)
    } else {
        match std::fs::read(&log_path) {
            Ok(bytes) if modified_since(&log_path, started_wall) => {
                let log = String::from_utf8_lossy(&bytes).into_owned();
                let diags = parse_log(&log, &req.cwd);
                (log, diags)
            }
            _ => (console.clone(), parse_log(&console, &req.cwd)),
        }
    };

    BuildOutcome {
        exit_ok: status.is_some_and(|s| s.success()),
        pdf: (!cancelled && modified_since(&pdf, started_wall)).then_some(pdf),
        synctex: (!cancelled && modified_since(&synctex, started_wall)).then_some(synctex),
        log,
        diagnostics,
        duration: started.elapsed(),
        cancelled,
        spawn_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Severity;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sample-project")
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let target = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &target);
            } else {
                std::fs::copy(e.path(), target).unwrap();
            }
        }
    }

    #[test]
    fn command_line_inserts_extra_args_before_file() {
        let req = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Live,
            main: PathBuf::from("/p/main.tex"),
            cwd: PathBuf::from("/p"),
            out_dir: PathBuf::from("/o"),
            jobname: Some("job".into()),
            extra_args: vec!["-fmt=pre".into()],
            env: vec![],
        };
        let (prog, args) = req.command_line();
        assert_eq!(prog, "pdflatex");
        assert_eq!(
            &args[args.len() - 3..],
            ["-fmt=pre", "-jobname=job", "/p/main.tex"]
        );
    }

    #[test]
    fn missing_program_reports_hint() {
        let req = BuildRequest {
            engine: Engine::Tectonic,
            mode: BuildMode::Live,
            main: PathBuf::from("/nonexistent/main.tex"),
            cwd: std::env::temp_dir(),
            out_dir: std::env::temp_dir().join("texio-test-missing"),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        // Only meaningful where tectonic is not installed.
        if find_program("tectonic").is_none() {
            let out = run(&req, &AtomicBool::new(false));
            assert!(out.spawn_error.unwrap().contains("not found"));
        }
    }

    fn thesis_fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/thesis-project")
    }

    /// A thesis laid out like a typical school template: preamble in its own file, biblatex
    /// with biber (APA), acronyms and a glossary (`makeglossaries`), PSTricks via `pst-pdf`,
    /// siunitx, listings and `babel[austrian]`. A full build must run every tool the
    /// project's Makefile runs (and make the PSTricks drawings, which the Makefile does not).
    #[test]
    fn full_build_runs_biber_glossaries_and_pst_pdf() {
        if [
            "latexmk",
            "biber",
            "makeglossaries",
            "latex",
            "dvips",
            "ps2pdf",
        ]
        .iter()
        .any(|p| find_program(p).is_none())
        {
            eprintln!("TeX tools missing; skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        copy_dir(&thesis_fixture(), &proj);
        let docs = proj.join("docs");
        let req = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Full,
            main: docs.join("thesis.tex"),
            cwd: docs.clone(),
            out_dir: docs.clone(),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        assert!(crate::pstpdf::needs_pictures(&req));
        let out = run_full(&req, &dir.path().join("scratch"), &AtomicBool::new(false));
        assert!(out.exit_ok, "{}", out.log);
        assert!(out.pdf.is_some());
        for ext in ["bbl", "gls", "acr"] {
            let f = docs.join(format!("thesis.{ext}"));
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            assert!(text.len() > 20, "{ext} was not made: {text:?}");
        }
        assert!(docs.join("thesis-pics.pdf").is_file());
        assert!(!crate::pstpdf::needs_pictures(&req));
        // nothing is left undefined: citations, references, glossary entries, drawings
        for bad in ["undefined", "Please (re)run", "Rerun to get"] {
            assert!(
                !out.log.contains(bad),
                "log contains {bad:?}:\n{}",
                out.log
                    .lines()
                    .filter(|l| l.contains(bad))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        // the project folder keeps no intermediate files of the drawing step
        assert!(!docs.join("thesis.dvi").exists());
    }

    /// Compiles the fixture with pdflatex when it is installed.
    #[test]
    fn compiles_fixture_with_pdflatex() {
        if find_program("pdflatex").is_none() {
            eprintln!("pdflatex not installed; skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        copy_dir(&fixture(), &proj);
        let main = proj.join("main.tex");

        // inject an error in the included chapter
        let chapter = proj.join("chapters/math.tex");
        let text = std::fs::read_to_string(&chapter).unwrap();
        std::fs::write(
            &chapter,
            text.replace("Die Eulersche", "Die \\undefinedmacro Eulersche"),
        )
        .unwrap();

        let req = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Live,
            main: main.clone(),
            cwd: proj.clone(),
            out_dir: dir.path().join("out"),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        let out = run(&req, &AtomicBool::new(false));
        assert!(out.spawn_error.is_none());
        assert!(out.pdf.is_some(), "nonstopmode still writes a PDF");
        assert!(out.synctex.is_some());
        let err = out
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .expect("an error is reported");
        assert_eq!(err.line, Some(4));
        assert!(
            err.file.as_ref().unwrap().ends_with("chapters/math.tex"),
            "{err:?}"
        );
        assert!(err.message.contains("Undefined control sequence"));
        assert!(!out.exit_ok);
    }

    #[test]
    fn cancel_kills_the_process() {
        if find_program("pdflatex").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("loop.tex");
        std::fs::write(&main, "\\def\\x{\\x}\\x").unwrap();
        let req = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Live,
            main,
            cwd: dir.path().to_path_buf(),
            out_dir: dir.path().join("out"),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c2.store(true, Ordering::Relaxed);
        });
        let out = run(&req, &cancel);
        assert!(out.cancelled);
        assert!(out.duration < Duration::from_secs(5));
    }

    /// Times a full build of a real project: `TEXIO_BENCH_MAIN=/path/to/root.tex cargo test
    /// -p texio-build --release bench_full -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_full() {
        let Ok(main) = std::env::var("TEXIO_BENCH_MAIN") else {
            return;
        };
        let main = PathBuf::from(main);
        let dir = main.parent().unwrap().to_path_buf();
        let req = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Full,
            main,
            cwd: dir.clone(),
            out_dir: dir,
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        let scratch = tempfile::tempdir().unwrap();
        let out = run_full(&req, scratch.path(), &AtomicBool::new(false));
        let count = |s: Severity| out.diagnostics.iter().filter(|d| d.severity == s).count();
        eprintln!(
            "full build: ok={} {:?}, errors {}, warnings {}",
            out.exit_ok,
            out.duration,
            count(Severity::Error),
            count(Severity::Warning)
        );
        for d in out
            .diagnostics
            .iter()
            .filter(|d| d.severity != Severity::Badbox)
            .take(15)
        {
            eprintln!("  {:?} {:?}:{:?} {}", d.severity, d.file, d.line, d.message);
        }
    }
}
