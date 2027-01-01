//! The state of the laptop that people notice when it changes, and how the window in front got there.
//! Only mouse buttons and the keys that change windows are asked for, never what somebody types.

use headroom_core::just::{Came, State, came};
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Storage::FileSystem::GetLogicalDrives,
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::GetTickCount64,
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_ESCAPE, VK_F4, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU,
            VK_RBUTTON, VK_RETURN, VK_RWIN,
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetSystemMetrics, IsIconic, IsWindow, IsWindowVisible,
            SM_CMONITORS, SM_CXSCREEN, SM_CYSCREEN,
        },
    },
};

/// A click opens a window soon. An app that has just started may take longer to show one.
const SOON: u64 = 3_000;
const STARTING: u64 = 30_000;

/// When a button was last seen pressed, in milliseconds since the start of Windows.
static PRESSED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static LAST: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

/// Hours since Windows started.
pub fn uptime_hours() -> u64 {
    clock() / 3_600_000
}

fn clock() -> u64 {
    // SAFETY: takes nothing.
    unsafe { GetTickCount64() }
}

/// Remembers whether somebody clicked, tapped or changed windows since the last time. Called with every look.
pub fn look_at_buttons() {
    let keys = [
        VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN, VK_ESCAPE, VK_F4,
    ];
    let mut any = false;
    for key in keys {
        // Every one is asked, because asking also clears what Windows remembers about it.
        // SAFETY: takes a number.
        any |= unsafe { GetAsyncKeyState(i32::from(key)) } != 0;
    }
    if any {
        PRESSED.store(clock(), Ordering::Relaxed);
    }
}

/// How this window came to the front. `age` is how many seconds ago its program was started.
/// Has to be called from one thread only, with every window that comes to the front.
pub(crate) fn how(window: HWND, age: Option<f64>) -> Came {
    look_at_buttons();
    let before = LAST.replace(window);
    // SAFETY: a window that is gone only makes them answer no.
    let gone = before.is_null()
        || unsafe {
            IsWindow(before) == 0 || IsWindowVisible(before) == 0 || IsIconic(before) != 0
        };
    let since = clock().saturating_sub(PRESSED.load(Ordering::Relaxed));
    let fresh = age.is_some_and(|age| age < 30.0);
    let pressed = since < if fresh { STARTING } else { SOON };
    came(crate::idle_seconds() as f64, pressed, gone)
}

pub(crate) fn start_from_here() {
    // SAFETY: takes nothing.
    LAST.set(unsafe { GetForegroundWindow() });
}

/// Everything here costs a few milliseconds at most.
pub fn state() -> State {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes one structure that we own.
    let known = unsafe { GetSystemPowerStatus(&mut power) } != 0;
    // SAFETY: takes nothing; a bit for each letter.
    let drives = unsafe { GetLogicalDrives() };
    // SAFETY: takes a number.
    let number = |what| unsafe { GetSystemMetrics(what) }.unsigned_abs();
    State {
        charger: (known && power.ACLineStatus < 2).then_some(power.ACLineStatus == 1),
        online: crate::net::online(),
        speaker: crate::sound::speaker(),
        drives: (drives != 0).then(|| {
            (0..26u8)
                .filter(|i| drives >> i & 1 == 1)
                .map(|i| char::from(b'A' + i))
                .collect()
        }),
        screens: Some((
            number(SM_CMONITORS),
            number(SM_CXSCREEN),
            number(SM_CYSCREEN),
        ))
        .filter(|s| s.0 > 0),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_laptop_can_be_described() {
        let state = super::state();
        assert!(state.drives.is_some_and(|d| d.contains(&'C')));
        assert!(state.charger.is_some());
        super::look_at_buttons();
        // It is asked every few seconds, so it has to stay cheap.
        let start = std::time::Instant::now();
        for _ in 0..5 {
            super::state();
        }
        let each = start.elapsed().as_secs_f64() / 5.0;
        println!("one look {:.1} ms", each * 1000.0);
        assert!(each < 0.25, "{each}");
    }
}
