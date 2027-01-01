//! The person's own rules: "when this is so, do that". Nothing here decides anything by itself. A rule holds for as long as
//! its moment lasts, and then what it did is taken back.

use serde::{Deserialize, Serialize};

/// The moment a rule waits for.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    /// The app is in front.
    #[default]
    Using,
    /// The app runs, in front or not.
    Open,
    Battery,
    /// On battery and under so many percent.
    Low,
    Charger,
    /// Something fills the whole screen: a film, a game, slides.
    Full,
    /// From one hour of the day to another.
    Hours,
    /// Nobody touched the laptop for ten minutes.
    Away,
    /// So many percent of the memory are full.
    Memory,
}

/// On which days certain hours count.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Days {
    #[default]
    All,
    /// Monday to Friday.
    Work,
    Weekend,
}

impl Days {
    pub const ALL: [Days; 3] = [Days::All, Days::Work, Days::Weekend];

    /// 0 is Monday.
    fn has(self, day: u32) -> bool {
        match self {
            Days::All => true,
            Days::Work => day < 5,
            Days::Weekend => day >= 5,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Does {
    /// Everything else waits for the app.
    #[default]
    First,
    /// Automatic help changes nothing.
    Rest,
    /// No messages.
    Quiet,
    /// Once, when the moment begins.
    Free,
    Save,
    Fast,
    /// One message, when the moment begins.
    Tell,
}

impl When {
    pub const ALL: [When; 9] = [
        When::Using,
        When::Open,
        When::Battery,
        When::Low,
        When::Charger,
        When::Full,
        When::Hours,
        When::Away,
        When::Memory,
    ];

    pub fn needs_app(self) -> bool {
        matches!(self, When::Using | When::Open)
    }
}

impl Does {
    pub const ALL: [Does; 7] = [
        Does::First,
        Does::Rest,
        Does::Quiet,
        Does::Free,
        Does::Save,
        Does::Fast,
        Does::Tell,
    ];
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Routine {
    pub when: When,
    /// The plain name of the app, for the moments that need one.
    pub app: String,
    /// Percent of the battery or of the memory, or the first hour.
    pub from: u32,
    /// The hour at which it ends.
    pub to: u32,
    pub days: Days,
    pub does: Does,
    pub on: bool,
}

impl Default for Routine {
    fn default() -> Self {
        Routine {
            when: When::Using,
            app: String::new(),
            from: 20,
            to: 0,
            days: Days::All,
            does: Does::First,
            on: true,
        }
    }
}

/// More than this could not be kept in mind by anyone.
pub const MOST: usize = 12;
/// Going to another window for a moment is not the end of it.
const LINGER: f64 = 20.0;
/// What is done once is not done again before this time is over, however often the moment comes back.
const AGAIN: f64 = 600.0;
pub const AWAY_SECONDS: u64 = 600;

/// What is so right now. `None` where Windows did not say.
#[derive(Clone, Debug, Default)]
pub struct Now {
    /// Plain names.
    pub front: Option<String>,
    pub running: Vec<String>,
    pub plugged: Option<bool>,
    pub percent: Option<u32>,
    pub full: bool,
    pub hour: Option<u32>,
    /// 0 is Monday.
    pub day: Option<u32>,
    /// Percent of the memory in use.
    pub memory: Option<u32>,
    pub idle: u64,
}

impl Routine {
    /// The same rule has the same key after a restart. Under it stands how often it was used.
    pub fn key(&self) -> String {
        let Routine {
            when,
            app,
            from,
            to,
            does,
            days,
            ..
        } = self;
        let key = format!("{when:?} {app} {from} {to} {does:?}");
        match days {
            // As it was written before there were days, so that the count goes on.
            Days::All => key,
            _ => format!("{key} {days:?}"),
        }
    }

    /// Why this rule cannot be used, as a sentence.
    pub fn wrong(&self) -> Option<&'static str> {
        if self.when.needs_app() && self.app.trim().is_empty() {
            return Some("Choose the app first.");
        }
        if self.does == Does::First && !self.when.needs_app() {
            return Some("Only an app can go first, so choose a moment with an app.");
        }
        if self.when == When::Hours && (self.from == self.to || self.from > 23 || self.to > 23) {
            return Some("Choose two different hours.");
        }
        if self.when == When::Low && !(5..=95).contains(&self.from) {
            return Some("Choose between 5% and 95%.");
        }
        if self.when == When::Memory && !(50..=95).contains(&self.from) {
            return Some("Choose between 50% and 95%.");
        }
        None
    }

    /// `None` means that Windows did not say, and then everything stays as it is.
    fn holds(&self, now: &Now) -> Option<bool> {
        Some(match self.when {
            When::Using => now.front.as_ref()? == &self.app,
            When::Open => {
                if now.running.is_empty() {
                    return None;
                }
                now.running.contains(&self.app)
            }
            When::Battery => !now.plugged?,
            When::Charger => now.plugged?,
            When::Low => !now.plugged? && now.percent? < self.from,
            When::Full => now.full,
            When::Hours => {
                let hour = now.hour?;
                let (inside, after_midnight) = if self.from < self.to {
                    ((self.from..self.to).contains(&hour), false)
                } else {
                    (hour >= self.from || hour < self.to, hour < self.to)
                };
                if !inside || self.days == Days::All {
                    return Some(inside);
                }
                // The night from Friday to Saturday belongs to Friday.
                let day = now.day?;
                let began = if after_midnight { (day + 6) % 7 } else { day };
                self.days.has(began)
            }
            When::Away => now.idle >= AWAY_SECONDS,
            When::Memory => now.memory? >= self.from,
        })
    }

    /// The first half: "When you use Word". `name` is the app as a person knows it.
    pub fn moment(&self, name: &str) -> String {
        match self.when {
            When::Using => format!("When you use {name}"),
            When::Open => format!("While {name} is open"),
            When::Battery => "On battery".into(),
            When::Low => format!("On battery under {}%", self.from),
            When::Charger => "With the charger in".into(),
            When::Full => "When something fills the screen".into(),
            When::Hours => {
                let days = match self.days {
                    Days::All => "",
                    Days::Work => ", Monday to Friday",
                    Days::Weekend => ", on weekends",
                };
                format!("From {}:00 to {}:00{days}", self.from, self.to)
            }
            When::Memory => format!("When memory is {}% full", self.from),
            When::Away => "When nobody is there for 10 minutes".into(),
        }
    }

    /// The second half: "everything else waits for it".
    pub fn deed(&self) -> &'static str {
        match self.does {
            Does::First => "everything else waits for it",
            Does::Rest => "automatic help rests",
            Does::Quiet => "Headroom sends no messages",
            Does::Free => "free memory once",
            Does::Save => "use the power mode Save power",
            Does::Fast => "use the power mode Fast",
            Does::Tell => "tell me",
        }
    }
}

/// What the rules want together. Where two want different things, the one higher in the list counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub first: Option<String>,
    pub rest: bool,
    pub quiet: bool,
    /// True is fast, false saves power.
    pub fast: Option<bool>,
}

/// What is done once, now.
#[derive(Clone, Debug, PartialEq)]
pub enum Once {
    Free,
    /// The number of the rule in the list.
    Tell(usize),
}

#[derive(Clone, Debug)]
struct Running {
    rule: Routine,
    /// The last time at which its moment was there.
    seen: f64,
}

/// Which rules hold.
#[derive(Clone, Debug, Default)]
pub struct Routines {
    running: Vec<Running>,
    /// When each rule was last done, for what is done only once.
    done: Vec<(Routine, f64)>,
    /// Rules whose moment has begun, until somebody counts them.
    pub begun: Vec<Routine>,
}

impl Routines {
    /// `time` in seconds, from any beginning.
    pub fn look(&mut self, rules: &[Routine], now: &Now, time: f64) -> (Wanted, Vec<Once>) {
        let usable = |rule: &&Routine| rule.on && rule.wrong().is_none();
        // One that was changed, switched off or removed ends at once.
        self.running
            .retain(|r| r.rule.on && rules.contains(&r.rule));
        self.done.retain(|(rule, _)| rules.contains(rule));
        let mut once = Vec::new();
        for (at, rule) in rules.iter().enumerate().filter(|(_, r)| usable(r)) {
            let place = self.running.iter().position(|r| r.rule == *rule);
            match (rule.holds(now), place) {
                (Some(true), Some(i)) => self.running[i].seen = time,
                (Some(true), None) => {
                    self.begun.push(rule.clone());
                    self.running.push(Running {
                        rule: rule.clone(),
                        seen: time,
                    });
                    let again = self.done.iter().find(|(r, _)| r == rule);
                    if again.is_some_and(|(_, then)| time - then < AGAIN) {
                        continue;
                    }
                    let deed = match rule.does {
                        Does::Free => Once::Free,
                        Does::Tell => Once::Tell(at),
                        _ => continue,
                    };
                    self.done.retain(|(r, _)| r != rule);
                    self.done.push((rule.clone(), time));
                    // Two rules that free memory at the same moment free it once.
                    if !once.contains(&deed) {
                        once.push(deed);
                    }
                }
                (Some(false), Some(i)) if time - self.running[i].seen >= LINGER => {
                    self.running.remove(i);
                }
                _ => {}
            }
        }
        (self.wanted(rules), once)
    }

