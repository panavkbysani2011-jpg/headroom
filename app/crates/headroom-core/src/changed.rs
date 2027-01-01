//! "It was fine before. What changed?" Finds the day on which it got worse and what came onto the laptop then.
//! Something that happened at the same time is a hint and never a proof, and the words say so.

use crate::{
    hours,
    numbers::Day,
    programs::Program,
    records::{Record, Trouble, seconds, unescape},
    today::days_before,
};
use std::collections::{BTreeMap, BTreeSet};

/// Days that are looked at.
pub const BACK: usize = 30;
const DAY: u64 = 86_400;
/// With fewer days on one side, one bad day would decide.
const BEFORE: usize = 3;
const AFTER: usize = 2;
/// Hours. A day that was used for less says nothing.
const USED: f64 = 0.25;
/// How many times larger than chance a difference has to be. Every day is tried, so it must be a lot.
const CLEAR: f64 = 4.0;
/// Few days say little about how large chance is, so they need more: with six days it is eight times.
const FEW: f64 = 24.0;
/// Other orders of the same days that are tried, and how many of them may look as clear: 2 in 100.
const ORDERS: usize = 400;
const SELDOM: usize = 8;
/// An app that crashes again and again within minutes is one trouble and not fifty.
const SAME: usize = 3;
/// What comes on so many days comes all the time and explains nothing.
const OFTEN: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Program,
    Update,
    /// From the Store of Windows.
    App,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Program => "App, new or renewed",
            Kind::Update => "Update of Windows or a driver",
            Kind::App => "App from the Store, renewed",
        }
    }
}

/// A line in the record of Windows that says the laptop was on, and perhaps which update went in.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: u64,
    pub update: Option<(Kind, String)>,
}

/// What Windows remembers about the last weeks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub marks: Vec<Mark>,
    /// The oldest line in the record in which crashes are written. Before it nothing is known.
    pub since: Option<u64>,
}

/// The question to the record of Windows. The numbers are a start, a stop, waking up, a sign once a day, and an update.
pub fn question() -> String {
    let ids = [6005, 6006, 6013, 107, 507].map(|id| format!("EventID={id}"));
    let time = format!(
        "TimeCreated[timediff(@SystemTime) &lt;= {}]",
        (BACK as u64 + 1) * DAY * 1000
    );
    format!(
        "<QueryList><Query Id='0'><Select Path='System'>*[System[{time} and ({})]]</Select>\
         <Select Path='System'>*[System[{time} and EventID=19 and Provider[@Name='Microsoft-Windows-WindowsUpdateClient']]]</Select>\
         </Query></QueryList>",
        ids.join(" or ")
    )
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}

/// When a line was written.
pub fn at(xml: &str) -> Option<u64> {
    seconds(between(xml, "SystemTime='", "'")?)
}

pub fn mark(xml: &str) -> Option<Mark> {
    let title = between(xml, "<Data Name='updateTitle'>", "</Data>");
    Some(Mark {
        at: at(xml)?,
        update: title.and_then(|t| named(&unescape(t))),
    })
}

/// A name that a person can read. None for the lists of known viruses, which come several times a day.
fn named(title: &str) -> Option<(Kind, String)> {
    if title.contains("Security Intelligence") || title.contains("Malicious Software") {
        return None;
    }
    // "9NBLGGH4NNS1-Maker.PaintStudio" from the Store.
    let store = title.split_once('-').filter(|(id, _)| {
        id.len() == 12
            && id
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
    });
    let Some((_, name)) = store else {
        // The version and the channel only make it long.
        let name = title.split(" (Version").next().unwrap_or(title).trim();
        return (!name.is_empty()).then(|| (Kind::Update, name.into()));
    };
    let name = name.split_once('.').map_or(name, |(_, n)| n);
    let mut text = String::new();
    let mut last = ' ';
    for c in name.chars() {
        if c.is_uppercase() && last.is_lowercase() {
            text.push(' ');
        }
        text.push(if c == '.' { ' ' } else { c });
        last = c;
    }
    Some((Kind::App, text))
}

