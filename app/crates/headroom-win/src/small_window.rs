//! A small window made of nothing but the oldest parts of Windows: no pictures, no page, no fonts of our own. It is made
//! once and then only hidden, so that it can be there at once while everything else on the laptop hangs.

use crate::{desktop::title_bar, system::wide};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        CLEARTYPE_QUALITY, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER,
        DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, FW_NORMAL, FW_SEMIBOLD,
        FillRect, GetMonitorInfoW, HDC, HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST,
        MONITORINFO, MonitorFromPoint, PS_SOLID, RoundRect, SelectObject, SetBkColor, SetBkMode,
        SetTextColor, TRANSPARENT,
    },
    System::{LibraryLoader::GetModuleHandleW, SystemServices::SS_NOPREFIX},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{GetFocus, SetFocus},
        WindowsAndMessaging::{
            BS_OWNERDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
            GetCursorPos, GetDlgCtrlID, GetMessageW, GetWindowRect, GetWindowTextW, HWND_TOPMOST,
            IDC_ARROW, IDCANCEL, IDOK, IsDialogMessageW, IsWindowVisible, KillTimer, LoadCursorW,
            MSG, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
            SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetTimer,
            SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE,
            WM_COMMAND, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_SETFONT, WM_TIMER,
            WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_TABSTOP,
            WS_VISIBLE,
        },
    },
};

/// What the window shows. At most four buttons, the first one is the filled one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    pub text: String,
    pub note: String,
    pub buttons: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// The keys were pressed, and the window comes.
    Opened,
    /// Some time went by while it is open.
    Tick,
    /// The first button is 0.
    Button(usize),
    Closed,
}

/// All as 0xRRGGBB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Paint {
    pub back: u32,
    pub text: u32,
    pub soft: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub line: u32,
    pub dark: bool,
    /// The colours of the title bar are left as Windows has them.
    pub contrast: bool,
}

/// Lengths at 100% scaling.
const WIDE: i32 = 540;
const EDGE: i32 = 24;
const TITLE: i32 = 30;
const LINES: i32 = 40;
const BUTTON: i32 = 38;
const GAP: i32 = 8;
const BUTTONS: usize = 4;
const FIRST: i32 = 100;
const SHOW: u32 = WM_APP + 1;
const EVERY: u32 = 500;

type Answer = Box<dyn FnMut(Pressed) -> Option<Face>>;
type Colours = Box<dyn Fn() -> Paint>;

struct Parts {
    texts: [HWND; 3],
    buttons: [HWND; BUTTONS],
    fonts: [HFONT; 3],
    dpi: u32,
    shown: Face,
}

thread_local! {
    static PARTS: RefCell<Option<Parts>> = const { RefCell::new(None) };
    static ANSWER: RefCell<Option<Answer>> = const { RefCell::new(None) };
    static COLOURS: RefCell<Option<Colours>> = const { RefCell::new(None) };
    static PAINT: Cell<Paint> = const {
        Cell::new(Paint { back: 0, text: 0, soft: 0, accent: 0, on_accent: 0, line: 0, dark: false, contrast: false })
    };
    static BACK: Cell<usize> = const { Cell::new(0) };
}

/// Brings the window. May be used from any thread.
#[derive(Clone, Copy, Debug)]
pub struct SmallWindow(isize);

impl SmallWindow {
    pub fn show(self) {
        // SAFETY: only leaves a message with plain numbers. A window that is gone makes it fail.
        unsafe { PostMessageW(self.0 as HWND, SHOW, 0, 0) };
    }
}

