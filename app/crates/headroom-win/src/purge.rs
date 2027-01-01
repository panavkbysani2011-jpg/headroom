//! Clears memory that only an administrator may clear: of services, of other accounts and of Windows' own file cache.
//!
//! Headroom itself never runs with those rights. The person says yes once. Then a copy of the program lies in
//! "Program Files", where nobody without those rights can change it, and Windows starts it when Headroom asks.
//! That copy takes nothing but numbers and can do nothing but clear memory.

use crate::{
    clean::elevated,
    process::{processes, right},
    sound::on_own_thread,
    system::wide,
};
use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows::{
    Win32::System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        TaskScheduler::{
            IRegisteredTask, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_SERVICE_ACCOUNT,
            TASK_STATE_QUEUED, TASK_STATE_RUNNING, TaskScheduler,
        },
        Variant::VARIANT,
    },
    core::{BSTR, Result},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        Com::CoTaskMemFree,
        Memory::SetSystemFileCacheSize,
        ProcessStatus::EmptyWorkingSet,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA},
    },
    UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW},
};

const TASK: &str = "Headroom clear memory";
const FOLDER: &str = "Headroom";
const PROGRAM: &str = "headroom-clear.exe";
/// Everybody may read and start the task who sits at the laptop. Only administrators may change it.
const WHO: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)";
/// So many programs can be left alone at most. More would be a mistake.
const MOST: usize = 2000;

/// What is cleared. The numbers are added up.
pub const PROGRAMS: u32 = 1;
pub const FILES: u32 = 2;
/// Waiting changes are written to the drive, so their memory is free as well.
pub const CHANGED: u32 = 4;
pub const TWINS: u32 = 8;
/// What Windows keeps ready to open things faster. Clearing it makes the numbers no better and the laptop slower,
/// so Headroom only does it in its own measurements.
pub const READY: u32 = 16;

/// What Headroom clears when it is asked to.
pub const USUAL: u32 = PROGRAMS | FILES | CHANGED;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetSystemInformation(class: i32, what: *mut core::ffi::c_void, size: u32) -> i32;
}

/// Our place in "Program Files". Asked from Windows, because the names in the environment can be changed by anyone.
fn place() -> Option<PathBuf> {
    let mut text = std::ptr::null_mut();
    // SAFETY: the place for the answer is ours. The text ends with a zero and is given back below, also after an error.
    unsafe {
        let code = SHGetKnownFolderPath(
            &FOLDERID_ProgramFiles,
            KF_FLAG_DEFAULT as u32,
            std::ptr::null_mut(),
            &mut text,
        );
        let mut length = 0;
        while code == 0 && *text.add(length) != 0 {
            length += 1;
        }
        let path =
            (code == 0).then(|| String::from_utf16_lossy(std::slice::from_raw_parts(text, length)));
        CoTaskMemFree(text.cast());
        path.map(|path| PathBuf::from(path).join(FOLDER))
    }
}

fn service() -> Result<ITaskService> {
    let none = VARIANT::default();
    // SAFETY: plain calls; the thread was made ready for COM by `on_own_thread`.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&none, &none, &none, &none)?;
        Ok(service)
    }
}

fn task() -> Result<IRegisteredTask> {
    // SAFETY: plain calls on objects that Windows gave us.
    unsafe {
        service()?
            .GetFolder(&BSTR::from("\\"))?
            .GetTask(&BSTR::from(TASK))
    }
}

/// True if the person has said yes and everything is still in place.
pub fn can_purge() -> bool {
    // The Store takes no app that needs an administrator for any part.
    !headroom_core::store::from_store()
        && place().is_some_and(|p| p.join(PROGRAM).is_file())
        && on_own_thread(|| task().map(|_| ())).is_some()
}

fn description(program: &str) -> String {
    let program = program.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Author>Headroom</Author><Description>Clears memory when Headroom asks. Does nothing by itself. Can be switched off in the settings of Headroom.</Description></RegistrationInfo>
<Principals><Principal id="A"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowStartOnDemand>true</AllowStartOnDemand><ExecutionTimeLimit>PT1M</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="A"><Exec><Command>{program}</Command><Arguments>--clear $(Arg0)</Arguments></Exec></Actions>
</Task>"#
    )
}

/// The part with administrator rights: puts the copy and the task in place, or takes both away.
pub fn settle_purge(on: bool) -> io::Result<()> {
    if !elevated() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let folder = place().ok_or(io::ErrorKind::NotFound)?;
    let program = folder.join(PROGRAM);
    let failed = || io::Error::other("Windows did not take the task");
    if on {
        fs::create_dir_all(&folder)?;
        fs::copy(std::env::current_exe()?, &program)?;
        let xml = description(&program.to_string_lossy());
        return on_own_thread(move || {
            let none = VARIANT::default();
            // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure.
            unsafe {
                service()?.GetFolder(&BSTR::from("\\"))?.RegisterTask(
                    &BSTR::from(TASK),
                    &BSTR::from(xml),
                    TASK_CREATE_OR_UPDATE.0,
                    &VARIANT::from(BSTR::from("SYSTEM")),
                    &none,
                    TASK_LOGON_SERVICE_ACCOUNT,
                    &VARIANT::from(BSTR::from(WHO)),
                )?;
            }
            Ok(())
        })
        .ok_or_else(failed);
    }
    // The task goes first, so nothing is left that points to a missing program.
    let gone = on_own_thread(|| {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let folder = service()?.GetFolder(&BSTR::from("\\"))?;
            if folder.GetTask(&BSTR::from(TASK)).is_ok() {
                folder.DeleteTask(&BSTR::from(TASK), 0)?;
            }
        }
        Ok(())
    });
    gone.ok_or_else(failed)?;
    match fs::remove_file(&program) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    // Only if it is empty.
    let _ = fs::remove_dir(&folder);
    Ok(())
}

