//! The list of apps that start with Windows, and the notes that switch them.

use crate::{clean::known, registry, system::wide};
use headroom_core::startup::{Item, Notes, Place, is_on, program, store_name};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::{
        Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        SystemInformation::GetSystemTimeAsFileTime,
    },
    UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup},
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const OWN: &str = "Headroom";

pub fn now_in_windows_time() -> u64 {
    let mut time = FILETIME::default();
    // SAFETY: writes one structure that we own.
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    crate::system::ticks(time)
}

fn notes_key(place: Place) -> io::Result<String> {
    match place {
        Place::Mine => Ok(format!(r"{APPROVED}\Run")),
        Place::Folder => Ok(format!(r"{APPROVED}\StartupFolder")),
        _ => Err(io::Error::other("only Windows Settings can")),
    }
}

/// The notes of this person. Nothing here needs an administrator.
pub struct StartupNotes;

impl Notes for StartupNotes {
    fn read(&self, place: Place, key: &str) -> io::Result<Option<Vec<u8>>> {
        if place == Place::Task {
            let note = crate::planned::read(key);
            return note
                .map(Some)
                .ok_or_else(|| io::Error::other("the task is gone"));
        }
        if place == Place::Hidden {
            return crate::hidden::read(key);
        }
        registry::bytes(HKEY_CURRENT_USER, &notes_key(place)?, key)
    }
    fn write(&self, place: Place, key: &str, note: Option<&[u8]>) -> io::Result<()> {
        if place == Place::Task {
            return crate::planned::write(key, note);
        }
        if place == Place::Hidden {
            return crate::hidden::write(key, note);
        }
        let folder = notes_key(place)?;
        match note {
            Some(note) => registry::set_bytes(HKEY_CURRENT_USER, &folder, key, note),
            None => registry::delete_value(HKEY_CURRENT_USER, &folder, key),
        }
    }
}

/// What a program file says about itself: its name and its maker.
pub(crate) fn about(file: &Path) -> Option<(String, String)> {
    let path = wide(file.to_str()?);
    // SAFETY: the path is null terminated; the second pointer may be null.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: data has exactly the size given.
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let ask = |what: &str| -> Option<&[u16]> {
        let what = wide(what);
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        // SAFETY: the data came from Windows; the answer points into it, `len` units long.
        unsafe {
            (VerQueryValueW(data.as_ptr().cast(), what.as_ptr(), &mut at, &mut len) != 0
                && !at.is_null()
                && (at as usize).is_multiple_of(2))
            .then(|| {
                // A broken file could name more than it has.
                let left = (data.as_ptr_range().end as usize).saturating_sub(at as usize) / 2;
                std::slice::from_raw_parts(at.cast::<u16>(), (len as usize).min(left))
            })
        }
    };
    // The length of this answer is in bytes, so only the first two units are used.
    let (language, page) = match ask(r"\VarFileInfo\Translation") {
        Some([language, page, ..]) => (*language, *page),
        _ => (0x0409, 0x04b0),
    };
    let text = |name: &str| {
        let units = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))?;
        let text = String::from_utf16_lossy(units);
        // Some makers give a wrong length, and then what stands behind it comes along.
        let text = text
            .split('\0')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    };
    let name = text("ProductName").or_else(|| text("FileDescription"))?;
    Some((name, text("CompanyName").unwrap_or_default()))
}

fn from_run(hive: HKEY, run: &str, notes: &str, place: Place, list: &mut Vec<Item>) {
    for key in registry::value_names(hive, run) {
        let Some(command) = registry::text(hive, run, &key).filter(|c| !c.trim().is_empty()) else {
            continue;
        };
        let file = PathBuf::from(program(&command));
        let (name, maker) = about(&file).unwrap_or_else(|| (key.clone(), String::new()));
        let note = registry::bytes(hive, &format!(r"{APPROVED}\{notes}"), &key);
        list.push(Item {
            place,
            on: is_on(note.ok().flatten().as_deref()),
            missing: file.is_absolute() && !file.exists(),
            app: app_of(&file),
            key,
            name,
            maker,
        });
    }
}

