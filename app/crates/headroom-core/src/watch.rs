//! The slow watcher. Some causes of lag grow for minutes or hours, so one look cannot see them. It only tells;
//! none of these can be mended safely without the person.

use crate::changes::Speed;
use crate::{diagnose::plain, size_text};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What one app holds. The two counts are for its worst process, because Windows limits each process.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holds {
    /// In small letters and without ".exe".
    pub app: String,
    /// Memory that only this app can use, in memory or in the page file.
    pub private: u64,
    /// Windows, menus and the like, and things to draw with. Windows allows 10 000 of each.
    pub windows: u32,
    pub drawing: u32,
    /// Share of the whole processor since the last look.
    pub processor: f64,
    /// Share of the busiest graphics part.
    pub graphics: f64,
    /// Files and other things its worst process holds open.
    pub handles: u32,
    /// How many processes it has.
    pub parts: u32,
    /// Bytes written since its processes started.
    pub written: u64,
    /// Seconds since it was last in front.
    pub away: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Whole {
    pub memory: u64,
    pub processors: u32,
    /// Memory promised to apps, and the most Windows can promise.
    pub promised: Option<(u64, u64)>,
    /// Memory of drivers and Windows itself that can never be moved out.
    pub drivers: Option<u64>,
    /// Free bytes on the Windows drive.
    pub free: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Leak,
    Objects,
    Promised,
    Drivers,
    Graphics,
    Runaway,
    Grown,
    Handles,
    Copies,
    Filling,
    Device,
    Charger,
    Changed,
    Night,
    Weak,
    Drops,
    Again,
    /// Something else than Headroom slowed down the app in front.
    Slowed,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Leak => "Memory that only grows",
            Kind::Objects => "Close to a Windows limit",
            Kind::Promised => "Memory almost given away",
            Kind::Drivers => "A driver holds memory",
            Kind::Graphics => "Graphics part full",
            Kind::Runaway => "Busy without you",
            Kind::Grown => "Holds more than usual",
            Kind::Handles => "Opens things and never closes them",
            Kind::Copies => "Starts itself again and again",
            Kind::Filling => "The drive is filling up",
            Kind::Device => "A device does not work",
            Kind::Charger => "The charger comes and goes",
            Kind::Changed => "A setting was changed",
            Kind::Night => "Loses charge while it sleeps",
            Kind::Weak => "Wi-Fi is weak",
            Kind::Drops => "Wi-Fi comes and goes",
            Kind::Again => "Data gets lost on the way",
            Kind::Slowed => "Kept at the lowest speed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub kind: Kind,
    /// Empty if it is not one app.
    pub app: String,
    pub text: String,
    pub advice: String,
}

const MIB: u64 = 1 << 20;
const MINUTE: f64 = 60.0;
/// A leak is only called one after this long.
const LONG: f64 = 30.0 * MINUTE;
const KEPT: f64 = 3.0 * 60.0 * MINUTE;
/// The same thing is not said again for this long.
const AGAIN: f64 = 6.0 * 60.0 * MINUTE;
const OBJECTS: u32 = 8_000;

/// What one app usually holds on this laptop. Three numbers for each app, however long it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Habit {
    pub looks: f64,
    /// Doublings: 30 is one gigabyte, 31 is two.
    pub level: f64,
    /// How far it is usually away from that, in doublings.
    pub spread: f64,
    /// What it holds now, 0 if it is not running. Not kept.
    pub now: u64,
}

/// Looks before a habit counts. One look a minute makes that four hours of use.
const HABIT: f64 = 240.0;
/// Older looks slowly count less. A new habit is accepted after some days.
const HABIT_MOST: f64 = 2_000.0;
/// Smaller apps never explain why a laptop is slow.
const WORTH_KNOWING: u64 = 100 * MIB;

impl Habit {
    fn learn(&mut self, bytes: u64) {
        let size = (bytes.max(1) as f64).log2();
        if self.looks < 1.0 {
            self.level = size;
        }
        self.looks = (self.looks + 1.0).min(HABIT_MOST);
        let off = (size - self.level).clamp(-1.0, 1.0);
        self.level += off / self.looks;
        self.spread += (off.abs() - self.spread) / self.looks;
    }

