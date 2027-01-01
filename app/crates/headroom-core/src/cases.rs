//! Why an app crashes or freezes, for any app. A code alone proves little, so every sign counts: how often, where, what
//! else happened then, and whether other apps have it too. "I do not know" is always one of the answers.

use crate::{
    diagnose::Place,
    records::{Record, Trouble, Whose},
};
use std::collections::{BTreeMap, BTreeSet};

const HOUR: u64 = 3_600;
const DAY: u64 = 86_400;
/// Days that a case shows, today last.
pub const DAYS: usize = 30;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Cause {
    App,
    /// Another program that put a part of itself into the app.
    AddOn,
    Graphics,
    Drive,
    /// The memory chips.
    Memory,
    /// No memory was left.
    Full,
    Space,
    /// A file of the app is missing or broken.
    Damaged,
    Security,
    Windows,
    Unknown,
}

/// How sure an answer is. A crash record alone never makes it certain, so there is no "sure".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sure {
    Likely,
    Possibly,
    Unknown,
}

impl Sure {
    pub fn word(self) -> &'static str {
        match self {
            Sure::Likely => "Likely",
            Sure::Possibly => "Possibly",
            Sure::Unknown => "Not known yet",
        }
    }
}

/// One app that crashed or stopped answering.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub app: String,
    pub crashes: usize,
    pub freezes: usize,
    pub last: u64,
    /// How often on each of the last days, today last.
    pub days: [u8; DAYS],
    pub cause: Cause,
    pub sure: Sure,
    /// What happened and why, in one or two sentences.
    pub answer: String,
    /// The one thing to do now.
    pub step: String,
    /// What speaks for the answer.
    pub signs: Vec<String>,
    pub place: Option<Place>,
    /// Code and file, for people who want to look it up.
    pub technical: String,
}

/// The weights and the words of a code.
fn code(number: u32) -> Option<(Vec<(Cause, f64)>, &'static str)> {
    let wanted = format!("{number:08x}|");
    let line = include_str!("codes.txt")
        .lines()
        .find_map(|l| l.strip_prefix(&wanted))?;
    let (weights, words) = line.split_once('|')?;
    let mut parts = weights.split(' ');
    let weights = std::iter::from_fn(|| Some((parts.next()?, parts.next()?)))
        .filter_map(|(name, weight)| Some((cause(name)?, weight.parse().ok()?)));
    Some((weights.collect(), words))
}

fn cause(word: &str) -> Option<Cause> {
    Some(match word {
        "app" => Cause::App,
        "addon" => Cause::AddOn,
        "graphics" => Cause::Graphics,
        "drive" => Cause::Drive,
        "memory" => Cause::Memory,
        "full" => Cause::Full,
        "space" => Cause::Space,
        "damaged" => Cause::Damaged,
        "security" => Cause::Security,
        "windows" => Cause::Windows,
        _ => return None,
    })
}

/// What a blue screen number means: the side it comes from, and words that follow "because".
pub fn stop(number: u64) -> Option<(&'static str, &'static str)> {
    let wanted = format!("{number:x}|");
    let line = include_str!("stops.txt")
        .lines()
        .find_map(|l| l.strip_prefix(&wanted))?;
    line.split_once('|')
}

fn near<'a>(
    all: &'a [Record],
    at: u64,
    span: u64,
    what: &'a [Trouble],
) -> impl Iterator<Item = &'a Record> {
    all.iter()
        .filter(move |r| what.contains(&r.what) && r.at.abs_diff(at) <= span)
}

struct Weights(BTreeMap<Cause, f64>, Vec<String>);

impl Weights {
    fn times(&mut self, cause: Cause, factor: f64) {
        // A cause the code did not speak of can still come from the other signs.
        *self.0.entry(cause).or_insert(3.0) *= factor;
    }

    fn sign(&mut self, text: impl Into<String>) {
        self.1.push(text.into());
    }
}

/// All apps with trouble, the worst first. `records` may hold everything Windows wrote down.
pub fn cases(records: &[Record], now: u64) -> Vec<Case> {
    let since = now.saturating_sub(DAYS as u64 * DAY);
    let mut apps: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for record in records
        .iter()
        .filter(|r| matches!(r.what, Trouble::Crash | Trouble::Freeze))
        .filter(|r| r.at >= since && !r.name.is_empty())
    {
        apps.entry(&record.name).or_default().push(record);
    }
    let mut all: Vec<Case> = apps
        .into_iter()
        .map(|(app, mut own)| {
            own.sort_by_key(|r| r.at);
            case(app, &own, records, now)
        })
        .collect();
    // Many times and lately comes first.
    let weight = |c: &Case| {
        let days = now.saturating_sub(c.last) as f64 / DAY as f64;
        (c.crashes + c.freezes) as f64 * 0.5_f64.powf(days / 7.0)
    };
    all.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    all
}

