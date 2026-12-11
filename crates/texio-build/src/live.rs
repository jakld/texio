//! Live preview builds.
//!
//! Unsaved buffers are written into a *shadow* directory that is searched before the project
//! (`TEXINPUTS=shadow:project:`), so the user's files are never touched. Output goes into a
//! private directory in the cache. The preamble is dumped into a format with mylatexformat
//! once per preamble version, and each live build is a single engine pass, repeated only when
//! the `.aux` file changed (new labels, table of contents).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crate::log::Severity;
use crate::runner::{self, BuildOutcome, BuildRequest};
use crate::{BuildMode, Engine, Preamble};

#[derive(Debug, Clone)]
pub struct LiveSpec {
    pub engine: Engine,
    /// The root `.tex` file as it lives in the project.
    pub main: PathBuf,
    /// Per-project cache directory (holds `shadow/`, `live/` and `fmt/`).
    pub cache_dir: PathBuf,
    /// Unsaved buffers: original absolute path → current text.
    pub buffers: Vec<(PathBuf, String)>,
    /// Use a precompiled preamble when the engine supports it.
    pub use_format: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LiveOutcome {
    pub build: BuildOutcome,
    /// Pages in the produced PDF, read from the log.
    pub pages: Option<u32>,
    /// Engine passes run (2 when the aux file changed).
    pub passes: u32,
    pub format_used: bool,
    /// Time spent dumping the preamble format (only when it had to be rebuilt).
    pub format_time: Option<Duration>,
}

const MAX_MIRROR_DEPTH: usize = 6;

fn path_separator() -> &'static str {
    if cfg!(windows) { ";" } else { ":" }
}

/// `TEXINPUTS` that searches the shadow dir, then the project, then the default path.
fn texinputs(shadow: &Path, base: &Path) -> String {
    let sep = path_separator();
    let mut v = format!("{}{sep}{}{sep}", shadow.display(), base.display());
    if let Ok(existing) = std::env::var("TEXINPUTS")
        && !existing.is_empty()
    {
        v.push_str(&existing);
    }
    v
}

/// Re-creates the project's directory structure in `out` (`\include` writes `.aux` files
/// into subdirectories of the output directory, which TeX does not create itself).
fn mirror_dirs(base: &Path, out: &Path, depth: usize) {
    if depth > MAX_MIRROR_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let target = out.join(&name);
        let _ = std::fs::create_dir_all(&target);
        mirror_dirs(&e.path(), &target, depth + 1);
    }
}

fn newer(a: &Path, b: &Path) -> bool {
    let m = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (m(a), m(b)) {
        (Some(a), Some(b)) => a > b,
        (Some(_), None) => true,
        _ => false,
    }
}

fn hash_file(p: &Path) -> Option<blake3::Hash> {
    std::fs::read(p).ok().map(|b| blake3::hash(&b))
}

