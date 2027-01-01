//! Why a window stopped answering, and what follows from it. Each time the overload behind it is written down, together
//! with the app that caused it. What froze something before is then eased earlier, and an app that froze while Headroom
//! held it back is not held back again. Names of apps and counts only.

use crate::{
    auto::Load,
    live::Why,
    numbers::{Number, faded},
    smooth::{Cause, Signs},
    story::Event,
};
use std::collections::BTreeMap;

/// Seconds before the window fell silent that count too. An overload comes first, the silence after it.
const BEFORE: f64 = 15.0;
/// Looks older than this are of no use. The longest freeze in the long tests was 34 seconds.
const KEPT: f64 = 120.0;
/// An overload must have been there in this share of the looks.
const SHARE: f64 = 1.0 / 3.0;
/// Two freezes within two weeks for the same reason are no chance any more. Counts fade, so a bit less than two.
const OFTEN: f64 = 1.5;
/// Once is enough: Headroom must never be the reason. Fades to less within about two weeks.
const ONCE: f64 = 0.5;
/// Days that are kept.
const DAYS: usize = 30;
const HELD: &str = "held";
const ITSELF: &str = "itself";
pub const KIND: &str = "freeze-";
const DAY_KIND: &str = "freeze-day";
const APP_KIND: &str = "freeze-app";
const BY_KIND: &str = "freeze-by";

/// What was overloaded at this moment. Looser than what makes Headroom step in, because here a window really froze.
fn pressed(signs: &Signs) -> Option<Cause> {
    let large = signs.size.map_or(1.0, |s| (12e9 / s as f64).min(1.0));
    signs.trouble(true).or_else(|| {
        // Without a single page being fetched back full memory still means that every new window has to wait.
        let full = signs.free.is_some_and(|f| f <= large * 0.10);
        full.then_some(Cause::Memory)
    })
}

/// The last looks at the laptop, for the question what was going on when something froze.
#[derive(Debug, Default)]
pub struct Recorder {
    looks: Vec<(f64, Option<Cause>)>,
    apps: Vec<(f64, Vec<Load>)>,
}

/// One freeze that is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Freeze {
    /// Empty if the whole laptop stood still.
    pub app: String,
    pub seconds: f64,
    pub cause: Option<Cause>,
    /// The app that used most of what was overloaded, if it was another one.
    pub who: Option<String>,
    /// Headroom had put it behind the others.
    pub held: bool,
    pub why: Why,
}

impl Recorder {
    pub fn look(&mut self, now: f64, signs: &Signs) {
        self.looks.retain(|(at, _)| now - at < KEPT);
        self.looks.push((now, pressed(signs)));
    }

    /// Who uses what. Costs more than a look, so it is only asked while something is silent.
    pub fn apps(&mut self, now: f64, loads: &[Load]) {
        self.apps.retain(|(at, _)| now - at < KEPT);
        self.apps.push((now, loads.to_vec()));
    }

    fn cause(&self, from: f64) -> Option<Cause> {
        let looks: Vec<_> = self.looks.iter().filter(|(at, _)| *at >= from).collect();
        let times = |cause| looks.iter().filter(|(_, c)| *c == Some(cause)).count();
        let (cause, most) = { Cause::ALL.into_iter() }
            .map(|cause| (cause, times(cause)))
            // The first of two equals wins, and memory stands first: a full memory keeps the drive busy as well.
            .rev()
            .max_by_key(|(_, times)| *times)?;
        (most > 0 && most as f64 >= looks.len() as f64 * SHARE).then_some(cause)
    }

    /// The app that took most of it. For memory one that grows counts before one that is only large.
    fn who(&self, cause: Cause, from: f64) -> Option<String> {
        let mut sums: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for load in { self.apps.iter() }
            .filter(|(at, _)| *at >= from)
            .flat_map(|(_, loads)| loads)
        {
            let sum = sums.entry(&load.app).or_default();
            match cause {
                Cause::Memory => {
                    sum.0 += if load.grows >= 5e6 { load.grows } else { 0.0 };
                    sum.1 += load.memory as f64;
                }
                Cause::Drive => sum.0 += load.traffic,
                Cause::Heat | Cause::Processor => sum.0 += load.processor,
            }
        }
        let largest = |of: fn(&(f64, f64)) -> f64| {
            { sums.iter() }
                .filter(|(_, sum)| of(sum) > 0.0)
                .max_by(|a, b| of(a.1).total_cmp(&of(b.1)))
                .map(|(app, _)| (*app).to_string())
        };
        largest(|sum| sum.0).or_else(|| largest(|sum| sum.1))
    }

