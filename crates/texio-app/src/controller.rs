//! `AppController`: application-wide state exposed to QML (settings for now).

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use texio_core::settings::{ColorScheme, EngineChoice, Settings};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, app_version, cxx_name = "appVersion")]
        #[qproperty(QString, color_scheme, cxx_name = "colorScheme")]
        #[qproperty(bool, reduce_motion, cxx_name = "reduceMotion")]
        #[qproperty(bool, live_preview, cxx_name = "livePreview")]
        #[qproperty(i32, editor_font_size, cxx_name = "editorFontSize")]
        #[qproperty(QString, engine)]
        /// Typing pause before the live preview rebuilds.
        #[qproperty(i32, live_debounce_ms, cxx_name = "liveDebounceMs")]
        /// Real-time preview: show every keystroke at once …
        #[qproperty(bool, realtime)]
        /// … and replace it with an exact build when typing stops for `exactDelayMs`.
        #[qproperty(bool, exact_pass, cxx_name = "exactPass")]
        #[qproperty(i32, exact_delay_ms, cxx_name = "exactDelayMs")]
        /// The preview has a window of its own.
        #[qproperty(bool, preview_detached, cxx_name = "previewDetached")]
        /// Look for new versions (see update_ops.rs).
        #[qproperty(bool, check_updates, cxx_name = "checkUpdates")]
        /// Ask the git remote of a project for new commits when it is opened.
        #[qproperty(bool, check_remote, cxx_name = "checkRemote")]
        /// A newer version to tell the user about, or "".
        #[qproperty(QString, available_update, cxx_name = "availableUpdate")]
        /// Dev aid: when set (env `TEXIO_SCREENSHOT`), QML saves a window capture there and quits.
        #[qproperty(QString, screenshot_path, cxx_name = "screenshotPath")]
        /// Dev aid: env `TEXIO_SELFTEST=1` runs the scripted UI self-test and exits.
        #[qproperty(bool, self_test, cxx_name = "selfTest")]
        /// Which self-test runs: the value of `TEXIO_SELFTEST` (`1`, `thesis` or `realtime`).
        #[qproperty(QString, self_test_suite, cxx_name = "selfTestSuite")]
        /// Folder or file given on the command line (`texio <path>`), absolute.
        #[qproperty(QString, startup_path, cxx_name = "startupPath")]
        type AppController = super::AppControllerRust;

        /// Writes the current settings to the user's config file.
        #[qinvokable]
        #[cxx_name = "saveSettings"]
        fn save_settings(self: Pin<&mut AppController>) -> bool;

        /// Whether `program` (e.g. "latexmk", "tectonic") is on PATH.
        #[qinvokable]
        #[cxx_name = "programAvailable"]
        fn program_available(self: &AppController, program: &QString) -> bool;

        /// Whether everything the real-time preview needs is installed.
        #[qinvokable]
        #[cxx_name = "realtimeAvailable"]
        fn realtime_available(self: &AppController) -> bool;

        #[qinvokable]
        #[cxx_name = "updateUrl"]
        fn update_url(self: &AppController) -> QString;

        #[qinvokable]
        #[cxx_name = "updateAnswered"]
        fn update_answered(self: Pin<&mut AppController>, body: &QString);

        #[qinvokable]
        #[cxx_name = "dismissUpdate"]
        fn dismiss_update(self: Pin<&mut AppController>);

        #[qinvokable]
        #[cxx_name = "refreshUpdate"]
        fn refresh_update(self: Pin<&mut AppController>);

        /// The page of the release that is announced.
        #[qinvokable]
        #[cxx_name = "releasePage"]
        fn release_page(self: &AppController) -> QString;
    }
}

pub struct AppControllerRust {
    app_version: QString,
    color_scheme: QString,
    reduce_motion: bool,
    live_preview: bool,
    editor_font_size: i32,
    engine: QString,
    live_debounce_ms: i32,
    realtime: bool,
    exact_pass: bool,
    exact_delay_ms: i32,
    preview_detached: bool,
    check_updates: bool,
    check_remote: bool,
    available_update: QString,
    screenshot_path: QString,
    startup_path: QString,
    self_test: bool,
    self_test_suite: QString,
    pub(crate) settings: Settings,
}

pub(crate) fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("texio").join("settings.toml"))
}