    pub fn known(&self) -> bool {
        self.looks >= HABIT
    }

    /// What it holds most of the time.
    pub fn usual(&self) -> u64 {
        self.level.exp2() as u64
    }

    /// The usual range, from low to high.
    pub fn range(&self) -> (f64, f64) {
        let off = (2.0 * self.spread).max(0.1);
        ((self.level - off).exp2(), (self.level + off).exp2())
    }

    /// At least twice the usual, far outside its own ups and downs, and enough to matter on this laptop.
    fn grown(&self, bytes: u64, memory: u64) -> bool {
        let more = (bytes.max(1) as f64).log2() - self.level;
        self.known()
            && more >= (4.0 * self.spread).max(1.0)
            && bytes.saturating_sub(self.usual()) >= (400 * MIB).max(memory / 16)
    }
}

#[derive(Debug, Default)]
pub struct Watch {
    pub habits: HashMap<String, Habit>,
    /// Private memory of each app over time.
    sizes: HashMap<String, Vec<(f64, f64)>>,
    /// Things held open by each app over time.
    handles: HashMap<String, Vec<(f64, f64)>>,
    /// Processes of each app over time.
    parts: HashMap<String, Vec<(f64, f64)>>,
    /// Free space over time, with what each app had written by then.
    room: Vec<(f64, u64, HashMap<String, u64>)>,
    /// Since when something has been going on.
    since: HashMap<(Kind, String), f64>,
    said: HashMap<(Kind, String), f64>,
    /// The app in front that was at the lowest speed at the last look.
    low: Option<String>,
}

/// Growth in bytes a second, and how well a straight line fits, 0 to 1.
fn line(points: &[(f64, f64)]) -> (f64, f64) {
    let n = points.len() as f64;
    let (x, y) = points
        .iter()
        .fold((0.0, 0.0), |(a, b), p| (a + p.0, b + p.1));
    let (x, y) = (x / n, y / n);
    let sums = points.iter().fold((0.0, 0.0, 0.0), |(a, b, c), p| {
        let (dx, dy) = (p.0 - x, p.1 - y);
        (a + dx * dy, b + dx * dx, c + dy * dy)
    });
    if sums.1 <= 0.0 || sums.2 <= 0.0 {
        return (0.0, 0.0);
    }
    (sums.0 / sums.1, sums.0 * sums.0 / (sums.1 * sums.2))
}

fn hours(seconds: f64) -> String {
    match seconds / 3600.0 {
        h if h < 1.5 => "about an hour".into(),
        h if h < 48.0 => format!("about {h:.0} hours"),
        h => format!("about {:.0} days", h / 24.0),
    }
}

/// Notes a number of things and says how far it has climbed, and in how many minutes. Only what goes up in nearly a
/// straight line, has at least doubled and never really falls is a climb. Work makes numbers go up and down.
fn climbs(list: &mut Vec<(f64, f64)>, now: f64, value: u32, least: f64) -> Option<(f64, f64)> {
    let value = f64::from(value);
    list.push((now, value));
    list.retain(|(t, _)| now - t <= KEPT);
    let first = *list.first()?;
    let grown = value - first.1;
    if now - first.0 < LONG || list.len() < 10 || grown < least || grown < first.1 {
        return None;
    }
    let falls = list.windows(2).filter(|w| w[1].1 < w[0].1 * 0.995).count();
    let (speed, straight) = line(list);
    (falls * 10 <= list.len() && straight >= 0.9 && speed > 0.0)
        .then_some((grown, (now - first.0) / MINUTE))
}

impl Watch {
    /// How long this has been going on without a break.
    fn lasting(&mut self, now: f64, kind: Kind, app: &str, there: bool) -> f64 {
        let key = (kind, app.to_string());
        if !there {
            self.since.remove(&key);
            return 0.0;
        }
        now - *self.since.entry(key).or_insert(now)
    }

