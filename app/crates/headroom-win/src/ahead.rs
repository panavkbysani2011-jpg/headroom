//! Having an app ready before it is asked for: reading its files into free memory, and keeping one that was opened in
//! advance out of the way.

use crate::{about::windows_of, process, system::wide};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    Storage::FileSystem::GetDriveTypeW,
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        Threading::{
            GetCurrentThread, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
        },
    },
    UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, ShowWindowAsync},
};

/// What an app reads while it starts.
const PROGRAM: [&str; 9] = [
    "exe", "dll", "pak", "dat", "bin", "asar", "node", "pyd", "rdb",
];
/// More would push out what other apps have there.
const MOST: u64 = 400 << 20;
const DRIVE_FIXED: u32 = 3;

/// It runs as administrator, or nobody says. Opening it in advance would bring up Windows' question.
pub fn as_administrator(pid: u32) -> bool {
    let Ok(process) = process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
        return true;
    };
    let mut token = std::ptr::null_mut();
    let mut answer = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: an open handle; the structure has the size given; the token is closed.
    unsafe {
        if OpenProcessToken(process::raw(&process), TOKEN_QUERY, &mut token) == 0 {
            return true;
        }
        let good = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut answer).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        good == 0 || answer.TokenIsElevated != 0
    }
}

/// Enough power for work that may turn out to be for nothing: on the charger, or half full and not saving.
pub fn power_to_spare() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills one structure of ours.
    let good = unsafe { GetSystemPowerStatus(&mut power) } != 0;
    // 255 means not known, as on a computer without a battery.
    good && (power.ACLineStatus == 1
        || (power.SystemStatusFlag == 0 && power.BatteryLifePercent >= 50))
}

/// From here every minute of battery counts more than anything Headroom could prepare.
const NEARLY_EMPTY: u8 = 15;

/// The battery is almost empty and no charger is in.
pub fn nearly_empty() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills one structure of ours.
    let good = unsafe { GetSystemPowerStatus(&mut power) } != 0;
    good && low(
        power.ACLineStatus,
        power.BatteryFlag,
        power.BatteryLifePercent,
    )
}

fn low(line: u8, flag: u8, percent: u8) -> bool {
    // 0 is "no charger". Flag 128 means no battery, and 255 in any of them means not known.
    line == 0 && flag & 128 == 0 && percent <= NEARLY_EMPTY
}

/// Puts the windows of an app into the taskbar and leaves the front to whoever had it.
pub fn make_small(app: &str) {
    for window in windows_of(app) {
        // SAFETY: only asks the window, and does not wait for it. One that has closed meanwhile is ignored.
        unsafe { ShowWindowAsync(window, SW_SHOWMINNOACTIVE) };
    }
}

fn files(folder: &Path, deep: u8, found: &mut Vec<(PathBuf, u64)>) {
    let Ok(list) = fs::read_dir(folder) else {
        return;
    };
    for entry in list.flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
            continue;
        };
        if kind.is_dir() && deep > 0 {
            files(&path, deep - 1, found);
        } else if kind.is_file() {
            let end = path.extension().and_then(|e| e.to_str());
            let end = end.unwrap_or_default().to_ascii_lowercase();
            if PROGRAM.contains(&end.as_str())
                && let Ok(facts) = entry.metadata()
            {
                found.push((path, facts.len()));
            }
        }
    }
}

/// Reads the files of this program once, behind everything else, so that Windows keeps them in memory that nobody uses.
/// Windows gives that memory away at once when an app needs it. Tells how much was read.
pub fn warm(program: &Path) -> u64 {
    let root: PathBuf = program.components().take(2).collect();
    let root = wide(&root.to_string_lossy());
    // SAFETY: a null terminated text that outlives the call.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return 0;
    }
    let Some(folder) = program.parent() else {
        return 0;
    };
    let mut list = Vec::new();
    // A program right in the folder of all programs shares it with strangers.
    let windows = crate::system::windows_folder().is_some_and(|w| folder.starts_with(w));
    let shared = folder.components().count() <= 2 || windows;
    if !shared {
        files(folder, 2, &mut list);
        // The newest first: some keep their last version beside this one.
        list.sort_by_key(|(path, _)| {
            std::cmp::Reverse(fs::metadata(path).and_then(|m| m.modified()).ok())
        });
    }
    list.retain(|(path, _)| path != program);
    let size = fs::metadata(program).map_or(0, |m| m.len());
    list.insert(0, (program.into(), size));
    // SAFETY: our own thread, which only does this. If it fails the reading is merely less polite.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    let mut read = 0;
    let mut buffer = vec![0u8; 1 << 20];
    for (path, size) in list {
        if read + size > MOST {
            continue;
        }
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        while let Ok(n @ 1..) = file.read(&mut buffer) {
            read += n as u64;
        }
    }
    // SAFETY: as above.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_battery_without_a_charger_can_be_nearly_empty() {
        assert!(low(0, 2, 15) && low(0, 4, 3));
        assert!(!low(0, 1, 16), "enough is left");
        assert!(!low(1, 8, 5), "it is filling up");
        assert!(!low(0, 128, 0), "no battery in it");
        assert!(!low(255, 255, 255), "not known");
    }

    #[test]
    fn a_program_and_its_parts_are_read_and_nothing_else() {
        let folder = std::env::temp_dir().join(format!("headroom-warm-{}", std::process::id()));
        let inside = folder.join("a").join("b").join("c");
        fs::create_dir_all(&inside).expect("made");
        let write = |path: PathBuf, size| fs::write(path, vec![7u8; size]).expect("written");
        write(folder.join("app.exe"), 1000);
        write(folder.join("part.DLL"), 200);
        write(folder.join("letter.docx"), 5000);
        write(folder.join("a").join("b").join("deep.pak"), 30);
        write(inside.join("too-deep.dll"), 4);
        assert_eq!(warm(&folder.join("app.exe")), 1230);
        fs::remove_dir_all(&folder).expect("tidied");
        assert_eq!(warm(&folder.join("app.exe")), 0);
    }

    #[test]
    fn it_knows_who_runs_as_administrator() {
        assert_eq!(as_administrator(std::process::id()), crate::elevated());
        assert!(as_administrator(0), "nobody says");
        println!("power to spare: {}", power_to_spare());
    }
}
