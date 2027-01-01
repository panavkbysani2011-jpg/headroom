//! Which app is opened next. Four simple ways of guessing are asked at once, and each is trusted as much as it was right
//! on this laptop. So it fits people who always do the same, and people who jump around, without knowing who they are.

use crate::numbers::{Number, faded};
use std::collections::{BTreeMap, VecDeque};

/// An app in front for less than this was only passed on the way to another one.
const PASSED_BY: u64 = 2;
const APPS_KEPT: usize = 60;
const PAIRS_KEPT: usize = 400;
/// So many apps are treated as likely.
pub const GUESSES: usize = 4;
/// A little trust goes back to every way after each guess, so one that was wrong for weeks can still come back.
const SHARED: f64 = 0.02;
/// Seconds ahead for which it says how likely somebody comes back to an app.
const AHEAD: u64 = 600;
/// An app that is needed less likely than this may give its memory. On 2,432 real switches between apps, 4 of 100 of these
/// were needed within ten minutes, also when it began without knowing anything. Of those that had only rested for five
/// minutes it were 12 of 100. `examples/needs.rs` counts it.
pub const HARDLY: f64 = 0.15;
/// A lesson at most this often, and how much each one counts.
const LESSON_EVERY: u64 = 120;
const RATE: f64 = 0.01;
/// What each fact weighs before this laptop has taught anything: always, time away, how often it is used, and how often
/// it comes after the app in front.
const START: Facts = [-1.0, -0.4, 0.9, 0.4];
type Facts = [f64; 4];
/// Time away always counts at least this much against an app. Whoever comes back in the morning goes to the usual apps at
/// once, and from that alone it would learn that a long rest makes an app needed.
const AWAY_COUNTS: f64 = -0.1;

/// Belongs to Windows and is only the way to another app. The desktop and the taskbar are Explorer, and on a real laptop
/// that was every second switch: the guesses said little more than "Explorer comes next", which helps nobody.
pub const PASSING: [&str; 8] = [
    "explorer",
    "searchhost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "lockapp",
    "consent",
    "applicationframehost",
];

/// A count that fades with the days, and when it was last changed.
type Count = (f64, u64);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Next {
    often: BTreeMap<String, Count>,
    /// What came after what.
    after: BTreeMap<(String, String), Count>,
    /// In which hour of the day.
    hours: BTreeMap<(u8, String), Count>,
    /// How much each way of guessing is trusted: often, just before, after this app, at this hour.
    trust: Option<[f64; 4]>,
    /// The app in front, since when, and the hour then.
    front: Option<(String, u64, u8)>,
    /// How often one of the guesses was right, the same for simply naming the apps used most, and how often it guessed.
    right: Count,
    plain: Count,
    guessed: Count,
    /// When each app was left.
    left: BTreeMap<String, u64>,
    weights: Option<Facts>,
    /// Apps of which it is not known yet whether somebody comes back: since when, what was known then, and whether
    /// somebody was there.
    open: VecDeque<(String, u64, Facts, bool)>,
}

fn chance(weights: &Facts, facts: &Facts) -> f64 {
    let sum: f64 = weights.iter().zip(facts).map(|(w, f)| w * f).sum();
    1.0 / (1.0 + (-sum.clamp(-20.0, 20.0)).exp())
}

fn add(count: &mut Count, now: u64) {
    *count = (faded(*count, now) + 1.0, now);
}

fn trim<K: Ord + Clone>(map: &mut BTreeMap<K, Count>, most: usize, now: u64) {
    while map.len() > most {
        let weakest = map
            .iter()
            .min_by(|a, b| faded(*a.1, now).total_cmp(&faded(*b.1, now)))
            .map(|(key, _)| key.clone());
        let Some(key) = weakest else { return };
        map.remove(&key);
    }
}

/// The best few, the best first.
fn best(mut list: Vec<(String, f64)>, most: usize) -> Vec<String> {
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(most);
    list.into_iter().map(|(app, _)| app).collect()
}

