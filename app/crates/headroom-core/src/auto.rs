//! When Headroom may calm an app by itself. Every try is measured, and undone if it did not help.

use crate::{App, fit::Fit, guard::Refusal, model::Own, next::HARDLY, smooth::Cause};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How early to step in.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Eager {
    Late,
    #[default]
    Normal,
    Early,
}

impl Eager {
    pub const ALL: [Eager; 3] = [Eager::Late, Eager::Normal, Eager::Early];

    /// How busy the whole processor must be, and the share one app must use.
    fn limits(self) -> (f64, f64) {
        match self {
            Eager::Late => (0.95, 0.40),
            Eager::Normal => (0.85, 0.25),
            Eager::Early => (0.70, 0.15),
        }
    }
}

/// What the person chose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub on: bool,
    pub eager: Eager,
    /// Apps that are never touched, in small letters and without ".exe".
    pub protected: Vec<String>,
    /// Builds. They are protected too, but wait when they fill the memory while somebody uses the laptop.
    pub builds: Vec<String>,
    /// Apps that stand still while they are in the background. The person chose them.
    pub pausing: Vec<String>,
    /// An app that fills the memory may be paused before everything stands still.
    pub pause: bool,
    /// Browsers nobody looked at for a while stand still.
    pub sleep: bool,
    /// Open apps before the person asks for them.
    pub ready: bool,
    /// Without the charger, apps in the background work economically.
    pub save: bool,
    /// What suits the size of this laptop.
    pub fit: Fit,
    /// Act when trouble is coming, not only when it is there.
    pub ahead: bool,
    /// Troubles that the person wants to be left alone.
    pub skip: Vec<crate::smooth::Cause>,
}

/// Seconds the processor must stay busy first. Short bursts are normal.
const LASTING: f64 = 5.0;
/// Seconds between two tries, so one change is judged before the next.
const PAUSE: f64 = 30.0;
/// An app that uses less than this share for `QUIET` seconds is given back.
const CALMED_DOWN: f64 = 0.03;
const QUIET: f64 = 30.0;
const MINUTE: f64 = 60.0;
/// Apps that may be calm by Headroom's own choice at the same time.
const MOST: usize = 3;
/// Seconds without a look before an app counts as resting, and how likely it may be needed soon while stutter is felt.
const RESTED: f64 = 60.0;
const FELT_NEED: f64 = 0.3;
/// Bytes a second. An app that takes this much more all the time fills a small laptop within minutes.
pub const GROWS: f64 = 20e6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Helped,
    NoHelp,
    Worse,
}

/// Compares the time of the same small task, in milliseconds.
pub fn judge(before: f64, after: f64) -> Verdict {
    if after <= before * 0.8 {
        Verdict::Helped
    } else if after >= before * 1.25 {
        Verdict::Worse
    } else {
        Verdict::NoHelp
    }
}

/// Why an app is left alone for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rest {
    Judged(Verdict),
    Refused(Refusal),
    /// The person opened it again.
    Used,
    /// The person pressed Undo. Asking twice would be rude.
    Undone,
    GivenBack,
    /// The person turned out to wait for what it does.
    Wanted,
}

impl Rest {
    fn seconds(self) -> f64 {
        match self {
            Rest::Judged(Verdict::Worse) => 60.0 * MINUTE,
            Rest::Judged(_) | Rest::Used | Rest::Wanted => 10.0 * MINUTE,
            // These pass quickly.
            Rest::Refused(Refusal::Front | Refusal::Sound) => 30.0,
            Rest::Refused(_) => 5.0 * MINUTE,
            Rest::Undone => f64::INFINITY,
            Rest::GivenBack => MINUTE,
        }
    }
}

/// What was learned about one app on this laptop. `last` is in seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    pub app: String,
    /// How often calming it made other work measurably faster, and how often not.
    pub helped: u32,
    pub failed: u32,
    pub last: u64,
    /// How far the model was off for this app here.
    pub own: Own,
}

