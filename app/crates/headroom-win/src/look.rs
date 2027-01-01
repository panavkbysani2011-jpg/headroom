//! A longer look at the whole laptop, for "Why is it slow?" and "Ready for class". Read only.

use crate::{
    pdh::{Counter, Query},
    process::app_name_of,
    sensors::battery,
    system::{memory, processors, system_drive, wide},
};
use headroom_core::{
    checkup::Battery,
    class::{Class, Microphone},
    diagnose::{DriveLoad, Load, Look},
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, ClientToScreen,
            CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
        },
    },
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey,
            RegGetValueW, RegOpenKeyExW,
        },
        SystemInformation::GetTickCount64,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindowVisible,
    },
};

/// Starts measuring when it is made and gives the averages since then.
pub struct Watch {
    query: Query,
    processor: Option<Counter>,
    traffic: Option<Counter>,
    memory: Option<Counter>,
    all: Option<Counter>,
    fetched: Option<Counter>,
    drivers: Option<Counter>,
    idle: Option<Counter>,
    wait: Option<Counter>,
    limit: Option<Counter>,
    heat: Option<Counter>,
    tasks: Vec<f64>,
}

/// Work that takes about 50 ms on a free laptop, like drawing a page. Less would tell nothing: Windows lets
/// very short work go first even on a busy laptop. Returns milliseconds.
pub fn small_task() -> f64 {
    let start = Instant::now();
    let mut sum = 0u64;
    for i in 0..40_000_000u64 {
        sum = std::hint::black_box(sum.wrapping_mul(31).wrapping_add(i));
    }
    std::hint::black_box(sum);
    start.elapsed().as_secs_f64() * 1000.0
}

impl Watch {
    pub fn start() -> Option<Self> {
        let query = Query::open()?;
        let this = Watch {
            processor: query.add(r"\Process(*)\% Processor Time"),
            traffic: query.add(r"\Process(*)\IO Data Bytes/sec"),
            memory: query.add(r"\Process(*)\Working Set - Private"),
            all: query.add(r"\Processor(_Total)\% Processor Time"),
            fetched: query.add(r"\Memory\Pages Input/sec"),
            drivers: query.add(r"\Memory\Pool Nonpaged Bytes"),
            idle: query.add(r"\PhysicalDisk(*)\% Idle Time"),
            wait: query.add(r"\PhysicalDisk(*)\Avg. Disk sec/Transfer"),
            limit: query.add(r"\Processor Information(_Total)\% Performance Limit"),
            heat: query.add(r"\Thermal Zone Information(*)\Temperature"),
            tasks: Vec::new(),
            query,
        };
        this.query.collect();
        Some(this)
    }

    /// Waits for `time` while timing small tasks in this very program. For tests: the app times them in a program
    /// of its own, because Windows holds back one whose window is out of sight.
    pub fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.tasks.push(small_task());
            std::thread::sleep(Duration::from_millis(450));
        }
    }

    /// The averages since the start.
    pub fn finish(mut self) -> Look {
        self.query.collect();
        let cores = processors();
        let mut apps: BTreeMap<String, Load> = BTreeMap::new();
        let mut add = |counter, put: fn(&mut Load, f64)| {
            for (name, value) in self.query.many(counter) {
                // Several parts of one app are called "app", "app#1", "app#2".
                let name = name.split('#').next().unwrap_or(&name).to_lowercase();
                if name != "_total" && name != "idle" {
                    let load = apps.entry(name.clone()).or_default();
                    load.app = name;
                    put(load, value);
                }
            }
        };
        add(self.processor, |load, v| load.processor += v);
        add(self.traffic, |load, v| load.traffic += v);
        add(self.memory, |load, v| load.memory += v as u64);
        let apps: Vec<Load> = apps
            .into_values()
            .map(|load| Load {
                processor: load.processor / 100.0 / f64::from(cores.max(1)),
                ..load
            })
            .collect();

        let waits: BTreeMap<String, f64> = self.query.many(self.wait).into_iter().collect();
        let drives: Vec<DriveLoad> = self
            .query
            .many(self.idle)
            .into_iter()
            .filter(|(name, _)| name != "_Total")
            .map(|(name, idle)| DriveLoad {
                busy: 1.0 - (idle / 100.0).clamp(0.0, 1.0),
                wait: waits.get(&name).map(|seconds| seconds * 1000.0),
                // "0 C: D:" is drive number 0.
                name: name
                    .split_once(' ')
                    .map_or(name.clone(), |(_, letters)| letters.to_string()),
            })
            .collect();

        self.tasks.sort_by(f64::total_cmp);
        // The middle one, so a single hiccup does not decide.
        let task = self.tasks.get(self.tasks.len() / 2).copied();
        let mut power = SYSTEM_POWER_STATUS::default();
        // SAFETY: writes one structure that we own.
        let saver = unsafe { GetSystemPowerStatus(&mut power) } != 0;
        Look {
            cores,
            memory: memory(),
            fetched: self.query.one(self.fetched),
            drivers: self.query.one(self.drivers).map(|v| v as u64),
            processor: self
                .query
                .one(self.all)
                .map(|v| (v / 100.0).clamp(0.0, 1.0)),
            limit: self.query.one(self.limit).map(|v| v / 100.0),
            heat: self
                .query
                .many(self.heat)
                .into_iter()
                .map(|(_, kelvin)| kelvin - 273.15)
                .filter(|c| (1.0..130.0).contains(c))
                .reduce(f64::max),
            drives: self.idle.is_some().then_some(drives),
            apps: (!apps.is_empty()).then_some(apps),
            frozen: frozen(),
            battery: battery(),
            saver: saver.then_some(power.SystemStatusFlag == 1),
            space: system_drive(),
            // SAFETY: takes nothing.
            uptime: unsafe { GetTickCount64() } / 1000,
            task,
        }
    }
}