fn scheme_name(s: ColorScheme) -> &'static str {
    match s {
        ColorScheme::System => "system",
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
    }
}

fn engine_name(e: EngineChoice) -> &'static str {
    match e {
        EngineChoice::Pdflatex => "pdflatex",
        EngineChoice::Xelatex => "xelatex",
        EngineChoice::Lualatex => "lualatex",
        EngineChoice::Tectonic => "tectonic",
    }
}

impl Default for AppControllerRust {
    fn default() -> Self {
        let settings = settings_path()
            .map(|p| {
                Settings::load(&p).unwrap_or_else(|e| {
                    eprintln!("texio: {e}; using default settings");
                    Settings::default()
                })
            })
            .unwrap_or_default();
        Self {
            app_version: QString::from(env!("CARGO_PKG_VERSION")),
            // `TEXIO_COLOR_SCHEME` overrides the stored scheme (handy for screenshots).
            color_scheme: QString::from(
                std::env::var("TEXIO_COLOR_SCHEME")
                    .unwrap_or_else(|_| scheme_name(settings.color_scheme).to_owned())
                    .as_str(),
            ),
            reduce_motion: settings.reduce_motion,
            live_preview: settings.live_preview,
            editor_font_size: settings.editor_font_size as i32,
            engine: QString::from(engine_name(settings.engine)),
            live_debounce_ms: settings.live_debounce_ms.min(5000) as i32,
            realtime: settings.realtime,
            exact_pass: settings.exact_pass,
            exact_delay_ms: settings.exact_delay_ms.min(10_000) as i32,
            preview_detached: settings.preview_detached,
            check_updates: settings.check_updates,
            check_remote: settings.check_remote,
            available_update: crate::update_ops::to_announce(&settings),
            screenshot_path: QString::from(
                std::env::var("TEXIO_SCREENSHOT")
                    .unwrap_or_default()
                    .as_str(),
            ),
            startup_path: QString::from(
                std::env::args_os()
                    .nth(1)
                    .map(PathBuf::from)
                    .map(|p| std::path::absolute(&p).unwrap_or(p))
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
                    .as_str(),
            ),
            self_test: std::env::var_os("TEXIO_SELFTEST").is_some(),
            self_test_suite: QString::from(
                std::env::var("TEXIO_SELFTEST").unwrap_or_default().as_str(),
            ),
            settings,
        }
    }
}

impl qobject::AppController {
    fn program_available(&self, program: &QString) -> bool {
        texio_build::runner::find_program(&program.to_string()).is_some()
    }

    fn realtime_available(&self) -> bool {
        crate::realtime::available()
    }

    fn save_settings(mut self: Pin<&mut Self>) -> bool {
        let scheme = match self.color_scheme().to_string().as_str() {
            "light" => ColorScheme::Light,
            "dark" => ColorScheme::Dark,
            _ => ColorScheme::System,
        };
        let engine = match self.engine().to_string().as_str() {
            "xelatex" => EngineChoice::Xelatex,
            "lualatex" => EngineChoice::Lualatex,
            "tectonic" => EngineChoice::Tectonic,
            _ => EngineChoice::Pdflatex,
        };
        let Some(path) = settings_path() else {
            return false;
        };
        // Start from the file on disk: the workspace stores `last_folder` there too.
        let on_disk = Settings::load(&path).unwrap_or_else(|_| self.rust().settings.clone());
        let settings = Settings {
            color_scheme: scheme,
            reduce_motion: *self.reduce_motion(),
            live_preview: *self.live_preview(),
            editor_font_size: (*self.editor_font_size()).clamp(8, 48) as u32,
            engine,
            live_debounce_ms: (*self.live_debounce_ms()).clamp(0, 5000) as u64,
            realtime: *self.realtime(),
            exact_pass: *self.exact_pass(),
            exact_delay_ms: (*self.exact_delay_ms()).clamp(300, 10_000) as u64,
            preview_detached: *self.preview_detached(),
            check_updates: *self.check_updates(),
            check_remote: *self.check_remote(),
            ..on_disk
        };
        match settings.save(&path) {
            Ok(()) => {
                self.as_mut().rust_mut().settings = settings;
                true
            }
            Err(e) => {
                eprintln!("texio: {e}");
                false
            }
        }
    }
}
