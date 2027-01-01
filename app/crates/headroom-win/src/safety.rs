//! Reads what `headroom_core::safety` judges. Read only, without administrator rights, and nothing is asked from the internet.

use crate::{registry, system};
use headroom_core::safety::{Guarding, Lock, helpers, redirects};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        UI::Shell::{
            IShellItem2, PropertiesSystem::PSGetPropertyKeyFromName, SHCreateItemFromParsingName,
        },
    },
    core::HSTRING,
};
use windows_sys::Win32::{
    Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_IGNORE,
        WTD_UI_NONE, WinVerifyTrust,
    },
    System::Registry::HKEY_LOCAL_MACHINE,
};
use wmi::WMIConnection;

#[derive(Deserialize)]
#[serde(rename = "MSFT_MpComputerStatus", rename_all = "PascalCase")]
struct Watch {
    real_time_protection_enabled: Option<bool>,
    antivirus_signature_age: Option<u32>,
    quick_scan_age: Option<u32>,
    is_tamper_protected: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_UserAccount", rename_all = "PascalCase")]
struct Account {
    disabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_Share", rename_all = "PascalCase")]
struct Share {
    name: Option<String>,
}

fn number(key: &str, value: &str) -> Option<u32> {
    registry::number(HKEY_LOCAL_MACHINE, key, value)
}

/// Whether the Windows drive is locked, as the Explorer shows it. Asking BitLocker itself would need more rights.
fn lock() -> Option<Lock> {
    let (letter, ..) = system::system_drive()?;
    let state = crate::sound::on_own_thread(move || {
        // SAFETY: plain calls. The key is written before it is read, and the item lives until the end of the closure.
        unsafe {
            let mut key = PROPERTYKEY::default();
            PSGetPropertyKeyFromName(
                &HSTRING::from("System.Volume.BitLockerProtection"),
                &mut key,
            )?;
            let drive = HSTRING::from(format!("{}\\", letter.trim_end_matches('\\')));
            let item: IShellItem2 = SHCreateItemFromParsingName(&drive, None)?;
            // The number comes with a sign or without one, depending on the Windows.
            let value = item.GetProperty(&key)?;
            i32::try_from(&value).or_else(|_| u32::try_from(&value).map(|n| n as i32))
        }
    })?;
    Some(match state {
        1 | 6 => Lock::On,
        3 | 4 | 5 | 8 => Lock::Halfway,
        2 => Lock::Off,
        0 => Lock::NotOffered,
        _ => return None,
    })
}

/// True if the file carries a signature that fits it and whose maker Windows trusts.
pub fn proven(file: &Path) -> bool {
    let Some(path) = file.to_str().map(system::wide) else {
        return false;
    };
    let mut one = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut one },
        dwStateAction: WTD_STATEACTION_IGNORE,
        // Nothing is fetched for this.
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..WINTRUST_DATA::default()
    };
    let mut what = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: both structures have their right sizes and live through the call, and so does the null terminated path.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut what, (&raw mut data).cast()) == 0 }
}

/// Programs in odd places, those without a proven maker, and how many were looked at. Parts of Windows and apps from
/// the Store are left out: Windows proves those itself.
fn makers() -> (Vec<String>, (Vec<String>, usize)) {
    let folder = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
    let windows = folder("SystemRoot");
    let (temporary, home) = (folder("TEMP"), folder("USERPROFILE"));
    // One file for each app, all from one list. Asking for each app on its own took ten times as long.
    let mut files = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for part in crate::process::parts_of(|app| seen.insert(app.to_string())).unwrap_or_default() {
        if let Some(file) = crate::process::file_of_pid(part.pid) {
            files.insert(
                file.to_lowercase(),
                (part.app, std::path::PathBuf::from(file)),
            );
        }
    }
    let (mut odd, mut unproven, mut all) = (Vec::new(), Vec::new(), 0);
    let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase());
    for (path, (app, file)) in &files {
        let own = own.as_ref().is_ok_and(|own| own == path);
        if own || path.starts_with(&windows) || path.contains("\\windowsapps\\") {
            continue;
        }
        all += 1;
        if proven(file) {
            continue;
        }
        let name = headroom_core::diagnose::plain(app);
        let strange = [temporary.clone(), format!("{home}\\downloads")]
            .iter()
            .any(|place| place.len() > 10 && path.starts_with(place.as_str()));
        if strange { &mut odd } else { &mut unproven }.push(name);
    }
    (odd, (unproven, all))
}

