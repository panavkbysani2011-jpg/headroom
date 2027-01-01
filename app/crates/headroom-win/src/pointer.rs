//! What lies under the mouse pointer. Asked only while an app is paused, so that it is awake before it is clicked.

use windows_sys::Win32::{
    Foundation::POINT,
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, WindowFromPoint},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointed {
    /// The taskbar, or the pictures of open windows. The next click may open any app.
    Taskbar,
    /// A window of this process.
    Window(u32),
}

const BARS: [&str; 7] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "TaskListThumbnailWnd",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

/// Where the pointer is, in points of the screen.
pub fn pointer() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: fills one structure of ours.
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

pub fn pointed_at() -> Option<Pointed> {
    let mut point = POINT::default();
    // SAFETY: fills one structure of ours. Windows answers from its own list and asks no other program.
    let window = unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        GetAncestor(WindowFromPoint(point), GA_ROOT)
    };
    if window.is_null() {
        return None;
    }
    let mut name = [0u16; 64];
    // SAFETY: the length passed is that of our own text.
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    if BARS.contains(&name.as_str()) {
        return Some(Pointed::Taskbar);
    }
    crate::process::owner(window as isize).map(Pointed::Window)
}

#[cfg(test)]
mod tests {
    #[test]
    fn asking_costs_nearly_nothing() {
        // The middle one: while other programs work, single ones have to wait.
        let mut all: Vec<f64> = (0..200)
            .map(|_| {
                let begun = std::time::Instant::now();
                super::pointed_at();
                begun.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        all.sort_by(f64::total_cmp);
        let each = all[100];
        println!(
            "{each:.0} millionths of a second, {:?}",
            super::pointed_at()
        );
        assert!(each < 2000.0);
    }
}
