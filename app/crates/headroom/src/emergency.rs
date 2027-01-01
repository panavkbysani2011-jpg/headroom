//! The small window for the moment in which nothing else opens. It lives in the tiny helper that is there anyway (see
//! `keeper::watch`), so it does not depend on the large window. The keys are heard by Headroom itself, which sends a
//! signal. "Make it wait" is done by Headroom, so it is written down and can be undone like every other change.

use crate::{
    asked, keeper, look,
    settings::{self, Settings},
};
use headroom_core::{
    busy,
    changes::How,
    diagnose::plain,
    emergency::{self, Dead, One, State, Trouble},
    guard,
    live::Silent,
};
use headroom_store::Store;
use headroom_win::{Face, Paint, Pressed, ShowSignal};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const SIGNAL: &str = r"Local\Headroom.help";
/// The page of Headroom is wanted.
const PAGE: &str = r"Local\Headroom.show";
/// Between the two looks at the processor.
const MEASURED: Duration = Duration::from_millis(700);
/// Until it is said that something did not work. An overloaded laptop needs its time.
const PATIENCE: Duration = Duration::from_secs(12);
/// Memory that the helper keeps, so that its window is not pushed out when all the others need room.
const KEPT: u64 = 6 << 20;

const WAIT: &str = "Make it wait";
const CLOSE: &str = "Close it";
const NEXT: &str = "Another app";
const PAGE_WORD: &str = "Open Headroom";
const GO_ON: &str = "Let it go on";
const END: &str = "End it now";
const LEAVE: &str = "Leave it";
const DONE: &str = "Done";
const AGAIN: &str = "Start it again";
/// The app is asked to close first and has so long for it.
const CLOSES: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// The app that the person looked at is dead, so it comes before everything else.
    Dead(String, Dead),
    /// Starting again loses what was not saved, so the person is asked once more.
    MayStart(String, Dead),
    Starting(String),
    /// One app is named, and the person decides.
    Choose,
    /// Its windows were put away first, and Headroom is asked half a second later. True once it was asked.
    Pausing(String, Instant, bool),
    Paused(String),
    /// The app was asked to close. With what was free before.
    Closing(String, Instant, u64),
    /// It did not close. Ending it loses what was not saved, so the person is asked.
    MayEnd(String, u64),
    Said(String),
}

type Send = fn(&str, &str) -> bool;

/// What came of starting an app again, once that is known.
type Outcome = Arc<Mutex<Option<Result<(), String>>>>;

struct Help {
    outcome: Outcome,
    /// How Headroom is asked.
    send: Send,
    step: Step,
    list: Vec<One>,
    at: usize,
    trouble: Trouble,
    state: State,
    /// The first look at the processor, until the second one is done.
    begun: Option<(Instant, headroom_core::CpuTimes, HashMap<u32, u64>)>,
}

impl Help {
    fn new(send: Send) -> Self {
        Help {
            outcome: Outcome::default(),
            send,
            step: Step::Choose,
            list: Vec::new(),
            at: 0,
            trouble: Trouble::Nothing,
            state: State::default(),
            begun: None,
        }
    }

    fn one(&self) -> Option<&One> {
        self.list.get(self.at)
    }

    /// Memory is known at once. How busy each app is only after a moment.
    fn open(&mut self) {
        *self = Help::new(self.send);
        // Looked at first, because the window of Headroom will cover it.
        if let Some((app, dead)) = dead_in_front() {
            self.step = Step::Dead(app, dead);
        }
        self.read_memory();
        let seen = headroom_win::everything().unwrap_or_default();
        self.sort(emergency::together(&seen, &HashMap::new(), 0));
        self.begun = headroom_win::cpu_times().map(|times| {
            let each = seen.iter().map(|p| (p.pid, p.cpu_time)).collect();
            (Instant::now(), times, each)
        });
    }

    fn read_memory(&mut self) {
        if let Some(memory) = headroom_win::memory() {
            self.state.size = memory.total;
            self.state.free = memory.total.saturating_sub(memory.used);
        }
    }

