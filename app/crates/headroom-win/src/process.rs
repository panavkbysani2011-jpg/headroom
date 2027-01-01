use crate::system::{ticks, wide};
use headroom_core::{
    Process,
    aware::Seen,
    changes::{Laptop, Speed},
    guard::Part,
};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use windows_sys::Wdk::System::{
    SystemInformation::NtQuerySystemInformation,
    Threading::{NtQueryInformationProcess, ProcessIoPriority},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        STILL_ACTIVE,
    },
    Security::{
        AdjustTokenPrivileges, GetLengthSid, GetTokenInformation, LUID_AND_ATTRIBUTES,
        LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Memory::{
            GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_DISABLE,
            QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE,
            QUOTA_LIMITS_HARDWS_MIN_ENABLE, SetProcessWorkingSetSizeEx,
        },
        ProcessStatus::{
            EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
            PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::{
            GetCurrentProcess, GetExitCodeProcess, GetPriorityClass, GetProcessInformation,
            GetProcessTimes, INFINITE, IsProcessCritical, MEMORY_PRIORITY_INFORMATION, OpenProcess,
            OpenProcessToken, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_STATE, PROCESS_PROTECTION_LEVEL_INFORMATION,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
            PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROTECTION_LEVEL_NONE,
            ProcessMemoryPriority, ProcessPowerThrottling, ProcessProtectionLevelInfo,
            QueryFullProcessImageNameW, SetPriorityClass, SetProcessInformation, TerminateProcess,
            WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId},
};

// windows-sys has the question but not the order.
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetInformationProcess(
        process: HANDLE,
        class: i32,
        value: *const core::ffi::c_void,
        length: u32,
    ) -> i32;
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// Closes the handle when dropped, so no path can leak it.
pub(crate) struct Handle(pub(crate) HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned open by Windows and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn open(pid: u32, access: u32) -> io::Result<Handle> {
    // SAFETY: takes no pointers; a null result is checked.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(Handle(handle))
    }
}

/// Private working set (what Task Manager shows); the whole working set on older Windows.
fn memory_of(process: &Handle) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
    let pointer = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
    let large = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    // SAFETY: the size passed matches the buffer behind the pointer.
    if unsafe { GetProcessMemoryInfo(process.0, pointer, large) } != 0 {
        return Some(counters.PrivateWorkingSetSize as u64);
    }
    let small = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the smaller structure is the start of the larger one.
    (unsafe { GetProcessMemoryInfo(process.0, pointer, small) } != 0)
        .then_some(counters.WorkingSetSize as u64)
}

fn cpu_time_of(process: &Handle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four valid, separate FILETIME values.
    let ok = unsafe { GetProcessTimes(process.0, created, exited, kernel, user) };
    (ok != 0).then(|| ticks(*kernel) + ticks(*user))
}

/// Number, number of the process that started it, and file name.
type Row = (u32, u32, String);

/// The last list. One costs Windows about 12 ms, and in one round it is asked for by several parts of the program.
static LAST: Mutex<Option<(Instant, Arc<Vec<Row>>)>> = Mutex::new(None);
/// A list this old is still good enough to say what runs.
const FRESH: Duration = Duration::from_millis(1000);

fn keep(list: Vec<Row>) -> Arc<Vec<Row>> {
    let list = Arc::new(list);
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), list.clone()));
    list
}

/// Number and file name of everything that runs, at most a second old.
fn all() -> io::Result<Arc<Vec<Row>>> {
    let last = LAST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match last {
        Some((at, list)) if at.elapsed() < FRESH => Ok(list),
        _ => family(),
    }
}

/// Everything that runs at this moment.
pub(crate) fn family() -> io::Result<Arc<Vec<Row>>> {
    let row = |name, entry: &Entry| (entry.pid as u32, entry.parent as u32, name);
    match each_process(row) {
        Some(list) if !list.is_empty() => Ok(keep(list)),
        _ => snapshot().map(keep),
    }
}

/// The slower way, if Windows does not answer the short question.
fn snapshot() -> io::Result<Vec<Row>> {
    // SAFETY: takes no pointers; the result is checked.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut list = Vec::new();
    // SAFETY: the snapshot is open and dwSize is set.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while more != 0 {
        let length = entry.szExeFile.iter().position(|&c| c == 0);
        let name = &entry.szExeFile[..length.unwrap_or(entry.szExeFile.len())];
        let name = String::from_utf16_lossy(name);
        list.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        // SAFETY: same snapshot and entry as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(list)
}

/// What every process holds and has worked. One question to Windows for all of them, so also those that nobody may open.
pub fn processes() -> io::Result<Vec<Process>> {
    match every_process() {
        Some(list) if !list.is_empty() => Ok(list),
        _ => measured(),
    }
}

/// The start of what Windows writes for each process. The rest is not needed.
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    next: u32,
    threads: u32,
    private: i64,
    faults: u32,
    threads_most: u32,
    cycles: u64,
    created: i64,
    user: i64,
    kernel: i64,
    name_bytes: u16,
    name_room: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
    parent: usize,
    // Handles, session, and memory in other ways of counting.
    between: [u64; 14],
    // Reads, writes and other work: first how often, then how many bytes.
    times: [u64; 3],
    bytes: [u64; 3],
}

const EVERY_PROCESS: i32 = 5;
const TOO_SMALL: i32 = 0xC000_0004_u32 as i32;

