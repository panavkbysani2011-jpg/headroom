//! "It was fine before. What changed?" Puts stutters, crashes and what came onto the laptop side by side.

use crate::{
    app::Controller,
    keeper::now,
    kit::{News, model},
    ui::{Main, NewRow, Page as Which, Since, SinceDay},
};
use headroom_core::{
    changed::{BACK, Changed, Kind, New, Past, Seen, changed},
    programs::Program,
    today,
};
use slint::ComponentHandle;

/// Names in the card of one day.
const NAMES: usize = 5;

fn when(back: usize) -> String {
    match back {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n => format!("{n} days ago"),
    }
}

fn row(new: &New) -> NewRow {
    NewRow {
        name: new.name.as_str().into(),
        kind: new.kind.word().into(),
        when: when(new.back).into(),
        hint: new.hint,
        program: new.kind != Kind::Update,
    }
}

fn days(changed: &Changed) -> Vec<SinceDay> {
    let most = |values: &mut dyn Iterator<Item = f64>| values.fold(0.0, f64::max).max(1.0);
    let stutters = most(&mut changed.cells.iter().filter_map(|c| c.stutters));
    let crashes = most(&mut { changed.cells.iter() }.filter_map(|c| Some(c.crashes? as f64)));
    { changed.cells.iter().zip((0..BACK).rev()) }
        .map(|(cell, back)| {
            let mut names: Vec<&str> = { changed.new.iter() }
                .filter(|n| n.back == back)
                .map(|n| n.name.as_str())
                .collect();
            let rest = names.len().saturating_sub(NAMES);
            names.truncate(NAMES);
            let mut names = names.join("\n");
            if rest > 0 {
                names += &format!("\nand {rest} more");
            }
            let mut text = vec![match cell.stutters {
                Some(n) => format!("{n:.1} stutters in an hour of use"),
                None => "Stutters were not timed".into(),
            }];
            text.push(match cell.crashes {
                Some(1) => "1 crash".into(),
                Some(n) => format!("{n} crashes"),
                None => "Crashes are not known".into(),
            });
            SinceDay {
                when: cell.when.as_str().into(),
                stutters: cell.stutters.map_or(-1.0, |n| (n / stutters) as f32),
                crashes: cell.crashes.map_or(-1.0, |n| (n as f64 / crashes) as f32),
                new: cell.new as i32,
                text: text.join("\n").into(),
                names: names.into(),
            }
        })
        .collect()
}

impl Controller {
    pub fn connect_since(&self, window: &Main) {
        let ui = window.global::<Since>();
        let this = self.clone();
        ui.on_start(move || {
            if let Some(window) = this.window().upgrade() {
                this.start_since(&window);
            }
        });
        let this = self.clone();
        ui.on_go(move |program| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            if program {
                window.set_page(Which::Programs);
            } else {
                this.open_place(&window, headroom_core::diagnose::Place::Update);
            }
        });
    }

    pub fn start_since(&self, window: &Main) {
        let ui = window.global::<Since>();
        ui.set_open(true);
        if ui.get_running() {
            return;
        }
        ui.set_running(true);
        self.apart(|tell| {
            let past = headroom_win::past();
            tell(News::Since(Box::new((past, headroom_win::programs()))));
        });
    }

    pub fn show_since(&self, window: &Main, past: Option<&Past>, programs: &[Program]) {
        let now = now();
        let found = {
            let state = self.state().borrow();
            changed(&Seen {
                now,
                ahead: today::ahead(now, &headroom_win::local_time()),
                days: &state.watchdog.memory.days,
                records: state.crashes.cases().map(|_| state.crashes.records()),
                past,
                programs,
            })
        };
        let ui = window.global::<Since>();
        ui.set_title(found.title.as_str().into());
        ui.set_text(found.text.as_str().into());
        ui.set_at(found.since.map_or(-1, |(back, _)| (BACK - 1 - back) as i32));
        ui.set_worse(found.since.is_some_and(|(_, worse)| worse));
        ui.set_days(model(days(&found)));
        let (hints, rest): (Vec<&New>, Vec<&New>) = found.new.iter().partition(|n| n.hint);
        ui.set_hints(model(hints.into_iter().map(row).collect()));
        ui.set_others(model(rest.into_iter().map(row).collect()));
        ui.set_running(false);
        ui.set_ready(true);
    }
}
