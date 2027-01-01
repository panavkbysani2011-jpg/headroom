//! The person's own rules: "when this is so, do that". Which rule holds is worked out in the engine. Here the laptop is
//! asked, and what the rules want is done and taken back.

use crate::{
    app::Controller,
    keeper::Order,
    ui::{AppChoice, Main, OwnRules, RuleRow},
};
use headroom_core::{
    self as core, guard,
    routine::{Days, Does, MOST, Now, Once, Routine, Routines, Wanted, When},
};
use slint::{ComponentHandle, Model, SharedString};

/// Apps to choose from.
const CHOICES: usize = 12;
/// How often Windows is asked who sits at the laptop.
const LOOK_AGAIN: f64 = 10.0;
/// Rules that many people want, ready to be added.
const IDEAS: usize = 6;
/// So many of them are shown at once.
const IDEAS_SHOWN: usize = 3;

#[derive(Default)]
pub struct Page {
    engine: Routines,
    wanted: Wanted,
    /// What the rules want to say, until it was said.
    tells: Vec<String>,
    /// The app that was in front last, except Headroom and the desktop.
    used: Option<String>,
    /// Another person is at the laptop. And when that was asked.
    elsewhere: bool,
    asked: f64,
    /// The rule that is being made.
    draft: Routine,
    /// The place of the one that is being changed.
    editing: Option<usize>,
}

impl Page {
    /// The app that was in front last, except Headroom and the desktop.
    pub fn last(&self) -> Option<&str> {
        self.used.as_deref()
    }
}

fn idea(index: usize) -> Routine {
    let (when, does) = match index {
        0 => (When::Low, Does::Save),
        1 => (When::Full, Does::Quiet),
        2 => (When::Away, Does::Free),
        3 => (When::Hours, Does::Quiet),
        4 => (When::Memory, Does::Free),
        _ => (When::Charger, Does::Fast),
    };
    // A school day.
    let (from, to, days) = match when {
        When::Hours => (8, 15, Days::Work),
        _ => (usual(when).0, usual(when).1, Days::All),
    };
    Routine {
        when,
        does,
        from,
        to,
        days,
        ..Routine::default()
    }
}

/// The numbers to begin with.
fn usual(when: When) -> (u32, u32) {
    match when {
        When::Hours => (22, 7),
        When::Memory => (85, 0),
        _ => (20, 0),
    }
}

fn sentence(rule: &Routine) -> String {
    format!(
        "{}: {}",
        rule.moment(&core::diagnose::plain(&rule.app)),
        rule.deed()
    )
}

impl Controller {
    /// True while a rule asks for no messages.
    pub fn quiet(&self) -> bool {
        self.state().borrow().routines.wanted.quiet
    }

    /// A rule lets automatic help rest, or somebody else sits at the laptop.
    pub fn resting_by_rule(&self) -> bool {
        let state = self.state().borrow();
        state.routines.wanted.rest || state.routines.elsewhere
    }

    pub fn last_used(&self) -> Option<String> {
        self.state().borrow().routines.used.clone()
    }

    /// Asked with every reading. Costs a few small questions to Windows, and without rules only one. `memory` is how
    /// full it is, 0 to 1.
    pub fn mind_rules(&self, window: &Main, time: f64, memory: Option<f64>) {
        if cfg!(test) {
            return;
        }
        let front = headroom_win::front();
        let own = headroom_win::own_name();
        let elsewhere = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.routines;
            if let Some(app) = front
                .as_ref()
                .filter(|app| Some(*app) != own.as_ref() && *app != "explorer")
            {
                page.used = Some(app.clone());
            }
            let due = time - page.asked >= LOOK_AGAIN;
            if due {
                page.asked = time;
            }
            due.then(|| !headroom_win::at_the_laptop())
                .filter(|new| std::mem::replace(&mut page.elsewhere, *new) != *new)
        };
        if elsewhere.is_some() {
            self.send_rules();
        }
        let now = {
            let state = self.state().borrow();
            let rules = &state.settings.own_rules;
            if rules.is_empty() && state.routines.wanted == Wanted::default() {
                None
            } else {
                let any = |when: When| rules.iter().any(|r| r.on && r.when == when);
                Some(Now {
                    front,
                    running: if any(When::Open) {
                        // No answer looks like an empty list, and then nothing changes.
                        headroom_win::running().unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                    plugged: headroom_win::plugged_in(),
                    percent: headroom_win::battery().map(|b| u32::from(b.percent)),
                    full: any(When::Full) && headroom_win::full_screen(),
                    hour: Some(u32::from(headroom_win::local_hour())),
                    day: Some(u32::from(headroom_win::local_day())),
                    memory: memory.map(|share| (share * 100.0) as u32),
                    idle: headroom_win::idle_seconds(),
                })
            }
        };
        if let Some(now) = now {
            self.follow_rules(window, &now, time);
        }
        self.settle_power(window);
    }

