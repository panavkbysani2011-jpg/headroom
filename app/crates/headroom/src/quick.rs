//! The small window with only the memory and the button that frees it. It is made when it is wanted and thrown away when it
//! closes, so it costs nothing in between. The work is done by the same button as on Home.

use crate::{
    app::{Controller, native_handle},
    look,
    ui::{Main, Quick, Status, Tokens, Tools},
};
use headroom_core::{
    Memory,
    receipt::{self, Room},
    size_text,
};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc, time::Duration};

/// How often the numbers are read while it is open.
const EVERY: Duration = Duration::from_millis(500);

/// The window, and what goes away together with it.
pub struct Open {
    pub window: Quick,
    /// Reads the numbers until the window is thrown away.
    _ticks: slint::Timer,
}

/// How tall the window is at the usual size of letters, with its title bar and the gap below it.
const TALL: f32 = 460.0;
const AROUND: f32 = 56.0;

/// The size of the letters that lets the whole window fit on this screen. On a small screen everything gets smaller,
/// because a button behind the taskbar helps nobody.
fn fitting(zoom: f32, height: f32) -> f32 {
    zoom.min((height - AROUND) / TALL).max(0.5)
}

/// What the window says about the room that is left.
fn words(memory: &Memory) -> (Status, &'static str) {
    match receipt::room(memory, None) {
        Room::Enough => (
            Status::Good,
            "Enough room. Empty memory does not make a laptop faster, so nothing has to be done.",
        ),
        Room::Tight => (
            Status::Warning,
            "It is getting tight. Apps at rest can give some memory back.",
        ),
        Room::Short => (
            Status::Danger,
            "Nearly full. Free memory helps now. Closing an app you do not need helps most.",
        ),
    }
}

/// Shows the numbers of this moment. `asked` is true once the button was pressed in this window.
fn fill(quick: &Quick, main: &Main, memory: Option<Memory>, asked: bool) {
    let tools = main.global::<Tools>();
    let (freeing, freed) = (tools.get_freeing(), tools.get_freed());
    let mut said = "Windows did not say how full the memory is.";
    if let Some(memory) = memory {
        let status;
        (status, said) = words(&memory);
        quick.set_status(status);
        quick.set_level(memory.share() as f32);
        quick.set_share(format!("{:.0}%", memory.share() * 100.0).into());
        let used = format!("{} of {}", size_text(memory.used), size_text(memory.total));
        quick.set_used(used.into());
        let left = memory.total.saturating_sub(memory.used);
        quick.set_room(format!("{} free", size_text(left)).into());
    }
    quick.set_freeing(freeing);
    quick.set_waiting(freeing && freed.is_empty());
    quick.set_said(if freeing && freed.is_empty() {
        "Asking the apps in the background.".into()
    } else if asked && !freed.is_empty() {
        freed
    } else if freeing {
        "That was done a moment ago. Headroom still counts what comes back.".into()
    } else {
        said.into()
    });
}

impl Controller {
    /// The small window is the one that somebody uses now.
    pub fn quick_in_front(&self) -> bool {
        let state = self.state().borrow();
        let handle = { state.quick.as_ref() }.and_then(|open| native_handle(open.window.window()));
        handle.is_some_and(headroom_win::is_front)
    }

    /// The keys open it, and close it again when it is in front.
    pub fn turn_quick(&self) {
        if self.quick_in_front() {
            self.close_quick();
        } else {
            self.show_quick();
        }
    }

    /// Opens the small window, or brings it to the front.
    pub fn show_quick(&self) {
        let Some(main) = self.window().upgrade() else {
            return;
        };
        if self.state().borrow().quick.is_none() {
            // Without it the person still gets what was asked for.
            let Ok(quick) = Quick::new() else {
                return self.show(&main);
            };
            let ticks = self.connect_quick(&quick, &main);
            if quick.show().is_err() {
                return self.show(&main);
            }
            self.state().borrow_mut().quick = Some(Open {
                window: quick,
                _ticks: ticks,
            });
        }
        if let Some(open) = self.state().borrow().quick.as_ref() {
            // Somebody may have put it away with its own button.
            open.window.window().set_minimized(false);
        }
        self.place_quick();
        // Windows may give the window a moment later. Then it gets its place and its colours.
        let this = self.clone();
        slint::Timer::single_shot(Duration::from_millis(30), move || this.place_quick());
    }

