//! A small reader for SyncTeX files (`.synctex` / `.synctex.gz`), for forward search
//! (source line → PDF position) and inverse search (PDF position → source line).
//!
//! Positions are returned in PDF points (bp) from the top-left corner of the page, the
//! coordinate system of the viewer. SyncTeX stores scaled points; one bp is 65781.76 sp.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const SP_PER_BP: f64 = 65781.76;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `(` … `)` or `h`: a horizontal list, usually one typeset line.
    HBox,
    /// `[` … `]` or `v`.
    VBox,
    /// `x`, `g`, `k`, `$`: a point inside a box.
    Point,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    kind: Kind,
    tag: u32,
    line: u32,
    page: u32,
    h: f64,
    v: f64,
    width: f64,
    height: f64,
    depth: f64,
    /// Index of the enclosing box record, if any.
    parent: Option<usize>,
}

/// A rectangle on a page, in PDF points from the page's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfRect {
    /// 0-based page index.
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Debug, Default)]
pub struct Synctex {
    inputs: HashMap<u32, PathBuf>,
    records: Vec<Record>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read SyncTeX file: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a SyncTeX file")]
    Format,
}

/// Removes `.` and resolves `..` without touching the file system.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().parse::<i64>().ok().map(|v| v as f64)
}

impl Synctex {
    /// Reads `file` (gzip-compressed when it ends in `.gz`). Relative input paths are
    /// resolved against `cwd`, the directory the engine ran in.
    pub fn open(file: &Path, cwd: &Path) -> Result<Self, Error> {
        let bytes = std::fs::read(file)?;
        let text = if file.extension().is_some_and(|e| e == "gz") {
            let mut s = String::new();
            flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s)?;
            s
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Self::parse(&text, cwd)
    }

