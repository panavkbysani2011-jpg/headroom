//! How the user has set up their screen, and moving our own window about.

use crate::system::{registry_number, wide};
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, RECT, WAIT_OBJECT_0},
    Graphics::{
        Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
        },
        Gdi::{
            COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
            GetSysColor, MONITOR_DEFAULTTONULL, MonitorFromRect,
        },
    },
    System::{
        Registry::HKEY_CURRENT_USER,
        Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForSingleObject},
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::{
            SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION,
            WTNCA_NODRAWICON,
        },
        HiDpi::{GetDpiForSystem, GetDpiForWindow},
        WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, CreateIcon, GetForegroundWindow, GetWindowRect,
            ICON_BIG, ICON_SMALL, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SPI_GETWORKAREA,
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow,
            SetWindowPos, SystemParametersInfoW, WM_GETICON, WM_SETICON,
        },
    },
};

/// True if the user picked dark mode for apps.
pub fn dark_apps() -> bool {
    registry_number(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(0)
}

pub fn animations_on() -> bool {
    let mut on = 1i32;
    // SAFETY: this setting writes one 4 byte BOOL. On failure `on` keeps its default.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

/// The user's own high contrast colours as 0xRRGGBB, or None when high contrast is off.
/// Order: background, text, disabled text, highlight, text on highlight.
pub fn contrast_colours() -> Option<[u32; 5]> {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure is valid and carries its own size, as the call requires.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&raw mut contrast).cast(),
            0,
        )
    };
    (ok != 0 && contrast.dwFlags & HCF_HIGHCONTRASTON != 0).then(|| {
        [
            COLOR_WINDOW,
            COLOR_WINDOWTEXT,
            COLOR_GRAYTEXT,
            COLOR_HIGHLIGHT,
            COLOR_HIGHLIGHTTEXT,
        ]
        .map(|index| {
            // SAFETY: takes a plain number. Windows answers as 0x00BBGGRR.
            let bgr = unsafe { GetSysColor(index) };
            (bgr & 0xFF) << 16 | bgr & 0xFF00 | bgr >> 16 & 0xFF
        })
    })
}

/// Matches the title bar to our theme: dark or not, and the colours of the page and its text. Without colours it is as
/// Windows draws it. Cosmetic, so failure is ignored: Windows 10 does not know the colours.
pub fn title_bar(window: isize, dark: bool, colours: Option<[u32; 2]>) {
    let turned = |rgb: u32| (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF;
    let [back, text] = colours.map_or([DWMWA_COLOR_DEFAULT; 2], |both| both.map(turned));
    for (what, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark)),
        (DWMWA_CAPTION_COLOR, back),
        (DWMWA_TEXT_COLOR, text),
    ] {
        // SAFETY: a bad handle only returns an error; the size matches the value.
        unsafe {
            DwmSetWindowAttribute(
                window as HWND,
                what as u32,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
    }
}

/// The page shows the mark and the name already, so the title bar does not draw them a second time. The taskbar and
/// Alt+Tab keep both.
pub fn no_second_name(window: isize) {
    let hide = WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON;
    let options = WTA_OPTIONS {
        dwFlags: hide,
        dwMask: hide,
    };
    // SAFETY: a bad handle only returns an error; the size matches the value, which is only read.
    unsafe {
        SetWindowThemeAttribute(
            window as HWND,
            WTA_NONCLIENT,
            (&raw const options).cast(),
            size_of::<WTA_OPTIONS>() as u32,
        )
    };
    empty_small_icon(window);
}

/// Windows 11 hides the name when asked to, but draws the small icon all the same. So the small one becomes empty, and
/// the picture itself moves to the large one, which the taskbar and Alt+Tab use.
fn empty_small_icon(window: isize) {
    static EMPTY: OnceLock<isize> = OnceLock::new();
    let empty = *EMPTY.get_or_init(|| {
        // One bit for each of 16 by 16 pixels: everything see-through, nothing drawn.
        let (clear, nothing) = ([0xFFu8; 32], [0u8; 32]);
        // SAFETY: both masks have the 32 bytes that this size needs, and are only read. The icon lives as long as the app.
        unsafe {
            CreateIcon(
                std::ptr::null_mut(),
                16,
                16,
                1,
                1,
                clear.as_ptr(),
                nothing.as_ptr(),
            ) as isize
        }
    });
    let tell = |message, which: u32, icon| {
        // SAFETY: a bad handle only returns an error, and both messages carry plain numbers.
        unsafe { SendMessageW(window as HWND, message, which as usize, icon) }
    };
    let small = tell(WM_GETICON, ICON_SMALL, 0);
    if empty == 0 || small == empty {
        return;
    }
    if tell(WM_GETICON, ICON_BIG, 0) == 0 {
        tell(WM_SETICON, ICON_BIG, small);
    }
    tell(WM_SETICON, ICON_SMALL, empty);
}

pub fn bring_forward(window: isize) {
    // SAFETY: a bad handle only returns an error.
    unsafe { SetForegroundWindow(window as HWND) };
}

/// True if this window has the keyboard.
pub fn is_front(window: isize) -> bool {
    // SAFETY: takes nothing and gives a number that is only compared.
    unsafe { GetForegroundWindow() as isize == window }
}

/// The part of the first screen that the taskbar leaves free.
fn work_area() -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: Windows fills one place that is ours.
    let known =
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0) } != 0;
    known.then_some(area)
}

