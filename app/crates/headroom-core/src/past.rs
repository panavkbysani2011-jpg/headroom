//! What was going on at any minute of the last 30 days: how busy the processor was, how full the memory was, and which
//! apps used the most. "Why was it slow yesterday at four?" can then be answered with what was seen, not with a guess.
//! Names of apps and numbers only, and only on this laptop.

use crate::{auto::Load, diagnose::plain, size_text};
use std::collections::{BTreeMap, HashMap};

pub const MINUTE: u64 = 60;
pub const HOUR: u64 = 3600;
const DAY: u64 = 86_400;
pub const DAYS: u64 = 30;
/// So many apps are kept for each minute by processor, and as many by memory.
const MOST: usize = 4;
/// Less work than this explains nothing.
const WORTH: f64 = 0.01;
/// From here a person notices it.
pub const FULL: f64 = 0.9;
/// A stretch must last this long. Everything is full for a moment when an app opens.
const LASTS: u64 = 3 * MINUTE;
const PAUSE: u64 = 2 * MINUTE;

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// In small letters and without ".exe".
    pub app: String,
    /// Share of the whole processor.
    pub processor: f64,
    pub memory: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Minute {
    /// Seconds since 1970, a whole minute.
    pub at: u64,
    pub processor: f64,
    pub memory: f64,
    pub apps: Vec<Part>,
}

#[derive(Default)]
struct Open {
    at: u64,
    looks: u32,
    processor: f64,
    memory: f64,
    apps: HashMap<String, (f64, u64)>,
}

/// Puts the looks of one minute together. Looks that are taken anyway are used, so this asks Windows nothing.
#[derive(Default)]
pub struct Recorder {
    open: Option<Open>,
    done: Vec<Minute>,
}

impl Recorder {
    /// `memory` is the share in use. `loads` holds every app that runs.
    pub fn look(&mut self, now: u64, memory: f64, loads: &[Load]) {
        let at = now / MINUTE * MINUTE;
        if self.open.as_ref().is_some_and(|o| o.at != at) {
            self.done.extend(self.open.take().and_then(Open::close));
        }
        if loads.is_empty() {
            return;
        }
        let open = self.open.get_or_insert_with(|| Open {
            at,
            ..Open::default()
        });
        open.looks += 1;
        open.processor += loads.iter().map(|l| l.processor).sum::<f64>().min(1.0);
        open.memory += memory;
        for load in loads {
            // Without this check the name would be copied at every look for every app.
            let slot = match open.apps.get_mut(&load.app) {
                Some(slot) => slot,
                None => open.apps.entry(load.app.clone()).or_default(),
            };
            slot.0 += load.processor;
            slot.1 = slot.1.max(load.memory);
        }
    }

    /// The minutes that are over. They are handed out once.
    pub fn take(&mut self) -> Vec<Minute> {
        std::mem::take(&mut self.done)
    }

    /// Before Headroom ends, the minute that is not over counts too.
    pub fn take_all(&mut self) -> Vec<Minute> {
        self.done.extend(self.open.take().and_then(Open::close));
        self.take()
    }
}

impl Open {
    fn close(self) -> Option<Minute> {
        let looks = f64::from(self.looks);
        if self.looks == 0 {
            return None;
        }
        let mut all: Vec<Part> = { self.apps.into_iter() }
            .map(|(app, (processor, memory))| Part {
                app,
                processor: processor / looks,
                memory,
            })
            .collect();
        all.sort_unstable_by_key(|p| std::cmp::Reverse(p.memory));
        let mut rest = all.split_off(all.len().min(MOST));
        rest.retain(|p| p.processor >= WORTH);
        rest.sort_unstable_by(|a, b| b.processor.total_cmp(&a.processor));
        rest.truncate(MOST);
        all.append(&mut rest);
        Some(Minute {
            at: self.at,
            processor: (self.processor / looks).min(1.0),
            memory: (self.memory / looks).min(1.0),
            apps: all,
        })
    }
}