fn case(app: &str, own: &[&Record], all: &[Record], now: u64) -> Case {
    let crashes: Vec<&Record> = own
        .iter()
        .copied()
        .filter(|r| r.what == Trouble::Crash)
        .collect();
    let freezes = own.len() - crashes.len();
    let mut days = [0u8; DAYS];
    for record in own {
        let ago = (now.saturating_sub(record.at) / DAY) as usize;
        if let Some(day) = DAYS.checked_sub(1 + ago).and_then(|i| days.get_mut(i)) {
            *day = day.saturating_add(1);
        }
    }
    let newest = own.last().map_or(now, |r| r.at);
    let main = crashes.last().copied();
    let known = main.and_then(|r| code(r.code));
    let mut weights = Weights(
        BTreeMap::from([
            (Cause::App, 20.0),
            (Cause::AddOn, 5.0),
            (Cause::Unknown, 10.0),
        ]),
        Vec::new(),
    );
    if let Some((list, _)) = &known {
        weights.0.remove(&Cause::App);
        weights.0.remove(&Cause::AddOn);
        weights.0.extend(list.iter().copied());
    }
    let stranger = where_it_broke(&crashes, &mut weights);
    others(app, &crashes, all, &mut weights);
    let seen = at_that_time(own, all, &mut weights);
    let total: f64 = weights.0.values().sum();
    let (best, share) = weights
        .0
        .iter()
        .filter(|(cause, _)| **cause != Cause::Unknown)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or((Cause::Unknown, 0.0), |(c, w)| (*c, w / total));
    // Once can be chance, unless the reason was written down next to it.
    let once = own.len() == 1;
    let sure = match share {
        s if s >= 0.7 && (!once || s >= 0.85) => Sure::Likely,
        s if s >= 0.4 && (!once || seen.contains(&best)) => Sure::Possibly,
        _ => Sure::Unknown,
    };
    let what = known.map_or(
        if crashes.is_empty() {
            "It stopped answering and was closed."
        } else {
            "It ended by itself."
        },
        |(_, words)| words,
    );
    let (why, step, place) = answer(app, best, sure, once, stranger.as_deref());
    let technical = main.map_or_else(String::new, |r| {
        let part = if r.part.is_empty() {
            "an unknown file"
        } else {
            &r.part
        };
        format!("{:08x} in {part}", r.code)
    });
    Case {
        app: app.into(),
        crashes: crashes.len(),
        freezes,
        last: newest,
        days,
        cause: if sure == Sure::Unknown {
            Cause::Unknown
        } else {
            best
        },
        sure,
        answer: format!("{what} {why}"),
        step,
        signs: weights.1,
        place,
        technical,
    }
}

/// The file in which it broke, and whether it is the same each time. Gives the name of a foreign program if one is in it.
fn where_it_broke(crashes: &[&Record], weights: &mut Weights) -> Option<String> {
    let newest = crashes.last()?;
    let spots: BTreeSet<(&str, u64)> = crashes.iter().map(|r| (r.part.as_str(), r.value)).collect();
    let files: BTreeSet<&str> = crashes.iter().map(|r| r.part.as_str()).collect();
    if crashes.len() >= 3 && spots.len() == 1 {
        weights.times(Cause::App, 4.0);
        weights.times(Cause::AddOn, 4.0);
        weights.times(Cause::Memory, 0.2);
        weights.sign("It breaks at exactly the same place each time, so it is a mistake in a program and not chance.");
    } else if crashes.len() >= 3 && files.len() == crashes.len() {
        weights.times(Cause::AddOn, 0.5);
        weights.times(Cause::Memory, 3.0);
        weights.sign("It breaks at a different place each time.");
    }
    match &newest.whose {
        Whose::Other(who) => {
            weights.times(Cause::AddOn, 10.0);
            weights.times(Cause::App, 0.3);
            weights.sign(format!(
                "It broke in {}, a file of {who}. That program put a part of itself into this app.",
                newest.part
            ));
            Some(who.clone())
        }
        Whose::Driver => {
            weights.times(Cause::Graphics, 8.0);
            weights.sign(format!("It broke in {}, a file of a driver.", newest.part));
            None
        }
        Whose::App => {
            weights.times(Cause::App, 1.5);
            weights.sign("It broke in one of its own files.");
            None
        }
        Whose::Windows => {
            weights.sign(
                "It broke in a file of Windows. That only says where it stopped, not who caused it.",
            );
            None
        }
        Whose::Unknown => None,
    }
}

