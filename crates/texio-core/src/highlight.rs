//! Line-by-line LaTeX lexer for syntax highlighting.
//!
//! Works like `QSyntaxHighlighter`: each line is lexed with the state the previous line ended
//! in, and returns the spans plus its own end state. Offsets are in UTF-16 code units so the
//! Qt side can apply them directly.

/// What a span of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TokenKind {
    Comment = 0,
    Command = 1,
    /// Structural commands: `\begin`, `\section`, `\usepackage`, …
    Keyword = 2,
    /// The name in `\begin{name}` / `\end{name}`.
    Environment = 3,
    Math = 4,
    Brace = 5,
    Verbatim = 6,
    /// The title argument of a sectioning command.
    Heading = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Start in UTF-16 code units.
    pub start: u32,
    /// Length in UTF-16 code units.
    pub len: u32,
    pub kind: TokenKind,
}

/// Lexer state carried from one line to the next (fits `QSyntaxHighlighter`'s block state).
pub type LineState = i32;

pub const STATE_NORMAL: LineState = 0;
const STATE_INLINE_DOLLAR: LineState = 1;
const STATE_INLINE_PAREN: LineState = 2;
const STATE_DISPLAY_BRACKET: LineState = 3;
const STATE_DISPLAY_DOLLAR: LineState = 4;
const STATE_MATH_ENV: LineState = 32;
const STATE_VERBATIM_ENV: LineState = 64;

const MATH_ENVS: &[&str] = &[
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "displaymath",
    "math",
];

const VERBATIM_ENVS: &[&str] = &[
    "verbatim",
    "verbatim*",
    "Verbatim",
    "lstlisting",
    "minted",
    "comment",
];

const SECTIONING: &[&str] = &[
    "part",
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];

const KEYWORDS: &[&str] = &[
    "begin",
    "end",
    "documentclass",
    "usepackage",
    "RequirePackage",
    "input",
    "include",
    "includeonly",
    "subfile",
    "newcommand",
    "renewcommand",
    "providecommand",
    "newenvironment",
    "renewenvironment",
    "def",
    "let",
    "item",
    "label",
    "maketitle",
    "tableofcontents",
];

struct Lexer<'a> {
    chars: Vec<(u32, char)>,
    end16: u32,
    spans: &'a mut Vec<Span>,
}