impl Next {
    /// An app came to the front. `hour` is the hour of the day where the person is.
    /// Gives whether a guess was right, and whether naming the most used apps would have been, if there was a guess.
    pub fn front(&mut self, app: &str, now: u64, hour: u8) -> Option<(bool, bool)> {
        if PASSING.contains(&app) || self.front.as_ref().is_some_and(|(front, ..)| front == app) {
            return None;
        }
        let came = (app.to_string(), now, hour);
        self.judge(app, now);
        let (last, since, _) = self.front.replace(came)?;
        self.left.insert(last.clone(), now);
        if self
            .open
            .back()
            .is_none_or(|(_, at, ..)| now - at >= LESSON_EVERY)
        {
            let facts = self.facts(now).into_iter();
            self.open
                .extend(facts.map(|(app, facts)| (app, now, facts, false)));
        }
        if now.saturating_sub(since) < PASSED_BY {
            // It was not used. The app before it is not known any more, which only costs one lesson.
            return None;
        }
        self.learn(&last, app, now, hour)
    }

    /// Somebody came to this app. What was open for it is answered, and so is all that waited too long.
    fn judge(&mut self, app: &str, now: u64) {
        let mut weights = self.weights.unwrap_or(START);
        let mut learn = |facts: &Facts, back: f64| {
            let off = back - chance(&weights, facts);
            for (weight, fact) in weights.iter_mut().zip(facts) {
                *weight += RATE * off * fact;
            }
        };
        self.open.retain_mut(|(name, at, facts, there)| {
            let late = now.saturating_sub(*at) > AHEAD;
            let back = name == app && !late;
            // If nobody came to any app in that time, nobody was there, and that says nothing.
            if back || (late && *there) {
                learn(facts, f64::from(u8::from(back)));
            }
            *there = true;
            !back && !late
        });
        weights[1] = weights[1].min(AWAY_COUNTS);
        self.weights = Some(weights);
    }

    /// What is known about each app that is not in front.
    fn facts(&self, now: u64) -> Vec<(String, Facts)> {
        let front = self.front.as_ref().map_or("", |(app, ..)| app);
        let count = |count: &Count| faded(*count, now);
        let all: f64 = self.often.values().map(count).sum();
        let after: BTreeMap<&str, f64> = { self.after.iter() }
            .filter(|((last, _), _)| last == front)
            .map(|((_, app), c)| (app.as_str(), count(c)))
            .collect();
        let followed: f64 = after.values().sum();
        { self.often.iter() }
            .filter(|(app, _)| *app != front)
            .map(|(app, often)| {
                let left = self.left.get(app).unwrap_or(&often.1);
                let away = now.saturating_sub(*left).max(60) as f64 / AHEAD as f64;
                let next = after.get(app.as_str()).unwrap_or(&0.0) / (followed + 2.0);
                let often = (count(often) / all.max(1.0) + 0.01).ln() + 3.0;
                let facts = [1.0, away.ln(), often, (next + 0.02).ln() + 2.5];
                (app.clone(), facts)
            })
            .collect()
    }

    /// For each app that is not in front: how likely somebody comes back to it within ten minutes.
    pub fn needs(&self, now: u64) -> BTreeMap<String, f64> {
        let weights = self.weights.unwrap_or(START);
        let facts = self.facts(now).into_iter();
        facts
            .map(|(app, facts)| (app, chance(&weights, &facts)))
            .collect()
    }

    /// What each fact weighs here by now.
    pub fn weights(&self) -> Facts {
        self.weights.unwrap_or(START)
    }

