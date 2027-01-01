//! The check of the whole laptop: collects on other threads, and shows each part as soon as it is there.

use crate::{
    app::{Controller, status},
    keeper::{self, Order},
    kit::News,
    ui::{FindRow, KeyRow, Main, Page as Which, PartRow, Whole},
};
use headroom_core::{
    begin::Known,
    checkup::{Check, Level},
    deep::{self, Detail, Inside},
    diagnose::Answer,
    internet,
    numbers::Number,
    safety::{self, Guarding},
    story::What,
    whole::{self, Finding, Looked, Part},
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const KIND: &str = "whole-check";
const DAY: u64 = 86_400;
/// Keys in one row, for a picture that looks like a keyboard with any number of checks.
const ROW: usize = 14;

/// One part that is ready.
#[derive(Debug)]
pub enum Piece {
    Inside(Box<Known>, Box<Inside>),
    Safety(Box<Guarding>),
    Internet(Option<Box<Answer>>),
}

#[derive(Default)]
pub struct Page {
    /// From the last reading. In a cell, because it comes with every one of them.
    pub checks: RefCell<Vec<Check>>,
    /// Counts the checks, so that late news of an earlier one is left out.
    pub number: u32,
    stop: Arc<AtomicBool>,
    known: Option<Box<Known>>,
    inside: Option<Vec<Detail>>,
    safety: Option<Vec<Detail>>,
    internet: Option<Option<Box<Answer>>>,
    all: Vec<Finding>,
    first: Vec<usize>,
    /// How each check ended the last time, and when that was.
    pub last: Option<(BTreeMap<String, u8>, u64)>,
}

fn number(level: Level) -> u8 {
    match level {
        Level::Good => 0,
        Level::Unknown => 1,
        Level::Warning => 2,
        Level::Danger => 3,
    }
}

pub fn from_numbers(all: &[Number]) -> Option<(BTreeMap<String, u8>, u64)> {
    let at = all.iter().map(|n| n.at).max()?;
    let of = |n: &Number| (n.a.clone(), n.value.clamp(0.0, 3.0) as u8);
    Some((all.iter().map(of).collect(), at))
}

fn numbers(all: &[Finding], now: u64) -> Vec<Number> {
    { all.iter() }
        .map(|f| Number {
            kind: KIND.into(),
            a: f.name.clone(),
            b: String::new(),
            value: f64::from(number(f.level)),
            at: now,
        })
        .collect()
}

/// What became better and what is new since the last time.
fn compared(last: &(BTreeMap<String, u8>, u64), all: &[Finding], now: u64) -> String {
    let names = |wanted: fn(u8, u8) -> bool| -> Vec<&str> {
        { all.iter() }
            .filter(|f| {
                last.0
                    .get(&f.name)
                    .is_some_and(|old| wanted(*old, number(f.level)))
            })
            .map(|f| f.name.as_str())
            .collect()
    };
    let better = names(|old, new| old >= 2 && new == 0);
    let worse = names(|old, new| old < 2 && new >= 2);
    let when = match now.saturating_sub(last.1) / DAY {
        0 => "today".to_string(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    };
    let mut text = format!("Compared with the check {when}: ");
    text += &match (better.is_empty(), worse.is_empty()) {
        (true, true) => "nothing changed.".to_string(),
        (false, true) => format!("better now: {}.", better.join(", ")),
        (true, false) => format!("new: {}.", worse.join(", ")),
        (false, false) => format!(
            "better now: {}. New: {}.",
            better.join(", "),
            worse.join(", ")
        ),
    };
    text
}

fn list<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<T>>()))
}

fn key(finding: &Finding, looked: bool) -> KeyRow {
    KeyRow {
        name: finding.name.as_str().into(),
        part: finding.part.word().into(),
        value: finding.value.as_str().into(),
        status: status(finding.level),
        looked,
    }
}

fn line(finding: &Finding) -> FindRow {
    FindRow {
        name: finding.name.as_str().into(),
        value: finding.value.as_str().into(),
        text: finding.text.as_str().into(),
        status: status(finding.level),
        button: whole::button(finding.way).into(),
    }
}

fn part(part: Part, all: &[Finding]) -> Option<PartRow> {
    let own: Vec<&Finding> = all.iter().filter(|f| f.part == part).collect();
    let worst = { own.iter() }.map(|f| f.level).max_by_key(|l| number(*l))?;
    let fine = own.iter().filter(|f| f.level == Level::Good).count();
    Some(PartRow {
        name: part.word().into(),
        note: format!("{fine} of {} fine", own.len()).into(),
        status: status(worst),
        items: list(own.into_iter().map(line)),
    })
}