impl Lexer<'_> {
    fn offset(&self, i: usize) -> u32 {
        self.chars.get(i).map_or(self.end16, |c| c.0)
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).map(|c| c.1)
    }

    fn push(&mut self, from: usize, to: usize, kind: TokenKind) {
        let (start, end) = (self.offset(from), self.offset(to));
        if end <= start {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.kind == kind
            && last.start + last.len == start
        {
            last.len += end - start;
            return;
        }
        self.spans.push(Span {
            start,
            len: end - start,
            kind,
        });
    }

    /// Reads a control word or symbol starting at the backslash at `i`; returns (name, end).
    fn command(&self, i: usize) -> (String, usize) {
        let mut j = i + 1;
        match self.at(j) {
            Some(c) if c.is_ascii_alphabetic() || c == '@' => {
                while self
                    .at(j)
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '@')
                {
                    j += 1;
                }
                if self.at(j) == Some('*') {
                    j += 1;
                }
            }
            Some(_) => j += 1,
            None => {}
        }
        let name: String = self.chars[i + 1..j].iter().map(|c| c.1).collect();
        (name, j)
    }

    /// If a `{…}` group (no nesting) starts at `i`, returns (content start, content end, end).
    fn simple_group(&self, i: usize) -> Option<(usize, usize, usize)> {
        if self.at(i) != Some('{') {
            return None;
        }
        let mut j = i + 1;
        while let Some(c) = self.at(j) {
            if c == '}' {
                return Some((i + 1, j, j + 1));
            }
            if c == '{' || c == '\\' {
                return None;
            }
            j += 1;
        }
        None
    }

    /// Skips an optional `[...]` argument starting at `i` (same line only).
    fn skip_optional(&self, mut i: usize) -> usize {
        if self.at(i) != Some('[') {
            return i;
        }
        let start = i;
        while let Some(c) = self.at(i) {
            i += 1;
            if c == ']' {
                return i;
            }
        }
        start
    }

    /// Finds the end of a balanced `{…}` group starting at `i` (same line).
    fn balanced_group_end(&self, i: usize) -> Option<usize> {
        if self.at(i) != Some('{') {
            return None;
        }
        let mut depth = 0;
        let mut j = i;
        while let Some(c) = self.at(j) {
            match c {
                '\\' => j += 1,
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j);
                    }
                }
                _ => {}
            }
            j += 1;
        }
        None
    }

    /// Searches for `\end{env}` from `i`; returns the index of its backslash.
    fn find_end(&self, i: usize, env: &str) -> Option<usize> {
        let needle: Vec<char> = format!("\\end{{{env}}}").chars().collect();
        (i..self.chars.len()).find(|&k| {
            needle
                .iter()
                .enumerate()
                .all(|(n, c)| self.at(k + n) == Some(*c))
        })
    }

    /// Highlights `\end{env}` at `i`; returns the index after it.
    fn end_env(&mut self, i: usize, env: &str) -> usize {
        let name_start = i + 5; // after "\end{"
        let name_end = name_start + env.chars().count();
        self.push(i, i + 4, TokenKind::Keyword);
        self.push(i + 4, name_start, TokenKind::Brace);
        self.push(name_start, name_end, TokenKind::Environment);
        self.push(name_end, name_end + 1, TokenKind::Brace);
        name_end + 1
    }

    fn run(&mut self, mut state: LineState) -> LineState {
        let n = self.chars.len();
        let mut i = 0;
        while i < n {
            // Verbatim environments: everything until the matching \end.
            if state >= STATE_VERBATIM_ENV {
                let env = VERBATIM_ENVS[(state - STATE_VERBATIM_ENV) as usize];
                match self.find_end(i, env) {
                    Some(k) => {
                        self.push(i, k, TokenKind::Verbatim);
                        i = self.end_env(k, env);
                        state = STATE_NORMAL;
                    }
                    None => {
                        self.push(i, n, TokenKind::Verbatim);
                        i = n;
                    }
                }
                continue;
            }

            let c = self.at(i).unwrap();
            let in_math = state != STATE_NORMAL;

            if c == '%' {
                self.push(i, n, TokenKind::Comment);
                break;
            }

            if in_math {
                // Closing delimiters
                match state {
                    STATE_INLINE_DOLLAR if c == '$' => {
                        self.push(i, i + 1, TokenKind::Math);
                        state = STATE_NORMAL;
                        i += 1;
                        continue;
                    }
                    STATE_DISPLAY_DOLLAR if c == '$' && self.at(i + 1) == Some('$') => {
                        self.push(i, i + 2, TokenKind::Math);
                        state = STATE_NORMAL;
                        i += 2;
                        continue;
                    }
                    STATE_INLINE_PAREN if c == '\\' && self.at(i + 1) == Some(')') => {
                        self.push(i, i + 2, TokenKind::Math);
                        state = STATE_NORMAL;
                        i += 2;
                        continue;
                    }
                    STATE_DISPLAY_BRACKET if c == '\\' && self.at(i + 1) == Some(']') => {
                        self.push(i, i + 2, TokenKind::Math);
                        state = STATE_NORMAL;
                        i += 2;
                        continue;
                    }
                    s if s >= STATE_MATH_ENV && c == '\\' => {
                        let env = MATH_ENVS[(s - STATE_MATH_ENV) as usize];
                        if self.find_end(i, env) == Some(i) {
                            i = self.end_env(i, env);
                            state = STATE_NORMAL;
                            continue;
                        }
                    }
                    _ => {}
                }
                let next = if c == '\\' { self.command(i).1 } else { i + 1 };
                self.push(i, next, TokenKind::Math);
                i = next;
                continue;
            }

            match c {
                '\\' => {
                    match self.at(i + 1) {
                        Some('(') => {
                            self.push(i, i + 2, TokenKind::Math);
                            state = STATE_INLINE_PAREN;
                            i += 2;
                            continue;
                        }
                        Some('[') => {
                            self.push(i, i + 2, TokenKind::Math);
                            state = STATE_DISPLAY_BRACKET;
                            i += 2;
                            continue;
                        }
                        _ => {}
                    }
                    let (name, end) = self.command(i);
                    let base = name.trim_end_matches('*');
                    if name == "begin" || name == "end" {
                        self.push(i, end, TokenKind::Keyword);
                        i = end;
                        if let Some((a, b, after)) = self.simple_group(i) {
                            let env: String = self.chars[a..b].iter().map(|c| c.1).collect();
                            self.push(i, a, TokenKind::Brace);
                            self.push(a, b, TokenKind::Environment);
                            self.push(b, after, TokenKind::Brace);
                            i = after;
                            if name == "begin" {
                                if let Some(k) = MATH_ENVS.iter().position(|e| *e == env) {
                                    state = STATE_MATH_ENV + k as i32;
                                } else if let Some(k) = VERBATIM_ENVS.iter().position(|e| *e == env)
                                {
                                    // skip the rest of the \begin line's arguments
                                    state = STATE_VERBATIM_ENV + k as i32;
                                }
                            }
                        }
                        continue;
                    }
                    if SECTIONING.contains(&base) {
                        self.push(i, end, TokenKind::Keyword);
                        let arg = self.skip_optional(end);
                        if let Some(close) = self.balanced_group_end(arg) {
                            self.push(arg, arg + 1, TokenKind::Brace);
                            self.push(arg + 1, close, TokenKind::Heading);
                            self.push(close, close + 1, TokenKind::Brace);
                            i = close + 1;
                        } else {
                            i = end;
                        }
                        continue;
                    }
                    let kind = if KEYWORDS.contains(&base) {
                        TokenKind::Keyword
                    } else {
                        TokenKind::Command
                    };
                    self.push(i, end, kind);
                    i = end;
                }
                '$' => {
                    if self.at(i + 1) == Some('$') {
                        self.push(i, i + 2, TokenKind::Math);
                        state = STATE_DISPLAY_DOLLAR;
                        i += 2;
                    } else {
                        self.push(i, i + 1, TokenKind::Math);
                        state = STATE_INLINE_DOLLAR;
                        i += 1;
                    }
                }
                '{' | '}' => {
                    self.push(i, i + 1, TokenKind::Brace);
                    i += 1;
                }
                _ => i += 1,
            }
        }
        // Inline math does not usually span paragraphs; an empty line resets it.
        if n == 0 && (state == STATE_INLINE_DOLLAR || state == STATE_INLINE_PAREN) {
            return STATE_NORMAL;
        }
        state
    }
}

