//! Parsing TeX logs into diagnostics.
//!
//! texio runs engines with `-file-line-error` and an effectively unlimited `max_print_line`,
//! so errors carry `file:line:` prefixes and file names are never wrapped. Warnings that only
//! say "on input line N" are attributed to the file on top of the `(file … )` stack.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    /// Overfull / underfull boxes.
    Badbox,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
    pub message: String,
}

const FILE_EXTENSIONS: &[&str] = &[
    "tex", "sty", "cls", "cfg", "def", "fd", "clo", "ldf", "bbl", "aux", "toc", "out", "ltx",
    "dict", "lbx", "bbx", "cbx", "dbx", "tikz", "pgf", "code", "lua", "map", "enc", "pfb", "tfm",
    "otf", "ttf", "png", "pdf", "jpg", "jpeg", "eps", "mkii", "mkiv", "nav", "snm", "lof", "lot",
    "ind", "gls", "acn", "ist",
];

/// Parses a TeX log. Relative file names are resolved against `base` (the directory the
/// engine ran in).
pub fn parse_log(log: &str, base: &Path) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    let mut stack: Vec<PathBuf> = Vec::new();
    let lines: Vec<&str> = log.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];

        // `file:line: message` (from -file-line-error)
        if let Some((file, lineno, msg)) = file_line_error(line) {
            let mut message = msg.trim().to_string();
            // The context lines ("l.12 \foo") follow; add the offending source line.
            if let Some(ctx) = lines[i + 1..]
                .iter()
                .take(8)
                .find(|l| l.starts_with("l.") && l[2..].starts_with(|c: char| c.is_ascii_digit()))
            {
                let snippet = ctx.split_once(' ').map_or("", |(_, s)| s.trim());
                if !snippet.is_empty() && !message.contains(snippet) {
                    message = format!("{message} — {snippet}");
                }
            }
            push_unique(
                &mut out,
                Diagnostic {
                    severity: Severity::Error,
                    file: Some(resolve(base, file)),
                    line: Some(lineno),
                    message,
                },
            );
            i += 1;
            continue;
        }

        // `! Message` (errors without file:line, e.g. fatal or emergency stop)
        if let Some(msg) = line.strip_prefix("! ") {
            let lineno = lines[i + 1..]
                .iter()
                .take(12)
                .find_map(|l| l.strip_prefix("l.").and_then(leading_number));
            push_unique(
                &mut out,
                Diagnostic {
                    severity: Severity::Error,
                    file: current_file(&stack),
                    line: lineno,
                    message: msg.trim().to_string(),
                },
            );
            i += 1;
            continue;
        }

        // LaTeX / package / class warnings, possibly continued on following lines.
        if let Some(start) = warning_start(line) {
            let mut message = line[start..].trim().to_string();
            let mut j = i + 1;
            while j < lines.len() {
                let next = lines[j];
                let cont = next.trim_start();
                // Package continuation lines look like "(hyperref)      text".
                if next.starts_with('(') && next.contains(')') && !looks_like_file_open(next) {
                    let text = cont.split_once(')').map_or("", |(_, t)| t).trim();
                    message.push(' ');
                    message.push_str(text);
                    j += 1;
                } else if !next.is_empty() && next.starts_with(' ') && !message.ends_with('.') {
                    message.push(' ');
                    message.push_str(cont);
                    j += 1;
                } else {
                    break;
                }
            }
            let lineno = input_line(&message);
            if let Some(p) = message.find(" on input line ") {
                message.truncate(p);
            }
            push_unique(
                &mut out,
                Diagnostic {
                    severity: Severity::Warning,
                    file: current_file(&stack),
                    line: lineno,
                    message: clean_warning(&message),
                },
            );
            i = j;
            continue;
        }

        // Overfull / Underfull boxes
        if line.starts_with("Overfull \\") || line.starts_with("Underfull \\") {
            let lineno = line
                .find("at lines ")
                .and_then(|p| leading_number(&line[p + 9..]))
                .or_else(|| {
                    line.find("at line ")
                        .and_then(|p| leading_number(&line[p + 8..]))
                });
            let message = line.split(" in paragraph").next().unwrap_or(line);
            let message = message.split(" detected at").next().unwrap_or(message);
            push_unique(
                &mut out,
                Diagnostic {
                    severity: Severity::Badbox,
                    file: current_file(&stack),
                    line: lineno,
                    message: message.trim().to_string(),
                },
            );
            i += 1;
            continue;
        }

        track_files(line, base, &mut stack);
        i += 1;
    }
    out
}