/// The short form in which one hour is kept. The first line holds the names, each other line one minute.
/// About 4 KB for an hour of use.
pub fn write(minutes: &[Minute]) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut lines = String::new();
    for minute in minutes {
        lines += &format!(
            "\n{} {:.0} {:.0}",
            minute.at % HOUR / MINUTE,
            minute.processor * 100.0,
            minute.memory * 100.0
        );
        for part in &minute.apps {
            // A file name cannot hold a tab or a new line, but what comes from outside is never trusted.
            if part.app.contains(['\t', '\n']) {
                continue;
            }
            let at = names.iter().position(|n| *n == part.app);
            let at = at.unwrap_or_else(|| {
                names.push(&part.app);
                names.len() - 1
            });
            lines += &format!(" {at}:{:.0}:{}", part.processor * 100.0, part.memory >> 20);
        }
    }
    names.join("\t") + &lines
}

/// `hour` is its start. Lines that make no sense are left out.
pub fn read(hour: u64, text: &str) -> Vec<Minute> {
    let mut lines = text.split('\n');
    let names: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
    let line = |line: &str| -> Option<Minute> {
        let mut words = line.split(' ');
        let mut number = || words.next()?.parse::<u64>().ok();
        let (minute, processor, memory) = (number()?, number()?, number()?);
        let part = |word: &str| -> Option<Part> {
            let mut three = word.split(':');
            let mut number = || three.next()?.parse::<u64>().ok();
            let name = names.get(usize::try_from(number()?).ok()?)?;
            Some(Part {
                app: (*name).into(),
                processor: number()?.min(100) as f64 / 100.0,
                memory: number()?.min(1 << 30) << 20,
            })
        };
        (minute < 60).then(|| Minute {
            at: hour + minute * MINUTE,
            processor: processor.min(100) as f64 / 100.0,
            memory: memory.min(100) as f64 / 100.0,
            apps: words.filter_map(part).collect(),
        })
    };
    lines.filter_map(line).collect()
}

/// One square of the picture. It is filled minute by minute, so that 30 days never have to be in memory at once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Minutes that were recorded.
    pub known: u32,
    /// Sums over these minutes.
    work: f64,
    held: f64,
    /// Minutes in which it was full.
    pub busy: u32,
    pub tight: u32,
}

impl Cell {
    /// Two parts of the same hour.
    pub fn join(&mut self, other: &Cell) {
        self.known += other.known;
        self.work += other.work;
        self.held += other.held;
        self.busy += other.busy;
        self.tight += other.tight;
    }

    pub fn add(&mut self, minute: &Minute) {
        self.known += 1;
        self.work += minute.processor;
        self.held += minute.memory;
        self.busy += u32::from(minute.processor >= FULL);
        self.tight += u32::from(minute.memory >= FULL);
    }

    /// Averages, 0 to 1.
    pub fn processor(&self) -> f64 {
        self.work / f64::from(self.known.max(1))
    }

    pub fn memory(&self) -> f64 {
        self.held / f64::from(self.known.max(1))
    }
}

/// The apps of these minutes: by processor (the average over all of them) or by memory (the most it held).
pub fn who(minutes: &[Minute], by_memory: bool) -> Vec<Part> {
    let mut all: BTreeMap<&str, (f64, u64)> = BTreeMap::new();
    for part in minutes.iter().flat_map(|m| &m.apps) {
        let slot = all.entry(&part.app).or_default();
        slot.0 += part.processor;
        slot.1 = slot.1.max(part.memory);
    }
    let count = minutes.len().max(1) as f64;
    let mut list: Vec<Part> = { all.into_iter() }
        .map(|(app, (processor, memory))| Part {
            app: app.into(),
            processor: processor / count,
            memory,
        })
        .collect();
    if by_memory {
        list.sort_by_key(|p| std::cmp::Reverse(p.memory));
    } else {
        list.retain(|p| p.processor >= WORTH / 2.0);
        list.sort_by(|a, b| b.processor.total_cmp(&a.processor));
    }
    list.truncate(5);
    list
}

