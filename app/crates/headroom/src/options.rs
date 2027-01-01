//! The page with the settings of Windows. What stood there before is written down first, so everything goes back.

use crate::{
    app::Controller,
    keeper::{journal_file, now},
    kit::model,
    ui::{ChoiceRow, Choices, Main},
};
use headroom_core::options::{After, Choice, Spot, all};
use headroom_store::{Store, Was};
use headroom_win::{option, set_option};
use slint::ComponentHandle;
use std::io;

#[derive(Default)]
pub struct Page {
    all: Vec<Choice>,
    /// The places of the lines on the page in the whole list.
    shown: Vec<usize>,
}

fn old(was: &[Was], spot: &Spot) -> Option<Option<u32>> {
    let word = spot.word();
    was.iter().find(|w| w.spot == word).map(|w| w.old)
}

/// Switches one setting. If a part of it fails, the parts before it go back, so it is never half done.
fn switch(store: &mut Store, choice: &Choice, on: bool) -> io::Result<()> {
    let was = store.options()?;
    let mut done: Vec<(&Spot, Option<u32>)> = Vec::new();
    for write in &choice.writes {
        let before = option(&write.spot);
        let new = if on {
            write.on
        } else {
            // What the person had is better than what Windows ships with, unless that was the same as on.
            old(&was, &write.spot)
                .filter(|o| *o != write.on)
                .unwrap_or(write.off)
        };
        let result = store
            .keep_option(choice.id, &write.spot.word(), before, new, now())
            .and_then(|()| set_option(&write.spot, new));
        if let Err(error) = result {
            for (spot, value) in done.iter().rev() {
                // The first mistake is the one to tell about.
                let _ = set_option(spot, *value);
            }
            let _ = set_option(&write.spot, before);
            return Err(error);
        }
        done.push((&write.spot, before));
    }
    if !on {
        store.forget_option(choice.id)?;
    }
    Ok(())
}

/// Everything as it was before Headroom. What somebody else has changed since then is left alone. Gives both counts.
fn all_back(store: &mut Store, all: &[Choice]) -> io::Result<(usize, usize)> {
    let was = store.options()?;
    let (mut back, mut left) = (0, 0);
    for choice in all {
        let mine: Vec<(&Spot, &Was)> = choice
            .writes
            .iter()
            .filter_map(|w| {
                let word = w.spot.word();
                Some((&w.spot, was.iter().find(|k| k.spot == word)?))
            })
            .collect();
        if mine.is_empty() {
            continue;
        }
        if mine.iter().any(|(spot, was)| option(spot) != was.new) {
            left += 1;
        } else {
            for (spot, was) in &mine {
                set_option(spot, was.old)?;
            }
            back += 1;
        }
        store.forget_option(choice.id)?;
    }
    Ok((back, left))
}

/// Whether the switch with this title is on now.
pub fn is_on(title: &str) -> bool {
    all().iter().any(|c| c.title == title && c.is_on(option))
}

fn count(n: usize) -> String {
    format!("{n} setting{}", if n == 1 { "" } else { "s" })
}

impl Controller {
    pub fn show_options(&self, window: &Main) {
        let ui = window.global::<Choices>();
        let words = ui.get_search();
        let was = open().and_then(|s| s.options()).unwrap_or_default();
        let mut state = self.state().borrow_mut();
        let page = &mut state.options;
        if page.all.is_empty() {
            page.all = all();
        }
        page.shown = (0..page.all.len())
            .filter(|i| page.all[*i].fits(&words))
            .collect();
        let mut group = "";
        let mut rows = Vec::new();
        for choice in page.shown.iter().map(|i| &page.all[*i]) {
            let on = choice.is_on(option);
            let mine = was.iter().any(|w| w.id == choice.id);
            let note = match (mine, on) {
                (true, true) => choice.after.words(),
                (true, false) => "You switched it on here, and something changed it back.",
                _ => "",
            };
            rows.push(ChoiceRow {
                heading: if group == choice.group {
                    ""
                } else {
                    choice.group
                }
                .into(),
                title: choice.title.into(),
                detail: format!("{} {note}", choice.detail).trim_end().into(),
                on,
            });
            group = choice.group;
        }
        let mine = |c: &&Choice| was.iter().any(|w| w.id == c.id);
        let changed = page.all.iter().filter(mine).count();
        ui.set_taskbar(
            page.all
                .iter()
                .filter(mine)
                .any(|c| c.after == After::Taskbar),
        );
        ui.set_changed(
            if changed == 0 {
                String::new()
            } else {
                format!("{} changed here", count(changed))
            }
            .into(),
        );
        ui.set_rows(model(rows));
    }

