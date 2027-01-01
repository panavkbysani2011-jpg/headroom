//! What Home offers: at most three things that a reading on this laptop made true, never general advice.
//! Need decides. What the person pressed or closed before may only move a card up or down a little.

use crate::{
    again::{Thing, words},
    cases::Case,
    changed::Slower,
    diagnose::plain,
    missing::Missing,
    numbers::{Day, More, Number, full_in, more_memory},
    records::{Record, Trouble},
    size_text,
    smooth::Cause,
    story::{Event, What},
    watch::{Found, Kind},
};
use std::collections::{BTreeMap, HashSet};

const DAY: u64 = 86_400;
/// Bytes from which a forgotten app is worth a word.
const FORGOTTEN: u64 = 150 << 20;
/// Days without a look until an app counts as forgotten.
const DAYS: u64 = 2;
/// How many there are place for.
pub const PLACES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Topic {
    Speed,
    Startup,
    Space,
    Battery,
    Heat,
    Internet,
    Drives,
    Crashes,
    Files,
    Helpers,
    Again,
}

impl Topic {
    const ALL: [Topic; 11] = [
        Topic::Speed,
        Topic::Startup,
        Topic::Space,
        Topic::Battery,
        Topic::Heat,
        Topic::Internet,
        Topic::Drives,
        Topic::Crashes,
        Topic::Files,
        Topic::Helpers,
        Topic::Again,
    ];

    /// "Less about ..."
    pub fn word(self) -> &'static str {
        match self {
            Topic::Speed => "speed",
            Topic::Startup => "startup",
            Topic::Space => "space",
            Topic::Battery => "battery",
            Topic::Heat => "heat",
            Topic::Internet => "internet",
            Topic::Drives => "drives",
            Topic::Crashes => "crashes",
            Topic::Files => "files",
            Topic::Helpers => "helpers in the background",
            Topic::Again => "what was open before",
        }
    }
}

/// Where the button leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
    Space,
    Startup,
    Programs,
    Crashes,
    Watchdog,
    Battery,
    Laptop,
    Memory,
    Network,
    App(String),
    /// The card about this file.
    File(std::path::PathBuf),
    /// Opens what was open before the restart.
    Again,
    /// Automatic help is switched on.
    Help,
    /// The days before and after it got worse.
    Since,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The same for the same matter on another day.
    pub key: String,
    pub topic: Topic,
    /// 0 to 1.
    pub sure: f64,
    pub need: f64,
    pub title: String,
    /// The reading behind it.
    pub why: String,
    pub button: &'static str,
    pub goes: Goes,
}

/// What is known at this moment. Anything that was not read stays `None` or empty.
#[derive(Default)]
pub struct Seen<'a> {
    pub now: u64,
    /// Free and all bytes of the Windows drive.
    pub space: Option<(u64, u64)>,
    pub days: &'a [Day],
    /// Since when it stutters more than before.
    pub slower: Option<Slower>,
    pub events: &'a [Event],
    pub found: &'a [Found],
    pub cases: &'a [Case],
    /// What Windows wrote down in the last weeks.
    pub records: &'a [Record],
    /// Names of the startup apps that are on, and of those that came since the person last looked.
    pub startup: Vec<String>,
    pub new_startup: Vec<String>,
    /// Name, size and seconds since 1970 of the last opening.
    pub unopened: Vec<(String, u64, u64)>,
    /// What the battery still holds of what it held when new.
    pub wear: Option<f64>,
    /// It gets emptier although the charger is in.
    pub draining: bool,
    pub helps: bool,
    /// Documents that were changed today in a folder that gets emptied.
    pub loose: &'a [std::path::PathBuf],
    pub missing: &'a [Missing],
    /// What was open before the last restart and is not open now.
    pub back: &'a [Thing],
    /// Apps with a window that nobody looked at for days: name, days and bytes of memory. The largest first.
    pub forgotten: &'a [(String, u64, u64)],
}

/// One open app: name, bytes of memory, when it was started and when it was last in front, in seconds since 1970.
pub type Open = (String, u64, u64, Option<u64>);

/// Apps that are open but were not looked at for days, the largest first: name, days, bytes. `used` are the days on which
/// the laptop was used, because a laptop that lay in a bag says nothing about an app.
pub fn forgotten(open: &[Open], used: usize, now: u64) -> Vec<(String, u64, u64)> {
    let days = |started: u64, front: Option<u64>| {
        now.saturating_sub(started.max(front.unwrap_or(0))) / DAY
    };
    let mut all: Vec<_> = open
        .iter()
        .map(|(app, memory, started, front)| (app.clone(), days(*started, *front), *memory))
        .filter(|(_, days, memory)| *days >= DAYS && *memory >= FORGOTTEN && used >= DAYS as usize)
        .collect();
    all.sort_by_key(|(_, _, memory)| std::cmp::Reverse(*memory));
    all
}

