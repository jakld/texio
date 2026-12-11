//! TeX engines and the command lines used to drive them.

use std::path::Path;

use texio_core::settings::EngineChoice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Pdflatex,
    Xelatex,
    Lualatex,
    Tectonic,
}

/// Extra latexmk rules for steps latexmk does not know by itself: `makeglossaries` for the
/// `glossaries` package (main glossary and acronyms). latexmk only runs a rule when its source
/// file (`.glo`, `.acn`) exists, so documents without glossaries are unaffected. Rules from the
/// project's own latexmkrc for the same extensions take precedence, since `-e` code runs after
/// the rc files and `add_cus_dep` replaces existing rules; we therefore only add ours when none
/// exists.
pub const LATEXMK_RULES: &str = concat!(
    "unless (grep { $_ =~ /^(glo|acn) / } @cus_dep_list) {",
    " add_cus_dep('glo', 'gls', 0, 'texio_makeglossaries');",
    " add_cus_dep('acn', 'acr', 0, 'texio_makeglossaries');",
    " $clean_ext .= ' acr acn alg glo gls glg ist';",
    "}",
    " sub texio_makeglossaries {",
    " my ($base, $path) = fileparse($_[0]);",
    " return system('makeglossaries', '-d', $path, $base);",
    " }",
);

/// Makes latexmk load the checkpoint hook (`regions::HOOK`) before the document. Only `%S` is
/// replaced, so options from the project's own latexmkrc (`-shell-escape` …) stay.
pub const LATEXMK_HOOK: &str = concat!(
    "foreach ($latex, $pdflatex, $lualatex, $xelatex) { s/%S/%P/g; }",
    " $pre_tex_code = '\\input{texio-hook.tex}';",
);

/// A full build runs latexmk (all passes, bibliography); a live build is a single engine pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    Full,
    Live,
}

impl From<EngineChoice> for Engine {
    fn from(c: EngineChoice) -> Self {
        match c {
            EngineChoice::Pdflatex => Engine::Pdflatex,
            EngineChoice::Xelatex => Engine::Xelatex,
            EngineChoice::Lualatex => Engine::Lualatex,
            EngineChoice::Tectonic => Engine::Tectonic,
        }
    }
}

impl Engine {
    /// Parses a settings name ("pdflatex", "xelatex", "lualatex", "tectonic").
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "pdflatex" => Some(Engine::Pdflatex),
            "xelatex" => Some(Engine::Xelatex),
            "lualatex" => Some(Engine::Lualatex),
            "tectonic" => Some(Engine::Tectonic),
            _ => None,
        }
    }

    /// Name of the TeX engine binary (for Tectonic, the tectonic binary itself).
    pub fn binary(self) -> &'static str {
        match self {
            Engine::Pdflatex => "pdflatex",
            Engine::Xelatex => "xelatex",
            Engine::Lualatex => "lualatex",
            Engine::Tectonic => "tectonic",
        }
    }

    /// Whether the preamble can be dumped into a format with mylatexformat.
    /// LuaTeX and Tectonic are excluded; XeTeX works for most fontspec setups and falls back
    /// to a normal run otherwise.
    pub fn supports_preamble_format(self) -> bool {
        matches!(self, Engine::Pdflatex | Engine::Xelatex)
    }

    /// Program and arguments for building `main` into `out_dir`.
    pub fn command(self, mode: BuildMode, main: &Path, out_dir: &Path) -> (String, Vec<String>) {
        let main = main.display().to_string();
        let out = out_dir.display().to_string();
        match (self, mode) {
            (Engine::Tectonic, _) => (
                "tectonic".into(),
                vec![
                    "-X".into(),
                    "compile".into(),
                    "--synctex".into(),
                    "--keep-logs".into(),
                    "--keep-intermediates".into(),
                    "--outdir".into(),
                    out,
                    main,
                ],
            ),
            (engine, BuildMode::Full) => {
                let flag = match engine {
                    Engine::Xelatex => "-xelatex",
                    Engine::Lualatex => "-lualatex",
                    _ => "-pdf",
                };
                (
                    "latexmk".into(),
                    vec![
                        flag.into(),
                        "-e".into(),
                        LATEXMK_RULES.into(),
                        "-synctex=1".into(),
                        "-interaction=nonstopmode".into(),
                        "-file-line-error".into(),
                        format!("-outdir={out}"),
                        main,
                    ],
                )
            }
            (engine, BuildMode::Live) => (
                engine.binary().into(),
                vec![
                    "-synctex=1".into(),
                    "-interaction=nonstopmode".into(),
                    "-file-line-error".into(),
                    format!("-output-directory={out}"),
                    main,
                ],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_builds_use_latexmk_and_live_builds_the_engine() {
        let (prog, args) =
            Engine::Xelatex.command(BuildMode::Full, Path::new("m.tex"), Path::new("o"));
        assert_eq!(prog, "latexmk");
        assert!(args.contains(&"-xelatex".to_string()));
        assert_eq!(args.last().unwrap(), "m.tex");

        let (prog, args) =
            Engine::Pdflatex.command(BuildMode::Live, Path::new("m.tex"), Path::new("o"));
        assert_eq!(prog, "pdflatex");
        assert!(args.contains(&"-output-directory=o".to_string()));

        let (prog, _) =
            Engine::Tectonic.command(BuildMode::Live, Path::new("m.tex"), Path::new("o"));
        assert_eq!(prog, "tectonic");
    }
}
