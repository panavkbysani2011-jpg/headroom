//! What Windows knows about one app: its program file, who made it, and its windows.

use crate::{
    process::{file_of_pid, parts, parts_of},
    system::wide,
};
use headroom_core::guard::Part;
use std::{collections::BTreeSet, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
        WM_CLOSE,
    },
};

/// What the maker wrote into the program file. Empty where nothing is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub file: PathBuf,
    pub what: String,
    pub maker: String,
    pub version: String,
}

/// `None` if the app does not run or Windows does not say where it is.
pub fn about(app: &str) -> Option<About> {
    let file = parts(app)
        .ok()?
        .iter()
        .find_map(|part| file_of_pid(part.pid))?;
    let [what, maker, version] = written_in(&file).unwrap_or_default();
    Some(About {
        file: file.into(),
        what,
        maker,
        version,
    })
}

/// One running part of each app that is not in `known`, and what its maker calls it. That is empty if nothing is written
/// in the program.
pub fn makers_names(known: &BTreeSet<String>) -> Vec<(Part, String)> {
    let mut seen = BTreeSet::new();
    parts_of(|app| !known.contains(app) && seen.insert(app.to_string()))
        .unwrap_or_default()
        .into_iter()
        .map(|part| {
            let said = file_of_pid(part.pid).and_then(|file| written_in(&file));
            (part, said.map(|[what, ..]| what).unwrap_or_default())
        })
        .collect()
}

/// Description, maker and version from inside a program file.
pub(crate) fn written_in(file: &str) -> Option<[String; 3]> {
    let file = wide(file);
    // SAFETY: the text is null terminated. The size asked for is the size of the space that is filled.
    let data = unsafe {
        let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
        // Aligned for the numbers inside.
        let mut data = vec![0u64; (size as usize).div_ceil(8)];
        if size == 0 || GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        data
    };
    let ask = |place: &str| -> Option<(*const u16, usize)> {
        let place = wide(place);
        let (mut found, mut length) = (std::ptr::null_mut(), 0);
        // SAFETY: `data` is a filled version block, and what is found lies inside it.
        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr().cast(),
                place.as_ptr(),
                &mut found,
                &mut length,
            )
        };
        (ok != 0 && !found.is_null() && length > 0)
            .then(|| (found.cast_const().cast::<u16>(), length as usize))
    };
    // The language the texts are written in: two numbers. The length is in bytes here.
    let (language, bytes) = ask("\\VarFileInfo\\Translation")?;
    if bytes < 4 {
        return None;
    }
    // SAFETY: at least four bytes lie inside `data`.
    let [language, page] = unsafe { [language.read_unaligned(), language.add(1).read_unaligned()] };
    Some(
        ["FileDescription", "CompanyName", "ProductVersion"].map(|name| {
            let place = format!("\\StringFileInfo\\{language:04x}{page:04x}\\{name}");
            ask(&place).map_or(String::new(), |(text, length)| {
                // A broken file could name more letters than it has.
                let end = data.as_ptr_range().end as usize;
                let length = length.min(end.saturating_sub(text as usize) / 2);
                // SAFETY: for texts the length is in letters, and all of them lie inside `data`, cut to its end above.
                let text = unsafe { std::slice::from_raw_parts(text, length) };
                let end = text.iter().position(|c| *c == 0).unwrap_or(length);
                String::from_utf16_lossy(&text[..end]).trim().to_string()
            })
        }),
    )
}

/// The windows of an app that a person can see.
pub(crate) fn windows_of(app: &str) -> Vec<HWND> {
    let pids: Vec<u32> = parts(app)
        .unwrap_or_default()
        .iter()
        .map(|p| p.pid)
        .collect();
    struct Search {
        pids: Vec<u32>,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: `search` is the value below, which outlives EnumWindows. A window that closed meanwhile only
        // makes the calls fail.
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            let search = &mut *(search as *mut Search);
            // A window with an owner is a box of another window, which decides itself what happens to it.
            if IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && search.pids.contains(&pid)
            {
                search.windows.push(window);
            }
        }
        1
    }
    let mut search = Search {
        pids,
        windows: Vec::new(),
    };
    // SAFETY: the callback matches the type and uses the value only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut search) as LPARAM) };
    search.windows
}

/// Asks every window of the app to close, like the X in its corner. The app may still ask about unsaved work,
/// or stay open. Nothing is ended by force. Gives the number of windows that were asked.
pub fn ask_to_close(app: &str) -> usize {
    windows_of(app)
        .into_iter()
        // SAFETY: only leaves a message for the window. It does not wait and passes no pointers.
        .filter(|window| unsafe { PostMessageW(*window, WM_CLOSE, 0, 0) } != 0)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_programs_tell_what_their_makers_call_them() {
        let begun = std::time::Instant::now();
        let all = makers_names(&BTreeSet::new());
        println!("{} names in {:?}", all.len(), begun.elapsed());
        let said = |app: &str| {
            all.iter()
                .find(|(p, _)| p.app == app)
                .map(|(_, s)| s.as_str())
        };
        assert!(said("explorer").is_some_and(|s| s.contains("Explorer")));
        // Each only once, and not those that are known.
        let known: BTreeSet<String> = all.iter().map(|(p, _)| p.app.clone()).collect();
        assert_eq!(known.len(), all.len());
        assert!(
            makers_names(&known)
                .iter()
                .all(|(p, _)| !known.contains(&p.app))
        );
    }

    #[test]
    fn a_program_of_windows_says_what_it_is() {
        let [what, maker, version] =
            written_in("C:\\Windows\\explorer.exe").expect("explorer is always there");
        assert!(!what.is_empty() && maker.contains("Microsoft"), "{maker}");
        assert!(version.contains('.'), "{version}");
        assert_eq!(written_in("C:\\Windows\\win.ini"), None);
        assert_eq!(about("no such app runs here"), None);
        assert_eq!(ask_to_close("no such app runs here"), 0);
    }
}