/// How the line about full memory begins, see `name_the_cause` in the keeper.
pub const FULL: &str = "Memory was almost full. ";
/// So long the story of it is news, and so soon after it belongs to it what Headroom did.
const NEWS: u64 = 12 * 3600;
const AFTER: u64 = 30 * 60;
/// While it lasts, Home shows the app itself with its buttons.
const OVER: u64 = 5 * 60;

/// The last time memory was almost full, and what Headroom did about it, in words.
fn trouble(events: &[Event], now: u64) -> Option<(&Event, String)> {
    let event = { events.iter() }
        .filter(|e| e.what == What::Found && e.text.starts_with(FULL) && !e.apps.is_empty())
        .filter(|e| (OVER..NEWS).contains(&now.saturating_sub(e.at)))
        .max_by_key(|e| e.at)?;
    let near = |e: &&Event| {
        e.helped() && e.cause == Some(Cause::Memory) && e.at.abs_diff(event.at) <= AFTER
    };
    let apps: std::collections::BTreeSet<String> = { events.iter() }
        .filter(near)
        .flat_map(|e| e.apps.split(", "))
        .filter(|app| !app.is_empty())
        .map(plain)
        .collect();
    let done = match apps.len() {
        0 => String::new(),
        1..=3 => format!(
            " Headroom made room with {}.",
            apps.into_iter().collect::<Vec<_>>().join(", ")
        ),
        n => format!(" Headroom made room with {n} apps in the background."),
    };
    Some((event, done))
}

/// "20 minutes ago"
fn since(then: u64, now: u64) -> String {
    match now.saturating_sub(then) / 60 {
        m if m < 60 => format!("{m} minutes ago"),
        m if m < 120 => "an hour ago".into(),
        m => format!("{} hours ago", m / 60),
    }
}

