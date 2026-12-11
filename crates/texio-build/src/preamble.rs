//! Splitting a root document into preamble and body, and keying the precompiled format.
//!
//! The live preview dumps the preamble into a TeX format once and reuses it for every
//! keystroke until the preamble's hash changes.

use texio_core::latex::find_begin_document;

use crate::Engine;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preamble<'a> {
    /// Everything before `\begin{document}`.
    pub text: &'a str,
    /// `\begin{document}` and everything after it.
    pub body: &'a str,
}

impl<'a> Preamble<'a> {
    /// Splits `src`; `None` when the file has no `\begin{document}` (e.g. a chapter fragment).
    pub fn split(src: &'a str) -> Option<Self> {
        let at = find_begin_document(src)?;
        Some(Self {
            text: &src[..at],
            body: &src[at..],
        })
    }

    /// Cache key for the dumped format: depends on the preamble text and the engine.
    /// Comment-only and whitespace-only edits still change the key; that is intentional,
    /// as comments can carry `%!TEX` directives and rebuilding the format is cheap enough.
    pub fn format_key(&self, engine: Engine) -> String {
        let mut h = blake3::Hasher::new();
        h.update(engine.binary().as_bytes());
        h.update(&[0]);
        h.update(self.text.as_bytes());
        h.finalize().to_hex()[..16].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nHallo\n\\end{document}\n";

    #[test]
    fn splits_at_begin_document() {
        let p = Preamble::split(DOC).unwrap();
        assert!(p.text.ends_with("\\usepackage{amsmath}\n"));
        assert!(p.body.starts_with("\\begin{document}"));
        assert_eq!(format!("{}{}", p.text, p.body), DOC);
        assert!(Preamble::split("\\section{Only a fragment}").is_none());
    }

    #[test]
    fn key_ignores_body_but_tracks_preamble_and_engine() {
        let a = Preamble::split(DOC).unwrap();
        let edited_body = DOC.replace("Hallo", "Hallo Welt");
        let b = Preamble::split(&edited_body).unwrap();
        assert_eq!(
            a.format_key(Engine::Pdflatex),
            b.format_key(Engine::Pdflatex)
        );
        assert_ne!(
            a.format_key(Engine::Pdflatex),
            a.format_key(Engine::Xelatex)
        );

        let edited_preamble = DOC.replace("amsmath", "amssymb");
        let c = Preamble::split(&edited_preamble).unwrap();
        assert_ne!(
            a.format_key(Engine::Pdflatex),
            c.format_key(Engine::Pdflatex)
        );
    }
}
