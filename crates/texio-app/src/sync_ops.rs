//! SyncTeX and completion invokables of the `Workspace` QObject.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde::Serialize;
use texio_core::completion::complete;
use texio_synctex::Synctex;

use crate::workspace::qobject;

/// Where the SyncTeX data of the displayed PDF comes from.
#[derive(Debug, Clone)]
pub struct SyncSource {
    pub file: PathBuf,
    /// Directory the engine ran in (relative input paths resolve against it).
    pub cwd: PathBuf,
    /// Path prefix to replace (live builds compile unsaved files from the shadow dir).
    pub remap: Option<(PathBuf, PathBuf)>,
}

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
    /// Parses the SyncTeX file of the displayed PDF once.
    fn synctex(mut self: Pin<&mut Self>) -> Option<&Synctex> {
        if self.rust().synctex_parsed.is_none() {
            let source = self.rust().synctex.clone()?;
            let mut parsed = Synctex::open(&source.file, &source.cwd).ok()?;
            if let Some((from, to)) = &source.remap {
                parsed.remap_prefix(from, to);
            }
            self.as_mut().rust_mut().synctex_parsed = Some(parsed);
        }
        self.rust_mut().get_mut().synctex_parsed.as_ref()
    }

    pub fn forward_search(self: Pin<&mut Self>, path: &QString, line: i32) -> QString {
        let path = PathBuf::from(path.to_string());
        let Some(sync) = self.synctex() else {
            return qs("[]");
        };
        let rects: Vec<Rect> = sync
            .forward(&path, line.max(1) as u32)
            .into_iter()
            .map(|r| Rect {
                page: r.page,
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
            })
            .collect();
        qs(&serde_json::to_string(&rects).unwrap_or_else(|_| "[]".into()))
    }

    pub fn inverse_search(self: Pin<&mut Self>, page: i32, x: f64, y: f64) -> QString {
        let Some(sync) = self.synctex() else {
            return QString::default();
        };
        match sync.inverse(page.max(0) as u32, x, y) {
            Some(loc) if Path::new(&loc.file).is_file() => qs(&serde_json::to_string(&Location {
                path: loc.file.to_string_lossy().into_owned(),
                line: loc.line,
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
