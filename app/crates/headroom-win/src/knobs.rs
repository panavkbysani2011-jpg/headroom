//! What a person turns with a key: the volume and the brightness. And opening an app of the Start menu by its name.

use crate::sound::on_own_thread;
use headroom_core::reply::{Knob, To};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::{
    Media::Audio::{
        Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
    },
    System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
    UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
        SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    },
};
use wmi::WMIConnection;

/// Turns one of them and says what it was before and is now, in percent. None if this laptop does not allow it.
pub fn turn(what: Knob, to: To) -> Option<(u8, u8)> {
    match what {
        Knob::Volume => volume(to),
        Knob::Brightness => std::thread::spawn(move || brightness(to)).join().ok()?,
    }
}

fn volume(to: To) -> Option<(u8, u8)> {
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure. No sender is
        // given, so nobody is confused.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let speaker = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let knob: IAudioEndpointVolume = speaker.Activate(CLSCTX_ALL, None)?;
            let read = || -> windows::core::Result<u8> {
                let muted = knob.GetMute()?.as_bool();
                let level = knob.GetMasterVolumeLevelScalar()?;
                Ok(if muted {
                    0
                } else {
                    (level * 100.0).round() as u8
                })
            };
            let was = read()?;
            let level = (knob.GetMasterVolumeLevelScalar()? * 100.0).round() as u8;
            // Louder than muted is what it was before somebody muted it.
            let new = if was == 0 && to == To::Up && level > 0 {
                level
            } else {
                to.from(was)
            };
            if new == 0 {
                knob.SetMute(true, std::ptr::null())?;
            } else {
                knob.SetMasterVolumeLevelScalar(f32::from(new) / 100.0, std::ptr::null())?;
                knob.SetMute(false, std::ptr::null())?;
            }
            Ok((was, read()?))
        }
    })
}

#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightness", rename_all = "PascalCase")]
struct Bright {
    current_brightness: u8,
}

#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightnessMethods")]
struct Screen {
    #[serde(rename = "__Path")]
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Set {
    timeout: u32,
    brightness: u8,
}

fn brightness(to: To) -> Option<(u8, u8)> {
    let windows = WMIConnection::with_namespace_path(r"ROOT\WMI").ok()?;
    let read = || {
        let all: Vec<Bright> = windows.query().ok()?;
        all.first().map(|b| b.current_brightness)
    };
    let was = read()?;
    // Quite dark is hard to find back from.
    let new = to.from(was).max(5);
    let screen: Screen = windows.query().ok()?.into_iter().next()?;
    let set = Set {
        timeout: 1,
        brightness: new,
    };
    windows
        .exec_instance_method::<Screen, ()>(&screen.path, "WmiSetBrightness", set)
        .ok()?;
    // The screen takes a moment, and only what it says itself counts.
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if read() == Some(new) {
            break;
        }
    }
    Some((was, read()?))
}

/// The name of an app in the Start menu, and its address there.
type Listed = (String, String);
/// Every app of the Start menu, and when they were read.
static APPS: Mutex<Option<(Instant, Vec<Listed>)>> = Mutex::new(None);
static READING: AtomicBool = AtomicBool::new(false);
/// After this time a new app may be there.
const KNOWN: Duration = Duration::from_secs(120);

/// Reads them beside everything else, if that was not done lately. It takes some tenths of a second, so it is done while
/// somebody types, and nobody ever waits for it.
pub fn know_apps() {
    let known = APPS
        .lock()
        .is_ok_and(|a| a.as_ref().is_some_and(|(at, _)| at.elapsed() < KNOWN));
    if known || READING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        read_apps();
        READING.store(false, Ordering::Relaxed);
    });
}

fn read_apps() {
    let found = on_own_thread(start_menu).unwrap_or_default();
    if let Ok(mut apps) = APPS.lock()
        && !found.is_empty()
    {
        *apps = Some((Instant::now(), found));
    }
}

fn apps() -> Vec<Listed> {
    APPS.lock()
        .ok()
        .and_then(|a| a.as_ref().map(|(_, all)| all.clone()))
        .unwrap_or_default()
}

fn start_menu() -> windows::core::Result<Vec<Listed>> {
    let mut found = Vec::new();
    // SAFETY: plain calls on objects that Windows gave us. Every text is copied and then freed the way Windows wants it.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let text = |item: &IShellItem, kind: SIGDN| -> windows::core::Result<String> {
            let text = item.GetDisplayName(kind)?;
            let copy = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0.cast()));
            Ok(copy)
        };
        loop {
            let mut one = [None];
            let mut count = 0;
            if all.Next(&mut one, Some(&mut count)).is_err() || count == 0 {
                break;
            }
            let Some(item) = one[0].take() else {
                break;
            };
            if let (Ok(name), Ok(address)) = (
                text(&item, SIGDN_NORMALDISPLAY),
                text(&item, SIGDN_PARENTRELATIVEPARSING),
            ) {
                found.push((name, address));
            }
        }
    }
    Ok(found)
}

