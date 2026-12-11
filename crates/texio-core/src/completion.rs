//! Native completion: commands, environments, labels and citation keys.
//!
//! [`ProjectIndex::build`] collects what the project defines (labels, `\newcommand`s,
//! environments, BibTeX keys) by following `\input`/`\include` from the root file;
//! [`complete`] decides from the text before the cursor what to offer.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::latex::strip_comment;
use crate::outline::{SourceProvider, group, resolve_include, skip_optional};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Command,
    Environment,
    Label,
    Citation,
    /// An entry of the `glossaries` package (acronym or glossary term).
    Glossary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    /// Shown in the list.
    pub label: String,
    /// Secondary text (signature, file:line, title).
    pub detail: String,
    /// Replaces the text from `Completion::start` to the cursor.
    pub insert: String,
    /// Characters to move the cursor back after inserting (to land inside `{}`).
    pub cursor_back: u32,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Completion {
    /// UTF-16 column where the replaced text starts.
    pub start: usize,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectIndex {
    /// label → "file:line"
    pub labels: BTreeMap<String, String>,
    /// citation key → title
    pub citations: BTreeMap<String, String>,
    /// user-defined commands (name without backslash) → argument count
    pub commands: BTreeMap<String, u32>,
    pub environments: Vec<String>,
    /// glossary entry / acronym key → "short – long" or the entry's name
    pub glossary: BTreeMap<String, String>,
}

const MAX_DEPTH: usize = 16;
const MAX_ITEMS: usize = 60;

/// Common commands: (name, arguments). Arguments get `{}` placeholders.
const COMMANDS: &[(&str, u32)] = &[
    ("acrfull", 1),
    ("acrlong", 1),
    ("acrshort", 1),
    ("addbibresource", 1),
    ("alpha", 0),
    ("appendix", 0),
    ("author", 1),
    ("autocite", 1),
    ("autoref", 1),
    ("begin", 1),
    ("beta", 0),
    ("bibliography", 1),
    ("bibliographystyle", 1),
    ("bigskip", 0),
    ("bm", 1),
    ("caption", 1),
    ("cdot", 0),
    ("cdots", 0),
    ("centering", 0),
    ("chapter", 1),
    ("cite", 1),
    ("citep", 1),
    ("citet", 1),
    ("clearpage", 0),
    ("Cref", 1),
    ("cref", 1),
    ("date", 1),
    ("ddots", 0),
    ("Delta", 0),
    ("delta", 0),
    ("documentclass", 1),
    ("dots", 0),
    ("emph", 1),
    ("end", 1),
    ("epsilon", 0),
    ("eqref", 1),
    ("eta", 0),
    ("footnote", 1),
    ("frac", 2),
    ("Gamma", 0),
    ("gamma", 0),
    ("geq", 0),
    ("Gls", 1),
    ("gls", 1),
    ("Glspl", 1),
    ("glspl", 1),
    ("hfill", 0),
    ("hline", 0),
    ("href", 2),
    ("hspace", 1),
    ("in", 0),
    ("include", 1),
    ("includegraphics", 1),
    ("includepdf", 1),
    ("infty", 0),
    ("input", 1),
    ("int", 0),
    ("item", 0),
    ("label", 1),
    ("Lambda", 0),
    ("lambda", 0),
    ("langle", 0),
    ("LaTeX", 0),
    ("ldots", 0),
    ("left", 0),
    ("leq", 0),
    ("lim", 0),
    ("linewidth", 0),
    ("lstinline", 1),
    ("lstinputlisting", 1),
    ("makeglossaries", 0),
    ("maketitle", 0),
    ("mathbb", 1),
    ("mathbf", 1),
    ("mathcal", 1),
    ("mathrm", 1),
    ("medskip", 0),
    ("mu", 0),
    ("nabla", 0),
    ("neq", 0),
    ("newacronym", 3),
    ("newcommand", 2),
    ("newglossaryentry", 2),
    ("newpage", 0),
    ("noindent", 0),
    ("nu", 0),
    ("num", 1),
    ("Omega", 0),
    ("omega", 0),
    ("operatorname", 1),
    ("pageref", 1),
    ("paragraph", 1),
    ("parencite", 1),
    ("partial", 0),
    ("Phi", 0),
    ("phi", 0),
    ("Pi", 0),
    ("pi", 0),
    ("printbibliography", 0),
    ("printglossaries", 0),
    ("printglossary", 0),
    ("prod", 0),
    ("psi", 0),
    ("qquad", 0),
    ("qty", 2),
    ("quad", 0),
    ("rangle", 0),
    ("ref", 1),
    ("renewcommand", 2),
    ("rho", 0),
    ("right", 0),
    ("section", 1),
    ("SI", 2),
    ("si", 1),
    ("Sigma", 0),
    ("sigma", 0),
    ("smallskip", 0),
    ("sqrt", 1),
    ("subparagraph", 1),
    ("subsection", 1),
    ("subsubsection", 1),
    ("sum", 0),
    ("tableofcontents", 0),
    ("tau", 0),
    ("TeX", 0),
    ("text", 1),
    ("textbf", 1),
    ("textcite", 1),
    ("textit", 1),
    ("textsc", 1),
    ("texttt", 1),
    ("textwidth", 0),
    ("Theta", 0),
    ("theta", 0),
    ("times", 0),
    ("title", 1),
    ("to", 0),
    ("underline", 1),
    ("unit", 1),
    ("url", 1),
    ("usepackage", 1),
    ("varepsilon", 0),
    ("varphi", 0),
    ("vdots", 0),
    ("vspace", 1),
    ("xi", 0),
    ("zeta", 0),
];

const ENVIRONMENTS: &[&str] = &[
    "abstract",
    "align",
    "align*",
    "alignat",
    "array",
    "bmatrix",
    "cases",
    "center",
    "description",
    "document",
    "enumerate",
    "equation",
    "equation*",
    "figure",
    "figure*",
    "flushleft",
    "flushright",
    "frame",
    "gather",
    "gather*",
    "itemize",
    "lstlisting",
    "matrix",
    "minipage",
    "multline",
    "pmatrix",
    "proof",
    "quotation",
    "quote",
    "split",
    "subequations",
    "table",
    "table*",
    "tabular",
    "tabularx",
    "thebibliography",
    "theorem",
    "tikzpicture",
    "verbatim",
    "vmatrix",
];

const REF_COMMANDS: &[&str] = &[
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "cref",
    "Cref",
    "nameref",
    "vref",
    "labelcref",
];

/// Up to `n` consecutive `{…}` groups at the start of `s`.
fn groups(mut s: &str, n: usize) -> Vec<&str> {
    let mut out = Vec::new();
    while out.len() < n {
        let Some(g) = group(s) else { break };
        out.push(g);
        let t = s.trim_start();
        s = &t[g.len() + 2..];
    }
    out
}

/// Commands of the `glossaries` package whose argument is an entry key (`\gls{api}`).
fn is_glossary_command(name: &str) -> bool {
    let base = name.strip_suffix("pl").unwrap_or(name);
    matches!(
        base.to_ascii_lowercase().as_str(),
        "gls"
            | "glstext"
            | "glsfirst"
            | "glsname"
            | "glssymbol"
            | "glsdesc"
            | "glsentryname"
            | "glsentrytext"
            | "glsentrydesc"
            | "glsentryshort"
            | "glsentrylong"
            | "glslink"
            | "glsadd"
            | "glsreset"
            | "glsunset"
            | "acrshort"
            | "acrlong"
            | "acrfull"
            | "acs"
            | "acl"
            | "acf"
            | "ac"
            | "glsxtrshort"
            | "glsxtrlong"
            | "glsxtrfull"
    )
}

fn is_cite_command(name: &str) -> bool {
    let n = name.trim_end_matches('*');
    matches!(
        n,
        "cite"
            | "citep"
            | "citet"
            | "citealp"
            | "citealt"
            | "citeauthor"
            | "citeyear"
            | "nocite"
            | "autocite"
            | "parencite"
            | "textcite"
            | "footcite"
            | "smartcite"
            | "Cite"
            | "Parencite"
            | "Textcite"
            | "Autocite"
            | "fullcite"
            | "supercite"
    )
}

impl ProjectIndex {
    /// Indexes the files reachable from `root` (open buffers first, via `sources`).
    pub fn build(root: &Path, sources: &dyn SourceProvider) -> Self {
        let base = root.parent().unwrap_or(Path::new("")).to_path_buf();
        let mut index = ProjectIndex::default();
        let mut seen = HashSet::new();
        let mut bibs = Vec::new();
        index.walk(root, &base, sources, &mut seen, &mut bibs, 0);
        for bib in bibs {
            if let Some(text) = sources.source(&bib) {
                index.add_bib(&text);
            }
        }
        index
    }

    fn walk(
        &mut self,
        file: &Path,
        base: &Path,
        sources: &dyn SourceProvider,
        seen: &mut HashSet<PathBuf>,
        bibs: &mut Vec<PathBuf>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH || !seen.insert(file.to_path_buf()) {
            return;
        }
        let Some(src) = sources.source(file) else {
            return;
        };
        let display = file
            .strip_prefix(base)
            .unwrap_or(file)
            .to_string_lossy()
            .into_owned();
        for (idx, raw) in src.lines().enumerate() {
            let line = strip_comment(raw);
            let mut rest = line;
            while let Some(pos) = rest.find('\\') {
                rest = &rest[pos + 1..];
                let len = rest
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                let name = &rest[..len];
                let after = rest[len..].strip_prefix('*').unwrap_or(&rest[len..]);
                match name {
                    "label" => {
                        if let Some(l) = group(after) {
                            self.labels
                                .insert(l.trim().to_string(), format!("{display}:{}", idx + 1));
                        }
                    }
                    "newcommand"
                    | "renewcommand"
                    | "providecommand"
                    | "DeclareMathOperator"
                    | "DeclareRobustCommand" => {
                        if let Some((cmd, args)) = defined_command(after) {
                            self.commands.insert(cmd.to_string(), args);
                        }
                    }
                    "newenvironment" | "renewenvironment" | "newtheorem" => {
                        if let Some(env) = group(after) {
                            let env = env.trim().to_string();
                            if !self.environments.contains(&env) {
                                self.environments.push(env);
                            }
                        }
                    }
                    "bibliography" | "addbibresource" => {
                        if let Some(arg) = group(skip_optional(after)) {
                            for name in arg.split(',') {
                                let p = base.join(name.trim());
                                let p = if p.extension().is_some_and(|e| e == "bib") {
                                    p
                                } else {
                                    p.with_extension("bib")
                                };
                                bibs.push(p);
                            }
                        }
                    }
                    "newacronym" | "newabbreviation" => {
                        let args = groups(skip_optional(after), 3);
                        if let [key, short, rest @ ..] = args.as_slice() {
                            let detail = match rest.first() {
                                Some(long) => format!("{} – {}", short.trim(), long.trim()),
                                None => short.trim().to_string(),
                            };
                            self.glossary.insert(key.trim().to_string(), detail);
                        }
                    }
                    "newglossaryentry" => {
                        if let [key, fields] = groups(after, 2).as_slice() {
                            let name = fields
                                .split(',')
                                .find_map(|f| {
                                    let (k, v) = f.split_once('=')?;
                                    (k.trim() == "name")
                                        .then(|| v.trim().trim_matches(['{', '}']).to_string())
                                })
                                .unwrap_or_default();
                            self.glossary.insert(key.trim().to_string(), name);
                        }
                    }
                    "loadglsentries" => {
                        if let Some(arg) = group(skip_optional(after)) {
                            let child = resolve_include(base, arg);
                            self.walk(&child, base, sources, seen, bibs, depth + 1);
                        }
                    }
                    "bibitem" => {
                        if let Some(key) = group(skip_optional(after)) {
                            self.citations.insert(key.trim().to_string(), String::new());
                        }
                    }
                    "input" | "include" | "subfile" => {
                        if let Some(arg) = group(after) {
                            let child = resolve_include(base, arg);
                            self.walk(&child, base, sources, seen, bibs, depth + 1);
                        }
                    }
                    _ => {}
                }
                rest = after;
            }
        }
    }

    /// Reads entry keys and titles from BibTeX/BibLaTeX source.
    pub fn add_bib(&mut self, text: &str) {
        let mut rest = text;
        while let Some(at) = rest.find('@') {
            rest = &rest[at + 1..];
            let Some(open) = rest.find(['{', '(']) else {
                break;
            };
            let kind = rest[..open].trim().to_ascii_lowercase();
            rest = &rest[open + 1..];
            if matches!(kind.as_str(), "comment" | "string" | "preamble")
                || kind.contains(char::is_whitespace)
            {
                continue;
            }
            let Some(comma) = rest.find(',') else {
                break;
            };
            let key = rest[..comma].trim();
            if key.is_empty() || key.contains(['\n', '{', '}']) {
                continue;
            }
            // Title: first `title = {…}` or `"…"` before the next entry.
            let entry_end = rest.find("\n@").unwrap_or(rest.len());
            let entry = &rest[..entry_end];
            let title = find_field(entry, "title").unwrap_or_default();
            self.citations.insert(key.to_string(), title);
            rest = &rest[comma..];
        }
    }
}

/// Parses `{\\name}[n]…` or `\\name[n]…` after `\\newcommand`; returns name and argument count.
fn defined_command(after: &str) -> Option<(&str, u32)> {
    let t = after.trim_start();
    let (name, rest) = if let Some(g) = group(t) {
        let end = t.find('}')? + 1;
        (g.trim().strip_prefix('\\')?, &t[end..])
    } else {
        let s = t.strip_prefix('\\')?;
        let n = s
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(s.len());
        (&s[..n], &s[n..])
    };
    if name.is_empty() {
        return None;
    }
    let args = rest
        .trim_start()
        .strip_prefix('[')
        .and_then(|r| r.split(']').next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    Some((name, args))
}

fn find_field(entry: &str, field: &str) -> Option<String> {
    let lower = entry.to_ascii_lowercase();
    let mut search = 0;
    while let Some(p) = lower[search..].find(field) {
        let at = search + p;
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric();
        let after = entry[at + field.len()..].trim_start();
        if before_ok && let Some(value) = after.strip_prefix('=') {
            let value = value.trim_start();
            let text = if value.starts_with('{') {
                group(value).map(str::to_string)
            } else if let Some(v) = value.strip_prefix('"') {
                v.split('"').next().map(str::to_string)
            } else {
                None
            }?;
            let clean: String = text.chars().filter(|c| *c != '{' && *c != '}').collect();
            return Some(clean.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        search = at + field.len();
    }
    None
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn rank<'a>(prefix: &str, candidates: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let lower = prefix.to_lowercase();
    // 0: same-case prefix, 1: prefix ignoring case, 2: contains
    let mut scored: Vec<(u8, &str)> = candidates
        .filter_map(|c| {
            if c.starts_with(prefix) {
                Some((0, c))
            } else if c.to_lowercase().starts_with(&lower) {
                Some((1, c))
            } else if !prefix.is_empty() && c.to_lowercase().contains(&lower) {
                Some((2, c))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by_key(|&(class, c)| (class, c.len(), c));
    scored.dedup_by_key(|&mut (_, c)| c);
    scored.into_iter().take(MAX_ITEMS).map(|(_, c)| c).collect()
}

/// Completions for the cursor at the end of `before` (the current line up to the cursor).
pub fn complete(before: &str, index: &ProjectIndex) -> Option<Completion> {
    // Inside the braces of \ref{…}, \cite{…}, \begin{…}?
    if let Some(open) = before.rfind('{')
        && !before[open..].contains('}')
    {
        let head = &before[..open];
        let head = head.trim_end_matches(|c: char| c == ']' || c == '[' || c.is_whitespace());
        let head = match head.rfind('[') {
            // skip an optional argument like \cite[p.~3]{
            Some(p) if before[..open].trim_end().ends_with(']') => &head[..p],
            _ => head,
        };
        if let Some(slash) = head.rfind('\\') {
            let cmd = &head[slash + 1..];
            let arg = &before[open + 1..];
            // For lists (\cite{a,b}) only the last key is replaced.
            let key_start = arg.rfind(',').map_or(0, |p| p + 1);
            let partial = arg[key_start..].trim_start();
            let start = utf16_len(&before[..before.len() - partial.len()]);

            let items: Vec<Item> = if REF_COMMANDS.contains(&cmd) {
                rank(partial, index.labels.keys().map(String::as_str))
                    .into_iter()
                    .map(|l| Item {
                        label: l.to_string(),
                        detail: index.labels[l].clone(),
                        insert: l.to_string(),
                        cursor_back: 0,
                        kind: Kind::Label,
                    })
                    .collect()
            } else if is_cite_command(cmd) {
                rank(partial, index.citations.keys().map(String::as_str))
                    .into_iter()
                    .map(|k| Item {
                        label: k.to_string(),
                        detail: index.citations[k].clone(),
                        insert: k.to_string(),
                        cursor_back: 0,
                        kind: Kind::Citation,
                    })
                    .collect()
            } else if is_glossary_command(cmd) {
                rank(partial, index.glossary.keys().map(String::as_str))
                    .into_iter()
                    .map(|k| Item {
                        label: k.to_string(),
                        detail: index.glossary[k].clone(),
                        insert: k.to_string(),
                        cursor_back: 0,
                        kind: Kind::Glossary,
                    })
                    .collect()
            } else if cmd == "begin" || cmd == "end" {
                let envs = ENVIRONMENTS
                    .iter()
                    .copied()
                    .chain(index.environments.iter().map(String::as_str));
                rank(partial, envs)
                    .into_iter()
                    .map(|e| Item {
                        label: e.to_string(),
                        detail: String::new(),
                        insert: format!("{e}}}"),
                        cursor_back: 0,
                        kind: Kind::Environment,
                    })
                    .collect()
            } else {
                return None;
            };
            return Some(Completion { start, items });
        }
    }

    // A command name being typed: \sec|
    let slash = before.rfind('\\')?;
    let partial = &before[slash + 1..];
    if !partial.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut args: BTreeMap<&str, u32> = COMMANDS.iter().map(|(n, a)| (*n, *a)).collect();
    for (n, a) in &index.commands {
        args.insert(n.as_str(), *a);
    }
    let items = rank(partial, args.keys().copied())
        .into_iter()
        .filter(|n| *n != partial || args[n] > 0)
        .map(|n| {
            let a = args[n];
            let user = index.commands.contains_key(n);
            Item {
                label: format!("\\{n}"),
                detail: if user {
                    "defined in project".into()
                } else if a > 0 {
                    "{…}".repeat(a as usize)
                } else {
                    String::new()
                },
                insert: format!("\\{n}{}", "{}".repeat(a as usize)),
                cursor_back: if a > 0 { 2 * a - 1 } else { 0 },
                kind: Kind::Command,
            }
        })
        .collect();
    Some(Completion {
        start: utf16_len(&before[..slash]),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Files(HashMap<PathBuf, String>);
    impl SourceProvider for Files {
        fn source(&self, path: &Path) -> Option<String> {
            self.0.get(path).cloned()
        }
    }

    fn index() -> ProjectIndex {
        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/p/main.tex"),
            "\\documentclass{article}\n\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand\\norm[1]{\\lVert#1\\rVert}\n\\newenvironment{note}{}{}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\input{chap}\n\\bibliography{refs}\n\\end{document}\n".to_string(),
        );
        files.insert(
            PathBuf::from("/p/chap.tex"),
            "% \\label{commented}\n\\begin{equation}\\label{eq:gauss}\\end{equation}\n".to_string(),
        );
        files.insert(
            PathBuf::from("/p/refs.bib"),
            "@book{knuth1984,\n  title = {The {\\TeX}book},\n  year = 1984\n}\n@comment{ignored,}\n@article{lamport94, title = \"LaTeX: A Document Preparation System\"}\n".to_string(),
        );
        ProjectIndex::build(Path::new("/p/main.tex"), &Files(files))
    }

    #[test]
    fn indexes_project() {
        let i = index();
        assert_eq!(
            i.labels.get("sec:a").map(String::as_str),
            Some("main.tex:6")
        );
        assert_eq!(
            i.labels.get("eq:gauss").map(String::as_str),
            Some("chap.tex:2")
        );
        assert!(!i.labels.contains_key("commented"));
        assert_eq!(i.commands.get("R"), Some(&0));
        assert_eq!(i.commands.get("norm"), Some(&1));
        assert_eq!(i.environments, vec!["note".to_string()]);
        assert_eq!(
            i.citations.get("knuth1984").map(String::as_str),
            Some("The \\TeXbook")
        );
        assert!(i.citations.contains_key("lamport94"));
        assert!(!i.citations.contains_key("ignored"));
    }

    #[test]
    fn completes_refs_cites_and_environments() {
        let i = index();
        let c = complete("see \\ref{eq", &i).unwrap();
        assert_eq!(c.start, 9);
        assert_eq!(c.items[0].insert, "eq:gauss");

        let c = complete("\\cite[p.~3]{knuth1984, lam", &i).unwrap();
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].label, "lamport94");
        assert_eq!(c.start, "\\cite[p.~3]{knuth1984, ".len());

        let c = complete("\\begin{ite", &i).unwrap();
        assert_eq!(c.items[0].insert, "itemize}");
        let c = complete("\\begin{no", &i).unwrap();
        assert!(c.items.iter().any(|x| x.label == "note"));
        assert!(complete("\\textbf{bo", &i).is_none());
    }

    #[test]
    fn completes_commands_with_placeholders() {
        let i = index();
        let c = complete("text \\sec", &i).unwrap();
        assert_eq!(c.start, 5);
        assert_eq!(c.items[0].label, "\\section");
        assert_eq!(c.items[0].insert, "\\section{}");
        assert_eq!(c.items[0].cursor_back, 1);

        let c = complete("\\te", &i).unwrap();
        assert_eq!(c.items[0].label, "\\text", "same case first");

        let c = complete("\\fr", &i).unwrap();
        assert_eq!(c.items[0].insert, "\\frac{}{}");
        assert_eq!(c.items[0].cursor_back, 3);

        let c = complete("\\nor", &i).unwrap();
        assert_eq!(c.items[0].label, "\\norm");
        assert_eq!(c.items[0].detail, "defined in project");
        assert!(complete("plain text", &i).is_none());
        // malformed definitions are ignored instead of panicking
        let mut odd = ProjectIndex::default();
        let files = Files(HashMap::from([(
            PathBuf::from("/q.tex"),
            "\\newcommand\n\\newcommand{}\\newcommandä".to_string(),
        )]));
        odd.walk(
            Path::new("/q.tex"),
            Path::new("/"),
            &files,
            &mut HashSet::new(),
            &mut Vec::new(),
            0,
        );
        assert!(odd.commands.is_empty());
    }

    #[test]
    fn completes_glossary_keys() {
        let files = Files(HashMap::from([
            (
                PathBuf::from("/g/main.tex"),
                "\\input{glossary}\n\\begin{document}\\gls{api}\\end{document}".to_string(),
            ),
            (
                PathBuf::from("/g/glossary.tex"),
                "\\makeglossaries\n\\newacronym{api}{API}{Application Programming Interface}\n\\newacronym[longplural={x}]{tcp}{TCP}{Transmission {Control} Protocol}\n\\newglossaryentry{latex}{name={LaTeX}, description={ein Satzsystem}}\n".to_string(),
            ),
        ]));
        let i = ProjectIndex::build(Path::new("/g/main.tex"), &files);
        assert_eq!(
            i.glossary.get("api").map(String::as_str),
            Some("API – Application Programming Interface")
        );
        assert_eq!(
            i.glossary.get("tcp").map(String::as_str),
            Some("TCP – Transmission {Control} Protocol")
        );
        assert_eq!(i.glossary.get("latex").map(String::as_str), Some("LaTeX"));

        for typed in [
            "\\gls{a",
            "\\Glspl{a",
            "\\acrshort{a",
            "\\acrfull{a",
            "\\glslink{a",
        ] {
            let c = complete(typed, &i).unwrap_or_else(|| panic!("{typed}"));
            assert_eq!(c.items[0].label, "api", "{typed}");
            assert_eq!(c.items[0].kind, Kind::Glossary);
        }
        let c = complete("\\gls{", &i).unwrap();
        assert_eq!(c.items.len(), 3);
    }

    #[test]
    fn utf16_columns() {
        let i = index();
        let c = complete("Größe \\sec", &i).unwrap();
        assert_eq!(c.start, 6);
    }
}
