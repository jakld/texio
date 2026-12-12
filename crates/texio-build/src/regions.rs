//! Recompiling a single part of a document.
//!
//! LaTeX state is simple at the places where a page is forced out (`\chapter`, `\include`,
//! `\clearpage` …): no paragraph, float or group is open. A small hook ([`HOOK`]) makes every
//! run log the state at those places — a *checkpoint*: counters, page numbering, running
//! heads, glossary first-use flags. A later run can then start at a checkpoint: the region
//! shadow ([`write_shadow`]) keeps the preamble and the setup commands of the skipped part,
//! restores the logged state, continues with the source from there, and stops at the next
//! checkpoint. The result is the pages of that region, set exactly as in a full run.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use texio_core::latex::{find_begin_document, strip_comment};
use texio_core::outline::resolve_include;

/// File names used inside the shadow directory.
pub const HOOK_FILE: &str = "texio-hook.tex";
pub const RESTORE_FILE: &str = "texio-restore.tex";

/// Written by [`HOOK`] when a region run stops at its end checkpoint.
const STOP_TAG: &str = "texio-stop:";
const CKPT_TAG: &str = "texio-ckpt:";
const STATE_TAG: &str = "texio-ckpt-s:";

/// Reads the hook; placed after the dumped part of the preamble.
pub const LOAD_HOOK: &str = "\\input{texio-hook.tex}";

/// LaTeX code that logs checkpoints. Needs LaTeX 2020-10 or newer (`\AddToHook`); older
/// versions log nothing and the live preview falls back to whole-document runs.
pub const HOOK: &str = r"\makeatletter
\ifdefined\AddToHook
\newcount\texio@shipped
\newcount\texio@n
\global\let\texio@armed\relax
\AddToHook{shipout/after}{\global\advance\texio@shipped\@ne}
\def\texio@put#1{\immediate\write\m@ne{texio-ckpt-s:#1}}
\def\texio@macro#1{\ifdefined#1\texio@put{\def\string#1{\unexpanded\expandafter{#1}}}\fi}
\def\texio@register#1{\texio@put{\string#1=\the#1\relax}}
\def\texio@mark#1{{\output{\setbox\z@\box\@cclv}\mark{\unexpanded{#1}}\hbox{}\vfil\penalty-\@M}}
\def\texio@sizes{\tiny\scriptsize\footnotesize\small\normalsize\large\Large\LARGE\huge\Huge}
\def\texio@size#1{\ifx#1\relax\else
  \ifx#1\@currsize\texio@put{\string#1}\fi\expandafter\texio@size\fi}