fn app_of(file: &Path) -> String {
    file.file_name()
        .map_or_else(String::new, |n| crate::app_name(&n.to_string_lossy()))
}

fn from_folder(hive: HKEY, folder: Option<PathBuf>, place: Place, list: &mut Vec<Item>) {
    let Some(files) = folder.and_then(|f| fs::read_dir(f).ok()) else {
        return;
    };
    for path in files.flatten().map(|e| e.path()) {
        let key = path.file_name().and_then(|n| n.to_str());
        let name = path.file_stem().and_then(|n| n.to_str());
        let (Some(key), Some(name)) = (key, name) else {
            continue;
        };
        if key.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let note = registry::bytes(hive, &format!(r"{APPROVED}\StartupFolder"), key);
        list.push(Item {
            place,
            key: key.into(),
            app: crate::app_name(name),
            name: name.into(),
            maker: String::new(),
            on: is_on(note.ok().flatten().as_deref()),
            missing: false,
        });
    }
}

fn from_store(list: &mut Vec<Item>) {
    for package in registry::key_names(HKEY_CURRENT_USER, STORE) {
        let folder = format!(r"{STORE}\{package}");
        let states: Vec<u32> = registry::key_names(HKEY_CURRENT_USER, &folder)
            .iter()
            .filter_map(|task| {
                let key = format!(r"{folder}\{task}");
                crate::system::registry_number(HKEY_CURRENT_USER, &key, "State")
            })
            .collect();
        if !states.is_empty() {
            list.push(Item {
                place: Place::Store,
                name: store_name(&package),
                key: package,
                app: String::new(),
                maker: String::new(),
                // 2 is on, 4 is on because an organisation wants it.
                on: states.iter().any(|s| matches!(s, 2 | 4)),
                missing: false,
            });
        }
    }
}

fn from_tasks(list: &mut Vec<Item>) {
    for task in crate::planned::all() {
        // Some makers write the quotes twice.
        let file = PathBuf::from(program(task.program.trim_matches('"')));
        let (_, maker) = about(&file).unwrap_or_default();
        list.push(Item {
            place: if crate::planned::may_change(&task.path) {
                Place::Task
            } else {
                Place::LockedTask
            },
            missing: file.is_absolute() && !file.exists(),
            app: app_of(&file),
            key: task.path,
            name: task.name,
            maker,
            on: task.on,
        });
    }
}

/// The package of the Store app with this name, if it is one of those that may start with Windows.
pub(crate) fn store_package(name: &str) -> Option<String> {
    { registry::key_names(HKEY_CURRENT_USER, STORE).into_iter() }
        .find(|package| store_name(package).to_lowercase() == name)
}

/// Everything found, those that are on first. Reads only.
pub fn startup_items() -> Vec<Item> {
    let mut list = Vec::new();
    from_run(HKEY_CURRENT_USER, RUN, "Run", Place::Mine, &mut list);
    from_folder(
        HKEY_CURRENT_USER,
        known(&FOLDERID_Startup),
        Place::Folder,
        &mut list,
    );
    from_run(HKEY_LOCAL_MACHINE, RUN, "Run", Place::Everyone, &mut list);
    from_run(
        HKEY_LOCAL_MACHINE,
        RUN_32,
        "Run32",
        Place::Everyone,
        &mut list,
    );
    from_folder(
        HKEY_LOCAL_MACHINE,
        known(&FOLDERID_CommonStartup),
        Place::Everyone,
        &mut list,
    );
    from_store(&mut list);
    from_tasks(&mut list);
    list.sort_by_key(|i| (!i.on, i.name.to_lowercase()));
    list
}

