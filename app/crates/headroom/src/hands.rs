//! The tests that need a person: the screen, the keys and the touchpad. Nothing that is typed here is kept.

use crate::{
    app::Controller,
    kit::model,
    ui::{Hands, KeyLine, KeySpot, Main, ScreenTest},
};
use slint::{ComponentHandle, platform::Key};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

const ACROSS: usize = 8;
const DOWN: usize = 4;
/// Keys that are not on the picture. More would only fill the line.
const OTHERS: usize = 12;

const LINES: [&[&str]; 5] = [
    &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Back"],
    &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "Enter"],
    &["A", "S", "D", "F", "G", "H", "J", "K", "L", ",", "."],
    &["Z", "X", "C", "V", "B", "N", "M", "Shift", "Ctrl", "Up"],
    &["Space", "Left", "Down", "Right"],
];

#[derive(Default)]
pub struct Page {
    keys: BTreeSet<&'static str>,
    others: Vec<String>,
    spots: [bool; ACROSS * DOWN],
    last: Option<(f32, f32)>,
}

/// What a key sends, as the name on the picture. Err: not on the picture.
fn known(text: &str) -> Result<&'static str, String> {
    let special = [
        (Key::Backspace, "Back"),
        (Key::Return, "Enter"),
        (Key::Shift, "Shift"),
        (Key::ShiftR, "Shift"),
        (Key::Control, "Ctrl"),
        (Key::ControlR, "Ctrl"),
        (Key::UpArrow, "Up"),
        (Key::DownArrow, "Down"),
        (Key::LeftArrow, "Left"),
        (Key::RightArrow, "Right"),
        (Key::Space, "Space"),
    ];
    let first = text.chars().next().unwrap_or('\0');
    if let Some((_, name)) = special.iter().find(|(key, _)| char::from(*key) == first) {
        return Ok(name);
    }
    let upper = text.to_uppercase();
    let found = LINES.iter().copied().flatten().find(|name| **name == upper);
    found.copied().ok_or(upper)
}

impl Page {
    fn press(&mut self, text: &str) {
        match known(text) {
            Ok(name) => {
                self.keys.insert(name);
            }
            // Keys without a picture of their own, such as F5, come as signs that no font can draw.
            Err(other) => {
                let shown = !other.is_empty()
                    && other.chars().all(|c| !c.is_control() && c < '\u{e000}')
                    && !self.others.contains(&other);
                if shown && self.others.len() < OTHERS {
                    self.others.push(other);
                }
            }
        }
    }

    /// A quick finger jumps over boxes, so the straight way since the last place counts too.
    fn over(&mut self, x: f32, y: f32) {
        let (x, y) = (x.clamp(0.0, 0.999), y.clamp(0.0, 0.999));
        let (fx, fy) = self.last.unwrap_or((x, y));
        const PARTS: u8 = 32;
        for i in 0..=PARTS {
            let t = f32::from(i) / f32::from(PARTS);
            let column = ((fx + (x - fx) * t) * ACROSS as f32) as usize;
            let row = ((fy + (y - fy) * t) * DOWN as f32) as usize;
            if let Some(spot) = self.spots.get_mut(row * ACROSS + column) {
                *spot = true;
            }
        }
        self.last = Some((x, y));
    }

    fn keys_text(&self) -> String {
        let all = LINES.iter().map(|l| l.len()).sum::<usize>();
        match self.keys.len() {
            0 => format!("{all} keys to press."),
            n if n == all => "Every key on this picture answered.".into(),
            n => format!("{n} of {all} answered. Press the empty ones again."),
        }
    }

    fn pad_text(&self) -> String {
        match self.spots.iter().filter(|s| **s).count() {
            0 => "Nothing touched yet.".into(),
            n if n == self.spots.len() => "Every part answered.".into(),
            n => format!("{n} of {} boxes answered.", self.spots.len()),
        }
    }
}

