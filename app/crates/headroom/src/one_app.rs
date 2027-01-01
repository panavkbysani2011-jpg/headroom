//! The page of one app: what it uses, what is usual for it, and what the watchdog did with it.

use crate::{
    app::{Controller, Rule, duration_text, rule_of},
    keeper::{self, Order},
    ui::{FactRow, Main, OneApp, Page, Question},
    watchdog::{habit_row, line, together},
};
use headroom_core::explore::Value;
use headroom_core::{
    aware::{carried_text, origin, origin_text},
    guard::{Refusal, may_close},
    size_text,
    story::{Event, What},
    today::time_text,
    watch::Habit,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{path::Path, rc::Rc, time::Duration};

const LINES: usize = 20;
/// An app needs a moment to close.
const CLOSING: Duration = Duration::from_secs(4);

fn names(event: &Event, app: &str) -> bool {
    event.apps.split(", ").any(|name| name == app)
}

/// Seconds between the beginning of Windows' own counting and 1970.
const TO_1970: u64 = 11_644_473_600;

/// Whether what this app usually holds is free right now.
fn fits(habit: Option<&Habit>) -> FactRow {
    let (value, meaning) = match (habit.filter(|h| h.known()), headroom_win::memory()) {
        (Some(habit), Some(memory)) => {
            let need = habit.range().1 as u64;
            let free = memory.total.saturating_sub(memory.used);
            let fits = need < free;
            (
                if fits { "Yes" } else { "It gets tight" },
                format!(
                    "It usually holds up to {}, and {} is ready to use.",
                    size_text(need),
                    size_text(free)
                ),
            )
        }
        _ => (
            "Not known yet",
            "Headroom has to see it run for some hours first.".into(),
        ),
    };
    FactRow {
        name: "Room to open it now".into(),
        value: value.into(),
        meaning: meaning.into(),
    }
}

impl Controller {
    pub fn connect_one_app(&self, window: &Main) {
        let page = window.global::<OneApp>();
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window);
                }
            }
        };
        let this = self.clone();
        page.on_look(move |name| {
            if let Some(window) = this.window().upgrade() {
                this.look_at_app(&window, &name);
            }
        });
        let this = self.clone();
        page.on_choose_rule(move |i| {
            let name = this
                .window()
                .upgrade()
                .map(|w| w.global::<OneApp>().get_name());
            let rule = usize::try_from(i).ok().and_then(|i| Rule::ALL.get(i));
            if let Some((name, rule)) = name.zip(rule) {
                this.set_rule(&name, *rule);
            }
        });
        page.on_go_first(on(|this, window| {
            let page = window.global::<OneApp>();
            let app = (!page.get_first()).then(|| page.get_name().to_string());
            this.order(Order::First(app));
        }));
        page.on_tell(on(|this, window| {
            let page = window.global::<OneApp>();
            let app = (!page.get_waits()).then(|| page.get_name().to_string());
            this.order(Order::Tell(app));
        }));
        page.on_go_deeper(on(|this, window| {
            let name = window.global::<OneApp>().get_name();
            let file = format!("{}.exe", headroom_win::app_name(&name));
            let with = vec![("Name".to_string(), Value::Text(file))];
            this.go_deeper(window, "processes-of", with);
        }));
        page.on_show_place(on(|this, window| {
            let place = window.global::<OneApp>().get_place();
            if headroom_win::show_in_folder(Path::new(&place)).is_err() {
                this.toast(window, "Windows could not open the folder.", "");
            }
        }));
        let this = self.clone();
        page.on_ask_close(move |name| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let app = headroom_win::app_name(&name);
            if headroom_win::parts(&app).is_ok_and(|parts| may_close(&parts).is_ok()) {
                window.global::<OneApp>().set_name(name);
                window.set_question(Question::CloseApp);
            } else {
                let app = headroom_core::diagnose::plain(&name);
                this.toast(
                    &window,
                    &format!(
                        "{app} cannot be closed from here. It has no window, or Windows needs it."
                    ),
                    "",
                );
            }
        });
        page.on_start_over(on(|this, window| this.start_over(window)));
        page.on_close(on(|this, window| {
            let app = headroom_win::app_name(&window.global::<OneApp>().get_name());
            // Asked again, because it may be another program by now.
            let good = headroom_win::parts(&app).is_ok_and(|parts| may_close(&parts).is_ok());
            if !good || headroom_win::ask_to_close(&app) == 0 {
                this.toast(window, "It has no window that can be asked to close.", "");
                return;
            }
            let this = this.clone();
            slint::Timer::single_shot(CLOSING, move || {
                let Some(window) = this.window().upgrade() else {
                    return;
                };
                let still = headroom_win::running().is_ok_and(|all| all.contains(&app));
                let app = headroom_core::diagnose::plain(&app);
                let text = if still {
                    format!("{app} still runs. Look at its window: it may be asking you something. Some apps stay on without a window.")
                } else {
                    format!("{app} is closed.")
                };
                this.toast(&window, &text, "");
            });
        }));
    }

    /// Closes an app that is stuck and opens it again. Takes a few seconds, so the window does not wait for it.
    fn start_over(&self, window: &Main) {
        let app = headroom_win::app_name(&window.global::<OneApp>().get_name());
        let name = headroom_core::diagnose::plain(&app);
        // Asked again, because it may be another program by now.
        if !headroom_win::parts(&app).is_ok_and(|parts| may_close(&parts).is_ok()) {
            self.toast(
                window,
                &format!("{name} is left alone, because Windows needs it."),
                "",
            );
            return;
        }
        self.toast(window, &format!("Closing {name} and opening it again."), "");
        let weak = self.window().clone();
        let this = self.clone();
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(headroom_win::start_over(&app, Duration::from_secs(4)));
        });
        let timer = Rc::new(slint::Timer::default());
        let own = timer.clone();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(250),
            move || {
                let Ok(done) = told.try_recv() else {
                    return;
                };
                own.stop();
                if let Some(window) = weak.upgrade() {
                    let text = match done {
                        Ok(()) => {
                            format!("{name} was opened again. The first seconds can be empty.")
                        }
                        Err(error) => format!("{name} was not started again. {error}."),
                    };
                    this.toast(&window, &text, "");
                }
            },
        );
    }

    /// Opens the page of this app.
    pub fn look_at_app(&self, window: &Main, name: &str) {
        let page = window.global::<OneApp>();
        page.set_name(name.into());
        for empty in [
            OneApp::set_place,
            OneApp::set_what,
            OneApp::set_maker,
            OneApp::set_since,
            OneApp::set_origin,
            OneApp::set_carries,
        ] {
            empty(&page, "".into());
        }
        page.set_closable(false);
        page.set_note("".into());
        window.set_page(Page::OneApp);
        self.show_one_app(window);
        let app = headroom_win::app_name(name);
        let name = name.to_string();
        let weak = self.window().clone();
        // Files are read for this, so the window does not wait for it.
        std::thread::spawn(move || {
            let about = headroom_win::about(&app).unwrap_or_default();
            let may =
                headroom_win::parts(&app).map_or(Err(Refusal::NotKnown), |parts| may_close(&parts));
            let all = headroom_win::everything().unwrap_or_default();
            let from = origin(&all, &app);
            let texts = [carried_text(&all, &app), keeper::needed_text(&app)];
            let carries = texts.into_iter().flatten().collect::<Vec<_>>().join(" ");
            // Fails only if the app is already closing.
            let _ = weak.upgrade_in_event_loop(move |window| {
                let page = window.global::<OneApp>();
                if page.get_name() != name {
                    return;
                }
                if let Some(from) = from {
                    let began = (from.started / 10_000_000).saturating_sub(TO_1970);
                    let open = keeper::now().saturating_sub(began);
                    page.set_since(duration_text(open).into());
                    page.set_origin(origin_text(&from).into());
                }
                page.set_carries(carries.into());
                page.set_place(about.file.display().to_string().into());
                page.set_what(about.what.into());
                let version = if about.version.is_empty() {
                    String::new()
                } else {
                    format!(", version {}", about.version)
                };
                page.set_maker(if about.maker.is_empty() {
                    "Its file does not say who made it.".into()
                } else {
                    format!("Made by {}{version}.", about.maker).into()
                });
                page.set_closable(may.is_ok());
                page.set_note(match may {
                    Ok(()) => "".into(),
                    Err(why) => {
                        format!("Headroom does not close it, because {}.", why.reason()).into()
                    }
                });
            });
        });
    }

    /// Fresh numbers, while the page is open.
    pub fn show_one_app(&self, window: &Main) {
        if window.get_page() != Page::OneApp {
            return;
        }
        let page = window.global::<OneApp>();
        let name = page.get_name();
        let app = headroom_win::app_name(&name);
        let state = self.state().borrow();
        let now = keeper::now();
        let running = state
            .apps
            .iter()
            .find(|a| headroom_win::app_name(&a.name) == app);
        let events: Vec<&Event> = state
            .watchdog
            .memory
            .events
            .iter()
            .filter(|e| names(e, &app))
            .collect();
        let stood = events.iter().filter(|e| e.what == What::Stutter).count();
        let total = headroom_win::memory().map_or(1, |m| m.total.max(1));
        let fact = |name: &str, value: String, meaning: String| FactRow {
            name: name.into(),
            value: value.into(),
            meaning: meaning.into(),
        };
        let stood = match stood {
            1 => "Once".to_string(),
            n => format!("{n} times"),
        };
        let stood = fact(
            "Stood still",
            stood,
            "In the last 30 days, while you were using it.".into(),
        );
        // Without a line it did not do enough today to be worth one.
        let did = state.did[0].iter().find(|d| d.app == app);
        let today = |name: &str, value: Option<String>, meaning: &str| {
            let value = value.unwrap_or_else(|| "Nothing yet".into());
            fact(name, value, meaning.into())
        };
        let front = today(
            "In front today",
            did.filter(|d| d.front >= 1.0).map(|d| time_text(d.front)),
            "How long you used it, while Headroom watched.",
        );
        let work = today(
            "Worked today",
            did.filter(|d| d.work >= 0.5).map(|d| time_text(d.work)),
            "The time one core was busy with it.",
        );
        let facts = if let Some(a) = running {
            vec![
                fact(
                    "Memory",
                    size_text(a.memory),
                    format!(
                        "{:.0}% of all memory.",
                        a.memory as f64 * 100.0 / total as f64
                    ),
                ),
                fact(
                    "Processor",
                    format!("{:.0}%", a.cpu * 100.0),
                    "Of the whole processor, right now.".into(),
                ),
                fact(
                    "Parts",
                    a.processes.to_string(),
                    "Browsers and chat apps run one part for each tab or task.".into(),
                ),
                stood,
                fact(
                    "Open for",
                    match page.get_since().as_str() {
                        "" => "Not known".into(),
                        since => since.into(),
                    },
                    page.get_origin().into(),
                ),
                front,
                work,
                today(
                    "Read and written",
                    did.filter(|d| d.traffic >= 1.0)
                        .map(|d| size_text(d.traffic as u64)),
                    "Today, on the drive and over the network.",
                ),
            ]
        } else {
            let habit = state.watchdog.memory.habits.iter().find(|h| h.0 == app);
            vec![fits(habit.map(|h| &h.1)), front, work, stood]
        };
        page.set_facts(ModelRc::new(VecModel::from(facts)));
        page.set_calm(state.calm.contains(&app));
        let rule = rule_of(&state.settings, &app);
        page.set_rule(Rule::ALL.iter().position(|r| *r == rule).unwrap_or(0) as i32);
        page.set_protected(rule == Rule::Never);
        page.set_first(state.first.as_ref() == Some(&app));
        page.set_waits(state.waits.as_ref() == Some(&app));
        let habits = state.watchdog.memory.habits.iter();
        let usual: Vec<_> = habits.filter(|(a, _)| *a == app).map(habit_row).collect();
        page.set_usual(ModelRc::new(VecModel::from(usual)));
        let lines: Vec<_> = together(events)
            .into_iter()
            .take(LINES)
            .map(|(e, many)| line(e, many, now))
            .collect();
        page.set_events(ModelRc::new(VecModel::from(lines)));
        page.set_running(running.is_some());
    }
}