/// Something that came onto the laptop.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    /// Days ago.
    pub back: usize,
    pub kind: Kind,
    pub name: String,
    /// It came just before it got worse.
    pub hint: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Such as "Thursday, 3 days ago".
    pub when: String,
    /// In one hour of use. `None` if it was not used long enough, or not timed.
    pub stutters: Option<f64>,
    /// `None` if the laptop was off or nothing is known.
    pub crashes: Option<usize>,
    pub new: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// The oldest first, today last.
    pub cells: Vec<Cell>,
    pub title: String,
    pub text: String,
    /// What came in these days, hints first and then the newest.
    pub new: Vec<New>,
    /// How many days ago it changed, and whether it got worse.
    pub since: Option<(usize, bool)>,
}

/// Everything that is put side by side.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub now: u64,
    /// Seconds that the clock on the wall is ahead of the world clock.
    pub ahead: i64,
    pub days: &'a [Day],
    pub records: Option<&'a [Record]>,
    pub past: Option<&'a Past>,
    pub programs: &'a [Program],
}

fn of_app(what: Trouble) -> bool {
    matches!(what, Trouble::Crash | Trouble::Freeze)
}

/// "2026-12-24" from "20261224" or "2026-12-24".
fn day(text: &str) -> Option<String> {
    let digits: String = text.trim().chars().filter(|c| *c != '-').collect();
    let good = digits.len() == 8 && digits.chars().all(|c| c.is_ascii_digit());
    good.then(|| format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..]))
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    /// Days ago, the first day of the new time.
    at: usize,
    /// The last day of the time before.
    last: usize,
    old: f64,
    new: f64,
}

type Days = [(usize, f64, f64)];

fn sum(part: &Days) -> (f64, f64) {
    { part.iter() }.fold((0.0, 0.0), |(n, t), (_, a, b)| (n + a, t + b))
}

/// Twice as much on one side as on the other. One terrible day must not make a whole week look bad, so the day in the
/// middle has to agree.
fn double(after: &Days, before: &Days) -> bool {
    let rate = |part| {
        let (n, t) = sum(part);
        n / t
    };
    let usual = |part: &Days| middle(part.iter().map(|(_, n, t)| n / t).collect());
    let more = |a, b| {
        let day = usual(a);
        day > 0.0 && rate(a) >= 2.0 * rate(b) && day >= 1.5 * usual(b)
    };
    sum(after).0.max(sum(before).0) >= 6.0 && (more(after, before) || more(before, after))
}

/// A difference that is much larger than chance and than the days differ anyway. Finds a sudden jump within days.
fn jump(days: &Days) -> Option<usize> {
    let needed = CLEAR + FEW / days.len().max(1) as f64;
    let mut best: Option<(f64, usize)> = None;
    for at in AFTER - 1..days.len().saturating_sub(BEFORE) {
        let (after, before) = days.split_at(at + 1);
        let ((n1, t1), (n2, t2)) = (sum(before), sum(after));
        let apart = |part: &Days, rate: f64| -> f64 {
            { part.iter() }
                .map(|(_, n, t)| (n - rate * t).powi(2) / (rate * t).max(0.5))
                .sum()
        };
        let heaps = (apart(before, n1 / t1) + apart(after, n2 / t2)) / (days.len() - 2) as f64;
        let chance = ((n1 + n2) / (t1 + t2) * (1.0 / t1 + 1.0 / t2) * heaps.max(1.0)).sqrt();
        let clear = (n2 / t2 - n1 / t1).abs() / chance;
        // Without a single stutter this is no number, and every comparison with it is false.
        if clear >= needed && best.is_none_or(|(c, _)| clear > c) && double(after, before) {
            best = Some((clear, at));
        }
    }
    best.map(|(_, at)| at)
}

/// The clearest border in a row of numbers, and how clear it is.
fn edge(row: &[f64]) -> (f64, usize) {
    let (all, squares) = { row.iter() }.fold((0.0, 0.0), |(s, q), v| (s + v, q + v * v));
    let (mut s, mut q, mut best) = (0.0, 0.0, (0.0, 0));
    for (at, value) in row.iter().enumerate() {
        s += value;
        q += value * value;
        let (after, before) = ((at + 1) as f64, (row.len() - at - 1) as f64);
        if at + 1 < AFTER || row.len() - at - 1 < BEFORE {
            continue;
        }
        let within = (q - s * s / after + (squares - q) - (all - s).powi(2) / before).max(0.0);
        // The little that is added keeps days that are all the same from looking endlessly clear.
        let spread = within / (row.len() - 2) as f64 + 0.02;
        let clear =
            (s / after - (all - s) / before).abs() / (spread * (1.0 / after + 1.0 / before)).sqrt();
        if clear > best.0 {
            best = (clear, at);
        }
    }
    best
}

