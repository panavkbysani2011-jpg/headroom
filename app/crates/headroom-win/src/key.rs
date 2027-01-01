//! One pair of keys that works in every program. Windows itself waits for it, so it costs nothing until it is pressed.

use std::sync::mpsc::channel;
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, MOD_ALT, MOD_NOREPEAT, MOD_WIN, RegisterHotKey, VK_SHIFT,
        },
        WindowsAndMessaging::{GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT},
    },
};

/// Somebody holds Shift right now.
pub fn shift_held() -> bool {
    // SAFETY: takes a number and gives a number. The highest bit says that the key is down.
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// Windows, Alt and a letter. Given back to Windows when this is dropped.
pub struct Key(u32);

impl Key {
    /// `None` if another program has these keys already.
    pub fn new(letter: char, pressed: impl Fn() + Send + 'static) -> Option<Self> {
        let (tell, heard) = channel();
        std::thread::spawn(move || {
            // SAFETY: takes numbers only. Without a window the message goes to this thread. The thread's end gives the
            // keys back.
            let took = unsafe {
                RegisterHotKey(
                    std::ptr::null_mut(),
                    1,
                    MOD_WIN | MOD_ALT | MOD_NOREPEAT,
                    u32::from(letter),
                )
            } != 0;
            // SAFETY: takes nothing.
            let _ = tell.send(took.then(|| unsafe { GetCurrentThreadId() }));
            let mut message = MSG::default();
            // SAFETY: writes one message that we own. Gives 0 for WM_QUIT and -1 for a mistake.
            while took && unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
                if message.message == WM_HOTKEY {
                    pressed();
                }
            }
        });
        heard.recv().ok().flatten().map(Key)
    }
}

impl Drop for Key {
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
    fn the_keys_belong_to_one_and_are_given_back() {
        // A letter that Headroom does not use.
        let Some(first) = Key::new('Y', || {}) else {
            // Another program on this laptop has them, which is what `None` is for.
            return;
        };
        assert!(Key::new('Y', || {}).is_none(), "taken");
        drop(first);
        let again = (0..50).find_map(|_| {
            std::thread::sleep(Duration::from_millis(20));
            Key::new('Y', || {})
        });
        assert!(again.is_some(), "given back");
    }
}