/// Between the two values from 0 to 1.
fn line(value: f64, zero: f64, one: f64) -> f64 {
    ((value - zero) / (one - zero)).clamp(0.0, 1.0)
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

pub fn cards(seen: &Seen) -> Vec<Card> {
    let mut all = Vec::new();
    let mut add =
        |key: String, topic, (sure, need): (f64, f64), title: String, why: String, button, goes| {
            if need > 0.0 {
                all.push(Card {
                    key,
                    topic,
                    sure,
                    need,
                    title,
                    why,
                    button,
                    goes,
                });
            }
        };

    if let Some((free, total)) = seen.space {
        let share = free as f64 / total.max(1) as f64;
        let days = full_in(seen.days).filter(|days| *days <= 90.0);
        let soon = days.map_or(0.0, |days| line(days, 90.0, 7.0));
        let title = if let Some(days) = days {
            format!(
                "The Windows drive is full in about {}",
                match days {
                    d if d < 14.0 => format!("{:.0} days", d.max(1.0)),
                    d => format!("{:.0} weeks", d / 7.0),
                }
            )
        } else {
            format!("{} left on the Windows drive", size_text(free))
        };
        add(
            "space".into(),
            Topic::Space,
            (0.95, line(share, 0.2, 0.05).max(soon)),
            title,
            format!(
                "{} of {} are free.{}",
                size_text(free),
                size_text(total),
                if days.is_some() {
                    " Counted from how it shrank here in the last days."
                } else {
                    ""
                }
            ),
            "See what is large",
            Goes::Space,
        );
    }

    if let Some(slower) = &seen.slower {
        add(
            format!("slower {}", slower.day),
            Topic::Speed,
            (0.8, 0.85),
            format!("It got slower {}", slower.when),
            slower.text.clone(),
            "See what changed",
            Goes::Since,
        );
    }

    if let Some((event, done)) = trouble(seen.events, seen.now) {
        let app = event.apps.clone();
        add(
            format!("full {}", event.at),
            Topic::Speed,
            (0.95, 0.9),
            format!("Memory was almost full {}", since(event.at, seen.now)),
            format!(
                "{}{done}",
                // The words of that moment ask to do something, and that moment is over.
                event
                    .text
                    .strip_prefix(FULL)
                    .and_then(|text| text.split(". ").next())
                    .map_or(String::new(), |text| {
                        let text = text.replace(" holds ", " held ").replace(" now", "");
                        format!("{}.", text.trim_end_matches('.'))
                    })
            ),
            "See its page",
            Goes::App(app),
        );
    }

    let size: u64 = seen.unopened.iter().map(|(_, size, _)| size).sum();
    if let Some((name, one, at)) = seen.unopened.iter().max_by_key(|(_, size, _)| *size) {
        let months = seen.now.saturating_sub(*at) / (30 * DAY);
        let more = seen.unopened.len() - 1;
        add(
            "unopened".into(),
            Topic::Space,
            (0.75, line(size as f64, 0.5e9, 10e9)),
            format!("{} are used by apps you no longer open", size_text(size)),
            format!(
                "{name} takes {} and was last opened {months} months ago{}.",
                size_text(*one),
                match more {
                    0 => String::new(),
                    1 => ". There is one more".into(),
                    n => format!(". There are {n} more"),
                }
            ),
            "Look at them",
            Goes::Programs,
        );
    }

    if let Some(name) = seen.new_startup.first() {
        let more = seen.new_startup.len() > 1;
        add(
            format!("new-startup {name}"),
            Topic::Startup,
            (0.95, 0.5),
            format!("{name} now opens with Windows"),
            if more {
                format!(
                    "And {} more since you last looked.",
                    seen.new_startup.len() - 1
                )
            } else {
                "It was not in the list when you last looked.".into()
            },
            "Keep or switch off",
            Goes::Startup,
        );
    }
    let count = seen.startup.len();
    add(
        "startup".into(),
        Topic::Startup,
        (0.95, line(count as f64, 5.0, 14.0)),
        format!("{count} apps open with Windows"),
        "Each one makes the first minutes slower. Your files and the apps themselves stay.".into(),
        "Choose which",
        Goes::Startup,
    );

    if let Some(file) = seen.loose.first() {
        let name = file
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().to_string());
        let more = match seen.loose.len() {
            1 => String::new(),
            n => format!(" There are {} more.", n - 1),
        };
        add(
            format!("loose {name}"),
            Topic::Files,
            // Lost work cannot be brought back, so nothing goes before it.
            (0.9, 1.0),
            format!("{name} lies in a folder that gets emptied"),
            format!(
                "You changed it today. That happens when a file is opened straight from a mail or a ZIP. Use Save as, into Documents.{more}"
            ),
            "Show me",
            Goes::File(file.clone()),
        );
    }
    if let Some((app, days, memory)) = seen.forgotten.first() {
        let others = match seen.forgotten.len() - 1 {
            0 => String::new(),
            1 => " One other app is the same.".into(),
            n => format!(" {n} other apps are the same."),
        };
        add(
            format!("forgotten-{app}"),
            Topic::Speed,
            (
                1.0,
                line(*memory as f64, FORGOTTEN as f64 / 2.0, 1e9).max(0.3),
            ),
            format!("{} is open and was not used for {days} days", plain(app)),
            format!("It holds {} of memory.{others}", size_text(*memory)),
            "Look",
            Goes::App(app.clone()),
        );
    }
    // One small thing is opened faster by hand.
    if seen.back.len() > 1 {
        add(
            "again".into(),
            Topic::Again,
            (1.0, 0.95),
            "Open what was open before the restart?".into(),
            format!(
                "{}. They open small, one after the other. What was inside them is not kept by Headroom.",
                words(seen.back)
            ),
            "Open them",
            Goes::Again,
        );
    }
    if let Some(one) = seen.missing.first() {
        add(
            format!("missing {} {}", one.app, one.last),
            Topic::Helpers,
            (0.7, 0.7),
            format!("{} usually runs, but not any more", plain(&one.app)),
            format!(
                "It ran on {} of {} days without being opened, and not on the last {}. If it saves or protects something, look at it. If you removed it, that is fine.",
                one.usual.0, one.usual.1, one.days
            ),
            "See what starts",
            Goes::Startup,
        );
    }

    speed(seen, &mut add);

    if let Some(share) = seen.wear {
        // Said again only after another ten points.
        let step = (share * 10.0).floor() as u32 * 10;
        add(
            format!("wear {step}"),
            Topic::Battery,
            (0.95, 0.6 * line(share, 0.7, 0.4)),
            format!(
                "The battery holds {:.0}% of what it held when new",
                share * 100.0
            ),
            "That is wear, not a mistake. No program can bring it back, but it can be made slower."
                .into(),
            "See its history",
            Goes::Battery,
        );
    }
    if seen.draining {
        add(
            "draining".into(),
            Topic::Battery,
            (0.95, 0.9),
            "It gets emptier although the charger is in".into(),
            "The charger may be too weak, or the cable is loose.".into(),
            "See the numbers",
            Goes::Battery,
        );
    }

    if let Some(case) = seen
        .cases
        .iter()
        .filter(|c| c.last + 7 * DAY > seen.now)
        .max_by_key(|c| lately(c))
    {
        let n = lately(case);
        add(
            format!("case {}", case.app),
            Topic::Crashes,
            (0.95, line(n as f64, 1.0, 8.0)),
            format!("{} broke {} this week", plain(&case.app), times(n)),
            case.answer.clone(),
            "See why",
            Goes::Crashes,
        );
    }

    // Kind, days looked at, from how many it counts, how many are as bad as it gets, words and place.
    type Line = (
        Trouble,
        u64,
        (f64, f64),
        Topic,
        &'static str,
        &'static str,
        &'static str,
        Goes,
    );
    let lines: [Line; 7] = [
        (
            Trouble::Failing,
            30,
            (0.0, 1.0),
            Topic::Drives,
            "A drive says that it may fail soon",
            "Copy what you cannot lose today. Everything else can wait.",
            "See which drive",
            Goes::Crashes,
        ),
        (
            Trouble::Drive,
            30,
            (1.0, 6.0),
            Topic::Drives,
            "A drive answered too late or wrongly",
            "Often a loose cable or a drive that gets old. Keep a copy of your files somewhere else.",
            "See when",
            Goes::Crashes,
        ),
        (
            Trouble::Sudden,
            30,
            (0.0, 3.0),
            Topic::Crashes,
            "The laptop ended without shutting down",
            "Crashes tells what Windows knows about each time.",
            "See what is known",
            Goes::Crashes,
        ),
        (
            Trouble::Hot,
            14,
            (0.0, 1.0),
            Topic::Heat,
            "It switched itself off because it was too hot",
            "Dust in the fan is the usual reason. The cooling check takes about two minutes.",
            "Check the cooling",
            Goes::Laptop,
        ),
        (
            Trouble::Graphics,
            7,
            (2.0, 8.0),
            Topic::Crashes,
            "The screen driver had to start again",
            "A new driver from the maker of the laptop often helps.",
            "See when",
            Goes::Crashes,
        ),
        (
            Trouble::Update,
            30,
            (2.0, 6.0),
            Topic::Crashes,
            "Updates did not go in",
            "Often there is too little space, or a restart is waiting.",
            "See which",
            Goes::Crashes,
        ),
        (
            Trouble::Dropped,
            7,
            (3.0, 15.0),
            Topic::Internet,
            "The Wi-Fi went away and came back",
            "It is lost between the laptop and the router, not behind it.",
            "See the network",
            Goes::Network,
        ),
    ];
    for (what, days, (zero, one), topic, title, why, button, goes) in lines {
        let from = seen.now.saturating_sub(days * DAY);
        let count = seen.records.iter();
        let count = count.filter(|r| r.what == what && r.at >= from).count();
        add(
            format!("record {}", what.word()),
            topic,
            (0.95, line(count as f64, zero, one)),
            title.into(),
            format!(
                "Windows wrote it down {} in {days} days. {why}",
                times(count)
            ),
            button,
            goes,
        );
    }

    for one in seen.found {
        let (topic, need, button, goes) = match one.kind {
            Kind::Filling | Kind::Changed => continue,
            Kind::Weak | Kind::Drops | Kind::Again => {
                (Topic::Internet, 0.6, "See the network", Goes::Network)
            }
            Kind::Device => (Topic::Drives, 0.7, "See which", Goes::Watchdog),
            Kind::Charger | Kind::Night => (Topic::Battery, 0.6, "See the battery", Goes::Battery),
            _ if !one.app.is_empty() => {
                (Topic::Speed, 0.7, "Look at it", Goes::App(one.app.clone()))
            }
            _ => (Topic::Speed, 0.6, "See the memory", Goes::Memory),
        };
        let title = if one.app.is_empty() {
            one.kind.title().to_string()
        } else {
            format!("{}: {}", plain(&one.app), one.kind.title().to_lowercase())
        };
        let key = format!("{:?} {}", one.kind, one.app);
        add(
            key,
            topic,
            (0.75, need),
            title,
            one.text.clone(),
            button,
            goes,
        );
    }
    all
}