/// Lexes one line. `state` is the end state of the previous line (`STATE_NORMAL` at the top).
/// Spans are appended to `out`; returns this line's end state.
pub fn highlight_line(line: &str, state: LineState, out: &mut Vec<Span>) -> LineState {
    let mut pos = 0u32;
    let chars: Vec<(u32, char)> = line
        .chars()
        .map(|c| {
            let p = pos;
            pos += c.len_utf16() as u32;
            (p, c)
        })
        .collect();
    let mut lexer = Lexer {
        chars,
        end16: pos,
        spans: out,
    };
    let state = if state < 0 { STATE_NORMAL } else { state };
    lexer.run(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn lex(line: &str, state: LineState) -> (Vec<(String, TokenKind)>, LineState) {
        let mut spans = Vec::new();
        let end = highlight_line(line, state, &mut spans);
        let utf16: Vec<u16> = line.encode_utf16().collect();
        let parts = spans
            .iter()
            .map(|s| {
                let text = String::from_utf16(&utf16[s.start as usize..(s.start + s.len) as usize])
                    .unwrap();
                (text, s.kind)
            })
            .collect();
        (parts, end)
    }

    fn p(s: &str, k: TokenKind) -> (String, TokenKind) {
        (s.to_string(), k)
    }

    #[test]
    fn commands_comments_and_escaped_percent() {
        let (parts, st) = lex(r"Text \emph{wichtig} 50\% % note", STATE_NORMAL);
        assert_eq!(
            parts,
            vec![
                p(r"\emph", Command),
                p("{", Brace),
                p("}", Brace),
                p(r"\%", Command),
                p("% note", Comment)
            ]
        );
        assert_eq!(st, STATE_NORMAL);
    }

    #[test]
    fn sections_get_heading_spans() {
        let (parts, _) = lex(r"\section*[short]{Über {uns}}", STATE_NORMAL);
        assert_eq!(parts[0], p(r"\section*", Keyword));
        assert!(parts.contains(&p("Über {uns}", Heading)));
    }

    #[test]
    fn inline_math_and_utf16_offsets() {
        let (parts, st) = lex(r"ä $x^2 + \alpha$ ö", STATE_NORMAL);
        assert_eq!(parts, vec![p(r"$x^2 + \alpha$", Math)]);
        assert_eq!(st, STATE_NORMAL);

        let mut spans = Vec::new();
        highlight_line("😀 \\x", STATE_NORMAL, &mut spans);
        assert_eq!(spans[0].start, 3); // emoji is two UTF-16 units, plus a space
    }

    #[test]
    fn math_environments_span_lines() {
        let (parts, st) = lex(r"\begin{align}", STATE_NORMAL);
        assert_eq!(parts[0], p(r"\begin", Keyword));
        assert_eq!(parts[2], p("align", Environment));
        assert_ne!(st, STATE_NORMAL);

        let (parts, st2) = lex(r"  a &= b \\", st);
        assert_eq!(parts, vec![p(r"  a &= b \\", Math)]);
        assert_eq!(st2, st);

        let (parts, st3) = lex(r"\end{align} after", st2);
        assert_eq!(parts[0], p(r"\end", Keyword));
        assert_eq!(parts[2], p("align", Environment));
        assert_eq!(st3, STATE_NORMAL);
    }

    #[test]
    fn display_math_delimiters() {
        let (_, st) = lex(r"\[", STATE_NORMAL);
        assert_eq!(st, STATE_DISPLAY_BRACKET);
        let (parts, st) = lex(r"x \]", st);
        assert_eq!(parts, vec![p(r"x \]", Math)]);
        assert_eq!(st, STATE_NORMAL);

        let (_, st) = lex("$$ a", STATE_NORMAL);
        assert_eq!(st, STATE_DISPLAY_DOLLAR);
        let (_, st) = lex("b $$", st);
        assert_eq!(st, STATE_NORMAL);
    }

    #[test]
    fn verbatim_is_opaque() {
        let (_, st) = lex(r"\begin{verbatim}", STATE_NORMAL);
        let (parts, st) = lex(r"% not a comment $ \x", st);
        assert_eq!(parts, vec![p(r"% not a comment $ \x", Verbatim)]);
        let (parts, st) = lex(r"\end{verbatim}", st);
        assert_eq!(parts[0], p(r"\end", Keyword));
        assert_eq!(st, STATE_NORMAL);
    }

    #[test]
    fn empty_line_ends_unclosed_inline_math() {
        let (_, st) = lex("$a", STATE_NORMAL);
        assert_eq!(st, STATE_INLINE_DOLLAR);
        let (_, st) = lex("", st);
        assert_eq!(st, STATE_NORMAL);
    }
}
