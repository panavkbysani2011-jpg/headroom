//! What Headroom learns about the person while it runs: which app comes next, how long apps take to open, how much each
//! is used, and a few numbers for each day. Names of apps and counts only. It stays on this laptop.

use headroom_core::{
    growth::{Gain, Gains},
    next::Next,
    numbers::{Number, Opening, faded},
    today::{Did, KIND, Ledger},
};
use headroom_store::Store;
use std::collections::BTreeMap;

const SAVE_EVERY: u64 = 600;
/// A window this long after the start of its app was not opened by hand but had waited somewhere.
const OPENING_MOST: f64 = 90.0;
/// Nobody uses one app longer without a pause, so more was probably time away.
const STAY_MOST: u64 = 3600;
/// Seconds between two looks. After more the laptop slept.
const GAP: f64 = 120.0;
/// Percent from which a battery on the charger counts as full, and degrees from which the laptop counts as hot.
const FULL: u8 = 95;
const HOT: f64 = 80.0;

#[derive(Default)]
pub struct Diary {
    next: Next,
    openings: BTreeMap<String, Opening>,
    /// Minutes in front, fading with the weeks.
    used: BTreeMap<String, (f64, u64)>,
    front: Option<(String, u64)>,
    /// When each app was last in front, since Headroom started.
    seen: BTreeMap<String, u64>,
    saved: u64,
    /// Since the last saving: stutters, and the share of memory in use with the number of looks.
    felt: u32,
    memory: (f64, u32),
    /// Seconds in which somebody was there and stutters of that time, since the last saving.
    there: (f64, u32),
    looked: Option<f64>,
    /// Looks at which memory was short.
    short: u32,
    /// What the help gave since the last saving.
    pub gains: Gains,
    pub did: Ledger,
}

impl Diary {
    pub fn read(store: &Store) -> Self {
        let read = |kind: &str| store.numbers(kind).unwrap_or_default();
        let mut diary = Diary {
            next: Next::from_numbers(&read("next-")),
            ..Diary::default()
        };
        for n in read("open") {
            let times = n.b.parse().unwrap_or(1);
            let usual = n.value;
            diary.openings.insert(n.a, Opening { times, usual });
        }
        for n in read("used") {
            diary.used.insert(n.a, (n.value, n.at));
        }
        diary
    }

    /// An app came to the front. `age` is how many seconds ago it was started, if that says how long it took to open.
    pub fn came_forward(&mut self, app: &str, age: Option<f64>, now: u64, hour: u8) {
        if let Some((last, since)) = self.front.replace((app.into(), now)) {
            let stay = now.saturating_sub(since).min(STAY_MOST);
            let used = self.used.entry(last).or_default();
            *used = (faded(*used, now) + stay as f64 / 60.0, now);
        }
        if let Some((right, plain)) = self.next.front(app, now, hour) {
            self.gains.add(Gain::Guessed, 1.0);
            self.gains.add(Gain::Right, f64::from(u8::from(right)));
            self.gains.add(Gain::Plain, f64::from(u8::from(plain)));
        }
        let started = age.map(|age| now.saturating_sub(age.ceil() as u64));
        let first = self
            .seen
            .get(app)
            .is_none_or(|seen| started.is_some_and(|start| *seen < start));
        if let Some(age) = age.filter(|age| first && *age > 0.0 && *age < OPENING_MOST) {
            let usual = self.openings.entry(app.into()).or_default();
            *usual = usual.with(age);
        }
        self.seen.insert(app.into(), now);
    }

    /// Apps that take longest to open, with the usual seconds. Only what was seen at least three times.
    pub fn slow_openings(&self) -> Vec<(String, Opening)> {
        let known = self.openings.iter().filter(|(_, o)| o.times >= 3);
        let mut list: Vec<_> = known.map(|(app, o)| (app.clone(), *o)).collect();
        list.sort_by(|a, b| b.1.usual.total_cmp(&a.1.usual));
        list
    }

