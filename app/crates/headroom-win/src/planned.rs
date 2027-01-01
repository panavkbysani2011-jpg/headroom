//! Planned tasks of Windows that start a program at sign-in or at the start. Many apps hide their startup here, where
//! Task Manager does not show it. The tasks of Windows itself are left out, because switching those off breaks things.

use crate::sound::on_own_thread;
use headroom_core::startup::{is_on, note};
use std::{fs, io, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            TaskScheduler::{
                IExecAction, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN,
                TASK_TRIGGER_BOOT, TASK_TRIGGER_LOGON, TaskScheduler,
            },
            Variant::VARIANT,
        },
    },
    core::{BSTR, Interface, Result},
};

pub struct Planned {
    /// The whole path of the task, such as "\\Maker\\Updater".
    pub path: String,
    pub name: String,
    pub on: bool,
    pub program: String,
    /// What is written behind the program.
    pub words: String,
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

fn collect(folder: &ITaskFolder, deep: usize, list: &mut Vec<Planned>) -> Result<()> {
    // SAFETY: plain calls on objects that Windows gave us and that live until the end of this function.
    unsafe {
        let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for i in 1..=tasks.Count()? {
            // A task that cannot be read is left out, the others still count.
            let Ok(task) = tasks.get_Item(&VARIANT::from(i)) else {
                continue;
            };
            let one = || -> Result<Option<Planned>> {
                let definition = task.Definition()?;
                let (triggers, mut starts) = (definition.Triggers()?, false);
                let mut count = 0;
                triggers.Count(&mut count)?;
                for j in 1..=count {
                    let mut kind = Default::default();
                    triggers.get_Item(j)?.Type(&mut kind)?;
                    starts |= kind == TASK_TRIGGER_LOGON || kind == TASK_TRIGGER_BOOT;
                }
                if !starts {
                    return Ok(None);
                }
                let actions = definition.Actions()?;
                let (mut count, mut program, mut words) = (0, BSTR::new(), BSTR::new());
                actions.Count(&mut count)?;
                if count > 0 {
                    let action = actions.get_Item(1)?;
                    let mut kind = Default::default();
                    action.Type(&mut kind)?;
                    if kind == TASK_ACTION_EXEC {
                        let run = action.cast::<IExecAction>()?;
                        run.Path(&mut program)?;
                        // Many tasks have none.
                        let _ = run.Arguments(&mut words);
                    }
                }
                Ok(Some(Planned {
                    path: task.Path()?.to_string(),
                    name: task.Name()?.to_string(),
                    on: task.Enabled()?.as_bool(),
                    program: program.to_string(),
                    words: words.to_string(),
                }))
            };
            list.extend(one().ok().flatten());
        }
        if deep == 0 {
            return Ok(());
        }
        let folders = folder.GetFolders(0)?;
        for i in 1..=folders.Count()? {
            let Ok(next) = folders.get_Item(&VARIANT::from(i)) else {
                continue;
            };
            if next.Path()?.to_string().eq_ignore_ascii_case(r"\Microsoft") {
                continue;
            }
            // Closed to this person.
            let _ = collect(&next, deep - 1, list);
        }
    }
    Ok(())
}

/// Every task of other makers that starts by itself. Reads only.
pub fn all() -> Vec<Planned> {
    on_own_thread(|| {
        let mut list = Vec::new();
        // SAFETY: a plain call on an object that Windows gave us.
        let root = unsafe { service()?.GetFolder(&BSTR::from(r"\"))? };
        collect(&root, 4, &mut list)?;
        Ok(list)
    })
    .unwrap_or_default()
}

/// Whether this person may switch it. Windows keeps each task as a file with the same rights, and opening that file for
/// writing changes nothing.
pub fn may_change(path: &str) -> bool {
    let plain = !path.contains("..") && path.starts_with('\\');
    let file: Option<PathBuf> = crate::system::windows_folder().map(|w| {
        w.join(r"System32\Tasks")
            .join(path.trim_start_matches('\\'))
    });
    plain && file.is_some_and(|f| fs::OpenOptions::new().write(true).open(f).is_ok())
}

/// On or off, in the form of the notes that Windows keeps for other startup apps. None if the task is gone.
pub fn read(path: &str) -> Option<Vec<u8>> {
    let path = path.to_string();
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us.
        let on = unsafe {
            let root = service()?.GetFolder(&BSTR::from(r"\"))?;
            root.GetTask(&BSTR::from(path))?.Enabled()?
        };
        Ok(note(on.as_bool(), 0))
    })
}

pub fn write(path: &str, new: Option<&[u8]>) -> io::Result<()> {
    if path.to_ascii_lowercase().starts_with(r"\microsoft\") {
        return Err(io::Error::other("this belongs to Windows"));
    }
    let (path, on): (String, VARIANT_BOOL) = (
        path.into(),
        if is_on(new) {
            VARIANT_TRUE
        } else {
            VARIANT_FALSE
        },
    );
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let root = service()?.GetFolder(&BSTR::from(r"\"))?;
            root.GetTask(&BSTR::from(path))?.SetEnabled(on)
        }
    })
    .ok_or_else(|| io::Error::other("Windows did not allow it"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_are_listed_and_those_of_windows_are_out_of_reach() {
        let start = std::time::Instant::now();
        for task in all() {
            println!(
                "{} on {} may change {} {}",
                task.path,
                task.on,
                may_change(&task.path),
                task.program
            );
            assert!(!task.path.starts_with(r"\Microsoft\"));
            assert_eq!(read(&task.path).map(|n| is_on(Some(&n))), Some(task.on));
        }
        println!("{:?}", start.elapsed());
        assert!(write(r"\Microsoft\Windows\Defrag\ScheduledDefrag", None).is_err());
        assert!(!may_change(r"\..\..\win.ini"));
        assert_eq!(read(r"\no such task of Headroom"), None);
    }

    /// A task of our own that runs at a time long past, switched off and on, and removed again.
    #[test]
    fn a_task_of_this_person_can_be_switched() {
        let name = format!("Headroom test {}", std::process::id());
        let tasks = |words: &[&str]| {
            let answer = std::process::Command::new("schtasks.exe")
                .args(words)
                .output();
            answer.is_ok_and(|a| a.status.success())
        };
        let made = tasks(&[
            "/create",
            "/f",
            "/tn",
            &name,
            "/tr",
            "cmd.exe /c exit",
            "/sc",
            "once",
            "/st",
            "00:00",
        ]);
        assert!(made, "Windows makes it");
        let path = format!(r"\{name}");
        let (may, first) = (may_change(&path), read(&path));
        let off = write(&path, Some(&note(false, 0)));
        let second = read(&path);
        let on = write(&path, first.as_deref());
        let third = read(&path);
        assert!(tasks(&["/delete", "/f", "/tn", &name]), "removed");
        assert!(may && off.is_ok() && on.is_ok());
        assert_eq!(first, Some(note(true, 0)));
        assert_eq!(second, Some(note(false, 0)));
        assert_eq!(third, first);
    }
}