\def\texio@lstset#1#2{\texio@lstadd{#1}\expandafter\gdef\csname lstno@#1\endcsname{#2}}
\gdef\texio@lsts{}
\def\texio@lstadd#1{\expandafter\ifx\csname texio@lst@#1\endcsname\relax
    \expandafter\gdef\csname texio@lst@#1\endcsname{}%
    \g@addto@macro\texio@lsts{\texio@lst{#1}}%
  \fi}
\def\texio@lstname{%
  \edef\texio@g{\ifx\lst@intname\@empty\space\else\lst@intname\fi}%
  \expandafter\texio@lstadd\expandafter{\texio@g}}
\def\texio@lst#1{\texio@put{\string\texio@lstset{#1}{\csname lstno@#1\endcsname}}}
\def\texioarmstop{\xdef\texio@armed{\CurrentFilePath|\CurrentFile|\the\inputlineno}}
\def\texio@ckpt{%
  \ifnum\currentgrouplevel=\z@\ifvmode
    \global\advance\texio@n\@ne
    \immediate\write\m@ne{texio-ckpt:\the\texio@n|\CurrentFilePath|\CurrentFile|\the\inputlineno|\the\texio@shipped|}%
    \begingroup
      \def\@elt##1{\string\setcounter{##1}{\the\csname c@##1\endcsname}}%
      \texio@put{\cl@@ckpt}%
    \endgroup
    \texio@put{\string\texio@mark{\unexpanded\expandafter{\botmark}}}%
    \texio@macro\thepage
    \texio@macro\@oddhead
    \texio@macro\@evenhead
    \texio@macro\@oddfoot
    \texio@macro\@evenfoot
    \texio@macro\chapterpagestyle
    \texio@macro\partpagestyle
    \texio@macro\indexpagestyle
    \texio@macro\titlepagestyle
    \texio@put{\string\let\string\@mkboth\ifx\@mkboth\@gobbletwo\string\@gobbletwo\else\string\markboth\fi}%
    \texio@macro\baselinestretch
    \texio@macro\thechapter
    \texio@macro\thesection
    \texio@macro\@chapapp
    \expandafter\texio@size\texio@sizes\relax
    \texio@put{\string\fontencoding{\f@encoding}\string\fontfamily{\f@family}%
      \string\fontseries{\f@series}\string\fontshape{\f@shape}%
      \string\fontsize{\f@size}{\f@baselineskip}\string\selectfont}%
    \ifdefined\current@color\ifx\current@color\texio@color\else
      \texio@macro\current@color
      \texio@put{\string\set@color}%
    \fi\fi
    \texio@register\parindent
    \texio@register\parskip
    \texio@register\leftskip
    \texio@register\rightskip
    \texio@register\parfillskip
    \texio@register\@rightskip
    \texio@register\tolerance
    \texio@register\pretolerance
    \texio@register\hyphenpenalty
    \texio@register\emergencystretch
    \texio@register\language
    \texio@register\lefthyphenmin
    \texio@register\righthyphenmin
    \if@twocolumn\ifx\texio@tc\@empty\texio@put{\string\twocolumn}\fi
    \else\ifx\texio@tc\@ne\texio@put{\string\onecolumn}\fi\fi
    \ifdefined\forallglsentries
      \forallglsentries{\texio@g}{\ifglsused{\texio@g}{\texio@put{\string\glsunset{\texio@g}}}{}}%
    \fi
    \texio@lsts
    \texio@put{end}%
    \ifx\texio@armed\relax\else
      \edef\texio@here{\CurrentFilePath|\CurrentFile|\the\inputlineno}%
      \ifx\texio@here\texio@armed
        \immediate\write\m@ne{texio-stop:}%
        \@@end
      \fi
    \fi
  \fi\fi}
\AddToHook{begindocument/end}{%
  \if@twocolumn\let\texio@tc\@ne\else\let\texio@tc\@empty\fi
  \let\texio@color\current@color
  \ifdefined\lst@SaveFirstNumber\g@addto@macro\lst@SaveFirstNumber{\texio@lstname}\fi
  \let\texio@clearpage\clearpage
  \protected\def\clearpage{\texio@clearpage\texio@ckpt}}
\fi
\makeatother
";

/// Commands that force out the current page before doing anything else. A checkpoint can
/// only serve as a region start when its line begins with one of these, so restarting there
/// does not typeset anything twice.
const CLEARING: &[&str] = &[
    "chapter",
    "chapter*",
    "addchap",
    "addchap*",
    "part",
    "part*",
    "addpart",
    "addpart*",
    "clearpage",
    "cleardoublepage",
    "cleardoubleoddpage",
    "cleardoubleevenpage",
    "cleardoubleemptypage",
    "cleardoubleplainpage",
    "include",
    "includepdf",
    "frontmatter",
    "mainmatter",
    "backmatter",
    "tableofcontents",
    "listoffigures",
    "listoftables",
    "lstlistoflistings",
    "listoflistings",
    "printbibliography",
    "bibliography",
    "printglossary",
    "printglossaries",
    "printacronyms",
    "printindex",
];

/// Environments whose contents are not LaTeX code.
const VERBATIM: &[&str] = &[
    "verbatim",
    "verbatim*",
    "Verbatim",
    "lstlisting",
    "minted",
    "comment",
    "alltt",
    "filecontents",
    "filecontents*",
];

/// Setup commands that take `*`, `[..]` and `{..}` arguments and typeset nothing.
const SETUP_ARGS: &[&str] = &[
    "appendix",
    "frontmatter",
    "mainmatter",
    "backmatter",
    "pagestyle",
    "allpagestyle",
    "pagenumbering",
    "setcounter",
    "addtocounter",
    "newcounter",
    "counterwithin",
    "counterwithout",
    "lstset",
    "lstdefinestyle",
    "lstdefinelanguage",
    "lstnewenvironment",
    "lstloadlanguages",
    "definecolor",
    "colorlet",
    "providecolor",
    "hypersetup",
    "captionsetup",
    "sisetup",
    "DeclareSIUnit",
    "graphicspath",
    "DeclareGraphicsExtensions",
    "DeclareGraphicsRule",
    "newacronym",
    "newabbreviation",
    "newglossaryentry",
    "longnewglossaryentry",
    "loadglsentries",
    "glssetcategoryattribute",
    "setabbreviationstyle",
    "setacronymstyle",
    "hyphenation",
    "babelhyphenation",
    "selectlanguage",
    "KOMAoptions",
    "KOMAoption",
    "setkomafont",
    "addtokomafont",
    "RedeclareSectionCommand",
    "DeclareNewSectionCommand",
    "newtheorem",
    "theoremstyle",
    "DeclareMathOperator",
    "crefname",
    "Crefname",
    "newcommand",
    "renewcommand",
    "providecommand",
    "DeclareRobustCommand",
    "newenvironment",
    "renewenvironment",
    "NewDocumentCommand",
    "RenewDocumentCommand",
    "ProvideDocumentCommand",
    "DeclareDocumentCommand",
    "NewDocumentEnvironment",
    "RenewDocumentEnvironment",
    "linespread",
    "setstretch",
    "onehalfspacing",
    "doublespacing",
    "singlespacing",
    "bibliographystyle",
    "nocite",
    "clearpairofpagestyles",
    "clearmainofpairofpagestyles",
    "ihead",
    "chead",
    "ohead",
    "ifoot",
    "cfoot",
    "ofoot",
    "lehead",
    "lohead",
    "rehead",
    "rohead",
    "lefoot",
    "lofoot",
    "refoot",
    "rofoot",
    "setheadsepline",
    "setfootsepline",
    "newgeometry",
    "restoregeometry",
    "geometry",
    "raggedbottom",
    "flushbottom",
    "sloppy",
    "fussy",
    "raggedright",
    "frenchspacing",
    "nonfrenchspacing",
    "AtBeginEnvironment",
    "AtEndEnvironment",
    "pretocmd",
    "apptocmd",
    "patchcmd",
    "AddToHook",
    "makeatletter",
    "makeatother",
    "titleformat",
    "titlespacing",
    "tcbset",
    "tikzset",
    "usetikzlibrary",
    "pgfplotsset",
    "setlist",
    "SetEnumitemKey",
    "newlist",
    "addbibresource",
    "DeclareFieldFormat",
    "DeclareCiteCommand",
    "renewbibmacro",
    "newbibmacro",
    "ExecuteBibliographyOptions",
    "DefineBibliographyStrings",
];

/// Setup commands whose first argument may be a bare control sequence.
const SETUP_LENGTH: &[&str] = &["setlength", "addtolength", "newlength", "newsavebox"];

/// Plain TeX definitions: `\def\x#1{..}`, `\let\a\b`.
const SETUP_DEF: &[&str] = &["def", "gdef", "edef", "xdef", "let", "newif"];

/// Registers assigned as `\parskip=6pt plus 1pt`.
const SETUP_REGISTER: &[&str] = &[
    "parindent",
    "parskip",
    "baselineskip",
    "tabcolsep",
    "arrayrulewidth",
    "emergencystretch",
    "hfuzz",
    "vfuzz",
    "tolerance",
    "pretolerance",
    "widowpenalty",
    "clubpenalty",
    "displaywidowpenalty",
    "columnsep",
    "fboxsep",
    "fboxrule",
    "textfloatsep",
    "floatsep",
    "intextsep",
    "abovecaptionskip",
    "belowcaptionskip",
    "skip\\footins",
];

/// A place where a run can start: a page was just forced out and nothing is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub file: PathBuf,
    /// 1-based line.
    pub line: u32,
    /// Pages shipped before this point in the run that logged it.
    pub page: u32,
    /// LaTeX code that recreates the state (counters, page style, …).
    pub state: String,
}