fn every_process() -> Option<Vec<Process>> {
    each_process(|name, entry| Process {
        pid: entry.pid as u32,
        name,
        memory: entry.private.max(0) as u64,
        cpu_time: (entry.user + entry.kernel).max(0) as u64,
    })
}

/// What Windows has promised to each app, whether it is in memory or in the file on the drive.
pub fn promises() -> Vec<(String, u64)> {
    let mut all = std::collections::BTreeMap::<String, u64>::new();
    let each = each_process(|name, entry| (app_name(&name), entry.between[13]));
    for (app, bytes) in each.unwrap_or_default() {
        *all.entry(app).or_default() += bytes;
    }
    all.into_iter().collect()
}

/// Everything that says what each program does and which one started it, in one question.
pub fn everything() -> Option<Vec<Seen>> {
    let both = each_process(|name, entry| {
        let seen = Seen {
            pid: entry.pid as u32,
            parent: entry.parent as u32,
            started: entry.created.max(0) as u64,
            app: app_name(&name),
            cpu_time: (entry.user + entry.kernel).max(0) as u64,
            bytes: entry.bytes[0].saturating_add(entry.bytes[1]),
            written: entry.bytes[1],
            handles: entry.between[0] as u32,
            memory: entry.private.max(0) as u64,
            promised: entry.between[13],
        };
        (seen, (entry.pid as u32, entry.parent as u32, name))
    })?;
    let (seen, rows): (Vec<Seen>, Vec<Row>) = both.into_iter().unzip();
    keep(rows);
    Some(seen)
}

/// One question to Windows for all processes, without opening any of them.
fn each_process<T>(make: impl Fn(String, &Entry) -> T) -> Option<Vec<T>> {
    BUFFER.with(|buffer| {
        let mut buffer = buffer.try_borrow_mut().ok()?;
        let all = ask_all(&mut buffer, make);
        // After a moment with very many processes the room is given back.
        buffer.truncate(BUFFER_KEPT);
        buffer.shrink_to(BUFFER_KEPT);
        all
    })
}

/// 1 MB. An answer on an ordinary laptop takes about half of it.
const BUFFER_KEPT: usize = 128 * 1024;