    fn leaks(&mut self, now: f64, app: &Holds, whole: &Whole) -> Option<Found> {
        let sizes = self.sizes.entry(app.app.clone()).or_default();
        sizes.push((now, app.private as f64));
        sizes.retain(|(t, _)| now - t <= KEPT);
        let first = *sizes.first()?;
        let grown = app.private as f64 - first.1;
        let much = (200 * MIB).max(whole.memory / 25) as f64;
        if now - first.0 < LONG || sizes.len() < 10 || grown < much || grown < first.1 * 0.5 {
            return None;
        }
        // An app that is given work grows in steps and shrinks again. A leak goes up nearly every time.
        let falls = sizes.windows(2).filter(|w| w[1].1 < w[0].1 * 0.995).count();
        let (speed, straight) = line(sizes);
        if falls * 10 > sizes.len() || straight < 0.9 || speed <= 0.0 {
            return None;
        }
        let room = whole
            .promised
            .map(|(used, most)| most.saturating_sub(used) as f64);
        let left = room.map_or(String::new(), |room| {
            format!(" At this speed nothing is left in {}.", hours(room / speed))
        });
        Some(Found {
            kind: Kind::Leak,
            app: app.app.clone(),
            text: format!(
                "{} grew by {} in {:.0} minutes and never gave any back.{left}",
                plain(&app.app),
                size_text(grown as u64),
                (now - first.0) / MINUTE
            ),
            advice: format!(
                "Save your work in {}, close it and open it again. An update may mend it.",
                plain(&app.app)
            ),
        })
    }

    /// Things that are opened and never closed. Windows gives one program 16 million, but the laptop slows down long before.
    fn opens(&mut self, now: f64, app: &Holds) -> Option<Found> {
        let list = self.handles.entry(app.app.clone()).or_default();
        let (grown, minutes) = climbs(list, now, app.handles, 5_000.0)?;
        Some(Found {
            kind: Kind::Handles,
            app: app.app.clone(),
            text: format!(
                "{} opened {grown:.0} files or other things in {minutes:.0} minutes and closed none of them. It holds {} now.",
                plain(&app.app),
                app.handles
            ),
            advice: format!(
                "Save your work in {}, close it and open it again. An update may mend it.",
                plain(&app.app)
            ),
        })
    }

    /// Helpers that an app starts and never ends. Each one takes a little memory, and nobody sees them.
    fn copies(&mut self, now: f64, app: &Holds) -> Option<Found> {
        let list = self.parts.entry(app.app.clone()).or_default();
        let (grown, minutes) = climbs(list, now, app.parts, 25.0)?;
        Some(Found {
            kind: Kind::Copies,
            app: app.app.clone(),
            text: format!(
                "{} started {grown:.0} more helpers in {minutes:.0} minutes and ended none of them. It has {} now.",
                plain(&app.app),
                app.parts
            ),
            advice: format!(
                "Save your work in {}, close it and open it again. An update may mend it.",
                plain(&app.app)
            ),
        })
    }

    /// Space that goes away quickly, and which app wrote that much in the same time.
    fn filling(&mut self, now: f64, apps: &[Holds], whole: &Whole) -> Option<Found> {
        let free = whole.free?;
        let written = apps.iter().map(|a| (a.app.clone(), a.written)).collect();
        self.room.push((now, free, written));
        self.room.retain(|(t, ..)| now - t <= 30.0 * MINUTE);
        let (then, before, wrote) = self.room.first()?;
        let lost = before.saturating_sub(free) as f64;
        let passed = now - then;
        if passed < 5.0 * MINUTE || lost < (1 << 30) as f64 {
            return None;
        }
        let left = free as f64 / (lost / passed);
        // A large download or a game may take much. It matters when the drive would be full soon.
        if left > 3.0 * 3600.0 {
            return None;
        }
        let most = apps
            .iter()
            .filter_map(|a| Some((a, a.written.checked_sub(*wrote.get(&a.app)?)?)))
            .max_by_key(|(_, bytes)| *bytes)
            .filter(|(_, bytes)| *bytes as f64 >= lost / 2.0);
        let who = most.map_or(
            "Which app does it is not certain.".to_string(),
            |(app, bytes)| {
                format!(
                    "Most likely it is {}, which wrote {}.",
                    plain(&app.app),
                    size_text(bytes)
                )
            },
        );
        Some(Found {
            kind: Kind::Filling,
            app: most.map_or(String::new(), |(app, _)| app.app.clone()),
            text: format!(
                "{} of free space went away in {:.0} minutes. At this speed the drive is full in {}. {who}",
                size_text(lost as u64),
                passed / MINUTE,
                hours(left)
            ),
            advice: "If you are not downloading or copying something large, close that app. Storage shows what takes the space.".into(),
        })
    }

