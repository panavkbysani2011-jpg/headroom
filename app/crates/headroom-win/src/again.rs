//! Which apps and folders are open now, and opening them again. Places only, no titles of windows.

use crate::{process, sound::on_own_thread, system::wide};
use headroom_core::{again::Thing, aware::Seen};
use std::{
    collections::BTreeSet,
    io,
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            Variant::VARIANT,
        },
        UI::Shell::{IShellWindows, IWebBrowser2, ShellWindows},
    },
    core::Interface,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HWND, LPARAM},
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId,
            IsWindowVisible, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL,
        },
    },
};

/// "file:///C:/My%20work" becomes "C:\My work". Places that are no folder give `None`.
fn folder_of(address: &str) -> Option<String> {
    let rest = address.strip_prefix("file:///")?;
    let mut bytes = Vec::new();
    let mut left = rest.bytes();
    while let Some(b) = left.next() {
        if b == b'%' {
            let digit = |c: u8| char::from(c).to_digit(16);
            let value = digit(left.next()?)? * 16 + digit(left.next()?)?;
            bytes.push(value as u8);
        } else {
            bytes.push(b);
        }
    }
    let path = String::from_utf8(bytes).ok()?.replace('/', "\\");
    (path.as_bytes().get(1) == Some(&b':')).then_some(path)
}

fn folders() -> Vec<String> {
    on_own_thread(|| {
        let mut found = Vec::new();
        // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure.
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            for i in 0..windows.Count()?.min(50) {
                let Ok(one) = windows.Item(&VARIANT::from(i)) else {
                    continue;
                };
                let address = one
                    .cast::<IWebBrowser2>()
                    .and_then(|window| window.LocationURL());
                if let Some(folder) = address.ok().and_then(|a| folder_of(&a.to_string())) {
                    found.push(folder);
                }
            }
        }
        Ok(found)
    })
    .unwrap_or_default()
}

/// The address of an app from the Store. Its file cannot be started directly.
pub(crate) fn store_address(pid: u32) -> Option<String> {
    let process = process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let mut text = [0u16; 200];
    let mut size = text.len() as u32;
    // SAFETY: an open handle; text and size describe the same buffer.
    let result =
        unsafe { GetApplicationUserModelId(process::raw(&process), &mut size, text.as_mut_ptr()) };
    let end = text.iter().position(|c| *c == 0)?;
    (result == ERROR_SUCCESS && end > 0)
        .then(|| String::from_utf16_lossy(text.get(..end).unwrap_or_default()))
}

/// Started by another app that still runs, such as the picture of a website inside of it, or a game of a launcher. On its
/// own it would show nothing, or the wrong thing.
fn belongs_to_another(one: &Seen, all: &[Seen]) -> bool {
    all.iter()
        .find(|p| p.pid == one.parent && p.started <= one.started)
        // Those that Headroom opened in advance are apps of their own.
        .is_some_and(|p| {
            p.app != one.app && p.pid != std::process::id() && !process::in_windows(p.pid)
        })
}

