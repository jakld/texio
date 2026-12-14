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
use crate::preamble::{plan_dump, with_hook};
use crate::regions::{self, Checkpoint, LoggedRun, ShadowSpec};
use crate::runner::{self, BuildOutcome, BuildRequest};
use crate::{BuildMode, Engine};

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

impl LiveSpec {
    /// A project file's current text: the editor buffer if it is unsaved, else the file.
    pub fn read(&self, path: &Path) -> Option<String> {
        self.buffers
            .iter()
            .find(|(b, _)| b == path)
            .map(|(_, t)| t.clone())
            .or_else(|| std::fs::read_to_string(path).ok())
    }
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
    /// Checkpoints logged by the run (see `regions`).
    pub logged: LoggedRun,
}

/// How much of the document a pass sets.
pub enum Scope<'a> {
    Whole,
    /// From a checkpoint (`None`: from `\begin{document}`) to the next one. `seeds` holds the
    /// `.aux`, `.bbl`, `.gls` … files of the last run over the whole document.
    Region {
        start: Option<&'a Checkpoint>,
        seeds: &'a Path,
    },
}

const MAX_MIRROR_DEPTH: usize = 6;

fn path_separator() -> &'static str {
    if cfg!(windows) { ";" } else { ":" }
}

/// `TEXINPUTS` that searches the shadow dir, then the project, then the default path.
fn texinputs(shadow: &Path, images: &Path, base: &Path) -> String {
    let sep = path_separator();
    let mut v = format!(
        "{}{sep}{}{sep}{}{sep}",
        shadow.display(),
        images.display(),
        base.display()
    );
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
/// Files of a full build that a live build reads back: cross-references, contents lists, the
/// bibliography (biber/bibtex) and glossaries (makeglossaries). Copying them from the last
/// full build means the first live build already shows resolved references, citations and
/// acronyms instead of “??”.
const SEED_EXTENSIONS: &[&str] = &[
    "aux", "toc", "lof", "lot", "lol", "out", "bbl", "gls", "acr", "glsdefs", "nls", "ind", "loa",
    "thm", "slg", "syg", "brf",
];

///
/// `always` copies older files over newer ones, too: a region run leaves incomplete files.
pub(crate) fn copy_seeds(base: &Path, out_dir: &Path, job: &str, always: bool) {
    for ext in SEED_EXTENSIONS {
        let from = base.join(format!("{job}.{ext}"));
        let to = out_dir.join(format!("{job}.{ext}"));
        if always && !from.is_file() {
            let _ = std::fs::remove_file(&to);
        } else if always || newer(&from, &to) {
            let _ = std::fs::copy(&from, &to);
        }
    }
    // `\include`d files keep their own .aux next to the chapter
    fn sub_aux(dir: &Path, out: &Path, depth: usize, always: bool) {
        if depth > MAX_MIRROR_DEPTH {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                sub_aux(&path, &out.join(&name), depth + 1, always);
            } else if depth > 0
                && path.extension().is_some_and(|x| x == "aux")
                && (always || newer(&path, &out.join(&name)))
            {
                let _ = std::fs::create_dir_all(out);
                let _ = std::fs::copy(&path, out.join(&name));
            }
        }
    }
    sub_aux(base, out_dir, 0, always);
}

/// A live pass that took longer than this is not repeated just because the `.aux` file
/// changed: the next keystroke's build picks the new references up anyway, and long
/// documents would otherwise take twice as long to update.
const RERUN_LIMIT: Duration = Duration::from_secs(2);

fn prepare_shadow(
    spec: &LiveSpec,
    base: &Path,
    shadow: &Path,
    main_text: Option<&str>,
) -> std::io::Result<PathBuf> {
    // Start from a clean shadow dir so buffers that were saved or closed meanwhile disappear.
    if shadow.exists() {
        std::fs::remove_dir_all(shadow)?;
    }
    std::fs::create_dir_all(shadow)?;
    std::fs::write(shadow.join(regions::HOOK_FILE), regions::HOOK)?;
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
    // the main file with the end-of-dump marker
    if let Some(text) = main_text
        && let Ok(rel) = spec.main.strip_prefix(base)
    {
        let target = shadow.join(rel);
        std::fs::write(&target, text)?;
        input = target;
    }
    Ok(input)
}