/// Reads "Output written on x.pdf (N pages" from a log.
pub fn pages_from_log(log: &str) -> Option<u32> {
    let p = log.rfind("Output written on ")?;
    let rest = &log[p..];
    let open = rest.find('(')?;
    let digits: String = rest[open + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Writes the shadow files and returns the path to compile (the shadow copy of the main file
/// when it is unsaved).
fn prepare_shadow(spec: &LiveSpec, base: &Path, shadow: &Path) -> std::io::Result<PathBuf> {
    // Start from a clean shadow dir so buffers that were saved or closed meanwhile disappear.
    if shadow.exists() {
        std::fs::remove_dir_all(shadow)?;
    }
    std::fs::create_dir_all(shadow)?;
    let mut input = spec.main.clone();
    for (path, text) in &spec.buffers {
        let Ok(rel) = path.strip_prefix(base) else {
            continue; // outside the project: TeX reads the saved version
        };
        let target = shadow.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, text)?;
        if *path == spec.main {
            input = target;
        }
    }
    Ok(input)
}

/// Dumps the preamble of `input` into `fmt_dir/<key>.fmt` unless it exists or failed before.
/// Returns the format path (without extension) when usable.
fn ensure_format(
    spec: &LiveSpec,
    input: &Path,
    base: &Path,
    fmt_dir: &Path,
    env: &[(std::ffi::OsString, std::ffi::OsString)],
    cancel: &AtomicBool,
    took: &mut Option<Duration>,
) -> Option<PathBuf> {
    let text = std::fs::read_to_string(input).ok()?;
    let key = Preamble::split(&text)?.format_key(spec.engine);
    let stem = fmt_dir.join(&key);
    let fmt = stem.with_extension("fmt");
    let failed = stem.with_extension("failed");
    if fmt.is_file() {
        return Some(stem);
    }
    if failed.exists() {
        return None;
    }
    let _ = std::fs::create_dir_all(fmt_dir);
    let started = Instant::now();
    let engine = spec.engine.binary();
    let req = BuildRequest {
        engine: spec.engine,
        mode: BuildMode::Live,
        main: input.to_path_buf(),
        cwd: base.to_path_buf(),
        out_dir: fmt_dir.to_path_buf(),
        jobname: Some(key.clone()),
        extra_args: vec![],
        env: env.to_vec(),
    };
    let args = vec![
        "-ini".to_string(),
        "-interaction=nonstopmode".into(),
        format!("-jobname={key}"),
        format!("-output-directory={}", fmt_dir.display()),
        format!("&{engine}"),
        "mylatexformat.ltx".into(),
        input.display().to_string(),
    ];
    let out = runner::run_program(&req, engine, &args, cancel);
    *took = Some(started.elapsed());
    if out.cancelled {
        return None;
    }
    if out.exit_ok && fmt.is_file() {
        // Keep only the newest few formats.
        if let Ok(entries) = std::fs::read_dir(fmt_dir) {
            let mut fmts: Vec<_> = entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "fmt"))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            fmts.sort();
            for (_, p) in fmts.iter().rev().skip(3) {
                let _ = std::fs::remove_file(p);
            }
        }
        Some(stem)
    } else {
        let _ = std::fs::write(&failed, out.log);
        let _ = std::fs::remove_file(&fmt);
        None
    }
}