thread_local! {
    /// The same room for every question of one thread. New room each time means that Windows has to clear it first, page
    /// by page. u64 elements give the 8 byte alignment that the entries need.
    static BUFFER: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn ask_all<T>(buffer: &mut Vec<u64>, make: impl Fn(String, &Entry) -> T) -> Option<Vec<T>> {
    if buffer.is_empty() {
        buffer.resize(64 * 1024, 0);
    }
    let mut written = 0;
    for _ in 0..4 {
        let size = u32::try_from(size_of_val(buffer.as_slice())).ok()?;
        // SAFETY: the size passed is the size of the buffer.
        let status = unsafe {
            NtQuerySystemInformation(
                EVERY_PROCESS,
                buffer.as_mut_ptr().cast(),
                size,
                &mut written,
            )
        };
        match status {
            0.. => return Some(entries(buffer, written as usize, &make)),
            // New processes may start between two questions, so a little more than asked for.
            TOO_SMALL => buffer.resize(written as usize / 8 + 8 * 1024, 0),
            _ => return None,
        }
    }
    None
}

fn entries<T>(buffer: &[u64], written: usize, make: impl Fn(String, &Entry) -> T) -> Vec<T> {
    let bytes = buffer.as_ptr().cast::<u8>();
    let end = written.min(size_of_val(buffer));
    let mut list = Vec::new();
    let mut at = 0;
    while at + size_of::<Entry>() <= end {
        // SAFETY: the entry lies inside the buffer, checked above. Windows starts each one at a multiple of 8.
        let entry = unsafe { bytes.add(at).cast::<Entry>().read_unaligned() };
        let start = entry.name as usize;
        let length = usize::from(entry.name_bytes);
        let inside = start >= bytes as usize && start + length <= bytes as usize + end;
        // Number 0 is not a program: it is the time in which nothing runs.
        if entry.pid != 0 && inside && length > 0 {
            // SAFETY: the name lies inside the same buffer, checked above, and names start at even places.
            let name = unsafe { std::slice::from_raw_parts(entry.name, length / 2) };
            list.push(make(String::from_utf16_lossy(name), &entry));
        }
        if entry.next == 0 {
            break;
        }
        at += entry.next as usize;
    }
    list
}

/// The slower way: only processes that this user may open.
fn measured() -> io::Result<Vec<Process>> {
    let list = family()?;
    let measured = list.iter().filter_map(|(pid, _, name)| {
        let (pid, name) = (*pid, name.clone());
        let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
        Some(Process {
            pid,
            name,
            memory: memory_of(&process)?,
            cpu_time: cpu_time_of(&process)?,
        })
    });
    Ok(measured.collect())
}

/// Every process that may be asked: file name, memory only it can use (also what lies in the page file), and itself.
pub(crate) fn private_sizes() -> impl Iterator<Item = (String, u64, Handle)> {
    family()
        .unwrap_or_default()
        .to_vec()
        .into_iter()
        .filter_map(|(pid, _, name)| {
            let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
            let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            // SAFETY: the structure asked for is the start of this larger one.
            let known = unsafe {
                GetProcessMemoryInfo(
                    process.0,
                    (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
                    size,
                )
            } != 0;
            known.then_some((name, counters.PrivateUsage as u64, process))
        })
}

pub(crate) fn raw(process: &Handle) -> HANDLE {
    process.0
}

pub(crate) fn names() -> BTreeMap<u32, String> {
    let list = all().unwrap_or_default();
    list.iter()
        .map(|(pid, _, name)| (*pid, name.clone()))
        .collect()
}

/// Bytes each app has read and written since it started, by its plain name.
pub fn traffic() -> BTreeMap<String, u64> {
    let mut apps = BTreeMap::new();
    let list = each_process(|name, entry| (app_name(&name), entry.bytes[0] + entry.bytes[1]));
    for (app, bytes) in list.unwrap_or_default() {
        *apps.entry(app).or_default() += bytes;
    }
    apps
}

/// "Chrome.exe" and "chrome" are the same app.
pub fn app_name(file: &str) -> String {
    headroom_core::plain_name(file)
}

/// The names of all running apps, for the guard rules.
pub fn running() -> io::Result<Vec<String>> {
    Ok(all()?.iter().map(|(_, _, name)| app_name(name)).collect())
}

/// The numbers of all parts of an app that run now.
pub fn numbers(app: &str) -> io::Result<Vec<u32>> {
    let all = all()?;
    let own = all.iter().filter(|(_, _, name)| app_name(name) == app);
    Ok(own.map(|(pid, ..)| *pid).collect())
}

/// When a process started. Together with its number this names it for ever, because numbers are used again.
fn started(process: &Handle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four valid, separate FILETIME values.
    let ok = unsafe { GetProcessTimes(process.0, created, exited, kernel, user) };
    (ok != 0).then(|| ticks(*created))
}

pub(crate) fn started_at(pid: u32) -> Option<u64> {
    started(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?)
}

/// Ends a process by force, if this number still belongs to the one that was started then.
pub(crate) fn end_same(pid: u32, begun: u64) -> io::Result<()> {
    let process = open_same(pid, begun, PROCESS_TERMINATE)?
        .ok_or_else(|| io::Error::other("It is not running any more"))?;
    // SAFETY: an open handle with the right to end it.
    if unsafe { TerminateProcess(process.0, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn owner(window: isize) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: writes one number; a window that is gone only makes it fail.
    unsafe { GetWindowThreadProcessId(window as _, &mut pid) };
    (pid != 0).then_some(pid)
}

/// Seconds since a process was started.
pub(crate) fn age(pid: u32) -> Option<f64> {
    let start = started(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs_f64();
    // Windows counts in ten-millionths of a second since 1601.
    let start = start as f64 / 1e7 - 11_644_473_600.0;
    Some((now - start).max(0.0))
}

/// The user a process runs as, as the bytes of its Windows ID.
fn user_of(process: HANDLE) -> Option<Vec<u8>> {
    let mut token = std::ptr::null_mut();
    // SAFETY: writes one handle, which is closed by `Handle`.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = Handle(token);
    // Larger than any user ID, and aligned for the structure at its start.
    let mut space = [0u64; 32];
    let mut size = 0;
    // SAFETY: the size passed is the size of our own space. On success it starts with a TOKEN_USER
    // whose pointer leads into the same space.
    unsafe {
        let ok = GetTokenInformation(
            token.0,
            TokenUser,
            space.as_mut_ptr().cast(),
            size_of_val(&space) as u32,
            &mut size,
        );
        if ok == 0 {
            return None;
        }
        let sid = (*space.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let len = GetLengthSid(sid) as usize;
        Some(std::slice::from_raw_parts(sid.cast::<u8>(), len).to_vec())
    }
}

fn file_of(process: &Handle) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut len = text.len() as u32;
    // SAFETY: the length passed is the length of our own text.
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, text.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| String::from_utf16_lossy(&text[..len as usize]))
}

/// The file a program was started with, such as the script of a server. Only the first word that looks like a file,
/// because other words can hold passwords.
pub(crate) fn says(pid: u32) -> Option<String> {
    const COMMAND_LINE: i32 = 60;
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let mut data = vec![0u64; 8 * 1024];
    let size = size_of_val(data.as_slice()) as u32;
    // SAFETY: open handle; the size is that of the buffer.
    let status = unsafe {
        NtQueryInformationProcess(
            process.0,
            COMMAND_LINE,
            data.as_mut_ptr().cast(),
            size,
            std::ptr::null_mut(),
        )
    };
    if status < 0 {
        return None;
    }
    // A length in bytes, then the letters, which stand behind these 16 bytes in the same buffer.
    let bytes = (data[0] & 0xffff) as usize;
    let start = (data[1] as usize).checked_sub(data.as_ptr() as usize)?;
    if start + bytes > size as usize || !start.is_multiple_of(2) {
        return None;
    }
    // SAFETY: inside the buffer, checked above, and at an even place.
    let letters = unsafe {
        std::slice::from_raw_parts(
            data.as_ptr().cast::<u8>().add(start).cast::<u16>(),
            bytes / 2,
        )
    };
    let line = String::from_utf16_lossy(letters);
    let (_, words) = headroom_core::programs::split_line(&line)?;
    let file = words
        .split_whitespace()
        .map(|w| w.trim_matches('"'))
        .find(|w| {
            !w.starts_with(['-', '/'])
                && !w.contains(['=', '@', ':']) | w.contains(r":\")
                && w.contains(['.', '\\'])
        })?;
    Some(file.chars().take(160).collect())
}

pub(crate) fn file_of_pid(pid: u32) -> Option<String> {
    file_of(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?)
}

/// Whether the file of this program lies in the folder of Windows.
pub(crate) fn in_windows(pid: u32) -> bool {
    let folder = crate::system::windows_folder().map(|f| f.to_string_lossy().to_lowercase());
    file_of_pid(pid)
        .zip(folder)
        .is_some_and(|(file, folder)| file.to_lowercase().starts_with(&format!("{folder}\\")))
}

/// The name of this very program, as it is in lists of apps.
pub fn own_name() -> Option<String> {
    Some(app_name(
        std::env::current_exe().ok()?.file_name()?.to_str()?,
    ))
}

fn part(pid: u32, app: String, me: Option<&Vec<u8>>, windows: Option<&str>) -> Part {
    let mut part = Part {
        pid,
        started: 0,
        // Its helpers have the same name and are part of it.
        own: pid == std::process::id() || own_name().is_none_or(|own| own == app),
        app,
        same_user: None,
        inside_windows: None,
        critical: None,
        shielded: None,
    };
    // What cannot be asked stays "not known", which the guard rules treat as no.
    let Ok(process) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
        return part;
    };
    part.started = started(&process).unwrap_or(0);
    part.same_user = me.and_then(|me| Some(*me == user_of(process.0)?));
    part.inside_windows = file_of(&process)
        .zip(windows)
        .map(|(file, windows)| file.to_lowercase().starts_with(windows));
    let mut critical = 0;
    let mut shield = PROCESS_PROTECTION_LEVEL_INFORMATION::default();
    // SAFETY: open handle; each size matches the value behind its pointer.
    unsafe {
        if IsProcessCritical(process.0, &mut critical) != 0 {
            part.critical = Some(critical != 0);
        }
        let ok = GetProcessInformation(
            process.0,
            ProcessProtectionLevelInfo,
            (&raw mut shield).cast(),
            size_of::<PROCESS_PROTECTION_LEVEL_INFORMATION>() as u32,
        );
        if ok != 0 {
            part.shielded = Some(shield.ProtectionLevel != PROTECTION_LEVEL_NONE);
        }
    }
    part
}

/// Every running part of one app, with what the guard rules need to know.
pub fn parts(app: &str) -> io::Result<Vec<Part>> {
    parts_of(|name| name == app)
}

/// The same for all apps that are wanted.
pub(crate) fn parts_of(mut wanted: impl FnMut(&str) -> bool) -> io::Result<Vec<Part>> {
    // SAFETY: takes nothing; the answer needs no closing.
    let me = user_of(unsafe { GetCurrentProcess() });
    let windows = crate::system::windows_folder()
        .map(|folder| format!("{}\\", folder.to_string_lossy().to_lowercase()));
    let mut among = |list: &[Row]| -> Vec<Part> {
        { list.iter() }
            .map(|(pid, _, name)| (*pid, app_name(name)))
            .filter(|(_, name)| wanted(name))
            .map(|(pid, name)| part(pid, name, me.as_ref(), windows.as_deref()))
            .collect()
    };
    let found = among(&all()?);
    // It may have started just now.
    Ok(if found.is_empty() {
        among(&family()?)
    } else {
        found
    })
}

pub(crate) fn app_name_of(pid: u32) -> Option<String> {
    let file = file_of_pid(pid)?;
    Some(app_name(Path::new(&file).file_name()?.to_str()?))
}

/// The app someone is using now.
pub fn front() -> Option<String> {
    // SAFETY: takes nothing. A null window is refused by the next calls.
    let mut window = crate::front::real(unsafe { GetForegroundWindow() });
    let app = |window| {
        let mut pid = 0;
        // SAFETY: writes one number. A bad window gives 0.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        app_name_of(pid)
    };
    let name = app(window)?;
    if name != "applicationframehost" {
        return Some(name);
    }
    // Store apps sit inside a frame that belongs to Windows. The app itself is one window deeper.
    let class = wide("Windows.UI.Core.CoreWindow");
    // SAFETY: the class name is null terminated; the other pointers may be null.
    window = unsafe {
        FindWindowExW(
            window,
            std::ptr::null_mut(),
            class.as_ptr(),
            std::ptr::null(),
        )
    };
    app(window)
}

/// Seconds of processor time that this very program has used since it started, all processors together.
pub fn own_work() -> Option<f64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four valid, separate FILETIME values; the handle of this process needs no closing.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) };
    (ok != 0).then(|| (ticks(*kernel) + ticks(*user)) as f64 / 1e7)
}

/// Bytes of memory that this very program holds.
pub fn own_memory() -> Option<u64> {
    memory_of(&open(std::process::id(), PROCESS_QUERY_LIMITED_INFORMATION).ok()?)
}

/// Gives back what this very program does not use now. Windows brings back what is touched again. True if it worked.
pub fn rest_myself() -> bool {
    // SAFETY: the handle of this process is always valid and needs no closing.
    unsafe { EmptyWorkingSet(GetCurrentProcess()) != 0 }
}

/// Number and start time of this process, for the watcher.
pub fn myself() -> Option<(u32, u64)> {
    let pid = std::process::id();
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    Some((pid, started(&process)?))
}

/// Waits until this very process has ended. Returns at once if it already has. True if it crashed, and not if it was
/// closed or ended by somebody.
pub fn wait_for_end(pid: u32, start: u64) -> bool {
    let mut code = 0;
    if let Ok(process) = open(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)
        && started(&process) == Some(start)
    {
        // SAFETY: open handle.
        unsafe {
            WaitForSingleObject(process.0, INFINITE);
            GetExitCodeProcess(process.0, &mut code);
        }
    }
    // Numbers that begin with C are what Windows gives for a crash. Ctrl+C is one of them, but no crash.
    code >> 28 == 0xC && code != 0xC000_013A
}

/// Opens a process only if it is still the same one. The check and the work use one handle,
/// so the number cannot be given to another process in between.
fn open_same(pid: u32, start: u64, access: u32) -> io::Result<Option<Handle>> {
    let process = match open(pid, access | PROCESS_QUERY_LIMITED_INFORMATION) {
        Ok(process) => process,
        // Windows' way of saying that no process has this number.
        Err(e) if e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut code = 0;
    // SAFETY: open handle; writes one number.
    let ended =
        unsafe { GetExitCodeProcess(process.0, &mut code) } != 0 && code != STILL_ACTIVE as u32;
    Ok((started(&process) == Some(start) && !ended).then_some(process))
}

/// Asks one process to give back memory it has not used lately. Its data stays: Windows keeps it elsewhere.
pub fn trim(pid: u32, started: u64) -> bool {
    let process = open_same(pid, started, PROCESS_SET_QUOTA);
    // SAFETY: open handle.
    process.is_ok_and(|p| p.is_some_and(|p| unsafe { EmptyWorkingSet(p.0) } != 0))
}

/// The room a process had before a fence was put around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    least: usize,
    most: usize,
    flags: u32,
}

/// Lets a process keep no more memory at once than `most` bytes. It can still ask for more: Windows then moves what
/// it used least out of the way, its own things and not those of others. None if that is not possible.
pub fn fence(pid: u32, started: u64, most: u64) -> Option<Room> {
    let process = open_same(pid, started, PROCESS_SET_QUOTA).ok()??;
    let mut old = Room {
        least: 0,
        most: 0,
        flags: 0,
    };
    // SAFETY: open handle; three numbers of ours are filled.
    let known = unsafe {
        GetProcessWorkingSetSizeEx(process.0, &mut old.least, &mut old.most, &mut old.flags)
    } != 0;
    let most = usize::try_from(most).ok()?.max(old.least + (8 << 20));
    let flags = QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_ENABLE;
    // SAFETY: open handle; plain numbers.
    (known && unsafe { SetProcessWorkingSetSizeEx(process.0, old.least, most, flags) } != 0)
        .then_some(old)
}

/// Windows lets a program reserve room only after it switched on a right that every person has. True if it is on.
fn may_reserve() -> bool {
    static MAY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MAY.get_or_init(|| right(windows_sys::w!("SeIncreaseWorkingSetPrivilege")))
}

/// Switches a right on that this program may have. `name` ends with a zero.
pub(crate) fn right(name: windows_sys::core::PCWSTR) -> bool {
    let mut token = std::ptr::null_mut();
    // SAFETY: our own process; the place for the handle is ours.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) } == 0 {
        return false;
    }
    let token = Handle(token);
    let mut wish = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: Default::default(),
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: a fixed name with its end; the structures are ours. The last error tells whether it was granted.
    unsafe {
        LookupPrivilegeValueW(std::ptr::null(), name, &mut wish.Privileges[0].Luid) != 0
            && AdjustTokenPrivileges(
                token.0,
                0,
                &wish,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
            && GetLastError() == 0
    }
}

/// Keeps `least` bytes of what a process holds in memory, so that others cannot push it out. The opposite of a fence,
/// and `unfence` ends it. None if that is not possible.
pub fn shield(pid: u32, started: u64, least: u64) -> Option<Room> {
    if !may_reserve() {
        return None;
    }
    let process = open_same(pid, started, PROCESS_SET_QUOTA).ok()??;
    let mut old = Room {
        least: 0,
        most: 0,
        flags: 0,
    };
    // SAFETY: open handle; three numbers of ours are filled.
    let known = unsafe {
        GetProcessWorkingSetSizeEx(process.0, &mut old.least, &mut old.most, &mut old.flags)
    } != 0;
    let least = usize::try_from(least).ok()?;
    if !known || least <= old.least {
        return None;
    }
    let most = old.most.max(least + (64 << 20));
    let flags = QUOTA_LIMITS_HARDWS_MIN_ENABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE;
    // SAFETY: open handle; plain numbers. Windows refuses it if there is not enough memory for it.
    (unsafe { SetProcessWorkingSetSizeEx(process.0, least, most, flags) } != 0).then_some(old)
}

/// Takes the fence or the shield away again.
pub fn unfence(pid: u32, started: u64, old: Room) -> bool {
    let Ok(Some(process)) = open_same(pid, started, PROCESS_SET_QUOTA) else {
        return false;
    };
    let hard = old.flags & QUOTA_LIMITS_HARDWS_MAX_ENABLE != 0;
    let flags = QUOTA_LIMITS_HARDWS_MIN_DISABLE
        | if hard {
            QUOTA_LIMITS_HARDWS_MAX_ENABLE
        } else {
            QUOTA_LIMITS_HARDWS_MAX_DISABLE
        };
    // SAFETY: open handle; plain numbers.
    unsafe { SetProcessWorkingSetSizeEx(process.0, old.least, old.most, flags) != 0 }
}

/// The real laptop.
pub struct Windows;

impl Laptop for Windows {
    fn speed(&self, pid: u32, started: u64) -> io::Result<Option<Speed>> {
        let process = open_same(pid, started, 0)?;
        process.map(|process| speed(&process)).transpose()
    }

    fn set_speed(&self, pid: u32, started: u64, speed: Speed) -> io::Result<Option<()>> {
        let process = open_same(pid, started, PROCESS_SET_INFORMATION)?;
        process
            .map(|process| set_speed(&process, speed))
            .transpose()
    }

    fn pause(&self, pid: u32, started: u64, stand: bool) -> io::Result<Option<()>> {
        let Some(process) = open_same(pid, started, PROCESS_SUSPEND_RESUME)? else {
            return Ok(None);
        };
        // SAFETY: an open handle with the right for this. Nothing of the process is lost: its threads only wait.
        let status = unsafe {
            if stand {
                NtSuspendProcess(process.0)
            } else {
                NtResumeProcess(process.0)
            }
        };
        if status < 0 {
            return Err(io::Error::other(format!("pause: {status:X}")));
        }
        Ok(Some(()))
    }

    fn children(&self, of: &[(u32, u64, u64)]) -> io::Result<Vec<Vec<(u32, u64)>>> {
        let list = family()?;
        Ok(of.iter().map(|one| started_by(&list, *one)).collect())
    }
}

/// Everything in this list that the process started, directly or not.
fn started_by(
    list: &[(u32, u32, String)],
    (pid, start, since): (u32, u64, u64),
) -> Vec<(u32, u64)> {
    // Windows counts in ten-millionths of a second since 1601.
    let since = (since + 11_644_473_600) * 10_000_000;
    let mut found: Vec<(u32, u64)> = Vec::new();
    let mut next = Some((pid, start));
    let mut looked = 0;
    while let Some((parent, parent_start)) = next {
        for (child, _, _) in list.iter().filter(|(_, of, _)| *of == parent) {
            let handle = open(*child, PROCESS_QUERY_LIMITED_INFORMATION).ok();
            // Older than its "parent" means that the number was used again.
            if let Some(begun) = handle.and_then(|process| started(&process))
                && begun >= since.max(parent_start)
                && !found.contains(&(*child, begun))
            {
                found.push((*child, begun));
            }
        }
        next = found.get(looked).copied();
        looked += 1;
    }
    found
}

fn blank_throttling() -> PROCESS_POWER_THROTTLING_STATE {
    PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ..Default::default()
    }
}