impl Learned {
    /// Calming it hardly ever helps, so it is left alone. Asked again after a week, because apps change.
    pub fn hopeless(&self, now: u64) -> bool {
        self.failed >= 3
            && self.failed > 2 * self.helped
            && now.saturating_sub(self.last) < 7 * 86_400
    }
}

/// What one app uses right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    /// In small letters and without ".exe".
    pub app: String,
    /// Share of the whole processor.
    pub processor: f64,
    /// Bytes a second that it reads and writes.
    pub traffic: f64,
    pub memory: u64,
    /// Bytes a second that its memory grows.
    pub grows: f64,
    /// Seconds since it was last in front.
    pub away: f64,
    /// How likely somebody needs it within ten minutes, 0 to 1.
    pub need: f64,
}

/// Remembers what was seen. Times are seconds since Headroom started.
#[derive(Debug, Default)]
pub struct Helper {
    busy_since: Option<f64>,
    tried: Option<f64>,
    rests: HashMap<String, f64>,
    /// Slowing these down seemed useless for what they used then: until when that counts, processor and traffic.
    doubts: HashMap<String, (f64, f64, f64)>,
    /// How often the person turned out to wait for an app that was held back.
    wanted: HashMap<String, i32>,
    quiet_since: HashMap<String, f64>,
}

impl Helper {
    /// True if the processor is busy enough that it is worth asking which app does it.
    pub fn worth_a_look(rules: &Rules, busy: Option<f64>) -> bool {
        rules.on && busy.is_some_and(|b| b >= rules.eager.limits().0)
    }

    /// The apps to try next, the busiest first. Those that are at least half as busy as the first come along: alone it
    /// would change nothing, because they would take its place. `calm` are the apps that are calm already.
    /// The guard rules still have to agree.
    pub fn choose(
        &mut self,
        rules: &Rules,
        now: f64,
        busy: Option<f64>,
        apps: &[App],
        calm: &[String],
    ) -> Vec<String> {
        if !Self::worth_a_look(rules, busy) {
            self.busy_since = None;
            return Vec::new();
        }
        let since = *self.busy_since.get_or_insert(now);
        let paused = self.tried.is_some_and(|t| now - t < PAUSE);
        if now - since < LASTING || paused || calm.len() >= MOST {
            return Vec::new();
        }
        self.rests.retain(|_, until| *until > now);
        let mut list: Vec<(String, f64)> = apps
            .iter()
            .map(|app| (crate::plain_name(&app.name), app.cpu))
            .filter(|(name, _)| {
                !rules.protected.contains(name)
                    && !calm.contains(name)
                    && !self.rests.contains_key(name)
            })
            .filter(|(name, cpu)| !self.doubted(name, now, *cpu, 0.0))
            .collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        let Some(most) = list.first().map(|(_, share)| *share) else {
            return Vec::new();
        };
        if most < rules.eager.limits().1 {
            return Vec::new();
        }
        list.retain(|(_, share)| *share >= most / 2.0);
        list.truncate(MOST - calm.len());
        list.into_iter().map(|(name, _)| name).collect()
    }