/// Do other apps have the same trouble?
fn others(app: &str, crashes: &[&Record], all: &[Record], weights: &mut Weights) {
    let Some(newest) = crashes.last() else {
        return;
    };
    let week = near(all, newest.at, 7 * DAY, &[Trouble::Crash]).filter(|r| r.name != app);
    let (mut names, mut files, mut same) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for record in week {
        names.insert(record.name.as_str());
        files.insert(record.part.as_str());
        if matches!(record.whose, Whose::Other(_)) && record.whose == newest.whose {
            same.insert(record.name.as_str());
        }
    }
    if !same.is_empty() {
        weights.times(Cause::AddOn, 10.0);
        weights.sign(format!(
            "The same foreign file also broke {}.",
            same.into_iter().collect::<Vec<_>>().join(", ")
        ));
    } else if names.len() >= 2 && files.len() >= 2 {
        weights.times(Cause::Memory, 5.0);
        weights.times(Cause::Drive, 3.0);
        weights.times(Cause::Windows, 3.0);
        weights.times(Cause::App, 0.1);
        weights.sign(format!(
            "{} other apps crashed in the same days, each in another file. Then it is seldom the app.",
            names.len()
        ));
    }
}

/// What else did Windows write down around those times?
fn at_that_time(own: &[&Record], all: &[Record], weights: &mut Weights) -> Vec<Cause> {
    let share = |span: u64, what: &[Trouble]| {
        let hits = own
            .iter()
            .filter(|r| near(all, r.at, span, what).next().is_some())
            .count();
        // Chance puts one record next to another now and then.
        hits > 0 && hits * 2 >= own.len()
    };
    let mut seen = Vec::new();
    let checks: [(u64, &[Trouble], Cause, &str); 4] = [
        (
            HOUR,
            &[
                Trouble::Drive,
                Trouble::Failing,
                Trouble::Files,
                Trouble::Slow,
            ],
            Cause::Drive,
            "A drive had trouble in the same hour.",
        ),
        (
            300,
            &[Trouble::Memory],
            Cause::Full,
            "Memory was nearly used up at that moment.",
        ),
        (
            120,
            &[Trouble::Graphics],
            Cause::Graphics,
            "The graphics driver restarted at that moment.",
        ),
        (
            7 * DAY,
            &[Trouble::BadMemory],
            Cause::Memory,
            "A test of Windows found damaged memory.",
        ),
    ];
    for (span, what, cause, text) in checks {
        if share(span, what) {
            weights.times(cause, 8.0);
            weights.sign(text);
            seen.push(cause);
        }
    }
    seen
}

