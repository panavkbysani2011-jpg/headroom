//! Writes down which app comes to the front and when. Only the app's file name: no window titles, no addresses.

use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    thread::JoinHandle,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GetMessageW, GetWindowThreadProcessId, MSG, PM_NOREMOVE,
            PeekMessageW, PostQuitMessage, PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_QUIT,
        },
    },
};

const FOUR_WEEKS: u64 = 28 * 86_400;
/// Far more than four weeks of switches. A stop in case something goes wrong.
const LARGEST: u64 = 8 * 1024 * 1024;

struct Book {
    path: PathBuf,
    last: String,
    first: u64,
}

thread_local! {
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

/// The time of the first line and the number of switches. None if there is no record.
pub fn switches_recorded(path: &Path) -> Option<(u64, usize)> {
    let text = fs::read_to_string(path).ok()?;
    let first = text.lines().nth(1)?.split(',').next()?.parse().ok()?;
    Some((first, text.lines().count() - 1))
}

pub fn record_is_full(first: u64) -> bool {
    now().saturating_sub(first) >= FOUR_WEEKS
}

impl Book {
    fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        if fs::metadata(path).map_or(0, |m| m.len()) == 0 {
            fs::write(path, "seconds since 1970,app\n")?;
        }
        Ok(Book {
            path: path.into(),
            last: String::new(),
            first: switches_recorded(path).map_or_else(now, |(first, _)| first),
        })
    }

    /// False when the record is complete or cannot be written.
    fn note(&mut self, app: &str) -> bool {
        if record_is_full(self.first) || fs::metadata(&self.path).map_or(0, |m| m.len()) > LARGEST {
            return false;
        }
        if app == self.last {
            return true;
        }
        self.last = app.into();
        // A comma would look like a new column.
        let line = format!("{},{}\n", now(), app.replace([',', '\n', '\r'], " "));
        OpenOptions::new()
            .append(true)
            .open(&self.path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .is_ok()
    }
}

/// "chrome" for a window of C:\...\chrome.exe. None for windows Windows does not let us ask about.
pub(crate) fn app_of(window: HWND) -> Option<String> {
    let mut pid = 0;
    let mut text = [0u16; 1024];
    let mut len = text.len() as u32;
    // SAFETY: every pointer is to our own data with its size beside it, and the handle is closed once.
    let ok = unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, text.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok
    };
    let path = String::from_utf16_lossy(text.get(..len as usize)?);
    (ok != 0).then(|| {
        Path::new(&path)
            .file_stem()?
            .to_str()
            .map(str::to_lowercase)
    })?
}

unsafe extern "system" fn came_forward(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let Some(app) = app_of(window) else {
        return;
    };
    let goes_on = BOOK.with_borrow_mut(|book| book.as_mut().is_some_and(|b| b.note(&app)));
    if !goes_on {
        // SAFETY: ends the message loop of this thread, which is ours.
        unsafe { PostQuitMessage(0) };
    }
}

/// Records until dropped, until four weeks are full, or until the file cannot be written.
pub struct Switches {
    thread: u32,
    end: Option<JoinHandle<()>>,
}

impl Switches {
    pub fn start(path: &Path) -> io::Result<Self> {
        let book = Book::open(path)?;
        let (tell, heard) = mpsc::channel();
        let end = std::thread::spawn(move || {
            BOOK.set(Some(book));
            let mut message = MSG::default();
            // SAFETY: the first call makes this thread's message queue, so a later stop cannot be lost.
            // The hook calls `came_forward` on this same thread and is removed before the thread ends.
            unsafe {
                PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    std::ptr::null_mut(),
                    Some(came_forward),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                // Fails only if the app closed in between.
                let _ = tell.send((!hook.is_null()).then(|| GetCurrentThreadId()));
                if !hook.is_null() {
                    while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {}
                    UnhookWinEvent(hook);
                }
            }
        });
        let thread = heard
            .recv()
            .ok()
            .flatten()
            .ok_or_else(|| io::Error::other("Windows did not allow it"))?;
        Ok(Switches {
            thread,
            end: Some(end),
        })
    }
}

impl Drop for Switches {
    fn drop(&mut self) {
        // SAFETY: takes numbers only. Fails if the thread has already ended by itself.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(end) = self.end.take() {
            // Fails only if the thread broke, and then it is over too.
            let _ = end.join();
        }
    }
}

/// Opens the folder with this file selected.
pub fn show_in_folder(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // A bare name would also be looked for beside Headroom.
    let explorer = crate::system::windows_folder()
        .ok_or_else(|| io::Error::other("Windows does not say where it is"))?
        .join("explorer.exe");
    std::process::Command::new(explorer)
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("headroom-{}-{name}.csv", std::process::id()))
    }

    #[test]
    fn a_record_holds_names_and_times_and_stops_after_four_weeks() {
        let path = place("book");
        let _ = fs::remove_file(&path);
        let mut book = Book::open(&path).expect("opens");
        assert_eq!(switches_recorded(&path), None);
        assert!(book.note("notes") && book.note("notes") && book.note("a,b"));
        let (first, count) = switches_recorded(&path).expect("has lines");
        assert_eq!(count, 2, "the same app twice is one line");
        assert!(!record_is_full(first));
        let text = fs::read_to_string(&path).expect("text");
        assert!(text.ends_with(",a b\n"));

        fs::write(&path, "seconds since 1970,app\n1000,old\n").expect("writes");
        let mut old = Book::open(&path).expect("opens");
        assert!(!old.note("new"), "four weeks have passed");
        assert_eq!(switches_recorded(&path), Some((1000, 1)));
        fs::remove_file(&path).expect("removed");
    }

    #[test]
    fn it_starts_and_stops_at_once() {
        let path = place("hook");
        let switches = Switches::start(&path).expect("starts");
        let begin = std::time::Instant::now();
        drop(switches);
        assert!(begin.elapsed().as_secs() < 5);
        fs::remove_file(&path).expect("removed");
    }
}
