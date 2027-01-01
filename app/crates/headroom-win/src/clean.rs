//! Finds old temporary files, and moves them to a holding folder and back.
//!
//! Every decision is made on the file while it is held open for Headroom alone, and the move uses that same
//! open file. So nothing can be swapped between looking and moving, and links are never followed.

use crate::system::{ticks, wide};
use headroom_core::clean::{Facts, Skip, may, old, root_ok};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FILE_DISPOSITION_INFO,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_RENAME_INFO, FILE_WRITE_DATA, FileDispositionInfo, FileRenameInfo,
            GetFileInformationByHandle, GetFinalPathNameByHandleW, SetFileInformationByHandle,
        },
        System::{
            Com::CoTaskMemFree,
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
            FOLDERID_Music, FOLDERID_Pictures, FOLDERID_RoamingAppData, FOLDERID_Videos,
            KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    },
    core::GUID,
};

/// Seconds between 1601, where Windows starts counting, and 1970.
const TO_1970: u64 = 11_644_473_600;
/// Deeper than any real temporary folder. A stop in case something goes wrong.
const DEEPEST: usize = 40;

/// A folder that may be cleaned. Can only be made if the rules allow it.
#[derive(Clone, Debug, PartialEq)]
pub struct CleanPlace {
    /// With every link resolved.
    root: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub place: CleanPlace,
    /// Below the place.
    pub path: String,
    pub facts: Facts,
}

impl Found {
    pub fn full(&self) -> PathBuf {
        self.place.root.join(&self.path)
    }
}

pub(crate) fn known(id: &GUID) -> Option<PathBuf> {
    let mut text = std::ptr::null_mut();
    // SAFETY: the id is valid; Windows gives a text that is freed below, even after an error.
    unsafe {
        let result = SHGetKnownFolderPath(
            id,
            KF_FLAG_DONT_VERIFY as u32,
            std::ptr::null_mut(),
            &mut text,
        );
        let path = (result == 0 && !text.is_null()).then(|| {
            let len = (0..).take_while(|i| *text.add(*i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(
                text, len,
            )))
        });
        CoTaskMemFree(text.cast());
        path
    }
}

fn open(path: &Path, access: u32, share: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access | FILE_READ_ATTRIBUTES)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

const EVERYONE: u32 = 7;
const NOBODY: u32 = 0;

/// Where this open file really is.
fn real_path(file: &File) -> io::Result<String> {
    let mut text = vec![0u16; 33_000];
    // SAFETY: open file; the length is that of the buffer.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle() as HANDLE,
            text.as_mut_ptr(),
            text.len() as u32,
            0,
        )
    } as usize;
    if len == 0 || len >= text.len() {
        return Err(io::Error::last_os_error());
    }
    let path = String::from_utf16_lossy(&text[..len]);
    Ok(path.strip_prefix(r"\\?\").unwrap_or(&path).to_string())
}

/// The real place of a folder, following links. Used only for the few fixed folders.
fn resolve(folder: &Path) -> io::Result<String> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(folder)?;
    real_path(&file)
}

fn facts(file: &File) -> io::Result<Facts> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: open file and a structure that we own.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as HANDLE, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let seconds = |time| (ticks(time) / 10_000_000).saturating_sub(TO_1970);
    let has = |what| info.dwFileAttributes & what != 0;
    Ok(Facts {
        size: u64::from(info.nFileSizeHigh) << 32 | u64::from(info.nFileSizeLow),
        written: seconds(info.ftLastWriteTime),
        created: seconds(info.ftCreationTime),
        folder: has(FILE_ATTRIBUTE_DIRECTORY),
        link: has(FILE_ATTRIBUTE_REPARSE_POINT),
        names: info.nNumberOfLinks,
        special: has(FILE_ATTRIBUTE_SYSTEM
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS),
        id: (
            info.dwVolumeSerialNumber,
            u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        ),
    })
}

fn why(error: &io::Error) -> Skip {
    match error.raw_os_error() {
        // Not found, path not found.
        Some(2 | 3) => Skip::Changed,
        // Someone else has it open, or it is a program that runs.
        Some(32 | 33 | 1224) => Skip::Busy,
        _ => Skip::Refused,
    }
}