#[derive(Debug, Clone, Default)]
pub struct LoggedRun {
    /// Every checkpoint of the run, in order.
    pub checkpoints: Vec<Checkpoint>,
    /// The run ended at an armed checkpoint (the last one) instead of `\end{document}`.
    pub stopped: bool,
}

/// Lexically resolves `.` and `..`, so paths from the log compare equal to project paths.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Reads the checkpoints that [`HOOK`] wrote into a log. Paths inside one of the `shadows`
/// are mapped back to the folder of `main`.
pub fn parse_log(log: &str, main: &Path, shadows: &[&Path]) -> LoggedRun {
    let base = main.parent().unwrap_or(Path::new(""));
    let mut run = LoggedRun::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix(CKPT_TAG) {
            let f: Vec<&str> = rest.split('|').collect();
            if f.len() < 5 {
                continue;
            }
            let (Ok(line), Ok(page)) = (f[3].parse(), f[4].parse()) else {
                continue;
            };
            let dir = Path::new(f[1].trim_matches('"'));
            let file = normalize(&base.join(dir).join(f[2].trim_matches('"')));
            let file = shadows
                .iter()
                .find_map(|s| file.strip_prefix(s).ok().map(|r| base.join(r)))
                .unwrap_or(file);
            // LaTeX knows no name for the file given on the command line.
            let file = if f[2].is_empty() {
                main.to_path_buf()
            } else {
                file
            };
            run.checkpoints.push(Checkpoint {
                file,
                line,
                page,
                state: String::new(),
            });
        } else if let Some(code) = line.strip_prefix(STATE_TAG) {
            if let Some(c) = run.checkpoints.last_mut()
                && code != "end"
            {
                c.state.push_str(code);
                c.state.push('\n');
            }
        } else if line.starts_with(STOP_TAG) {
            run.stopped = true;
        }
    }
    run
}

