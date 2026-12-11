//! FFI between the C++ `LatexHighlighter` and the Rust lexer.

use texio_core::highlight::{self, Span};

#[cxx::bridge(namespace = "texio")]
pub mod ffi {
    struct HighlightSpan {
        start: u32,
        len: u32,
        kind: u8,
    }

    extern "Rust" {
        fn highlight_line(line: &str, state: i32, out: &mut Vec<HighlightSpan>) -> i32;
    }

    unsafe extern "C++" {
        include!("texio-app/cpp/latex_highlighter.h");

        /// Registers the native QML types (`import texio.native`).
        #[cxx_name = "registerTexioTypes"]
        fn register_types();
    }
}

fn highlight_line(line: &str, state: i32, out: &mut Vec<ffi::HighlightSpan>) -> i32 {
    let mut spans: Vec<Span> = Vec::new();
    let end = highlight::highlight_line(line, state, &mut spans);
    out.extend(spans.into_iter().map(|s| ffi::HighlightSpan {
        start: s.start,
        len: s.len,
        kind: s.kind as u8,
    }));
    end
}
