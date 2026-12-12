//! Notice of a new version. QML asks GitHub (it brings the network code along); what to ask,
//! what the answer means and what was dismissed is decided here.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use texio_core::{Settings, update};

use crate::controller::{qobject, settings_path};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/jakld/texio/releases/latest";
/// Dev aid: another address to ask, for the self-test.
const URL_VAR: &str = "TEXIO_UPDATE_URL";

/// The version to tell the user about, or "".
pub fn to_announce(settings: &Settings) -> QString {
    let found = settings
        .latest_version
        .as_deref()
        .and_then(|v| update::newer(v, CURRENT))
        .filter(|_| settings.check_updates)
        .filter(|v| settings.dismissed_version.as_ref() != Some(v));
    QString::from(found.unwrap_or_default().as_str())
}

impl qobject::AppController {
    /// The address to ask now; empty if it is too early or switched off.
    pub fn update_url(&self) -> QString {
        let test = std::env::var(URL_VAR).ok();
        // other self-tests and screenshots stay off the network
        let scripted = *self.self_test() || !self.screenshot_path().is_empty();
        let settings = stored().unwrap_or_default();
        if !*self.check_updates()
            || (scripted && test.is_none())
            || !update::due(settings.update_checked_at, update::now())
        {
            return QString::default();
        }
        QString::from(test.as_deref().unwrap_or(LATEST))
    }

    /// GitHub answered: `body` describes the latest release, or is empty if it refused.
    pub fn update_answered(self: Pin<&mut Self>, body: &QString) {
        let tag = serde_json::from_str::<serde_json::Value>(&body.to_string())
            .ok()
            .and_then(|release| Some(release.get("tag_name")?.as_str()?.to_owned()));
        self.change_stored(|s| {
            s.update_checked_at = update::now();
            if let Some(tag) = tag {
                s.latest_version = update::newer(&tag, CURRENT);
            }
        });
    }

    /// Not again for this version.
    pub fn dismiss_update(self: Pin<&mut Self>) {
        let version = self.available_update().to_string();
        self.change_stored(|s| s.dismissed_version = Some(version));
    }

    /// Follows the switch in the settings.
    pub fn refresh_update(mut self: Pin<&mut Self>) {
        let mut settings = stored().unwrap_or_default();
        settings.check_updates = *self.check_updates();
        self.as_mut().set_available_update(to_announce(&settings));
    }

    pub fn release_page(&self) -> QString {
        QString::from(
            format!(
                "{}/releases/tag/v{}",
                env!("CARGO_PKG_REPOSITORY"),
                self.available_update()
            )
            .as_str(),
        )
    }

    fn change_stored(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Settings)) {
        // (a file that cannot be read is left alone; the notice then lasts for this session)
        let on_disk = stored();
        let readable = on_disk.is_some();
        let mut settings = on_disk.unwrap_or_default();
        change(&mut settings);
        if let Some(path) = settings_path().filter(|_| readable)
            && let Err(e) = settings.save(&path)
        {
            eprintln!("texio: {e}");
        }
        settings.check_updates = *self.check_updates();
        self.as_mut().set_available_update(to_announce(&settings));
        self.rust_mut().settings = settings;
    }
}

/// The settings as they are on disk: the workspace writes there too.
fn stored() -> Option<Settings> {
    Settings::load(&settings_path()?).ok()
}