    /// The apps that hold up everything else for this reason, the worst first. Unlike `choose` this is asked only
    /// when trouble was seen, so it takes smaller ones too. The guard rules still have to agree.
    pub fn relieve(
        &mut self,
        rules: &Rules,
        now: f64,
        (cause, felt): (Cause, bool),
        loads: &[Load],
        calm: &[String],
    ) -> Vec<String> {
        let wait = if felt { 3.0 } else { 10.0 };
        if !rules.on || self.tried.is_some_and(|t| now - t < wait) {
            return Vec::new();
        }
        self.rests.retain(|_, until| *until > now);
        let rested = |l: &Load| {
            // One that works needs its memory at once, for example a program that is being built.
            // While the person feels it, a browser that only ticks along behind other windows has to give too.
            let (busy, moves, need) = if felt {
                (0.03, 4e6, FELT_NEED)
            } else {
                (0.01, 1e6, HARDLY)
            };
            let works = l.processor >= busy || l.traffic >= moves;
            // Someone who switches between two apps wants both of them ready.
            let rests = l.away >= RESTED && l.need < need;
            if l.memory >= rules.fit.resting && rests && !works {
                l.memory as f64
            } else if l.away > 0.0 && l.grows >= GROWS {
                // It is what fills the memory. At the back of the line it gets its own old memory taken first, and not
                // that of the app in front. Half a minute of this is what weighs.
                l.grows * 30.0
            } else {
                0.0
            }
        };
        let (most, weight): (usize, &dyn Fn(&Load) -> f64) = match cause {
            Cause::Memory => (5, &rested),
            Cause::Drive => (2, &|l| if l.traffic >= 5e6 { l.traffic } else { 0.0 }),
            Cause::Heat | Cause::Processor => (3, &|l| {
                if l.processor >= 0.08 {
                    l.processor
                } else {
                    0.0
                }
            }),
        };
        let mut list: Vec<&Load> = loads
            .iter()
            .filter(|l| weight(l) > 0.0)
            .filter(|l| {
                !rules.protected.contains(&l.app)
                    && !calm.contains(&l.app)
                    && !self.rests.contains_key(&l.app)
                    && !self.doubted(&l.app, now, l.processor, l.traffic)
            })
            .collect();
        // The same gain from an app that is less likely needed costs less.
        let worth = |l: &Load| weight(l) * (1.0 - l.need);
        list.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
        list.truncate(most);
        list.iter().map(|l| l.app.clone()).collect()
    }

    /// Slowing this one down would hardly help. That holds for a minute, and only while it uses about as much as now: a
    /// program that has just started can fill the whole processor a second later.
    pub fn doubt(&mut self, load: &Load, now: f64) {
        let until = now + MINUTE;
        self.doubts.retain(|_, (until, ..)| *until > now);
        let seen = (until, load.processor, load.traffic);
        self.doubts.insert(load.app.clone(), seen);
    }

    fn doubted(&self, app: &str, now: f64, processor: f64, traffic: f64) -> bool {
        self.doubts.get(app).is_some_and(|(until, cpu, bytes)| {
            now < *until && processor < 1.5 * cpu + 0.05 && traffic < 1.5 * bytes + 5e6
        })
    }

    /// Everything stands in line now, and the model was asked about another situation.
    pub fn no_doubts(&mut self) {
        self.doubts.clear();
    }

    /// A try was made, so the next one waits.
    pub fn tried(&mut self, now: f64) {
        self.tried = Some(now);
    }

    pub fn rest(&mut self, app: &str, why: Rest, now: f64) {
        let mut seconds = why.seconds();
        if why == Rest::Wanted {
            // One mistake is chance. The same one again means that the app matters, so it is left alone for twice as long.
            let times = self.wanted.entry(app.into()).or_default();
            seconds *= 2f64.powi((*times).min(5));
            *times += 1;
        }
        let until = now + seconds;
        let old = self.rests.entry(app.into()).or_insert(until);
        *old = old.max(until);
        self.quiet_since.remove(app);
    }

    /// Which of these calm apps have been quiet long enough to be given back.
    pub fn finished(&mut self, now: f64, apps: &[App], calm: &[String]) -> Vec<String> {
        self.quiet_since.retain(|app, _| calm.contains(app));
        let mut done = Vec::new();
        for name in calm {
            let app = apps.iter().find(|a| crate::plain_name(&a.name) == *name);
            if app.is_some_and(|a| a.cpu >= CALMED_DOWN) {
                self.quiet_since.remove(name);
            } else if now - *self.quiet_since.entry(name.clone()).or_insert(now) >= QUIET {
                done.push(name.clone());
            }
        }
        done
    }
}