    /// Learns what this app usually holds, and says when it is far more for some minutes.
    fn habit(&mut self, now: f64, app: &Holds, whole: &Whole) -> Option<Found> {
        let mut habit = self.habits.get(&app.app).copied().unwrap_or_default();
        if habit.looks < 1.0 && app.private < WORTH_KNOWING {
            return None;
        }
        habit.now = app.private;
        let grown = habit.grown(app.private, whole.memory);
        let usual = habit.usual();
        habit.learn(app.private);
        self.habits.insert(app.app.clone(), habit);
        let long = self.lasting(now, Kind::Grown, &app.app, grown);
        (long >= 5.0 * MINUTE).then(|| Found {
            kind: Kind::Grown,
            app: app.app.clone(),
            text: format!(
                "{} holds {}. On this laptop it is usually around {}.",
                plain(&app.app),
                size_text(app.private),
                size_text(usual)
            ),
            advice: format!(
                "Many open tabs or one large file can be the reason. If not, close {} and open it again. An update of the app can also cause this.",
                plain(&app.app)
            ),
        })
    }

    fn one(&mut self, now: f64, app: &Holds, whole: &Whole) -> Vec<Found> {
        let mut found: Vec<Found> = self.leaks(now, app, whole).into_iter().collect();
        found.extend(self.opens(now, app));
        found.extend(self.copies(now, app));
        // An app that only grows is told about once, not twice.
        found.extend(self.habit(now, app, whole).filter(|_| found.is_empty()));
        let key = app.app.as_str();
        let name = &plain(key);
        let mut tell = |kind, text: String, advice: String| {
            found.push(Found {
                kind,
                app: key.into(),
                text,
                advice,
            });
        };
        let (count, what) = if app.windows >= app.drawing {
            (app.windows, "window parts")
        } else {
            (app.drawing, "drawing parts")
        };
        if count >= OBJECTS {
            tell(
                Kind::Objects,
                format!(
                    "{name} holds {count} {what}. Windows allows 10000 for one program. After that its windows break."
                ),
                format!("Save your work in {name}, close it and open it again."),
            );
        }
        let away = app.away >= MINUTE;
        let full = self.lasting(now, Kind::Graphics, key, app.graphics >= 0.7 && away);
        if full >= MINUTE {
            tell(
                Kind::Graphics,
                format!(
                    "{name} uses {:.0}% of the graphics part while you do something else. That slows down everything that moves on the screen.",
                    app.graphics * 100.0
                ),
                format!(
                    "Pause or close {name}. Windows has a lower turn for graphics, but in our test it did not help."
                ),
            );
        }
        // One whole processor, or a quarter of a small laptop.
        let one = 0.9 / f64::from(whole.processors.max(1));
        let hard = away && app.processor >= one.max(0.10);
        let long = self.lasting(now, Kind::Runaway, key, hard);
        if long >= 10.0 * MINUTE {
            tell(
                Kind::Runaway,
                format!(
                    "{name} has worked hard for {:.0} minutes, and you did not use it in that time.",
                    long / MINUTE
                ),
                format!(
                    "If you did not ask it for something large, close {name} and open it again."
                ),
            );
        }
        found
    }

