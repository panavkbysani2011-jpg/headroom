//! Whether the screen is on. With a dark screen Windows draws only a few pictures a second, and that is no stutter.

use std::sync::{
    Once,
    atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    System::{
        Power::{
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING,
            PowerSettingRegisterNotification,
        },
        SystemServices::GUID_CONSOLE_DISPLAY_STATE,
    },
    UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
};

static ON: AtomicBool = AtomicBool::new(true);
static ASKED: Once = Once::new();
/// "The setting changed", the only message that carries a value.
const CHANGED: u32 = 0x8013;

unsafe extern "system" fn told(
    _: *const core::ffi::c_void,
    kind: u32,
    setting: *const core::ffi::c_void,
) -> u32 {
    if kind == CHANGED && !setting.is_null() {
        // SAFETY: with this kind Windows gives this structure, valid until we return. The state is 4 bytes long.
        let state = unsafe {
            let setting = setting.cast::<POWERBROADCAST_SETTING>();
            ((*setting).DataLength >= 4)
                .then(|| (&raw const (*setting).Data).cast::<u32>().read_unaligned())
        };
        // 0 is off, 1 is on, 2 is dimmed.
        if let Some(state) = state {
            ON.store(state != 0, Ordering::Relaxed);
        }
    }
    0
}

/// On, or not known. Windows tells every change by itself, so this costs nothing.
pub fn screen_on() -> bool {
    ASKED.call_once(|| {
        let mut wish = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(told),
            Context: std::ptr::null_mut(),
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: Windows copies the wish. The function stays there as long as this program, and it is never ended.
        unsafe {
            PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                (&raw mut wish).cast(),
                &mut handle,
            )
        };
    });
    ON.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tell(state: u32) {
        let mut bytes = [0u32; 6];
        // A name of 16 bytes, the length, and the state.
        (bytes[4], bytes[5]) = (4, state);
        // SAFETY: laid out like the structure of Windows.
        unsafe { told(std::ptr::null(), CHANGED, bytes.as_ptr().cast()) };
    }

    #[test]
    fn dark_is_known_and_everything_else_counts_as_on() {
        println!("the screen is on: {}", screen_on());
        std::thread::sleep(std::time::Duration::from_millis(300));
        tell(0);
        assert!(!screen_on());
        tell(2);
        assert!(screen_on(), "dimmed still shows pictures");
        tell(0);
        tell(1);
        assert!(screen_on());
    }
}