/// How tall that part is, in the units in which windows are drawn.
pub fn work_height() -> Option<f32> {
    let area = work_area()?;
    // SAFETY: takes nothing and gives a number.
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    Some((area.bottom - area.top) as f32 * 96.0 / dpi as f32)
}

/// Puts a window into the corner next to the clock, on the first screen.
pub fn to_corner(window: isize) {
    let Some(area) = work_area() else { return };
    let window = window as HWND;
    // Twice, because a window that comes from a screen with another scaling changes its size on the way.
    for _ in 0..2 {
        let mut own = RECT::default();
        // SAFETY: Windows fills one place that is ours. A bad handle only returns an error, and then nothing is moved.
        unsafe {
            if GetWindowRect(window, &mut own) == 0 {
                return;
            }
            let gap = 12 * GetDpiForWindow(window).max(96) as i32 / 96;
            let left = (area.right - (own.right - own.left) - gap).max(area.left);
            let top = (area.bottom - (own.bottom - own.top) - gap).max(area.top);
            let keep = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(window, std::ptr::null_mut(), left, top, 0, 0, keep);
        }
    }
}

/// True if the title bar area at this place would be on a connected screen.
pub fn on_a_screen(x: i32, y: i32, width: u32) -> bool {
    let bar = RECT {
        left: x.saturating_add(40),
        top: y.saturating_add(8),
        right: x.saturating_add(i32::try_from(width).unwrap_or(400).max(120) - 40),
        bottom: y.saturating_add(24),
    };
    // SAFETY: reads one RECT that we own.
    !unsafe { MonitorFromRect(&bar, MONITOR_DEFAULTTONULL) }.is_null()
}

/// Lets a second copy of the app ask the first one to show its window.
pub struct ShowSignal(HANDLE);

// SAFETY: a Windows event handle may be used from any thread.
unsafe impl Send for ShowSignal {}

impl ShowSignal {
    pub fn new(name: &str) -> Option<Self> {
        let name = wide(name);
        // SAFETY: the name is null terminated and outlives the call.
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        (!handle.is_null()).then_some(ShowSignal(handle))
    }

    pub fn send(&self) {
        // SAFETY: open event handle; the first call lets the other copy come to the front.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(self.0);
        }
    }

    /// Forgets what was sent before. A signal that nobody took stays as long as any program holds it.
    pub fn forget(&self) {
        // SAFETY: open event handle.
        unsafe { ResetEvent(self.0) };
    }

    /// Blocks until another copy sends. False if waiting failed. The handle lives until we exit.
    pub fn wait(&self) -> bool {
        // Another program could have made this event so that it stays on. Then the caller must not spin. The rest comes
        // before, so an answer is never late: a window that is shown late could undo that it was just closed.
        std::thread::sleep(std::time::Duration::from_millis(100));
        // SAFETY: open event handle.
        let woken = unsafe { WaitForSingleObject(self.0, INFINITE) == WAIT_OBJECT_0 };
        // SAFETY: open event handle.
        unsafe { ResetEvent(self.0) };
        woken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_away_places_are_not_on_a_screen() {
        assert!(!on_a_screen(-900_000, 0, 960));
        assert!(!on_a_screen(i32::MAX, i32::MAX, u32::MAX));
    }

    #[test]
    fn signal_reaches_the_other_side() {
        let name = format!(r"Local\Headroom.test.{}", std::process::id());
        let (Some(a), Some(b)) = (ShowSignal::new(&name), ShowSignal::new(&name)) else {
            panic!("Windows refused to make an event");
        };
        b.send();
        assert!(a.wait());
        b.send();
        a.forget();
        // SAFETY: open event handle, and no waiting.
        let left = unsafe { WaitForSingleObject(a.0, 0) } == WAIT_OBJECT_0;
        assert!(!left, "an old signal does not count");
    }
}
