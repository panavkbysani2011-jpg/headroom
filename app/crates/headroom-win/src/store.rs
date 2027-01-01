//! What is different when Headroom came from the Microsoft Store: where its data lies, how it starts with Windows,
//! and where newer versions come from.

use crate::{places::open_text, sound::on_own_thread};
use std::{io, path::PathBuf};
use windows::{
    ApplicationModel::{
        Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState as State,
    },
    core::HSTRING,
};
use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

/// The name of the start in the manifest, see tools/store/AppxManifest.xml.
const TASK: &str = "Headroom";

/// The name of the package this program runs in, if that is Headroom's own. A Headroom from the website that another
/// Store app started runs in the package of that app, and is not meant.
fn family() -> Option<String> {
    let mut name = [0u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: Windows writes at most `length` letters into a text that we own.
    let good = unsafe { GetCurrentPackageFamilyName(&mut length, name.as_mut_ptr()) } == 0;
    // The last one is the zero at the end.
    let letters = name.get(..(length as usize).checked_sub(1)?)?;
    let name = String::from_utf16_lossy(letters);
    (good && ours(&name)).then_some(name)
}

fn ours(family: &str) -> bool {
    let name = family.split('_').next().unwrap_or_default();
    name.to_lowercase().contains("headroom")
}

pub fn packaged() -> bool {
    family().is_some()
}

/// Windows deletes this folder together with the app.
pub fn store_folder() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join("Packages").join(family()?).join("LocalState"))
}

/// True if Windows started Headroom at sign-in, so that no window should open.
pub fn started_at_sign_in() -> bool {
    on_own_thread(|| AppInstance::GetActivatedEventArgs()?.Kind())
        == Some(ActivationKind::StartupTask)
}

fn state() -> Option<State> {
    on_own_thread(|| StartupTask::GetAsync(&HSTRING::from(TASK))?.join()?.State())
}

pub(crate) fn starts() -> bool {
    matches!(state(), Some(State::Enabled | State::EnabledByPolicy))
}

/// Somebody who switched it off in Windows can only switch it on there again.
pub(crate) fn set_starts(on: bool) -> io::Result<()> {
    let after = on_own_thread(move || {
        let task = StartupTask::GetAsync(&HSTRING::from(TASK))?.join()?;
        if on {
            return task.RequestEnableAsync()?.join();
        }
        task.Disable()?;
        task.State()
    });
    if after.is_some_and(|s| matches!(s, State::Enabled | State::EnabledByPolicy) == on) {
        return Ok(());
    }
    Err(io::Error::other("Windows keeps it as it is"))
}

/// Opens the page of the Store that brings new versions.
pub fn open_store_updates() -> bool {
    open_text("ms-windows-store://downloadsandupdates")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_package_counts() {
        assert!(ours("12345Somebody.Headroom_8wekyb3d8bbwe"));
        assert!(!ours("Somebody.Else_headroomheadr"));
        assert!(!packaged(), "tests do not run in a package of Headroom");
        assert!(store_folder().is_none());
    }
}