    fn connect_quick(&self, quick: &Quick, main: &Main) -> slint::Timer {
        look::apply(quick, &self.state().borrow().settings);
        if let Some(height) = headroom_win::work_height() {
            let tokens = quick.global::<Tokens>();
            tokens.set_zoom(fitting(tokens.get_zoom(), height));
        }
        quick.set_mark(main.get_mark());
        let asked = Rc::new(Cell::new(false));
        fill(quick, main, headroom_win::memory(), false);

        let (weak, large, pressed) = (quick.as_weak(), self.window().clone(), asked.clone());
        quick.on_free(move || {
            let (Some(quick), Some(main)) = (weak.upgrade(), large.upgrade()) else {
                return;
            };
            if main.global::<Tools>().get_freeing() {
                return;
            }
            pressed.set(true);
            quick.set_before(quick.get_level());
            main.global::<Tools>().invoke_free();
            fill(&quick, &main, headroom_win::memory(), true);
        });
        let this = self.clone();
        quick.on_open(move || {
            this.close_quick();
            if let Some(main) = this.window().upgrade() {
                this.show(&main);
            }
        });
        let this = self.clone();
        quick.on_leave(move || this.close_quick());
        let this = self.clone();
        quick.window().on_close_requested(move || {
            this.close_quick();
            slint::CloseRequestResponse::HideWindow
        });

        let ticks = slint::Timer::default();
        let (weak, large) = (quick.as_weak(), self.window().clone());
        ticks.start(slint::TimerMode::Repeated, EVERY, move || {
            if let (Some(quick), Some(main)) = (weak.upgrade(), large.upgrade()) {
                fill(&quick, &main, headroom_win::memory(), asked.get());
            }
        });
        ticks
    }

    /// Next to the clock, in the colours of Headroom, and in front.
    fn place_quick(&self) {
        let state = self.state().borrow();
        let Some(handle) = { state.quick.as_ref() }.and_then(|q| native_handle(q.window.window()))
        else {
            return;
        };
        if let Some(theme) = state.theme {
            let colours = look::title_bar(&state.settings, theme);
            headroom_win::title_bar(handle, look::dark(&state.settings, theme), colours);
        }
        // Moving a window can call this program back, which then needs the state.
        drop(state);
        headroom_win::to_corner(handle);
        headroom_win::bring_forward(handle);
    }

    pub fn close_quick(&self) {
        // Taken out at once, so that a window that is opened right after this is a new one.
        let Some(open) = self.state().borrow_mut().quick.take() else {
            return;
        };
        // A failed hide leaves a window that is thrown away in a moment anyway.
        let _ = open.window.hide();
        // Not thrown away inside its own call.
        let this = self.clone();
        let mut open = Some(open);
        slint::Timer::single_shot(Duration::ZERO, move || {
            drop(open.take());
            this.rest_soon();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_on_small_screens() {
        assert_eq!(fitting(1.0, 1040.0), 1.0);
        assert_eq!(fitting(1.3, 1040.0), 1.3);
        // 1366 x 768 at 150%, and at 125% with large letters.
        for (zoom, height) in [(1.0, 464.0), (1.3, 566.0)] {
            let small = fitting(zoom, height);
            assert!(small < zoom && small * TALL + AROUND <= height + 0.01);
        }
    }

    #[test]
    fn it_says_how_much_room_is_left() {
        let of = |used: u64| Memory {
            used: used << 20,
            total: 8 << 30,
        };
        assert_eq!(words(&of(4000)).0, Status::Good);
        assert_eq!(words(&of(6800)).0, Status::Warning);
        assert_eq!(words(&of(7900)).0, Status::Danger);
    }
}
