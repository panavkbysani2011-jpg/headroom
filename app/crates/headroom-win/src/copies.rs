//! Where the folders of a person lie and which cloud keeps them. Only places are asked for, no file is opened.

use crate::{clean::known, registry};
use headroom_core::copies::{Copies, Folder, cloud_name, inside};
use windows_sys::{
    Win32::{
        System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Pictures},
    },
    core::GUID,
};

/// Every cloud that shows its files in File Explorer signs in here, whoever made it.
const CLOUDS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager";
const HISTORY: &str = r"Software\Microsoft\Windows\CurrentVersion\FileHistory";
/// Between 1601 and 1970, in seconds.
const TO_1970: u64 = 11_644_473_600;

/// The name and the folder of each cloud on this laptop.
fn clouds() -> Vec<(String, String)> {
    let mut list = Vec::new();
    for entry in registry::key_names(HKEY_LOCAL_MACHINE, CLOUDS) {
        let key = format!(r"{CLOUDS}\{entry}\UserSyncRoots");
        for person in registry::value_names(HKEY_LOCAL_MACHINE, &key) {
            if let Some(root) = registry::text(HKEY_LOCAL_MACHINE, &key, &person) {
                list.push((cloud_name(&entry), root));
            }
        }
    }
    list
}

pub fn copies() -> Copies {
    let clouds = clouds();
    let folder = |name: &'static str, id: &GUID| {
        let path = known(id)?;
        let text = path.to_str()?;
        let cloud = clouds.iter().find(|(_, root)| inside(text, root));
        // Windows keeps a hidden "desktop.ini" in nearly every one.
        let empty = std::fs::read_dir(&path).is_ok_and(|mut all| {
            !all.any(|f| f.is_ok_and(|f| !f.file_name().eq_ignore_ascii_case("desktop.ini")))
        });
        Some(Folder {
            name,
            cloud: cloud.map(|(name, _)| name.clone()),
            empty,
        })
    };
    let folders: Option<Vec<Folder>> = [
        folder("Desktop", &FOLDERID_Desktop),
        folder("Documents", &FOLDERID_Documents),
        folder("Pictures", &FOLDERID_Pictures),
    ]
    .into_iter()
    .collect();
    let history = registry::long(HKEY_CURRENT_USER, HISTORY, "ProtectedUpToTime")
        .map(|t| (t / 10_000_000).saturating_sub(TO_1970))
        .filter(|t| *t > 0);
    Copies { folders, history }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_laptop_tells_where_its_folders_are() {
        let copies = super::copies();
        let folders = copies.folders.expect("Windows answers");
        assert_eq!(folders.len(), 3);
        println!(
            "in a cloud: {}",
            folders.iter().filter(|f| f.cloud.is_some()).count()
        );
    }
}