    /// Leaves out what was said a short while ago.
    fn new_ones(&mut self, now: f64, mut found: Vec<Found>) -> Vec<Found> {
        found.retain(|f| {
            let key = (f.kind, f.app.clone());
            let new = self.said.get(&key).is_none_or(|t| now - t >= AGAIN);
            if new {
                self.said.insert(key, now);
            }
            new
        });
        found
    }

    /// Devices that do not work, with the number that Windows gives the trouble.
    pub fn devices(&mut self, now: f64, broken: &[(String, u32)]) -> Vec<Found> {
        let found = broken.iter().filter_map(|(name, number)| {
            let (what, step) = crate::live::device(*number)?;
            Some(Found {
                kind: Kind::Device,
                app: name.clone(),
                text: format!("{name}: {what}"),
                advice: format!("{step} (Code {number})"),
            })
        });
        let found = found.collect();
        self.new_ones(now, found)
    }

    /// The app in front works behind all others, at the processor and at the drive, in every part of it. A tool that
    /// ended badly can leave that behind, and then the app stays slow until it is opened again. Only Headroom's own
    /// changes are left out by the caller.
    pub fn slowed(&mut self, now: f64, app: &str, speeds: &[Speed]) -> Vec<Found> {
        let low = |s: &Speed| s.priority == Speed::CALM.priority && s.drive <= Speed::CALM.drive;
        if speeds.is_empty() || !speeds.iter().all(low) {
            self.low = None;
            return Vec::new();
        }
        // Twice in a row, because another tool may be changing it at this moment.
        if self.low.replace(app.into()).as_deref() != Some(app) {
            return Vec::new();
        }
        let name = plain(app);
        let found = Found {
            kind: Kind::Slowed,
            app: app.into(),
            text: format!(
                "{name} is in front, but Windows lets every other app go first. Something slowed it down and never took that back."
            ),
            advice: format!(
                "Save your work in {name}, close it and open it again. Then it has its usual speed."
            ),
        };
        self.new_ones(now, vec![found])
    }