/// Starts an app of this list the way Windows would have done when signing in. Only entries of this person, and only
/// with the command that is written there now.
pub fn start_item(place: Place, key: &str) -> io::Result<()> {
    match place {
        Place::Mine => {
            let command = registry::text(HKEY_CURRENT_USER, RUN, key);
            let command = command.ok_or_else(|| io::Error::other("the entry is gone"))?;
            let (program, words) = headroom_core::programs::split_line(&command)
                .ok_or_else(|| io::Error::other("the command is not clear"))?;
            // A bare name could mean another program, and a network path somebody else's.
            let bytes = program.as_bytes();
            let whole = bytes.get(1..3) == Some(b":\\") && Path::new(&program).is_file();
            if !whole {
                return Err(io::Error::other("the entry has no full path"));
            }
            std::process::Command::new(program)
                .raw_arg(words)
                .spawn()
                .map(drop)
        }
        Place::Folder => {
            // A plain name, so it cannot lead out of the folder.
            let plain = Path::new(key).file_name().is_some_and(|n| n == key);
            let file = known(&FOLDERID_Startup)
                .map(|folder| folder.join(key))
                .filter(|file| plain && file.is_file())
                .ok_or_else(|| io::Error::other("the shortcut is gone"))?;
            if crate::places::open_file(&file) {
                Ok(())
            } else {
                Err(io::Error::other("Windows did not open it"))
            }
        }
        _ => Err(io::Error::other("only Windows starts these")),
    }
}

/// True if Headroom starts together with Windows.
pub fn starts_with_windows() -> bool {
    if headroom_core::store::from_store() {
        return crate::store::starts();
    }
    let note = StartupNotes.read(Place::Mine, OWN);
    registry::text(HKEY_CURRENT_USER, RUN, OWN).is_some() && is_on(note.ok().flatten().as_deref())
}

/// Adds or removes Headroom's own entry. `program` is the file to start.
pub fn start_with_windows(program: Option<&Path>) -> io::Result<()> {
    if headroom_core::store::from_store() {
        return crate::store::set_starts(program.is_some());
    }
    // An old note would keep a new entry switched off, or be left behind.
    StartupNotes.write(Place::Mine, OWN, None)?;
    match program {
        Some(program) => {
            let command = format!("\"{}\" --hidden", program.display());
            registry::set_text(HKEY_CURRENT_USER, RUN, OWN, &command)
        }
        None => registry::delete_value(HKEY_CURRENT_USER, RUN, OWN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::startup::note;

    #[test]
    fn a_note_can_be_written_read_and_removed() {
        // No app has this name, so Windows never looks at the note.
        let key = format!("Headroom test {}", std::process::id());
        for place in Place::CAN_WAIT {
            let read = || StartupNotes.read(place, &key).expect("reads");
            assert_eq!(read(), None);
            let off = note(false, now_in_windows_time());
            StartupNotes.write(place, &key, Some(&off)).expect("writes");
            assert_eq!(read(), Some(off));
            StartupNotes.write(place, &key, None).expect("removes");
            StartupNotes
                .write(place, &key, None)
                .expect("twice is fine");
            assert_eq!(read(), None);
        }
        assert!(StartupNotes.write(Place::Everyone, &key, None).is_err());
    }

    #[test]
    fn the_list_of_this_laptop_makes_sense() {
        let items = startup_items();
        assert!(
            items
                .iter()
                .all(|i| !i.name.is_empty() && !i.key.is_empty())
        );
        let first_off = items.iter().position(|i| !i.on).unwrap_or(items.len());
        assert!(items[first_off..].iter().all(|i| !i.on), "on comes first");
        // Which apps are here is private, so only the counts are printed.
        let count = |place| items.iter().filter(|i| i.place == place).count();
        println!(
            "startup: {} mine, {} folder, {} everyone, {} store",
            count(Place::Mine),
            count(Place::Folder),
            count(Place::Everyone),
            count(Place::Store)
        );
    }

    #[test]
    fn only_entries_that_are_there_can_be_started() {
        for (place, key) in [
            (Place::Mine, "Headroom test nothing"),
            (Place::Folder, r"..\..\x.lnk"),
            (Place::Folder, "no such.lnk"),
            (Place::Everyone, "SecurityHealth"),
        ] {
            assert!(start_item(place, key).is_err(), "{key}");
        }
    }

    #[test]
    fn a_program_file_tells_its_name() {
        let windows = std::env::var("SystemRoot").expect("set");
        let (name, maker) = about(&Path::new(&windows).join("explorer.exe")).expect("known");
        assert!(
            name.contains("Windows") && maker.contains("Microsoft"),
            "{name}, {maker}"
        );
        assert_eq!(about(Path::new(r"C:\no such file.exe")), None);
    }
}