/// What happened in these minutes, in plain words. `stutters` comes from the record.
pub fn tell(minutes: &[Minute], stutters: usize) -> String {
    if minutes.is_empty() {
        return "Nothing was recorded then. The laptop was off or asleep, or Headroom was not running.".into();
    }
    let mut cell = Cell::default();
    minutes.iter().for_each(|m| cell.add(m));
    let all = minutes.len();
    let share = |v: f64| format!("{:.0}%", v * 100.0);
    let mut text = if cell.busy > 0 {
        format!("The processor was full in {} of {all} minutes.", cell.busy)
    } else {
        format!(
            "The processor was {} busy on average and never full for a minute.",
            share(cell.processor())
        )
    };
    if let Some(first) = who(minutes, false).first() {
        text += &format!(" {} worked the most.", plain(&first.app));
    }
    text += &if cell.tight > 0 {
        format!(
            " Memory was nearly full in {} of {all} minutes.",
            cell.tight
        )
    } else {
        format!(" Memory was {} full.", share(cell.memory()))
    };
    if let Some(first) = who(minutes, true).first() {
        text += &format!(
            " {} held the most of it, {}.",
            plain(&first.app),
            size_text(first.memory)
        );
    }
    text += &match stutters {
        0 => " No stutter was noticed.".into(),
        1 => " It stuttered once.".into(),
        n => format!(" It stuttered {n} times."),
    };
    text
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub memory: bool,
    pub from: u64,
    /// The end of its last minute.
    pub to: u64,
    /// The app behind it.
    pub held: Part,
}

/// The longest times in which the processor or the memory was full. The longest first.
pub fn hardest(minutes: &[Minute], most: usize) -> Vec<Stretch> {
    let mut all = Vec::new();
    for memory in [false, true] {
        let full = |m: &Minute| if memory { m.memory } else { m.processor } >= FULL;
        let mut open: Option<(usize, usize)> = None;
        let mut close = |open: Option<(usize, usize)>| {
            let Some((a, b)) = open else { return };
            let (from, to) = (minutes[a].at, minutes[b].at + MINUTE);
            if to - from < LASTS {
                return;
            }
            if let Some(first) = who(&minutes[a..=b], memory).into_iter().next() {
                all.push(Stretch {
                    memory,
                    from,
                    to,
                    held: first,
                });
            }
        };
        for (i, minute) in minutes.iter().enumerate().filter(|(_, m)| full(m)) {
            open = match open {
                Some((a, b)) if minute.at - minutes[b].at <= PAUSE + MINUTE => Some((a, i)),
                other => {
                    close(other);
                    Some((i, i))
                }
            };
        }
        close(open);
    }
    longest(&mut all, most);
    all
}

/// Stretches that were found hour by hour, put together where one goes on in the next hour.
pub fn joined(mut all: Vec<Stretch>, most: usize) -> Vec<Stretch> {
    all.sort_by_key(|s| (s.memory, s.from));
    let mut out: Vec<Stretch> = Vec::new();
    for next in all {
        match out.last_mut() {
            Some(last) if last.memory == next.memory && next.from <= last.to + PAUSE => {
                // The app that was behind most of it.
                if next.to - next.from > last.to - last.from {
                    last.held = next.held;
                }
                last.to = last.to.max(next.to);
            }
            _ => out.push(next),
        }
    }
    longest(&mut out, most);
    out
}

fn longest(all: &mut Vec<Stretch>, most: usize) {
    all.sort_by_key(|s| (std::cmp::Reverse(s.to - s.from), std::cmp::Reverse(s.from)));
    all.truncate(most);
}

const WEEK: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

fn count(word: &str) -> Option<u64> {
    let small = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    match word {
        "a" | "an" => Some(1),
        "half" => None,
        _ => { small.iter().position(|w| *w == word).map(|n| n as u64) }
            .or_else(|| word.parse().ok().filter(|n| *n < 1000)),
    }
}

