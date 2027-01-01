//! Which closed app will be opened soon, so that it can be open before the person asks for it. Two habits count: what is
//! usually opened at this time of the day, and what usually follows after another app was opened. Each app proves itself:
//! one that was made ready and not used is made ready less easily.

use crate::numbers::{Number, faded};
use std::collections::{BTreeMap, BTreeSet};

/// Seconds after an app was opened in which another one counts as following it.
pub const FOLLOWS: u64 = 600;
/// From this chance on the app is opened small, and from the lower one its files are read into memory.
pub const OPEN: f64 = 0.6;
pub const WARM: f64 = 0.3;
/// Stands in the place of an hour for the first minutes after signing in, whenever that is.
pub const ARRIVAL: u8 = 24;
/// Seconds after signing in that count as arriving.
pub const ARRIVES: f64 = 900.0;
/// A habit is not a habit before it was seen this often.
const LEAST: f64 = 1.9;
/// An app that is made ready and not used within this time was a wrong guess, and is closed again.
pub const WAITS: u64 = 45 * 60;
const KEPT: usize = 300;
/// How much the newest day counts for the usual order of the apps.
const NEW: f64 = 0.3;
const DAY: u64 = 86_400;

type Count = (f64, u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub app: String,
    pub chance: f64,
    /// The app it follows. None if it is the time of the day.
    pub after: Option<String>,
    /// It is the habit of the first minutes after signing in.
    pub arriving: bool,
    /// Seconds from the first use of the laptop in this hour until this app is usually opened.
    pub after_start: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Before {
    /// Days on which the laptop was used in this hour, and on which this app was opened in it.
    hours: BTreeMap<u8, Count>,
    opened: BTreeMap<(u8, String), Count>,
    /// Seconds from that first use until the app was opened, and when that was seen last. New days weigh more.
    after_start: BTreeMap<(u8, String), Count>,
    /// How often an app was opened, and how often another one followed.
    began: BTreeMap<String, Count>,
    follows: BTreeMap<(String, String), Count>,
    /// Made ready: how often it was then used, and how often not.
    right: BTreeMap<String, Count>,
    wrong: BTreeMap<String, Count>,
    /// Apps that jumped in front although they were asked to open small.
    loud: BTreeSet<String>,
    /// Openings of the last minutes, and which of those pairs were counted.
    lately: Vec<(String, u64)>,
    /// Seconds of waiting that were spared.
    pub spared: f64,
}

fn add(count: &mut Count, now: u64) {
    *count = (faded(*count, now) + 1.0, now);
}

fn today(count: Count, now: u64) -> bool {
    count.0 > 0.0 && now.saturating_sub(count.1) < DAY / 2
}

/// Counts at most once a day.
fn add_daily(count: &mut Count, now: u64) {
    if !today(*count, now) {
        add(count, now);
    }
}

/// Sure ones first, in the order in which the person opens them: what is wanted first has to be ready first. In the
/// first long test the surest one came first instead, and the first app of a session was then often too late.
fn in_order(list: &mut [Guess]) {
    list.sort_by(|a, b| {
        let sure = |g: &Guess| g.chance >= OPEN;
        let late = |g: &Guess| g.after_start.filter(|_| sure(g)).unwrap_or(f64::MAX);
        (sure(b).cmp(&sure(a)))
            .then(late(a).total_cmp(&late(b)))
            .then(b.chance.total_cmp(&a.chance))
    });
}

fn trim<K: Ord + Clone>(map: &mut BTreeMap<K, Count>, now: u64) {
    while map.len() > KEPT {
        let weakest = { map.iter() }
            .min_by(|a, b| faded(*a.1, now).total_cmp(&faded(*b.1, now)))
            .map(|(key, _)| key.clone());
        let Some(key) = weakest else { return };
        map.remove(&key);
    }
}

impl Before {
    /// The person uses the laptop at this hour.
    pub fn used(&mut self, now: u64, hour: u8) {
        add_daily(self.hours.entry(hour).or_default(), now);
    }

    /// The person opened an app that was closed.
    pub fn opened(&mut self, app: &str, now: u64, hour: u8, arriving: bool) {
        for hour in std::iter::once(hour).chain(arriving.then_some(ARRIVAL)) {
            self.used(now, hour);
            let count = self.opened.entry((hour, app.into())).or_default();
            if !today(*count, now) {
                add(count, now);
                let begun = self.hours.get(&hour).map_or(now, |c| c.1);
                let waited = now.saturating_sub(begun) as f64;
                let usual = self.after_start.entry((hour, app.into()));
                let usual = usual.or_insert((waited, now));
                *usual = (usual.0 + (waited - usual.0) * NEW, now);
            }
        }
        self.lately
            .retain(|(_, at)| now.saturating_sub(*at) <= FOLLOWS);
        // Closed and opened again within minutes says nothing about habits.
        if self.lately.iter().any(|(before, _)| before == app) {
            return;
        }
        for (before, _) in &self.lately {
            let pair = (before.clone(), app.to_string());
            add(self.follows.entry(pair).or_default(), now);
        }
        self.lately.push((app.into(), now));
        add(self.began.entry(app.into()).or_default(), now);
        trim(&mut self.opened, now);
        self.after_start
            .retain(|key, _| self.opened.contains_key(key));
        trim(&mut self.follows, now);
        trim(&mut self.began, now);
    }

    /// What became of an app that was made ready.
    pub fn judge(&mut self, app: &str, used: bool, now: u64) {
        let map = if used {
            &mut self.right
        } else {
            &mut self.wrong
        };
        add(map.entry(app.into()).or_default(), now);
    }

    /// It was open when the person wanted it, and opening it usually takes this long.
    pub fn spared(&mut self, seconds: f64) {
        self.spared += seconds;
    }

    /// It does not open quietly, so only its files are read in advance from now on.
    pub fn is_loud(&mut self, app: &str) {
        self.loud.insert(app.into());
    }

    pub fn may_open(&self, app: &str) -> bool {
        !self.loud.contains(app)
    }

    /// How far wrong guesses pull the chance of this app down.
    fn trust(&self, app: &str, now: u64) -> f64 {
        let count = |map: &BTreeMap<String, Count>| map.get(app).map_or(0.0, |c| faded(*c, now));
        let (right, wrong) = (count(&self.right), count(&self.wrong));
        // Two right ones are given in advance, so one wrong guess does not end it.
        ((right + 2.0) / (right + wrong + 2.0)).sqrt()
    }

    /// Apps that will probably be opened soon, in the order in which they should be made ready.
    pub fn guesses(&self, now: u64, hour: u8, arriving: bool) -> Vec<Guess> {
        let mut list = self.at(now, hour);
        if arriving {
            for guess in self.at(now, ARRIVAL) {
                match list.iter_mut().find(|g| g.app == guess.app) {
                    Some(old) if old.chance < guess.chance => *old = guess,
                    Some(_) => {}
                    None => list.push(guess),
                }
            }
            in_order(&mut list);
        }
        list
    }

    fn at(&self, now: u64, hour: u8) -> Vec<Guess> {
        let mut best: BTreeMap<&str, Guess> = BTreeMap::new();
        let mut hold = |app: &str, seen: f64, of: f64, after: Option<&str>, key| {
            if seen < LEAST {
                return;
            }
            let chance = (seen / (of + 0.5)).min(1.0) * self.trust(app, now);
            if best.get(key).is_none_or(|g: &Guess| g.chance < chance) {
                let after = after.map(String::from);
                let app = app.to_string();
                best.insert(
                    key,
                    Guess {
                        app,
                        chance,
                        after,
                        arriving: hour == ARRIVAL,
                        after_start: self.after_start.get(&(hour, key.to_string())).map(|c| c.0),
                    },
                );
            }
        };
        let days = self.hours.get(&hour).map_or(0.0, |c| faded(*c, now));
        for ((at, app), count) in &self.opened {
            // Opened already in this hour of today: that habit is over.
            if *at == hour && now.saturating_sub(count.1) >= DAY / 2 {
                hold(app, faded(*count, now), days, None, app);
            }
        }
        for (last, at) in &self.lately {
            if now.saturating_sub(*at) > FOLLOWS {
                continue;
            }
            let all = self.began.get(last).map_or(0.0, |c| faded(*c, now));
            for ((before, app), count) in &self.follows {
                let done = self.lately.iter().any(|(one, _)| one == app);
                if before == last && !done {
                    // The one that was just opened is counted already, but what follows it is not known yet.
                    hold(
                        app,
                        faded(*count, now),
                        (all - 1.0).max(0.0),
                        Some(last),
                        app,
                    );
                }
            }
        }
        let mut list: Vec<Guess> = best.into_values().filter(|g| g.chance >= WARM).collect();
        in_order(&mut list);
        list
    }

    /// Apps made ready in all: used and not used.
    pub fn record(&self, now: u64) -> (f64, f64) {
        let sum = |map: &BTreeMap<String, Count>| map.values().map(|c| faded(*c, now)).sum();
        (sum(&self.right), sum(&self.wrong))
    }

    pub fn numbers(&self) -> Vec<Number> {
        let number = |kind: &str, a: &str, b: String, count: Count| Number {
            kind: format!("before-{kind}"),
            a: a.into(),
            b,
            value: count.0,
            at: count.1,
        };
        let none = String::new;
        let mut all = Vec::new();
        for (hour, c) in &self.hours {
            all.push(number("hour", &hour.to_string(), none(), *c));
        }
        for ((hour, app), c) in &self.opened {
            all.push(number("opened", app, hour.to_string(), *c));
        }
        for ((hour, app), c) in &self.after_start {
            all.push(number("after-start", app, hour.to_string(), *c));
        }
        for ((before, app), c) in &self.follows {
            all.push(number("follows", before, app.clone(), *c));
        }
        for (kind, map) in [
            ("began", &self.began),
            ("right", &self.right),
            ("wrong", &self.wrong),
        ] {
            all.extend(map.iter().map(|(app, c)| number(kind, app, none(), *c)));
        }
        all.push(number("spared", "", none(), (self.spared, 0)));
        all.extend(
            self.loud
                .iter()
                .map(|a| number("loud", a, none(), (1.0, 0))),
        );
        all
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let mut this = Before::default();
        for n in all {
            let count = (n.value, n.at);
            let hour = |text: &str| text.parse().ok().filter(|h: &u8| *h <= ARRIVAL);
            match n.kind.strip_prefix("before-") {
                Some("hour") => {
                    if let Some(hour) = hour(&n.a) {
                        this.hours.insert(hour, count);
                    }
                }
                Some("opened") => {
                    if let Some(hour) = hour(&n.b) {
                        this.opened.insert((hour, n.a.clone()), count);
                    }
                }
                Some("after-start") => {
                    if let Some(hour) = hour(&n.b) {
                        this.after_start.insert((hour, n.a.clone()), count);
                    }
                }
                Some("follows") => {
                    this.follows.insert((n.a.clone(), n.b.clone()), count);
                }
                Some("began") => {
                    this.began.insert(n.a.clone(), count);
                }
                Some("right") => {
                    this.right.insert(n.a.clone(), count);
                }
                Some("wrong") => {
                    this.wrong.insert(n.a.clone(), count);
                }
                Some("spared") => this.spared = n.value,
                Some("loud") => {
                    this.loud.insert(n.a.clone());
                }
                _ => {}
            }
        }
        this
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_habit_of_the_hour_is_known_after_some_days() {
        let mut before = Before::default();
        for day in 0..5 {
            before.opened("mail", day * DAY, 9, false);
            before.used(day * DAY, 15);
        }
        let guesses = before.guesses(5 * DAY, 9, false);
        assert_eq!(guesses[0].app, "mail");
        assert!(guesses[0].chance >= OPEN, "{guesses:?}");
        assert!(
            before.guesses(5 * DAY, 15, false).is_empty(),
            "not at that time"
        );
        before.opened("mail", 5 * DAY, 9, false);
        assert!(
            before.guesses(5 * DAY + 60, 9, false).is_empty(),
            "today it is open already"
        );
    }

    #[test]
    fn what_is_opened_after_signing_in_does_not_need_an_hour() {
        let mut before = Before::default();
        for day in 0..5u64 {
            before.used(day * DAY, ARRIVAL);
            before.opened("mail", day * DAY, 7 + 2 * day as u8, true);
        }
        assert!(before.guesses(5 * DAY, 20, false).is_empty());
        assert_eq!(before.guesses(5 * DAY, 20, true)[0].app, "mail");
    }

    #[test]
    fn what_is_opened_first_is_made_ready_first() {
        let mut before = Before::default();
        for day in 0..12 {
            let now = day * DAY;
            before.used(now, 8);
            // Mail comes first, but is left out now and then, so the others are surer.
            if day % 5 != 4 {
                before.opened("mail", now + 26, 8, false);
            }
            before.opened("browser", now + 50, 8, false);
            before.opened("notes", now + 75, 8, false);
        }
        let names = |before: &Before| -> Vec<String> {
            let list = before.guesses(12 * DAY, 8, false);
            assert!(list.iter().all(|g| g.chance >= OPEN), "{list:?}");
            list.into_iter().map(|g| g.app).collect()
        };
        assert_eq!(names(&before), ["mail", "browser", "notes"]);
        let again = Before::from_numbers(&before.numbers());
        assert_eq!(names(&again), ["mail", "browser", "notes"]);
    }

    #[test]
    fn once_is_no_habit() {
        let mut before = Before::default();
        before.opened("game", 0, 20, false);
        assert!(before.guesses(DAY, 20, false).is_empty());
    }

    #[test]
    fn what_follows_another_app_is_made_ready_when_that_one_opens() {
        let mut before = Before::default();
        for day in 0..4 {
            let hour = 8 + 3 * day as u8;
            before.opened("editor", day * DAY, hour, false);
            before.opened("browser", day * DAY + 40, hour, false);
        }
        let now = 5 * DAY;
        before.opened("editor", now, 23, false);
        let guess = &before.guesses(now + 5, 23, false)[0];
        assert_eq!(
            (guess.app.as_str(), guess.after.as_deref()),
            ("browser", Some("editor"))
        );
        assert!(guess.chance >= OPEN);
        before.opened("browser", now + 30, 23, false);
        assert!(before.guesses(now + 40, 23, false).is_empty());
    }

    #[test]
    fn wrong_guesses_end_it_and_right_ones_keep_it() {
        let mut before = Before::default();
        for day in 0..6 {
            before.opened("mail", day * DAY, 9, false);
        }
        let now = 6 * DAY;
        let good = before.guesses(now, 9, false)[0].chance;
        for _ in 0..4 {
            before.judge("mail", false, now);
        }
        let bad = before.guesses(now, 9, false)[0].chance;
        assert!(good >= OPEN && bad < OPEN, "{good} {bad}");
        for _ in 0..6 {
            before.judge("mail", true, now);
        }
        assert!(before.guesses(now, 9, false)[0].chance > bad);
        let (right, wrong) = before.record(now);
        assert_eq!((right.round(), wrong.round()), (6.0, 4.0));
    }

    #[test]
    fn it_is_the_same_after_a_restart() {
        let mut before = Before::default();
        before.opened("a", 0, 9, false);
        before.opened("b", 10, 9, false);
        before.judge("a", true, 20);
        before.judge("b", false, 20);
        before.is_loud("b");
        before.spared(2.5);
        let mut again = Before::from_numbers(&before.numbers());
        assert!(!again.may_open("b") && again.may_open("a"));
        again.lately = before.lately.clone();
        assert_eq!(again, before);
    }
}