impl CleanPlace {
    fn new(folder: &Path) -> Option<Self> {
        let app_data = resolve(&known(&FOLDERID_LocalAppData)?).ok()?;
        let mut personal = Vec::new();
        for id in [
            FOLDERID_Desktop,
            FOLDERID_Documents,
            FOLDERID_Downloads,
            FOLDERID_Music,
            FOLDERID_Pictures,
            FOLDERID_Videos,
            FOLDERID_RoamingAppData,
        ] {
            // If Windows cannot say where these are, nothing may be cleaned.
            let folder = known(&id)?;
            personal.extend(resolve(&folder).ok());
            personal.push(folder.to_str()?.to_string());
        }
        for cloud in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            personal.extend(std::env::var(cloud).ok().filter(|p| !p.is_empty()));
        }
        let root = resolve(folder).ok()?;
        root_ok(&root, &app_data, &personal).then(|| CleanPlace { root: root.into() })
    }
}

/// The few folders that are ever looked at. Built into the program, so nothing typed or read can add one.
pub fn clean_places() -> Vec<CleanPlace> {
    let Some(data) = known(&FOLDERID_LocalAppData) else {
        return Vec::new();
    };
    [
        "Temp",
        "CrashDumps",
        r"Microsoft\Windows\WER\ReportArchive",
        r"Microsoft\Windows\WER\ReportQueue",
    ]
    .iter()
    .filter_map(|part| CleanPlace::new(&data.join(part)))
    .collect()
}

/// Headroom running as administrator could move things that are not this person's.
pub fn elevated() -> bool {
    let mut token = std::ptr::null_mut();
    let mut answer = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: our own process; the structure has the size given; the token is closed.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return true;
        }
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut answer).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        // Without an answer the careful guess.
        ok == 0 || answer.TokenIsElevated != 0
    }
}

struct Walk<'a> {
    place: &'a CleanPlace,
    now: u64,
    stop: &'a AtomicBool,
    /// Something in this folder was used lately, so all of it stays.
    fresh: bool,
    found: Vec<Found>,
    left: Vec<Skip>,
}

impl Walk<'_> {
    fn look(&mut self, path: &Path, deep: usize) {
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        let file = match open(path, 0, EVERYONE).and_then(|file| Ok((facts(&file)?, file))) {
            Ok((facts, _)) => facts,
            Err(error) => return self.left.push(why(&error)),
        };
        if !old(file.written, self.now) || !old(file.created, self.now) {
            self.fresh = true;
        }
        if file.folder && !file.link {
            let Ok(list) = fs::read_dir(path) else {
                return self.left.push(Skip::Refused);
            };
            if deep > DEEPEST {
                return self.left.push(Skip::Refused);
            }
            for entry in list.flatten() {
                self.look(&entry.path(), deep + 1);
            }
            return;
        }
        let below = path
            .strip_prefix(&self.place.root)
            .ok()
            .and_then(Path::to_str);
        let name = path.file_name().and_then(|n| n.to_str());
        let (Some(below), Some(name)) = (below, name) else {
            return self.left.push(Skip::Refused);
        };
        match may(name, &file, self.now) {
            Ok(()) => self.found.push(Found {
                place: self.place.clone(),
                path: below.into(),
                facts: file,
            }),
            Err(why) => self.left.push(why),
        }
    }
}

/// Looks for files that may go. Changes nothing. The largest first.
pub fn scan(places: &[CleanPlace], now: u64, stop: &AtomicBool) -> (Vec<Found>, Vec<Skip>) {
    let (mut found, mut left) = (Vec::new(), Vec::new());
    for place in places {
        for entry in fs::read_dir(&place.root).into_iter().flatten().flatten() {
            let mut walk = Walk {
                place,
                now,
                stop,
                fresh: false,
                found: Vec::new(),
                left: Vec::new(),
            };
            walk.look(&entry.path(), 0);
            if walk.fresh {
                // An app is still at work in this folder.
                left.extend(walk.found.iter().map(|_| Skip::New));
            } else {
                found.append(&mut walk.found);
            }
            left.append(&mut walk.left);
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.facts.size));
    (found, left)
}

