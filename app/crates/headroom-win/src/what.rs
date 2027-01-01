//! Everything that can be told about one file without opening it for the person: what it is, who made it, where it came
//! from, which app would open it, and which apps use it now.

use crate::system::wide;
use headroom_core::kind::{Kind, came_from, kind};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
    System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
        RmStartSession,
    },
    UI::Shell::{ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW},
};

/// Enough to find the names of the first parts of a packed file.
const FIRST: u64 = 8 * 1024;
const NOTE: u64 = 4 * 1024;

#[derive(Clone, Debug)]
pub struct What {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,
    /// Seconds since 1970.
    pub made: Option<u64>,
    pub changed: Option<u64>,
    pub read_only: bool,
    /// What it calls itself and who made it. Only programs say so.
    pub about: Option<(String, String)>,
    /// The website, if a browser left a note. Outer `None`: no note.
    pub from: Option<Option<String>>,
    /// The app that opens it.
    pub opens: Option<String>,
    /// Apps that use it now. `None` if Windows did not say.
    pub users: Option<Vec<String>>,
    /// Kept in the cloud and not on this laptop.
    pub away: bool,
}

/// The app that opens files with this ending.
fn opens(path: &Path) -> Option<String> {
    let ending = wide(&format!(".{}", path.extension()?.to_str()?));
    let mut text = [0u16; 260];
    let mut size = text.len() as u32;
    // SAFETY: null terminated ending; text and size describe the same buffer.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            ending.as_ptr(),
            std::ptr::null(),
            text.as_mut_ptr(),
            &mut size,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    let name = String::from_utf16_lossy(text.get(..end)?);
    (result == 0 && !name.is_empty()).then_some(name)
}

/// Apps that have this file open, the way an installer asks before it replaces one.
pub fn users(path: &Path) -> Option<Vec<String>> {
    let file = wide(path.to_str()?);
    let mut session = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: writes one number and a key into space of the size that Windows asks for. Ended below in every case.
    if unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) } != ERROR_SUCCESS {
        return None;
    }
    let ask = || {
        let files = [file.as_ptr()];
        // SAFETY: one null terminated path; the other lists are empty.
        let known = unsafe {
            RmRegisterResources(
                session,
                1,
                files.as_ptr(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            )
        };
        if known != ERROR_SUCCESS {
            return None;
        }
        let mut space = 16u32;
        // Another app can join between two calls, so a few tries.
        for _ in 0..4 {
            let mut list = vec![RM_PROCESS_INFO::default(); space as usize];
            let (mut needed, mut got, mut why) = (0, space, 0);
            // SAFETY: the list has room for `got` entries.
            let result =
                unsafe { RmGetList(session, &mut needed, &mut got, list.as_mut_ptr(), &mut why) };
            match result {
                ERROR_SUCCESS => {
                    let mut names: Vec<String> = list
                        .iter()
                        .take(got as usize)
                        .map(|p| {
                            let pid = p.Process.dwProcessId;
                            crate::process::app_name_of(pid).unwrap_or_else(|| {
                                let text = &p.strAppName;
                                let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                                String::from_utf16_lossy(text.get(..end).unwrap_or_default())
                            })
                        })
                        .collect();
                    names.sort();
                    names.dedup();
                    return Some(names);
                }
                ERROR_MORE_DATA => space = needed.clamp(16, 4096) + 4,
                _ => return None,
            }
        }
        None
    };
    let found = ask();
    // SAFETY: the session that was started above, once.
    unsafe { RmEndSession(session) };
    found
}

fn first(path: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Reads the first bytes of the file only. A file that is kept in the cloud is not fetched for this.
pub fn what(path: &Path) -> std::io::Result<What> {
    use std::os::windows::fs::MetadataExt;
    /// The contents are fetched when somebody opens it, or it is not here at all.
    const FETCHED: u32 = 0x0040_0000 | 0x0000_1000;
    let about = fs::symlink_metadata(path)?;
    if !about.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let away = about.file_attributes() & FETCHED != 0;
    let bytes = if away {
        Vec::new()
    } else {
        first(path, FIRST).unwrap_or_default()
    };
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().to_string());
    let seconds = |time: std::io::Result<std::time::SystemTime>| {
        Some(time.ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
    };
    let mut note = path.as_os_str().to_owned();
    note.push(":Zone.Identifier");
    let note = first(Path::new(&note), NOTE).ok();
    let from = note
        .and_then(|n| came_from(&String::from_utf8_lossy(&n)))
        // From three on it is the internet. Less is this laptop or the network at home.
        .filter(|(zone, _)| *zone >= 3)
        .map(|(_, site)| site);
    Ok(What {
        kind: kind(&name, &bytes),
        size: about.len(),
        made: seconds(about.created()),
        changed: seconds(about.modified()),
        read_only: about.permissions().readonly(),
        about: (!away)
            .then(|| crate::startup::about(path))
            .flatten()
            .filter(|(what, maker)| !what.is_empty() || !maker.is_empty()),
        from,
        opens: opens(path),
        users: users(path),
        away,
        path: path.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_described_and_its_user_named() {
        let folder = std::env::temp_dir().join(format!("headroom-what-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("made");
        let path = folder.join("picture.jpg");
        fs::write(&path, b"MZ and more").expect("written");
        let note = "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://sample.example/file\r\n";
        fs::write(folder.join("picture.jpg:Zone.Identifier"), note).expect("noted");
        let open = File::open(&path).expect("open");
        let found = what(&path).expect("described");
        assert!(found.kind.lies.is_some() && found.kind.runs);
        assert_eq!(found.from, Some(Some("sample.example".into())));
        assert_eq!(found.size, 11);
        let own = crate::own_name().expect("own name");
        assert_eq!(found.users, Some(vec![own]));
        drop(open);
        assert_eq!(users(&path), Some(vec![]));
        let _ = fs::remove_dir_all(&folder);
        assert!(what(&path).is_err());
        let own = what(&std::env::current_exe().expect("own path")).expect("described");
        assert!(own.kind.runs && own.kind.lies.is_none() && own.from.is_none());
    }
}