/// Parses Tectonic's console output (`error: file:line: msg` / `warning: …`).
pub fn parse_tectonic_output(output: &str, base: &Path) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for line in output.lines() {
        let (severity, rest) = if let Some(r) = line.strip_prefix("error: ") {
            (Severity::Error, r)
        } else if let Some(r) = line.strip_prefix("warning: ") {
            let sev = if r.contains("Overfull") || r.contains("Underfull") {
                Severity::Badbox
            } else {
                Severity::Warning
            };
            (sev, r)
        } else {
            continue;
        };
        let diag = match file_line_error(rest) {
            Some((file, lineno, msg)) => Diagnostic {
                severity,
                file: Some(resolve(base, file)),
                line: Some(lineno),
                message: msg.trim().to_string(),
            },
            None => Diagnostic {
                severity,
                file: None,
                line: None,
                message: rest.trim().to_string(),
            },
        };
        push_unique(&mut out, diag);
    }
    out
}

fn push_unique(out: &mut Vec<Diagnostic>, d: Diagnostic) {
    if !out.contains(&d) {
        out.push(d);
    }
}

fn resolve(base: &Path, file: &str) -> PathBuf {
    let p = Path::new(file);
    let p = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p.strip_prefix("./").unwrap_or(p))
    };
    texio_core::paths::canonical(&p)
}

fn leading_number(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Matches `path/to/file.ext:123: message`.
fn file_line_error(line: &str) -> Option<(&str, u32, &str)> {
    // Search for ":<digits>: " after something that looks like a file name.
    let mut search = 0;
    while let Some(pos) = line[search..].find(':') {
        let colon = search + pos;
        let after = &line[colon + 1..];
        let digits = after.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && after[digits..].starts_with(": ") {
            let file = &line[..colon];
            let looks_like_file = Path::new(file)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| FILE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
            if looks_like_file && !file.contains("Warning") {
                let lineno = after[..digits].parse().ok()?;
                return Some((file, lineno, &after[digits + 2..]));
            }
        }
        search = colon + 1;
    }
    None
}

fn warning_start(line: &str) -> Option<usize> {
    for marker in ["LaTeX Warning:", "LaTeX Font Warning:"] {
        if let Some(p) = line.find(marker) {
            return Some(p);
        }
    }
    // "Package foo Warning:" / "Class foo Warning:"
    for prefix in ["Package ", "Class "] {
        if let Some(rest) = line.strip_prefix(prefix)
            && let Some(p) = rest.find(" Warning:")
            && !rest[..p].contains(' ')
        {
            return Some(0);
        }
    }
    None
}

fn clean_warning(message: &str) -> String {
    let m = message
        .trim_start_matches("LaTeX Warning: ")
        .trim_start_matches("LaTeX Font Warning: ");
    let m = m.split_whitespace().collect::<Vec<_>>().join(" ");
    let m = m.trim_end_matches('.');
    m.replace('`', "‘").replace('\'', "’")
}

fn input_line(message: &str) -> Option<u32> {
    let p = message.find("input line ")?;
    leading_number(&message[p + 11..])
}

fn looks_like_file_open(line: &str) -> bool {
    file_token(line.trim_start().strip_prefix('(').unwrap_or("")).is_some()
}

/// Returns the file name at the start of `s` if it looks like one.
fn file_token(s: &str) -> Option<&str> {
    let end = s
        .find(|c: char| {
            c.is_whitespace() || c == '(' || c == ')' || c == '[' || c == '{' || c == '<'
        })
        .unwrap_or(s.len());
    let tok = &s[..end];
    if tok.is_empty() {
        return None;
    }
    let ext_ok = Path::new(tok)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| FILE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
    let path_like = tok.starts_with("./")
        || tok.starts_with('/')
        || tok.starts_with("../")
        || tok.as_bytes().get(1) == Some(&b':');
    (ext_ok || (path_like && tok.contains('.'))).then_some(tok)
}

/// Updates the open-file stack from `(file` and `)` occurrences in a log line.
fn track_files(line: &str, base: &Path, stack: &mut Vec<PathBuf>) {
    let mut rest = line;
    while let Some(pos) = rest.find(['(', ')']) {
        let c = rest.as_bytes()[pos];
        rest = &rest[pos + 1..];
        if c == b'(' {
            match file_token(rest) {
                Some(tok) => {
                    stack.push(resolve_lexically(base, tok));
                    rest = &rest[tok.len()..];
                }
                // Parentheses in text still balance a later ')'.
                None => stack.push(PathBuf::new()),
            }
        } else {
            stack.pop();
        }
    }
}

/// Innermost real file on the stack (skipping entries pushed for plain parentheses).
fn current_file(stack: &[PathBuf]) -> Option<PathBuf> {
    stack
        .iter()
        .rev()
        .find(|p| !p.as_os_str().is_empty())
        .cloned()
}

fn resolve_lexically(base: &Path, tok: &str) -> PathBuf {
    let p = Path::new(tok);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p.strip_prefix("./").unwrap_or(p))
    }
}