/// Whether the same days in any other order seldom have such a border. Finds what `jump` misses: days that differ a
/// lot, and a bad time that has lasted for a while.
fn shuffled(days: &Days) -> Option<usize> {
    let mut row: Vec<f64> = { days.iter() }
        .map(|(_, n, t)| (3.0 * n / t).ln_1p())
        .collect();
    let (clear, at) = edge(&row);
    let (after, before) = days.split_at((at + 1).min(days.len()));
    if clear <= 0.0 || !double(after, before) {
        return None;
    }
    // Always the same orders, so the same days always get the same answer.
    let mut seed = 11_u64;
    let mut hits = 1;
    for _ in 0..ORDERS {
        for i in (1..row.len()).rev() {
            seed = { seed.wrapping_mul(6_364_136_223_846_793_005) }
                .wrapping_add(1_442_695_040_888_963_407);
            row.swap(i, (seed >> 33) as usize % (i + 1));
        }
        hits += usize::from(edge(&row).0 >= clear - 1e-9);
        if hits > SELDOM {
            return None;
        }
    }
    Some(at)
}

/// Where a row of days changes for good. Each day is how long ago it was, how often it happened, and in how much time.
/// The newest first.
fn step(days: &Days) -> Option<Step> {
    let at = jump(days).or_else(|| shuffled(days))?;
    let (after, before) = days.split_at(at + 1);
    let ((n1, t1), (n2, t2)) = (sum(before), sum(after));
    Some(Step {
        at: after.last()?.0,
        last: before.first()?.0,
        old: n1 / t1,
        new: n2 / t2,
    })
}

/// "today", "yesterday", "3 days ago, on Thursday"
fn when(back: usize, today: u64) -> String {
    match back {
        0 => "today".into(),
        1 => "yesterday".into(),
        // The first of January 1970 was a Thursday.
        n => format!(
            "{n} days ago, on {}",
            hours::DAYS[((today.saturating_sub(n as u64) + 3) % 7) as usize]
        ),
    }
}

fn each(value: f64) -> String {
    if value < 9.95 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

/// Since when it stutters more, from the days alone. This is cheap, so Home can say it without being asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Slower {
    /// Such as 2026-12-24.
    pub day: String,
    pub when: String,
    pub text: String,
}

/// `today` such as 2026-12-27.
pub fn slower(days: &[Day], today: &str) -> Option<Slower> {
    let number = |day: &str| Some(seconds(&format!("{day} 00:00:00"))? / DAY);
    let now = number(today)?;
    let mut timed: Vec<(usize, f64, f64)> = { days.iter() }
        .filter_map(|d| {
            let (time, times) = d.used.filter(|(time, _)| *time >= USED)?;
            let back = now.checked_sub(number(&d.day)?)? as usize;
            (back < BACK).then_some((back, times, time))
        })
        .collect();
    timed.sort_by_key(|(back, ..)| *back);
    let step = step(&timed).filter(|s| s.new > s.old)?;
    Some(Slower {
        day: days_before(today, step.at as i64)?,
        when: when(step.at, now),
        text: format!(
            "From {} to {} stutters in an hour of use.",
            each(step.old),
            each(step.new)
        ),
    })
}

fn came(seen: &Seen, back: impl Fn(u64) -> Option<usize>, names: &[String]) -> Vec<New> {
    let mut all = BTreeSet::new();
    let mut often: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let marks = seen.past.map_or(&[][..], |p| &p.marks);
    for mark in marks {
        if let (Some((kind, name)), Some(back)) = (&mark.update, back(mark.at)) {
            // The next version of the same thing is the same thing.
            let plain: String = name.chars().filter(|c| !c.is_ascii_digit()).collect();
            often.entry(plain).or_default().insert(back);
            all.insert((back, *kind, name.clone()));
        }
    }
    all.retain(|(_, _, name)| {
        let plain: String = name.chars().filter(|c| !c.is_ascii_digit()).collect();
        often.get(&plain).is_none_or(|days| days.len() < OFTEN)
    });
    for program in seen.programs {
        let day = day(&program.day);
        if let Some(back) = day.and_then(|d| names.iter().position(|n| *n == d)) {
            all.insert((back, Kind::Program, program.name.clone()));
        }
    }
    all.into_iter()
        .map(|(back, kind, name)| New {
            back,
            kind,
            name,
            hint: false,
        })
        .collect()
}

