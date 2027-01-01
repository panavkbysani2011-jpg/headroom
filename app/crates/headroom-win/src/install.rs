//! What Windows needs to know about an installed Headroom: shortcuts, the entry under Installed apps.

use crate::{clean::known, registry, system::wide};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            IPersistFile,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Storage::FileSystem::SYNCHRONIZE,
    System::{
        Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        Threading::OpenMutexW,
    },
    UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_System},
};

const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Headroom";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shortcut {
    StartMenu,
    Desktop,
}

/// The number Windows gives this version of itself.
pub fn windows_build() -> Option<u32> {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    registry::text(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber")?
        .parse()
        .ok()
}

/// True while some program holds the mutex with this name.
pub fn is_running(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: the name is null terminated; the handle is closed at once.
    unsafe {
        let handle = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if handle.is_null() {
            return false;
        }
        CloseHandle(handle);
    }
    true
}

fn shortcut_file(which: Shortcut) -> Option<PathBuf> {
    let folder = known(match which {
        Shortcut::StartMenu => &FOLDERID_Programs,
        Shortcut::Desktop => &FOLDERID_Desktop,
    })?;
    Some(folder.join("Headroom.lnk"))
}

/// Makes the shortcut to this program, or removes it.
pub fn set_shortcut(which: Shortcut, program: Option<&Path>) -> io::Result<()> {
    let file = shortcut_file(which).ok_or_else(|| io::Error::other("no such folder"))?;
    let Some(program) = program else {
        return match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let make = || -> windows::core::Result<()> {
        // SAFETY: plain calls on this thread. If it was set up before, that is fine too.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(program))?;
            link.SetDescription(&HSTRING::from("Shows what your laptop is doing"))?;
            let folder = program.parent().unwrap_or(program);
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(file.as_path()), true)
        }
    };
    make().map_err(io::Error::other)
}

/// Adds Headroom to Installed apps in Windows Settings.
pub fn register(program: &Path, version: &str, size: u64) -> io::Result<()> {
    let shown = program.display();
    let folder = program.parent().unwrap_or(program).display().to_string();
    // Headroom may be the reason that a laptop got slower too, so it says when it came.
    let day = crate::local_time()
        .chars()
        .take(10)
        .filter(|c| *c != '-')
        .collect();
    for (name, value) in [
        ("InstallDate", day),
        ("DisplayName", "Headroom".to_string()),
        ("DisplayVersion", version.to_string()),
        ("Publisher", "Headroom".to_string()),
        ("DisplayIcon", format!("\"{shown}\",0")),
        ("InstallLocation", folder),
        ("UninstallString", format!("\"{shown}\" --uninstall")),
        (
            "QuietUninstallString",
            format!("\"{shown}\" --uninstall --quiet"),
        ),
    ] {
        registry::set_text(HKEY_CURRENT_USER, ENTRY, name, &value)?;
    }
    for (name, value) in [
        ("EstimatedSize", (size / 1024) as u32),
        ("NoModify", 1),
        ("NoRepair", 1),
    ] {
        registry::set_number(HKEY_CURRENT_USER, ENTRY, name, value)?;
    }
    Ok(())
}

/// The folder Headroom is installed in, if Windows knows about it.
pub fn installed_at() -> Option<PathBuf> {
    registry::text(HKEY_CURRENT_USER, ENTRY, "InstallLocation").map(PathBuf::from)
}

pub fn unregister() -> io::Result<()> {
    registry::delete_key(HKEY_CURRENT_USER, ENTRY)
}

/// Deletes this very program and then its folder if that is empty, once the program has ended.
/// A running program cannot delete its own file, so Windows' own command line waits for up to a minute.
/// The command is fixed. The two paths are handed over as variables, so no letter in them is read as a command.
pub fn delete_own_program(program: &Path, folder: &Path) -> io::Result<()> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let system = known(&FOLDERID_System).ok_or_else(|| io::Error::other("no system folder"))?;
    Command::new(system.join("cmd.exe"))
        .raw_arg(concat!(
            r#"/d /v:off /c "for /l %i in (1,1,60) do @(del /f /q "%HEADROOM_FILE%" >nul 2>&1 & "#,
            r#"if not exist "%HEADROOM_FILE%" (rmdir "%HEADROOM_FOLDER%" >nul 2>&1 & exit) & "#,
            r#"ping -n 2 127.0.0.1 >nul)""#
        ))
        .env("HEADROOM_FILE", program)
        .env("HEADROOM_FOLDER", folder)
        .current_dir(system)
        .creation_flags(NO_WINDOW)
        .spawn()
        .map(drop)
}

/// Where apps go that are installed for one person only.
pub fn program_folder() -> Option<PathBuf> {
    Some(
        known(&windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData)?
            .join("Programs")
            .join("Headroom"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder name full of letters that mean something to the command line.
    #[test]
    fn a_strange_folder_name_is_only_a_name() {
        let base = std::env::temp_dir().join(format!("headroom-own-{}", std::process::id()));
        let folder = base.join("a & b (c) %TEMP% ^d !e! 'f'");
        fs::create_dir_all(&folder).expect("made");
        let (program, other) = (folder.join("headroom.exe"), base.join("other.txt"));
        fs::write(&program, "x").expect("written");
        fs::write(&other, "x").expect("written");
        delete_own_program(&program, &folder).expect("starts");
        for _ in 0..100 {
            if !folder.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!folder.exists(), "file and folder are gone");
        assert!(other.exists(), "and nothing else");
        fs::remove_dir_all(&base).expect("removed");
    }

    #[test]
    fn windows_tells_its_build_and_who_runs() {
        assert!(windows_build().is_some_and(|b| b > 10_000));
        let name = format!(r"Local\Headroom.test.mutex.{}", std::process::id());
        assert!(!is_running(&name));
        assert!(crate::single_instance(&name));
        assert!(is_running(&name));
    }
}
