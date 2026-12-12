//! Runs the real engine. Needs `scripts/build-engine.sh` and a TeX distribution:
//!
//! ```sh
//! cargo test -p texio-realtime --test engine -- --ignored --nocapture
//! ```
#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use texio_realtime::{Event, Options, PageOut, Session, find_engine};

const LIMIT: Duration = Duration::from_millis(500);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn engine() -> PathBuf {
    find_engine().unwrap_or_else(|| repository().join("target/engine/texpresso-xetex"))
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

fn run(dir: &Path, program: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(program).args(args).current_dir(dir).output();
    out.unwrap_or_else(|e| panic!("{program}: {e}")).stdout
}

fn text(page: &PageOut) -> String {
    let path = page.pdf_path.to_str().unwrap();
    String::from_utf8(run(Path::new("/"), "pdftotext", &["-layout", path, "-"])).unwrap()
}

struct Preview {
    session: Session,
    events: Receiver<Event>,
    pages: BTreeMap<usize, PageOut>,
    count: usize,
    log: String,
    finished: bool,
}

impl Preview {
    fn start(dir: &Path, main: &str, seeds: Option<&Path>, cache: &Path) -> Self {
        let (session, events) = Session::with_options(Options {
            main: Path::new(main),
            project_dir: dir,
            seed_dir: seeds,
            cache_dir: cache,
            engine: Some(&engine()),
            image_redirect: None,
        })
        .unwrap();
        Preview {
            session,
            events,
            pages: BTreeMap::new(),
            count: 0,
            log: String::new(),
            finished: false,
        }
    }

    /// Follows the events until `done`; returns how long that took.
    fn until(&mut self, what: &str, mut done: impl FnMut(&Self, &[PageOut]) -> bool) -> Duration {
        let start = Instant::now();
        // It may have happened while something else was waited for.
        if done(self, &[]) {
            return start.elapsed();
        }
        loop {
            let event = self
                .events
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|e| panic!("waiting for {what}: {e}"));
            let mut new = Vec::new();
            match event {
                Event::PagesChanged(pages) => {
                    for p in &pages {
                        self.pages.insert(p.index, p.clone());
                    }
                    new = pages;
                }
                Event::PageCount(n) => {
                    self.count = n;
                    self.pages.retain(|i, _| *i < n);
                }
                Event::Log(log) => self.log = log,
                Event::Finished { complete } => {
                    assert!(complete, "the engine crashed");
                    self.finished = true;
                }
                Event::Fatal(e) => panic!("{e}"),
            }
            if done(self, &new) {
                return start.elapsed();
            }
        }
    }

    fn edit(&mut self, path: &Path, text: &str) {
        self.finished = false;
        self.session.update_buffer(path, text);
    }

    fn settle(&mut self) -> Duration {
        self.until("the end", |p, _| p.finished && p.pages.len() == p.count)
    }

    fn until_text(&mut self, needle: &str) -> Duration {
        self.until(needle, |_, new| {
            new.iter().any(|page| text(page).contains(needle))
        })
    }

    fn page_with(&self, needle: &str) -> usize {
        *self
            .pages
            .iter()
            .find(|(_, p)| text(p).contains(needle))
            .unwrap_or_else(|| panic!("no page with {needle:?}"))
            .0
    }
}

#[test]
#[ignore = "needs the engine and a TeX distribution"]
fn thesis_edit_arrives_in_time() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    copy(
        &repository().join("tests/fixtures/thesis-project/docs"),
        &dir,
    );
    let before: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    let mut p = Preview::start(&dir, "thesis.tex", None, &tmp.path().join("cache"));
    println!("first run: {:?}", p.settle());
    assert!(p.count >= 3, "{} pages", p.count);
    assert!(p.log.contains("Output written on"), "{}", p.log);
    let page = p.page_with("Siehe Kapitel");
    p.session.set_visible(page..page + 1);
    let untouched = p.pages[&0].clone();
    let first = p.pages[&page].clone();

    let path = dir.join("chapters/intro.tex");
    let original = std::fs::read_to_string(&path).unwrap();
    let mut times = Vec::new();
    for i in 0..8 {
        let word = format!("Änderung{i}");
        let edited = original.replace("Siehe", &format!("{word}. Siehe"));
        // about the speed of typing
        std::thread::sleep(Duration::from_millis(250));
        p.edit(&path, &edited);
        times.push(p.until_text(&word));
    }
    println!("edits: {times:?}");
    p.settle();
    assert_eq!(p.pages[&0], untouched);
    assert!(times.iter().all(|t| *t < LIMIT), "{times:?}");

    // back to the original: the page is known already
    p.edit(&path, &original);
    let back = p.until("the original", |p, _| {
        p.finished && p.pages[&page].hash == first.hash
    });
    println!("undo, whole document: {back:?}");

    let synctex = p.session.synctex().unwrap();
    assert!(synctex.starts_with("SyncTeX Version"));
    assert!(synctex.contains("chapters/intro.tex"));

    // nothing was written to the project
    let after: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(before.len(), after.len());
}