/// Apps with a window on screen that has not answered Windows for five seconds.
pub fn frozen() -> Vec<String> {
    let mut names: Vec<String> = frozen_pids().into_iter().filter_map(app_name_of).collect();
    names.sort();
    names.dedup();
    names
}

/// Points of the window in front, some of its lines from left to right, as they are on the screen. They are only counted
/// and never kept. None if there is no window or if it is small.
pub fn front_points() -> Option<Vec<u32>> {
    const LINES: i32 = 64;
    let mut place = RECT::default();
    // SAFETY: takes nothing. A window that closed meanwhile only makes the next call fail.
    let window = crate::front::real(unsafe { GetForegroundWindow() });
    let mut corner = POINT::default();
    // SAFETY: two places of ours are filled.
    let known = unsafe {
        GetClientRect(window, &mut place) != 0 && ClientToScreen(window, &mut corner) != 0
    };
    let (wide, high) = (place.right, place.bottom);
    if !known || wide < 300 || high < 200 || wide > 20_000 {
        return None;
    }
    let mut points = vec![0u32; wide as usize * LINES as usize];
    let mut about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            // Less than nothing means from the top down.
            biHeight: -LINES,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: every surface and picture made here is given back here, and the old picture is put back before. The room
    // for the points is exactly as large as the size in `about` says: four bytes for each.
    let good = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let copy = CreateCompatibleDC(screen);
        let picture = CreateCompatibleBitmap(screen, wide, LINES);
        let old = SelectObject(copy, picture as _);
        // Lines in between are left out, not mixed, so that thin letters stay as they are.
        SetStretchBltMode(copy, COLORONCOLOR);
        let taken = StretchBlt(
            copy, 0, 0, wide, LINES, screen, corner.x, corner.y, wide, high, SRCCOPY,
        ) != 0;
        SelectObject(copy, old);
        let read = GetDIBits(
            copy,
            picture,
            0,
            LINES as u32,
            points.as_mut_ptr().cast(),
            &mut about,
            DIB_RGB_COLORS,
        );
        DeleteObject(picture as _);
        DeleteDC(copy);
        ReleaseDC(std::ptr::null_mut(), screen);
        taken && read == LINES
    };
    good.then_some(points)
}

/// Programs that show a window.
pub(crate) fn pids_with_windows() -> Vec<u32> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: `list` is the vector below, which outlives EnumWindows. A window that closed meanwhile only makes
        // the calls fail.
        unsafe {
            if IsWindowVisible(window) != 0 {
                GetWindowThreadProcessId(window, &mut pid);
                (*(list as *mut Vec<u32>)).push(pid);
            }
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: the callback matches the type and uses the vector only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut pids) as LPARAM) };
    pids
}

/// Windows keeps some windows open without showing them, for example those of apps that it put to sleep itself. They
/// cannot answer, and nobody misses it.
fn hidden(window: HWND) -> bool {
    let mut cloaked = 0_u32;
    // SAFETY: writes one number, whose size is given. A window that closed meanwhile only makes the call fail.
    let known = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    } == 0;
    known && cloaked != 0
}

/// Programs with a window that a person can go to, and whether a part of it is in view right now. A window behind the one
/// in front is not in view if that one covers all of it.
pub fn windowed() -> Vec<(u32, bool)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        let mut place = RECT::default();
        let mut pid = 0;
        // SAFETY: `list` is the vector below, which outlives EnumWindows. A window that closed meanwhile only makes
        // the calls fail.
        unsafe {
            if IsWindowVisible(window) != 0
                && GetWindowTextLengthW(window) > 0
                && GetWindowRect(window, &mut place) != 0
                && place.right > place.left
                && !hidden(window)
            {
                GetWindowThreadProcessId(window, &mut pid);
                let small = IsIconic(window) != 0;
                (*(list as *mut Vec<(HWND, u32, bool, RECT)>)).push((window, pid, small, place));
            }
        }
        1
    }
    let mut all: Vec<(HWND, u32, bool, RECT)> = Vec::new();
    // SAFETY: the callback matches the type and uses the vector only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut all) as LPARAM) };
    // SAFETY: takes nothing.
    let first = unsafe { GetForegroundWindow() };
    let mut front = RECT::default();
    // SAFETY: writes one place. Without a window in front it fails and the place stays empty.
    let known = unsafe { GetWindowRect(first, &mut front) } != 0;
    all.into_iter()
        .map(|(window, pid, small, place)| {
            let covered = known
                && window != first
                && place.left >= front.left
                && place.top >= front.top
                && place.right <= front.right
                && place.bottom <= front.bottom;
            (pid, !small && !covered)
        })
        .collect()
}

