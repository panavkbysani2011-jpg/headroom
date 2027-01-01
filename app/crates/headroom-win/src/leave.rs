//! What would be cut off if the laptop were closed now. Reads names, sizes and times of files, never what is in them.

use crate::process::{everything, file_of_pid, own_name};
use headroom_core::leave::{Leave, Work};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
    System::{Shutdown::ShutdownBlockReasonQuery, WindowsProgramming::DRIVE_REMOVABLE},
    UI::{
        Shell::{FOLDERID_Downloads, FOLDERID_InternetCache},
        WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
    },
};

/// Long enough that a short pause of a job does not hide it.
const LOOK: Duration = Duration::from_secs(4);
const DAY: Duration = Duration::from_secs(86_400);
/// Names that browsers give to a download on its way.
const COMING: [&str; 5] = ["crdownload", "part", "partial", "download", "opdownload"];
const DOCUMENTS: [&str; 18] = [
    "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
    "psd", "drawio", "one", "pages", "key",
];

fn ends_with(path: &Path, list: &[&str]) -> bool {
    let end = path.extension().and_then(|e| e.to_str());
    end.is_some_and(|e| list.contains(&e.to_lowercase().as_str()))
}

/// Unfinished downloads with their size.
fn unfinished(folder: &Path) -> Option<HashMap<String, (u64, bool)>> {
    let mut found = HashMap::new();
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        if !ends_with(&path, &COMING) {
            continue;
        }
        // Asked at the file itself, because the list of the folder is behind while somebody writes.
        let Ok(about) = fs::metadata(&path) else {
            continue;
        };
        let fresh = about.modified().is_ok_and(|t| {
            t.elapsed()
                .is_ok_and(|past| past < Duration::from_secs(120))
        });
        if let Some(name) = path.file_stem().and_then(|n| n.to_str()) {
            found.insert(name.to_string(), (about.len(), fresh));
        }
    }
    Some(found)
}

/// Documents that were changed today after they had been put into a folder for temporary files.
fn loose(folder: &Path, deep: u8, end: Instant, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if Instant::now() > end || found.len() >= 20 {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        // A link could lead anywhere.
        if kind.is_dir() && !kind.is_symlink() {
            if deep > 0 {
                loose(&path, deep - 1, end, found);
            }
            continue;
        }
        if !kind.is_file() || !ends_with(&path, &DOCUMENTS) {
            continue;
        }
        let Some((made, changed)) = entry
            .metadata()
            .ok()
            .and_then(|m| m.created().ok().zip(m.modified().ok()))
        else {
            continue;
        };
        let today = SystemTime::now()
            .duration_since(changed)
            .is_ok_and(|past| past < DAY);
        let later = changed
            .duration_since(made)
            .is_ok_and(|later| later > Duration::from_secs(10));
        // Programs write notes of their own there all the time. Those begin with a sign or are texts.
        let name = entry.file_name().to_string_lossy().to_string();
        let own = name.starts_with(['~', '.', '_']) || ends_with(&path, &["txt", "md", "csv"]);
        if today && later && !own {
            found.push(path);
        }
    }
}

/// Documents that somebody changed today in a folder for temporary files. `None` if the look took too long.
pub fn loose_documents() -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    // A folder with a hundred thousand old files must not hold up the answer.
    let end = Instant::now() + Duration::from_secs(3);
    loose(&std::env::temp_dir(), 2, end, &mut found);
    if let Some(cache) = crate::clean::known(&FOLDERID_InternetCache) {
        loose(&cache.join("Content.Outlook"), 1, end, &mut found);
    }
    (Instant::now() < end || !found.is_empty()).then_some(found)
}

/// Apps that told Windows not to end them now, and why.
fn holding() -> Vec<(String, String)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        let mut text = [0u16; 256];
        let mut size = text.len() as u32;
        // SAFETY: text and size describe the same buffer. `list` is the value below, which outlives EnumWindows.
        unsafe {
            if IsWindowVisible(window) != 0
                && ShutdownBlockReasonQuery(window, text.as_mut_ptr(), &mut size) != 0
            {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                let why = String::from_utf16_lossy(text.get(..end).unwrap_or_default());
                (*(list as *mut Vec<(u32, String)>)).push((pid, why));
            }
        }
        1
    }
    let mut list: Vec<(u32, String)> = Vec::new();
    // SAFETY: the callback matches the type and uses the value only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut list) as LPARAM) };
    let mut named: Vec<(String, String)> = list
        .into_iter()
        .filter_map(|(pid, why)| Some((crate::process::app_name_of(pid)?, why)))
        .collect();
    named.dedup();
    named
}