    /// Seconds this app usually takes to open.
    pub fn usual(&self, app: &str) -> Option<f64> {
        let known = self.openings.get(app).filter(|o| o.times >= 3);
        known.map(|o| o.usual)
    }

    /// How often a guess of the next app was right, and how often naming the most used ones would have been.
    pub fn record(&self, now: u64) -> Option<(f64, f64)> {
        self.next.record(now)
    }

    /// Apps that were ever used here.
    /// When an app was last in front, in seconds since 1970. Also from before Headroom started.
    pub fn last(&self, app: &str) -> Option<u64> {
        let used = self.used.get(app).map(|(_, at)| *at);
        used.max(self.seen.get(app).copied())
    }

    pub fn known(&self) -> impl Iterator<Item = String> {
        self.used.keys().cloned()
    }

    /// The apps the person will probably open next. Their memory is not taken away.
    pub fn likely(&self, now: u64, hour: u8) -> Vec<String> {
        self.next.likely(now, hour)
    }

    pub fn felt(&mut self, there: bool) {
        self.felt += 1;
        self.there.1 += u32::from(there);
    }

    /// Counts the time in which somebody was there. `time` is in seconds since the start of Headroom.
    /// Gives the seconds since the last call, or 0 if the laptop slept in between.
    pub fn there(&mut self, time: f64, there: bool) -> f64 {
        let gone = self.looked.replace(time).map_or(0.0, |t| time - t);
        // A long gap is sleep and no use.
        let gone = if (0.0..GAP).contains(&gone) {
            gone
        } else {
            0.0
        };
        if there {
            self.there.0 += gone;
        }
        gone
    }

    /// What wears a battery out: standing full on the charger, and heat. `charge` is the percent and whether it is
    /// plugged in, `heat` in degrees.
    pub fn wears(&mut self, seconds: f64, charge: Option<(u8, bool)>, heat: Option<f64>) {
        let Some((percent, plugged)) = charge.filter(|_| seconds > 0.0) else {
            return;
        };
        let when = |so: bool| if so { seconds } else { 0.0 };
        self.gains.add(Gain::Plugged, when(plugged));
        self.gains.add(Gain::Full, when(plugged && percent >= FULL));
        if let Some(heat) = heat {
            self.gains.add(Gain::Hot, when(heat >= HOT));
        }
    }

    /// Memory was so short that Windows had to take it from apps.
    pub fn short(&mut self) {
        self.short += 1;
    }

    /// What every app did since that day, such as 2026-01-31.
    pub fn did_since(&self, store: &Store, from: &str, today: &str) -> Vec<Did> {
        let saved = store.numbers(KIND).unwrap_or_default();
        self.did.sums(&saved, from, today)
    }

    pub fn look(&mut self, memory: Option<f64>) {
        if let Some(share) = memory {
            self.memory = (self.memory.0 + share, self.memory.1 + 1);
        }
    }

    /// The next saving is not put off.
    pub fn due(&mut self) {
        self.saved = 1;
    }

