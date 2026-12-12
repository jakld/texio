//! Splits the output of the real `xelatex` and compares every page with the whole document.
//! Skipped if TeX or Poppler is not installed.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

use texio_realtime::xdv::Xdv;

fn run(dir: &Path, program: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(
        out.status.success(),
        "{program} {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn installed(program: &str) -> bool {
    Command::new(program).arg("-v").output().is_ok()
}

/// Renders page `n` to a PPM image.
fn pixels(dir: &Path, pdf: &str, n: usize) -> Vec<u8> {
    let n = n.to_string();
    run(dir, "pdftoppm", &["-r", "60", "-f", &n, "-l", &n, pdf])
}

#[test]
fn split_pages_match_the_document() {
    for p in ["xelatex", "xdvipdfmx", "pdftotext", "pdftoppm"] {
        if !installed(p) {
            eprintln!("skipped: {p} is not installed");
            return;
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pages.tex"),
        dir.join("pages.tex"),
    )
    .unwrap();
    for _ in 0..2 {
        run(
            dir,
            "xelatex",
            &["-no-pdf", "-interaction=batchmode", "pages.tex"],
        );
    }
    run(dir, "xdvipdfmx", &["-q", "-o", "full.pdf", "pages.xdv"]);

    let data = std::fs::read(dir.join("pages.xdv")).unwrap();
    let mut xdv = Xdv::default();
    // in pieces, like it comes from the engine
    for end in (0..data.len()).step_by(1000).chain([data.len()]) {
        xdv.update(&data[..end]).unwrap();
    }
    assert!(xdv.is_complete());
    assert!(xdv.page_count() >= 5, "{} pages", xdv.page_count());

    let mut red_pages = 0;
    for i in 0..xdv.page_count() {
        let n = (i + 1).to_string();
        let page = xdv.page(&data, i, |_| None).unwrap();
        std::fs::write(dir.join("one.xdv"), page).unwrap();
        run(dir, "xdvipdfmx", &["-q", "-o", "one.pdf", "one.xdv"]);

        let info = String::from_utf8(run(dir, "pdfinfo", &["one.pdf"])).unwrap();
        assert!(
            info.lines()
                .any(|l| l.starts_with("Pages:") && l.ends_with(" 1")),
            "{info}"
        );
        let text = |pdf, page: &str| {
            let args = ["-layout", "-f", page, "-l", page, pdf, "-"];
            String::from_utf8(run(dir, "pdftotext", &args)).unwrap()
        };
        let expected = text("full.pdf", &n);
        assert!(!expected.trim().is_empty());
        assert_eq!(text("one.pdf", "1"), expected, "text of page {n}");

        // same colours, lines and page size, too
        let (one, full) = (pixels(dir, "one.pdf", 1), pixels(dir, "full.pdf", i + 1));
        assert!(one == full, "page {n} looks different");
        // a PPM header, then RGB triples
        red_pages += usize::from(
            one[15..]
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| p[0] > 200 && p[1] < 120 && p[2] < 120)
                .count()
                > 50,
        );
    }
    assert!(red_pages >= 3, "the red text spans pages: {red_pages}");
}
