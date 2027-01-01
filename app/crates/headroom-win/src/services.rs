//! Services that run now, with the program behind each. Only reads: Headroom switches none of them on or off.

use crate::{startup::about, system::wide};
use headroom_core::services::{Service, program};
use std::{collections::HashMap, path::Path};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, SC_ENUM_PROCESS_INFO, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_QUERY_CONFIG,
    SERVICE_WIN32,
};

/// Closes itself.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: open, and closed only here.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// # Safety
/// `text` is null or a null terminated text that is still there.
unsafe fn read(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: see above. Stops at the zero.
    let letters = unsafe {
        let len = (0..4096).take_while(|i| *text.add(*i) != 0).count();
        std::slice::from_raw_parts(text, len)
    };
    String::from_utf16_lossy(letters)
}

/// Name, title and number of the process of each that runs.
fn running(all: &Handle) -> Option<Vec<(String, String, u32)>> {
    let (mut needed, mut count) = (0, 0);
    let mut memory: Vec<u64> = Vec::new();
    // The list may grow between two questions.
    for _ in 0..4 {
        let mut from = 0;
        let size = size_of_val(memory.as_slice()) as u32;
        // SAFETY: the size is that of the memory, which is aligned to eight; the group may be null.
        let good = unsafe {
            EnumServicesStatusExW(
                all.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                memory.as_mut_ptr().cast(),
                size,
                &mut needed,
                &mut count,
                &mut from,
                std::ptr::null(),
            )
        };
        if good != 0 {
            // SAFETY: Windows wrote so many entries at the start of this memory.
            let list = unsafe {
                std::slice::from_raw_parts(
                    memory.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                    if memory.is_empty() { 0 } else { count as usize },
                )
            };
            let one = |s: &ENUM_SERVICE_STATUS_PROCESSW| {
                // SAFETY: the texts lie in the same memory, which is still there.
                let (name, title) = unsafe { (read(s.lpServiceName), read(s.lpDisplayName)) };
                (name, title, s.ServiceStatusProcess.dwProcessId)
            };
            return Some(list.iter().map(one).collect());
        }
        if needed == 0 || needed > 1 << 22 {
            return None;
        }
        memory = vec![0; (size as usize + needed as usize).div_ceil(8) + 512];
    }
    None
}

/// The line with the program of one service.
fn line(all: &Handle, name: &str) -> Option<String> {
    let name = wide(name);
    // SAFETY: an open handle and a null terminated text.
    let one = unsafe { OpenServiceW(all.0, name.as_ptr(), SERVICE_QUERY_CONFIG) };
    if one.is_null() {
        return None;
    }
    let one = Handle(one);
    // Windows never needs more than this for one service.
    let mut memory = [0u64; 1024];
    let mut needed = 0;
    // SAFETY: the size is that of the memory, which is aligned to eight.
    let good = unsafe {
        QueryServiceConfigW(
            one.0,
            memory.as_mut_ptr().cast(),
            size_of_val(&memory) as u32,
            &mut needed,
        )
    };
    if good == 0 {
        return None;
    }
    // SAFETY: Windows wrote the structure at the start of this memory, and its texts behind it.
    Some(unsafe {
        let told = &*memory.as_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        read(told.lpBinaryPathName)
    })
}

/// `None` if Windows does not answer.
pub fn services() -> Option<Vec<Service>> {
    // SAFETY: both names may be null, which means this laptop.
    let all = unsafe {
        OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        )
    };
    if all.is_null() {
        return None;
    }
    let all = Handle(all);
    let memory: HashMap<u32, u64> = { crate::processes().unwrap_or_default().into_iter() }
        .map(|p| (p.pid, p.memory))
        .collect();
    let list = running(&all)?
        .into_iter()
        .filter_map(|(name, title, process)| {
            let file = program(&line(&all, &name)?);
            // Most services of Windows share one program. Its file need not be read a hundred times.
            let shared = file.to_lowercase().ends_with("svchost.exe");
            let maker = (!shared)
                .then(|| about(Path::new(&file)))
                .flatten()
                .map(|a| a.1);
            Some(Service {
                title: if title.is_empty() { name } else { title },
                file,
                maker: maker.unwrap_or_default(),
                process,
                memory: memory.get(&process).copied().unwrap_or(0),
            })
        });
    Some(list.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_tells_its_services() {
        let start = std::time::Instant::now();
        let all = services().expect("Windows answers");
        let teams = headroom_core::services::teams(&all);
        println!("services {} in {:?}", all.len(), start.elapsed());
        for team in &teams {
            println!(
                "service of {}: {} ({} MB)",
                team.name,
                team.detail,
                team.memory >> 20
            );
        }
        assert!(all.len() > 20, "Windows itself has more than that");
        assert!(all.iter().any(|s| s.memory > 0));
    }
}
