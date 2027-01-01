//! Opens an app before the person asks for it. The habits say what comes; this decides whether now is a good moment, and
//! whether the guess was right. An app that was not used in the end is closed again.

use headroom_core::{
    before::{Before, Guess, OPEN, WAITS},
    numbers::Number,
};
use std::collections::BTreeMap;

/// Seconds between two looks, and after an app was opened before the next one. By then it has its window and most of
/// its memory. It was 90 once, and in a long test the second and third app of a session then always came too late.
const EVERY: f64 = 5.0;
const APART: f64 = 12.0;
/// Seconds without a key or the mouse. An app that opens then cannot get in the way of a word.
const HANDS_OFF: u64 = 4;
/// Seconds in which an app that was opened small may still jump to the front by itself.
const JUMPS: f64 = 25.0;
const MOST: usize = 3;
/// Seconds after which the files of an app that were read once are read again.
const WARM_AGAIN: f64 = 3600.0;
const PLACE: &str = "place";

/// An app that is open now and could be opened again by this program.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub app: String,
    pub place: String,
    pub memory: u64,
}

/// What the laptop is like now.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    /// Seconds since this program started, since 1970, and the hour of the day.
    pub time: f64,
    pub now: u64,
    pub hour: u8,
    /// Not long after signing in.
    pub arriving: bool,
    /// Seconds since the last key or movement of the mouse.
    pub still: u64,
    /// Nothing is under pressure, nothing fills the screen, and there is power to spare.
    pub good: bool,
    /// Bytes that may be used without memory getting tight.
    pub room: u64,
    /// So little memory is left that Windows starts to take from apps in use.
    pub short: bool,
    pub running: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The app, its place and why.
    Open(String, String, String),
    Warm(String, String),
    Close(String),
    /// It would not fit into memory now.
    Room(String),
}

#[derive(Clone, Debug, PartialEq)]
struct One {
    app: String,
    at: f64,
    /// The same on the clock of the habits.
    day: u64,
}

#[derive(Default)]
pub struct Ready {
    pub habits: Before,
    places: BTreeMap<String, Place>,
    /// Opened in advance and not used yet.
    open: Vec<One>,
    warmed: BTreeMap<String, f64>,
    /// The app for which room was asked last.
    room_for: String,
    looked: f64,
    acted: Option<f64>,
}

impl Ready {
    pub fn from_numbers(habits: &[Number], places: &[Number]) -> Self {
        let place = |n: &Number| Place {
            app: n.a.clone(),
            place: n.b.clone(),
            memory: n.value as u64,
        };
        Ready {
            habits: Before::from_numbers(habits),
            places: { places.iter() }.map(|n| (n.a.clone(), place(n))).collect(),
            ..Ready::default()
        }
    }

    pub fn places(&self, now: u64) -> Vec<Number> {
        let number = |p: &Place| Number {
            kind: PLACE.into(),
            a: p.app.clone(),
            b: p.place.clone(),
            value: p.memory as f64,
            at: now,
        };
        self.places.values().map(number).collect()
    }

    pub fn know(&mut self, open: Vec<Place>) {
        for mut one in open {
            // Windows takes memory from an app that rests, so a small number now does not mean that it needs little.
            if let Some(old) = self.places.get(&one.app) {
                one.memory = one.memory.max(old.memory - old.memory / 20);
            }
            self.places.insert(one.app.clone(), one);
        }
    }

    /// Enough time has passed since the last look.
    pub fn due(&self, time: f64) -> bool {
        time - self.looked >= EVERY
    }

    pub fn knows(&self, app: &str) -> bool {
        self.places.contains_key(app)
    }

    /// The names of the apps that are open and wait for the person.
    pub fn waiting(&self) -> Vec<String> {
        self.open.iter().map(|one| one.app.clone()).collect()
    }

    /// An app came to the front. True if it did so by itself and has to go back into the taskbar.
    pub fn came(&mut self, app: &str, moment: &Moment) -> bool {
        let (time, now) = (moment.time, moment.now);
        let Some(at) = self.open.iter().position(|one| one.app == app) else {
            return false;
        };
        let since = time - self.open[at].at;
        // No key and no click since it was opened, so nobody asked for it.
        if since < JUMPS && moment.still as f64 >= since.floor() {
            self.habits.is_loud(app);
            return true;
        }
        self.open.remove(at);
        self.habits.judge(app, true, now);
        self.habits.opened(app, now, moment.hour, moment.arriving);
        false
    }

