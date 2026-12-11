//! Support for PSTricks drawings through the `pst-pdf` package.
//!
//! pdfLaTeX cannot run PostScript, so `pst-pdf` expects the drawings ready-made in
//! `<jobname>-pics.pdf`. They are produced the way the package's `ps4pdf` script does it:
//! `latex` (pst-pdf then writes only the drawings to the DVI), `dvips`, `ps2pdf`. texio runs
//! these steps before a full pdfLaTeX build whenever the document has drawings and the
//! pictures file is missing or older than a source file. XeLaTeX and the DVI route run
//! PostScript themselves and need none of this.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use texio_core::latex::strip_comment;

use crate::runner::{BuildOutcome, BuildRequest, run_program};

const MAX_DEPTH: usize = 4;

/// Marker of the log line that reports how many snippets `preview` cut out.
const SNIPPETS_TAG: &str = "TEXIO-PST-SNIPPETS";

/// What a scan of the project's `.tex` files found.
#[derive(Debug, Default)]
struct Scan {
    uses_pst_pdf: bool,
    has_drawings: bool,
    newest: Option<SystemTime>,
}

fn scan(dir: &Path, depth: usize, out: &mut Scan) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                scan(&path, depth + 1, out);
            }
            continue;
        }
        if !path.extension().is_some_and(|x| x == "tex") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines().map(strip_comment) {
            if line.contains("\\usepackage") && line.contains("pst-pdf") {
                out.uses_pst_pdf = true;
            }
            if line.contains("\\begin{pspicture}") || line.contains("\\begin{postscript}") {
                out.has_drawings = true;
            }
        }
        if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
            out.newest = Some(out.newest.map_or(m, |n| n.max(m)));
        }
    }
}

/// Path of the pictures file pst-pdf reads for `req`.
pub fn pictures_file(req: &BuildRequest) -> PathBuf {
    req.out_dir.join(format!("{}-pics.pdf", req.jobname()))
}

/// Whether `req` needs its PSTricks drawings (re)made before pdfLaTeX can show them.
pub fn needs_pictures(req: &BuildRequest) -> bool {
    let mut s = Scan::default();
    scan(&req.cwd, 0, &mut s);
    if !(s.uses_pst_pdf && s.has_drawings) {
        return false;
    }
    let pics = std::fs::metadata(pictures_file(req)).and_then(|m| m.modified());
    match (pics, s.newest) {
        (Ok(pics), Some(newest)) => pics < newest,
        _ => true,
    }
}

/// Makes `<jobname>-pics.pdf` with latex → dvips → ps2pdf. Intermediate files go to
/// `work_dir`, so the project's own `.aux` and `.log` are left alone. Returns the outcome of
/// the step that failed, or `None` when the pictures file was written.
pub fn make_pictures(
    req: &BuildRequest,
    work_dir: &Path,
    cancel: &AtomicBool,
) -> Option<BuildOutcome> {
    let job = req.jobname();
    let _ = std::fs::create_dir_all(work_dir);
    let step = BuildRequest {
        out_dir: work_dir.to_path_buf(),
        ..req.clone()
    };
    let dvi = work_dir.join(format!("{job}.dvi"));
    let ps = work_dir.join(format!("{job}-pics.ps"));
    let pdf = pictures_file(req);
    let file = req
        .main
        .strip_prefix(&req.cwd)
        .unwrap_or(&req.main)
        .to_string_lossy()
        .replace('\\', "/");

    // Two adjustments, made from the command line so the project is untouched:
    // - hyperref's dvips driver writes PostScript at the start of the first page, which breaks
    //   the cropping code of `preview` (used by pst-pdf); its hypertex driver writes nothing
    //   dvips acts on.
    // - LaTeX may add a page after the last drawing (e.g. for hyperref's bookmarks file); it is
    //   no drawing and has no crop box, so only the first `snippets - 1` pages are converted.
    let code = format!(
        "\\PassOptionsToPackage{{hypertex}}{{hyperref}}\\AtEndDocument{{\\csname @ifundefined\\endcsname{{pr@snippet}}{{}}{{\\immediate\\write-1{{{SNIPPETS_TAG} \\csname the\\endcsname\\csname pr@snippet\\endcsname}}}}}}\\input{{\"{file}\"}}"
    );
    let latex = run_program(
        &step,
        "latex",
        &[
            "-interaction=nonstopmode".into(),
            "-file-line-error".into(),
            format!("-output-directory={}", work_dir.display()),
            format!("-jobname={job}"),
            code,
        ],
        cancel,
    );
    if latex.spawn_error.is_some() || latex.cancelled || !dvi.is_file() {
        return Some(latex);
    }
    let drawings = latex
        .log
        .lines()
        .find_map(|l| l.strip_prefix(SNIPPETS_TAG)?.trim().parse::<u32>().ok())
        .map(|n| n.saturating_sub(1));
    if drawings == Some(0) {
        return None;
    }
    let mut dvips_args = vec!["-q".to_string()];
    if let Some(n) = drawings {
        dvips_args.push(format!("-l={n}"));
    }
    for (program, args) in [
        (
            "dvips",
            [
                dvips_args.clone(),
                vec![
                    "-o".into(),
                    ps.display().to_string(),
                    dvi.display().to_string(),
                ],
            ]
            .concat(),
        ),
        (
            "ps2pdf",
            vec![
                "-dAutoRotatePages=/None".to_string(),
                ps.display().to_string(),
                pdf.display().to_string(),
            ],
        ),
    ] {
        let out = run_program(&step, program, &args, cancel);
        if out.spawn_error.is_some() || out.cancelled || !out.exit_ok {
            return Some(out);
        }
    }
    None
}