/// Reads `\name` at the start of `s` (with a trailing `*`), returns it and the rest.
fn command(s: &str) -> Option<(&str, &str)> {
    let body = s.strip_prefix('\\')?;
    let len = body
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '@'))
        .unwrap_or(body.len());
    if len == 0 {
        return None;
    }
    let len = if body[len..].starts_with('*') {
        len + 1
    } else {
        len
    };
    Some((&body[..len], &body[len..]))
}

/// Skips a balanced group that opens at the start of `s`; `None` when it does not close.
fn skip_group(s: &str) -> Option<&str> {
    let open = s.chars().next()?;
    let close = match open {
        '{' => '}',
        '[' => ']',
        _ => return None,
    };
    let mut depth = 0i32;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if open == '[' && c == '[' && depth == 0 => {}
            _ => {}
        }
        if (open == '{' && depth == 0 && c == close) || (open == '[' && depth == 0 && c == close) {
            return Some(&s[i + c.len_utf8()..]);
        }
    }
    None
}

enum Setup<'a> {
    /// A complete setup statement; the rest of the text follows it.
    Done(&'a str),
    /// A setup statement that continues on the next line.
    Open,
    No,
}

/// Parses one setup statement at the start of `s` (no leading whitespace).
fn setup_statement<'a>(s: &'a str, has_setup: &dyn Fn(&str) -> bool) -> Setup<'a> {
    let Some((name, mut rest)) = command(s) else {
        return Setup::No;
    };
    let skip_args = |mut rest: &'a str, cs_args: usize| -> Setup<'a> {
        let mut cs_left = cs_args;
        loop {
            let t = rest.trim_start_matches([' ', '\t']);
            if t.starts_with('{') || t.starts_with('[') {
                match skip_group(t) {
                    Some(r) => rest = r,
                    None => return Setup::Open,
                }
            } else if cs_left > 0
                && let Some((_, r)) = command(t)
            {
                cs_left -= 1;
                rest = r;
            } else {
                return Setup::Done(rest);
            }
        }
    };
    let bare = name.trim_end_matches('*');
    if SETUP_ARGS.contains(&bare) {
        skip_args(
            rest,
            usize::from(bare == "renewcommand" || bare == "newcommand"),
        )
    } else if SETUP_LENGTH.contains(&bare) {
        skip_args(rest, 1)
    } else if SETUP_DEF.contains(&bare) {
        let t = rest.trim_start();
        let Some((_, r)) = command(t) else {
            return Setup::No;
        };
        if bare == "newif" {
            return Setup::Done(r);
        }
        if bare == "let" {
            let r = r.trim_start().trim_start_matches('=').trim_start();
            return match command(r) {
                Some((_, r)) => Setup::Done(r),
                None => Setup::Done(r.get(1..).unwrap_or("")),
            };
        }
        match r.find('{') {
            Some(open) => match skip_group(&r[open..]) {
                Some(r) => Setup::Done(r),
                None => Setup::Open,
            },
            None => Setup::No,
        }
    } else if SETUP_REGISTER.contains(&bare) {
        rest = rest.trim_start().trim_start_matches('=');
        let end = rest.find('\\').unwrap_or(rest.len());
        Setup::Done(&rest[end..])
    } else if name == "input" || name == "include" {
        let t = rest.trim_start();
        if !t.starts_with('{') {
            return Setup::No;
        }
        match skip_group(t) {
            Some(r) => {
                let arg = &t[1..t.len() - r.len() - 1];
                if has_setup(arg) {
                    Setup::Done(r)
                } else {
                    Setup::No
                }
            }
            None => Setup::No,
        }
    } else {
        Setup::No
    }
}

/// Environment changes of a line: names opened and closed.
fn environments(code: &str) -> Vec<(bool, &str)> {
    let mut v = Vec::new();
    for (i, _) in code.match_indices("\\begin{") {
        if let Some(e) = code[i + 7..].find('}') {
            v.push((i, true, &code[i + 7..i + 7 + e]));
        }
    }
    for (i, _) in code.match_indices("\\end{") {
        if let Some(e) = code[i + 5..].find('}') {
            v.push((i, false, &code[i + 5..i + 5 + e]));
        }
    }
    v.sort_by_key(|(i, ..)| *i);
    v.into_iter().map(|(_, open, name)| (open, name)).collect()
}