/// Renames the open file. Never replaces another one, and fails if the new place is on another drive.
fn rename(file: &File, to: &Path) -> io::Result<()> {
    let name = wide(
        to.to_str()
            .ok_or_else(|| io::Error::other("strange name"))?,
    );
    let head = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = head + name.len() * 2;
    // Of u64, so the start fits the structure.
    let mut space = vec![0u64; size.div_ceil(8) + 1];
    let info = space.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the space is large enough for the head and the whole name, and lies right for both.
    // Zero means: do not replace, and no folder handle.
    let done = unsafe {
        (*info).FileNameLength = ((name.len() - 1) * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            (&raw mut (*info).FileName).cast::<u16>(),
            name.len(),
        );
        SetFileInformationByHandle(
            file.as_raw_handle() as HANDLE,
            FileRenameInfo,
            info.cast(),
            size as u32,
        )
    };
    if done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Moves one file to `to`, if everything seen while looking is still true.
pub fn take(found: &Found, to: &Path, now: u64) -> Result<(), Skip> {
    let path = found.full();
    // Asking to write as well makes Windows refuse for a program that is running.
    let file = open(&path, DELETE | FILE_WRITE_DATA, NOBODY).map_err(|e| why(&e))?;
    let seen = facts(&file).map_err(|_| Skip::Refused)?;
    if seen != found.facts {
        return Err(if seen.link { Skip::Link } else { Skip::Changed });
    }
    may(&found.path, &seen, now)?;
    // If any folder on the way is a link by now, the file is really somewhere else.
    let real = real_path(&file).map_err(|_| Skip::Refused)?;
    if !same(&real, path.to_str().ok_or(Skip::Refused)?) {
        return Err(Skip::Link);
    }
    rename(&file, to).map_err(|_| Skip::Refused)
}

/// Moves a held file back to where it was. Never replaces a file that is there now.
pub fn put_back(held: &Path, to: &Path) -> io::Result<()> {
    let file = open(held, DELETE, NOBODY)?;
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
        if !same(&resolve(folder)?, folder.to_str().unwrap_or_default()) {
            return Err(io::Error::other("the folder leads somewhere else now"));
        }
    }
    rename(&file, to)
}