/// Every page is what `xelatex` makes of the same files: the same packages, fonts, colours and
/// images are found. `TEXIO_RT_DOCUMENT` compares another project: the path of its root
/// document. The project is copied first.
#[test]
#[ignore = "needs the engine and a TeX distribution"]
fn pages_are_those_of_xelatex() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    let source = std::env::var_os("TEXIO_RT_DOCUMENT").map_or_else(
        || repository().join("tests/fixtures/thesis-project/docs/thesis.tex"),
        PathBuf::from,
    );
    copy(source.parent().unwrap(), &dir);
    let main = source.file_name().unwrap().to_str().unwrap();
    let job = source.file_stem().unwrap().to_str().unwrap();

    // The references of the first run are the seeds of both.
    let xelatex = ["-no-pdf", "-interaction=batchmode", main];
    run(&dir, "xelatex", &xelatex);
    let seeds = tmp.path().join("seeds");
    copy(&dir, &seeds);
    let mut p = Preview::start(&dir, main, Some(&seeds), &tmp.path().join("cache"));
    p.settle();
    run(&dir, "xelatex", &xelatex);
    let xdv = format!("{job}.xdv");
    run(&dir, "xdvipdfmx", &["-q", "-o", "full.pdf", &xdv]);

    let full = dir.join("full.pdf");
    let full = full.to_str().unwrap();
    let info = String::from_utf8(run(&dir, "pdfinfo", &[full])).unwrap();
    let count = info.lines().find_map(|l| l.strip_prefix("Pages:"));
    assert_eq!(count.map(str::trim), Some(p.count.to_string().as_str()));
    let mut different = Vec::new();
    for (i, page) in &p.pages {
        let n = (i + 1).to_string();
        let expected = run(
            &dir,
            "pdftotext",
            &["-layout", "-f", &n, "-l", &n, full, "-"],
        );
        let same_text = text(page).as_bytes() == expected;
        let path = page.pdf_path.to_str().unwrap();
        let one = run(&dir, "pdftoppm", &["-r", "60", path]);
        let all = run(&dir, "pdftoppm", &["-r", "60", "-f", &n, "-l", &n, full]);
        // The position of a letter may be rounded the other way.
        let pixels = one.iter().zip(&all).filter(|(a, b)| a != b).count() / 3;
        let same_look = !one.is_empty() && one.len() == all.len() && pixels < 50;
        if !same_text || !same_look {
            different.push((i + 1, same_text, same_look));
        }
    }
    println!("{} pages compared", p.count);
    assert!(
        different.is_empty(),
        "(page, same text, same look): {different:?}"
    );
}

/// A half-written loop does not end the preview: the next edit stops it.
#[test]
#[ignore = "needs the engine and a TeX distribution"]
fn endless_document() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    std::fs::create_dir(&dir).unwrap();
    let main = dir.join("main.tex");
    let good = "\\documentclass{article}\\begin{document}\n\nHello.\n\n\\end{document}\n";
    std::fs::write(&main, good).unwrap();
    let mut p = Preview::start(&dir, "main.tex", None, &tmp.path().join("cache"));
    p.settle();
    for endless in [
        "\\loop\\message{again}\\iftrue\\repeat",
        "\\loop\\iftrue\\repeat",
    ] {
        p.edit(&main, &good.replace("Hello", endless));
        std::thread::sleep(Duration::from_secs(1));
        assert!(
            p.events
                .try_iter()
                .all(|e| !matches!(e, Event::Finished { .. }))
        );
        p.edit(&main, &good.replace("Hello", "Goodbye"));
        println!("repaired after {:?}", p.until_text("Goodbye"));
        p.settle();
        p.edit(&main, good);
        p.settle();
    }
}

/// Engines that run in `dir`.
#[cfg(target_os = "linux")]
fn engines_in(dir: &Path) -> usize {
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter(|p| std::fs::read_link(p.path().join("cwd")).is_ok_and(|cwd| cwd == dir))
        .filter(|p| {
            std::fs::read(p.path().join("cmdline"))
                .is_ok_and(|c| c.windows(8).any(|w| w == b"-texlive"))
        })
        .count()
}

/// If the program is killed, the engine and its snapshots end, too.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs the engine and a TeX distribution"]
fn no_engine_is_left_behind() {
    const DIR: &str = "TEXIO_RT_TEST_ABANDON";
    if let Some(dir) = std::env::var_os(DIR) {
        // This is the program that is killed below.
        let dir = PathBuf::from(dir);
        let mut p = Preview::start(&dir.join("docs"), "thesis.tex", None, &dir.join("cache"));
        p.settle();
        let intro = dir.join("docs/chapters/intro.tex");
        // an endless run, so there is a busy process, too
        let text = std::fs::read_to_string(&intro).unwrap();
        p.edit(&intro, &(text + "\n\\loop\\message{again}\\iftrue\\repeat"));
        std::thread::sleep(Duration::from_secs(1));
        std::fs::write(dir.join("ready"), "").unwrap();
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap().join("docs");
    copy(
        &repository().join("tests/fixtures/thesis-project/docs"),
        &dir,
    );
    let mut program = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "no_engine_is_left_behind"])
        .env(DIR, dir.parent().unwrap())
        .spawn()
        .unwrap();
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait("no preview", &|| tmp.path().join("ready").exists());
    println!("{} engines", engines_in(&dir));
    assert!(engines_in(&dir) >= 3);
    program.kill().unwrap();
    program.wait().unwrap();
    wait("engines are left", &|| engines_in(&dir) == 0);
}