/// How often it crashed or froze in the last seven days.
fn lately(case: &Case) -> usize {
    let from = case.days.len().saturating_sub(7);
    case.days[from..].iter().map(|n| usize::from(*n)).sum()
}

fn speed(
    seen: &Seen,
    add: &mut impl FnMut(String, Topic, (f64, f64), String, String, &'static str, Goes),
) {
    let week = seen.now.saturating_sub(7 * DAY);
    let stutters: Vec<&Event> = seen
        .events
        .iter()
        .filter(|e| e.what == What::Stutter && e.at >= week)
        .collect();
    if stutters.len() >= 5 {
        let mut by_app: BTreeMap<&str, usize> = BTreeMap::new();
        for one in &stutters {
            *by_app.entry(one.apps.as_str()).or_default() += 1;
        }
        let whole = ["", "the whole laptop"];
        let worst = by_app
            .into_iter()
            .filter(|(app, _)| !whole.contains(app))
            .max_by_key(|(_, n)| *n);
        let all = stutters.len();
        if let Some((app, n)) = worst.filter(|(_, n)| *n >= 5 && *n as f64 >= 0.4 * all as f64) {
            add(
                format!("stutter {app}"),
                Topic::Speed,
                (0.75, line(n as f64 / all as f64, 0.3, 0.9)),
                format!(
                    "{} stood still in {n} of {all} stutters this week",
                    plain(app)
                ),
                "It was in front when it happened. Its page shows what else was going on.".into(),
                "Open its page",
                Goes::App(app.into()),
            );
        }
        let eased = |e: &&&Event| e.cause.is_some();
        let could = stutters.iter().filter(eased).count();
        if !seen.helps && could >= 3 {
            add(
                "help".into(),
                Topic::Speed,
                (0.75, line(could as f64, 2.0, 10.0)),
                format!("{could} stutters this week had a cause that Headroom can ease"),
                "Automatic help is switched off. Everything it does can be undone.".into(),
                "Turn on help",
                Goes::Help,
            );
        }
        let before = seen.days.len().saturating_sub(7);
        let older = &seen.days[..before];
        if older.len() >= 7 {
            let usual = older.iter().map(|d| d.stutters).sum::<f64>() / older.len() as f64 * 7.0;
            let ratio = all as f64 / usual.max(1.0);
            add(
                "stutters".into(),
                Topic::Speed,
                (0.75, line(ratio, 1.5, 4.0)),
                format!("It stuttered {ratio:.1} times as often as usual this week"),
                format!("{all} stutters in 7 days, before that about {usual:.0}."),
                "See when and why",
                Goes::Watchdog,
            );
        }
    }
    if let More::Yes(share) = more_memory(seen.days) {
        add(
            "memory".into(),
            Topic::Speed,
            (0.75, line(share, 0.0, 0.3).max(0.4)),
            "More memory would be felt here".into(),
            format!(
                "Memory was short in {:.0}% of the time on this laptop.",
                share * 100.0
            ),
            "See what fits",
            Goes::Memory,
        );
    }
}

/// Points before anything was learned: three of ten cards are pressed. My own first guess, soon outweighed.
const START: (f64, f64) = (1.2, 2.8);
const HALF: f64 = 30.0;

/// What the person did with a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Pressed,
    NotNow,
    Less,
    /// It was looked at for a while and not pressed. Counted once a day.
    Passed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Liking {
    yes: f64,
    no: f64,
    at: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shown {
    /// Days on which it stood there without an answer.
    days: f64,
    last: u64,
    /// Since when it has its place, or 0.
    since: u64,
    /// Not before then.
    rests: u64,
}

/// What was learned from the replies. Never leaves the laptop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taste {
    topics: BTreeMap<Topic, Liking>,
    rests: BTreeMap<Topic, u64>,
    shown: BTreeMap<String, Shown>,
    /// When a card last had to make room for another.
    changed: u64,
}

impl Taste {
    fn liking(&self, topic: Topic, now: u64) -> (f64, f64) {
        let Some(l) = self.topics.get(&topic) else {
            return START;
        };
        let left = 0.5f64.powf(now.saturating_sub(l.at) as f64 / DAY as f64 / HALF);
        (
            START.0 + (l.yes - START.0) * left,
            START.1 + (l.no - START.1) * left,
        )
    }

    /// How likely a card of this kind is welcome, 0 to 1.
    pub fn chance(&self, topic: Topic, now: u64) -> f64 {
        let (yes, no) = self.liking(topic, now);
        yes / (yes + no)
    }

    fn worth(&self, card: &Card, now: u64) -> f64 {
        let shown = self.shown.get(&card.key).copied().unwrap_or_default();
        let tired = 0.5f64.powf(shown.days / 4.0);
        let held = if shown.since > 0 { 1.25 } else { 1.0 };
        card.sure * card.need * (0.4 + 0.6 * self.chance(card.topic, now)) * tired * held
    }

    /// The best ones, one for each topic. At most one gives way to another in a day, and only after three days.
    pub fn choose(&mut self, now: u64, cards: &[Card]) -> Vec<Card> {
        let there: HashSet<&str> = cards.iter().map(|c| c.key.as_str()).collect();
        for (key, shown) in &mut self.shown {
            if !there.contains(key.as_str()) || shown.rests > now {
                shown.since = 0;
            }
        }
        let resting = |c: &&Card| {
            self.rests.get(&c.topic).is_some_and(|until| *until > now)
                || self.shown.get(&c.key).is_some_and(|s| s.rests > now)
        };
        let mut free: Vec<&Card> = cards.iter().filter(|c| !resting(c)).collect();
        free.sort_by(|a, b| {
            let worth = self.worth(b, now).total_cmp(&self.worth(a, now));
            worth.then_with(|| a.key.cmp(&b.key))
        });
        let since = |c: &Card| self.shown.get(&c.key).map_or(0, |s| s.since);
        let mut chosen: Vec<&Card> = Vec::new();
        for card in free.iter().filter(|c| since(c) > 0) {
            if chosen.len() < PLACES && chosen.iter().all(|c| c.topic != card.topic) {
                chosen.push(card);
            }
        }
        for card in &free {
            if since(card) > 0 {
                continue;
            }
            let same = chosen.iter().position(|c| c.topic == card.topic);
            if same.is_none() && chosen.len() < PLACES {
                chosen.push(card);
                continue;
            }
            if self.changed + DAY > now {
                continue;
            }
            // The weakest one, or the one about the same thing, gives way.
            let Some(at) = same.or(chosen.len().checked_sub(1)) else {
                continue;
            };
            let old = chosen[at];
            let long = since(old) == 0 || since(old) + 3 * DAY <= now + PLACES as u64;
            if long && self.worth(card, now) > self.worth(old, now) {
                chosen[at] = card;
                self.changed = now;
                break;
            }
        }
        // Work that is about to be lost does not wait for a free place.
        if let Some(urgent) = free
            .iter()
            .find(|c| c.need >= 1.0 && c.topic == Topic::Files)
            && !chosen.iter().any(|c| c.key == urgent.key)
        {
            chosen.truncate(PLACES - 1);
            chosen.push(urgent);
            self.changed = now;
        }
        let mut chosen: Vec<Card> = chosen.into_iter().cloned().collect();
        for (key, shown) in &mut self.shown {
            if !chosen.iter().any(|c| c.key == *key) {
                shown.since = 0;
            }
        }
        // A second apart, so that the best one comes first and nothing changes its place later.
        for (rank, card) in chosen.iter().enumerate() {
            let shown = self.shown.entry(card.key.clone()).or_default();
            if shown.since == 0 {
                shown.since = now + rank as u64;
            }
        }
        chosen.sort_by_key(|c| self.shown.get(&c.key).map_or(0, |s| s.since));
        chosen
    }

    pub fn reply(&mut self, now: u64, card: &Card, reply: Reply) {
        let (mut yes, mut no) = self.liking(card.topic, now);
        let shown = self.shown.entry(card.key.clone()).or_default();
        match reply {
            Reply::Pressed => {
                yes += 1.0;
                shown.days = 0.0;
            }
            Reply::NotNow => {
                no += 1.0;
                shown.rests = now + 14 * DAY;
            }
            Reply::Less => {
                no += 3.0;
                shown.rests = now + 14 * DAY;
                self.rests.insert(card.topic, now + 14 * DAY);
            }
            Reply::Passed => {
                if shown.last / DAY == now / DAY {
                    return;
                }
                no += 0.25;
                shown.days += 1.0;
            }
        }
        shown.last = now;
        let new = Liking { yes, no, at: now };
        self.topics.insert(card.topic, new);
    }

    /// For the store. What was not seen for a year is forgotten.
    pub fn numbers(&self, now: u64) -> Vec<Number> {
        let mut all = Vec::new();
        let mut put = |kind: &str, a: &str, value: f64, at: u64| {
            all.push(Number {
                kind: kind.into(),
                a: a.into(),
                b: String::new(),
                value,
                at,
            });
        };
        for (topic, l) in &self.topics {
            put("card-yes", topic.word(), l.yes, l.at);
            put("card-no", topic.word(), l.no, l.at);
        }
        for (topic, until) in self.rests.iter().filter(|(_, until)| **until > now) {
            put("card-topic-rests", topic.word(), 1.0, *until);
        }
        let young = |s: &&Shown| s.last.max(s.since).max(s.rests) + 365 * DAY > now;
        for (key, s) in self.shown.iter().filter(|(_, s)| young(s)) {
            put("card-days", key, s.days, s.last);
            put("card-since", key, 1.0, s.since);
            put("card-rests", key, 1.0, s.rests);
        }
        put("card-changed", "", 1.0, self.changed);
        all
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let mut taste = Taste::default();
        for one in all {
            let topic = Topic::ALL.into_iter().find(|t| t.word() == one.a);
            let liking = |l: Option<Liking>| {
                l.unwrap_or(Liking {
                    yes: START.0,
                    no: START.1,
                    at: one.at,
                })
            };
            match (one.kind.as_str(), topic) {
                ("card-yes", Some(topic)) => {
                    let new = Liking {
                        yes: one.value,
                        ..liking(taste.topics.get(&topic).copied())
                    };
                    taste.topics.insert(topic, new);
                }
                ("card-no", Some(topic)) => {
                    let new = Liking {
                        no: one.value,
                        ..liking(taste.topics.get(&topic).copied())
                    };
                    taste.topics.insert(topic, new);
                }
                ("card-topic-rests", Some(topic)) => {
                    taste.rests.insert(topic, one.at);
                }
                ("card-days", _) => {
                    let s = taste.shown.entry(one.a.clone()).or_default();
                    (s.days, s.last) = (one.value, one.at);
                }
                ("card-since", _) => {
                    taste.shown.entry(one.a.clone()).or_default().since = one.at;
                }
                ("card-rests", _) => {
                    taste.shown.entry(one.a.clone()).or_default().rests = one.at;
                }
                ("card-changed", _) => taste.changed = one.at,
                _ => {}
            }
        }
        taste
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_full_memory_there_is_a_short_story() {
        let now = 1_800_000_000;
        let event = |ago: u64, what, apps: &str, text: &str| Event {
            at: now - ago,
            what,
            cause: Some(Cause::Memory),
            apps: apps.into(),
            times: None,
            expected: None,
            text: text.into(),
        };
        let blame = crate::blame::Blame {
            app: "game".into(),
            holds: 2 << 30,
            grew: Some((1 << 30, 300.0)),
        };
        let full = format!("{FULL}{}", blame.text("Game", false));
        let events = [
            event(100_000, What::Found, "old", &full),
            event(20 * 60, What::Found, "game", &full),
            event(18 * 60, What::Acted, "notes, chat", "Made room."),
            event(3 * 3600, What::Acted, "mail", "Something else."),
        ];
        let story = |events: &[Event]| {
            let all = cards(&Seen {
                now,
                events,
                ..Seen::default()
            });
            all.into_iter().find(|c| c.key.starts_with("full "))
        };
        let card = story(&events).expect("a story");
        assert_eq!(card.title, "Memory was almost full 20 minutes ago");
        assert_eq!(
            card.why,
            "Game took 1.0 GB more in the last 5 minutes and held 2.0 GB. Headroom made room with Chat, Notes."
        );
        assert_eq!(card.goes, Goes::App("game".into()));
        assert!(story(&events[..1]).is_none(), "too long ago");
        let fresh = [event(60, What::Found, "game", &full)];
        assert!(story(&fresh).is_none(), "it still lasts");
    }

    #[test]
    fn a_document_that_would_vanish_goes_before_everything() {
        let loose = [std::path::PathBuf::from("C:\\Temp\\x\\essay.docx")];
        let missing = [Missing {
            app: "backup".into(),
            last: "2026-03-15".into(),
            days: 4,
            usual: (14, 15),
        }];
        let all = cards(&Seen {
            now: 1_800_000_000,
            loose: &loose,
            missing: &missing,
            draining: true,
            ..Seen::default()
        });
        let first = all
            .iter()
            .max_by(|a, b| (a.sure * a.need).total_cmp(&(b.sure * b.need)));
        let first = first.expect("cards");
        assert!(all.iter().any(|c| c.key == "missing backup 2026-03-15"));
        assert_eq!(first.goes, Goes::File(loose[0].clone()), "{}", first.title);
        // Three other cards stand there since this morning.
        let now = 1_800_000_000;
        let mut taste = Taste::default();
        let others: Vec<Card> = [Topic::Speed, Topic::Heat, Topic::Drives]
            .map(|topic| Card {
                key: topic.word().into(),
                topic,
                sure: 1.0,
                need: 1.0,
                ..first.clone()
            })
            .to_vec();
        taste.choose(now, &others);
        let both: Vec<Card> = others.into_iter().chain([first.clone()]).collect();
        let shown = taste.choose(now + 3600, &both);
        assert_eq!(shown.len(), PLACES);
        assert!(shown.iter().any(|c| c.key == first.key));
    }

    const NOW: u64 = 1_800_000_000;

    fn card(key: &str, topic: Topic, need: f64) -> Card {
        Card {
            key: key.into(),
            topic,
            sure: 0.95,
            need,
            title: String::new(),
            why: String::new(),
            button: "",
            goes: Goes::Space,
        }
    }

    fn keys(all: &[Card]) -> Vec<&str> {
        all.iter().map(|c| c.key.as_str()).collect()
    }

    #[test]
    fn a_healthy_laptop_gets_no_card() {
        let seen = Seen {
            now: NOW,
            space: Some((150 << 30, 256 << 30)),
            startup: vec!["One".into(), "Two".into()],
            wear: Some(0.93),
            helps: true,
            ..Default::default()
        };
        assert_eq!(cards(&seen), []);
    }

    #[test]
    fn every_card_comes_from_a_reading() {
        let old = NOW - 200 * DAY;
        let seen = Seen {
            now: NOW,
            space: Some((8 << 30, 256 << 30)),
            unopened: vec![("Big".into(), 4 << 30, old), ("Small".into(), 1 << 30, old)],
            new_startup: vec!["Updater".into()],
            wear: Some(0.55),
            draining: true,
            slower: Some(Slower {
                day: "2026-12-24".into(),
                when: "yesterday".into(),
                text: "From 1.0 to 9.0.".into(),
            }),
            ..Default::default()
        };
        let all = cards(&seen);
        let expected = [
            "space",
            "slower 2026-12-24",
            "unopened",
            "new-startup Updater",
            "wear 50",
            "draining",
        ];
        assert_eq!(keys(&all), expected);
        assert!(all[2].why.contains("Big") && all[2].why.contains("6 months"));
        assert!(all.iter().all(|c| !c.title.is_empty() && !c.why.is_empty()));
    }

    #[test]
    fn what_windows_wrote_down_counts_only_if_it_is_new_and_often() {
        let record = |what, days: u64| Record {
            at: NOW - days * DAY,
            ..Record::new(what)
        };
        let records = [
            record(Trouble::Drive, 2),
            record(Trouble::Drive, 9),
            record(Trouble::Update, 1),
            record(Trouble::Hot, 20),
        ];
        let all = cards(&Seen {
            now: NOW,
            records: &records,
            helps: true,
            ..Default::default()
        });
        assert_eq!(keys(&all), ["record drive"]);
        assert!(
            all[0]
                .why
                .starts_with("Windows wrote it down twice in 30 days.")
        );
    }

    #[test]
    fn need_decides_and_each_topic_has_one_place() {
        let mut taste = Taste::default();
        let all = [
            card("a", Topic::Space, 0.9),
            card("b", Topic::Space, 0.8),
            card("c", Topic::Heat, 0.3),
            card("d", Topic::Speed, 0.5),
            card("e", Topic::Battery, 0.2),
        ];
        assert_eq!(keys(&taste.choose(NOW, &all)), ["a", "d", "c"]);
    }

    #[test]
    fn a_place_changes_slowly() {
        let mut taste = Taste::default();
        let mut all = vec![
            card("a", Topic::Space, 0.4),
            card("b", Topic::Heat, 0.4),
            card("c", Topic::Speed, 0.4),
        ];
        taste.choose(NOW, &all);
        all.push(card("new", Topic::Battery, 1.0));
        all.push(card("newer", Topic::Internet, 1.0));
        assert!(!keys(&taste.choose(NOW + DAY, &all)).contains(&"new"));
        let later = taste.choose(NOW + 4 * DAY, &all);
        assert!(keys(&later).contains(&"new") && !keys(&later).contains(&"newer"));
        assert_eq!(
            later,
            taste.choose(NOW + 4 * DAY + 60, &all),
            "only one a day"
        );
        // What is solved goes at once.
        all.remove(0);
        assert!(!keys(&taste.choose(NOW + 4 * DAY + 90, &all)).contains(&"a"));
    }

    #[test]
    fn less_of_this_works_at_once_and_need_beats_taste() {
        let mut taste = Taste::default();
        let all = [card("a", Topic::Space, 0.9), card("b", Topic::Heat, 0.2)];
        taste.reply(NOW, &all[0], Reply::Less);
        assert_eq!(keys(&taste.choose(NOW, &all)), ["b"]);
        let after = NOW + 15 * DAY;
        assert!(taste.chance(Topic::Space, after) < 0.25);
        assert_eq!(keys(&taste.choose(after, &all))[1], "a");
        let mut fresh = Taste {
            shown: BTreeMap::new(),
            ..taste.clone()
        };
        assert_eq!(keys(&fresh.choose(after, &all))[0], "a");
    }

    #[test]
    fn it_forgets_slowly_and_survives_a_restart() {
        let mut taste = Taste::default();
        let one = card("a", Topic::Startup, 0.9);
        taste.choose(NOW, std::slice::from_ref(&one));
        for _ in 0..4 {
            taste.reply(NOW, &one, Reply::Pressed);
        }
        let liked = taste.chance(Topic::Startup, NOW);
        assert!(liked > 0.6);
        let later = taste.chance(Topic::Startup, NOW + 60 * DAY);
        assert!(later < liked && later > 0.3);
        taste.reply(NOW, &one, Reply::Less);
        assert_eq!(Taste::from_numbers(&taste.numbers(NOW)), taste);
    }

    #[test]
    fn an_open_app_that_nobody_used_for_days_is_named() {
        let app = |name: &str, mb: u64, started: u64, front: Option<u64>| {
            let front = front.map(|days| NOW - days * DAY);
            (name.to_string(), mb << 20, NOW - started * DAY, front)
        };
        let open = [
            app("chat", 600, 5, Some(3)),
            app("game", 900, 5, None),
            app("mail", 700, 5, Some(0)),
            app("fresh", 700, 0, Some(9)),
            app("small", 20, 9, None),
        ];
        let all = forgotten(&open, 3, NOW);
        assert_eq!(
            all,
            [("game".into(), 5, 900 << 20), ("chat".into(), 3, 600 << 20)]
        );
        assert!(
            forgotten(&open, 1, NOW).is_empty(),
            "the laptop was not used"
        );
        let cards = cards(&Seen {
            now: NOW,
            forgotten: &all,
            helps: true,
            ..Seen::default()
        });
        assert_eq!(cards[0].title, "Game is open and was not used for 5 days");
        assert_eq!(cards[0].goes, Goes::App("game".into()));
        assert!(
            cards[0].why.ends_with("One other app is the same."),
            "{}",
            cards[0].why
        );
    }

    #[test]
    fn a_card_nobody_presses_gets_tired() {
        let mut taste = Taste::default();
        let one = card("a", Topic::Heat, 0.5);
        let before = taste.worth(&one, NOW);
        for day in 0..4 {
            taste.reply(NOW + day * DAY, &one, Reply::Passed);
            taste.reply(NOW + day * DAY + 9, &one, Reply::Passed);
        }
        assert_eq!(taste.shown["a"].days, 4.0);
        assert!(taste.worth(&one, NOW + 4 * DAY) < 0.5 * before);
    }
}