/// Dumps the preamble of `input` into `fmt_dir/<key>/` unless it exists or failed before.
/// Returns the format path (without extension) when usable.
///
/// The engine writes into a folder of its own: when it is stopped halfway, no half format is
/// left where the next run would take it for a finished one.
#[allow(clippy::too_many_arguments)]
fn ensure_format(
    spec: &LiveSpec,
    key: &str,
    input: &Path,
    base: &Path,
    fmt_dir: &Path,
    env: &[(std::ffi::OsString, std::ffi::OsString)],
    cancel: &AtomicBool,
    took: &mut Option<Duration>,
) -> Option<PathBuf> {
    // The format is made under the document's own job name, in a folder per key: packages
    // that record `\jobname` while loading (pst-pdf's `\jobname-pics.pdf`) then keep the
    // right name inside the format.
    let job = spec
        .main
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texput".into());
    let key_dir = fmt_dir.join(key);
    let stem = key_dir.join(&job);
    let fmt = stem.with_extension("fmt");
    let failed = stem.with_extension("failed");
    if fmt.is_file() {
        return Some(stem);
    }
    if failed.exists() {
        return None;
    }
    let new_dir = key_dir.join("new");
    let _ = std::fs::remove_dir_all(&new_dir);
    let _ = std::fs::create_dir_all(&new_dir);
    let started = Instant::now();
    let engine = spec.engine.binary();
    let req = BuildRequest {
        engine: spec.engine,
        mode: BuildMode::Live,
        main: input.to_path_buf(),
        cwd: base.to_path_buf(),
        out_dir: new_dir.clone(),
        jobname: Some(job.clone()),
        extra_args: vec![],
        env: env.to_vec(),
    };
    let args = vec![
        "-ini".to_string(),
        "-interaction=nonstopmode".into(),
        format!("-jobname={job}"),
        format!("-output-directory={}", new_dir.display()),
        format!("&{engine}"),
        "mylatexformat.ltx".into(),
        input.display().to_string(),
    ];
    let out = runner::run_program(&req, engine, &args, cancel);
    *took = Some(started.elapsed());
    let made = !out.cancelled
        && out.exit_ok
        && std::fs::rename(new_dir.join(format!("{job}.fmt")), &fmt).is_ok();
    let _ = std::fs::remove_dir_all(&new_dir);
    if out.cancelled {
        return None;
    }
    if made {
        // Keep only the newest few formats.
        if let Ok(entries) = std::fs::read_dir(fmt_dir) {
            let mut dirs: Vec<_> = entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            dirs.sort();
            for (_, p) in dirs.iter().rev().skip(3) {
                let _ = std::fs::remove_dir_all(p);
            }
        }
        Some(stem)
    } else {
        let _ = std::fs::write(&failed, out.log);
        None
    }
}

/// Runs a live build. Diagnostics that point into the shadow dir are mapped back to the
/// project files.
pub fn run_live(spec: &LiveSpec, cancel: &AtomicBool) -> LiveOutcome {
    run_scope(spec, &Scope::Whole, cancel)
}

