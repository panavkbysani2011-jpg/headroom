//! Hears at once which app comes to the front. Windows sends it, so nothing has to be asked again and again.

use crate::switches::app_of;
use headroom_core::just::Came;
use std::{cell::RefCell, sync::mpsc::channel};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress},
        Threading::GetCurrentThreadId,
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GetMessageW, GetWindowThreadProcessId, MSG,
            PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_QUIT,
        },
    },
};

type FromGhost = unsafe extern "system" fn(HWND) -> HWND;

/// When a window hangs, Windows soon lays a pale copy of its own over it, and that copy is what stands in front then.
/// Gives the window below it. Any other window is given back as it is.
pub(crate) fn real(window: HWND) -> HWND {
    static ASK: std::sync::OnceLock<Option<FromGhost>> = std::sync::OnceLock::new();
    let ask = ASK.get_or_init(|| {
        // SAFETY: both names end with a zero. This library is loaded in every program with a window and never unloaded.
        let found = unsafe {
            let library = GetModuleHandleW(windows_sys::w!("user32.dll"));
            GetProcAddress(library, windows_sys::s!("HungWindowFromGhostWindow"))
        };
        // SAFETY: it takes one window and gives one window. Windows has had it since version 7.
        found.map(|f| unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, FromGhost>(f)
        })
    });
    // SAFETY: any number may be given. One that is no such copy gives null.
    let below = ask.map_or(std::ptr::null_mut(), |ask| unsafe { ask(window) });
    if below.is_null() { window } else { below }
}

/// One app that came to the front.
#[derive(Clone, Debug, PartialEq)]
pub struct Front {
    pub app: String,
    /// How many seconds ago it was started.
    pub age: Option<f64>,
    /// Its file lies in the folder of Windows.
    pub part: bool,
    pub came: Came,
}

type Tell = Box<dyn Fn(Front)>;

thread_local! {
    static TELL: RefCell<Option<Tell>> = const { RefCell::new(None) };
}

unsafe extern "system" fn came(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let window = real(window);
    if let Some(app) = app_of(window) {
        let mut pid = 0;
        // SAFETY: writes one number that we own.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        let age = crate::process::age(pid);
        let came = crate::just::how(window, age);
        TELL.with_borrow(|tell| {
            if let Some(tell) = tell {
                tell(Front {
                    part: crate::process::in_windows(pid),
                    app,
                    age,
                    came,
                });
            }
        });
    }
}

/// Ends when dropped.
pub struct FrontWatch(u32);

impl FrontWatch {
    /// `None` if Windows refuses.
    pub fn new(tell: impl Fn(Front) + Send + 'static) -> Option<Self> {
        let (say, heard) = channel();
        std::thread::spawn(move || {
            TELL.set(Some(Box::new(tell)));
            crate::just::start_from_here();
            // SAFETY: a callback without a library is called on this thread, which reads its messages below.
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    std::ptr::null_mut(),
                    Some(came),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            let works = !hook.is_null();
            // SAFETY: takes nothing.
            let _ = say.send(works.then(|| unsafe { GetCurrentThreadId() }));
            let mut message = MSG::default();
            // SAFETY: writes one message that we own. Gives 0 for WM_QUIT and -1 for a mistake.
            while works && unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {}
            if works {
                // SAFETY: the hook set above, once.
                unsafe { UnhookWinEvent(hook) };
            }
            TELL.set(None);
        });
        heard.recv().ok().flatten().map(FrontWatch)
    }
}

impl Drop for FrontWatch {
    fn drop(&mut self) {
        // SAFETY: takes numbers only. A thread that has ended makes it fail, and then nothing is left to do.
        unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn an_ordinary_window_stays_what_it_is() {
        assert!(real(std::ptr::null_mut()).is_null());
        // SAFETY: takes nothing. Without a window in front it gives null, which is fine here.
        let window = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        assert_eq!(real(window), window);
    }

    #[test]
    fn it_ends_and_lets_go_of_what_it_was_given() {
        let (tell, heard) = channel();
        let watch = FrontWatch::new(move |front| {
            // Fails only if nobody listens any more.
            let _ = tell.send(front.app);
        });
        assert!(watch.is_some(), "Windows lets every program listen");
        drop(watch);
        // The sender is gone when the thread is, otherwise Headroom could never end.
        let end = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match heard.recv_timeout(Duration::from_millis(100)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => assert!(std::time::Instant::now() < end, "still held"),
            }
        }
    }
}