    fn wanted(&self, rules: &[Routine]) -> Wanted {
        let mut wanted = Wanted::default();
        for rule in rules.iter().filter(|r| self.holds(r)) {
            match rule.does {
                Does::First => {
                    wanted.first.get_or_insert_with(|| rule.app.clone());
                }
                Does::Rest => wanted.rest = true,
                Does::Quiet => wanted.quiet = true,
                Does::Save => {
                    wanted.fast.get_or_insert(false);
                }
                Does::Fast => {
                    wanted.fast.get_or_insert(true);
                }
                Does::Free | Does::Tell => {}
            }
        }
        wanted
    }

    /// This rule holds right now.
    pub fn holds(&self, rule: &Routine) -> bool {
        self.running.iter().any(|r| r.rule == *rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(when: When, app: &str, does: Does) -> Routine {
        Routine {
            when,
            app: app.into(),
            does,
            ..Routine::default()
        }
    }

    fn front(app: &str) -> Now {
        Now {
            front: Some(app.into()),
            running: vec!["word".into(), "chrome".into()],
            plugged: Some(true),
            percent: Some(80),
            hour: Some(10),
            ..Now::default()
        }
    }

    #[test]
    fn an_app_goes_first_while_it_is_used() {
        let rules = [rule(When::Using, "word", Does::First)];
        let mut all = Routines::default();
        assert_eq!(all.look(&rules, &front("chrome"), 0.0).0, Wanted::default());
        let (wanted, _) = all.look(&rules, &front("word"), 1.0);
        assert_eq!(wanted.first.as_deref(), Some("word"));
        // A short look at another window does not end it. A long one does.
        assert!(all.look(&rules, &front("chrome"), 10.0).0.first.is_some());
        assert!(all.look(&rules, &front("chrome"), 30.0).0.first.is_none());
    }

    #[test]
    fn what_windows_does_not_say_changes_nothing() {
        let rules = [
            rule(When::Battery, "", Does::Rest),
            rule(When::Using, "word", Does::Quiet),
        ];
        let mut all = Routines::default();
        let silent = Now::default();
        assert_eq!(all.look(&rules, &silent, 0.0).0, Wanted::default());
        let away = Now {
            plugged: Some(false),
            ..front("word")
        };
        let (wanted, _) = all.look(&rules, &away, 1.0);
        assert!(wanted.rest && wanted.quiet);
        let (wanted, _) = all.look(&rules, &silent, 1000.0);
        assert!(wanted.rest && wanted.quiet, "still as it was");
    }

    #[test]
    fn once_is_once() {
        let rules = [
            rule(When::Using, "word", Does::Free),
            rule(When::Using, "word", Does::Tell),
        ];
        let mut all = Routines::default();
        let (_, once) = all.look(&rules, &front("word"), 0.0);
        assert_eq!(once, [Once::Free, Once::Tell(1)]);
        assert!(all.look(&rules, &front("word"), 5.0).1.is_empty());
        assert!(all.look(&rules, &front("chrome"), 100.0).1.is_empty());
        assert!(
            all.look(&rules, &front("word"), 200.0).1.is_empty(),
            "too soon"
        );
        all.look(&rules, &front("chrome"), 700.0);
        assert_eq!(all.look(&rules, &front("word"), 800.0).1.len(), 2);
    }

    #[test]
    fn the_higher_rule_counts_and_a_removed_one_ends_at_once() {
        let mut rules = vec![
            rule(When::Charger, "", Does::Fast),
            rule(When::Using, "word", Does::Save),
        ];
        let mut all = Routines::default();
        assert_eq!(all.look(&rules, &front("word"), 0.0).0.fast, Some(true));
        rules.remove(0);
        assert_eq!(all.look(&rules, &front("word"), 1.0).0.fast, Some(false));
        rules[0].on = false;
        assert_eq!(all.look(&rules, &front("word"), 2.0).0.fast, None);
        assert!(!all.holds(&rules[0]));
    }

    #[test]
    fn hours_go_over_midnight() {
        let night = Routine {
            from: 22,
            to: 6,
            ..rule(When::Hours, "", Does::Quiet)
        };
        let at = |hour| Now {
            hour: Some(hour),
            ..Now::default()
        };
        for (hour, inside) in [(21, false), (22, true), (0, true), (5, true), (6, false)] {
            assert_eq!(night.holds(&at(hour)), Some(inside), "{hour}");
        }
        assert!(night.wrong().is_none());
        assert_eq!(night.moment(""), "From 22:00 to 6:00");
    }

    #[test]
    fn hours_count_only_on_their_days() {
        let school = Routine {
            from: 8,
            to: 15,
            days: Days::Work,
            ..rule(When::Hours, "", Does::Quiet)
        };
        let at = |day, hour| Now {
            hour: Some(hour),
            day: Some(day),
            ..Now::default()
        };
        assert_eq!(school.holds(&at(4, 9)), Some(true), "Friday");
        assert_eq!(school.holds(&at(5, 9)), Some(false), "Saturday");
        assert_eq!(school.moment(""), "From 8:00 to 15:00, Monday to Friday");
        let night = Routine {
            from: 22,
            to: 7,
            ..school.clone()
        };
        assert_eq!(night.holds(&at(4, 23)), Some(true));
        assert_eq!(night.holds(&at(5, 3)), Some(true), "still Friday's night");
        assert_eq!(night.holds(&at(0, 3)), Some(false), "still Sunday's night");
        assert_eq!(night.holds(&at(6, 23)), Some(false));
        let silent = Now {
            hour: Some(9),
            ..Now::default()
        };
        assert_eq!(school.holds(&silent), None);
    }

    #[test]
    fn a_rule_from_an_older_version_stays_the_same() {
        let old = r#"{"when":"hours","app":"","from":22,"to":7,"does":"quiet","on":true}"#;
        let rule: Routine = serde_json::from_str(old).expect("readable");
        assert_eq!(rule.days, Days::All);
        assert_eq!(rule.key(), "Hours  22 7 Quiet", "so its count goes on");
    }

    #[test]
    fn full_memory_begins_a_rule() {
        let full = Routine {
            from: 85,
            ..rule(When::Memory, "", Does::Free)
        };
        assert!(full.wrong().is_none());
        let at = |percent| Now {
            memory: Some(percent),
            ..Now::default()
        };
        let mut all = Routines::default();
        let rules = [full];
        assert!(all.look(&rules, &at(84), 0.0).1.is_empty());
        assert_eq!(all.look(&rules, &at(85), 1.0).1, [Once::Free]);
        // Going up and down at the limit does not free it again and again.
        all.look(&rules, &at(60), 100.0);
        assert!(all.look(&rules, &at(90), 200.0).1.is_empty());
        assert!(rules[0].holds(&Now::default()).is_none());
    }

    #[test]
    fn a_rule_that_cannot_work_says_why_and_does_nothing() {
        let bad = [
            rule(When::Using, "", Does::First),
            rule(When::Battery, "", Does::First),
            rule(When::Hours, "", Does::Quiet).same_hour(),
            Routine {
                from: 0,
                ..rule(When::Low, "", Does::Tell)
            },
        ];
        for one in &bad {
            assert!(one.wrong().is_some(), "{one:?}");
        }
        let mut all = Routines::default();
        let (wanted, once) = all.look(&bad, &front(""), 0.0);
        assert_eq!((wanted, once.len()), (Wanted::default(), 0));
    }

    impl Routine {
        fn same_hour(mut self) -> Self {
            self.to = self.from;
            self
        }
    }
}