/// The time somebody asks about, from its start to its end, or `None` if the sentence names none in the past.
/// `now` and the answer are seconds on the clock on the wall.
pub fn when(text: &str, now: u64) -> Option<(u64, u64)> {
    let text = text.to_lowercase().replace(['?', '!', ','], " ");
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_end_matches('.'))
        .collect();
    let has = |w: &str| words.contains(&w);
    let today = now / DAY * DAY;

    // "Two hours ago", "20 minutes ago", "half an hour ago".
    if let Some(ago) = words.iter().position(|w| *w == "ago") {
        let unit = *words.get(ago.checked_sub(1)?)?;
        let many = ago.checked_sub(2).and_then(|i| count(words[i]));
        let half = ago >= 3 && words[ago - 3] == "half";
        let back = match unit {
            "minutes" | "minute" | "min" | "mins" => many? * MINUTE,
            "hour" if half => HOUR / 2,
            "hours" | "hour" => many? * HOUR,
            "days" | "day" => {
                let start = today.checked_sub(many? * DAY)?;
                return Some((start, start + DAY));
            }
            _ => return None,
        };
        let middle = now.checked_sub(back)?;
        // The further back, the less exact a person remembers it.
        let around = (back / 6).clamp(5 * MINUTE, HOUR / 2);
        return Some((middle - around, (middle + around).min(now)));
    }

    let day = if has("yesterday") {
        Some(today.checked_sub(DAY)?)
    } else if let Some(day) = WEEK.iter().position(|d| has(d)) {
        // The first of January 1970 was a Thursday.
        let current = (now / DAY + 3) % 7;
        let back = (current + 7 - day as u64) % 7;
        // On a Monday, "on Monday" means a week ago unless today is named.
        Some(today.checked_sub(if back == 0 { 7 } else { back } * DAY)?)
    } else if has("today") || has("tonight") {
        Some(today)
    } else {
        None
    };

    if has("night") && has("last") {
        return Some((today.checked_sub(4 * HOUR)?, (today + 6 * HOUR).min(now)));
    }
    let evening = has("evening") || has("afternoon") || has("night") || has("tonight");
    let morning = has("morning");

    // "At 4", "at 16:30", "around 4 pm", "at 4pm".
    for (i, word) in words.iter().enumerate() {
        let bare = word.trim_end_matches("am").trim_end_matches("pm");
        let (hours, minutes) = bare.split_once([':', '.']).unwrap_or((bare, ""));
        let next = words.get(i + 1).copied().unwrap_or_default();
        let late = word.ends_with("pm") || next == "pm";
        let early = word.ends_with("am") || next == "am";
        let led = i > 0 && ["at", "around", "about", "after", "since"].contains(&words[i - 1]);
        if !led && !late && !early && minutes.is_empty() {
            continue;
        }
        let Some(mut hour) = count(hours).filter(|h| *h < 24) else {
            continue;
        };
        let minute = match minutes {
            "" => None,
            m => match m.parse::<u64>() {
                Ok(m) if m < 60 => Some(m),
                _ => continue,
            },
        };
        if hour < 12 && hour > 0 {
            // Without a word about it, one to seven means the afternoon: few people ask about four in the night.
            let after = late || evening || (!early && !morning && minute.is_none() && hour < 8);
            hour += if after { 12 } else { 0 };
        } else if hour == 12 && early {
            hour = 0;
        }
        let inside = hour * HOUR + minute.unwrap_or(0) * MINUTE;
        let mut start = day.unwrap_or(today) + inside;
        if start > now {
            // "At 9" asked in the morning is the evening before.
            start = start.checked_sub(if day == Some(today) { 12 * HOUR } else { DAY })?;
        }
        return Some(match minute {
            Some(_) => (
                start.saturating_sub(10 * MINUTE),
                (start + 10 * MINUTE).min(now),
            ),
            None => (start, (start + HOUR).min(now)),
        });
    }

    let part = |a: u64, b: u64| {
        let day = day.unwrap_or(today);
        let start = if day + a * HOUR > now {
            day.checked_sub(DAY)?
        } else {
            day
        };
        Some((start + a * HOUR, (start + b * HOUR).min(now)))
    };
    if morning {
        return part(6, 12);
    }
    if has("afternoon") {
        return part(12, 18);
    }
    if evening {
        return part(18, 24);
    }
    day.map(|day| (day, (day + DAY).min(now)))
}

/// The time in a question that only what was seen can answer, such as "why was it slow at four?". Questions about what
/// was installed, crashes, sites and the battery have better answers elsewhere.
pub fn asked(text: &str, now: u64) -> Option<(u64, u64)> {
    let lower = text.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| lower.contains(w));
    let about = [
        "what", "why", "which", "who", "slow", "lag", "hang", "hung", "froze", "freez", "stutter",
        "busy", "full", "happen", "using", "used", "going on", "running",
    ];
    let other = [
        "chang",
        "install",
        "updat",
        "crash",
        "batter",
        "wifi",
        "wi-fi",
        "internet",
        "charg",
        "blue screen",
        "restart",
        "delet",
        "file",
        "remind",
    ];
    when(text, now).filter(|_| has(&about) && !has(&other))
}