    fn learn(&mut self, last: &str, app: &str, now: u64, hour: u8) -> Option<(bool, bool)> {
        let ways = self.ways(last, now, hour);
        // Nothing can be said about an app that was never seen.
        if let Some(at) = ways.iter().position(|(name, _)| name == app) {
            let mut trust = self.trust.unwrap_or([0.25; 4]);
            for (way, trust) in trust.iter_mut().enumerate() {
                *trust *= ways[at].1[way];
            }
            let sum: f64 = trust.iter().sum();
            self.trust = Some(trust.map(|t| (1.0 - SHARED) * t / sum + SHARED / 4.0));
        }
        let mut judged = None;
        if self.often.len() > GUESSES {
            let most_used = ways.iter().map(|(name, way)| (name.clone(), way[0]));
            let plain = best(most_used.collect(), GUESSES);
            let guess = best(self.mix(ways), GUESSES);
            add(&mut self.guessed, now);
            let hit = |guess: Vec<String>| guess.iter().any(|name| name == app);
            let both = (hit(guess), hit(plain));
            for (count, hit) in [(&mut self.right, both.0), (&mut self.plain, both.1)] {
                if hit {
                    add(count, now);
                }
            }
            judged = Some(both);
        }
        add(self.often.entry(app.into()).or_default(), now);
        add(
            self.after.entry((last.into(), app.into())).or_default(),
            now,
        );
        add(self.hours.entry((hour, app.into())).or_default(), now);
        trim(&mut self.often, APPS_KEPT, now);
        self.left.retain(|app, _| self.often.contains_key(app));
        trim(&mut self.after, PAIRS_KEPT, now);
        trim(&mut self.hours, PAIRS_KEPT, now);
        judged
    }

    /// For each app but the one in front: how likely each way holds it. Every way adds up to 1.
    fn ways(&self, front: &str, now: u64, hour: u8) -> Vec<(String, [f64; 4])> {
        let known: Vec<(&String, &Count)> =
            self.often.iter().filter(|(app, _)| *app != front).collect();
        let mut recent: Vec<(&String, u64)> = known.iter().map(|(app, c)| (*app, c.1)).collect();
        recent.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
        let place = |app: &String| recent.iter().position(|(name, _)| *name == app);
        let count = |count: Option<&Count>| count.map_or(0.0, |c| faded(*c, now));
        // The hours beside this one count too, because nobody is that punctual.
        let around = |app: &String| {
            let at = |hour: u8| count(self.hours.get(&(hour % 24, app.clone())));
            at(hour) + 0.5 * (at(hour + 23) + at(hour + 1))
        };
        let mut list: Vec<(String, [f64; 4])> = known
            .iter()
            .map(|(app, often)| {
                let after = self.after.get(&(front.to_string(), (*app).clone()));
                let recent = place(app).map_or(0.0, |p| 0.6_f64.powi(p as i32));
                let ways = [count(Some(often)), recent, count(after), around(app)];
                ((*app).clone(), ways)
            })
            .collect();
        let even = 1.0 / list.len().max(1) as f64;
        for way in 0..4 {
            let sum: f64 = list.iter().map(|(_, ways)| ways[way]).sum();
            for (_, ways) in &mut list {
                let share = if sum > 0.0 { ways[way] / sum } else { even };
                // Never quite 0, because nobody knows for sure.
                ways[way] = 0.95 * share + 0.05 * even;
            }
        }
        list
    }

    fn mix(&self, ways: Vec<(String, [f64; 4])>) -> Vec<(String, f64)> {
        let trust = self.trust.unwrap_or([0.25; 4]);
        let one = |way: [f64; 4]| way.iter().zip(trust).map(|(w, t)| w * t).sum();
        ways.into_iter().map(|(app, way)| (app, one(way))).collect()
    }

    /// The apps that will probably come next, the likeliest first. Empty until there is something to go by.
    pub fn likely(&self, now: u64, hour: u8) -> Vec<String> {
        let front = self.front.as_ref().map_or("", |(app, ..)| app);
        best(self.mix(self.ways(front, now, hour)), GUESSES)
    }

    /// How often one of the guesses was right, and how often naming the most used apps would have been. `None` until
    /// there are enough guesses to say it honestly.
    pub fn record(&self, now: u64) -> Option<(f64, f64)> {
        let all = faded(self.guessed, now);
        (all >= 50.0).then(|| (faded(self.right, now) / all, faded(self.plain, now) / all))
    }