/// Asks Windows to ask the person, and waits up to two minutes for the answer. Gives whether it is on afterwards.
pub fn ask_purge(on: bool) -> bool {
    let Ok(program) = std::env::current_exe() else {
        return can_purge();
    };
    let [verb, program, words] = [
        "runas",
        &program.to_string_lossy(),
        if on { "--clear-on" } else { "--clear-off" },
    ]
    .map(wide);
    // SAFETY: all texts are null terminated and live until the call returns.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            program.as_ptr(),
            words.as_ptr(),
            std::ptr::null(),
            0,
        )
    };
    let start = Instant::now();
    // The question itself is already answered here. Only the work of a second is left.
    while answer as usize > 32 && start.elapsed() < Duration::from_secs(15) {
        if can_purge() == on {
            return on;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    can_purge()
}

/// The numbers of the programs that keep everything: the app in front, who plays sound, and what the person protects.
pub fn left_alone(protected: &[String]) -> Vec<u32> {
    let sounding = crate::sound().unwrap_or_default();
    let mut names = protected.to_vec();
    names.extend(crate::front());
    names.extend(headroom_core::guard::needed());
    let all = processes().unwrap_or_default();
    all.iter()
        .filter(|p| {
            let name = headroom_core::plain_name(&p.name);
            sounding.contains(&p.pid)
                || names.contains(&name)
                || headroom_core::play::guarded(&name)
        })
        .map(|p| p.pid)
        .collect()
}

/// Starts the copy and waits until it is done. `leave` are the numbers of the programs that are not touched.
pub fn purge(what: u32, leave: &[u32]) -> bool {
    let words = std::iter::once(what)
        .chain(leave.iter().copied().take(MOST))
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure.
        unsafe {
            let run = task()?.Run(&VARIANT::from(BSTR::from(words)))?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(60));
                // A run that is over can no longer be asked.
                if run.Refresh().is_err()
                    || !run
                        .State()
                        .is_ok_and(|s| s == TASK_STATE_RUNNING || s == TASK_STATE_QUEUED)
                {
                    break;
                }
            }
        }
        Ok(())
    })
    .is_some()
}

/// The first number says what, the others which programs stay as they are. Anything else is refused.
fn understood(words: &str) -> Option<(u32, Vec<u32>)> {
    let numbers: Option<Vec<u32>> = words.split(',').map(|n| n.parse().ok()).collect();
    let mut numbers = numbers?;
    if numbers.len() > MOST + 1 {
        return None;
    }
    let what = numbers.remove(0);
    (1..32).contains(&what).then_some((what, numbers))
}

/// The work itself, in the copy that Windows starts with administrator rights.
pub fn purge_here(words: &str) -> bool {
    let Some((what, leave)) = understood(words) else {
        return false;
    };
    if !elevated() {
        return false;
    }
    right(windows_sys::w!("SeIncreaseQuotaPrivilege"));
    right(windows_sys::w!("SeProfileSingleProcessPrivilege"));
    right(windows_sys::w!("SeDebugPrivilege"));
    if what & PROGRAMS != 0 {
        for one in processes().unwrap_or_default() {
            // The picture on the screen and the sound would stop for a moment.
            let name = one.name.to_lowercase();
            if leave.contains(&one.pid) || name.starts_with("dwm") || name.starts_with("audiodg") {
                continue;
            }
            // SAFETY: plain numbers; the handle is closed here. Windows refuses what it protects.
            unsafe {
                let handle = OpenProcess(
                    PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    one.pid,
                );
                if !handle.is_null() {
                    EmptyWorkingSet(handle);
                    CloseHandle(handle);
                }
            }
        }
    }
    if what & FILES != 0 {
        // SAFETY: only numbers. The largest ones mean: empty it now, and keep the limits as they are.
        unsafe { SetSystemFileCacheSize(usize::MAX, usize::MAX, 0) };
    }
    // The orders for the lists of memory: 3 writes changes down, 4 empties what is kept ready.
    for (part, order) in [(CHANGED, 3i32), (READY, 4)] {
        if what & part != 0 {
            let mut order = order;
            // SAFETY: the question takes one number of this size.
            unsafe { NtSetSystemInformation(80, (&raw mut order).cast(), 4) };
        }
    }
    if what & TWINS != 0 {
        // Pages with the same contents become one.
        let mut answer = [0usize; 2];
        // SAFETY: the place is as large as the answer, an unused handle and a count.
        unsafe {
            NtSetSystemInformation(130, (&raw mut answer).cast(), size_of_val(&answer) as u32)
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_only_numbers() {
        assert_eq!(understood("7"), Some((7, vec![])));
        assert_eq!(understood("1,4,88"), Some((1, vec![4, 88])));
        for bad in [
            "",
            "0",
            "32",
            "7,",
            "7 --install",
            "7,x",
            "-1",
            "7;8",
            "\"7\"",
        ] {
            assert_eq!(understood(bad), None, "{bad}");
        }
        let long = vec!["7"; MOST + 2].join(",");
        assert_eq!(understood(&long), None);
    }

    #[test]
    fn without_the_rights_nothing_happens() {
        if !elevated() {
            assert!(!purge_here("1"));
            assert!(settle_purge(true).is_err());
        }
    }

    #[test]
    fn only_administrators_can_change_the_copy() {
        let place = place().expect("Windows knows it");
        assert!(place.ends_with(FOLDER) && place.is_absolute());
        if !elevated() && !place.exists() {
            assert!(fs::create_dir(&place).is_err());
        }
        assert!(description("C:\\A & B\\x.exe").contains("A &amp; B"));
    }
}