impl Controller {
    pub fn connect_hands(&self, window: &Main) {
        let ui = window.global::<Hands>();
        let change = |edit: fn(&mut Page)| {
            let this = self.clone();
            move || this.with_hands(edit)
        };
        ui.on_keys_again(change(|page| {
            page.keys.clear();
            page.others.clear();
        }));
        ui.on_away(change(|page| page.last = None));
        let this = self.clone();
        ui.on_pad_again(move || {
            this.with_hands(|page| (page.spots, page.last) = Default::default());
            if let Some(window) = this.window().upgrade() {
                let ui = window.global::<Hands>();
                ui.set_left(false);
                ui.set_right(false);
                ui.set_scrolled(false);
            }
        });
        let this = self.clone();
        ui.on_key(move |text| this.with_hands(|page| page.press(&text)));
        let this = self.clone();
        ui.on_over(move |x, y| this.with_hands(|page| page.over(x, y)));
        let weak = window.as_weak();
        ui.on_click(move |left| {
            if let Some(window) = weak.upgrade() {
                let ui = window.global::<Hands>();
                if left {
                    ui.set_left(true);
                } else {
                    ui.set_right(true);
                }
            }
        });
        let weak = window.as_weak();
        ui.on_scroll(move || {
            if let Some(window) = weak.upgrade() {
                window.global::<Hands>().set_scrolled(true);
            }
        });
        // The window lives here while it is open, and only one can be.
        let open: Rc<RefCell<Option<ScreenTest>>> = Rc::default();
        ui.on_fill_screen(move || {
            if open.borrow().is_some() {
                return;
            }
            let Ok(test) = ScreenTest::new() else { return };
            let (held, weak) = (open.clone(), test.as_weak());
            test.on_done(move || {
                if let Some(test) = weak.upgrade() {
                    // A failed hide leaves a window that the person can still close.
                    let _ = test.hide();
                }
                // Not dropped inside its own call.
                let held = held.clone();
                slint::Timer::single_shot(Default::default(), move || {
                    held.borrow_mut().take();
                });
            });
            test.window().set_fullscreen(true);
            if test.show().is_ok() {
                test.window().set_fullscreen(true);
                *open.borrow_mut() = Some(test);
            }
        });
        self.with_hands(|_| {});
    }

    fn with_hands(&self, edit: impl FnOnce(&mut Page)) {
        let Some(window) = self.window().upgrade() else {
            return;
        };
        let mut state = self.state().borrow_mut();
        let page = &mut state.hands;
        edit(page);
        let ui = window.global::<Hands>();
        let lines = LINES.iter().map(|line| KeyLine {
            keys: model(
                line.iter()
                    .map(|name| KeySpot {
                        name: (*name).into(),
                        seen: page.keys.contains(name),
                    })
                    .collect(),
            ),
        });
        ui.set_lines(model(lines.collect()));
        ui.set_keys_text(page.keys_text().into());
        ui.set_others(page.others.join("  ").into());
        ui.set_spots(model(page.spots.to_vec()));
        ui.set_pad_text(page.pad_text().into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_counted_once_and_strange_ones_are_listed() {
        let mut page = Page::default();
        for text in ["a", "A", "7", "ü", "\u{f704}"] {
            page.press(text);
        }
        page.press(&String::from(char::from(Key::LeftArrow)));
        assert_eq!(page.keys.len(), 3, "a, 7 and the arrow");
        assert_eq!(page.others, ["Ü"]);
        assert!(page.keys_text().starts_with("3 of "));
        for name in LINES.iter().copied().flatten() {
            page.keys.insert(name);
        }
        assert_eq!(page.keys_text(), "Every key on this picture answered.");
    }

    #[test]
    fn a_quick_finger_leaves_no_holes() {
        let mut page = Page::default();
        page.over(0.0, 0.1);
        page.over(1.0, 0.1);
        assert!(page.spots[..ACROSS].iter().all(|s| *s));
        assert!(page.spots[ACROSS..].iter().all(|s| !*s));
        // Lifted and set down somewhere else: the way between was not touched.
        page.last = None;
        page.over(0.0, 0.9);
        assert_eq!(page.spots.iter().filter(|s| **s).count(), ACROSS + 1);
    }
}