    fn sort(&mut self, all: Vec<One>) {
        self.trouble = self.state.trouble();
        self.list = emergency::in_order(all, self.trouble);
        self.at = 0;
    }

    fn tick(&mut self) {
        self.read_memory();
        if let Some((_, times, each)) = self.begun.take_if(|b| b.0.elapsed() >= MEASURED)
            && let Some(now) = headroom_win::cpu_times()
        {
            self.state.busy = busy(times, now);
            // When memory is the trouble, the name is right already. It must not change under the pointer.
            if self.state.trouble() != self.trouble && self.step == Step::Choose && self.at == 0 {
                let seen = headroom_win::everything().unwrap_or_default();
                let ticks = now.total.saturating_sub(times.total);
                self.sort(emergency::together(&seen, &each, ticks));
            }
        }
        match self.step.clone() {
            Step::Pausing(app, since, false) => {
                asked::forget_answer();
                self.step = if (self.send)("wait", &app) {
                    Step::Pausing(app, since, true)
                } else {
                    Step::Said("Headroom does not answer. Closing the app still works.".into())
                };
            }
            Step::Pausing(app, since, true) => {
                if waits(&app) {
                    self.step = Step::Paused(app);
                } else if let Some(answer) = asked::answered() {
                    // It says why not.
                    self.step = Step::Said(answer);
                } else if since.elapsed() > PATIENCE {
                    self.step = Step::Said(
                        "Headroom does not answer yet. Closing the app still works.".into(),
                    );
                }
            }
            // It was pointed at or opened, or it has ended. The window must not say that it still waits.
            Step::Paused(app) if !waits(&app) => {
                self.step = Step::Said(format!("{} goes on again.", plain(&app)));
            }
            Step::Closing(app, _, before) | Step::MayEnd(app, before) if gone(&app) => {
                self.step = Step::Said(emergency::closed_text(&app, before, self.state.free));
            }
            Step::Closing(app, since, before) if since.elapsed() > PATIENCE => {
                self.step = Step::MayEnd(app, before);
            }
            Step::Starting(app) => {
                let outcome = self.outcome.lock().ok().and_then(|mut place| place.take());
                match outcome {
                    Some(Ok(())) => {
                        self.step = Step::Said(format!("{} was started again.", plain(&app)));
                    }
                    Some(Err(text)) => self.step = Step::Said(format!("{text}.")),
                    None => {}
                }
            }
            _ => {}
        }
    }

    fn start_again(&mut self, app: &str) {
        let parts = headroom_win::parts(app).unwrap_or_default();
        if let Err(refusal) = guard::may_close(&parts) {
            self.step = Step::Said(format!(
                "{} was left alone, because {}.",
                plain(app),
                refusal.reason()
            ));
            return;
        }
        self.step = Step::Starting(app.into());
        // It takes some seconds, and the window must go on answering.
        let (place, app) = (self.outcome.clone(), app.to_string());
        std::thread::spawn(move || {
            let done = headroom_win::start_over(&app, CLOSES).map_err(|e| e.to_string());
            if let Ok(mut place) = place.lock() {
                *place = Some(done);
            }
        });
    }

    fn close(&mut self) {
        let Some(one) = self.one() else { return };
        let app = one.app.clone();
        let parts = headroom_win::parts(&app).unwrap_or_default();
        self.step = match guard::may_close(&parts) {
            Err(refusal) => Step::Said(format!(
                "{} was not closed, because {}.",
                plain(&app),
                refusal.reason()
            )),
            // Without a window there is nobody to ask.
            Ok(()) if headroom_win::ask_to_close(&app) == 0 => Step::MayEnd(app, self.state.free),
            Ok(()) => Step::Closing(app, Instant::now(), self.state.free),
        };
    }

    fn end(&self, app: &str) {
        let parts = headroom_win::parts(app).unwrap_or_default();
        // Asked again: what has this name now may be something else.
        if guard::may_close(&parts).is_ok() {
            for part in &parts {
                // One that ends together with another is no trouble.
                let _ = headroom_win::end_by_force(&Silent {
                    app: part.app.clone(),
                    pid: part.pid,
                    started: part.started,
                });
            }
        }
    }