/// The order in which the parts of a finding list are drawn on the page.
fn shown(all: &[Finding]) -> Vec<Part> {
    let has = |p: &Part| all.iter().any(|f| f.part == *p);
    Part::ALL.into_iter().filter(has).collect()
}

impl Controller {
    pub fn connect_whole(&self, window: &Main) {
        let ui = window.global::<Whole>();
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window);
                }
            }
        };
        ui.on_start(on(|this, window| this.start_whole(window)));
        ui.on_stop(on(|this, window| {
            this.stop_whole();
            let ui = window.global::<Whole>();
            ui.set_running(false);
            ui.set_title("Stopped".into());
            ui.set_text("Nothing was changed. Start again whenever you like.".into());
        }));
        ui.on_copied(on(|this, window| this.toast(window, "Copied.", "")));
        let this = self.clone();
        ui.on_act(move |index| {
            let way = {
                let page = &this.state().borrow().whole;
                let at = usize::try_from(index).ok().and_then(|i| page.first.get(i));
                at.and_then(|i| page.all.get(*i)).map(|f| f.way)
            };
            if let (Some(window), Some(way)) = (this.window().upgrade(), way) {
                this.go(&window, way);
            }
        });
        let this = self.clone();
        ui.on_go(move |at, index| {
            let way = {
                let page = &this.state().borrow().whole;
                let at = usize::try_from(at).ok();
                let part = at.and_then(|i| shown(&page.all).get(i).copied());
                let mut own = page.all.iter().filter(|f| Some(f.part) == part);
                usize::try_from(index)
                    .ok()
                    .and_then(|i| own.nth(i))
                    .map(|f| f.way)
            };
            if let (Some(window), Some(way)) = (this.window().upgrade(), way) {
                this.go(&window, way);
            }
        });
        let this = self.clone();
        ui.on_key(move |index| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let page = &this.state().borrow().whole;
            let found = usize::try_from(index).ok().and_then(|i| page.all.get(i));
            let at = found.and_then(|f| shown(&page.all).iter().position(|p| *p == f.part));
            window
                .global::<Whole>()
                .set_open(at.map_or(-1, |i| i as i32));
        });
    }

    fn stop_whole(&self) {
        let page = &mut self.state().borrow_mut().whole;
        page.stop.store(true, Ordering::Relaxed);
        page.number += 1;
    }

    /// The page was opened, and that is reason enough to begin. What was found before stays until somebody asks again.
    pub fn open_whole(&self, window: &Main) {
        if window.get_page() != Which::Whole || window.global::<Whole>().get_ready() {
            return;
        }
        if !window.global::<Whole>().get_running() {
            self.start_whole(window);
        }
    }

    pub fn start_whole(&self, window: &Main) {
        self.stop_whole();
        let stop = Arc::new(AtomicBool::new(false));
        let (number, draining) = {
            let mut state = self.state().borrow_mut();
            let draining = state.draining;
            let page = &mut state.whole;
            page.stop = stop.clone();
            page.known = None;
            page.inside = None;
            page.safety = None;
            page.internet = None;
            (page.number, draining)
        };
        let ui = window.global::<Whole>();
        ui.set_ready(false);
        ui.set_running(true);
        ui.set_open(-1);
        self.show_whole(window);
        self.read_programs();
        // Three at the same time: none of them needs what another one uses.
        self.apart(move |tell| {
            let inside = headroom_win::inside(draining);
            let known = crate::begin::read_with(&inside);
            tell(News::Whole(
                number,
                Piece::Inside(Box::new(known), Box::new(inside)),
            ));
        });
        self.apart(move |tell| {
            let safe = Box::new(headroom_win::guarding());
            tell(News::Whole(number, Piece::Safety(safe)));
        });
        self.apart(move |tell| {
            let way = headroom_win::way(headroom_win::WINDOWS_TEST, |_| {
                !stop.load(Ordering::Relaxed)
            });
            let answer = way.map(|w| Box::new(internet::answer(&w)));
            tell(News::Whole(number, Piece::Internet(answer)));
        });
    }

    pub fn whole_piece(&self, window: &Main, number: u32, piece: Piece) {
        {
            let page = &mut self.state().borrow_mut().whole;
            // Late news of a check that was stopped.
            if page.number != number {
                return;
            }
            match piece {
                Piece::Inside(known, inside) => {
                    page.known = Some(known);
                    page.inside = Some(deep::inspect(&inside));
                }
                Piece::Safety(safe) => page.safety = Some(safety::inspect(&safe)),
                Piece::Internet(answer) => page.internet = Some(answer),
            }
        }
        self.show_whole(window);
    }

    pub fn show_whole(&self, window: &Main) {
        let now = keeper::now();
        let running = window.global::<Whole>().get_running();
        let steps = {
            let known = self.state().borrow().whole.known.clone();
            self.steps_now(&known.map_or_else(Known::default, |k| *k))
        };
        let mut state = self.state().borrow_mut();
        let state = &mut *state;
        let events = &state.watchdog.memory.events;
        let days = state.watchdog.memory.days.len().min(7);
        let new = |e: &&headroom_core::story::Event| {
            e.what == What::Stutter && e.at + days as u64 * DAY > now
        };
        let stutters = (events.iter().filter(new).count(), days);
        let page = &mut state.whole;
        let checks = page.checks.borrow().clone();
        // Before a part has come, its keys are there already, but dark.
        let empty = (
            deep::inspect(&Inside::default()),
            safety::expected(),
            internet::answer(&headroom_core::internet::Way::default()),
        );
        let online = match &page.internet {
            Some(answer) => answer.as_deref(),
            None => Some(&empty.2),
        };
        let all = whole::findings(&Looked {
            checks: &checks,
            inside: page.inside.as_deref().unwrap_or(&empty.0),
            safety: page.safety.as_deref().unwrap_or(&empty.1),
            steps: &steps,
            cases: state.crashes.cases(),
            stutters: Some(stutters),
            helps: state.settings.automatic,
            internet: online,
            now,
        });
        let own = |name: &str| checks.iter().any(|c| c.name == name);
        let asked = |list: &[Detail], name: &str| list.iter().any(|d| d.name == name);
        let looked = |f: &Finding| {
            if !running {
                return page.all.iter().any(|a| a.name == f.name);
            }
            match f.part {
                Part::Internet => page.internet.is_some(),
                Part::Safety => page.safety.is_some(),
                _ if own(&f.name) || f.name == "Stutters" || f.name.starts_with("Crashes") => true,
                _ if asked(&empty.0, &f.name) => page.inside.is_some(),
                _ => page.known.is_some(),
            }
        };
        let ui = window.global::<Whole>();
        ui.set_columns(ROW as i32);
        ui.set_keys(list(all.iter().map(|f| key(f, looked(f)))));
        if !running {
            return;
        }
        let missing = [
            (page.inside.is_none(), "parts and Windows"),
            (page.safety.is_none(), "safety"),
            (page.internet.is_none(), "the way to the internet"),
        ];
        let left: Vec<&str> = missing
            .iter()
            .filter(|(m, _)| *m)
            .map(|(_, w)| *w)
            .collect();
        if !left.is_empty() {
            let done = all.iter().filter(|f| looked(f)).count();
            ui.set_title(format!("{done} of {}", all.len()).into());
            ui.set_doing(format!("Still looking at: {}.", left.join(", ")).into());
            return;
        }
        let (title, text) = whole::verdict(&all);
        ui.set_title(title.into());
        ui.set_text(text.into());
        ui.set_report(whole::report(&all).into());
        ui.set_compared(
            { page.last.as_ref() }
                .map_or_else(String::new, |last| compared(last, &all, now))
                .into(),
        );
        // More than five at once is a wall. The rest is in the groups below.
        page.first = whole::to_do(&all).into_iter().take(5).collect();
        ui.set_first(list(page.first.iter().map(|i| line(&all[*i]))));
        ui.set_parts(list(shown(&all).into_iter().filter_map(|p| part(p, &all))));
        let kept = numbers(&all, now);
        page.last = from_numbers(&kept);
        page.all = all;
        ui.set_running(false);
        ui.set_ready(true);
        if let Some(asks) = state.asks() {
            // Fails only if the app is closing.
            let _ = asks.send(crate::sampler::Ask::Order(Order::Keep(KIND, kept)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::begin::Way;

    fn finding(name: &str, level: Level) -> Finding {
        Finding {
            part: Part::Speed,
            name: name.into(),
            level,
            value: String::new(),
            text: String::new(),
            way: Way::Nowhere,
        }
    }

    #[test]
    fn a_second_check_says_what_became_better_and_what_is_new() {
        let old = [
            finding("Memory", Level::Danger),
            finding("Heat", Level::Good),
        ];
        let last = from_numbers(&numbers(&old, 10 * DAY)).expect("kept");
        let new = [
            finding("Memory", Level::Good),
            finding("Heat", Level::Warning),
        ];
        let text = compared(&last, &new, 13 * DAY);
        assert_eq!(
            text,
            "Compared with the check 3 days ago: better now: Memory. New: Heat."
        );
        assert!(compared(&last, &old, 10 * DAY).ends_with("today: nothing changed."));
        // Something that could not be read this time is neither better nor new.
        let open = [finding("Memory", Level::Unknown)];
        assert!(compared(&last, &open, 11 * DAY).ends_with("yesterday: nothing changed."));
        assert!(from_numbers(&[]).is_none());
    }
}
