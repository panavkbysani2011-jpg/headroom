use headroom_core::{CpuTimes, Memory};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, FILETIME, GetLastError},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Registry::{HKEY, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
        SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO},
        Threading::{CreateMutexW, GetSystemTimes},
    },
};

pub(crate) fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Keeps the part of Windows that connects programs ready until this program ends. Without this it is taken away when
/// the last thread that asked for it is done, also from under a thread that is still in the middle of a question.
/// That ended the whole program now and then.
pub(crate) fn keep_ready() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: takes nothing and gives a number, which is not needed because this is never taken back.
        // If it fails, everything is as it was without it.
        let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
    });
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Physical memory, or None if Windows refuses.
pub fn memory() -> Option<Memory> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the struct is valid for writes and dwLength holds its size, as the call requires.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then(|| Memory {
        used: status.ullTotalPhys - status.ullAvailPhys,
        total: status.ullTotalPhys,
    })
}

pub fn cpu_times() -> Option<CpuTimes> {
    let mut times = [FILETIME::default(); 3];
    let [idle, kernel, user] = &mut times;
    // SAFETY: three valid, separate FILETIME values.
    let ok = unsafe { GetSystemTimes(idle, kernel, user) };
    // Windows counts idle time inside kernel time.
    (ok != 0).then(|| CpuTimes {
        idle: ticks(*idle),
        total: ticks(*kernel) + ticks(*user),
    })
}

/// The drive Windows is on: its name, free bytes for this user, and total bytes.
pub fn system_drive() -> Option<(String, u64, u64)> {
    let name = std::env::var("SystemDrive").ok()?;
    let root = wide(&format!("{name}\\"));
    let (mut free, mut total) = (0, 0);
    // SAFETY: the path is null terminated and both numbers outlive the call.
    let ok =
        unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0 && total > 0).then_some((name, free, total))
}

pub fn processors() -> u32 {
    let mut info = SYSTEM_INFO::default();
    // SAFETY: the pointer is to a whole SYSTEM_INFO that we own.
    unsafe { GetSystemInfo(&mut info) };
    info.dwNumberOfProcessors
}

/// True if no other copy of the app is running for this user. The handle is kept until we exit.
pub fn single_instance(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: the name is null terminated and outlives the call.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    // SAFETY: reads the calling thread's last error, set by the line above.
    !handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

pub(crate) fn registry_number(hive: HKEY, key: &str, value: &str) -> Option<u32> {
    let (key, value) = (wide(key), wide(value));
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: strings are null terminated; data and size describe the same 4 byte buffer.
    let result = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(data)
}

/// 0 off, 1 on (unsigned apps may be blocked), 2 evaluating. None if it cannot be read.
pub fn smart_app_control() -> Option<u32> {
    registry_number(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\CI\Policy",
        "VerifiedAndReputablePolicyState",
    )
}

/// Whether a program with this plain name comes with Windows.
pub fn windows_has(app: &str) -> bool {
    let file = format!("{app}.exe");
    windows_folder()
        .is_some_and(|w| w.join("System32").join(&file).is_file() || w.join(&file).is_file())
}

/// The folder Windows is in. Asked from Windows itself, because whoever starts a program can change its variables.
pub fn windows_folder() -> Option<std::path::PathBuf> {
    let mut text = [0u16; 512];
    // SAFETY: the size passed is the length of the buffer.
    let length = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(
            text.as_mut_ptr(),
            text.len() as u32,
        )
    } as usize;
    (1..text.len())
        .contains(&length)
        .then(|| String::from_utf16_lossy(&text[..length]).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_reading_is_plausible() {
        let found = memory().map(|m| m.used > 0 && m.used < m.total);
        assert_eq!(found, Some(true));
        assert!(processors() > 0);
        assert!(cpu_times().is_some_and(|t| t.idle > 0 && t.idle < t.total));
        assert!(system_drive().is_some_and(|(_, free, total)| free <= total));
    }
}