    pub fn numbers(&self) -> Vec<Number> {
        let number = |kind: &str, a: &str, b: &str, count: Count| Number {
            kind: format!("next-{kind}"),
            a: a.into(),
            b: b.into(),
            value: count.0,
            at: count.1,
        };
        let mut all: Vec<Number> = self
            .often
            .iter()
            .map(|(app, c)| number("often", app, "", *c))
            .collect();
        all.extend(
            self.after
                .iter()
                .map(|((last, app), c)| number("after", last, app, *c)),
        );
        all.extend(
            self.hours
                .iter()
                .map(|((hour, app), c)| number("hour", app, &hour.to_string(), *c)),
        );
        for (way, trust) in self.trust.iter().flatten().enumerate() {
            all.push(number("trust", &way.to_string(), "", (*trust, 0)));
        }
        for (fact, weight) in self.weights.iter().flatten().enumerate() {
            all.push(number("need", &fact.to_string(), "", (*weight, 0)));
        }
        all.push(number("right", "", "", self.right));
        all.push(number("plain", "", "", self.plain));
        all.push(number("guessed", "", "", self.guessed));
        all
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let mut next = Next::default();
        let passing = |n: &&Number| {
            let app = |name: &String| PASSING.contains(&name.as_str());
            n.kind.starts_with("next-") && (app(&n.a) || app(&n.b))
        };
        // Learned while Explorer still counted. The habits of the other apps stay, but how often it was right is
        // counted again.
        let old = all.iter().any(|n| passing(&n));
        for n in all.iter().filter(|n| !passing(n)) {
            let count = (n.value, n.at);
            match n.kind.strip_prefix("next-") {
                Some("often") => {
                    next.often.insert(n.a.clone(), count);
                }
                Some("after") => {
                    next.after.insert((n.a.clone(), n.b.clone()), count);
                }
                Some("hour") => {
                    if let Some(hour) = n.b.parse().ok().filter(|h| *h < 24) {
                        next.hours.insert((hour, n.a.clone()), count);
                    }
                }
                Some("trust") => {
                    let way = n.a.parse().ok().filter(|w: &usize| *w < 4);
                    if let Some(way) = way.filter(|_| n.value > 0.0 && n.value <= 1.0) {
                        next.trust.get_or_insert([0.25; 4])[way] = n.value;
                    }
                }
                Some("need") => {
                    let fact = n.a.parse().ok().filter(|f: &usize| *f < START.len());
                    if let Some(fact) = fact.filter(|_| n.value.abs() < 20.0) {
                        next.weights.get_or_insert(START)[fact] = n.value;
                    }
                }
                Some("right") => next.right = count,
                Some("plain") => next.plain = count,
                Some("guessed") => next.guessed = count,
                _ => {}
            }
        }
        if old {
            next.trust = None;
            (next.right, next.plain, next.guessed) = Default::default();
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    /// Lets apps come one after the other, a minute each.
    fn play(next: &mut Next, start: u64, hour: u8, apps: &[&str]) -> u64 {
        let mut now = start;
        for app in apps {
            next.front(app, now, hour);
            now += 60;
        }
        now
    }

    #[test]
    fn it_learns_what_follows_what() {
        let mut next = Next::default();
        let mut now = 0;
        for _ in 0..12 {
            now = play(
                &mut next,
                now,
                10,
                &[
                    "editor", "browser", "music", "editor", "browser", "mail", "chat", "notes",
                    "photos",
                ],
            );
        }
        next.front("editor", now, 10);
        assert_eq!(next.likely(now, 10)[0], "browser");
        assert!(!next.likely(now, 10).contains(&"editor".to_string()));
        let (right, plain) = next.record(now).expect("enough guesses");
        assert!(right > plain, "better than the most used: {right} {plain}");
        assert!(right > 0.7, "{right}");
    }

    #[test]
    fn the_hour_counts_for_someone_who_lives_by_the_clock() {
        let mut next = Next::default();
        for day in 0..20 {
            let morning = day * DAY + 8 * 3600;
            play(
                &mut next,
                morning,
                8,
                &["mail", "calendar", "mail", "calendar", "mail"],
            );
            let evening = day * DAY + 20 * 3600;
            play(
                &mut next,
                evening,
                20,
                &["game", "chat", "game", "chat", "game", "film"],
            );
        }
        let now = 21 * DAY;
        next.front("browser", now, 8);
        let place = |list: Vec<String>, app| list.iter().position(|a| a == app).unwrap_or(9);
        assert!(place(next.likely(now, 8), "mail") < place(next.likely(now, 8), "game"));
        assert!(place(next.likely(now, 20), "game") < place(next.likely(now, 20), "mail"));
    }

    #[test]
    fn old_habits_fade() {
        let mut next = Next::default();
        let now = play(&mut next, 0, 9, &["old", "work"].repeat(40));
        assert_eq!(next.likely(now, 9)[0], "old");
        play(&mut next, now + 120 * DAY, 9, &["new", "work"].repeat(8));
        let later = now + 121 * DAY;
        assert_eq!(next.likely(later, 9)[0], "new");
    }

    #[test]
    fn what_only_flashes_by_does_not_count() {
        let mut next = Next::default();
        next.front("editor", 0, 9);
        next.front("searchhost", 10, 9);
        next.front("passed", 20, 9);
        next.front("browser", 21, 9);
        next.front("editor", 60, 9);
        assert!(!next.often.contains_key("searchhost"));
        let after: Vec<&str> = next.after.keys().map(|(last, _)| last.as_str()).collect();
        assert_eq!(after, ["browser", "editor"]);
    }

    #[test]
    fn the_taskbar_is_only_the_way_to_the_next_app() {
        let mut next = Next::default();
        let now = play(
            &mut next,
            0,
            9,
            &["editor", "explorer", "browser", "explorer"].repeat(10),
        );
        next.front("editor", now, 9);
        assert_eq!(next.likely(now, 9), ["browser"]);
        // What was learned with the old way of counting is cleaned once.
        let number = |kind: &str, a: &str, b: &str, value| Number {
            kind: kind.into(),
            a: a.into(),
            b: b.into(),
            value,
            at: 0,
        };
        let old = [
            number("next-often", "explorer", "", 140.0),
            number("next-often", "editor", "", 30.0),
            number("next-after", "editor", "explorer", 30.0),
            number("next-after", "editor", "browser", 5.0),
            number("next-right", "", "", 200.0),
        ];
        let next = Next::from_numbers(&old);
        assert_eq!((next.often.len(), next.after.len()), (1, 1));
        assert_eq!(next.right.0, 0.0);
    }

    #[test]
    fn it_can_be_kept_and_stays_small() {
        let mut next = Next::default();
        let mut now = 0;
        for i in 0..2000_u64 {
            next.front(&format!("app {}", i * i % 97), now, (i % 24) as u8);
            now += 30;
        }
        assert!(next.often.len() <= APPS_KEPT && next.after.len() <= PAIRS_KEPT);
        let mut back = Next::from_numbers(&next.numbers());
        assert!(back.front.is_none());
        back.front.clone_from(&next.front);
        // These only make sense while it runs.
        back.left.clone_from(&next.left);
        back.open.clone_from(&next.open);
        assert_eq!(back, next);
        assert_eq!(Next::default().likely(0, 0), Vec::<String>::new());
    }

    #[test]
    fn it_knows_to_which_app_somebody_comes_back() {
        let mut next = Next::default();
        let mut now = 0;
        for day in 0..6 {
            now = day * DAY;
            now = play(&mut next, now, 9, &["editor", "browser"].repeat(20));
            now = play(&mut next, now, 9, &["printer", "editor"]);
        }
        now = play(
            &mut next,
            now,
            9,
            &["printer", "editor", "browser", "editor"],
        );
        let needs = next.needs(now);
        assert!(needs["browser"] > 0.5, "{needs:?}");
        assert!(needs["printer"] < needs["browser"] / 2.0, "{needs:?}");
        assert!(!needs.contains_key("editor"), "it is in front");
        // Hours later nobody is expected back at once.
        assert!(next.needs(now + 6 * 3600)["browser"] < needs["browser"]);
        assert_eq!(
            Next::from_numbers(&next.numbers()).weights(),
            next.weights()
        );
        assert!(Next::default().needs(0).is_empty());
    }

    #[test]
    fn time_without_anybody_teaches_nothing() {
        let mut next = Next::default();
        let now = play(&mut next, 0, 9, &["editor", "browser", "mail", "editor"]);
        let before = next.weights();
        // The next switch comes hours later.
        next.front("browser", now + 9 * 3600, 18);
        let after = next.weights();
        let most = { before.iter().zip(after) }.map(|(b, a)| (b - a).abs());
        assert!(most.fold(0.0, f64::max) < 0.1, "{before:?} {after:?}");
    }
}
