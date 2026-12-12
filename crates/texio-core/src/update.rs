//! Whether a newer version of texio is out, and when to ask.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PAUSE: Duration = Duration::from_secs(24 * 60 * 60);

type Version = [u64; 3];

/// `1.2.3` or `v1.2.3`; nothing else, so that test versions are never offered.
fn parse(version: &str) -> Option<Version> {
    let version = version.trim();
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut number = || {
        let part = parts.next()?;
        let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse().ok())?
    };
    let version = [number()?, number()?, number()?];
    parts.next().is_none().then_some(version)
}

/// The version a release is tagged with, if it is newer than `current`.
pub fn newer(tag: &str, current: &str) -> Option<String> {
    let found = parse(tag)?;
    (found > parse(current)?).then(|| found.map(|n| n.to_string()).join("."))
}

/// Seconds since 1970, as kept in the settings.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Once a day is enough. A time in the future comes from a clock that was wrong.
pub fn due(checked_at: u64, now: u64) -> bool {
    now < checked_at || now - checked_at >= PAUSE.as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_newer_versions_only() {
        assert_eq!(newer("v0.1.2", "0.1.1").as_deref(), Some("0.1.2"));
        assert_eq!(newer("0.10.0", "0.9.9").as_deref(), Some("0.10.0"));
        assert_eq!(newer("v1.0.0", "0.9.9").as_deref(), Some("1.0.0"));
        for tag in [
            "v0.1.1",
            "v0.1.0",
            "v0.2.0-rc1",
            "v0.2",
            "v0.2.0.1",
            "v0.+2.0",
            "nightly",
            "",
            "v99999999999999999999.0.0",
        ] {
            assert_eq!(newer(tag, "0.1.1"), None, "{tag}");
        }
    }

    #[test]
    fn asks_once_a_day() {
        let day = PAUSE.as_secs();
        assert!(due(0, now()));
        assert!(!due(1000, 1000));
        assert!(!due(1000, 1000 + day - 1));
        assert!(due(1000, 1000 + day));
        assert!(due(1000 + day, 1000));
    }
}