/// What a line of a file is, as far as restarting is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineClass {
    /// At top level: no brace, environment or verbatim block open at its start.
    Top,
    Nested,
}

/// Classifies every line of `text`; the `document` environment does not count as nesting.
fn classify(text: &str) -> Vec<LineClass> {
    let mut out = Vec::new();
    let mut braces = 0i32;
    let mut envs = 0i32;
    let mut verbatim: Option<String> = None;
    for line in text.lines() {
        if let Some(env) = &verbatim {
            out.push(LineClass::Nested);
            if line.contains(&format!("\\end{{{env}}}")) {
                verbatim = None;
            }
            continue;
        }
        out.push(if braces <= 0 && envs <= 0 {
            LineClass::Top
        } else {
            LineClass::Nested
        });
        let code = strip_comment(line);
        for (open, name) in environments(code) {
            if name == "document" {
                continue;
            }
            if open && VERBATIM.contains(&name) {
                if !code.contains(&format!("\\end{{{name}}}")) {
                    verbatim = Some(name.to_string());
                }
                continue;
            }
            envs += if open { 1 } else { -1 };
        }
        let mut escaped = false;
        for c in code.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '{' => braces += 1,
                '}' => braces -= 1,
                _ => {}
            }
        }
        braces = braces.max(0);
        envs = envs.max(0);
    }
    out
}

/// Whether a line begins with a page-clearing command. Setup commands and one bare command
/// of the document's own (`\myfix\listoffigures`) may come first: running them again does
/// not typeset anything.
fn starts_clearing(mut code: &str) -> bool {
    loop {
        let Some((name, rest)) = command(code) else {
            return false;
        };
        if CLEARING.contains(&name) {
            return true;
        }
        match setup_statement(code, &|_| false) {
            Setup::Done(rest) => code = rest.trim_start(),
            _ => return command(rest).is_some_and(|(next, _)| CLEARING.contains(&next)),
        }
    }
}

/// Lines (0-based) of `text` where a region can start: top-level lines that begin with a
/// page-clearing command.
pub fn candidates(text: &str) -> Vec<usize> {
    let class = classify(text);
    text.lines()
        .enumerate()
        .filter(|(i, l)| class[*i] == LineClass::Top && starts_clearing(strip_comment(l).trim()))
        .map(|(i, _)| i)
        .collect()
}

/// The `\input`/`\include` in a line: byte range of the command and the file name.
fn include_in(line: &str) -> Option<(usize, usize, &str)> {
    let code = strip_comment(line);
    for cmd in ["\\input", "\\include", "\\subfile"] {
        for (i, _) in code.match_indices(cmd) {
            let rest = &code[i + cmd.len()..];
            if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let t = rest.trim_start();
            if let Some(body) = t.strip_prefix('{')
                && let Some(close) = body.find('}')
            {
                let end = code.len() - body.len() + close + 1;
                return Some((i, end, body[..close].trim()));
            }
        }
    }
    None
}

/// One line of the document in reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatLine {
    pub file: PathBuf,
    /// 0-based.
    pub line: usize,
    pub text: String,
}