/// Deletes one file for good. Only works for files directly inside the holding folder.
pub fn destroy(held: &Path) -> io::Result<()> {
    let folder = held.parent().ok_or_else(|| io::Error::other("no folder"))?;
    let file = open(held, DELETE, NOBODY)?;
    let facts = facts(&file)?;
    let inside = Path::new(&real_path(&file)?)
        .parent()
        .map(Path::to_path_buf);
    let ours = inside.is_some_and(|f| {
        same(&f.to_string_lossy(), &resolve(folder).unwrap_or_default()) && f.ends_with("held")
    });
    if !ours || facts.folder || facts.link || facts.names != 1 {
        return Err(io::Error::other("this is not a held file"));
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: open file and a structure with its own size.
    let done = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle() as HANDLE,
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::windows::fs::MetadataExt,
        process::Command,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    const DAY: u64 = 86_400;

    struct Ground {
        base: PathBuf,
        place: CleanPlace,
        now: u64,
    }

    impl Ground {
        /// A temporary folder to clean, a holding folder, and a folder with "personal" files beside them.
        fn new(name: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("headroom-clean-{}-{name}", std::process::id()));
            for part in ["root", "held", "canary"] {
                fs::create_dir_all(base.join(part)).expect("made");
            }
            let base = PathBuf::from(resolve(&base).expect("real"));
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_secs();
            let place = CleanPlace {
                root: base.join("root"),
            };
            Ground { base, place, now }
        }

        /// New files look eight days old, because Windows also keeps when they were made.
        fn later(&self) -> u64 {
            self.now + 8 * DAY
        }

        fn write(&self, path: &str) -> PathBuf {
            let path = self.base.join(path);
            fs::create_dir_all(path.parent().expect("folder")).expect("made");
            fs::write(&path, path.to_string_lossy().as_bytes()).expect("written");
            path
        }

        fn junction(&self, at: &str, to: &str) {
            let done = Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([self.base.join(at), self.base.join(to)])
                .output()
                .expect("runs");
            assert!(done.status.success(), "{done:?}");
        }

        fn scan(&self) -> (Vec<Found>, Vec<Skip>) {
            scan(
                std::slice::from_ref(&self.place),
                self.later(),
                &AtomicBool::new(false),
            )
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = self.scan().0.into_iter().map(|f| f.path).collect();
            names.sort();
            names
        }

        fn held(&self) -> PathBuf {
            self.base.join("held").join("1")
        }
    }

    impl Drop for Ground {
        fn drop(&mut self) {
            // Rust's own function does not follow links either.
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn a_file_goes_away_and_comes_back_the_same() {
        let ground = Ground::new("round");
        let path = ground.write(r"root\setup\part.tmp");
        ground.write(r"root\setup\essay.docx");
        let before = (
            fs::read(&path).expect("read"),
            fs::metadata(&path).expect("facts"),
        );
        assert_eq!(ground.names(), [r"setup\part.tmp"]);
        let (found, left) = ground.scan();
        assert_eq!(left, [Skip::Kind]);
        assert_eq!(take(&found[0], &ground.held(), ground.now), Err(Skip::New));
        take(&found[0], &ground.held(), ground.later()).expect("moved");
        assert!(!path.exists() && ground.held().exists());
        fs::rename(ground.base.join(r"root\setup"), ground.base.join("gone")).expect("moved");
        put_back(&ground.held(), &path).expect("back, with its folder");
        assert_eq!(fs::read(&path).expect("read"), before.0);
        let after = fs::metadata(&path).expect("facts");
        assert_eq!(after.last_write_time(), before.1.last_write_time());
        assert_eq!(after.creation_time(), before.1.creation_time());
        // A new file with the old name is never replaced.
        let (found, _) = ground.scan();
        take(&found[0], &ground.held(), ground.later()).expect("moved");
        fs::write(&path, "new work").expect("written");
        assert!(put_back(&ground.held(), &path).is_err());
        assert_eq!(fs::read(&path).expect("read"), b"new work");
        destroy(&ground.held()).expect("deleted");
        assert!(!ground.held().exists());
    }

    #[test]
    fn links_are_never_followed() {
        let ground = Ground::new("links");
        let canary = ground.write(r"canary\old.tmp");
        ground.junction(r"root\inside", "canary");
        assert!(ground.names().is_empty(), "a link in the folder");
        fs::hard_link(&canary, ground.base.join(r"root\second.tmp")).expect("linked");
        assert!(
            ground.names().is_empty(),
            "a second name of a file elsewhere"
        );

        // The whole place, or a folder above it, is a link: the real path does not match.
        ground.junction("door", "canary");
        let fooled = CleanPlace {
            root: ground.base.join("door"),
        };
        fs::remove_file(ground.base.join(r"root\second.tmp")).expect("removed");
        let (found, _) = scan(&[fooled], ground.later(), &AtomicBool::new(false));
        assert_eq!(found.len(), 1);
        assert_eq!(
            take(&found[0], &ground.held(), ground.later()),
            Err(Skip::Link)
        );
        assert!(canary.exists());
        assert!(destroy(&canary).is_err(), "not in the holding folder");
        assert!(canary.exists());
    }

    #[test]
    fn a_folder_swapped_after_looking_is_noticed() {
        let ground = Ground::new("swap");
        ground.write(r"root\work\old.tmp");
        let canary = ground.write(r"canary\old.tmp");
        let (found, _) = ground.scan();
        let (work, aside) = (ground.base.join(r"root\work"), ground.base.join("aside"));
        fs::rename(&work, &aside).expect("moved");
        ground.junction(r"root\work", "canary");
        assert!(take(&found[0], &ground.held(), ground.later()).is_err());
        // Even with the very same file behind the link.
        fs::remove_dir(&work).expect("link removed");
        ground.junction(r"root\work", "aside");
        assert_eq!(
            take(&found[0], &ground.held(), ground.later()),
            Err(Skip::Link)
        );
        assert!(canary.exists() && aside.join("old.tmp").exists());
        assert!(!ground.held().exists());
    }

    /// Someone swaps the folder for a link again and again while Headroom tries to move the file.
    #[test]
    fn a_race_never_reaches_the_personal_file() {
        let _alone = crate::HEAVY.lock();
        let ground = Ground::new("race");
        ground.write(r"root\work\old.tmp");
        let canary = ground.write(r"canary\old.tmp");
        let (found, _) = ground.scan();
        ground.junction("link", "canary");
        let (work, aside, link) = (
            ground.base.join(r"root\work"),
            ground.base.join("aside"),
            ground.base.join("link"),
        );
        let stop = AtomicBool::new(false);
        let (mut moved, mut refused) = (0, 0);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    if fs::rename(&work, &aside).is_ok() {
                        let swapped = fs::rename(&link, &work).is_ok();
                        std::thread::yield_now();
                        while swapped && fs::rename(&work, &link).is_err() {}
                        while fs::rename(&aside, &work).is_err() {}
                    }
                }
            });
            for _ in 0..10_000 {
                match take(&found[0], &ground.held(), ground.later()) {
                    Ok(()) => {
                        moved += 1;
                        let text = fs::read_to_string(ground.held()).expect("read");
                        assert!(text.contains(r"root\work"), "took the wrong file: {text}");
                        // Rust's own rename replaces files, so through the link it would itself
                        // overwrite the personal file. This one never replaces.
                        let back = || {
                            let file = open(&ground.held(), DELETE, NOBODY)?;
                            rename(&file, &work.join("old.tmp"))
                        };
                        while back().is_err() {}
                    }
                    Err(_) => refused += 1,
                }
                assert!(canary.exists());
            }
            stop.store(true, Ordering::Relaxed);
        });
        println!("race: moved {moved}, refused {refused}");
        assert!(
            moved > 0 && refused > 0,
            "both happened: {moved}, {refused}"
        );
        let text = fs::read_to_string(&canary).expect("read");
        assert!(text.contains("canary"), "the personal file holds: {text}");
    }

    #[test]
    fn what_is_in_use_stays() {
        let ground = Ground::new("busy");
        ground.write(r"root\a.tmp");
        let (found, _) = ground.scan();
        // Even a program that would let others delete the file.
        let reader = OpenOptions::new()
            .read(true)
            .share_mode(EVERYONE)
            .open(found[0].full())
            .expect("open");
        assert_eq!(
            take(&found[0], &ground.held(), ground.later()),
            Err(Skip::Busy)
        );
        drop(reader);
        fs::write(found[0].full(), "changed").expect("written");
        assert_eq!(
            take(&found[0], &ground.held(), ground.later()),
            Err(Skip::Changed)
        );
        fs::remove_file(found[0].full()).expect("removed");
        assert_eq!(
            take(&found[0], &ground.held(), ground.later()),
            Err(Skip::Changed)
        );

        // A program that runs from there. Windows lets it be renamed, Headroom does not.
        let program = ground.base.join(r"root\tool.exe");
        let windows = std::env::var("SystemRoot").expect("set");
        fs::copy(Path::new(&windows).join(r"System32\ping.exe"), &program).expect("copied");
        let mut child = Command::new(&program)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("runs");
        std::thread::sleep(Duration::from_millis(200));
        let (found, _) = ground.scan();
        let result = take(&found[0], &ground.held(), ground.later());
        child.kill().expect("ended");
        child.wait().expect("ended");
        assert_eq!(result, Err(Skip::Busy));
    }

    #[test]
    fn a_folder_with_anything_new_in_it_stays_whole() {
        let ground = Ground::new("fresh");
        ground.write(r"root\app\deep\old.tmp");
        ground.write(r"root\alone.tmp");
        assert_eq!(ground.names(), ["alone.tmp", r"app\deep\old.tmp"]);
        let new = ground.write(r"root\app\essay.docx");
        let time = UNIX_EPOCH + Duration::from_secs(ground.later());
        let file = OpenOptions::new().write(true).open(new).expect("open");
        file.set_modified(time).expect("set");
        drop(file);
        assert_eq!(ground.names(), ["alone.tmp"]);
    }

    #[test]
    fn the_real_places_pass_the_rules_and_personal_ones_do_not() {
        assert!(!clean_places().is_empty());
        for id in [FOLDERID_Documents, FOLDERID_Desktop, FOLDERID_LocalAppData] {
            assert_eq!(CleanPlace::new(&known(&id).expect("known")), None);
        }
        for bad in [
            r"C:\",
            r"C:\Windows\Installer",
            r"C:\Windows\Temp",
            r"C:\Program Files",
        ] {
            assert_eq!(CleanPlace::new(Path::new(bad)), None, "{bad}");
        }
    }
}