    fn set_choice(&self, window: &Main, index: usize, on: bool) {
        let choice = {
            let state = self.state().borrow();
            let page = &state.options;
            page.shown
                .get(index)
                .and_then(|i| page.all.get(*i))
                .cloned()
        };
        if let Some(choice) = choice {
            self.switch_now(window, &choice, on);
        }
    }

    /// The same from the Ask box. True if it was done.
    pub fn flip(&self, window: &Main, title: &str, on: bool) -> bool {
        let choice = all().into_iter().find(|c| c.title == title);
        choice.is_some_and(|choice| self.switch_now(window, &choice, on))
    }

    fn switch_now(&self, window: &Main, choice: &Choice, on: bool) -> bool {
        let result = open().and_then(|mut store| switch(&mut store, choice, on));
        headroom_win::options_changed();
        self.show_options(window);
        let done = result.is_ok();
        match result {
            Ok(()) => {
                let later = choice.after.words();
                self.toast(window, format!("Done. {later}").trim_end(), "");
            }
            Err(error) => self.toast(
                window,
                &format!("Nothing was changed. Windows said: {error}"),
                "",
            ),
        }
        done
    }

    pub fn connect_choices(&self, window: &Main) {
        let ui = window.global::<Choices>();
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_searched(move |_| {
            if let Some(window) = weak.upgrade() {
                this.show_options(&window);
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_set(move |index, on| {
            if let Some((window, index)) = weak.upgrade().zip(usize::try_from(index).ok()) {
                this.set_choice(&window, index, on);
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_back_all(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = open().and_then(|mut store| all_back(&mut store, &all()));
            headroom_win::options_changed();
            this.show_options(&window);
            let text = match result {
                Ok((back, 0)) => format!("{} put back as before.", count(back)),
                Ok((back, left)) => format!(
                    "{} put back. {} left alone, because something else changed them since.",
                    count(back),
                    count(left)
                ),
                Err(error) => format!("Not everything went back. Windows said: {error}"),
            };
            this.toast(&window, &text, "");
        });
    }
}

fn open() -> io::Result<Store> {
    Ok(Store::open(&journal_file()?)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_goes_back_to_what_the_person_had() {
        let file = std::env::temp_dir().join(format!("headroom-options-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut store = Store::open(&file).expect("opens").0;
        // A made up place, so nothing real is touched.
        let mut choice = all().remove(0);
        for (i, write) in choice.writes.iter_mut().enumerate() {
            write.spot = Spot::Own(r"Software\HeadroomTest".into(), format!("option{i}"));
        }
        let value = |choice: &Choice| {
            choice
                .writes
                .iter()
                .map(|w| option(&w.spot))
                .collect::<Vec<_>>()
        };
        set_option(&choice.writes[0].spot, Some(7)).expect("written");
        let before = value(&choice);
        switch(&mut store, &choice, true).expect("on");
        assert!(choice.is_on(option));
        assert_eq!(store.options().expect("read").len(), choice.writes.len());
        switch(&mut store, &choice, false).expect("off");
        assert_eq!(value(&choice), before, "not only the way Windows ships");
        assert!(store.options().expect("read").is_empty());

        switch(&mut store, &choice, true).expect("on");
        let list = std::slice::from_ref(&choice);
        assert_eq!(all_back(&mut store, list).expect("back"), (1, 0));
        assert_eq!(value(&choice), before);
        switch(&mut store, &choice, true).expect("on");
        set_option(&choice.writes[0].spot, Some(9)).expect("somebody else");
        assert_eq!(all_back(&mut store, list).expect("back"), (0, 1));
        assert_eq!(option(&choice.writes[0].spot), Some(9), "left alone");

        for write in &choice.writes {
            set_option(&write.spot, None).expect("cleaned");
        }
        drop(store);
        std::fs::remove_file(&file).expect("removed");
    }
}