/// The document's source in reading order, with `\input` and `\include` expanded right
/// after the line that contains them. The preamble is part of it.
pub fn flatten(main: &Path, base: &Path, read: &dyn Fn(&Path) -> Option<String>) -> Vec<FlatLine> {
    fn walk(
        file: &Path,
        base: &Path,
        read: &dyn Fn(&Path) -> Option<String>,
        out: &mut Vec<FlatLine>,
        depth: usize,
    ) {
        let Some(text) = read(file) else { return };
        for (i, line) in text.lines().enumerate() {
            out.push(FlatLine {
                file: file.to_path_buf(),
                line: i,
                text: line.to_string(),
            });
            if depth < 16
                && let Some((_, _, name)) = include_in(line)
            {
                walk(
                    &normalize(&resolve_include(base, name)),
                    base,
                    read,
                    out,
                    depth + 1,
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(main, base, read, &mut out, 0);
    out
}

/// Where a region starts in the include tree: for each file from the main file down, the
/// (0-based) line that leads into it.
fn chain(
    main: &Path,
    base: &Path,
    target: &Path,
    line: usize,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<Vec<(PathBuf, usize)>> {
    fn search(
        file: &Path,
        base: &Path,
        target: &Path,
        read: &dyn Fn(&Path) -> Option<String>,
        depth: usize,
    ) -> Option<Vec<(PathBuf, usize)>> {
        if depth > 16 {
            return None;
        }
        let text = read(file)?;
        for (i, l) in text.lines().enumerate() {
            let Some((_, _, name)) = include_in(l) else {
                continue;
            };
            let child = normalize(&resolve_include(base, name));
            if child == target {
                return Some(vec![(file.to_path_buf(), i)]);
            }
            if let Some(mut rest) = search(&child, base, target, read, depth + 1) {
                rest.insert(0, (file.to_path_buf(), i));
                return Some(rest);
            }
        }
        None
    }
    if main == target {
        return Some(vec![(main.to_path_buf(), line)]);
    }
    let mut c = search(main, base, target, read, 0)?;
    c.push((target.to_path_buf(), line));
    Some(c)
}

/// Replaces lines that typeset something by `%`, keeping setup commands (definitions,
/// `\lstset`, page styles, …) so later text sees the same environment. Line count is kept.
/// `has_setup` tells whether an `\input` file contains setup commands; such lines stay.
pub fn filter_setup(lines: &[&str], has_setup: &dyn Fn(&str) -> bool) -> Vec<String> {
    // (a final newline, so a trailing empty line is classified, too)
    let class = classify(&(lines.join("\n") + "\n"));
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let code = strip_comment(lines[i]);
        if class[i] != LineClass::Top || environments(code).iter().any(|(_, n)| *n != "document") {
            out.push("%".into());
            i += 1;
            continue;
        }
        if code.trim().is_empty() {
            // a comment or an empty line: harmless between pages
            out.push(lines[i].to_string());
            i += 1;
            continue;
        }
        // Join lines until the statement on this line is complete.
        let mut joined = code.trim_end().to_string();
        let mut used = 1;
        loop {
            let mut rest = joined.trim_start();
            let mut open = false;
            while !rest.is_empty() {
                match setup_statement(rest, has_setup) {
                    Setup::Done(r) => rest = r.trim_start(),
                    Setup::Open => {
                        open = true;
                        break;
                    }
                    Setup::No => break,
                }
            }
            if open && i + used < lines.len() && used < 200 {
                joined.push('\n');
                joined.push_str(strip_comment(lines[i + used]).trim_end());
                used += 1;
                continue;
            }
            if rest.is_empty() && !open {
                out.extend(lines[i..i + used].iter().map(|l| l.to_string()));
            } else if used == 1 && rest.len() < joined.trim_start().len() {
                let keep = joined.len() - rest.len();
                out.push(format!("{}%", &joined[..keep]));
            } else {
                out.extend(std::iter::repeat_n("%".to_string(), used));
            }
            i += used;
            break;
        }
    }
    out
}

/// A text change of the document that the region shadow is written from.
pub struct ShadowSpec<'a> {
    pub main: &'a Path,
    /// Folder of the main file; relative `\input` paths start here.
    pub base: &'a Path,
    /// Main file text with the dump marker and hook (see `preamble`), line structure intact.
    pub main_text: &'a str,
    /// Start of the region; `None` starts at `\begin{document}`.
    pub start: Option<&'a Checkpoint>,
    pub read: &'a dyn Fn(&Path) -> Option<String>,
}

/// Whether the skipped version of an `\input` file still contains commands.
fn has_setup(filtered: &HashMap<PathBuf, Vec<String>>, base: &Path, name: &str) -> bool {
    filtered
        .get(&normalize(&resolve_include(base, name)))
        .is_some_and(|l| l.iter().any(|l| !strip_comment(l).trim().is_empty()))
}

/// [`filter_setup`] for text before a region start. `\include` would start a page and write
/// an `.aux` file, so the files it names are read with `\input`.
fn skip_lines(lines: &[&str], has_setup: &dyn Fn(&str) -> bool) -> Vec<String> {
    filter_setup(lines, has_setup)
        .into_iter()
        .map(|l| l.replace("\\include{", "\\input{"))
        .collect()
}

/// Writes the files of a region run into `shadow` and returns the main file to compile.
pub fn write_shadow(spec: &ShadowSpec, shadow: &Path) -> std::io::Result<PathBuf> {
    if shadow.exists() {
        std::fs::remove_dir_all(shadow)?;
    }
    std::fs::create_dir_all(shadow)?;
    std::fs::write(shadow.join(HOOK_FILE), HOOK)?;
    let read = |p: &Path| -> Option<String> {
        if p == spec.main {
            Some(spec.main_text.to_string())
        } else {
            (spec.read)(p)
        }
    };
    // Files before the start that define things: they are read again, without their text.
    let mut filtered: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for flat in flatten(spec.main, spec.base, &read).iter().rev() {
        // children come after their parents, so going backwards finds nested files first
        if flat.line != 0 || filtered.contains_key(&flat.file) {
            continue;
        }
        let text = read(&flat.file).unwrap_or_default();
        let has = |name: &str| has_setup(&filtered, spec.base, name);
        let kept = skip_lines(&text.lines().collect::<Vec<_>>(), &has);
        filtered.insert(flat.file.clone(), kept);
    }
    let has_setup = |name: &str| has_setup(&filtered, spec.base, name);

    let begin = find_begin_document(spec.main_text)
        .map(|o| spec.main_text[..o].matches('\n').count())
        .unwrap_or(0);
    let mut chain_lines: Vec<(PathBuf, usize)> = Vec::new();
    if let Some(start) = spec.start {
        chain_lines = chain(
            spec.main,
            spec.base,
            &start.file,
            start.line.saturating_sub(1) as usize,
            &read,
        )
        .ok_or_else(|| std::io::Error::other("region start is not part of the document"))?;
        std::fs::write(
            shadow.join(RESTORE_FILE),
            format!("\\makeatletter\n{}\\makeatother\n", start.state),
        )?;
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut started = spec.start.is_none();
    let mut in_body = false;
    for flat in flatten(spec.main, spec.base, &read) {
        in_body |= flat.file == spec.main && flat.line == begin;
        if chain_lines.last().is_some_and(|(f, _)| *f == flat.file) {
            started = true;
        }
        if !seen.insert(flat.file.clone()) {
            continue;
        }
        let Ok(rel) = flat.file.strip_prefix(spec.base) else {
            continue; // outside the project: TeX reads the saved version
        };
        let Some(text) = read(&flat.file) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        let is_main = flat.file == spec.main;
        let preamble = !in_body && !is_main;
        let marks = if preamble { vec![] } else { candidates(&text) };
        let link = chain_lines.iter().position(|(f, _)| *f == flat.file);
        // First line whose candidates may end the region.
        let mut from = if is_main { begin + 1 } else { 0 };
        let mut new: Vec<String> = Vec::with_capacity(lines.len());
        if !preamble && !started && link.is_none() {
            new.clone_from(&filtered[&flat.file]);
        }
        if let Some(k) = link {
            let at = chain_lines[k].1.min(lines.len().saturating_sub(1));
            from = at + 1;
            let is_start = k + 1 == chain_lines.len();
            let body_start = if is_main {
                // keep the preamble and \begin{document}, but nothing typeset after it
                new.extend(lines[..begin].iter().map(|l| l.to_string()));
                let line = lines[begin];
                let end = strip_comment(line)
                    .find("\\begin{document}")
                    .map_or(line.len(), |p| p + "\\begin{document}".len());
                new.push(format!("{}%", &line[..end]));
                begin + 1
            } else {
                0
            };
            if at >= body_start {
                new.extend(skip_lines(&lines[body_start..at], &has_setup));
                let line = lines[at];
                if is_start {
                    new.push(format!("\\input{{{RESTORE_FILE}}}{line}"));
                } else {
                    let (cmd, _, _) = include_in(line).unwrap_or((0, 0, ""));
                    let before = filter_setup(&[&line[..cmd]], &has_setup)
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    let before = before.trim_end_matches('%');
                    new.push(format!("{before}{}", &line[cmd..]));
                }
            }
        }
        for (i, line) in lines.iter().enumerate().skip(new.len()) {
            if i >= from && marks.contains(&i) {
                new.push(format!("\\texioarmstop{line}"));
            } else {
                new.push(line.to_string());
            }
        }
        let mut out = new.join("\n");
        if text.ends_with('\n') {
            out.push('\n');
        }
        let target = shadow.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, out)?;
    }
    let rel = spec
        .main
        .strip_prefix(spec.base)
        .map_err(std::io::Error::other)?;
    Ok(shadow.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_FILES: &dyn Fn(&str) -> bool = &|_| false;

    fn keep(src: &str) -> Vec<String> {
        filter_setup(&src.lines().collect::<Vec<_>>(), NO_FILES)
    }

    #[test]
    fn keeps_setup_commands_and_drops_text() {
        assert_eq!(
            keep(concat!(
                "\\pagestyle{empty}\n",
                "Some text.\n",
                "\n",
                "% note\n",
                "\\lstset{\n  language=C,\n  frame=single}\n",
                "\\newcommand{\\x}[1]{a\n#1}\n",
                "\\parskip=6pt plus 1pt\n",
                "\\def\\y#1{<#1>}\\let\\z\\y\n",
                "\\pagestyle{plain}\\section{A}\n",
                "\\begin{figure}\n\\newcommand{\\w}{}\n\\end{figure}\n",
                "\\renewcommand\\q{1}",
            )),
            vec![
                "\\pagestyle{empty}",
                "%",
                "",
                "% note",
                "\\lstset{",
                "  language=C,",
                "  frame=single}",
                "\\newcommand{\\x}[1]{a",
                "#1}",
                "\\parskip=6pt plus 1pt",
                "\\def\\y#1{<#1>}\\let\\z\\y",
                "\\pagestyle{plain}%",
                "%",
                "%",
                "%",
                "\\renewcommand\\q{1}",
            ]
        );
    }

    #[test]
    fn finds_candidates_at_top_level_only() {
        let src = "\\chapter{A}\n\\section{B}\n{\\itshape\n\\chapter{C}}\n\\begin{lstlisting}\n\\chapter{D}\n\\end{lstlisting}\n  \\clearpage % x\ntext \\clearpage\n";
        assert_eq!(candidates(src), vec![0, 7]);
    }

    #[test]
    fn parses_checkpoints_and_maps_shadow_paths() {
        let log = "x\ntexio-ckpt:1|chapters|intro.tex|1|1|\ntexio-ckpt-s:\\setcounter{page}{2}\ntexio-ckpt-s:end\ntexio-ckpt:2|/c/sh/|thesis.tex|12|4|\ntexio-ckpt-s:end\ntexio-ckpt:3|||13|5|\ntexio-ckpt-s:end\ntexio-stop:\n";
        let run = parse_log(log, Path::new("/p/thesis.tex"), &[Path::new("/c/sh")]);
        assert!(run.stopped);
        assert_eq!(
            run.checkpoints,
            vec![
                Checkpoint {
                    file: "/p/chapters/intro.tex".into(),
                    line: 1,
                    page: 1,
                    state: "\\setcounter{page}{2}\n".into(),
                },
                Checkpoint {
                    file: "/p/thesis.tex".into(),
                    line: 12,
                    page: 4,
                    state: String::new(),
                },
                Checkpoint {
                    file: "/p/thesis.tex".into(),
                    line: 13,
                    page: 5,
                    state: String::new(),
                },
            ]
        );
    }

    #[test]
    fn region_shadow_skips_to_the_start() {
        let dir = std::env::temp_dir().join("texio-test-regions");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("p/ch")).unwrap();
        let p = dir.join("p");
        let main = "\\documentclass{report}\n\\begin{document}\nText\n\\input{setup}\n\\newpage\\input{ch/a}\n\\input{ch/b}\n\\end{document}\n";
        std::fs::write(p.join("m.tex"), main).unwrap();
        std::fs::write(p.join("setup.tex"), "% s\n\\lstset{a=b}\n").unwrap();
        std::fs::write(
            p.join("ch/a.tex"),
            "\\chapter{A}\nOne\n\\clearpage\nTwo\n\\chapter{A2}\n",
        )
        .unwrap();
        std::fs::write(p.join("ch/b.tex"), "\\chapter{B}\n").unwrap();
        let start = Checkpoint {
            file: p.join("ch/a.tex"),
            line: 3,
            page: 2,
            state: "\\setcounter{page}{3}\n".into(),
        };
        let shadow = dir.join("sh");
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let input = write_shadow(
            &ShadowSpec {
                main: &p.join("m.tex"),
                base: &p,
                main_text: main,
                start: Some(&start),
                read: &read,
            },
            &shadow,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(input).unwrap(),
            "\\documentclass{report}\n\\begin{document}%\n%\n\\input{setup}\n\\input{ch/a}\n\\input{ch/b}\n\\end{document}\n"
        );
        assert_eq!(
            std::fs::read_to_string(shadow.join("ch/a.tex")).unwrap(),
            "%\n%\n\\input{texio-restore.tex}\\clearpage\nTwo\n\\texioarmstop\\chapter{A2}\n"
        );
        assert_eq!(
            std::fs::read_to_string(shadow.join("ch/b.tex")).unwrap(),
            "\\texioarmstop\\chapter{B}\n"
        );
        assert!(
            std::fs::read_to_string(shadow.join(RESTORE_FILE))
                .unwrap()
                .contains("\\setcounter{page}{3}")
        );
    }
}