fn sticks() -> Vec<char> {
    // SAFETY: takes nothing; a bit for each letter.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| char::from(b'A' + i))
        .filter(|letter| {
            let root = crate::system::wide(&format!("{letter}:\\"));
            // SAFETY: null terminated path. Only asks for the kind, so a sleeping drive stays asleep.
            unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOVABLE }
        })
        .collect()
}

/// Takes four seconds. `go_on` is asked in between, and with a "no" the answer is `None`.
pub fn leave_facts(now: u64, go_on: impl Fn() -> bool) -> Option<Leave> {
    let downloads = crate::clean::known(&FOLDERID_Downloads);
    let before = (everything(), downloads.as_deref().and_then(unfinished));
    let start = Instant::now();
    while start.elapsed() < LOOK {
        std::thread::sleep(Duration::from_millis(200));
        if !go_on() {
            return None;
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    let after = (everything(), downloads.as_deref().and_then(unfinished));
    let windows = crate::system::windows_folder()
        .map(|folder| format!("{}\\", folder.to_string_lossy().to_lowercase()));
    let own = own_name();
    let work = before.0.zip(after.0).map(|(before, after)| {
        let old: HashMap<(u32, u64), (u64, u64)> = before
            .iter()
            .map(|s| ((s.pid, s.started), (s.cpu_time, s.bytes)))
            .collect();
        let mut apps: HashMap<String, Work> = HashMap::new();
        for one in after {
            let Some((time, bytes)) = old.get(&(one.pid, one.started)) else {
                continue;
            };
            let work = Work {
                app: one.app.clone(),
                processors: one.cpu_time.saturating_sub(*time) as f64 / 1e7 / seconds,
                bytes: one.bytes.saturating_sub(*bytes) as f64 / seconds,
            };
            if work.processors < 0.01 && work.bytes < 1e5 || Some(&one.app) == own.as_ref() {
                continue;
            }
            // Windows looks after its own parts. Without an answer it is one of them.
            let place = file_of_pid(one.pid).map(|p| p.to_lowercase());
            if place.is_none_or(|p| windows.as_ref().is_some_and(|w| p.starts_with(w))) {
                continue;
            }
            let sum = apps.entry(one.app.clone()).or_insert(Work {
                app: one.app,
                processors: 0.0,
                bytes: 0.0,
            });
            sum.processors += work.processors;
            sum.bytes += work.bytes;
        }
        let mut list: Vec<Work> = apps.into_values().collect();
        let much = |w: &Work| w.processors + w.bytes / 1e8;
        list.sort_by(|a, b| much(b).total_cmp(&much(a)));
        list
    });
    let coming = before.1.zip(after.1).map(|(before, after)| {
        let grows = |name: &String, size: &u64| before.get(name).is_none_or(|(old, _)| old < size);
        let mut names: Vec<String> = after
            .into_iter()
            .filter(|(name, (size, fresh))| *fresh || grows(name, size))
            .map(|(name, _)| name)
            .collect();
        names.sort();
        names
    });
    let file = |path: PathBuf| Some(path.file_name()?.to_string_lossy().to_string());
    let loose = loose_documents().map(|all| all.into_iter().filter_map(file).collect());
    Some(Leave {
        work,
        holding: Some(holding()),
        coming,
        calls: crate::on_air(now),
        loose,
        sticks: Some(sticks()),
        battery: crate::look::battery_known(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::FileTimesExt;

    #[test]
    fn a_changed_document_and_a_running_download_are_seen() {
        let folder = std::env::temp_dir().join(format!("headroom-leave-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("made");
        for name in [
            "film.mp4.crdownload",
            "essay.docx",
            "old.docx",
            "~essay.docx",
            "log.txt",
        ] {
            fs::write(folder.join(name), "x").expect("written");
        }
        let coming = unfinished(&folder).expect("read");
        assert_eq!(coming.get("film.mp4"), Some(&(1, true)));
        assert_eq!(coming.len(), 1);
        for name in ["essay.docx", "~essay.docx", "log.txt"] {
            let file = fs::File::options()
                .write(true)
                .open(folder.join(name))
                .expect("open");
            let made = SystemTime::now() - Duration::from_secs(60);
            file.set_times(fs::FileTimes::new().set_created(made))
                .expect("made earlier");
        }
        let mut found = Vec::new();
        let end = Instant::now() + Duration::from_secs(5);
        loose(&folder, 1, end, &mut found);
        assert_eq!(
            found,
            [folder.join("essay.docx")],
            "only what a person changed"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_whole_look_answers_and_can_be_stopped() {
        assert!(leave_facts(0, || false).is_none());
        let facts = leave_facts(1_800_000_000, || true).expect("not stopped");
        assert!(facts.work.is_some() && facts.battery.is_some());
        assert!(facts.sticks.is_some_and(|s| !s.contains(&'C')));
    }
}