/// Counts per severity.
pub fn counts(diags: &[Diagnostic]) -> (usize, usize, usize) {
    diags
        .iter()
        .fold((0, 0, 0), |(e, w, b), d| match d.severity {
            Severity::Error => (e + 1, w, b),
            Severity::Warning => (e, w + 1, b),
            Severity::Badbox => (e, w, b + 1),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r"This is pdfTeX, Version 3.141592653-2.6-1.40.26 (TeX Live 2024/Debian) (preloaded format=pdflatex)
(./main.tex
LaTeX2e <2023-11-01> patch level 1
(/usr/share/texlive/texmf-dist/tex/latex/base/article.cls
Document Class: article 2023/05/17 v1.4n Standard LaTeX document class
(/usr/share/texlive/texmf-dist/tex/latex/base/size11.clo))
(./chapters/math.tex
./chapters/math.tex:4: Undefined control sequence.
l.4 Die Eulersche \foo
                      Identität
LaTeX Warning: Reference `sec:missing' on page 1 undefined on input line 7.

Overfull \hbox (12.0pt too wide) in paragraph at lines 9--10
[]\OT1/cmr/m/n/10.95 Long text
)
Package hyperref Warning: Token not allowed in a PDF string (Unicode):
(hyperref)                removing `math shift' on input line 20.

LaTeX Warning: There were undefined references.

)
";

    #[test]
    fn parses_errors_warnings_and_badboxes() {
        let base = Path::new("/proj");
        let d = parse_log(LOG, base);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(
            d[0].file.as_deref(),
            Some(Path::new("/proj/chapters/math.tex"))
        );
        assert_eq!(d[0].line, Some(4));
        assert!(d[0].message.starts_with("Undefined control sequence."));
        assert!(d[0].message.contains("\\foo"));

        let undefined = &d[1];
        assert_eq!(undefined.severity, Severity::Warning);
        assert_eq!(undefined.line, Some(7));
        assert_eq!(
            undefined.file.as_deref(),
            Some(Path::new("/proj/chapters/math.tex"))
        );
        assert!(undefined.message.contains("sec:missing"));

        let bad = &d[2];
        assert_eq!(bad.severity, Severity::Badbox);
        assert_eq!(bad.line, Some(9));
        assert_eq!(bad.message, "Overfull \\hbox (12.0pt too wide)");

        let pkg = &d[3];
        assert_eq!(pkg.severity, Severity::Warning);
        assert_eq!(pkg.line, Some(20));
        assert_eq!(pkg.file.as_deref(), Some(Path::new("/proj/main.tex")));
        assert!(pkg.message.contains("removing"));

        assert!(d[4].message.contains("undefined references"));
        assert_eq!(counts(&d), (1, 3, 1));
    }

    #[test]
    fn parses_bang_errors_without_file_line() {
        let log = "(./main.tex\n! LaTeX Error: File `missing.sty' not found.\n\nType X to quit.\nl.3 \\usepackage\n";
        let d = parse_log(log, Path::new("/p"));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].line, Some(3));
        assert_eq!(d[0].file.as_deref(), Some(Path::new("/p/main.tex")));
    }

    #[test]
    fn parses_tectonic_output() {
        let out = "note: Running TeX ...\nerror: main.tex:5: Undefined control sequence\nwarning: main.tex:9: Overfull \\hbox (1pt too wide) in paragraph at lines 9--9\nerror: halted on potentially-recoverable error as specified\n";
        let d = parse_tectonic_output(out, Path::new("/p"));
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].line, Some(5));
        assert_eq!(d[1].severity, Severity::Badbox);
        assert_eq!(d[2].file, None);
    }
}