/// Windows wants the colours the other way round.
fn turned(rgb: u32) -> u32 {
    (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF
}

/// Makes the window and stays with it for ever. `ready` gets a handle that brings it. `answer` is asked what to show
/// after everything that happens. `None` hides it. False if Windows could not make it.
pub fn small_window(
    name: &str,
    colours: impl Fn() -> Paint + 'static,
    answer: impl FnMut(Pressed) -> Option<Face> + 'static,
    ready: impl FnOnce(SmallWindow),
) -> bool {
    COLOURS.set(Some(Box::new(colours)));
    ANSWER.set(Some(Box::new(answer)));
    let class = wide("HeadroomSmallWindow");
    let (name, text, button, nothing) = (wide(name), wide("STATIC"), wide("BUTTON"), wide(""));
    // SAFETY: the names end with a zero and outlive the calls. The class has our own function, which fits the type. The
    // numbers of the buttons stand in the place of a menu, as Windows wants it for children.
    let window = unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let own = GetModuleHandleW(std::ptr::null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(heard),
            hInstance: own,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            name.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0,
            0,
            WIDE,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            own,
            std::ptr::null(),
        );
        if window.is_null() {
            return false;
        }
        let child = |class: &[u16], style: u32, number: i32| {
            CreateWindowExW(
                0,
                class.as_ptr(),
                nothing.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                10,
                10,
                window,
                number as isize as _,
                own,
                std::ptr::null(),
            )
        };
        let texts = [1, 2, 3].map(|n| child(&text, SS_NOPREFIX, n + 10));
        let buttons = std::array::from_fn(|n| {
            child(&button, WS_TABSTOP | BS_OWNERDRAW as u32, FIRST + n as i32)
        });
        PARTS.set(Some(Parts {
            texts,
            buttons,
            fonts: [std::ptr::null_mut(); 3],
            dpi: 0,
            shown: Face::default(),
        }));
        window
    };
    paint_anew(window);
    ready(SmallWindow(window as isize));
    let mut message = MSG::default();
    // SAFETY: writes one message that we own. Gives 0 at the end and -1 for a mistake.
    while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: the message is the one Windows just wrote.
        unsafe {
            // Tab, Enter, Space and Esc work as in every small window.
            if message.message == SHOW || IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    true
}

fn paint_anew(window: HWND) {
    let Some(paint) = COLOURS.with_borrow(|c| c.as_ref().map(|c| c())) else {
        return;
    };
    if paint == PAINT.get() && BACK.get() != 0 {
        return;
    }
    PAINT.set(paint);
    // SAFETY: a plain number. The old brush is ours and nothing is drawn with it any more.
    unsafe {
        let old = BACK.replace(CreateSolidBrush(turned(paint.back)) as usize);
        if old != 0 {
            DeleteObject(old as _);
        }
        InvalidateRect(window, std::ptr::null(), 1);
    }
    let both = (!paint.contrast).then_some([paint.back, paint.text]);
    title_bar(window as isize, paint.dark, both);
}

/// Asks what to show now and shows it.
fn tell(window: HWND, what: Pressed) {
    // Taken out meanwhile: what is asked may let Windows send us messages.
    let Some(mut answer) = ANSWER.take() else {
        return;
    };
    let face = answer(what);
    ANSWER.set(Some(answer));
    match face {
        Some(face) => put(window, &face),
        None => hide(window),
    }
}

fn hide(window: HWND) {
    // SAFETY: our own window.
    unsafe {
        KillTimer(window, 1);
        ShowWindow(window, SW_HIDE);
    }
}

/// Writes the words into the window. Only what changed, so that nothing flickers.
fn put(window: HWND, face: &Face) {
    let Some((texts, buttons, old, dpi)) = PARTS.with_borrow_mut(|parts| {
        let parts = parts.as_mut()?;
        let old = std::mem::replace(&mut parts.shown, face.clone());
        Some((parts.texts, parts.buttons, old, parts.dpi))
    }) else {
        return;
    };
    let write = |place: HWND, text: &str| {
        let text = wide(text);
        // SAFETY: our own window; the text ends with a zero and outlives the call.
        unsafe { SetWindowTextW(place, text.as_ptr()) };
    };
    let new = [&face.title, &face.text, &face.note];
    for ((place, new), old) in texts
        .iter()
        .zip(new)
        .zip([&old.title, &old.text, &old.note])
    {
        if new != old {
            write(*place, new);
        }
    }
    if old.buttons != face.buttons {
        for (i, place) in buttons.iter().enumerate() {
            write(*place, face.buttons.get(i).map_or("", String::as_str));
        }
        place_parts(window, dpi.max(96));
    }
}

/// Puts everything in its place for this scaling.
fn place_parts(window: HWND, dpi: u32) {
    let Some((texts, buttons, count)) = PARTS.with_borrow(|parts| {
        let parts = parts.as_ref()?;
        let count = parts.shown.buttons.len().min(BUTTONS);
        Some((parts.texts, parts.buttons, count))
    }) else {
        return;
    };
    let real = |length: i32| length * dpi as i32 / 96;
    let inner = WIDE - 2 * EDGE;
    let tops = [EDGE - 4, EDGE + TITLE + 4, EDGE + TITLE + LINES + 8];
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    let null = std::ptr::null_mut();
    for (i, place) in texts.iter().enumerate() {
        let high = if i == 0 { TITLE } else { LINES };
        // SAFETY: our own window and plain numbers.
        unsafe {
            SetWindowPos(
                *place,
                null,
                real(EDGE),
                real(tops[i]),
                real(inner),
                real(high),
                flags,
            )
        };
    }
    let top = EDGE + TITLE + 2 * LINES + 20;
    let one = (inner - GAP * (BUTTONS as i32 - 1)) / BUTTONS as i32;
    for (i, place) in buttons.iter().enumerate() {
        let left = EDGE + i as i32 * (one + GAP);
        // SAFETY: our own window and plain numbers.
        unsafe {
            if i < count {
                SetWindowPos(
                    *place,
                    null,
                    real(left),
                    real(top),
                    real(one),
                    real(BUTTON),
                    flags | SWP_SHOWWINDOW,
                );
                InvalidateRect(*place, std::ptr::null(), 0);
            } else {
                if GetFocus() == *place {
                    SetFocus(window);
                }
                ShowWindow(*place, SW_HIDE);
            }
        }
    }
}

/// On the screen with the pointer, a little above the middle, in the size for this screen.
fn come(window: HWND) {
    paint_anew(window);
    let high = EDGE + TITLE + 2 * LINES + 20 + BUTTON + EDGE;
    let mut point = POINT::default();
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: both structures are ours and carry their size. If Windows does not answer, the window opens in the corner.
    let area = unsafe {
        GetCursorPos(&mut point);
        GetMonitorInfoW(
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
            &mut screen,
        );
        let area = screen.rcWork;
        // Moved there first, so that Windows says the scaling of that screen.
        SetWindowPos(
            window,
            HWND_TOPMOST,
            area.left + 1,
            area.top + 1,
            WIDE,
            high,
            SWP_NOACTIVATE,
        );
        area
    };
    // SAFETY: our own window.
    let dpi = unsafe { GetDpiForWindow(window) }.max(96);
    set_fonts(dpi);
    place_parts(window, dpi);
    let real = |length: i32| length * dpi as i32 / 96;
    let (mut outer, mut inner) = (RECT::default(), RECT::default());
    // SAFETY: two places of ours are filled; the rest are plain numbers and our own window.
    unsafe {
        GetWindowRect(window, &mut outer);
        GetClientRect(window, &mut inner);
        let wide = real(WIDE) + (outer.right - outer.left) - inner.right;
        let tall = real(high) + (outer.bottom - outer.top) - inner.bottom;
        let left = area.left + (area.right - area.left - wide) / 2;
        let top = area.top + (area.bottom - area.top - tall) / 3;
        SetWindowPos(window, HWND_TOPMOST, left, top, wide, tall, SWP_NOACTIVATE);
        // Shown first. Coming to the front can wait for the app that has it now, and that one may hang.
        ShowWindow(window, SW_SHOWNOACTIVATE);
        SetForegroundWindow(window);
        // No button has the focus at first, so a key that was meant for another app presses nothing.
        SetFocus(window);
        SetTimer(window, 1, EVERY, None);
    }
}

fn set_fonts(dpi: u32) {
    let Some((texts, old)) = PARTS.with_borrow(|parts| {
        let parts = parts.as_ref()?;
        (parts.dpi != dpi).then_some((parts.texts, parts.fonts))
    }) else {
        return;
    };
    let face = wide("Segoe UI");
    let fonts = [(20, FW_SEMIBOLD), (14, FW_NORMAL), (14, FW_SEMIBOLD)].map(|(size, weight)| {
        // SAFETY: the name ends with a zero and outlives the call. Without the font Windows takes one that is near.
        unsafe {
            CreateFontW(
                -(size * dpi as i32 / 96),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                0,
                u32::from(CLEARTYPE_QUALITY),
                0,
                face.as_ptr(),
            )
        }
    });
    PARTS.with_borrow_mut(|parts| {
        if let Some(parts) = parts {
            (parts.fonts, parts.dpi) = (fonts, dpi);
        }
    });
    // SAFETY: our own windows and fonts. The old fonts are given back only after nobody uses them.
    unsafe {
        for (place, font) in texts.iter().zip([fonts[0], fonts[1], fonts[1]]) {
            SendMessageW(*place, WM_SETFONT, font as usize, 1);
        }
        for font in old.iter().filter(|f| !f.is_null()) {
            DeleteObject(*font as _);
        }
    }
}

/// One button: filled for the first, only an outline for the others.
fn draw(item: &DRAWITEMSTRUCT) {
    let paint = PAINT.get();
    let first = item.CtlID as i32 == FIRST;
    let down = item.itemState & ODS_SELECTED != 0;
    let focus = item.itemState & ODS_FOCUS != 0;
    let (fill, ink) = if first || down {
        (paint.accent, paint.on_accent)
    } else {
        (paint.back, paint.text)
    };
    let edge = if focus {
        paint.text
    } else if first {
        paint.accent
    } else {
        paint.line
    };
    let font = PARTS.with_borrow(|p| p.as_ref().map(|p| p.fonts[2]));
    let mut words = [0u16; 64];
    let mut place = item.rcItem;
    let round = (place.bottom - place.top) / 3;
    let thick = if focus { 3 } else { 1 };
    // SAFETY: Windows gave the surface for this one drawing. Pen and brush are ours; the old ones are put back before
    // ours are given back. The length passed is that of our own text.
    unsafe {
        FillRect(item.hDC, &place, BACK.get() as _);
        let (pen, brush) = (
            CreatePen(PS_SOLID, thick, turned(edge)),
            CreateSolidBrush(turned(fill)),
        );
        let old = (
            SelectObject(item.hDC, pen as _),
            SelectObject(item.hDC, brush as _),
        );
        let half = thick / 2;
        RoundRect(
            item.hDC,
            place.left + half,
            place.top + half,
            place.right - half,
            place.bottom - half,
            round,
            round,
        );
        SelectObject(item.hDC, old.0);
        SelectObject(item.hDC, old.1);
        DeleteObject(pen as _);
        DeleteObject(brush as _);
        let font = font.map(|font| SelectObject(item.hDC, font as _));
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, turned(ink));
        let long = GetWindowTextW(item.hwndItem, words.as_mut_ptr(), words.len() as i32);
        DrawTextW(
            item.hDC,
            words.as_ptr(),
            long,
            &mut place,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if let Some(font) = font {
            SelectObject(item.hDC, font);
        }
    }
}

unsafe extern "system" fn heard(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    match message {
        SHOW => {
            // Pressed again and again when nothing seems to happen, so it must not go away then.
            // SAFETY: our own window.
            if unsafe { IsWindowVisible(window) } != 0 {
                // SAFETY: our own window.
                unsafe { SetForegroundWindow(window) };
            } else {
                tell(window, Pressed::Opened);
                come(window);
            }
            0
        }
        WM_TIMER => {
            tell(window, Pressed::Tick);
            0
        }
        WM_CLOSE => {
            tell(window, Pressed::Closed);
            0
        }
        WM_COMMAND => {
            let mut number = (first & 0xFFFF) as i32;
            if number == IDCANCEL {
                tell(window, Pressed::Closed);
                return 0;
            }
            if number == IDOK {
                // Enter means the button that has the focus, and nothing if none has it.
                // SAFETY: takes nothing, or a window that Windows just gave.
                number = unsafe { GetDlgCtrlID(GetFocus()) };
            }
            if let Ok(button) = usize::try_from(number - FIRST)
                && button < BUTTONS
            {
                tell(window, Pressed::Button(button));
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let paint = PAINT.get();
            let soft = PARTS.with(|parts| {
                // While the parts are being changed the usual colour does.
                let parts = parts.try_borrow().ok();
                parts.is_some_and(|p| p.as_ref().is_some_and(|p| p.texts[1] as isize == second))
            });
            let surface = first as HDC;
            // SAFETY: Windows gave the surface for this message.
            unsafe {
                SetTextColor(surface, turned(if soft { paint.soft } else { paint.text }));
                SetBkColor(surface, turned(paint.back));
            }
            BACK.get() as LRESULT
        }
        WM_ERASEBKGND => {
            let mut all = RECT::default();
            // SAFETY: our own window, a place of ours, and the surface Windows gave for this message.
            unsafe {
                GetClientRect(window, &mut all);
                FillRect(first as HDC, &all, BACK.get() as _);
            }
            1
        }
        WM_DRAWITEM => {
            // SAFETY: for this message Windows passes a pointer to this structure, and it lives until we answer.
            if let Some(item) = unsafe { (second as *const DRAWITEMSTRUCT).as_ref() } {
                draw(item);
            }
            1
        }
        // SAFETY: handed on as it came.
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    /// The window stays hidden here.
    #[test]
    fn it_is_made_in_a_moment_and_hears_its_buttons() {
        let (tell_window, window) = channel();
        let (say, said) = channel();
        let begun = Instant::now();
        std::thread::spawn(move || {
            small_window(
                "Headroom test",
                Paint::default,
                move |pressed| {
                    let _ = say.send(pressed);
                    Some(Face {
                        title: format!("{pressed:?}"),
                        buttons: vec!["One".into(), "Two".into()],
                        ..Face::default()
                    })
                },
                move |made| {
                    let _ = tell_window.send(made);
                },
            )
        });
        let made: SmallWindow = window.recv_timeout(Duration::from_secs(20)).expect("made");
        println!("made in {:?}", begun.elapsed());
        let press = |number: i32| {
            // SAFETY: a message with plain numbers for our own window.
            unsafe { PostMessageW(made.0 as HWND, WM_COMMAND, number as usize, 0) }
        };
        press(FIRST + 1);
        press(FIRST + 9);
        press(IDCANCEL);
        let next = || said.recv_timeout(Duration::from_secs(20)).expect("heard");
        assert_eq!(next(), Pressed::Button(1));
        assert_eq!(
            next(),
            Pressed::Closed,
            "a button that is not there says nothing"
        );
    }
}