    /// `since` is when it fell silent.
    pub fn judge(&self, app: &str, since: f64, now: f64, why: Why, held: bool) -> Freeze {
        let from = since - BEFORE;
        let cause = self.cause(from);
        let who = cause
            .and_then(|cause| self.who(cause, from))
            .filter(|who| who != app);
        Freeze {
            app: app.into(),
            seconds: now - since,
            cause,
            who,
            held,
            why,
        }
    }
}

impl Freeze {
    /// `plain` gives the name that people know.
    pub fn text(&self, plain: impl Fn(&str) -> String) -> String {
        let seconds = self.seconds.max(1.0);
        let mut text = if self.app.is_empty() {
            format!("Nothing moved for {seconds:.0} seconds.")
        } else {
            format!(
                "{} did not answer for {seconds:.0} seconds.",
                plain(&self.app)
            )
        };
        let mostly = self.who.as_ref().map_or(String::new(), |who| {
            format!(", mostly because of {}", plain(who))
        });
        text += &match self.cause {
            Some(Cause::Memory) => format!(" Memory was full{mostly}."),
            Some(Cause::Drive) => format!(" The drive was overloaded{mostly}."),
            Some(Cause::Heat) => {
                format!(" The processor was hot and had to slow down{mostly}.")
            }
            Some(Cause::Processor) => format!(" The processor was overloaded{mostly}."),
            None if self.app.is_empty() => String::new(),
            None => match self.why {
                Why::Works => " The laptop had room. The app was busy with its own work.".into(),
                Why::Reads => " The laptop had room. The app was busy with files or the network.".into(),
                Why::Stuck => " The laptop had room. The app did nothing and waited for something else, such as the internet or another program.".into(),
            },
        };
        if self.held {
            text +=
                " Headroom had put it behind other apps, so it leaves this app alone from now on.";
        }
        text
    }
}

/// All freezes of this laptop in numbers. Old ones slowly count less.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Freezes {
    /// App and reason: how often, and when that was counted.
    apps: BTreeMap<(String, String), (f64, u64)>,
    /// Who caused which overload.
    by: BTreeMap<(String, String), (f64, u64)>,
    /// Day ("2026-12-28") and reason. These do not fade.
    days: BTreeMap<(String, String), f64>,
}

fn more(map: &mut BTreeMap<(String, String), (f64, u64)>, a: &str, b: &str, clock: u64) {
    let count = map.entry((a.into(), b.into())).or_insert((0.0, clock));
    *count = (faded(*count, clock) + 1.0, clock);
}

impl Freezes {
    pub fn add(&mut self, one: &Freeze, clock: u64, day: &str) {
        let word = one.cause.map_or(ITSELF, Cause::word);
        more(&mut self.apps, &one.app, word, clock);
        if one.held {
            more(&mut self.apps, &one.app, HELD, clock);
        }
        if let Some((who, cause)) = one.who.as_ref().zip(one.cause) {
            more(&mut self.by, who, cause.word(), clock);
        }
        *self.days.entry((day.into(), word.into())).or_default() += 1.0;
        let days: std::collections::BTreeSet<String> =
            self.days.keys().map(|(day, _)| day.clone()).collect();
        if let Some(first) = days.iter().rev().nth(DAYS - 1) {
            self.days.retain(|(day, _), _| day >= first);
        }
    }