/// "Yesterday, 16:00 to 17:00". Seconds on the clock on the wall.
pub fn named(from: u64, to: u64, now: u64) -> String {
    let day = match (now / DAY).saturating_sub(from / DAY) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n if n < 7 => {
            let name = WEEK[((from / DAY + 3) % 7) as usize];
            name[..1].to_uppercase() + &name[1..]
        }
        n => format!("{n} days ago"),
    };
    if from.is_multiple_of(DAY) && to - from >= DAY {
        return day;
    }
    let clock = |at: u64| format!("{}:{:02}", at % DAY / HOUR, at % HOUR / MINUTE);
    format!("{day}, {} to {}", clock(from), clock(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(app: &str, processor: f64, memory: u64) -> Load {
        Load {
            app: app.into(),
            processor,
            memory: memory << 20,
            ..Load::default()
        }
    }

    fn minute(at: u64, processor: f64, memory: f64, apps: &[(&str, f64, u64)]) -> Minute {
        let part = |(app, processor, memory): &(&str, f64, u64)| Part {
            app: (*app).into(),
            processor: *processor,
            memory: memory << 20,
        };
        Minute {
            at,
            processor,
            memory,
            apps: apps.iter().map(part).collect(),
        }
    }

    #[test]
    fn one_minute_is_the_average_of_its_looks() {
        let mut past = Recorder::default();
        past.look(
            600,
            0.5,
            &[load("chrome", 0.2, 900), load("word", 0.0, 100)],
        );
        past.look(
            630,
            0.7,
            &[load("chrome", 0.6, 800), load("word", 0.0, 120)],
        );
        assert!(past.take().is_empty(), "the minute is not over");
        past.look(660, 0.7, &[load("word", 0.0, 120)]);
        let got = past.take();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].at, 600);
        assert!((got[0].processor - 0.4).abs() < 1e-9);
        assert!((got[0].memory - 0.6).abs() < 1e-9);
        assert_eq!(got[0].apps[0].app, "chrome");
        assert_eq!(got[0].apps[0].memory, 900 << 20);
        assert!(past.take().is_empty(), "handed out once");
        assert_eq!(past.take_all().len(), 1, "the last one before the end");
    }

    #[test]
    fn small_but_busy_apps_are_kept_and_the_rest_is_not() {
        let mut past = Recorder::default();
        let mut all: Vec<Load> = (0..40)
            .map(|i| load(&format!("app{i}"), 0.001, 500 - i))
            .collect();
        all.push(load("miner", 0.5, 3));
        past.look(0, 0.5, &all);
        let got = past.take_all();
        assert_eq!(got[0].apps.len(), MOST + 1);
        assert!(got[0].apps.iter().any(|p| p.app == "miner"));
    }

    #[test]
    fn an_hour_survives_being_written_down() {
        let hour = 1_000 * HOUR;
        let all = vec![
            minute(
                hour,
                0.12,
                0.81,
                &[("google chrome", 0.1, 1200), ("word", 0.0, 90)],
            ),
            minute(hour + 59 * MINUTE, 1.0, 0.99, &[("word", 0.75, 91)]),
        ];
        let text = write(&all);
        assert_eq!(read(hour, &text), all);
        // Damaged or foreign text never breaks anything.
        assert!(read(hour, "").is_empty());
        assert_eq!(read(hour, "a\n99 1 1\nx\n5 300 20 7:1:1 0:5\n").len(), 1);
        // Even a full hour stays small.
        let part = [("some longer name", 0.33, 1234); 8];
        let full: Vec<Minute> = (0..60)
            .map(|i| minute(hour + i * MINUTE, 0.55, 0.88, &part))
            .collect();
        assert!(write(&full).len() < 6_000, "{}", write(&full).len());
    }

    #[test]
    fn the_hardest_times_are_found_and_short_ones_are_not() {
        let mut all: Vec<Minute> = (0..60)
            .map(|i| {
                minute(
                    i * MINUTE,
                    0.2,
                    0.5,
                    &[("word", 0.1, 90), ("chrome", 0.05, 900)],
                )
            })
            .collect();
        for i in [5, 6] {
            all[i].processor = 1.0;
        }
        // Ten minutes with a short pause inside.
        for i in (20..30).filter(|i| *i != 25) {
            all[i].memory = 0.95;
        }
        let got = hardest(&all, 5);
        assert_eq!(got.len(), 1);
        assert!(got[0].memory);
        assert_eq!((got[0].from, got[0].to), (20 * MINUTE, 30 * MINUTE));
        assert_eq!(got[0].held.app, "chrome");
        assert!(hardest(&[], 5).is_empty());
        // Hour by hour gives the same as all at once.
        all[20..30].iter_mut().for_each(|m| m.memory = 0.95);
        let parts = [hardest(&all[..24], 9), hardest(&all[24..], 9)].concat();
        assert_eq!(parts.len(), 2);
        let whole = joined(parts, 5);
        assert_eq!(whole.len(), 1);
        assert_eq!((whole[0].from, whole[0].to), (20 * MINUTE, 30 * MINUTE));
    }

    #[test]
    fn it_tells_what_was_seen() {
        let all = [
            minute(0, 0.95, 0.7, &[("chrome", 0.8, 900)]),
            minute(60, 0.2, 0.92, &[("chrome", 0.1, 900), ("word", 0.05, 2048)]),
        ];
        let text = tell(&all, 2);
        assert!(text.contains("full in 1 of 2 minutes"), "{text}");
        assert!(text.contains("nearly full in 1 of 2"), "{text}");
        assert!(text.contains("2 times"), "{text}");
        assert!(tell(&[], 0).contains("Nothing was recorded"));
    }

    #[test]
    fn times_in_a_question_are_understood() {
        // Wednesday, 15:30.
        let day = 20_000 * DAY - (20_000 + 3) % 7 * DAY + 2 * DAY;
        let now = day + 15 * HOUR + 30 * MINUTE;
        let at = |text: &str| when(text, now);
        let hour = |d: u64, h: u64| Some((d + h * HOUR, d + (h + 1) * HOUR));
        let before = day - DAY;
        assert_eq!(at("why was it slow yesterday at 4?"), hour(before, 16));
        assert_eq!(at("what happened yesterday at 4 am"), hour(before, 4));
        assert_eq!(
            at("why was it slow at 4pm on monday"),
            hour(day - 2 * DAY, 16)
        );
        assert_eq!(
            at("What was going on around 11 yesterday"),
            hour(before, 11)
        );
        assert_eq!(
            at("why did it hang at 9 yesterday evening"),
            hour(before, 21)
        );
        let (a, b) = at("why did it freeze at 14:20").expect("a time");
        assert_eq!((a, b), (day + 14 * HOUR + 600, day + 14 * HOUR + 1800));
        // A time that is still to come was the day before.
        assert_eq!(
            at("what happened at 20:00").expect("a time").1,
            before + 20 * HOUR + 600
        );
        let (a, b) = at("what was slow two hours ago").expect("a time");
        assert_eq!((a + b) / 2, now - 2 * HOUR);
        assert_eq!(
            at("it froze half an hour ago").expect("a time").1,
            now - 25 * MINUTE
        );
        assert_eq!(at("what happened yesterday"), Some((before, day)));
        assert_eq!(at("on wednesday"), Some((day - 7 * DAY, day - 6 * DAY)));
        assert_eq!(
            at("what ran last night"),
            Some((before + 20 * HOUR, day + 6 * HOUR))
        );
        assert_eq!(
            at("was it slow this morning"),
            Some((day + 6 * HOUR, day + 12 * HOUR))
        );
        assert!(asked("why was it so slow yesterday at 4?", now).is_some());
        assert_eq!(asked("what did you change yesterday", now), None);
        assert_eq!(asked("why did it crash yesterday", now), None);
        for no in [
            "why is it slow",
            "close 4 apps",
            "what uses the memory",
            "windows 11",
            "ago",
        ] {
            assert_eq!(at(no), None, "{no}");
        }
    }

    #[test]
    fn times_are_named_like_people_do() {
        let now = 20_000 * DAY + 15 * HOUR;
        let day = 20_000 * DAY;
        assert_eq!(
            named(day + HOUR, day + 2 * HOUR, now),
            "Today, 1:00 to 2:00"
        );
        assert_eq!(named(day - DAY, day, now), "Yesterday");
        assert_eq!(
            named(day - 9 * DAY + 60, day - 9 * DAY + 120, now),
            "9 days ago, 0:01 to 0:02"
        );
    }
}