    pub fn parse(text: &str, cwd: &Path) -> Result<Self, Error> {
        if !text.starts_with("SyncTeX Version:") {
            return Err(Error::Format);
        }
        let mut s = Synctex::default();
        let mut unit = 1.0;
        let mut magnification = 1000.0;
        let mut x_offset = 0.0;
        let mut y_offset = 0.0;
        let mut page = 0u32;
        let mut stack: Vec<usize> = Vec::new();
        let mut in_content = false;

        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Input:") {
                if let Some((tag, path)) = rest.split_once(':')
                    && let Ok(tag) = tag.parse()
                {
                    let p = Path::new(path);
                    let p = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        cwd.join(p)
                    };
                    s.inputs.insert(tag, normalize(&p));
                }
                continue;
            }
            if !in_content {
                if let Some(v) = line.strip_prefix("Unit:") {
                    unit = parse_num(v).unwrap_or(1.0);
                } else if let Some(v) = line.strip_prefix("Magnification:") {
                    magnification = parse_num(v).unwrap_or(1000.0);
                } else if let Some(v) = line.strip_prefix("X Offset:") {
                    x_offset = parse_num(v).unwrap_or(0.0);
                } else if let Some(v) = line.strip_prefix("Y Offset:") {
                    y_offset = parse_num(v).unwrap_or(0.0);
                } else if line.starts_with("Content:") {
                    in_content = true;
                }
                continue;
            }
            if line.starts_with("Postamble:") {
                break;
            }
            let Some(first) = line.chars().next() else {
                continue;
            };
            let body = &line[first.len_utf8()..];
            match first {
                '{' => {
                    page = body.parse::<u32>().unwrap_or(1).saturating_sub(1);
                    stack.clear();
                }
                '}' => stack.clear(),
                ')' | ']' => {
                    stack.pop();
                }
                '(' | '[' | 'h' | 'v' | 'x' | 'g' | 'k' | '$' => {
                    let kind = match first {
                        '(' | 'h' => Kind::HBox,
                        '[' | 'v' => Kind::VBox,
                        _ => Kind::Point,
                    };
                    let Some(rec) = Self::record(body, kind, page, stack.last().copied()) else {
                        continue;
                    };
                    let idx = s.records.len();
                    s.records.push(rec);
                    if first == '(' || first == '[' {
                        stack.push(idx);
                    }
                }
                _ => {}
            }
        }

        // Convert to PDF points.
        let scale = unit * magnification / 1000.0 / SP_PER_BP;
        for r in &mut s.records {
            r.h = r.h * scale + x_offset / SP_PER_BP;
            r.v = r.v * scale + y_offset / SP_PER_BP;
            r.width *= scale;
            r.height *= scale;
            r.depth *= scale;
        }
        Ok(s)
    }

    /// Parses `tag,line[,column]:h,v[:W,H,D]` (the part after the record type).
    fn record(body: &str, kind: Kind, page: u32, parent: Option<usize>) -> Option<Record> {
        let mut parts = body.split(':');
        let mut link = parts.next()?.split(',');
        let tag = link.next()?.parse().ok()?;
        let line = link.next()?.parse().ok()?;
        let mut pos = parts.next()?.split(',');
        let h = parse_num(pos.next()?)?;
        let v = parse_num(pos.next()?)?;
        let (mut width, mut height, mut depth) = (0.0, 0.0, 0.0);
        if let Some(size) = parts.next() {
            let mut it = size.split(',').map(parse_num);
            width = it.next().flatten().unwrap_or(0.0);
            height = it.next().flatten().unwrap_or(0.0);
            depth = it.next().flatten().unwrap_or(0.0);
        }
        Some(Record {
            kind,
            tag,
            line,
            page,
            h,
            v,
            width,
            height,
            depth,
            parent,
        })
    }

    /// Replaces the path prefix `from` with `to` in all inputs (used to map files compiled
    /// from texio's shadow directory back to the project).
    pub fn remap_prefix(&mut self, from: &Path, to: &Path) {
        for p in self.inputs.values_mut() {
            if let Ok(rel) = p.strip_prefix(from) {
                *p = to.join(rel);
            }
        }
    }

    pub fn inputs(&self) -> impl Iterator<Item = &Path> {
        self.inputs.values().map(PathBuf::as_path)
    }

    fn tags_for(&self, file: &Path) -> Vec<u32> {
        let file = normalize(file);
        let canonical = file.canonicalize().ok();
        self.inputs
            .iter()
            .filter(|(_, p)| {
                **p == file
                    || canonical
                        .as_ref()
                        .is_some_and(|c| p.canonicalize().ok().as_ref() == Some(c))
            })
            .map(|(t, _)| *t)
            .collect()
    }

    /// Forward search: where `line` (1-based) of `file` ended up in the PDF. Returns the
    /// typeset lines (horizontal boxes) of the first page that has any, top to bottom.
    /// Falls back to the nearest following, then preceding, source line with output.
    pub fn forward(&self, file: &Path, line: u32) -> Vec<PdfRect> {
        let tags = self.tags_for(file);
        if tags.is_empty() {
            return Vec::new();
        }
        let ours = |r: &&Record| tags.contains(&r.tag);
        let best_line = self
            .records
            .iter()
            .filter(ours)
            .map(|r| r.line)
            .min_by_key(|&l| {
                if l >= line {
                    (0, l - line)
                } else {
                    (1, line - l)
                }
            });
        let Some(target) = best_line else {
            return Vec::new();
        };
        let hits: Vec<usize> = (0..self.records.len())
            .filter(|&i| {
                let r = &self.records[i];
                tags.contains(&r.tag) && r.line == target
            })
            .collect();
        let Some(page) = hits.iter().map(|&i| self.records[i].page).min() else {
            return Vec::new();
        };
        let hits: Vec<usize> = hits
            .into_iter()
            .filter(|&i| self.records[i].page == page)
            .collect();

        // The innermost horizontal box around each hit: one rectangle per typeset line.
        let mut boxes: Vec<usize> = Vec::new();
        for &i in &hits {
            let r = &self.records[i];
            let found = if r.kind == Kind::HBox && r.width > 0.0 {
                Some(i)
            } else {
                self.enclosing_hbox(r)
            };
            if let Some(b) = found
                && !boxes.contains(&b)
            {
                boxes.push(b);
            }
        }
        let mut rects: Vec<PdfRect> = boxes
            .into_iter()
            .map(|i| {
                let b = &self.records[i];
                PdfRect {
                    page,
                    x: b.h,
                    y: b.v - b.height,
                    width: b.width,
                    height: (b.height + b.depth).max(1.0),
                }
            })
            .collect();
        if rects.is_empty() {
            // Only points (e.g. inside a void box): report the first one.
            let r = &self.records[hits[0]];
            rects.push(PdfRect {
                page,
                x: r.h,
                y: r.v - 10.0,
                width: 0.0,
                height: 12.0,
            });
        }
        rects.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        rects
    }

    fn enclosing_hbox(&self, r: &Record) -> Option<usize> {
        let mut p = r.parent;
        while let Some(i) = p {
            let b = &self.records[i];
            if b.kind == Kind::HBox && b.width > 0.0 {
                return Some(i);
            }
            p = b.parent;
        }
        None
    }

    /// Inverse search: the source line typeset at (`x`, `y`) on `page` (0-based, PDF points
    /// from the top-left).
    pub fn inverse(&self, page: u32, x: f64, y: f64) -> Option<SourceLocation> {
        let on_page = || {
            self.records
                .iter()
                .enumerate()
                .filter(move |(_, r)| r.page == page)
        };
        let contains = |r: &Record| {
            x >= r.h - 0.5
                && x <= r.h + r.width + 0.5
                && y >= r.v - r.height - 0.5
                && y <= r.v + r.depth + 0.5
        };
        // The smallest horizontal box containing the point (one typeset line) …
        let line_box = on_page()
            .filter(|(_, r)| r.kind == Kind::HBox && r.width > 0.0 && contains(r))
            .min_by(|(_, a), (_, b)| {
                (a.width * (a.height + a.depth)).total_cmp(&(b.width * (b.height + b.depth)))
            })
            .map(|(i, _)| i);

        // … then the record in it closest to the left of the click: a paragraph line can mix
        // several source lines.
        let candidates: Vec<&Record> = match line_box {
            Some(b) => on_page()
                .filter(|(i, r)| *i == b || self.is_inside(r, b))
                .map(|(_, r)| r)
                .collect(),
            None => on_page().map(|(_, r)| r).collect(),
        };
        let best = candidates.iter().min_by(|a, b| {
            let score = |r: &Record| {
                let dy = if line_box.is_some() {
                    0.0
                } else {
                    (r.v - y).abs()
                };
                // prefer records left of the click (the word that contains it)
                let dx = if r.h <= x { x - r.h } else { (r.h - x) * 4.0 };
                dy * 1000.0 + dx
            };
            score(a).total_cmp(&score(b))
        })?;
        let file = self.inputs.get(&best.tag)?.clone();
        Some(SourceLocation {
            file,
            line: best.line,
        })
    }

    fn is_inside(&self, r: &Record, container: usize) -> bool {
        let mut p = r.parent;
        while let Some(i) = p {
            if i == container {
                return true;
            }
            p = self.records[i].parent;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Synctex {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/synctex/sample.synctex.gz");
        Synctex::open(&file, Path::new("/work/sample-project")).unwrap()
    }

    const ROOT: &str = "/work/sample-project";

    #[test]
    fn reads_inputs_and_normalizes_paths() {
        let s = sample();
        assert!(
            s.inputs()
                .any(|p| p == Path::new(ROOT).join("chapters/math.tex"))
        );
        assert!(s.inputs().any(|p| p == Path::new(ROOT).join("main.tex")));
    }

    /// Reference values from `synctex view -i 4:1:./chapters/math.tex -o main.pdf`:
    /// page 1, h = 117.828, v = 493.331, W = 358.655, H = 10.137.
    #[test]
    fn forward_search_matches_synctex_cli() {
        let s = sample();
        let rects = s.forward(&Path::new(ROOT).join("chapters/math.tex"), 4);
        assert!(!rects.is_empty());
        let r = rects[0];
        assert_eq!(r.page, 0);
        assert!((r.x - 117.828).abs() < 0.01, "{r:?}");
        assert!((r.width - 358.655).abs() < 0.01, "{r:?}");
        // the box spans from v - H down to the baseline v (no depth on this line)
        assert!((r.height - 10.137).abs() < 0.01, "{r:?}");
        assert!((r.y + r.height - 493.331).abs() < 0.01, "{r:?}");
    }

    /// Reference values from `synctex edit -o 1:200:493:main.pdf` → math.tex line 4 and
    /// `synctex edit -o 1:150:200:main.pdf` → main.tex line 12.
    #[test]
    fn inverse_search_matches_synctex_cli() {
        let s = sample();
        let loc = s.inverse(0, 200.0, 493.0).unwrap();
        assert_eq!(loc.file, Path::new(ROOT).join("chapters/math.tex"));
        assert_eq!(loc.line, 4);
        let loc = s.inverse(0, 150.0, 200.0).unwrap();
        assert_eq!(loc.file, Path::new(ROOT).join("main.tex"));
        assert_eq!(loc.line, 12);
    }

    #[test]
    fn remaps_shadow_paths() {
        let mut s = sample();
        s.remap_prefix(Path::new(ROOT), Path::new("/elsewhere"));
        assert!(
            !s.forward(Path::new("/elsewhere/chapters/math.tex"), 4)
                .is_empty()
        );
    }

    #[test]
    fn forward_falls_back_to_next_line_with_output() {
        let s = sample();
        // line 1 of math.tex is the "% !TEX root" comment
        let rects = s.forward(&Path::new(ROOT).join("chapters/math.tex"), 1);
        assert!(!rects.is_empty());
    }

    #[test]
    fn rejects_other_files() {
        assert!(matches!(
            Synctex::parse("hello", Path::new("/")),
            Err(Error::Format)
        ));
    }
}
