//! Removes and brings back apps that came with Windows, the same way as Uninstall in Start: for this person only, without
//! an administrator. Only what stands in the fixed list of `headroom_core::extras`.

use crate::{places::open_text, registry};
use headroom_core::extras::{Extra, extra, extras};
use std::io;
use windows::{Management::Deployment::PackageManager, core::HSTRING};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const EDGE: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Edge";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn full_name(windows: &PackageManager, family: &str) -> Option<HSTRING> {
    // An empty text means the person who is signed in.
    let all = windows
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))
        .ok()?;
    all.into_iter()
        .find_map(|package| package.Id().ok()?.FullName().ok())
}

/// Every app of the list, and whether it is there. None if Windows does not answer.
pub fn extras_here() -> Option<Vec<(Extra, bool)>> {
    crate::system::keep_ready();
    let windows = PackageManager::new().ok()?;
    let all = extras().map(|one| (one, full_name(&windows, one.family).is_some()));
    Some(all.collect())
}

/// Waits until Windows is done. An answer of yes means that it is really gone.
pub fn remove_extra(family: &str) -> io::Result<()> {
    let one = extra(family).ok_or_else(|| io::Error::other("not an app of the list"))?;
    crate::system::keep_ready();
    let windows = PackageManager::new().map_err(io::Error::other)?;
    let Some(name) = full_name(&windows, one.family) else {
        return Ok(());
    };
    { windows.RemovePackageAsync(&name) }
        .and_then(|work| work.join())
        .map_err(io::Error::other)?;
    if full_name(&windows, one.family).is_some() {
        return Err(io::Error::other("Windows kept it"));
    }
    Ok(())
}

/// Opens its page in the Microsoft Store, where one press brings it back.
pub fn extra_in_store(family: &str) -> bool {
    extra(family)
        .is_some_and(|one| open_text(&format!("ms-windows-store://pdp/?PFN={}", one.family)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edge {
    pub there: bool,
    /// Windows allows it only in some countries.
    pub may_go: bool,
    pub starts_itself: bool,
}

pub fn edge() -> Edge {
    let there = registry::text(HKEY_LOCAL_MACHINE, EDGE, "DisplayName").is_some();
    Edge {
        there,
        may_go: there && registry::number(HKEY_LOCAL_MACHINE, EDGE, "NoRemove") != Some(1),
        starts_itself: registry::value_names(HKEY_CURRENT_USER, RUN)
            .iter()
            .any(|name| name.starts_with("MicrosoftEdgeAutoLaunch")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only looks. Nothing is removed by a test.
    #[test]
    fn this_laptop_says_what_came_with_it() {
        let all = extras_here().expect("Windows answers");
        assert_eq!(all.len(), extras().count());
        println!(
            "{:?}",
            all.iter()
                .filter(|e| e.1)
                .map(|e| e.0.name)
                .collect::<Vec<_>>()
        );
        println!("{:?}", edge());
    }

    #[test]
    fn nothing_outside_the_list_can_be_removed() {
        for other in ["", "Microsoft.WindowsStore_8wekyb3d8bbwe", "*"] {
            assert!(
                remove_extra(other).is_err() && !extra_in_store(other),
                "{other}"
            );
        }
    }
}