/// Apps with a window that a person can see, and open folders.
pub fn open_now(seen: &[Seen]) -> Vec<Thing> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` is the value below, which outlives EnumWindows. A window that closed meanwhile only makes
        // the calls fail.
        unsafe {
            if IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowTextLengthW(window) > 0
            {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                (*(list as *mut BTreeSet<u32>)).insert(pid);
            }
        }
        1
    }
    let mut pids: BTreeSet<u32> = BTreeSet::new();
    // SAFETY: the callback matches the type and uses the value only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut pids) as LPARAM) };
    let own = process::own_name();
    let mut all: Vec<Thing> = pids
        .into_iter()
        // Windows opens its own parts when they are needed.
        .filter(|pid| !process::in_windows(*pid))
        .filter(|pid| {
            let one = seen.iter().find(|s| s.pid == *pid);
            one.is_some_and(|one| !belongs_to_another(one, seen))
        })
        .filter_map(|pid| {
            let file = process::file_of_pid(pid)?;
            let name = process::app_name(Path::new(&file).file_name()?.to_str()?);
            if Some(&name) == own.as_ref() {
                return None;
            }
            Some(Thing::App(name, store_address(pid).unwrap_or(file)))
        })
        .collect();
    all.extend(folders().into_iter().map(Thing::Folder));
    all.sort();
    all.dedup();
    all
}

/// Opens one of the things that `open_now` found earlier, small, so that ten of them do not cover each other.
/// False if it is not there any more.
pub fn open_again(thing: &Thing) -> bool {
    open(thing, SW_SHOWMINNOACTIVE)
}

/// Closes an app and opens it again, for one whose window is empty or stuck. It is asked first and has `patience` to
/// close. Then it is ended, so what was not saved is lost: only after the person said yes. Takes a few seconds.
pub fn start_over(app: &str, patience: Duration) -> io::Result<()> {
    let parts = process::parts(app)?;
    // The part with the window knows best where the app is opened from.
    let shown = crate::windowed();
    let first = { parts.iter() }
        .find(|p| shown.iter().any(|(pid, _)| *pid == p.pid))
        .or(parts.first())
        .ok_or_else(|| io::Error::other("It is not running any more"))?;
    let place = store_address(first.pid)
        .or_else(|| process::file_of_pid(first.pid))
        .ok_or_else(|| io::Error::other("Windows does not say where it is"))?;
    let left = || process::parts(app).unwrap_or_default();
    let gone = |patience: Duration| {
        let begun = Instant::now();
        while !left().is_empty() && begun.elapsed() < patience {
            std::thread::sleep(Duration::from_millis(200));
        }
        left().is_empty()
    };
    if crate::ask_to_close(app) == 0 || !gone(patience) {
        for part in left() {
            // One that ends together with another is no trouble.
            let _ = process::end_same(part.pid, part.started);
        }
        if !gone(Duration::from_secs(5)) {
            return Err(io::Error::other("It could not be ended"));
        }
    }
    if open(&Thing::App(app.into(), place), SW_SHOWNORMAL) {
        Ok(())
    } else {
        Err(io::Error::other(
            "It is closed now, but Windows did not open it again",
        ))
    }
}

fn open(thing: &Thing, how: i32) -> bool {
    let place = match thing {
        Thing::Folder(path) if Path::new(path).is_dir() => path.clone(),
        Thing::App(_, path) if path.contains('\\') && Path::new(path).is_file() => path.clone(),
        // "Maker.App_8wekyb3d8bbwe!App"
        Thing::App(_, address)
            if address.contains('!')
                && address
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-!".contains(c)) =>
        {
            format!("shell:AppsFolder\\{address}")
        }
        _ => return false,
    };
    let place = wide(&place);
    let open = wide("open");
    // SAFETY: null terminated texts that outlive the call. Nothing else is handed over.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            place.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            how,
        )
    };
    result as usize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_folders() {
        assert_eq!(
            folder_of("file:///C:/My%20work/%C3%A9").as_deref(),
            Some("C:\\My work\\é")
        );
        assert_eq!(folder_of("::{645FF040-5081-101B-9F08-00AA002F954E}"), None);
        assert_eq!(folder_of("file://server/share"), None);
        assert_eq!(folder_of("file:///C:/bad%2"), None);
    }

    #[test]
    fn what_is_open_can_be_asked_and_wrong_places_are_refused() {
        let seen = crate::everything().unwrap_or_default();
        for thing in open_now(&seen) {
            if let Thing::App(name, place) = thing {
                assert!(!name.is_empty() && !place.is_empty());
            }
        }
        for bad in ["C:\\no\\such.exe", "a!b & calc", "shell:x"] {
            assert!(!open_again(&Thing::App("x".into(), bad.into())), "{bad}");
        }
        assert!(!open_again(&Thing::Folder("C:\\no\\such\\folder".into())));
    }

    /// Opens a window for a moment, so it only runs when asked for: `-- --ignored starts_over`.
    #[test]
    #[ignore]
    fn starts_over_what_does_not_close() {
        let file = std::env::temp_dir().join(format!("headroom-stuck-{}.exe", std::process::id()));
        std::fs::copy(r"C:\Windows\System32\cmd.exe", &file).expect("copied");
        let mut child = std::process::Command::new(&file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("started");
        let app = process::app_name(
            Path::new(&file)
                .file_name()
                .and_then(|f| f.to_str())
                .expect("a name"),
        );
        std::thread::sleep(Duration::from_millis(500));
        let done = start_over(&app, Duration::from_secs(1));
        std::thread::sleep(Duration::from_secs(1));
        let now = process::parts(&app).expect("asked");
        for part in &now {
            let _ = process::end_same(part.pid, part.started);
        }
        let old = child.id();
        let _ = child.wait();
        std::thread::sleep(Duration::from_millis(500));
        let _ = std::fs::remove_file(&file);
        done.expect("opened again");
        assert!(
            now.iter().all(|p| p.pid != old) && now.len() == 1,
            "a new one runs"
        );
        assert!(start_over("no such app runs here", Duration::from_secs(1)).is_err());
    }
}
