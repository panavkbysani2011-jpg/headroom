//! The page "Set up this laptop": what matters on a new or a messy laptop, one thing at a time.

use crate::{
    app::Controller,
    keeper,
    kit::{News, model},
    ui::{Begin, BeginRow, Main, Options, Page as Which, Status},
};
use headroom_core::{
    begin::{self, Known, State, Step, Way},
    options, startup,
};
use slint::ComponentHandle;

const LONG: u64 = 90 * 86_400;

#[derive(Default)]
pub struct Page {
    /// What was read in the background.
    known: Known,
    steps: Vec<Step>,
}

/// What takes a while to read, so another thread does it.
fn read() -> Known {
    read_with(&headroom_win::inside(None))
}

pub fn read_with(inside: &headroom_core::deep::Inside) -> Known {
    let choices = options::all();
    let on = { choices.iter() }.filter(|c| c.is_on(headroom_win::option));
    Known {
        guards: inside.guards.clone(),
        restart: headroom_win::class_facts().restart,
        uptime: Some(inside.uptime),
        broken: Some(headroom_win::broken_devices().len()),
        copied: headroom_core::copies::all_kept(&headroom_win::copies(), crate::keeper::now()),
        free: inside.free,
        options: Some((on.count(), choices.len())),
        ..Known::default()
    }
}

fn row(step: &Step, ticked: bool) -> BeginRow {
    BeginRow {
        title: step.title.into(),
        now: step.now.as_str().into(),
        why: step.why.into(),
        button: step.button.into(),
        status: match step.state {
            State::Fine => Status::Good,
            State::Look => Status::Warning,
            State::Yours | State::Reading => Status::Unknown,
        },
        word: match step.state {
            State::Fine if ticked => "Done by you",
            State::Fine => "Fine",
            State::Look => "Worth a look",
            State::Yours => "Your turn",
            State::Reading => "Reading",
        }
        .into(),
        ticked,
        can_tick: ticked || matches!(step.state, State::Look | State::Yours),
    }
}

impl Controller {
    pub fn connect_begin(&self, window: &Main) {
        let ui = window.global::<Begin>();
        let this = self.clone();
        ui.on_go(move |index| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let way = {
                let state = this.state().borrow();
                { usize::try_from(index).ok() }
                    .and_then(|i| state.begin.steps.get(i))
                    .map(|s| s.way)
            };
            if let Some(way) = way {
                this.go(&window, way);
            }
        });
        let this = self.clone();
        ui.on_tick(move |index| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let id = {
                let state = this.state().borrow();
                { usize::try_from(index).ok() }
                    .and_then(|i| state.begin.steps.get(i))
                    .map(|s| s.id.to_string())
            };
            if let Some(id) = id {
                this.change(&window, |s| {
                    if s.set_up.contains(&id) {
                        s.set_up.retain(|t| *t != id);
                    } else {
                        s.set_up.push(id);
                    }
                });
                this.show_begin(&window);
            }
        });
        let weak = window.as_weak();
        window.global::<Options>().on_set_up(move || {
            if let Some(window) = weak.upgrade() {
                window.set_page(Which::Begin);
            }
        });
    }

    /// The page was opened. What another page changed since then is read again.
    pub fn open_begin(&self, window: &Main) {
        if window.get_page() != Which::Begin {
            return;
        }
        self.show_begin(window);
        self.read_programs();
        self.apart(|tell| tell(News::Known(Box::new(read()))));
    }

    pub fn begin_known(&self, window: &Main, known: Known) {
        self.state().borrow_mut().begin.known = known;
        self.show_begin(window);
    }

    /// The steps from what was read in the background and what is known anyway.
    pub fn steps_now(&self, known: &Known) -> Vec<Step> {
        let (apps, updates) = self.apps_known(keeper::now(), LONG);
        let state = self.state().borrow();
        let known = Known {
            startup: startup_known(&state.items),
            apps,
            updates,
            wear: state.wear.clone(),
            helps: state.settings.automatic,
            ..known.clone()
        };
        begin::steps(&known, &state.settings.set_up)
    }

    /// Where a button leads. The same for every page, so the same words always lead to the same place.
    pub fn go(&self, window: &Main, way: Way) {
        use headroom_core::diagnose::Place;
        window.set_page(match way {
            Way::Nowhere => return,
            Way::Windows(place) => return self.open_place(window, place),
            Way::Backup => return self.open_place(window, Place::Backup),
            Way::Whole => {
                window.set_page(Which::Whole);
                return self.start_whole(window);
            }
            Way::Since => {
                window.set_page(Which::Fix);
                return self.start_since(window);
            }
            Way::Startup => Which::Startup,
            Way::Programs => Which::Programs,
            Way::Space => Which::Space,
            Way::Clean => Which::Clean,
            Way::Options => Which::Options,
            Way::Battery => Which::Battery,
            Way::Hands => Which::Hands,
            Way::Cooling | Way::Laptop => Which::Laptop,
            Way::Autopilot => Which::Watchdog,
            Way::Frozen => {
                window.global::<crate::ui::Watchdog>().set_part(3);
                Which::Watchdog
            }
            Way::Devices => Which::Deeper,
            Way::Memory => Which::Memory,
            Way::Processor => Which::Processor,
            Way::Storage => Which::Storage,
            Way::Network => Which::Network,
            Way::Apps => Which::Apps,
            Way::Crashes => Which::Crashes,
            Way::Changes => Which::History,
            Way::Settings => Which::Settings,
            Way::Fix => Which::Fix,
        });
    }

    pub fn show_begin(&self, window: &Main) {
        if window.get_page() != Which::Begin {
            return;
        }
        let known = self.state().borrow().begin.known.clone();
        let steps = self.steps_now(&known);
        let mut state = self.state().borrow_mut();
        let state = &mut *state;
        let ticked = &state.settings.set_up;
        state.begin.steps = steps;
        let steps = &state.begin.steps;
        let ui = window.global::<Begin>();
        let fine = begin::fine(steps);
        ui.set_share(fine as f32 / steps.len().max(1) as f32);
        ui.set_text(
            if fine == steps.len() {
                "Everything on this list is done.".to_string()
            } else {
                format!("{fine} of {} are fine.", steps.len())
            }
            .into(),
        );
        let rows = { steps.iter() }.map(|s| row(s, ticked.iter().any(|t| t == s.id)));
        ui.set_rows(model(rows.collect()));
    }
}

fn startup_known(items: &[startup::Item]) -> Option<(usize, usize)> {
    let on = || items.iter().filter(|i| i.on && i.name != "Headroom");
    (!items.is_empty()).then(|| (on().count(), on().filter(|i| i.missing).count()))
}

/// Says the same as the page "This laptop", so both never disagree.
#[cfg(test)]
pub fn example() -> Known {
    let inside = headroom_core::deep::Inside {
        guards: Some(vec!["Microsoft Defender Antivirus".into()]),
        uptime: 11 * 86_400,
        free: Some((14 << 30, 200 << 30)),
        ..Default::default()
    };
    Known {
        guards: inside.guards,
        restart: Some(true),
        uptime: Some(inside.uptime),
        broken: Some(0),
        free: inside.free,
        options: Some((0, options::all().len())),
        ..Known::default()
    }
}