    /// False if the window has done its work.
    fn press(&mut self, button: usize) -> bool {
        let face = self.face();
        let Some(word) = face.buttons.get(button).cloned() else {
            return true;
        };
        let app = match &self.step {
            Step::Choose => self.one().map(|one| one.app.clone()),
            Step::Dead(app, _)
            | Step::MayStart(app, _)
            | Step::Starting(app)
            | Step::Pausing(app, ..)
            | Step::Paused(app)
            | Step::Closing(app, ..)
            | Step::MayEnd(app, _) => Some(app.clone()),
            Step::Said(_) => None,
        };
        match (word.as_str(), app) {
            (WAIT, Some(app)) => {
                // An app that is opened goes on at once, and the one below this window would come to the front.
                headroom_win::make_small(&app);
                self.step = Step::Pausing(app, Instant::now(), false);
            }
            (GO_ON, Some(app)) => {
                (self.send)("go", &app);
                self.step = Step::Said(format!("{} goes on again.", plain(&app)));
            }
            (AGAIN, Some(app)) => match self.step {
                Step::Dead(_, dead) => self.step = Step::MayStart(app, dead),
                _ => self.start_again(&app),
            },
            (CLOSE, _) => self.close(),
            (END, Some(app)) => self.end(&app),
            (LEAVE, _) => self.step = Step::Choose,
            (NEXT, _) if matches!(self.step, Step::Dead(..)) => self.step = Step::Choose,
            (NEXT, _) => {
                self.step = Step::Choose;
                self.at = (self.at + 1) % self.list.len().max(1);
            }
            (PAGE_WORD, _) => {
                if let Some(signal) = ShowSignal::new(PAGE) {
                    signal.send();
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn face(&self) -> Face {
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect();
        let head = emergency::headline(self.one(), self.trouble);
        let text = self.state.text();
        let many = self.list.len() > 1;
        let (title, note, buttons): (String, String, Vec<String>) = match &self.step {
            Step::Dead(app, dead) => (
                dead.headline(app),
                match dead {
                    Dead::Silent => "It may still come back, for example while it saves something large.",
                    Dead::Empty => "Sometimes a window stays empty although the app runs. Then starting it again helps.",
                }
                .into(),
                words(&[AGAIN, NEXT, PAGE_WORD]),
            ),
            Step::MayStart(app, _) => (
                format!("Start {} again?", plain(app)),
                "It is asked to close first. If it does not, it is ended, and what is not saved in it is lost.".into(),
                words(&[LEAVE, AGAIN]),
            ),
            Step::Starting(app) => (
                format!("{} is being started again", plain(app)),
                "This takes some seconds.".into(),
                words(&[PAGE_WORD]),
            ),
            Step::Choose if self.one().is_none() => (
                head,
                "Headroom can look closer, for example at the internet or the drive.".into(),
                words(&[PAGE_WORD, DONE]),
            ),
            Step::Choose => (
                head,
                "Waiting keeps everything in the app as it is. Closing asks the app first, as its X does.".into(),
                if many {
                    words(&[WAIT, CLOSE, NEXT, PAGE_WORD])
                } else {
                    words(&[WAIT, CLOSE, PAGE_WORD])
                },
            ),
            Step::Pausing(app, ..) => (
                format!("{} is being paused", plain(app)),
                "This can take some seconds on a full laptop.".into(),
                words(&[PAGE_WORD]),
            ),
            Step::Paused(app) => (
                format!("{} waits now", plain(app)),
                "It uses nothing but its memory, and goes on as soon as you point at it or open it.".into(),
                if many {
                    words(&[DONE, GO_ON, NEXT, PAGE_WORD])
                } else {
                    words(&[DONE, GO_ON, PAGE_WORD])
                },
            ),
            Step::Closing(app, ..) => (
                format!("{} was asked to close", plain(app)),
                "It may ask you about work that is not saved. Look for its window.".into(),
                words(&[DONE, PAGE_WORD]),
            ),
            Step::MayEnd(app, _) => (
                format!("{} does not close by itself", plain(app)),
                "You can end it by force. What is not saved in it is lost then.".into(),
                words(&[LEAVE, END]),
            ),
            Step::Said(said) => (
                said.clone(),
                String::new(),
                if many {
                    words(&[DONE, NEXT, PAGE_WORD])
                } else {
                    words(&[DONE, PAGE_WORD])
                },
            ),
        };
        // A long answer does not fit into the large line.
        let (title, note) = match (&self.step, title.chars().count()) {
            (Step::Said(_), 45..) => ("Headroom".into(), title),
            _ => (title, note),
        };
        Face {
            title,
            text,
            note,
            buttons,
        }
    }
}

/// Asks the Headroom that runs. False if nobody is there who could take it.
fn order(word: &str, app: &str) -> bool {
    asked::send(&format!("{word}:{app}")).is_ok()
        && ShowSignal::new(asked::SIGNAL)
            .inspect(|signal| signal.send())
            .is_some()
}

/// Headroom has written down that this app stands still now.
fn waits(app: &str) -> bool {
    keeper::journal_file()
        .and_then(|file| Store::open(&file))
        .and_then(|(store, _)| store.recent())
        .is_ok_and(|list| {
            { list.iter() }.any(|c| c.how == How::Pause && c.app == app && c.state.open())
        })
}

/// The app in front, if it does not answer or shows nothing.
fn dead_in_front() -> Option<(String, Dead)> {
    let app = headroom_win::front()?;
    if guard::may_close(&headroom_win::parts(&app).ok()?).is_err() {
        return None;
    }
    if headroom_win::frozen().contains(&app) {
        return Some((app, Dead::Silent));
    }
    let points = headroom_win::front_points()?;
    emergency::one_colour(&points).then_some((app, Dead::Empty))
}

fn gone(app: &str) -> bool {
    headroom_win::running().is_ok_and(|all| !all.iter().any(|a| a == app))
}

/// The colours of Headroom, or those of the person for high contrast.
fn paint() -> Paint {
    let settings: Settings = settings::load();
    let contrast = headroom_win::contrast_colours();
    if let Some([back, text, _, accent, on_accent]) = contrast {
        return Paint {
            back,
            text,
            soft: text,
            accent,
            on_accent,
            line: text,
            dark: false,
            contrast: true,
        };
    }
    let theme = look::theme(settings.look, headroom_win::dark_apps(), false);
    look::small_paint(&settings, theme)
}

/// Makes the window and waits for the signal, on a thread of its own. Without it only the keys do nothing.
pub fn wait_for_signal() {
    let Some(signal) = ShowSignal::new(SIGNAL) else {
        return;
    };
    signal.forget();
    std::thread::spawn(move || {
        headroom_win::first_in_line();
        let mut help = Help::new(order);
        // Everything is done once now, so that nothing has to come from the drive when it counts.
        help.open();
        let _ = help.face();
        if let Some((pid, started)) = headroom_win::myself() {
            // It also works without, only slower when memory is full.
            let _ = headroom_win::shield(pid, started, KEPT);
        }
        headroom_win::small_window(
            "Headroom",
            paint,
            move |pressed| {
                match pressed {
                    Pressed::Opened => help.open(),
                    Pressed::Tick => help.tick(),
                    Pressed::Button(button) => {
                        if !help.press(button) {
                            return None;
                        }
                    }
                    Pressed::Closed => return None,
                }
                Some(help.face())
            },
            move |window| {
                std::thread::spawn(move || {
                    headroom_win::first_in_line();
                    while signal.wait() {
                        window.show();
                    }
                });
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    thread_local! {
        static SENT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn note(word: &str, app: &str) -> bool {
        SENT.with_borrow_mut(|all| all.push(format!("{word}:{app}")));
        true
    }

    fn help(free: u64) -> Help {
        let one = |app: &str, memory| One {
            app: app.into(),
            memory,
            wants: memory,
            work: 0.0,
        };
        let mut help = Help::new(note);
        help.state = State {
            size: 8 * GB,
            free,
            busy: Some(0.2),
        };
        help.sort(vec![
            one("no such notes", GB),
            one("no such browser", 2 * GB),
        ]);
        help
    }

    #[test]
    fn it_names_the_largest_and_offers_the_next() {
        let mut help = help(GB / 2);
        let face = help.face();
        assert_eq!(face.title, "No such browser wants 2.0 GB of your memory");
        assert_eq!(face.buttons, [WAIT, CLOSE, NEXT, PAGE_WORD]);
        assert!(help.press(2));
        assert!(help.face().title.starts_with("No such notes"));
        assert!(
            help.press(2) && help.at == 0,
            "after the last comes the first"
        );
        assert!(help.press(7), "a button that is not there");
        assert_eq!(help.step, Step::Choose);
    }

    #[test]
    fn nothing_is_ended_by_force_without_a_second_yes() {
        let mut help = help(GB / 2);
        assert!(help.press(1));
        // It does not run, so it cannot be closed, and that is said.
        assert!(matches!(&help.step, Step::Said(text) if text.contains("not running")));
        help.step = Step::MayEnd("no such browser".into(), GB);
        let face = help.face();
        assert_eq!(face.buttons, [LEAVE, END], "the safe one comes first");
        assert!(face.note.contains("lost"));
        assert!(help.press(0));
        assert_eq!(help.step, Step::Choose);
    }

    #[test]
    fn asking_waits_until_it_is_written_down() {
        let mut help = help(GB / 2);
        assert!(help.press(0));
        assert!(matches!(&help.step, Step::Pausing(app, _, false) if app == "no such browser"));
        help.tick();
        assert_eq!(SENT.take(), ["wait:no such browser"]);
        help.tick();
        assert!(
            matches!(help.step, Step::Pausing(_, _, true)),
            "nobody did it yet"
        );
        assert!(SENT.take().is_empty(), "asked only once");
        help.step = Step::Paused("no such browser".into());
        assert!(help.press(1));
        assert_eq!(SENT.take(), ["go:no such browser"]);
        assert!(!help.press(0), "done");
        help.step = Step::Paused("no such browser".into());
        help.tick();
        assert!(matches!(&help.step, Step::Said(text) if text.ends_with("goes on again.")));
    }

    #[test]
    fn starting_again_needs_two_clicks() {
        let mut help = help(3 * GB);
        help.step = Step::Dead("no such chat".into(), Dead::Empty);
        let face = help.face();
        assert_eq!(face.title, "No such chat shows an empty window");
        assert_eq!(face.buttons, [AGAIN, NEXT, PAGE_WORD]);
        assert!(help.press(0));
        let face = help.face();
        assert_eq!(face.buttons, [LEAVE, AGAIN], "the safe one comes first");
        assert!(face.note.contains("lost"));
        assert!(help.press(1));
        // It does not run, so nothing is done.
        assert!(matches!(&help.step, Step::Said(text) if text.contains("not running")));
        help.step = Step::Dead("no such chat".into(), Dead::Silent);
        assert!(help.press(1));
        assert_eq!(help.step, Step::Choose);
        assert_eq!(help.at, 0, "the largest app is next");
    }

    #[test]
    fn every_face_fits() {
        let mut help = help(GB / 2);
        let app = || "a program with quite a long name".to_string();
        for step in [
            Step::Choose,
            Step::Dead(app(), Dead::Silent),
            Step::MayStart(app(), Dead::Empty),
            Step::Starting(app()),
            Step::Pausing(app(), Instant::now(), true),
            Step::Paused(app()),
            Step::Closing(app(), Instant::now(), 0),
            Step::MayEnd(app(), 0),
            Step::Said(format!(
                "{} was not paused, because it runs for another user or as administrator.",
                app()
            )),
        ] {
            help.step = step;
            let face = help.face();
            assert!(face.title.chars().count() <= 60, "{}", face.title);
            assert!(face.note.chars().count() <= 160, "{}", face.note);
            assert!((1..=4).contains(&face.buttons.len()));
        }
    }
}
