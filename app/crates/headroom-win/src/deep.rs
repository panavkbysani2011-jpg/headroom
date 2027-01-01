//! Reads what `headroom_core::deep` judges. Read only, and without administrator rights.

use crate::{registry, system};
use headroom_core::deep::{Inside, others};
use serde::Deserialize;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY,
                PropertyStandardQuery, STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
            },
            Power::{PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex},
            Registry::HKEY_LOCAL_MACHINE,
            SystemInformation::{GetPhysicallyInstalledSystemMemory, GetTickCount64},
        },
    },
    core::GUID,
};
use wmi::WMIConnection;

#[derive(Deserialize)]
#[serde(rename = "Win32_Processor", rename_all = "PascalCase")]
struct Processor {
    thread_count: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_PhysicalMemory", rename_all = "PascalCase")]
struct Stick {
    capacity: Option<u64>,
    speed: Option<u32>,
    configured_clock_speed: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_VideoController", rename_all = "PascalCase")]
struct Graphics {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "AntiVirusProduct", rename_all = "camelCase")]
struct Guard {
    display_name: Option<String>,
    product_state: Option<u32>,
}

/// The most of its speed that the power plan in use lets the processor have, in percent.
fn speed_limit(plugged: bool) -> Option<u32> {
    const PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
    const MOST: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);
    let mut plan: *mut GUID = null_mut();
    let mut value = 0;
    // SAFETY: Windows gives a GUID that we only pass on and free. One number is written.
    let error = unsafe {
        if PowerGetActiveScheme(null_mut(), &mut plan) != 0 || plan.is_null() {
            return None;
        }
        let error = if plugged {
            PowerReadACValueIndex(null_mut(), plan, &PROCESSOR, &MOST, &mut value)
        } else {
            PowerReadDCValueIndex(null_mut(), plan, &PROCESSOR, &MOST, &mut value)
        };
        LocalFree(plan.cast());
        error
    };
    (error == 0 && (1..=100).contains(&value)).then_some(value)
}

/// True if the drive with Windows has moving parts. Asking needs no right to read the drive.
fn slow_drive() -> Option<bool> {
    let (letter, ..) = system::system_drive()?;
    let path = system::wide(&format!(r"\\.\{}", letter.trim_end_matches('\\')));
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut got = 0;
    // SAFETY: the path ends with a zero, both structures live through the call with their right sizes, and the handle is closed.
    unsafe {
        let drive = CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if drive == INVALID_HANDLE_VALUE {
            return None;
        }
        let good = DeviceIoControl(
            drive,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&raw mut answer).cast(),
            size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            &mut got,
            null_mut(),
        );
        CloseHandle(drive);
        (good != 0).then_some(answer.IncursSeekPenalty)
    }
}

fn switched_off(service: &str) -> Option<bool> {
    let key = format!(r"SYSTEM\CurrentControlSet\Services\{service}");
    registry::number(HKEY_LOCAL_MACHINE, &key, "Start").map(|start| start == 4)
}

/// Antivirus programs that are switched on.
pub(crate) fn guards() -> Option<Vec<String>> {
    WMIConnection::with_namespace_path(r"ROOT\SecurityCenter2")
        .and_then(|windows| windows.query::<Guard>())
        .ok()
        .map(|list| {
            // These four bits are 1 when it is on. 0 is off, 2 is snoozed.
            let on = |g: &Guard| g.product_state.is_some_and(|s| s & 0xF000 == 0x1000);
            let on = list.into_iter().filter(on);
            on.filter_map(|g| g.display_name).collect()
        })
}

/// Takes about a second, because Windows answers some of it slowly. Call it away from the screen thread.
/// `draining` is what the readings say about the charger.
pub fn inside(draining: Option<bool>) -> Inside {
    let whole = crate::whole();
    let mut fitted = 0;
    // SAFETY: writes one number.
    let known = unsafe { GetPhysicallyInstalledSystemMemory(&mut fitted) } != 0;
    let (mut threads, mut sticks, mut graphics) = (0, Vec::new(), Vec::new());
    if let Ok(windows) = WMIConnection::new() {
        let parts: Vec<Processor> = windows.query().unwrap_or_default();
        threads = parts.iter().filter_map(|p| p.thread_count).sum();
        let parts: Vec<Stick> = windows.query().unwrap_or_default();
        sticks.extend(
            parts
                .iter()
                .map(|s| (s.capacity.unwrap_or(0), s.speed, s.configured_clock_speed)),
        );
        let parts: Vec<Graphics> = windows.query().unwrap_or_default();
        graphics.extend(parts.into_iter().filter_map(|g| g.name));
    }
    Inside {
        memory: whole.memory,
        fitted: known.then_some(fitted * 1024),
        promised: whole.promised.map(|(_, most)| most),
        speed_limit: speed_limit(crate::plugged_in() != Some(false)),
        threads: (threads > 0).then_some((whole.processors, threads)),
        sticks,
        slow_drive: slow_drive(),
        free: system::system_drive().map(|(_, free, total)| (free, total)),
        guards: guards(),
        others: others(&crate::running().unwrap_or_default()),
        search_off: switched_off("WSearch"),
        preload_off: switched_off("SysMain"),
        // SAFETY: no conditions.
        uptime: unsafe { GetTickCount64() } / 1000,
        fast_start: registry::number(
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
            "HiberbootEnabled",
        )
        .map(|on| on == 1),
        graphics,
        draining,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_answers() {
        let inside = inside(None);
        println!("{inside:#?}");
        assert!(inside.memory > 1 << 30);
        assert!(inside.fitted.is_some_and(|f| f >= inside.memory));
        assert!(inside.speed_limit.is_some());
        assert!(inside.slow_drive.is_some());
        assert!(inside.uptime > 0);
        for detail in headroom_core::deep::inspect(&inside) {
            println!("{:?} {}: {}", detail.level, detail.name, detail.value);
        }
    }
}