/// The app that is meant by this name, if there surely is one: its name and address.
pub fn startable(name: &str) -> Option<(String, String)> {
    pick(name, &apps())
}

fn pick(name: &str, apps: &[(String, String)]) -> Option<(String, String)> {
    let plain = |text: &str| headroom_core::find::words(text).join(" ");
    let name = plain(name);
    if name.is_empty() {
        return None;
    }
    let ending = format!(" {name}");
    let beginning = format!("{name} ");
    // The uninstaller of an app has its name too.
    let good = |title: &str| !title.contains("uninstall");
    [
        &(|t: &str| t == name) as &dyn Fn(&str) -> bool,
        &|t| t.ends_with(&ending),
        &|t| t.starts_with(&beginning),
    ]
    .iter()
    .find_map(|fits| {
        let fitting = apps.iter().filter(|(title, _)| {
            let title = plain(title);
            good(&title) && fits(&title)
        });
        fitting.min_by_key(|(title, _)| title.len()).cloned()
    })
}

/// Opens an app by the address that `startable` gave. Anything else is refused.
pub fn start_app(address: &str) -> bool {
    let known = apps().iter().any(|(_, a)| a == address);
    known && crate::places::open_text(&format!("shell:AppsFolder\\{address}"))
}

/// As with Windows + L.
pub fn lock_laptop() -> bool {
    // SAFETY: takes nothing.
    unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() != 0 }
}

/// The tool of Windows that takes a picture of a part of the screen.
pub fn snip() -> bool {
    crate::places::open_text("ms-screenclip:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_app_is_meant_by_a_name() {
        let apps: Vec<(String, String)> = [
            "Google Chrome",
            "Uninstall Spotify",
            "Spotify",
            "Word",
            "WordPad",
            "Notepad++",
            "Settings",
        ]
        .map(|n| (n.to_string(), n.to_lowercase()))
        .to_vec();
        let get = |name: &str| pick(name, &apps).map(|(n, _)| n);
        assert_eq!(get("chrome").as_deref(), Some("Google Chrome"));
        assert_eq!(get("spotify").as_deref(), Some("Spotify"));
        assert_eq!(get("word").as_deref(), Some("Word"));
        assert_eq!(get("the moon"), None);
        assert!(
            !start_app("calc.exe & del"),
            "only what is in the Start menu"
        );
    }

    #[test]
    fn the_start_menu_can_be_read() {
        let begun = std::time::Instant::now();
        read_apps();
        let all = apps();
        println!("{} apps in {:?}", all.len(), begun.elapsed());
        assert!(all.len() > 5 && all.iter().all(|(n, a)| !n.is_empty() && !a.is_empty()));
        assert!(startable("settings").is_some());
    }

    /// Turns both to where they are already, so nothing changes for whoever sits here.
    #[test]
    fn turning_to_the_same_value_changes_nothing() {
        for what in [Knob::Volume, Knob::Brightness] {
            // Up by nothing is not possible, so the value is read by asking for a change of zero.
            if let Some(was) = now(what) {
                let answer = turn(what, To::At(was));
                println!("{what:?}: {was} -> {answer:?}");
                assert!(answer.is_some_and(|(a, b)| a.abs_diff(was) <= 1
                    && b.abs_diff(was.max(if what == Knob::Brightness { 5 } else { 0 })) <= 1));
            }
        }
    }

    fn now(what: Knob) -> Option<u8> {
        match what {
            Knob::Brightness => std::thread::spawn(|| {
                let windows = WMIConnection::with_namespace_path(r"ROOT\WMI").ok()?;
                let all: Vec<Bright> = windows.query().ok()?;
                all.first().map(|b| b.current_brightness)
            })
            .join()
            .ok()?,
            Knob::Volume => on_own_thread(|| {
                // SAFETY: as above, and nothing is changed.
                unsafe {
                    let all: IMMDeviceEnumerator =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let speaker = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
                    let knob: IAudioEndpointVolume = speaker.Activate(CLSCTX_ALL, None)?;
                    let muted = knob.GetMute()?.as_bool();
                    let level = knob.GetMasterVolumeLevelScalar()?;
                    Ok(if muted {
                        0
                    } else {
                        (level * 100.0).round() as u8
                    })
                }
            }),
        }
    }
}