    /// What was written down before there was this list: the lines of the record, in any order.
    pub fn from_record(events: &[Event], day: impl Fn(u64) -> String) -> Self {
        let mut all = Freezes::default();
        let mut events: Vec<&Event> = events.iter().collect();
        events.sort_by_key(|e| e.at);
        for (i, event) in events.iter().enumerate() {
            let Some((_, rest)) = event.text.split_once(" did not answer for ") else {
                continue;
            };
            let seconds = { rest.split(' ').next() }.and_then(|s| s.parse().ok());
            // What was overloaded was not written into the same line. It stands in the lines of the minute before.
            let lately = events[..i].iter().rev();
            let cause = event.cause.or_else(|| {
                { lately.take_while(|e| event.at.saturating_sub(e.at) <= 60) }
                    .filter(|e| e.what == crate::story::What::Stutter)
                    .find_map(|e| e.cause)
            });
            let one = Freeze {
                app: event.apps.clone(),
                seconds: seconds.unwrap_or(5.0),
                cause,
                who: None,
                held: false,
                why: Why::Stuck,
            };
            all.add(&one, event.at, &day(event.at));
        }
        all
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    fn sum(&self, clock: u64, word: &str) -> f64 {
        let some = self.apps.iter().filter(|((_, w), _)| w == word);
        some.map(|(_, count)| faded(*count, clock)).sum()
    }

    /// Overloads that froze something again and again. They are eased as soon as they begin.
    pub fn wary(&self, clock: u64) -> Vec<Cause> {
        let often = |cause: &Cause| self.sum(clock, cause.word()) >= OFTEN;
        Cause::ALL.into_iter().filter(often).collect()
    }

    /// Apps that froze while Headroom held them back. They are never held back while this counts.
    pub fn alone(&self, clock: u64) -> Vec<String> {
        { self.apps.iter() }
            .filter(|((_, word), count)| word == HELD && faded(**count, clock) >= ONCE)
            .map(|((app, _), _)| app.clone())
            .collect()
    }

    /// Who caused this overload most often, with how often.
    pub fn culprit(&self, cause: Cause, clock: u64) -> Option<(String, f64)> {
        { self.by.iter() }
            .filter(|((_, word), _)| word == cause.word())
            .map(|((app, _), count)| (app.clone(), faded(*count, clock)))
            .filter(|(_, times)| *times >= OFTEN)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// How often on each of these days.
    pub fn days(&self, days: &[String]) -> Vec<usize> {
        { days.iter() }
            .map(|day| {
                let some = self.days.iter().filter(|((d, _), _)| d == day);
                some.map(|(_, n)| *n).sum::<f64>() as usize
            })
            .collect()
    }

    /// For each reason how often it was in these days. The last one is "no overload".
    pub fn reasons(&self, days: &[String]) -> Vec<(Option<Cause>, usize)> {
        let count = |word: &str| {
            let some = { self.days.iter() }.filter(|((d, w), _)| w == word && days.contains(d));
            some.map(|(_, n)| *n).sum::<f64>() as usize
        };
        let mut all: Vec<_> = { Cause::ALL.into_iter() }
            .map(|cause| (Some(cause), count(cause.word())))
            .collect();
        all.push((None, count(ITSELF)));
        all.retain(|(_, times)| *times > 0);
        all.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
        all
    }

    pub fn numbers(&self, clock: u64) -> Vec<Number> {
        let put = |kind: &str, (a, b): &(String, String), value, at| Number {
            kind: kind.into(),
            a: a.clone(),
            b: b.clone(),
            value,
            at,
        };
        let worth = |(_, count): &(_, &(f64, u64))| faded(**count, clock) >= 0.05;
        let apps = { self.apps.iter().filter(worth) }.map(|(k, c)| put(APP_KIND, k, c.0, c.1));
        let by = { self.by.iter().filter(worth) }.map(|(k, c)| put(BY_KIND, k, c.0, c.1));
        let days = { self.days.iter() }.map(|(k, n)| put(DAY_KIND, k, *n, clock));
        apps.chain(by).chain(days).collect()
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let mut freezes = Freezes::default();
        for n in all.iter().filter(|n| n.value.is_finite() && n.value > 0.0) {
            let key = (n.a.clone(), n.b.clone());
            match n.kind.as_str() {
                APP_KIND => drop(freezes.apps.insert(key, (n.value, n.at))),
                BY_KIND => drop(freezes.by.insert(key, (n.value, n.at))),
                DAY_KIND => drop(freezes.days.insert(key, n.value)),
                _ => {}
            }
        }
        freezes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story::What;

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_798_000_000;

    fn full() -> Signs {
        Signs {
            free: Some(0.06),
            fetched: Some(900.0),
            size: Some(8 << 30),
            ..Signs::default()
        }
    }

    fn load(app: &str, memory: u64, grows: f64) -> Load {
        Load {
            app: app.into(),
            memory,
            grows,
            ..Load::default()
        }
    }

    fn freeze(cause: Option<Cause>, held: bool) -> Freeze {
        Freeze {
            app: "notes".into(),
            seconds: 9.0,
            cause,
            who: Some("browser".into()),
            held,
            why: Why::Stuck,
        }
    }

    #[test]
    fn the_overload_before_it_and_who_made_it_are_named() {
        let mut recorder = Recorder::default();
        for second in 0..20 {
            // Full for ten seconds, and just as it falls silent there is room again.
            let signs = if second < 14 {
                full()
            } else {
                Signs::default()
            };
            recorder.look(f64::from(second), &signs);
        }
        let loads = [
            load("notes", 100 << 20, 0.0),
            load("large", 900 << 20, 0.0),
            load("browser", 500 << 20, 30e6),
        ];
        recorder.apps(18.0, &loads);
        let one = recorder.judge("notes", 12.0, 20.0, Why::Stuck, false);
        assert_eq!(one.cause, Some(Cause::Memory));
        assert_eq!(
            one.who.as_deref(),
            Some("browser"),
            "it grew, the large one did not"
        );
        assert_eq!(
            one.text(|app| app.to_uppercase()),
            "NOTES did not answer for 8 seconds. Memory was full, mostly because of BROWSER."
        );
        // It filled the memory itself, so nobody else is blamed.
        let own = recorder.judge("browser", 12.0, 20.0, Why::Works, false);
        assert_eq!((own.cause, own.who), (Some(Cause::Memory), None));
    }

    #[test]
    fn with_room_it_is_the_app_itself() {
        let mut recorder = Recorder::default();
        for second in 0..30 {
            // One short moment of pressure proves nothing.
            let signs = if second == 20 {
                full()
            } else {
                Signs::default()
            };
            recorder.look(f64::from(second), &signs);
        }
        let one = recorder.judge("notes", 22.0, 30.0, Why::Stuck, false);
        assert_eq!((one.cause, &one.who), (None, &None));
        assert!(one.text(str::to_string).contains("The laptop had room."));
        let nothing = Recorder::default().judge("notes", 0.0, 5.0, Why::Works, false);
        assert_eq!(nothing.cause, None);
    }

    #[test]
    fn what_happens_twice_makes_it_careful_and_that_fades() {
        let mut all = Freezes::default();
        all.add(&freeze(Some(Cause::Memory), false), NOW, "2026-12-27");
        assert!(all.wary(NOW).is_empty(), "once is chance");
        all.add(&freeze(Some(Cause::Memory), false), NOW + DAY, "2026-12-28");
        assert_eq!(all.wary(NOW + DAY), [Cause::Memory]);
        assert_eq!(
            all.culprit(Cause::Memory, NOW + DAY)
                .map(|c| c.0)
                .as_deref(),
            Some("browser")
        );
        assert!(all.wary(NOW + 30 * DAY).is_empty());
        let days = ["2026-12-27".to_string(), "2026-12-28".into()];
        assert_eq!(all.days(&days), [1, 1]);
        assert_eq!(all.reasons(&days), [(Some(Cause::Memory), 2)]);
    }

    #[test]
    fn an_app_that_froze_while_it_was_held_back_is_left_alone() {
        let mut all = Freezes::default();
        all.add(&freeze(Some(Cause::Memory), false), NOW, "2026-12-27");
        assert!(all.alone(NOW).is_empty());
        all.add(&freeze(Some(Cause::Memory), true), NOW, "2026-12-27");
        assert_eq!(all.alone(NOW + 7 * DAY), ["notes"]);
        assert!(all.alone(NOW + 30 * DAY).is_empty());
        assert!(
            freeze(None, true)
                .text(str::to_string)
                .contains("leaves this app alone")
        );
        // The same after a new start.
        let again = Freezes::from_numbers(&all.numbers(NOW));
        assert_eq!(again, all);
    }

    #[test]
    fn it_learns_from_what_was_written_down_before() {
        let event = |at, cause, text: &str| Event {
            at,
            what: What::Stutter,
            cause,
            apps: "notes".into(),
            times: None,
            expected: None,
            text: text.into(),
        };
        let silent = "notes did not answer for 9 seconds. It did nothing and waited for something.";
        // As the record gives them: the newest first.
        let events = [
            event(NOW + 5_000, None, silent),
            event(NOW + 30, None, silent),
            event(NOW, Some(Cause::Memory), "Stood still for 400 ms."),
        ];
        let all = Freezes::from_record(&events, |_| "2026-12-27".into());
        let days = ["2026-12-27".to_string()];
        assert_eq!(all.reasons(&days), [(Some(Cause::Memory), 1), (None, 1)]);
        assert!(Freezes::from_record(&[], |_| String::new()).is_empty());
    }

    #[test]
    fn old_days_go() {
        let mut all = Freezes::default();
        for day in 1..=28 {
            for month in 10..=11 {
                all.add(&freeze(None, false), NOW, &format!("2026-{month}-{day:02}"));
            }
        }
        assert_eq!(all.days.len(), DAYS);
    }
}