pub(crate) fn frozen_pids() -> Vec<u32> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        let mut place = RECT::default();
        let mut pid = 0;
        // SAFETY: `list` is the vector below, which outlives EnumWindows. A window that closed
        // meanwhile only makes the calls fail.
        unsafe {
            if IsWindowVisible(window) != 0
                && IsHungAppWindow(window) != 0
                && GetWindowRect(window, &mut place) != 0
                && place.right > place.left
                && !hidden(window)
            {
                // The copy that Windows lays over it hangs too, but it belongs to Windows.
                GetWindowThreadProcessId(crate::front::real(window), &mut pid);
                (*(list as *mut Vec<u32>)).push(pid);
            }
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: the callback matches the type and uses the vector only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut pids) as LPARAM) };
    pids.sort_unstable();
    pids.dedup();
    pids
}

fn text_value(hive: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut text = [0u16; 64];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: strings are null terminated; text and size describe the same buffer.
    let result = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
}

/// Windows makes this key when an update needs a restart, and removes it afterwards.
pub fn wants_restart() -> Option<bool> {
    let key =
        wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired");
    let mut handle = std::ptr::null_mut();
    // SAFETY: null terminated key; one handle written, closed below.
    match unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, key.as_ptr(), 0, KEY_READ, &mut handle) } {
        ERROR_SUCCESS => {
            // SAFETY: the handle was just opened.
            unsafe { RegCloseKey(handle) };
            Some(true)
        }
        ERROR_FILE_NOT_FOUND => Some(false),
        _ => None,
    }
}

fn microphone() -> Option<Microphone> {
    const ALLOWED: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    if crate::sound::microphones()? == 0 {
        return Some(Microphone::Missing);
    }
    let desktop = format!(r"{ALLOWED}\NonPackaged");
    let answers = [
        text_value(HKEY_LOCAL_MACHINE, ALLOWED, "Value"),
        text_value(HKEY_CURRENT_USER, ALLOWED, "Value"),
        text_value(HKEY_CURRENT_USER, &desktop, "Value"),
    ];
    if answers.iter().flatten().any(|a| a == "Deny") {
        return Some(Microphone::Blocked);
    }
    // The switch of this user has to be known. The others are missing on some versions of Windows.
    answers[1].as_ref().map(|_| Microphone::Ready)
}

/// Outer `None`: no answer. Inner `None`: a computer without a battery.
pub(crate) fn battery_known() -> Option<Option<Battery>> {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes one structure that we own.
    let known = unsafe { GetSystemPowerStatus(&mut power) } != 0;
    let found: Option<Battery> = battery();
    // Flag 128 is Windows' way of saying that there is no battery.
    (known && (found.is_some() || power.BatteryFlag & 128 != 0)).then_some(found)
}

/// Everything for "Ready for class" except the internet.
pub fn class_facts() -> Class {
    Class {
        battery: battery_known(),
        internet: None,
        microphone: microphone(),
        space: system_drive(),
        restart: wants_restart(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_in_front_can_be_looked_at_in_a_moment() {
        let begun = Instant::now();
        let points = front_points();
        println!(
            "{:?} points in {:?}",
            points.as_ref().map(Vec::len),
            begun.elapsed()
        );
        // Nobody may be signed in where the tests run.
        assert!(points.is_none_or(|p| p.len() >= 64 * 300 && p.len() % 64 == 0));
    }

    #[test]
    fn a_short_look_has_every_reading_the_rules_need() {
        let mut watch = Watch::start().expect("counters");
        watch.wait(Duration::from_millis(1200));
        let look = watch.finish();
        let apps = look.apps.expect("apps");
        // Programs that Headroom may not open itself are here too.
        for name in ["system", "svchost", "dwm"] {
            assert!(apps.iter().any(|a| a.app == name), "{name}");
        }
        let sum: f64 = apps.iter().map(|a| a.processor).sum();
        assert!((0.0..1.3).contains(&sum), "{sum}");
        assert!(look.processor.is_some_and(|p| (0.0..=1.0).contains(&p)));
        assert!(
            look.drives
                .is_some_and(|d| d.iter().all(|d| !d.name.is_empty()))
        );
        assert!(look.task.is_some_and(|t| t > 0.1));
        assert!(look.fetched.is_some() && look.drivers.is_some_and(|d| d > 1 << 20));
        assert!(look.saver.is_some() && look.space.is_some());
    }

    #[test]
    fn class_facts_are_read() {
        let class = class_facts();
        assert!(class.restart.is_some() && class.battery.is_some());
    }
}