    /// Called about once a minute with every app. Gives what is new, the worst kind of each app only once.
    pub fn see(&mut self, now: f64, apps: &[Holds], whole: &Whole) -> Vec<Found> {
        let here = |name: &String| apps.iter().any(|a| a.app == *name);
        // An app that was closed starts from the beginning.
        self.sizes.retain(|name, _| here(name));
        self.handles.retain(|name, _| here(name));
        self.parts.retain(|name, _| here(name));
        self.habits.values_mut().for_each(|h| h.now = 0);
        self.since
            .retain(|(_, name), _| name.is_empty() || here(name));
        let mut found: Vec<Found> = self.filling(now, apps, whole).into_iter().collect();
        for app in apps {
            found.extend(self.one(now, app, whole));
        }
        if let Some((used, most)) = whole.promised.filter(|(u, m)| *m > 0 && *u * 10 >= *m * 9) {
            let mut large: Vec<&Holds> = apps.iter().collect();
            large.sort_by_key(|a| std::cmp::Reverse(a.private));
            let names = large.iter().take(3);
            let names: Vec<String> = names
                .map(|a| format!("{} ({})", plain(&a.app), size_text(a.private)))
                .collect();
            found.push(Found {
                kind: Kind::Promised,
                app: String::new(),
                text: format!(
                    "Windows has promised apps {} of the {} it can give. When nothing is left, apps can close and lose work.",
                    size_text(used),
                    size_text(most)
                ),
                advice: format!("Save your work. Then close one of the largest: {}.", names.join(", ")),
            });
        }
        if let Some(held) = whole
            .drivers
            .filter(|h| *h >= (1024 * MIB).max(whole.memory / 8))
        {
            found.push(Found {
                kind: Kind::Drivers,
                app: String::new(),
                text: format!(
                    "Drivers and Windows itself hold {} that can never be moved out. Usual is a few hundred MB.",
                    size_text(held)
                ),
                advice: "Closing apps will not help. Restart the laptop, then install driver updates.".into(),
            });
        }
        self.new_ones(now, found)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_app_that_was_left_slow_is_named_after_two_looks() {
        let mut watch = Watch::default();
        let usual = Speed {
            priority: 0x20,
            throttle: (0, 0),
            drive: 2,
            memory: 5,
        };
        assert!(watch.slowed(0.0, "sample", &[Speed::CALM; 2]).is_empty());
        let found = watch.slowed(60.0, "sample", &[Speed::CALM; 2]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Slowed);
        // A browser that lets only its hidden tabs wait is as usual.
        let parts = [usual, Speed::CALM];
        assert!(watch.slowed(120.0, "browser", &parts).is_empty());
        assert!(watch.slowed(180.0, "browser", &parts).is_empty());
    }

    use super::*;

    #[test]
    fn open_files_that_are_never_closed_are_found() {
        let look = |grows: bool| {
            let mut watch = Watch::default();
            let mut kinds = Vec::new();
            for minute in 0..60_u32 {
                let one = Holds {
                    handles: if grows {
                        500 + minute * 300
                    } else {
                        9_000 + minute % 7 * 900
                    },
                    ..app(50 * MIB)
                };
                let found = watch.see(f64::from(minute) * MINUTE, &[one], &whole());
                kinds.extend(found.iter().map(|f| f.kind));
            }
            kinds
        };
        assert_eq!(look(true), [Kind::Handles]);
        assert!(look(false).is_empty());
    }

    #[test]
    fn helpers_that_are_left_behind_are_found() {
        let look = |parts: fn(u32) -> u32| {
            let mut watch = Watch::default();
            let mut kinds = Vec::new();
            for minute in 0..60_u32 {
                let one = Holds {
                    parts: parts(minute),
                    ..app(50 * MIB)
                };
                let found = watch.see(f64::from(minute) * MINUTE, &[one], &whole());
                kinds.extend(found.iter().map(|f| f.kind));
            }
            kinds
        };
        assert_eq!(look(|m| 2 + m), [Kind::Copies], "one more each minute");
        assert!(look(|m| 12 + m % 9 * 6).is_empty(), "work comes and goes");
        assert!(
            look(|m| if m < 20 { 5 } else { 45 }).is_empty(),
            "many pages opened at once"
        );
    }

    #[test]
    fn a_drive_that_fills_up_names_who_writes() {
        let look = |each: u64, free: u64| {
            let mut watch = Watch::default();
            let mut all = Vec::new();
            for minute in 0..40_u64 {
                let one = Holds {
                    written: minute * each,
                    ..app(50 * MIB)
                };
                let state = Whole {
                    free: Some(free.saturating_sub(minute * each)),
                    ..whole()
                };
                all.extend(watch.see(minute as f64 * MINUTE, &[one], &state));
            }
            all
        };
        let found = look(300 * MIB, 40 * GIB);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].kind == Kind::Filling && found[0].app == "chat");
        assert!(look(300 * MIB, 200 * GIB).is_empty(), "there is time");
        assert!(look(MIB, 40 * GIB).is_empty(), "that is nothing");
    }

    const GIB: u64 = 1 << 30;

    fn whole() -> Whole {
        Whole {
            memory: 8 * GIB,
            processors: 8,
            promised: Some((6 * GIB, 16 * GIB)),
            drivers: Some(400 * MIB),
            free: Some(50 * GIB),
        }
    }

    fn app(private: u64) -> Holds {
        Holds {
            app: "chat".into(),
            private,
            away: 600.0,
            ..Default::default()
        }
    }

    fn kinds(found: &[Found]) -> Vec<Kind> {
        found.iter().map(|f| f.kind).collect()
    }

    /// Looks once a minute at an app whose size, in MB, follows this rule.
    fn follow(minutes: u32, size: impl Fn(u32) -> u64) -> Vec<Found> {
        let mut watch = Watch::default();
        (0..minutes)
            .flat_map(|m| watch.see(f64::from(m) * MINUTE, &[app(size(m) * MIB)], &whole()))
            .collect()
    }

    #[test]
    fn a_leak_is_found_and_said_once() {
        let found = follow(120, |m| 300 + 12 * u64::from(m));
        assert_eq!(kinds(&found), [Kind::Leak]);
        assert!(found[0].text.contains("Chat grew by"), "{}", found[0].text);
        assert!(found[0].text.contains("hours"), "{}", found[0].text);
    }

    #[test]
    fn ordinary_apps_are_not_called_leaks() {
        assert!(follow(200, |_| 900).is_empty(), "large, but steady");
        assert!(
            follow(200, |m| if m < 20 { 200 } else { 900 }).is_empty(),
            "opened something"
        );
        assert!(
            follow(200, |m| 300 + u64::from(m % 25) * 40).is_empty(),
            "goes up and down"
        );
        assert!(
            follow(200, |m| 300 + u64::from(m) / 3).is_empty(),
            "grows a little"
        );
        assert!(
            follow(25, |m| 300 + 40 * u64::from(m)).is_empty(),
            "too early to say"
        );
    }

    #[test]
    fn an_app_is_compared_with_its_own_habit() {
        let found = follow(300, |m| {
            if m < 280 {
                600 + u64::from(m % 5) * 30
            } else {
                1900
            }
        });
        assert_eq!(kinds(&found), [Kind::Grown]);
        assert!(
            found[0].text.contains("holds 1.9 GB") && found[0].text.contains("around 6"),
            "{}",
            found[0].text
        );
        assert!(
            follow(300, |m| if m < 280 { 100 } else { 300 }).is_empty(),
            "three times as much, but too little to matter"
        );
        assert!(
            follow(200, |m| if m < 180 { 600 } else { 1900 }).is_empty(),
            "not known long enough"
        );
        assert!(
            follow(400, |m| if m % 40 < 20 { 500 } else { 1900 }).is_empty(),
            "it always goes up and down that much"
        );
    }

    #[test]
    fn a_new_habit_is_accepted_after_a_while() {
        let mut habit = Habit::default();
        (0..2_000).for_each(|_| habit.learn(600 * MIB));
        assert!(habit.grown(1_800 * MIB, 8 * GIB));
        (0..3_000).for_each(|_| habit.learn(1_800 * MIB));
        assert!(!habit.grown(1_800 * MIB, 8 * GIB));
        let (low, high) = habit.range();
        assert!(low < habit.usual() as f64 && high > habit.usual() as f64);
    }

    #[test]
    fn limits_of_windows_are_seen_before_they_are_reached() {
        let mut watch = Watch::default();
        let mut near = app(GIB);
        near.drawing = 8_600;
        let mut state = whole();
        assert_eq!(
            kinds(&watch.see(0.0, &[near.clone()], &state)),
            [Kind::Objects]
        );
        assert!(watch.see(60.0, &[near], &state).is_empty(), "said already");
        state.promised = Some((15 * GIB, 16 * GIB));
        state.drivers = Some(2 * GIB);
        let found = watch.see(120.0, &[app(3 * GIB)], &state);
        assert_eq!(kinds(&found), [Kind::Promised, Kind::Drivers]);
        assert!(
            found[0].advice.contains("Chat (3.0 GB)"),
            "{}",
            found[0].advice
        );
    }

    #[test]
    fn hard_work_counts_only_behind_the_back() {
        let run = |away: f64, processor: f64, graphics: f64| {
            let mut watch = Watch::default();
            let one = Holds {
                away,
                processor,
                graphics,
                ..app(GIB)
            };
            let found: Vec<Found> = (0..15)
                .flat_map(|m| {
                    watch.see(f64::from(m) * MINUTE, std::slice::from_ref(&one), &whole())
                })
                .collect();
            kinds(&found)
        };
        assert_eq!(run(900.0, 0.3, 0.0), [Kind::Runaway]);
        assert_eq!(run(900.0, 0.0, 0.9), [Kind::Graphics]);
        assert!(run(0.0, 0.9, 0.9).is_empty(), "the person uses it");
        assert!(run(900.0, 0.05, 0.1).is_empty());
    }
}
