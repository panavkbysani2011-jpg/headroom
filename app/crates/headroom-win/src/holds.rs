//! What every app holds, for the slow watcher. Costs a few milliseconds, so it is asked once a minute at most.

use crate::{pdh::Query, process};
use headroom_core::watch::{Holds, Whole};
use std::{collections::BTreeMap, time::Duration};
use windows_sys::Win32::System::{
    ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
    Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetGuiResources},
};

/// Memory, windows and drawing parts of every app, by its plain name.
pub fn holds() -> BTreeMap<String, Holds> {
    let mut apps: BTreeMap<String, Holds> = BTreeMap::new();
    for (name, private, process) in process::private_sizes() {
        let name = headroom_core::plain_name(&name);
        // SAFETY: an open handle that may be asked. A program without windows answers 0.
        let count = |kind| unsafe { GetGuiResources(process::raw(&process), kind) };
        let app = apps.entry(name.clone()).or_insert(Holds {
            app: name,
            ..Default::default()
        });
        app.private += private;
        app.windows = app.windows.max(count(GR_USEROBJECTS));
        app.drawing = app.drawing.max(count(GR_GDIOBJECTS));
    }
    for one in process::everything().unwrap_or_default() {
        if let Some(app) = apps.get_mut(&one.app) {
            app.handles = app.handles.max(one.handles);
            app.written += one.written;
            app.parts += 1;
        }
    }
    apps
}

/// Bytes promised to all apps, and the most Windows can promise.
pub fn promised() -> Option<(u64, u64)> {
    let mut info = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    // SAFETY: the size matches the structure.
    let known = unsafe { GetPerformanceInfo(&mut info, size) } != 0;
    let bytes = |pages: usize| (pages * info.PageSize) as u64;
    known.then(|| (bytes(info.CommitTotal), bytes(info.CommitLimit)))
}

pub fn whole() -> Whole {
    let mut info = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    // SAFETY: the structure and its size match.
    let known = unsafe { GetPerformanceInfo(&mut info, size) } != 0;
    let bytes = |pages: usize| pages as u64 * info.PageSize as u64;
    Whole {
        memory: bytes(info.PhysicalTotal),
        processors: crate::processors(),
        promised: known.then(|| (bytes(info.CommitTotal), bytes(info.CommitLimit))),
        drivers: known.then(|| bytes(info.KernelNonpaged)),
        free: crate::system_drive().map(|(_, free, _)| free),
    }
}

/// Share of the busiest graphics part that each app uses, and how busy that part is with all of them, 0 to 1. Takes half a second, because it needs two looks.
pub fn graphics() -> (BTreeMap<String, f64>, Option<f64>) {
    let mut apps: BTreeMap<String, f64> = BTreeMap::new();
    let Some(query) = Query::open() else {
        return (apps, None);
    };
    let counter = query.add(r"\GPU Engine(*)\Utilization Percentage");
    query.collect();
    std::thread::sleep(Duration::from_millis(500));
    query.collect();
    let names = process::names();
    // pid_1234_luid_0x0_0xD1F5_phys_0_eng_0_engtype_3D
    let mut parts: BTreeMap<(String, String), f64> = BTreeMap::new();
    for (name, value) in query.many(counter) {
        let Some((pid, part)) = name.strip_prefix("pid_").and_then(|n| n.split_once('_')) else {
            continue;
        };
        if let Some(app) = pid.parse().ok().and_then(|pid: u32| names.get(&pid)) {
            *parts
                .entry((headroom_core::plain_name(app), part.into()))
                .or_default() += value / 100.0;
        }
    }
    let mut all: BTreeMap<String, f64> = BTreeMap::new();
    for ((app, part), share) in parts {
        *all.entry(part).or_default() += share;
        let most = apps.entry(app).or_default();
        *most = most.max(share.clamp(0.0, 1.0));
    }
    let busy = all.into_values().reduce(f64::max);
    (apps, busy.map(|b| b.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_can_be_asked() {
        let apps = holds();
        assert!(apps.len() > 5, "{}", apps.len());
        assert!(
            apps.values().any(|a| a.windows > 0),
            "something has windows"
        );
        assert!(apps.values().any(|a| a.private > 10 << 20));
        assert!(
            apps.values()
                .any(|a| a.handles > 100 && a.handles < 10_000_000)
        );
        assert!(apps.values().any(|a| a.written > 0));
        assert!(
            apps.values().any(|a| a.parts > 1),
            "something has two parts"
        );
        let whole = whole();
        assert!(whole.memory > 1 << 30);
        assert!(
            whole
                .promised
                .is_some_and(|(used, most)| used > 0 && used < most)
        );
        assert!(
            whole
                .drivers
                .is_some_and(|d| d > 10 << 20 && d < whole.memory)
        );
        let (each, busy) = graphics();
        assert!(each.values().all(|v| (0.0..=1.0).contains(v)));
        assert!(busy.is_none_or(|b| each.values().all(|v| *v <= b + 1e-9)));
    }
}
