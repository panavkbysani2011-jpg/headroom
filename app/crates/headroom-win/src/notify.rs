//! Messages through Windows, shown at the icon next to the clock, and what happens when somebody clicks on one.

use crate::system::wide;
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::Shell::{
        DefSubclassProc, NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_MODIFY,
        NOTIFYICONDATAW, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, SetWindowSubclass,
        Shell_NotifyIconW,
    },
    UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW},
};

/// False during full screen games, films and presentations, or when Windows does not answer.
pub fn good_moment() -> bool {
    let mut state = 0;
    // SAFETY: writes one number that we own.
    let result = unsafe { SHQueryUserNotificationState(&mut state) };
    result == 0 && state == QUNS_ACCEPTS_NOTIFICATIONS
}

/// A game, a film or a presentation fills the screen.
pub fn full_screen() -> bool {
    let mut state = 0;
    // SAFETY: writes one number that we own.
    let result = unsafe { SHQueryUserNotificationState(&mut state) };
    let full = [
        QUNS_BUSY,
        QUNS_RUNNING_D3D_FULL_SCREEN,
        QUNS_PRESENTATION_MODE,
    ];
    result == 0 && full.contains(&state)
}

/// A plain box with an OK button, for when Headroom's own window is not there.
pub fn message(text: &str) {
    let (title, text) = (wide("Headroom"), wide(text));
    // SAFETY: both texts are null terminated and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        )
    };
}

/// Copies text into a fixed box and always leaves the closing zero.
fn fill<const N: usize>(to: &mut [u16; N], text: &str) {
    let text = wide(text);
    let len = text.len().min(N) - 1;
    to[..len].copy_from_slice(&text[..len]);
    to[len] = 0;
}

/// Shows a message at our own icon. True if Windows took it. `owner` is the hidden window of the icon.
pub fn notify(owner: isize, title: &str, text: &str, silent: bool) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: owner as HWND,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME | if silent { NIIF_NOSOUND } else { 0 },
        ..Default::default()
    };
    fill(&mut data.szInfoTitle, title);
    fill(&mut data.szInfo, text);
    // The tray library numbers its icons from 1 and does not say which number ours has.
    // A number that is not ours is refused, because the owner window belongs to us alone.
    (0..=16).any(|id| {
        data.uID = id;
        // SAFETY: a complete structure with its own size. A wrong owner or number only returns 0.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
    })
}

type Clicked = Box<dyn Fn() + Send + Sync>;
static CLICKED: OnceLock<Clicked> = OnceLock::new();

/// The number under which the tray library lets Windows report about its icon. It reads clicks on the icon itself, but
/// says nothing about clicks on a message.
const ABOUT_THE_ICON: u32 = 6002;
/// Windows' word for a click on a message (NIN_BALLOONUSERCLICK).
const ON_A_MESSAGE: u32 = 0x0405;

unsafe extern "system" fn listen(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message == ABOUT_THE_ICON
        && l as u32 & 0xffff == ON_A_MESSAGE
        && let Some(clicked) = CLICKED.get()
    {
        clicked();
    }
    // SAFETY: the same values that Windows gave us, handed on to the library.
    unsafe { DefSubclassProc(window, message, w, l) }
}

/// Calls `clicked` when somebody clicks on one of our messages. `owner` is the hidden window of the icon, and it must
/// belong to the thread that calls this. Only the first call counts.
pub fn on_message_click(owner: isize, clicked: impl Fn() + Send + Sync + 'static) -> bool {
    // SAFETY: a function of ours that lives as long as the program. A wrong window only returns 0.
    CLICKED.set(Box::new(clicked)).is_ok()
        && unsafe { SetWindowSubclass(owner as HWND, Some(listen), 1, 0) } != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW,
    };

    #[test]
    fn a_click_on_a_message_is_heard_and_a_click_on_the_icon_is_not() {
        static HEARD: AtomicU32 = AtomicU32::new(0);
        let class = wide("STATIC");
        let none = std::ptr::null_mut();
        // SAFETY: a class of Windows, and a window that nobody can see.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                none,
                none,
                std::ptr::null(),
            )
        };
        assert!(on_message_click(window as isize, || {
            HEARD.fetch_add(1, Ordering::Relaxed);
        }));
        // 0x0202 is a click on the icon.
        for what in [0x0202, ON_A_MESSAGE as isize, 0x0404] {
            // SAFETY: our own window on this thread, and plain numbers.
            unsafe { SendMessageW(window, ABOUT_THE_ICON, 0, what) };
        }
        assert_eq!(HEARD.load(Ordering::Relaxed), 1);
        // SAFETY: made above, on this thread.
        unsafe { DestroyWindow(window) };
    }

    #[test]
    fn long_text_is_cut_and_still_closed() {
        let mut small = [7u16; 4];
        fill(&mut small, "abcdef");
        assert_eq!(small, [97, 98, 99, 0]);
        fill(&mut small, "");
        assert_eq!(small[0], 0);
    }

    #[test]
    fn a_window_that_is_not_ours_gets_no_message() {
        assert!(!notify(0, "title", "text", true));
    }
}