    /// What will probably be opened soon and is not open yet.
    pub fn expects(&self, moment: &Moment) -> Vec<Guess> {
        let mut list = self
            .habits
            .guesses(moment.now, moment.hour, moment.arriving);
        list.retain(|g| !moment.running.contains(&g.app) && self.places.contains_key(&g.app));
        list
    }

    pub fn look(&mut self, moment: &Moment) -> Option<Act> {
        if !self.due(moment.time) {
            return None;
        }
        self.looked = moment.time;
        // The person closed it, or it never opened.
        self.open
            .retain(|one| moment.time - one.at < JUMPS || moment.running.contains(&one.app));
        let over = |one: &One| moment.now.saturating_sub(one.day) >= WAITS;
        if let Some(at) = self.open.iter().position(over) {
            let one = self.open.remove(at);
            self.habits.judge(&one.app, false, moment.now);
            return Some(Act::Close(one.app));
        }
        // It was opened with memory that nobody needed. Now somebody does, and that says nothing about the guess.
        if moment.short {
            return self.open.pop().map(|one| Act::Close(one.app));
        }
        let early = self.acted.is_some_and(|t| moment.time - t < APART);
        if early || !moment.good || moment.still < HANDS_OFF {
            return None;
        }
        for guess in self.expects(moment) {
            let Some(place) = self.places.get(&guess.app) else {
                continue;
            };
            let fits = place.memory < moment.room && self.open.len() < MOST;
            if guess.chance >= OPEN && fits && self.habits.may_open(&guess.app) {
                self.acted = Some(moment.time);
                self.open.push(One {
                    app: guess.app.clone(),
                    at: moment.time,
                    day: moment.now,
                });
                let why = reason(&guess, moment.hour);
                return Some(Act::Open(guess.app, place.place.clone(), why));
            }
            if guess.chance >= OPEN && place.memory >= moment.room && self.room_for != guess.app {
                self.room_for.clone_from(&guess.app);
                return Some(Act::Room(guess.app));
            }
            let again = |t: &f64| moment.time - t >= WARM_AGAIN;
            // Apps from the Store have an address and no file that may be read.
            if place.place.contains('\\') && self.warmed.get(&guess.app).is_none_or(again) {
                self.warmed.insert(guess.app.clone(), moment.time);
                return Some(Act::Warm(guess.app, place.place.clone()));
            }
        }
        None
    }
}