/// Takes some seconds, because the programs that run are looked at one by one. Call it away from the screen thread.
pub fn guarding() -> Guarding {
    let running = crate::running().ok();
    // The slow part goes on beside the questions.
    let makers = std::thread::spawn(makers);
    let watch = WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Defender")
        .and_then(|windows| windows.query::<Watch>())
        .ok()
        .and_then(|list| list.into_iter().next());
    // Another antivirus program switches this one off, and then it says nothing about the laptop.
    let watch = watch.filter(|w| w.antivirus_signature_age.is_some_and(|a| a < 10_000));
    let guards = crate::deep::guards();
    let own = guards
        .as_ref()
        .is_some_and(|g| g.iter().any(|g| g.contains("Defender")));
    let watch = watch.filter(|_| own);
    let (mut guest, mut shared) = (None, None);
    if let Ok(windows) = WMIConnection::new() {
        guest = windows
            .raw_query::<Account>("SELECT Disabled FROM Win32_UserAccount WHERE LocalAccount=TRUE AND SID LIKE 'S-1-5-21-%-501'")
            .ok()
            .and_then(|a| a.first().and_then(|a| a.disabled))
            .map(|off| !off);
        shared = windows.query::<Share>().ok().map(|all| {
            let hidden = |s: &Share| s.name.as_ref().is_none_or(|n| n.ends_with('$'));
            all.iter().filter(|s| !hidden(s)).count()
        });
    }
    let wall = |name: &str| {
        let key = format!(
            r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\{name}"
        );
        number(&key, "EnableFirewall").map(|on| on != 0)
    };
    const POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |key: &str, value: &str| registry::text(HKEY_LOCAL_MACHINE, key, value);
    let hosts = system::windows_folder()
        .and_then(|w| std::fs::read(w.join(r"System32\drivers\etc\hosts")).ok())
        .map(|bytes| redirects(&String::from_utf8_lossy(&bytes)));
    let (odd, unproven) = makers
        .join()
        .ok()
        // A list without any program was not read.
        .filter(|(_, (_, looked))| *looked > 0)
        .map_or((None, None), |(a, b)| (Some(a), Some(b)));
    Guarding {
        guards,
        watches: watch.as_ref().and_then(|w| w.real_time_protection_enabled),
        list_age: watch.as_ref().and_then(|w| w.antivirus_signature_age),
        scan_age: watch.as_ref().and_then(|w| w.quick_scan_age),
        kept_on: watch.as_ref().and_then(|w| w.is_tamper_protected),
        walls: [wall("StandardProfile"), wall("PublicProfile"), wall("DomainProfile")],
        asks: number(POLICY, "EnableLUA")
            .map(|on| on != 0 && number(POLICY, "ConsentPromptBehaviorAdmin") != Some(0)),
        clean_start: number(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled")
            .map(|on| on == 1),
        core: number(
            r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity",
            "Enabled",
        )
        .map(|on| on == 1),
        remote: number(r"SYSTEM\CurrentControlSet\Control\Terminal Server", "fDenyTSConnections")
            .map(|off| off == 0),
        // The value is only there if somebody set it.
        signs_in: Some(text(&format!(r"{VERSION}\Winlogon"), "AutoAdminLogon").as_deref() == Some("1")),
        guest,
        old_sharing: Some(
            number(r"SYSTEM\CurrentControlSet\Services\mrxsmb10", "Start").is_some_and(|s| s != 4),
        ),
        lock: lock(),
        shared,
        redirected: hosts,
        build: text(VERSION, "CurrentBuildNumber").and_then(|b| b.parse().ok()),
        paused: Some(
            text(r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings", "PauseUpdatesExpiryTime")
                .is_some_and(|until| !until.is_empty()),
        ),
        restart: crate::wants_restart(),
        helpers: running.as_deref().map(helpers),
        odd,
        unproven,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_answers() {
        let g = guarding();
        // How many, and never which: this is printed into files.
        println!(
            "{:?} {:?}",
            g.lock,
            g.unproven.as_ref().map(|(u, all)| (u.len(), *all))
        );
        assert!(g.build.is_some_and(|b| b > 10_000));
        assert!(g.asks.is_some() && g.walls[1].is_some() && g.redirected.is_some());
        assert!(g.guards.is_some() && g.unproven.is_some());
        for d in headroom_core::safety::inspect(&g) {
            println!("{:?} {}", d.level, d.name);
        }
    }

    #[test]
    fn a_file_without_a_signature_is_not_proven() {
        let own = std::env::current_exe().expect("own file");
        assert!(!proven(&own));
        assert!(!proven(Path::new(r"C:\there is no such file.exe")));
    }
}