/// Asks for one number about a process that has its own Windows call.
fn drive_turn(process: &Handle) -> io::Result<u32> {
    let mut turn = 0u32;
    // SAFETY: open handle; the size passed is the size of the number. The last pointer may be null.
    let status = unsafe {
        NtQueryInformationProcess(
            process.0,
            ProcessIoPriority,
            (&raw mut turn).cast(),
            size_of::<u32>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status < 0 {
        Err(io::Error::other(format!("drive turn: {status:X}")))
    } else {
        Ok(turn)
    }
}

fn speed(process: &Handle) -> io::Result<Speed> {
    // SAFETY: open process handle.
    let priority = unsafe { GetPriorityClass(process.0) };
    if priority == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut throttling = blank_throttling();
    // SAFETY: the size passed matches the structure.
    let ok = unsafe {
        GetProcessInformation(
            process.0,
            ProcessPowerThrottling,
            (&raw mut throttling).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        // Without the old value we could not restore it, so the caller must not change anything.
        return Err(io::Error::last_os_error());
    }
    let mut memory = MEMORY_PRIORITY_INFORMATION::default();
    // SAFETY: the size passed matches the structure.
    let ok = unsafe {
        GetProcessInformation(
            process.0,
            ProcessMemoryPriority,
            (&raw mut memory).cast(),
            size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Speed {
        priority,
        throttle: (throttling.ControlMask, throttling.StateMask),
        drive: drive_turn(process)?,
        memory: memory.MemoryPriority,
    })
}

fn set_speed(process: &Handle, speed: Speed) -> io::Result<()> {
    // SAFETY: open process handle.
    if unsafe { SetPriorityClass(process.0, speed.priority) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut throttling = blank_throttling();
    (throttling.ControlMask, throttling.StateMask) = speed.throttle;
    // SAFETY: the size passed matches the structure.
    let ok = unsafe {
        SetProcessInformation(
            process.0,
            ProcessPowerThrottling,
            (&raw const throttling).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let memory = MEMORY_PRIORITY_INFORMATION {
        MemoryPriority: speed.memory,
    };
    // SAFETY: the size passed matches the structure.
    let ok = unsafe {
        SetProcessInformation(
            process.0,
            ProcessMemoryPriority,
            (&raw const memory).cast(),
            size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // Only when it differs: Windows wants more rights for the higher turns, which some programs have.
    if drive_turn(process)? != speed.drive {
        // SAFETY: open handle; the size passed is the size of the number.
        let status = unsafe {
            NtSetInformationProcess(
                process.0,
                ProcessIoPriority,
                (&raw const speed.drive).cast(),
                size_of::<u32>() as u32,
            )
        };
        if status < 0 {
            return Err(io::Error::other(format!("drive turn: {status:X}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    /// Only whether Windows takes it and gives it back. What it does when memory runs short is measured in the lab.
    #[test]
    fn a_shield_is_put_up_and_goes_away_again() {
        let (pid, started) = myself().expect("known");
        let process = open_same(pid, started, PROCESS_SET_QUOTA)
            .expect("may be asked")
            .expect("runs");
        let hard = || {
            let (mut least, mut most, mut flags) = (0, 0, 0);
            // SAFETY: open handle; three numbers of ours are filled.
            unsafe { GetProcessWorkingSetSizeEx(process.0, &mut least, &mut most, &mut flags) };
            (flags & QUOTA_LIMITS_HARDWS_MIN_ENABLE != 0, least)
        };
        let before = hard();
        assert!(!before.0);
        let old = shield(pid, started, 24 << 20).expect("may be reserved");
        assert_eq!(hard(), (true, 24 << 20));
        assert!(unfence(pid, started, old), "taken away");
        assert_eq!(hard(), before);
    }
    use windows_sys::Win32::System::Threading::{GetProcessIoCounters, IO_COUNTERS};

    #[test]
    fn a_program_and_what_started_it_are_seen() {
        let all = everything().expect("Windows answers");
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 3 127.0.0.1 >nul"])
            .spawn()
            .expect("starts");
        let now = everything().expect("Windows answers");
        let one = now.iter().find(|s| s.pid == child.id()).expect("seen");
        assert_eq!((one.parent, one.app.as_str()), (std::process::id(), "cmd"));
        assert!(
            !all.iter()
                .any(|s| s.pid == one.pid && s.started == one.started)
        );
        let start = started(&open(one.pid, PROCESS_QUERY_LIMITED_INFORMATION).expect("opens"));
        assert_eq!(start, Some(one.started));
        child.kill().expect("ends");
        child.wait().expect("ended");
    }

    #[test]
    fn bytes_read_and_written_are_those_that_windows_counts() {
        let mut counters = IO_COUNTERS::default();
        // SAFETY: our own process; fills one structure.
        let asked = || unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut counters) };
        std::fs::read(std::env::current_exe().expect("path")).expect("read");
        assert_ne!({ asked }(), 0);
        let wanted = counters.ReadTransferCount + counters.WriteTransferCount;
        let me = std::process::id();
        let all = each_process(|_, e| (e.pid as u32, e.bytes[0] + e.bytes[1])).expect("answered");
        let mine = all.iter().find(|(pid, _)| *pid == me).expect("me").1;
        assert!(
            wanted > 100_000 && mine.abs_diff(wanted) < 50_000_000,
            "{mine} {wanted}"
        );
        assert!(mine >= wanted, "it only grows: {mine} {wanted}");
    }

    #[test]
    fn every_process_is_counted_not_only_the_own_ones() {
        let (all, may) = (
            every_process().expect("answered"),
            measured().expect("measured"),
        );
        println!("{} processes, {} may be opened", all.len(), may.len());
        assert!(all.len() >= may.len(), "{} and {}", all.len(), may.len());
        let me = std::process::id();
        let own = |list: &[Process]| list.iter().find(|p| p.pid == me).cloned();
        let (a, b) = (own(&all).expect("me"), own(&may).expect("me"));
        assert_eq!(a.name.to_lowercase(), b.name.to_lowercase());
        // Other tests in this same program may take or give back memory between the two questions.
        let close = (0..5).any(|_| {
            let a = every_process().and_then(|all| own(&all)).expect("me");
            let b = own(&measured().expect("measured")).expect("me");
            a.memory.abs_diff(b.memory) < 20 << 20
        });
        assert!(close, "both ways count the same memory");
        assert!(
            all.iter().any(|p| p.name == "System"),
            "the core of Windows"
        );
    }

    #[test]
    fn list_includes_this_test() -> io::Result<()> {
        let me = std::process::id();
        let found = processes()?.into_iter().find(|p| p.pid == me);
        assert!(found.is_some_and(|p| p.memory > 0));
        Ok(())
    }

    /// Keeps one processor busy and checks that the reading notices.
    #[test]
    fn busy_app_shows_processor_use() -> io::Result<()> {
        use std::time::{Duration, Instant};
        let _alone = crate::HEAVY.lock();
        let me = std::process::id();
        let only_me = |list: Vec<Process>| -> Vec<Process> {
            list.into_iter().filter(|p| p.pid == me).collect()
        };
        let earlier = only_me(processes()?);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            std::hint::spin_loop();
        }
        let now = only_me(processes()?);
        let elapsed = start.elapsed().as_nanos() as u64 / 100;
        let processors = crate::processors();
        let cpu = headroom_core::apps(&earlier, &now, elapsed, processors)[0].cpu;
        let one = 1.0 / f64::from(processors);
        // Other tests share this process, and other apps compete with it, so the range is wide.
        assert!(
            cpu > one * 0.4 && cpu < one * 3.0,
            "read {cpu}, one processor is {one}"
        );
        Ok(())
    }

    /// A copy of ping in the temporary folder, because the real one is inside Windows and must be refused.
    fn dummy(name: &str) -> io::Result<(std::process::Child, std::path::PathBuf)> {
        let file = std::env::temp_dir().join(format!("headroom-{name}-{}.exe", std::process::id()));
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &file)?;
        let child = Command::new(&file)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()?;
        Ok((child, file))
    }

    /// Acts only on a process this test starts.
    #[test]
    fn calm_then_restore_returns_the_old_values() -> io::Result<()> {
        let (mut child, file) = dummy("calm")?;
        let pid = child.id();
        let start = started(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?).unwrap_or(0);
        let before = Windows.speed(pid, start)?.expect("runs");
        Windows.set_speed(pid, start, Speed::CALM)?;
        assert_eq!(Windows.speed(pid, start)?, Some(Speed::CALM));
        Windows.set_speed(pid, start, before)?;
        assert_eq!(Windows.speed(pid, start)?, Some(before));

        // The same number with another start time is another process.
        assert_eq!(Windows.set_speed(pid, start + 1, Speed::CALM)?, None);
        assert_eq!(Windows.speed(pid, start)?, Some(before));

        child.kill()?;
        child.wait()?;
        // `child` still holds a handle, so Windows still knows the number of the ended process.
        assert_eq!(Windows.speed(pid, start)?, None);
        wait_for_end(pid, start);
        std::fs::remove_file(file)
    }

    #[test]
    fn a_child_of_a_calm_process_gets_its_speed_back() -> io::Result<()> {
        use headroom_core::changes::{Change, How, State, free_children};
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_secs());
        // Waits a second, then starts a ping that runs for a while.
        let mut parent = Command::new("cmd")
            .args(["/c", "ping -n 2 127.0.0.1 >nul & ping -n 30 127.0.0.1 >nul"])
            .spawn()?;
        let pid = parent.id();
        let start = started(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?).unwrap_or(0);
        let old = Windows.speed(pid, start)?.expect("runs");
        Windows.set_speed(pid, start, Speed::CALM)?;
        type Children = Vec<(u32, u64)>;
        let priorities = |children: &Children| -> Vec<u32> {
            let speeds = children
                .iter()
                .filter_map(|c| Windows.speed(c.0, c.1).ok()?);
            speeds.map(|s| s.priority).collect()
        };
        let (mut children, mut slow) = (Children::new(), Vec::new());
        // On a busy laptop the second program needs its time to start.
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            children = Windows.children(&[(pid, start, at)])?.remove(0);
            slow = priorities(&children);
            if slow.contains(&Speed::CALM.priority) {
                break;
            }
        }
        let change = Change {
            id: 1,
            batch: 1,
            at,
            ended: None,
            app: "cmd".into(),
            pid,
            started: start,
            old,
            new: Speed::CALM,
            how: How::Calm,
            state: State::Active,
        };
        assert_eq!(free_children(&Windows, &[&change]), [true]);
        let after = priorities(&children);
        parent.kill()?;
        parent.wait()?;
        for (child, begun) in children {
            if let Some(process) = open_same(child, begun, PROCESS_TERMINATE)? {
                // SAFETY: a process this test started, still the same one.
                unsafe { TerminateProcess(process.0, 1) };
            }
        }
        assert!(slow.contains(&Speed::CALM.priority), "{slow:?}");
        assert!(after.iter().all(|p| *p == old.priority), "{after:?}");
        Ok(())
    }

    /// The one thing that must never go wrong: whatever stands still goes on again, also if it is told twice.
    #[test]
    fn a_paused_program_stands_still_and_goes_on() -> io::Result<()> {
        let _alone = crate::HEAVY.lock();
        let mut child = Command::new("cmd")
            .args(["/c", "for /l %i in (1,0,2) do @rem"])
            .stdout(Stdio::null())
            .spawn()?;
        let pid = child.id();
        let start = started(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?).unwrap_or(0);
        let work = || -> f64 {
            let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).expect("runs");
            let used = || {
                let mut times = [FILETIME::default(); 4];
                let [created, exited, kernel, user] = &mut times;
                // SAFETY: open handle and four places of ours.
                unsafe { GetProcessTimes(process.0, created, exited, kernel, user) };
                ticks(times[2]) + ticks(times[3])
            };
            let before = used();
            std::thread::sleep(std::time::Duration::from_millis(600));
            (used() - before) as f64 / 6e6
        };
        let awake = work();
        Windows.pause(pid, start, true)?.expect("runs");
        let asleep = work();
        Windows.pause(pid, start, false)?.expect("runs");
        Windows.pause(pid, start, false)?.expect("told twice");
        let again = work();
        child.kill()?;
        child.wait()?;
        assert_eq!(Windows.pause(pid, start, false)?, None, "it is gone");
        println!("{awake:.2} {asleep:.2} {again:.2}");
        assert!(awake > 0.05 && asleep < 0.03 && again > 0.05);
        Ok(())
    }

    #[test]
    fn the_guard_rules_get_real_answers() -> io::Result<()> {
        use headroom_core::guard::{Moment, Refusal, check};
        let moment = Moment {
            sound: Some(vec![]),
            ..Default::default()
        };
        let (mut child, file) = dummy("guard")?;
        let name = app_name(
            file.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default(),
        );
        let answer = check(&parts(&name)?, &moment);
        child.kill()?;
        child.wait()?;
        std::fs::remove_file(file)?;
        assert_eq!(answer, Ok(()));

        for app in [
            "explorer", "dwm", "csrss", "svchost", "lsass", "system", "msmpeng",
        ] {
            let list = parts(app)?;
            assert!(
                list.is_empty() || check(&list, &moment).is_err(),
                "{app} must be left alone"
            );
        }
        let me = app_name(
            &std::env::current_exe()?
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
        assert_eq!(check(&parts(&me)?, &moment), Err(Refusal::Own));
        Ok(())
    }
}