/// Runs a live build of the whole document or of one region.
pub fn run_scope(spec: &LiveSpec, scope: &Scope, cancel: &AtomicBool) -> LiveOutcome {
    let region = matches!(scope, Scope::Region { .. });
    let base = spec
        .main
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let shadow = spec
        .cache_dir
        .join(if region { "rshadow" } else { "shadow" });
    let out_dir = spec.cache_dir.join(if region { "region" } else { "live" });
    let fmt_dir = spec.cache_dir.join("fmt");
    let images = spec.cache_dir.join("img");
    let started = Instant::now();

    let read = |p: &Path| spec.read(p);
    let use_format = spec.use_format && spec.engine.supports_preamble_format();
    let main_text = read(&spec.main).unwrap_or_default();
    let plan = use_format
        .then(|| plan_dump(&main_text, &base, &read))
        .flatten();
    let marked = match &plan {
        Some(p) => p.marked(&main_text),
        None => with_hook(&main_text),
    };

    let prepared = match scope {
        Scope::Whole => prepare_shadow(spec, &base, &shadow, Some(&marked)),
        Scope::Region { start, .. } => regions::write_shadow(
            &ShadowSpec {
                main: &spec.main,
                base: &base,
                main_text: &marked,
                start: *start,
                read: &read,
            },
            &shadow,
        )
        .inspect(|_| {
            // unsaved files that are not part of the text (packages, data)
            for (path, text) in &spec.buffers {
                if let Ok(rel) = path.strip_prefix(&base)
                    && !shadow.join(rel).exists()
                {
                    let target = shadow.join(rel);
                    let _ = target.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(target, text);
                }
            }
        }),
    };
    let input = match prepared {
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
    match scope {
        Scope::Whole => copy_seeds(&base, &out_dir, &job, false),
        Scope::Region { seeds, .. } => copy_seeds(seeds, &out_dir, &job, true),
    }
    crate::proxies::update(&base, &images);

    let env = vec![(
        "TEXINPUTS".into(),
        texinputs(&shadow, &images, &base).into(),
    )];

    let mut format_time = None;
    let mut make_format = || {
        let key = plan.as_ref()?.format_key(&main_text, spec.engine, &read);
        ensure_format(
            spec,
            &key,
            &input,
            &base,
            &fmt_dir,
            &env,
            cancel,
            &mut format_time,
        )
    };
    let mut fmt = make_format();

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
        env: env.clone(),
    };
    if spec.engine == Engine::Tectonic {
        // Tectonic has no TEXINPUTS; it searches extra directories given with -Z search-path.
        req.extra_args = vec![
            format!("-Zsearch-path={}", shadow.display()),
            format!("-Zsearch-path={}", images.display()),
            format!("-Zsearch-path={}", base.display()),
        ];
    }

    let aux = out_dir.join(format!("{job}.aux"));
    let mut passes = 0;
    let mut build;
    let mut format_used = fmt.is_some();
    let mut remade = false;
    let log = out_dir.join(format!("{job}.log"));
    loop {
        let before = hash_file(&aux);
        let _ = std::fs::remove_file(&log);
        build = runner::run(&req, cancel);
        // An engine that cannot load the format stops before it opens its log: the file is
        // damaged or from another version of TeX. It is made again, once.
        if let Some(f) = fmt.clone()
            && format_used
            && !build.cancelled
            && build.spawn_error.is_none()
            && !log.exists()
        {
            let _ = std::fs::remove_file(f.with_extension("fmt"));
            if remade {
                let _ = std::fs::write(f.with_extension("failed"), &build.log);
            }
            remade = true;
            fmt = make_format();
            format_used = fmt.is_some();
            req.extra_args = fmt
                .as_ref()
                .map(|f| vec![format!("-fmt={}", f.display())])
                .unwrap_or_default();
            continue;
        }
        passes += 1;
        // A format that loads but then breaks the run (rare) is dropped for this preamble.
        // (A failed region run says nothing about the format.)
        if format_used && !region && !build.exit_ok && build.pdf.is_none() && !build.cancelled {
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
        if region
            || build.cancelled
            || errors
            || passes >= 2
            || build.duration > RERUN_LIMIT
            || hash_file(&aux) == before
        {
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
        logged: regions::parse_log(&build.log, &spec.main, &[&shadow]),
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
    fn a_format_is_whole_or_made_again() {
        if find_program("pdflatex").is_none() || find_program("kpsewhich").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let spec = LiveSpec {
            engine: Engine::Pdflatex,
            main: fixture_copy(dir.path()).join("main.tex"),
            cache_dir: dir.path().join("cache"),
            buffers: vec![],
            use_format: true,
        };
        let formats = || -> Vec<PathBuf> {
            std::fs::read_dir(dir.path().join("cache/fmt"))
                .into_iter()
                .flatten()
                .flatten()
                .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
                .map(|e| e.path())
                .collect()
        };
        // stopped while the preamble is dumped: nothing is left
        assert!(run_live(&spec, &AtomicBool::new(true)).build.cancelled);
        assert_eq!(formats(), Vec::<PathBuf>::new());

        assert!(run_live(&spec, &AtomicBool::new(false)).format_used);
        let [fmt] = &formats()[..] else {
            panic!("one format: {:?}", formats())
        };
        // a damaged one, as older versions could leave it, is replaced
        let whole = std::fs::read(fmt).unwrap();
        std::fs::write(fmt, &whole[..whole.len() / 3]).unwrap();
        let seeds = dir.path().join("cache/live");
        let scope = Scope::Region {
            start: None,
            seeds: &seeds,
        };
        let out = run_scope(&spec, &scope, &AtomicBool::new(false));
        assert!(out.build.pdf.is_some(), "{}", out.build.log);
        assert!(out.format_used && out.format_time.is_some());
        // (not the same size: it names the folder it was made from)
        assert!(std::fs::metadata(fmt).unwrap().len() > whole.len() as u64 / 2);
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

    fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_tree(&e.path(), &t);
            } else {
                std::fs::copy(e.path(), t).unwrap();
            }
        }
    }

    /// The thesis fixture: preamble in an `\input` file, `\makeglossaries` before
    /// `\begin{document}`, biber, PSTricks. After a full build, a live build must reuse its
    /// bibliography, glossaries and drawings, and still load a precompiled preamble.
    #[test]
    fn live_build_of_thesis_reuses_full_build_and_format() {
        if [
            "latexmk",
            "biber",
            "makeglossaries",
            "latex",
            "dvips",
            "ps2pdf",
            "kpsewhich",
        ]
        .iter()
        .any(|p| find_program(p).is_none())
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        copy_tree(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/thesis-project"),
            &proj,
        );
        let docs = proj.join("docs");
        let main = docs.join("thesis.tex");
        let full = BuildRequest {
            engine: Engine::Pdflatex,
            mode: BuildMode::Full,
            main: main.clone(),
            cwd: docs.clone(),
            out_dir: docs.clone(),
            jobname: None,
            extra_args: vec![],
            env: vec![],
        };
        let built = runner::run_full(&full, &dir.path().join("scratch"), &AtomicBool::new(false));
        assert!(built.exit_ok, "{}", built.log);

        let intro = docs.join("chapters/intro.tex");
        let edited = std::fs::read_to_string(&intro)
            .unwrap()
            .replace("Eine \\gls{api}", "Eine neue \\gls{api}");
        let spec = LiveSpec {
            engine: Engine::Pdflatex,
            main: main.clone(),
            cache_dir: dir.path().join("cache"),
            buffers: vec![(intro.clone(), edited)],
            use_format: true,
        };
        let out = run_live(&spec, &AtomicBool::new(false));
        assert!(out.build.pdf.is_some(), "{}", out.build.log);
        assert!(out.format_used, "format should load: {}", out.build.log);
        // (the full build's .aux also lists glossary files for makeglossaries, which a live
        // pass does not write; that change may cost one extra pass on short documents)
        assert!(out.passes <= 2);
        for bad in ["undefined", "pspicture No."] {
            assert!(
                !out.build.log.contains(bad),
                "live log contains {bad:?}: {}",
                out.build
                    .log
                    .lines()
                    .filter(|l| l.contains(bad))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        let steady = run_live(&spec, &AtomicBool::new(false));
        assert_eq!(steady.passes, 1);
        assert!(steady.format_used && steady.format_time.is_none());
        // the shadow main file carries the end-of-dump marker, the project file does not
        let shadow_main =
            std::fs::read_to_string(dir.path().join("cache/shadow/thesis.tex")).unwrap();
        assert!(shadow_main.contains("\\input{texio-hook.tex}\\input{glossary.tex}"));
        assert!(shadow_main.contains(crate::preamble::END_OF_DUMP));
        assert!(
            !std::fs::read_to_string(&main)
                .unwrap()
                .contains("endofdump")
        );

        // editing the \input preamble file rebuilds the format
        let preamble = docs.join("preambel.tex");
        let changed = std::fs::read_to_string(&preamble).unwrap() + "\\usepackage{xcolor}\n";
        let spec2 = LiveSpec {
            buffers: vec![(preamble, changed)],
            ..spec.clone()
        };
        let again = run_live(&spec2, &AtomicBool::new(false));
        assert!(again.format_time.is_some(), "a new format was made");
        assert!(again.format_used);
    }

    /// Times live builds of a real project: `TEXIO_BENCH_MAIN=/path/to/root.tex cargo test
    /// -p texio-build --release bench_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_live() {
        let Ok(main) = std::env::var("TEXIO_BENCH_MAIN") else {
            return;
        };
        let main = PathBuf::from(main);
        let cache = tempfile::tempdir().unwrap();
        let cache_dir = std::env::var_os("TEXIO_BENCH_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| cache.path().to_path_buf());
        let spec = LiveSpec {
            engine: Engine::Pdflatex,
            main: main.clone(),
            cache_dir,
            buffers: vec![],
            use_format: true,
        };
        for round in 0..3 {
            let out = run_live(&spec, &AtomicBool::new(false));
            eprintln!(
                "round {round}: {:?} total, format {:?} (used {}), passes {}, pages {:?}, errors {}",
                out.build.duration,
                out.format_time,
                out.format_used,
                out.passes,
                out.pages,
                out.build
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count()
            );
        }
    }
}
