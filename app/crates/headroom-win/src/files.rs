//! Windows' own Open and Save boxes. They only return a place the person chose.

use crate::system::wide;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OPENFILENAMEW,
};

fn ask(owner: isize, save: bool, name: &str, kind: &str, ending: &str) -> Option<PathBuf> {
    let filter: Vec<u16> = format!("{kind}\0*.{ending}\0\0").encode_utf16().collect();
    let ending = wide(ending);
    let mut path = [0u16; 1024];
    for (to, from) in path.iter_mut().zip(name.encode_utf16().take(200)) {
        *to = from;
    }
    let mut request = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrDefExt: ending.as_ptr(),
        Flags: OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: every pointer is to a null terminated buffer that outlives the call.
    let chosen = unsafe {
        if save {
            GetSaveFileNameW(&mut request)
        } else {
            GetOpenFileNameW(&mut request)
        }
    };
    let end = path.iter().position(|c| *c == 0)?;
    (chosen != 0).then(|| OsString::from_wide(&path[..end]).into())
}

/// Blocks until the person answers, so call it away from the screen thread. None if cancelled.
/// Windows itself asks before an existing file is replaced.
pub fn ask_save(owner: isize, name: &str, kind: &str, ending: &str) -> Option<PathBuf> {
    ask(owner, true, name, kind, ending)
}

pub fn ask_open(owner: isize, kind: &str, ending: &str) -> Option<PathBuf> {
    ask(owner, false, "", kind, ending)
}