/// "You usually open it around 9:00."
pub fn reason(guess: &Guess, hour: u8) -> String {
    match &guess.after {
        Some(app) => format!(
            "You usually open it after {}.",
            headroom_core::diagnose::plain(app)
        ),
        None if guess.arriving => "You usually open it after signing in.".into(),
        None => format!("You usually open it around {hour}:00."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    /// Mail is opened every morning at nine.
    fn morning() -> (Ready, Moment) {
        let mut ready = Ready::default();
        for day in 0..6 {
            ready.habits.opened("mail", day * DAY, 9, false);
        }
        ready.know(vec![Place {
            app: "mail".into(),
            place: r"C:\Mail\mail.exe".into(),
            memory: 300 << 20,
        }]);
        let moment = Moment {
            time: 1000.0,
            now: 6 * DAY,
            hour: 9,
            arriving: false,
            still: 10,
            good: true,
            room: 1 << 30,
            short: false,
            running: vec!["editor".into()],
        };
        (ready, moment)
    }

    #[test]
    fn it_opens_the_app_of_the_hour_once() {
        let (mut ready, mut moment) = morning();
        let act = ready.look(&moment);
        let Some(Act::Open(app, place, why)) = act else {
            panic!("{act:?}");
        };
        assert_eq!(
            (app.as_str(), place.as_str()),
            ("mail", r"C:\Mail\mail.exe")
        );
        assert_eq!(why, "You usually open it around 9:00.");
        moment.running.push("mail".into());
        for _ in 0..100 {
            moment.time += 10.0;
            assert_eq!(ready.look(&moment), None);
        }
        assert_eq!(ready.waiting(), ["mail"]);
    }

    #[test]
    fn the_whole_habit_is_opened_one_after_the_other() {
        let (mut ready, mut moment) = morning();
        for day in 0..6 {
            for app in ["browser", "notes", "music"] {
                ready.habits.opened(app, day * DAY, 9, false);
            }
        }
        for app in ["browser", "notes", "music"] {
            ready.know(vec![Place {
                app: app.into(),
                place: format!(r"C:\{app}\{app}.exe"),
                memory: 200 << 20,
            }]);
        }
        let mut opened = Vec::new();
        for _ in 0..12 {
            if let Some(Act::Open(app, ..)) = ready.look(&moment) {
                opened.push((moment.time, app.clone()));
                moment.running.push(app);
            }
            moment.time += 5.0;
        }
        assert_eq!(opened.len(), MOST, "{opened:?}");
        assert!(opened.windows(2).all(|w| w[1].0 - w[0].0 >= APART));
    }

    #[test]
    fn a_resting_app_is_not_taken_for_a_small_one() {
        let (mut ready, _) = morning();
        let now = |memory| Place {
            app: "mail".into(),
            place: r"C:\Mail\mail.exe".into(),
            memory,
        };
        ready.know(vec![now(1 << 20)]);
        assert_eq!(ready.places["mail"].memory, 285 << 20);
        ready.know(vec![now(900 << 20)]);
        assert_eq!(ready.places["mail"].memory, 900 << 20);
        for _ in 0..200 {
            ready.know(vec![now(10 << 20)]);
        }
        assert!(ready.places["mail"].memory < 30 << 20, "it did get smaller");
    }

    #[test]
    fn never_while_typing_or_busy_or_short_of_memory() {
        for change in [
            (|m: &mut Moment| m.still = 1) as fn(&mut Moment),
            |m| m.good = false,
            |m| m.short = true,
            |m| m.running.push("mail".into()),
            |m| m.hour = 15,
        ] {
            let (mut ready, mut moment) = morning();
            change(&mut moment);
            assert_eq!(ready.look(&moment), None);
        }
        // It does not fit. Room is made, and its files are read in advance.
        let (mut ready, mut moment) = morning();
        moment.room = 100 << 20;
        assert_eq!(ready.look(&moment), Some(Act::Room("mail".into())));
        moment.time += 10.0;
        assert!(matches!(ready.look(&moment), Some(Act::Warm(..))));
    }

    #[test]
    fn a_right_guess_counts_and_a_wrong_one_is_closed() {
        let (mut ready, mut moment) = morning();
        ready.look(&moment);
        let later = Moment {
            time: 1300.0,
            now: moment.now + 300,
            still: 0,
            ..moment.clone()
        };
        assert!(!ready.came("mail", &later));
        assert!(ready.waiting().is_empty());
        assert_eq!(ready.habits.record(moment.now + 300).0.round(), 1.0);

        let (mut ready, _) = morning();
        ready.look(&moment);
        moment.running.push("mail".into());
        moment.time += WAITS as f64 + 1.0;
        moment.now += WAITS + 1;
        assert_eq!(ready.look(&moment), Some(Act::Close("mail".into())));
        assert_eq!(ready.habits.record(moment.now).1.round(), 1.0);
    }

    #[test]
    fn memory_goes_first() {
        let (mut ready, mut moment) = morning();
        ready.look(&moment);
        moment.running.push("mail".into());
        (moment.time, moment.room) = (1100.0, 0);
        assert_eq!(ready.look(&moment), None, "there is still enough");
        (moment.time, moment.short) = (1200.0, true);
        assert_eq!(ready.look(&moment), Some(Act::Close("mail".into())));
        assert_eq!(ready.habits.record(moment.now), (0.0, 0.0));
    }

    #[test]
    fn an_app_that_jumps_in_front_is_not_opened_again() {
        let (mut ready, mut moment) = morning();
        ready.look(&moment);
        let came = |time, still| Moment {
            time,
            still,
            ..Moment::default()
        };
        assert!(ready.came("mail", &came(1003.0, 13)), "by itself");
        assert_eq!(ready.waiting(), ["mail"], "still ready");
        assert!(
            !ready.came("mail", &came(1060.0, 0)),
            "the person clicked it"
        );
        moment.now += DAY;
        moment.time += 5000.0;
        assert!(matches!(ready.look(&moment), Some(Act::Warm(..))));
    }
}
