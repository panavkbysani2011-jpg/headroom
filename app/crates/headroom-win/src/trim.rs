//! Asks apps to give back memory they have not used lately. Windows does this itself when memory runs out.

use crate::{
    front,
    process::{parts_of, processes},
    running, sound,
};
use headroom_core::{
    guard::{Moment, Part, check, needed},
    plain_name,
};
use std::collections::{BTreeMap, HashMap};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::EmptyWorkingSet,
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA},
    },
};

/// Bytes that apps can have at once.
pub fn free_memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        // SAFETY: an all-zero value is valid for this plain struct.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the struct says its own size.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullAvailPhys)
}

/// What each of these apps holds at this moment, by plain name.
pub fn held(apps: &[String]) -> HashMap<String, u64> {
    let mut all = HashMap::new();
    for process in processes().unwrap_or_default() {
        let name = plain_name(&process.name);
        if apps.contains(&name) {
            *all.entry(name).or_insert(0) += process.memory;
        }
    }
    all
}

/// Asks every app that the guard rules allow. Gives those that were asked.
pub fn trim_apps(protected: &[String]) -> Vec<String> {
    // One question for all of them. Asked app by app this took seconds, just when somebody waits for it.
    let (Ok(all), Ok(running)) = (parts_of(|_| true), running()) else {
        return Vec::new();
    };
    let mut apps: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    for part in all {
        apps.entry(part.app.clone()).or_default().push(part);
    }
    let moment = Moment {
        running,
        front: front(),
        sound: sound(),
        protected: [protected, &needed()].concat(),
    };
    let mut asked = Vec::new();
    for (name, parts) in apps {
        if check(&parts, &moment).is_err() {
            continue;
        }
        let mut worked = false;
        for part in &parts {
            // SAFETY: plain numbers; the handle is closed below. Taking a number that was used again in this
            // moment would only trim another app of the same user, which harms nothing.
            unsafe {
                let handle = OpenProcess(
                    PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    part.pid,
                );
                if !handle.is_null() {
                    worked |= EmptyWorkingSet(handle) != 0;
                    CloseHandle(handle);
                }
            }
        }
        if worked {
            asked.push(name);
        }
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn asking_for_all_at_once_finds_the_same_apps() {
        let begun = Instant::now();
        let all = parts_of(|_| true).expect("a list");
        let once = begun.elapsed();
        let names: std::collections::BTreeSet<String> = all.iter().map(|p| p.app.clone()).collect();
        assert!(names.contains("svchost") && names.len() > 20);
        let begun = Instant::now();
        let mut same = 0;
        for name in &names {
            let one = crate::parts(name).unwrap_or_default();
            let together: Vec<_> = all.iter().filter(|p| p.app == *name).collect();
            // A program may start or end in between.
            same += usize::from(one.iter().collect::<Vec<_>>() == together);
        }
        println!("once {once:?}, one by one {:?}", begun.elapsed());
        assert!(same + 8 >= names.len(), "{same} of {}", names.len());
    }
}
