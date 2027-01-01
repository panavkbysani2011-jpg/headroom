//! Which apps use the microphone or the camera now, and which did before. Windows writes it down for its own privacy
//! page. Only times and names are read, never sound or pictures.

use crate::registry::{key_names, long};
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

const PLACE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
const TO_1970: u64 = 11_644_473_600;

#[derive(Clone, Debug, PartialEq)]
pub struct Listened {
    /// The file name in small letters without ".exe", or the name of an app from the Store.
    pub app: String,
    pub store: bool,
    pub camera: bool,
    /// Seconds since 1970.
    pub from: u64,
    /// `None` while it goes on.
    pub until: Option<u64>,
}

/// "C:#Program Files#App#app.exe" or "Maker.App_8wekyb3d8bbwe".
fn name(key: &str, store: bool) -> String {
    if store {
        return headroom_core::startup::store_name(key);
    }
    crate::app_name(key.rsplit('#').next().unwrap_or(key))
}

/// All of them, the newest first.
pub fn listened() -> Vec<Listened> {
    let mut all = Vec::new();
    for (part, camera) in [("microphone", false), ("webcam", true)] {
        for (folder, store) in [
            (format!(r"{PLACE}\{part}"), true),
            (format!(r"{PLACE}\{part}\NonPackaged"), false),
        ] {
            for key in key_names(HKEY_CURRENT_USER, &folder) {
                if key == "NonPackaged" {
                    continue;
                }
                let own = format!(r"{folder}\{key}");
                let time = |value| {
                    let ticks = long(HKEY_CURRENT_USER, &own, value)?;
                    Some((ticks / 10_000_000).saturating_sub(TO_1970))
                };
                let Some(from) = time("LastUsedTimeStart").filter(|t| *t > 0) else {
                    continue;
                };
                all.push(Listened {
                    app: name(&key, store),
                    store,
                    camera,
                    from,
                    until: time("LastUsedTimeStop").filter(|t| *t > 0),
                });
            }
        }
    }
    all.sort_by_key(|l| {
        (
            l.until.is_some(),
            std::cmp::Reverse(l.until.unwrap_or(l.from)),
        )
    });
    all
}

/// Apps that use the microphone or the camera at this moment. An app that crashed never says that it stopped, so it
/// has to be running, or for one from the Store the note has to be from the last hours.
pub fn on_air(now: u64) -> Vec<String> {
    let running = std::cell::LazyCell::new(|| crate::running().unwrap_or_default());
    let mut names: Vec<String> = listened()
        .into_iter()
        .take_while(|l| l.until.is_none())
        .filter(|l| {
            if l.store {
                now.saturating_sub(l.from) < 6 * 3600
            } else {
                running.contains(&l.app)
            }
        })
        .map(|l| l.app)
        .collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_key() {
        assert_eq!(name("C:#Program Files#Sample#Sample.exe", false), "sample");
        assert!(!name("Maker.Sample_8wekyb3d8bbwe", true).is_empty());
    }

    #[test]
    fn what_windows_wrote_down_makes_sense() {
        for one in listened() {
            assert!(one.from > 1_400_000_000 && !one.app.is_empty());
            assert!(one.until.is_none_or(|u| u >= one.from), "{}", one.from);
        }
        let _ = on_air(0);
    }
}