/// The model picks the smallest group that seems enough. An app that uses at least half as much as the busiest of
/// them belongs to it too, because it would take the place that becomes free, and the change would look useless.
pub fn with_equals(
    picked: &[String],
    asked: &[String],
    loads: &[Load],
    cause: Cause,
) -> Vec<String> {
    let uses = |app: &String| {
        let load = loads.iter().find(|l| l.app == *app);
        load.map_or(0.0, |l| match cause {
            Cause::Drive => l.traffic,
            Cause::Memory => 0.0,
            Cause::Heat | Cause::Processor => l.processor,
        })
    };
    let most = picked.iter().map(uses).fold(0.0, f64::max);
    let equal = |app: &&String| picked.contains(app) || (most > 0.0 && uses(app) >= most / 2.0);
    asked.iter().filter(equal).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_is_needed_again_and_again_is_left_alone_for_longer() {
        let mut helper = Helper::default();
        let mut now = 0.0;
        for minutes in [10.0, 20.0, 40.0, 80.0, 160.0, 320.0, 320.0] {
            helper.rest("helper", Rest::Wanted, now);
            assert_eq!(helper.rests["helper"], now + minutes * MINUTE);
            now = helper.rests["helper"];
        }
        // Other reasons do not count as a mistake.
        helper.rest("other", Rest::GivenBack, now);
        helper.rest("other", Rest::Wanted, now);
        assert_eq!(helper.rests["other"], now + 10.0 * MINUTE);
    }

    #[test]
    fn a_doubt_ends_when_the_app_grows_or_everything_stands_in_line() {
        let rules = Rules {
            on: true,
            ..Rules::default()
        };
        let load = |processor| Load {
            app: "new".into(),
            processor,
            ..Load::default()
        };
        let mut helper = Helper::default();
        let ask = |helper: &mut Helper, now, processor| {
            let loads = [load(processor)];
            !{ helper.relieve(&rules, now, (Cause::Processor, true), &loads, &[]) }.is_empty()
        };
        assert!(ask(&mut helper, 0.0, 0.2));
        helper.doubt(&load(0.2), 0.0);
        assert!(!ask(&mut helper, 5.0, 0.2), "the same as before");
        assert!(ask(&mut helper, 5.0, 0.9), "it had only just started");
        assert!(ask(&mut helper, 61.0, 0.2), "a minute is over");
        helper.doubt(&load(0.9), 100.0);
        assert!(!ask(&mut helper, 105.0, 0.95));
        helper.no_doubts();
        assert!(ask(&mut helper, 105.0, 0.95), "an overload");
    }

    #[test]
    fn equals_are_calmed_together() {
        let load = |app: &str, processor, traffic| Load {
            app: app.into(),
            processor,
            traffic,
            ..Load::default()
        };
        let loads = [
            load("one", 0.45, 1e6),
            load("two", 0.40, 9e7),
            load("small", 0.10, 0.0),
        ];
        let asked = ["one", "two", "small"].map(String::from);
        let ask = |count, cause| with_equals(&asked[..count], &asked, &loads, cause);
        assert_eq!(ask(1, Cause::Processor), ["one", "two"]);
        assert_eq!(ask(1, Cause::Memory), ["one"]);
        assert_eq!(
            ask(3, Cause::Processor),
            asked,
            "nothing the model picked is lost"
        );
        assert!(
            ask(0, Cause::Processor).is_empty(),
            "the model picked nobody"
        );
        assert_eq!(ask(2, Cause::Drive), ["one", "two"]);
    }

    #[test]
    fn relief_fits_the_cause() {
        let load = |app: &str, processor, traffic, memory: u64, away| Load {
            app: app.into(),
            processor,
            traffic,
            memory: memory << 20,
            away,
            ..Load::default()
        };
        let loads = [
            load("video", 0.5, 0.0, 200, 10.0),
            load("copy", 0.01, 9e7, 50, 900.0),
            load("chat", 0.0, 0.0, 700, 900.0),
            load("mail", 0.1, 6e6, 300, 900.0),
            load("fresh", 0.0, 0.0, 900, 20.0),
        ];
        let mut helper = Helper::default();
        let mut ask = |cause| helper.relieve(&on(), 100.0, (cause, true), &loads, &[]);
        assert_eq!(ask(Cause::Processor), ["video", "mail"]);
        assert_eq!(ask(Cause::Drive), ["copy", "mail"]);
        assert_eq!(
            ask(Cause::Memory),
            ["chat"],
            "not what was just used, and not what is working"
        );
        // The one that fills the memory goes last too, but never the app that is in front.
        let mut growing = loads.clone();
        (growing[3].grows, growing[4].grows, growing[4].away) = (90e6, 90e6, 0.0);
        let list = helper.relieve(&on(), 100.0, (Cause::Memory, true), &growing, &[]);
        assert_eq!(list, ["mail", "chat"]);
        // An app that is probably opened again soon keeps its memory, and a small one nobody needs goes before it.
        let mut needed = loads.to_vec();
        needed.push(load("old", 0.0, 0.0, 200, 300.0));
        let mut give = |need| {
            needed[2].need = need;
            helper.relieve(&on(), 100.0, (Cause::Memory, true), &needed, &[])
        };
        assert_eq!(
            (give(0.6), give(0.2)),
            (vec!["old".into()], vec!["chat".into(), "old".into()])
        );
        let mut helper = Helper::default();
        helper.rest("copy", Rest::Undone, 100.0);
        let calm = ["mail".to_string()];
        let mut ask =
            |rules: &Rules, now| helper.relieve(rules, now, (Cause::Drive, false), &loads, &calm);
        assert!(
            ask(&on(), 101.0).is_empty(),
            "undone by hand, or calm already"
        );
        assert!(ask(&Rules::default(), 200.0).is_empty(), "switched off");
        helper.tried(200.0);
        let mut ask = |now, felt| {
            !helper
                .relieve(&on(), now, (Cause::Processor, felt), &loads, &[])
                .is_empty()
        };
        assert!(!ask(204.0, false) && ask(204.0, true) && ask(211.0, false));
    }

    #[test]
    fn what_never_helps_is_not_tried_for_a_week() {
        let learned = |helped, failed| Learned {
            app: "a".into(),
            helped,
            failed,
            last: 1_000_000,
            own: Own::default(),
        };
        assert!(!learned(0, 2).hopeless(1_000_100));
        assert!(learned(0, 3).hopeless(1_000_100));
        assert!(!learned(2, 4).hopeless(1_000_100));
        assert!(!learned(0, 9).hopeless(1_000_000 + 8 * 86_400));
    }

    fn app(name: &str, cpu: f64) -> App {
        App {
            name: name.into(),
            processes: 1,
            memory: 1,
            cpu,
        }
    }

    fn on() -> Rules {
        Rules {
            on: true,
            ..Default::default()
        }
    }

    const NONE: [String; 0] = [];

    /// What is chosen when the laptop has been this busy for ten seconds.
    fn pick(helper: &mut Helper, rules: &Rules, busy: f64, apps: &[App]) -> Vec<String> {
        helper.choose(rules, 100.0, Some(busy), apps, &[]);
        helper.choose(rules, 110.0, Some(busy), apps, &[])
    }

    #[test]
    fn nothing_happens_when_it_is_off_or_there_is_no_need() {
        let apps = [app("hog", 0.9)];
        let mut helper = Helper::default();
        assert_eq!(pick(&mut helper, &Rules::default(), 1.0, &apps), NONE);
        assert_eq!(pick(&mut helper, &on(), 0.6, &apps), NONE);
        assert_eq!(helper.choose(&on(), 0.0, None, &apps, &[]), NONE);
        assert_eq!(pick(&mut helper, &on(), 1.0, &[app("a", 0.1)]), NONE);
        assert_eq!(pick(&mut helper, &on(), 1.0, &apps), ["hog"]);
    }

    #[test]
    fn a_short_burst_is_left_alone() {
        let apps = [app("hog", 0.9)];
        let mut helper = Helper::default();
        for start in [0.0, 100.0, 200.0] {
            assert_eq!(helper.choose(&on(), start, Some(1.0), &apps, &[]), NONE);
            let soon = start + 4.0;
            assert_eq!(helper.choose(&on(), soon, Some(1.0), &apps, &[]), NONE);
            assert_eq!(
                helper.choose(&on(), soon + 2.0, Some(0.2), &apps, &[]),
                NONE
            );
        }
    }

    #[test]
    fn the_biggest_app_that_may_be_touched_is_chosen() {
        let apps = [app("Hog.exe", 0.7), app("big", 0.3), app("small", 0.1)];
        let mut helper = Helper::default();
        assert_eq!(pick(&mut helper, &on(), 1.0, &apps), ["hog"]);
        let mut rules = on();
        rules.protected = vec!["hog".into()];
        assert_eq!(pick(&mut helper, &rules, 1.0, &apps), ["big"]);
        rules.protected.push("big".into());
        assert_eq!(pick(&mut helper, &rules, 1.0, &apps), NONE);
        let calm = ["hog".to_string()];
        let next = helper.choose(&on(), 120.0, Some(1.0), &apps, &calm);
        assert_eq!(next, ["big"]);
    }

    #[test]
    fn apps_that_would_take_the_place_of_the_first_come_along() {
        let apps = [app("two", 0.4), app("one", 0.45), app("small", 0.1)];
        let mut helper = Helper::default();
        assert_eq!(pick(&mut helper, &on(), 1.0, &apps), ["one", "two"]);
        let calm = ["x", "y"].map(String::from);
        let next = helper.choose(&on(), 120.0, Some(1.0), &apps, &calm);
        assert_eq!(next, ["one"], "never more than three at a time");
    }

    #[test]
    fn eager_changes_when_it_steps_in() {
        let apps = [app("hog", 0.2)];
        let mut helper = Helper::default();
        for (eager, busy, acts) in [
            (Eager::Late, 0.9, false),
            (Eager::Normal, 0.9, false),
            (Eager::Early, 0.75, true),
        ] {
            let rules = Rules { eager, ..on() };
            assert_eq!(
                !pick(&mut helper, &rules, busy, &apps).is_empty(),
                acts,
                "{eager:?}"
            );
        }
    }

    #[test]
    fn one_at_a_time_and_never_the_same_app_over_and_over() {
        let apps = [app("hog", 0.7), app("big", 0.3)];
        let mut helper = Helper::default();
        assert!(!pick(&mut helper, &on(), 1.0, &apps).is_empty());
        helper.tried(110.0);
        helper.rest("hog", Rest::Judged(Verdict::NoHelp), 110.0);
        let mut at = |now| helper.choose(&on(), now, Some(1.0), &apps, &[]);
        assert_eq!(at(120.0), NONE, "the pause");
        assert_eq!(at(141.0), ["big"]);
        assert_eq!(at(700.0), ["big"]);
        assert_eq!(at(711.0), ["hog"], "after ten minutes");
        helper.rest("hog", Rest::Undone, 711.0);
        helper.rest("hog", Rest::Refused(Refusal::Front), 711.0);
        let next = helper.choose(&on(), 1e9, Some(1.0), &apps, &[]);
        assert_eq!(next, ["big"], "a person's Undo counts for good");
        let three = ["a", "b", "c"].map(String::from);
        let next = helper.choose(&on(), 2e9, Some(1.0), &apps, &three);
        assert_eq!(next, NONE);
    }

    #[test]
    fn a_calm_app_that_has_finished_its_work_is_given_back() {
        let calm = ["hog".to_string()];
        let mut helper = Helper::default();
        assert!(helper.finished(0.0, &[app("hog", 0.5)], &calm).is_empty());
        assert!(helper.finished(10.0, &[app("hog", 0.0)], &calm).is_empty());
        assert!(helper.finished(30.0, &[app("hog", 0.2)], &calm).is_empty());
        assert!(helper.finished(35.0, &[app("hog", 0.0)], &calm).is_empty());
        assert!(helper.finished(60.0, &[app("hog", 0.0)], &calm).is_empty());
        assert_eq!(helper.finished(65.0, &[app("hog", 0.0)], &calm), calm);
    }

    #[test]
    fn only_a_clear_gain_counts_as_help() {
        assert_eq!(judge(250.0, 122.0), Verdict::Helped);
        assert_eq!(judge(123.0, 123.0), Verdict::NoHelp);
        assert_eq!(judge(123.0, 144.0), Verdict::NoHelp);
        assert_eq!(judge(100.0, 130.0), Verdict::Worse);
    }
}
