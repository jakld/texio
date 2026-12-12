//! Packages the engine does not find by itself: stand-ins for packages that only work with
//! pdfTeX, and those in the user's own TeX folder.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Under XeTeX the real ones report an error for every use. The pages are replaced by those
/// of the project's engine anyway, so it is enough that their commands exist.
const STAND_INS: [(&str, &str); 2] = [
    (
        "inputenc.sty",
        r"\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{inputenc}[2025/01/01 texio: XeTeX reads UTF-8]
\DeclareOption*{}
\ProcessOptions\relax
\def\inputencodingname{utf8}
\protected\def\inputencoding#1{}
\newtoks\inpenc@prehook
\newtoks\inpenc@posthook
\providecommand\DeclareInputText[2]{}
\providecommand\DeclareInputMath[2]{}
\endinput
",
    ),
    (
        "breakurl.sty",
        r"\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{breakurl}[2025/01/01 texio: XeTeX breaks links by itself]
\DeclareOption*{}
\ProcessOptions\relax
\RequirePackage{hyperref}
\protected\def\burl{\url}
\protected\def\burlalt#1#2{\href{#2}{\nolinkurl{#1}}}
\let\urlalt\burlalt
\endinput
",
    ),
];

/// Files by name, as an addition to the project's. The stand-ins are written to `dir`.
pub fn collect(dir: &Path) -> io::Result<HashMap<String, PathBuf>> {
    let mut found = HashMap::new();
    if let Some(home) = texmf_home() {
        add(&home.join("tex"), &mut found, 0);
    }
    std::fs::create_dir_all(dir)?;
    for (name, text) in STAND_INS {
        let path = dir.join(name);
        // an unchanged file keeps its time stamp
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text)?;
        }
        found.insert(name.into(), path);
    }
    Ok(found)
}

/// Usually `~/texmf`.
fn texmf_home() -> Option<PathBuf> {
    let out = Command::new("kpsewhich")
        .arg("-var-value=TEXMFHOME")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let home = String::from_utf8(out.stdout).ok()?;
    let home = home.trim();
    (!home.is_empty()).then(|| PathBuf::from(home))
}

fn add(dir: &Path, found: &mut HashMap<String, PathBuf>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth < 12 {
                add(&path, found, depth + 1);
            }
        } else if let Some(name) = path.file_name() {
            let name = name.to_string_lossy().into_owned();
            found.entry(name).or_insert(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_packages_in_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("latex/mine");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("mine.sty"), "").unwrap();
        let mut found = HashMap::new();
        add(dir.path(), &mut found, 0);
        assert_eq!(found["mine.sty"], deep.join("mine.sty"));

        let found = collect(&dir.path().join("stand-ins")).unwrap();
        assert!(found["inputenc.sty"].is_file());
    }
}
