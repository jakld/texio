//! Small, allocation-free helpers for scanning LaTeX source.

/// Returns the part of `line` before an unescaped `%`, i.e. the line without its comment.
pub fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut backslashes = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\\' {
            backslashes += 1;
            continue;
        }
        if b == b'%' && backslashes.is_multiple_of(2) {
            return &line[..i];
        }
        backslashes = 0;
    }
    line
}

/// Byte offset of the first `\begin{document}` that is not inside a comment.
pub fn find_begin_document(src: &str) -> Option<usize> {
    const NEEDLE: &str = "\\begin{document}";
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        if let Some(pos) = strip_comment(line).find(NEEDLE) {
            return Some(offset + pos);
        }
        offset += line.len();
    }
    None
}

/// Whether the source declares a document class outside of comments.
pub fn has_documentclass(src: &str) -> bool {
    src.lines()
        .map(strip_comment)
        .any(|l| l.contains("\\documentclass"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_but_not_escaped_percent() {
        assert_eq!(strip_comment("a % b"), "a ");
        assert_eq!(strip_comment(r"50\% off % note"), r"50\% off ");
        assert_eq!(strip_comment(r"line break\\% comment"), r"line break\\");
        assert_eq!(strip_comment("no comment"), "no comment");
    }

    #[test]
    fn finds_begin_document_outside_comments() {
        let src = "\\documentclass{article}\n% \\begin{document}\n\\usepackage{x}\n\\begin{document}\nHi\n";
        let pos = find_begin_document(src).unwrap();
        assert!(src[pos..].starts_with("\\begin{document}\nHi"));
        assert_eq!(find_begin_document("% \\begin{document}"), None);
    }

    #[test]
    fn detects_documentclass() {
        assert!(has_documentclass("\\documentclass[a4paper]{scrartcl}"));
        assert!(!has_documentclass(
            "% \\documentclass{article}\n\\section{A}"
        ));
    }
}
