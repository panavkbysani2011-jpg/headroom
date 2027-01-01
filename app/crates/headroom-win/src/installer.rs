//! Installers in Downloads. Only looked at there, and moved to the Recycle Bin one by one when the person says so.

use crate::{about, clean};
use headroom_core::installer::{is_installer, old};
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use windows_sys::Win32::UI::Shell::FOLDERID_Downloads;

/// Links, and what is only in the cloud.
const ELSEWHERE: u32 = 0x0000_0400 | 0x0000_1000 | 0x0004_0000 | 0x0040_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct Installer {
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since 1970 when it was last written, which is when it was downloaded.
    pub at: u64,
}

fn read(path: &Path) -> Option<Installer> {
    let name = path.file_name()?.to_str()?;
    let facts = fs::symlink_metadata(path).ok()?;
    if !facts.is_file() || facts.file_attributes() & ELSEWHERE != 0 {
        return None;
    }
    // The description is only read when the name does not say it.
    let said = || about::written_in(path.to_str()?).map(|[what, ..]| what);
    let sure = is_installer(name, None)
        || (name.to_lowercase().ends_with(".exe") && is_installer(name, said().as_deref()));
    let at = { facts.modified().ok()? }.duration_since(UNIX_EPOCH).ok()?;
    sure.then(|| Installer {
        path: path.into(),
        size: facts.len(),
        at: at.as_secs(),
    })
}

fn installers_in(folder: &Path, now: u64) -> Vec<Installer> {
    let mut all: Vec<Installer> = { fs::read_dir(folder).into_iter().flatten().flatten() }
        .filter_map(|e| read(&e.path()))
        .filter(|i| old(i.at, now))
        .collect();
    all.sort_by_key(|i| std::cmp::Reverse(i.size));
    all
}

/// The old ones directly in Downloads, largest first. Folders inside are left out: the person put those in order.
pub fn installers(now: u64) -> Vec<Installer> {
    clean::known(&FOLDERID_Downloads).map_or_else(Vec::new, |folder| installers_in(&folder, now))
}

/// Moves one to the Recycle Bin, if it is still the file that was shown.
pub fn installer_to_the_bin(one: &Installer, owner: isize) -> io::Result<()> {
    if read(&one.path).as_ref() != Some(one) {
        return Err(io::Error::other("It has changed since it was listed"));
    }
    crate::develop::bin(&one.path, owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lists_installers_and_nothing_else() {
        let home = std::env::temp_dir().join(format!("headroom-installers-{}", std::process::id()));
        fs::create_dir_all(home.join("Setup.exe folder")).expect("folder");
        for name in ["sample setup.exe", "sample.msi", "essay.docx", "tool.exe"] {
            fs::write(home.join(name), name).expect("file");
        }
        let now = std::time::SystemTime::now();
        let now = now.duration_since(UNIX_EPOCH).expect("clock").as_secs();
        assert!(installers_in(&home, now).is_empty(), "all of them are new");
        let list = installers_in(&home, now + 8 * 86_400);
        let names: Vec<_> = { list.iter() }
            .filter_map(|i| i.path.file_name()?.to_str())
            .collect();
        assert_eq!(names, ["sample setup.exe", "sample.msi"]);
        // One that changed since it was shown stays where it is.
        fs::write(&list[0].path, "something else by now").expect("file");
        assert!(installer_to_the_bin(&list[0], 0).is_err());
        assert!(list[0].path.is_file());
        fs::remove_dir_all(&home).expect("own folder");
    }
}