pub fn changed(seen: &Seen) -> Changed {
    let today = seen.now.saturating_add_signed(seen.ahead) / DAY;
    let back = |at: u64| {
        let back = today.checked_sub(at.saturating_add_signed(seen.ahead) / DAY)? as usize;
        (back < BACK).then_some(back)
    };
    let names: Vec<String> = (0..BACK as i64)
        .map(|n| days_before("1970-01-01", n - today as i64).unwrap_or_default())
        .collect();

    let used: Vec<Option<(f64, f64)>> = names
        .iter()
        .map(|name| {
            let day = seen.days.iter().find(|d| d.day == *name)?;
            day.used.filter(|(time, _)| *time >= USED)
        })
        .collect();
    let mut on: BTreeSet<usize> = { used.iter().enumerate() }
        .filter_map(|(n, u)| u.map(|_| n))
        .collect();
    let mut crashes = [0; BACK];
    if let (Some(records), Some(past)) = (seen.records, seen.past) {
        on.extend(past.marks.iter().filter_map(|m| back(m.at)));
        let mut same: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        for r in records {
            let Some(back) = back(r.at) else { continue };
            on.insert(back);
            if of_app(r.what) {
                let times = same.entry((back, &r.name)).or_insert(0);
                *times += 1;
                crashes[back] += usize::from(*times <= SAME);
            }
        }
        // The day in which the record begins is not whole.
        // Headroom keeps what it has read, also when Windows has written over it since.
        let kept = { records.iter() }.filter(|r| of_app(r.what)).map(|r| r.at);
        let first = { past.since.into_iter().chain(kept).min() }
            .map(|at| today.saturating_sub(at.saturating_add_signed(seen.ahead) / DAY));
        on.retain(|n| first.is_some_and(|f| (*n as u64) < f));
    } else {
        on.clear();
    }

    let mut new = came(seen, back, &names);
    let cells: Vec<Cell> = { (0..BACK).rev() }
        .map(|n| Cell {
            when: when(n, today),
            stutters: used[n].map(|(time, times)| times / time),
            crashes: on.contains(&n).then(|| crashes[n]),
            new: new.iter().filter(|x| x.back == n).count(),
        })
        .collect();

    let timed: Vec<(usize, f64, f64)> = { used.iter().enumerate() }
        .filter_map(|(n, u)| u.map(|(time, times)| (n, times, time)))
        .collect();
    let broken: Vec<_> = on.iter().map(|n| (*n, crashes[*n] as f64, 1.0)).collect();
    // Getting worse is what somebody asks about, so it goes first.
    let found = [
        step(&timed).map(|s| (s, "stutters", "in an hour of use")),
        step(&broken).map(|s| (s, "crashes", "a day")),
    ]
    .into_iter()
    .flatten()
    .max_by_key(|(s, what, _)| (s.new > s.old, *what == "stutters"));

    let enough = BEFORE + AFTER;
    let Some((step, what, unit)) = found else {
        let few = timed.len() < enough;
        let mut text = match timed.len() {
            0 => format!(
                "Headroom has not timed a whole day yet. After {enough} days of use it can say when the laptop got slower."
            ),
            n if few => format!(
                "Headroom has timed {n} {} of use so far. After {enough} it can say when the laptop got slower.",
                if n == 1 { "day" } else { "days" }
            ),
            n => format!(
                "{n} days of use were timed, and none clearly divides a better time from a worse one. A small change can stay hidden between good and bad days."
            ),
        };
        text += &match on.len() {
            n if n >= enough => format!(
                " Windows' own record of {n} days shows no day from which on more apps crashed."
            ),
            _ if seen.records.is_none() || seen.past.is_none() => {
                " Windows' record of crashes could not be read.".into()
            }
            _ => " Windows' record of crashes is too short to compare.".into(),
        };
        new.sort_by_key(|n| (n.back, n.kind));
        return Changed {
            cells,
            title: if few && on.len() < enough {
                "Too early to name a day"
            } else {
                "No day stands out"
            }
            .into(),
            text,
            new,
            since: None,
        };
    };
    let numbers = format!(
        "From {} to {} {what} {unit}.",
        each(step.old),
        each(step.new)
    );
    let worse = step.new > step.old;
    // What came on the last good day may have been felt only afterwards.
    for one in new.iter_mut().filter(|_| worse) {
        one.hint = (step.at..=step.last).contains(&one.back);
    }
    new.sort_by_key(|n| (!n.hint, n.back, n.kind));
    let text = match (worse, new.iter().filter(|n| n.hint).count()) {
        (false, _) => format!("{numbers} Whatever was done then has helped."),
        (true, 0) => format!(
            "{numbers} No new app and no update is known from that time, so look at what is used more since then."
        ),
        (true, 1) => format!(
            "{numbers} One thing came at that time. That can be chance: only being without it for some days shows it."
        ),
        (true, n) => format!(
            "{numbers} {n} things came at that time. That can be chance: only being without one for some days shows it."
        ),
    };
    let word = if worse { "worse" } else { "better" };
    Changed {
        cells,
        title: format!("It got {word} {}", when(step.at, today)),
        text,
        new,
        since: Some((step.at, worse)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Sunday, 2026-12-27, at noon.
    const NOW: u64 = 20_814 * DAY + DAY / 2;

    fn name(back: u64) -> String {
        days_before("2026-12-27", back as i64).expect("a day")
    }

    /// Stutters of each day, today last. Each day was used for three hours.
    fn days(stutters: &[u32]) -> Vec<Day> {
        { stutters.iter().rev().zip(0..) }
            .map(|(n, back)| Day {
                day: name(back),
                used: Some((3.0, f64::from(*n))),
                ..Day::default()
            })
            .collect()
    }

    fn program(back: u64, what: &str) -> Program {
        Program {
            name: what.into(),
            day: name(back).replace('-', ""),
            ..Program::default()
        }
    }

    fn ask(stutters: &[u32], programs: &[Program]) -> Changed {
        changed(&Seen {
            now: NOW,
            ahead: 0,
            days: &days(stutters),
            records: None,
            past: None,
            programs,
        })
    }

    fn hints(c: &Changed) -> Vec<&str> {
        { c.new.iter() }
            .filter(|n| n.hint)
            .map(|n| n.name.as_str())
            .collect()
    }

    #[test]
    fn the_day_is_found_and_what_came_then() {
        let all = [
            program(3, "Cleaner"),
            program(9, "Old game"),
            program(0, "Later"),
        ];
        let c = ask(&[3, 2, 4, 3, 2, 3, 30, 33, 28, 31], &all);
        assert_eq!(c.since, Some((3, true)));
        assert_eq!(c.title, "It got worse 3 days ago, on Thursday");
        assert!(c.text.contains("From 0.9 to 10 stutters"), "{}", c.text);
        assert!(c.text.contains("can be chance"));
        assert_eq!(hints(&c), ["Cleaner"]);
        assert_eq!(c.new.len(), 3, "the others are listed too");
        assert_eq!(c.cells[BACK - 1].when, "today");
        assert_eq!(c.cells[BACK - 4].new, 1);
    }

    #[test]
    fn home_and_the_page_name_the_same_day() {
        let bad = days(&[3, 2, 4, 3, 2, 3, 30, 33, 28, 31]);
        let slower = slower(&bad, "2026-12-27").expect("it did");
        assert_eq!(slower.when, "3 days ago, on Thursday");
        assert_eq!(slower.day, "2026-12-24");
        assert!(slower.text.contains("From 0.9 to 10"), "{}", slower.text);
        for calm in [&[30, 33, 28, 31, 3, 2, 4][..], &[4; 9], &[2, 40, 45], &[]] {
            assert_eq!(super::slower(&days(calm), "2026-12-27"), None);
        }
    }

    #[test]
    fn what_came_on_the_last_good_day_is_a_hint_too() {
        let c = ask(&[3, 2, 4, 3, 30, 33], &[program(2, "Evening app")]);
        assert_eq!((c.since, hints(&c).len()), (Some((1, true)), 1));
        let c = ask(&[3, 2, 4, 3, 30, 33], &[]);
        assert!(
            hints(&c).is_empty() && c.text.contains("No new app"),
            "{}",
            c.text
        );
    }

    #[test]
    fn better_is_said_as_well_and_blames_nobody() {
        let c = ask(&[30, 33, 28, 31, 3, 2, 4], &[program(2, "New part")]);
        assert_eq!(c.since, Some((2, false)));
        assert!(c.title.starts_with("It got better") && hints(&c).is_empty());
    }

    #[test]
    fn one_bad_day_and_few_days_blame_nobody() {
        let came = [
            program(0, "Innocent"),
            program(1, "Innocent"),
            program(3, "Innocent"),
        ];
        for days in [
            &[3, 2, 4, 3, 60, 3, 2, 4][..],
            &[4, 5, 3, 6, 4, 5, 7, 4],
            &[0, 0, 0, 0, 1, 1, 0],
            &[1, 1, 1, 1, 1, 60, 1, 1, 60, 1],
            &[2, 40, 45],
            &[],
        ] {
            let c = ask(days, &came);
            assert_eq!(c.since, None, "{days:?}: {}", c.title);
            assert!(hints(&c).is_empty());
        }
        assert!(ask(&[2, 40, 45], &[]).title.contains("Too early"));
        assert!(ask(&[4; 9], &[]).title.contains("No day"));
    }

    #[test]
    fn chance_seldom_names_a_day() {
        // Laptops where nothing ever changed: calm ones, and ones where trouble comes in heaps.
        let mut seed = 7_u64;
        let mut roll = |most: u64| {
            seed = { seed.wrapping_mul(6_364_136_223_846_793_005) }
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % most) as u32
        };
        for heaps in [false, true] {
            for many in [6, 12, 30] {
                let wrong = (0..300)
                    .filter(|_| {
                        let one = |_| match (heaps, roll(4)) {
                            (true, 0) => 20 + roll(60),
                            _ => roll(9) + roll(9),
                        };
                        let days: Vec<u32> = (0..many).map(one).collect();
                        ask(&days, &[]).since.is_some()
                    })
                    .count();
                println!("heaps {heaps}, {many} days: {wrong} of 300 wrong");
                // By the rules 2 in 100. A few more can happen in a test as small as this.
                assert!(wrong <= 12, "heaps {heaps}, {many} days: {wrong} of 300");
            }
        }
    }

    #[test]
    fn a_real_change_is_found_more_often_than_not() {
        let mut seed = 3_u64;
        let mut roll = |most: u64| {
            seed = { seed.wrapping_mul(6_364_136_223_846_793_005) }
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % most) as u32
        };
        for (many, since, times, least) in [(14, 6, 3, 35), (14, 3, 5, 65), (30, 6, 3, 65)] {
            let found = (0..200)
                .filter(|_| {
                    let days: Vec<u32> = (0..many)
                        .map(|i| (roll(9) + roll(9)) * if i >= many - since { times } else { 1 })
                        .collect();
                    let c = ask(&days, &[]);
                    let at = c.since.filter(|(_, worse)| *worse).map(|(at, _)| at as i32);
                    at.is_some_and(|at| (at - since + 1).abs() <= 1)
                })
                .count();
            println!("{times} times worse for {since} of {many} days: found {found} of 200");
            assert!(found >= least * 2, "{found} of 200");
        }
    }

    #[test]
    fn a_day_that_was_hardly_used_does_not_count() {
        let mut all = days(&[3, 2, 4, 3, 30, 33]);
        for d in &mut all[..2] {
            d.used = Some((0.1, 9.0));
        }
        all[2].used = None;
        let seen = Seen {
            now: NOW,
            ahead: 0,
            days: &all,
            records: None,
            past: None,
            programs: &[],
        };
        let c = changed(&seen);
        assert_eq!(c.since, None);
        assert_eq!(c.cells[BACK - 1].stutters, None);
    }

    fn crash(back: u64, app: &str) -> Record {
        Record {
            at: NOW - back * DAY,
            name: app.into(),
            ..Record::new(Trouble::Crash)
        }
    }

    fn on(backs: impl IntoIterator<Item = u64>) -> Vec<Mark> {
        { backs.into_iter() }
            .map(|back| Mark {
                at: NOW - back * DAY,
                update: None,
            })
            .collect()
    }

    #[test]
    fn crashes_are_known_from_the_first_day_on() {
        let records: Vec<Record> =
            { (0..5).flat_map(|d| [crash(d, "one"), crash(d, "two")]) }.collect();
        let mut past = Past {
            marks: on(0..20),
            since: Some(NOW - 40 * DAY),
        };
        past.marks.push(Mark {
            at: NOW - 5 * DAY,
            update: Some((Kind::Update, "Sample driver".into())),
        });
        let ask = |records: &[Record], past: &Past| {
            changed(&Seen {
                now: NOW,
                ahead: 0,
                days: &[],
                records: Some(records),
                past: Some(past),
                programs: &[],
            })
        };
        let c = ask(&records, &past);
        assert_eq!(c.since, Some((4, true)), "{}", c.text);
        assert!(
            c.text.contains("From 0.0 to 2.0 crashes a day"),
            "{}",
            c.text
        );
        assert_eq!(hints(&c), ["Sample driver"]);
        assert_eq!(c.cells[0].crashes, None, "the laptop was off");

        // Days on which it was off are no good days.
        let short = Past {
            marks: on(0..6),
            ..past.clone()
        };
        assert_eq!(ask(&records, &short).since, None);
        // Nor are days from which the record is gone.
        let short = Past {
            since: Some(NOW - 5 * DAY),
            ..past.clone()
        };
        assert_eq!(ask(&records, &short).since, None);
        // One app that breaks fifty times in one hour is one bad day.
        let many = vec![crash(1, "loop"); 50];
        assert_eq!(ask(&many, &past).since, None);
    }

    #[test]
    fn titles_of_windows_become_names() {
        let line = |title: &str| {
            format!(
                "<Event><System><TimeCreated SystemTime='2026-12-27T12:00:00.0Z'/></System>\
                 <EventData><Data Name='updateTitle'>{title}</Data></EventData></Event>"
            )
        };
        let read = |title: &str| mark(&line(title)).expect("a mark").update;
        assert_eq!(
            read("9MWPM2CQNLHN-Maker.GamingServices"),
            Some((Kind::App, "Gaming Services".into()))
        );
        assert_eq!(
            read("2026-12 Update &amp; fix (KB5137299) (Version 1.2)"),
            Some((Kind::Update, "2026-12 Update & fix (KB5137299)".into()))
        );
        assert_eq!(
            read("Security Intelligence Update for a guard - KB2267602"),
            None
        );
        let only = mark("<TimeCreated SystemTime='2026-12-27T12:00:00.0Z'/>");
        assert_eq!(only.map(|m| (m.at, m.update)), Some((NOW, None)));
        assert_eq!(mark("nonsense"), None);
    }

    #[test]
    fn what_comes_all_the_time_is_left_out() {
        let marks = |days: u64| Past {
            marks: { 0..days }
                .map(|back| Mark {
                    at: NOW - back * DAY,
                    update: Some((Kind::App, format!("Runtime {back}"))),
                })
                .collect(),
            since: None,
        };
        let new = |past: &Past| {
            changed(&Seen {
                now: NOW,
                ahead: 0,
                days: &[],
                records: None,
                past: Some(past),
                programs: &[],
            })
            .new
            .len()
        };
        assert_eq!((new(&marks(3)), new(&marks(4))), (3, 0));
    }

    #[test]
    fn the_day_of_the_wall_clock_counts() {
        // Half past eleven in the evening is already tomorrow with a clock that is five hours ahead.
        let seen = |ahead| {
            changed(&Seen {
                now: 20_814 * DAY + 23 * 3600,
                ahead,
                days: &[],
                records: None,
                past: None,
                programs: &[program(0, "Now")],
            })
        };
        assert_eq!(seen(0).new[0].back, 0);
        assert_eq!(seen(5 * 3600).new[0].back, 1);
        assert_eq!(seen(-5 * 3600).new[0].back, 0);
    }

    #[test]
    fn days_are_read_and_nonsense_is_not() {
        assert_eq!(day("20261224").as_deref(), Some("2026-12-24"));
        assert_eq!(day("2026-12-24").as_deref(), Some("2026-12-24"));
        for text in ["", "2026", "24.12.2026", "\u{e9}\u{e9}\u{e9}\u{e9}"] {
            assert_eq!(day(text), None, "{text}");
        }
    }
}