    /// Does what the rules want at this moment, and takes back what they do not want any more.
    pub fn follow_rules(&self, window: &Main, now: &Now, time: f64) {
        let (before, wanted, once, begun) = {
            let mut state = self.state().borrow_mut();
            let rules = state.settings.own_rules.clone();
            let page = &mut state.routines;
            let (wanted, once) = page.engine.look(&rules, now, time);
            let before = std::mem::replace(&mut page.wanted, wanted.clone());
            for one in &once {
                if let Some(rule) = match one {
                    Once::Tell(at) => rules.get(*at),
                    Once::Free => None,
                } {
                    page.tells
                        .push(rule.moment(&core::diagnose::plain(&rule.app)) + ".");
                }
            }
            let begun = std::mem::take(&mut page.engine.begun);
            (before, wanted, once, begun)
        };
        for rule in begun {
            self.order(Order::RuleBegan(rule.key()));
        }
        if once.contains(&Once::Free) {
            window.global::<crate::ui::Tools>().invoke_free();
        }
        if before == wanted {
            return;
        }
        if before.first != wanted.first {
            let chosen = self.state().borrow().first.clone();
            // What the person chose by hand stays.
            if chosen.is_none() || chosen == before.first {
                self.order(Order::First(wanted.first.clone()));
            }
        }
        if before.rest != wanted.rest {
            self.send_rules();
        }
        self.show_rules(window);
    }

    /// Windows has one power mode for the charger and one for the battery, and only the one in use can be changed. So a
    /// mode that a rule has set is put back as soon as its power source is in use and no rule wants it.
    fn settle_power(&self, window: &Main) {
        let (wanted, slots) = {
            let state = self.state().borrow();
            let set = &state.settings;
            let slots = [set.rule_power_battery, set.rule_power_charger];
            (state.routines.wanted.fast, slots)
        };
        if wanted.is_none() && slots == [None, None] {
            return;
        }
        let (Some(plugged), Some(mode)) = (headroom_win::plugged_in(), crate::kit::mode_index())
        else {
            return;
        };
        let at = usize::from(plugged);
        let target = wanted.map(|fast| if fast { 2 } else { 0 });
        // The mode before and the one a rule has set. Written down first, so it can be put back even after a power cut.
        let (new, set) = match (target, slots[at]) {
            (Some(target), None) if target != mode => (Some((mode, target)), Some(target)),
            (Some(target), Some((was, set))) if target != set => {
                (Some((was, target)), Some(target))
            }
            // One that the person has changed in between is theirs now.
            (None, Some((was, set))) => (None, (mode == set).then_some(was)),
            _ => return,
        };
        self.change(window, |s| {
            if plugged {
                s.rule_power_charger = new;
            } else {
                s.rule_power_battery = new;
            }
        });
        if let Some(set) = set {
            self.set_mode(window, set);
        }
    }

    /// Before Headroom ends, a mode that a rule has set goes back.
    pub fn release_rules(&self, window: &Main) {
        self.state().borrow_mut().routines.wanted.fast = None;
        self.settle_power(window);
    }

    /// What a rule should tell. The person asked for it, so it is said also while the window is open.
    pub fn say_rules(&self, window: &Main, send: impl Fn(&str, &str) -> bool) {
        let tells = std::mem::take(&mut self.state().borrow_mut().routines.tells);
        for text in tells {
            if !send("Your own rule", &text) {
                window.invoke_say(text.into());
            }
        }
    }

