//! SyncTeX and completion invokables of the `Workspace` QObject.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde::Serialize;
use texio_core::completion::complete;
use texio_synctex::Synctex;

use crate::workspace::qobject;

#[derive(Serialize)]
struct Rect {
    page: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Serialize)]
struct Location {
    path: String,
    line: u32,
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

impl qobject::Workspace {
    /// The SyncTeX data of the displayed run `k`, parsed once per file.
    fn synctex(mut self: Pin<&mut Self>, k: usize) -> Option<&Synctex> {
        let sheet = self.rust().build.shown.get(k)?.sheet.clone();
        let file = sheet.synctex?;
        let main = PathBuf::from(self.main_file().to_string());
        let base = main.parent().map(Path::to_path_buf).unwrap_or_default();
        self.as_mut()
            .rust_mut()
            .get_mut()
            .synctex
            .entry(file.clone())
            .or_insert_with(|| {
                let mut parsed = Synctex::open(&file, &base).ok()?;
                if let Some(shadow) = &sheet.shadow {
                    parsed.remap_prefix(shadow, &base);
                }
                Some(parsed)
            });
        self.rust_mut().get_mut().synctex.get(&file)?.as_ref()
    }

    /// Finds a source line in the displayed pages. The run whose text contains the line knows
    /// where it is; the line numbers in its SyncTeX data may be older than today's text.
    pub fn forward_search(mut self: Pin<&mut Self>, path: &QString, line: i32) -> QString {
        let path = PathBuf::from(path.to_string());
        let line = line.max(1) as u32;
        if *self.realtime_shown() {
            let doc = &self.rust().realtime.doc;
            let rects: Vec<Rect> = doc
                .synctex
                .iter()
                .flat_map(|s| s.forward(&path, line))
                .filter(|r| (r.page as usize) < doc.pages.len())
                .map(|r| Rect {
                    page: r.page,
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: r.height,
                })
                .collect();
            return qs(&serde_json::to_string(&rects).unwrap_or_else(|_| "[]".into()));
        }
        let mut runs: Vec<(u32, usize, u32, u32)> = Vec::new(); // distance, run, offset, line
        let mut offset = 0;
        for (k, r) in self.rust().build.shown.iter().enumerate() {
            if r.lines.is_empty() {
                runs.push((0, k, offset, line));
            } else if let Some((built, distance)) = r.line_built(&path, line) {
                runs.push((distance, k, offset, built));
            }
            offset = offset.saturating_add(r.count);
        }
        runs.sort();
        for (_, k, offset, line) in runs.into_iter().take(3) {
            let (first, count) = {
                let r = &self.rust().build.shown[k];
                (r.first, r.count)
            };
            let Some(sync) = self.as_mut().synctex(k) else {
                continue;
            };
            let rects: Vec<Rect> = sync
                .forward(&path, line)
                .into_iter()
                .filter(|r| r.page >= first && r.page - first < count)
                .map(|r| Rect {
                    page: r.page - first + offset,
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: r.height,
                })
                .collect();
            if !rects.is_empty() {
                return qs(&serde_json::to_string(&rects).unwrap_or_else(|_| "[]".into()));
            }
        }
        qs("[]")
    }

    pub fn inverse_search(mut self: Pin<&mut Self>, page: i32, x: f64, y: f64) -> QString {
        let page = page.max(0) as u32;
        if *self.realtime_shown() {
            let found = self
                .rust()
                .realtime
                .doc
                .synctex
                .as_ref()
                .and_then(|s| s.inverse(page, x, y))
                .filter(|loc| loc.file.is_file());
            return found.map_or_else(QString::default, |loc| {
                let path = loc.file.to_string_lossy().into_owned();
                let location = Location {
                    path,
                    line: loc.line,
                };
                qs(&serde_json::to_string(&location).unwrap_or_default())
            });
        }
        let mut offset = 0u32;
        let found = self.rust().build.shown.iter().position(|r| {
            let here = page - offset < r.count;
            if !here {
                offset += r.count;
            }
            here
        });
        let Some(k) = found else {
            return QString::default();
        };
        let run = self.rust().build.shown[k].clone();
        let Some(sync) = self.as_mut().synctex(k) else {
            return QString::default();
        };
        match sync.inverse(page - offset + run.first, x, y) {
            Some(loc) if Path::new(&loc.file).is_file() => qs(&serde_json::to_string(&Location {
                line: run.line_now(&loc.file, loc.line),
                path: loc.file.to_string_lossy().into_owned(),
            })
            .unwrap_or_default()),
            _ => QString::default(),
        }
    }

    pub fn complete(&self, before: &QString) -> QString {
        match complete(&before.to_string(), &self.rust().index) {
            Some(c) if !c.items.is_empty() => qs(&serde_json::to_string(&c).unwrap_or_default()),
            _ => QString::default(),
        }
    }
}