    /// Writes everything down now and then. At worst the last ten minutes are missing.
    /// True when it was time to.
    pub fn save(&mut self, store: &mut Store, now: u64, day: &str, free: Option<u64>) -> bool {
        if now.saturating_sub(self.saved) < SAVE_EVERY {
            return false;
        }
        let first = self.saved == 0;
        self.saved = now;
        let number = |kind: &str, a: &str, b: String, value: f64| Number {
            kind: kind.into(),
            a: a.into(),
            b,
            value,
            at: now,
        };
        // What cannot be written is tried again with the next saving, because it is all still here.
        if !first {
            let _ = store.keep_numbers("next-", &self.next.numbers());
            let open: Vec<Number> = self
                .openings
                .iter()
                .map(|(app, o)| number("open", app, o.times.to_string(), o.usual))
                .collect();
            let _ = store.keep_numbers("open", &open);
            let used: Vec<Number> = self
                .used
                .iter()
                .filter(|(_, count)| faded(**count, now) >= 0.5)
                .map(|(app, (minutes, at))| Number {
                    at: *at,
                    ..number("used", app, String::new(), *minutes)
                })
                .collect();
            let _ = store.keep_numbers("used", &used);
        }
        let mut today = Vec::new();
        if let Some(free) = free {
            today.push((number("day", "free", day.into(), free as f64), false));
        }
        if self.felt > 0 {
            let felt = f64::from(std::mem::take(&mut self.felt));
            today.push((number("day", "stutters", day.into(), felt), true));
        }
        if self.memory.1 > 0 {
            // The sum and the number of looks, so the average of the day stays right.
            let (sum, looks) = std::mem::take(&mut self.memory);
            today.push((number("day", "memory", day.into(), sum), true));
            let looks = f64::from(looks);
            today.push((number("day", "looks", day.into(), looks), true));
            let short = f64::from(std::mem::take(&mut self.short));
            today.push((number("day", "short", day.into(), short), true));
        }
        if self.there.0 > 0.0 {
            let (seconds, felt) = std::mem::take(&mut self.there);
            today.push((number("day", "used", day.into(), seconds), true));
            today.push((number("day", "felt", day.into(), f64::from(felt)), true));
        }
        let gains = self.gains.take().into_iter();
        today.extend(gains.map(|(word, value)| (number("day", word, day.into(), value), true)));
        today.extend(self.did.take(day, now).into_iter().map(|n| (n, true)));
        let _ = store.day_numbers(&today);
        !first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_start_counts_as_opening() {
        let mut diary = Diary::default();
        diary.came_forward("editor", Some(3.0), 1000, 9);
        assert_eq!(diary.openings["editor"].usual, 3.0);
        diary.came_forward("mail", Some(5000.0), 1010, 9);
        assert!(!diary.openings.contains_key("mail"), "it ran already");
        diary.came_forward("editor", Some(33.0), 1030, 9);
        assert_eq!(diary.openings["editor"].times, 1, "the same start again");
        diary.came_forward("mail", None, 1050, 9);
        diary.came_forward("editor", Some(5.0), 2000, 9);
        assert_eq!(diary.openings["editor"].times, 2);
        let minutes = diary.used["mail"].0;
        assert!((minutes - 970.0 / 60.0).abs() < 0.01, "{minutes}");
    }

    #[test]
    fn it_comes_back_after_a_restart() {
        let file = std::env::temp_dir().join(format!("headroom-diary-{}.db", std::process::id()));
        let (mut store, _) = Store::open(&file).expect("opens");
        let mut diary = Diary::default();
        diary.save(&mut store, 1000, "2026-01-05", Some(5));
        for round in 0..20 {
            for (at, app) in ["editor", "browser", "music"].iter().enumerate() {
                let now = 1000 + round * 300 + at as u64 * 100;
                diary.came_forward(app, Some(2.0), now, 9);
            }
        }
        diary.felt(true);
        diary.look(Some(0.5));
        diary.save(&mut store, 9000, "2026-01-05", Some(7));
        let back = Diary::read(&store);
        assert_eq!(back.likely(9000, 9), {
            let mut plain = diary.next.clone();
            plain = Next::from_numbers(&plain.numbers());
            plain.likely(9000, 9)
        });
        assert_eq!(back.openings, diary.openings);
        assert_eq!(back.used, diary.used);
        let day = store.numbers("day").expect("reads");
        let value = |what: &str| day.iter().find(|n| n.a == what).map(|n| n.value);
        assert_eq!((value("free"), value("stutters")), (Some(7.0), Some(1.0)));
        store.forget_learned().expect("forgets");
        assert!(Diary::read(&store).openings.is_empty());
        assert_eq!(store.numbers("day").expect("reads").len(), 5);
        drop(store);
        let _ = std::fs::remove_file(&file);
    }
}