    pub fn show_rules(&self, window: &Main) {
        let ui = window.global::<OwnRules>();
        let state = self.state().borrow();
        let page = &state.routines;
        let names = crate::growth::day_names();
        let rows = state.settings.own_rules.iter().map(|rule| {
            let (days, used) = crate::growth::used(&state.watchdog.memory, &names, &rule.key());
            RuleRow {
                moment: rule.moment(&core::diagnose::plain(&rule.app)).into(),
                deed: crate::watchdog::first_large(rule.deed()).into(),
                on: rule.on,
                now: page.engine.holds(rule),
                used: used.into(),
                days: crate::kit::model(days),
            }
        });
        ui.set_items(crate::kit::model(rows.collect()));
        ui.set_full(state.settings.own_rules.len() >= MOST);
        let place = |found: Option<usize>| found.unwrap_or(0) as i32;
        ui.set_when(place(When::ALL.iter().position(|w| *w == page.draft.when)));
        ui.set_does(place(Does::ALL.iter().position(|d| *d == page.draft.does)));
        ui.set_app(page.draft.app.as_str().into());
        ui.set_from(page.draft.from as i32);
        ui.set_to(page.draft.to as i32);
        ui.set_days(place(Days::ALL.iter().position(|d| *d == page.draft.days)));
        ui.set_editing(page.editing.map_or(-1, |index| index as i32));
        let wrong = page.draft.wrong();
        ui.set_wrong(wrong.unwrap_or_default().into());
        ui.set_preview(if wrong.is_none() {
            sentence(&page.draft).into()
        } else {
            SharedString::new()
        });
        let ideas = (0..IDEAS).map(idea);
        ui.set_ideas(crate::kit::model(
            ideas
                .filter(|i| !state.settings.own_rules.contains(i))
                .take(IDEAS_SHOWN)
                .map(|i| sentence(&i).into())
                .collect(),
        ));
        // Only filled anew when the part is opened, so nothing jumps under the pointer.
        if ui.get_apps().row_count() == 0 {
            let mut apps: Vec<(u64, String)> = Vec::new();
            for app in &state.apps {
                let name = core::plain_name(&app.name);
                if !guard::untouchable(&name) && !apps.iter().any(|(_, n)| *n == name) {
                    apps.push((app.memory, name));
                }
            }
            apps.sort_by(|a, b| b.cmp(a));
            apps.truncate(CHOICES);
            let mut rows: Vec<AppChoice> = { apps.into_iter() }
                .map(|(_, app)| AppChoice {
                    name: core::diagnose::plain(&app).into(),
                    key: app.into(),
                })
                .collect();
            rows.sort_by_key(|row| row.name.to_lowercase());
            ui.set_apps(crate::kit::model(rows));
        }
    }