fn answer(
    app: &str,
    cause: Cause,
    sure: Sure,
    once: bool,
    stranger: Option<&str>,
) -> (String, String, Option<Place>) {
    let app = crate::diagnose::plain(app);
    if sure == Sure::Unknown {
        return if once {
            (
                "It happened once, and that says nothing yet.".into(),
                "Nothing to do. If it happens again, Headroom compares the two.".into(),
                None,
            )
        } else {
            (
                "The records do not show why.".into(),
                format!("Look for an update of {app} first. Headroom goes on watching."),
                Some(Place::Apps),
            )
        };
    }
    let who = stranger.unwrap_or("another program");
    let (why, step, place) = match cause {
        Cause::App | Cause::Unknown => (
            "The mistake seems to be in the app itself.".into(),
            format!("Update {app}. If there is no update, repair it in the list of installed apps."),
            Some(Place::Apps),
        ),
        Cause::AddOn => (
            format!("The mistake seems to come from {who}, not from {app}."),
            format!("Update {who}, or switch off the part of it that shows up in other apps."),
            Some(Place::Apps),
        ),
        Cause::Graphics => (
            "The graphics driver seems to be behind it.".into(),
            "Install the newest graphics driver.".into(),
            Some(Place::Update),
        ),
        Cause::Drive => (
            "The drive seems to be behind it.".into(),
            "Copy the files you cannot lose to another place first. Then run Check the drive for errors on the page Fix a problem.".into(),
            Some(Place::Storage),
        ),
        Cause::Memory => (
            "The memory chips of the laptop may be faulty.".into(),
            "Save your work, open Start, type Windows Memory Diagnostic, and let it test after a restart.".into(),
            None,
        ),
        Cause::Full => (
            "There was not enough memory.".into(),
            "Keep fewer apps open next to it. The Memory page shows what holds the most.".into(),
            None,
        ),
        Cause::Space => (
            "The drive was full.".into(),
            "Make space. The Storage page shows what uses it.".into(),
            Some(Place::Storage),
        ),
        Cause::Damaged => (
            "The app seems to be damaged or only partly installed.".into(),
            format!("Remove {app} and install it again. Your documents stay, but look first whether it keeps anything inside itself."),
            Some(Place::Apps),
        ),
        Cause::Security => (
            "Something that protects the laptop stopped it.".into(),
            format!("Look in Windows Security, under Protection history, whether {app} is named there. Get the app from its maker, and do not switch the protection off."),
            Some(Place::Security),
        ),
        Cause::Windows => (
            "A part of Windows seems to be damaged.".into(),
            "Run Check Windows for damage on the page Fix a problem.".into(),
            None,
        ),
    };
    (why, step, place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn crash(app: &str, number: u32, part: &str, whose: Whose, days: u64) -> Record {
        Record {
            at: NOW - days * DAY - 100,
            what: Trouble::Crash,
            name: app.into(),
            value: 0x1234,
            part: part.into(),
            whose,
            code: number,
        }
    }

    fn other(what: Trouble, at: u64) -> Record {
        Record {
            at,
            ..Record::new(what)
        }
    }

    #[test]
    fn once_is_not_an_answer() {
        let all = [crash("notes", 0xc000_0005, "ntdll.dll", Whose::Windows, 1)];
        let case = &cases(&all, NOW)[0];
        assert_eq!((case.sure, case.cause), (Sure::Unknown, Cause::Unknown));
        assert!(case.answer.contains("once"), "{}", case.answer);
        assert_eq!(case.days[DAYS - 2], 1);
    }

    #[test]
    fn a_foreign_file_at_the_same_place_is_named() {
        let part = |days| {
            let whose = Whose::Other("Overlay Maker".into());
            crash("game", 0xc000_0005, "overlay.dll", whose, days)
        };
        let case = &cases(&[part(1), part(3), part(6)], NOW)[0];
        assert_eq!((case.sure, case.cause), (Sure::Likely, Cause::AddOn));
        assert!(case.answer.contains("Overlay Maker"), "{}", case.answer);
        assert_eq!(case.technical, "c0000005 in overlay.dll");
    }

    #[test]
    fn many_apps_in_many_places_point_to_the_laptop() {
        let mut all: Vec<Record> = ["a.dll", "b.dll", "c.dll"]
            .into_iter()
            .zip(1..)
            .map(|(part, days)| Record {
                value: days,
                ..crash("notes", 0xc000_0005, part, Whose::Windows, days)
            })
            .collect();
        for (app, part) in [("mail", "x.dll"), ("player", "y.dll")] {
            all.push(crash(app, 0xc000_0005, part, Whose::App, 2));
        }
        let all = cases(&all, NOW);
        let case = all.iter().find(|c| c.app == "notes").expect("there");
        assert_eq!(case.cause, Cause::Memory, "{:?}", case.signs);
        assert!(!case.step.is_empty() && case.signs.len() >= 2);
    }

    #[test]
    fn what_happened_at_the_same_time_counts() {
        let own = |days| crash("editor", 0xc000_0006, "editor.exe", Whose::App, days);
        let all = [own(1), other(Trouble::Drive, NOW - DAY - 500)];
        let case = &cases(&all, NOW)[0];
        assert_eq!((case.sure, case.cause), (Sure::Likely, Cause::Drive));
        let mut full = own(2);
        full.code = 0x8000_0003;
        let near = other(Trouble::Memory, full.at - 60);
        assert_eq!(cases(&[full, near], NOW)[0].cause, Cause::Full);
    }

    #[test]
    fn freezes_count_too_and_the_worst_comes_first() {
        let freeze = |at| Record {
            at,
            name: "browser".into(),
            ..Record::new(Trouble::Freeze)
        };
        let all = [
            crash("old", 0xc000_0005, "old.exe", Whose::App, 25),
            crash("old", 0xc000_0005, "old.exe", Whose::App, 26),
            freeze(NOW - 50),
            freeze(NOW - 60),
        ];
        let all = cases(&all, NOW);
        assert_eq!(all[0].app, "browser");
        assert_eq!((all[0].freezes, all[0].days[DAYS - 1]), (2, 2));
        assert_eq!(all[0].technical, "");
        assert!(cases(&[], NOW).is_empty());
    }

    #[test]
    fn every_line_of_both_tables_can_be_read() {
        for line in include_str!("codes.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let number = u32::from_str_radix(&line[..8], 16).expect("a number");
            let (weights, words) = code(number).expect("found");
            let sum: f64 = weights.iter().map(|w| w.1).sum();
            assert!((30.0..=100.0).contains(&sum), "{line}");
            assert!(words.ends_with('.'), "{line}");
        }
        let mut seen = BTreeSet::new();
        for line in include_str!("stops.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let number = line.split('|').next().expect("a number");
            assert!(seen.insert(number), "{number} twice");
            let number = u64::from_str_radix(number, 16).expect("a number");
            assert!(stop(number).is_some_and(|(_, words)| !words.is_empty()));
        }
        assert_eq!(stop(0x1234_5678), None);
        assert_eq!(code(1), None);
    }
}