/// Runs a live build. Diagnostics that point into the shadow dir are mapped back to the
/// project files.
pub fn run_live(spec: &LiveSpec, cancel: &AtomicBool) -> LiveOutcome {
    let base = spec
        .main
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let shadow = spec.cache_dir.join("shadow");
    let out_dir = spec.cache_dir.join("live");
    let fmt_dir = spec.cache_dir.join("fmt");
    let started = Instant::now();

    let input = match prepare_shadow(spec, &base, &shadow) {
        Ok(p) => p,
        Err(e) => {
            return LiveOutcome {
                build: BuildOutcome {
                    spawn_error: Some(format!("Could not prepare the live preview: {e}")),
                    ..Default::default()
                },
                ..Default::default()
            };
        }
    };
    let _ = std::fs::create_dir_all(&out_dir);
    mirror_dirs(&base, &out_dir, 0);

    let job = spec
        .main
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texput".into());
    // Reuse the bibliography from the last full build.
    let bbl = base.join(format!("{job}.bbl"));
    let live_bbl = out_dir.join(format!("{job}.bbl"));
    if newer(&bbl, &live_bbl) {
        let _ = std::fs::copy(&bbl, &live_bbl);
    }

    let env = vec![("TEXINPUTS".into(), texinputs(&shadow, &base).into())];

    let mut format_time = None;
    let fmt = (spec.use_format && spec.engine.supports_preamble_format())
        .then(|| {
            ensure_format(
                spec,
                &input,
                &base,
                &fmt_dir,
                &env,
                cancel,
                &mut format_time,
            )
        })
        .flatten();

    let mut req = BuildRequest {
        engine: spec.engine,
        mode: BuildMode::Live,
        main: input.clone(),
        cwd: base.clone(),
        out_dir: out_dir.clone(),
        jobname: Some(job.clone()),
        extra_args: fmt
            .as_ref()
            .map(|f| vec![format!("-fmt={}", f.display())])
            .unwrap_or_default(),
        env,
    };
    if spec.engine == Engine::Tectonic {
        // Tectonic has no TEXINPUTS; it searches extra directories given with -Z search-path.
        req.extra_args = vec![
            format!("-Zsearch-path={}", shadow.display()),
            format!("-Zsearch-path={}", base.display()),
        ];
    }

    let aux = out_dir.join(format!("{job}.aux"));
    let mut passes = 0;
    let mut build;
    let mut format_used = fmt.is_some();
    loop {
        let before = hash_file(&aux);
        build = runner::run(&req, cancel);
        passes += 1;
        // A format that loads but then breaks the run (rare) is dropped for this preamble.
        if format_used && !build.exit_ok && build.pdf.is_none() && !build.cancelled {
            if let Some(f) = &fmt {
                let _ = std::fs::remove_file(f.with_extension("fmt"));
                let _ = std::fs::write(f.with_extension("failed"), &build.log);
            }
            req.extra_args.clear();
            format_used = false;
            continue;
        }
        let errors = build
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error);
        if build.cancelled || errors || passes >= 2 || hash_file(&aux) == before {
            break;
        }
    }

    for d in &mut build.diagnostics {
        if let Some(f) = &d.file
            && let Ok(rel) = f.strip_prefix(&shadow)
        {
            d.file = Some(base.join(rel));
        }
    }
    build.duration = started.elapsed();
    LiveOutcome {
        pages: pages_from_log(&build.log),
        build,
        passes,
        format_used,
        format_time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::find_program;

    fn fixture_copy(dir: &Path) -> PathBuf {
        fn copy(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for e in std::fs::read_dir(from).unwrap().flatten() {
                let t = to.join(e.file_name());
                if e.file_type().unwrap().is_dir() {
                    copy(&e.path(), &t);
                } else {
                    std::fs::copy(e.path(), t).unwrap();
                }
            }
        }
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sample-project");
        let proj = dir.join("proj");
        copy(&src, &proj);
        proj
    }

    #[test]
    fn reads_page_count() {
        assert_eq!(
            pages_from_log("Output written on main.pdf (12 pages, 3456 bytes)."),
            Some(12)
        );
        assert_eq!(
            pages_from_log("Output written on a.pdf (1 page, 9 bytes)."),
            Some(1)
        );
        assert_eq!(pages_from_log("No pages of output."), None);
    }

    #[test]
    fn live_build_uses_unsaved_buffers_and_format() {
        if find_program("pdflatex").is_none() || find_program("kpsewhich").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let proj = fixture_copy(dir.path());
        let main = proj.join("main.tex");
        let chapter = proj.join("chapters/math.tex");
        let original = std::fs::read_to_string(&chapter).unwrap();
        let edited = original.replace("Die Eulersche", "Die \\textbf{UNSAVED} Eulersche");

        let spec = LiveSpec {
            engine: Engine::Pdflatex,
            main: main.clone(),
            cache_dir: dir.path().join("cache"),
            buffers: vec![(chapter.clone(), edited)],
            use_format: true,
        };
        let out = run_live(&spec, &AtomicBool::new(false));
        assert!(out.build.spawn_error.is_none());
        let pdf = out.build.pdf.clone().expect("pdf written");
        assert!(pdf.starts_with(dir.path().join("cache/live")));
        assert_eq!(out.pages, Some(1));
        assert!(out.format_used, "format should load: {}", out.build.log);
        // the user's file is untouched and nothing is written into the project
        assert_eq!(std::fs::read_to_string(&chapter).unwrap(), original);
        assert!(!proj.join("main.aux").exists());

        // The aux file did not exist before, so the first build ran twice.
        assert_eq!(out.passes, 2);
        // A second build with the same text needs one pass and reuses the format.
        let again = run_live(&spec, &AtomicBool::new(false));
        assert_eq!(again.passes, 1);
        assert!(again.format_time.is_none());

        // Errors in a shadowed file point at the project file.
        let broken = LiveSpec {
            buffers: vec![(
                chapter.clone(),
                original.replace("Die Eulersche", "Die \\nope Eulersche"),
            )],
            ..spec
        };
        let out = run_live(&broken, &AtomicBool::new(false));
        let err = out
            .build
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .expect("error reported");
        assert_eq!(err.file.as_deref(), Some(chapter.as_path()));
        assert_eq!(err.line, Some(4));
    }
}