    pub fn connect_rules(&self, window: &Main) {
        let ui = window.global::<OwnRules>();
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window);
                }
            }
        };
        ui.on_opened(on(|this, window| {
            this.end_editing();
            window
                .global::<OwnRules>()
                .set_apps(slint::ModelRc::default());
            this.show_rules(window);
        }));
        ui.on_edited(on(|this, window| {
            let ui = window.global::<OwnRules>();
            {
                let mut state = this.state().borrow_mut();
                let draft = &mut state.routines.draft;
                let index = |i: i32| usize::try_from(i).unwrap_or(0);
                let was = draft.when;
                draft.when = When::ALL
                    .get(index(ui.get_when()))
                    .copied()
                    .unwrap_or_default();
                draft.does = Does::ALL
                    .get(index(ui.get_does()))
                    .copied()
                    .unwrap_or_default();
                draft.app = if draft.when.needs_app() {
                    core::plain_name(ui.get_app().trim())
                } else {
                    String::new()
                };
                let number = |i: i32| u32::try_from(i).unwrap_or(0);
                (draft.from, draft.to) = (number(ui.get_from()), number(ui.get_to()));
                draft.days = Days::ALL
                    .get(index(ui.get_days()))
                    .copied()
                    .unwrap_or_default();
                if draft.when != was {
                    // The numbers mean something else now.
                    (draft.from, draft.to) = usual(draft.when);
                    draft.days = Days::All;
                    if !draft.when.needs_app() && draft.does == Does::First {
                        draft.does = Does::Quiet;
                    }
                }
            }
            this.show_rules(window);
        }));
        ui.on_add(on(|this, window| {
            let draft = this.state().borrow().routines.draft.clone();
            this.add_rule(window, draft);
        }));
        ui.on_keep(on(Controller::keep_changed));
        ui.on_leave(on(|this, window| {
            this.end_editing();
            this.show_rules(window);
        }));
        ui.on_raise(on(|this, window| {
            let Some(index) = this.state().borrow().routines.editing else {
                return;
            };
            this.change(window, |s| {
                if index < s.own_rules.len() {
                    let rule = s.own_rules.remove(index);
                    s.own_rules.insert(0, rule);
                }
            });
            this.state().borrow_mut().routines.editing = Some(0);
            this.show_rules(window);
        }));
        let this = self.clone();
        ui.on_edit(move |index| {
            if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index)) {
                {
                    let mut state = this.state().borrow_mut();
                    let Some(rule) = state.settings.own_rules.get(index).cloned() else {
                        return;
                    };
                    state.routines.draft = rule;
                    state.routines.editing = Some(index);
                }
                this.show_rules(&window);
            }
        });
        let this = self.clone();
        ui.on_add_idea(move |text| {
            let found = (0..IDEAS).map(idea).find(|i| sentence(i) == text.as_str());
            if let (Some(window), Some(rule)) = (this.window().upgrade(), found) {
                this.add_rule(&window, rule);
            }
        });
        let this = self.clone();
        ui.on_switch(move |index, on| {
            if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index)) {
                this.change(&window, |s| {
                    if let Some(rule) = s.own_rules.get_mut(index) {
                        rule.on = on;
                    }
                });
                this.show_rules(&window);
            }
        });
        let this = self.clone();
        ui.on_remove(move |index| {
            if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index)) {
                this.change(&window, |s| {
                    if index < s.own_rules.len() {
                        s.own_rules.remove(index);
                    }
                });
                this.end_editing();
                this.show_rules(&window);
            }
        });
        self.show_rules(window);
    }

    /// The next rule is a new one again.
    fn end_editing(&self) {
        let page = &mut self.state().borrow_mut().routines;
        if page.editing.take().is_some() {
            page.draft = Routine::default();
        }
    }

    /// The changed rule takes the place of the one it was.
    fn keep_changed(&self, window: &Main) {
        let (at, draft, twice) = {
            let state = self.state().borrow();
            let (page, rules) = (&state.routines, &state.settings.own_rules);
            let Some(at) = page.editing.filter(|at| *at < rules.len()) else {
                return;
            };
            let twice = { rules.iter().enumerate() }.any(|(i, r)| i != at && *r == page.draft);
            (at, page.draft.clone(), twice)
        };
        if draft.wrong().is_some() {
            return;
        }
        if twice {
            return window.invoke_say("This rule is in the list already.".into());
        }
        let said = format!("Changed. {}.", sentence(&draft));
        self.change(window, |s| s.own_rules[at] = draft);
        self.end_editing();
        self.show_rules(window);
        window.invoke_say(said.into());
    }

    /// Takes a rule away that was added with a sentence.
    pub fn drop_rule(&self, window: &Main, rule: &Routine) {
        self.change(window, |s| s.own_rules.retain(|r| r != rule));
        self.show_rules(window);
        window.invoke_say(format!("Taken back. {}.", sentence(rule)).into());
    }

    pub fn add_rule(&self, window: &Main, rule: Routine) {
        if rule.wrong().is_some() || self.state().borrow().settings.own_rules.len() >= MOST {
            return;
        }
        let there = {
            let state = self.state().borrow();
            state.settings.own_rules.contains(&rule)
        };
        if there {
            return window.invoke_say("This rule is in the list already.".into());
        }
        let said = format!("Added. {}.", sentence(&rule));
        self.change(window, |s| s.own_rules.push(rule));
        self.show_rules(window);
        window.invoke_say(said.into());
    }
}
