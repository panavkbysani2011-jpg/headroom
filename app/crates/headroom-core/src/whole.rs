//! The check of the whole laptop: every look that Headroom can take, put into one list with the most important first.
//! Each finding comes from a reading. What could not be read is said, and never counted as fine.

use crate::{
    begin::{State, Step, Way},
    cases::Case,
    checkup::{Check, Level},
    deep::Detail,
    diagnose::{Answer, Place},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Speed,
    Parts,
    Battery,
    Files,
    Internet,
    Apps,
    Windows,
    Safety,
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::Speed,
        Part::Parts,
        Part::Battery,
        Part::Files,
        Part::Internet,
        Part::Apps,
        Part::Windows,
        Part::Safety,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Part::Speed => "Speed",
            Part::Parts => "Parts and heat",
            Part::Battery => "Battery",
            Part::Files => "Space and files",
            Part::Internet => "Internet",
            Part::Apps => "Apps",
            Part::Windows => "Windows",
            Part::Safety => "Safety",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub part: Part,
    pub name: String,
    pub level: Level,
    pub value: String,
    pub text: String,
    pub way: Way,
}

/// Everything that was looked at. What is missing is left out of the list.
#[derive(Default)]
pub struct Looked<'a> {
    pub checks: &'a [Check],
    pub inside: &'a [Detail],
    pub safety: &'a [Detail],
    pub steps: &'a [Step],
    pub cases: Option<&'a [Case]>,
    /// Stutters in the last seven days, and how many of those days were watched.
    pub stutters: Option<(usize, usize)>,
    /// Automatic help is switched on.
    pub helps: bool,
    pub internet: Option<&'a Answer>,
    pub now: u64,
}

/// Said by another list too, in other words.
const TWICE: [&str; 6] = [
    "Antivirus programs",
    "Last real restart",
    "Room on the Windows drive",
    "Network",
    "Processor speed",
    "Battery charge",
];

fn part_of(name: &str) -> Part {
    match name {
        "Memory"
        | "Processor"
        | "Drive speed"
        | "Page file"
        | "Other programs that tune"
        | "Loading apps ahead"
        | "Windows search"
        | "Processor speed limit"
        | "Processor parts in use" => Part::Speed,
        "Battery wear" | "Charger" => Part::Battery,
        "Free space" => Part::Files,
        "Last restart" => Part::Windows,
        _ => Part::Parts,
    }
}

fn way_of(name: &str) -> Way {
    match name {
        "Memory" | "Page file" => Way::Memory,
        "Processor" => Way::Processor,
        "Heat" => Way::Cooling,
        "Free space" => Way::Space,
        "Drive speed" | "Drive health" => Way::Storage,
        "Battery wear" | "Charger" => Way::Battery,
        _ => Way::Nowhere,
    }
}

/// Which of the steps for a new laptop belong here. The others are said by a reading.
fn step_part(id: &str) -> Option<Part> {
    Some(match id {
        "devices" => Part::Parts,
        "backup" => Part::Files,
        "startup" | "apps" | "newer" => Part::Apps,
        "settings" => Part::Windows,
        _ => return None,
    })
}

/// How much a trouble of this part is worth. Files and safety come before comfort.
fn weight(f: &Finding) -> u32 {
    let level = match f.level {
        Level::Danger => 1000,
        Level::Warning => 100,
        _ => 0,
    };
    let by_name = match f.name.as_str() {
        "Drive health" => 90,
        "A second copy of your files" => 70,
        "Windows drive" => 65,
        "Free space" => 60,
        _ => match f.part {
            Part::Safety => 55,
            Part::Speed => 50,
            Part::Windows => 40,
            Part::Internet => 35,
            Part::Parts => 30,
            Part::Files => 28,
            Part::Apps => 25,
            Part::Battery => 20,
        },
    };
    level + by_name
}

/// All findings, those of one part together.
pub fn findings(looked: &Looked) -> Vec<Finding> {
    let mut all: Vec<Finding> = Vec::new();
    for check in looked.checks.iter().filter(|c| !TWICE.contains(&c.name)) {
        all.push(Finding {
            part: part_of(check.name),
            name: check.name.into(),
            level: check.level,
            value: format!("{}. {}", check.word, check.proof),
            text: check.advice.into(),
            way: if check.level == Level::Good {
                Way::Nowhere
            } else {
                way_of(check.name)
            },
        });
    }
    let details = |list: &'_ [Detail], part: Option<Part>| -> Vec<Finding> {
        list.iter()
            .filter(|d| !TWICE.contains(&d.name))
            .map(|d| Finding {
                part: part.unwrap_or_else(|| part_of(d.name)),
                name: d.name.into(),
                level: d.level,
                value: d.value.clone(),
                text: d.text.clone(),
                way: match d.place {
                    Some(place) => Way::Windows(place),
                    None if d.level == Level::Good => Way::Nowhere,
                    None => way_of(d.name),
                },
            })
            .collect()
    };
    all.extend(details(looked.inside, None));
    all.extend(details(looked.safety, Some(Part::Safety)));
    for step in looked.steps {
        let Some(part) = step_part(step.id) else {
            continue;
        };
        all.push(Finding {
            part,
            name: step.title.into(),
            level: match step.state {
                State::Fine => Level::Good,
                State::Look => Level::Warning,
                State::Yours | State::Reading => Level::Unknown,
            },
            value: step.now.clone(),
            text: step.why.into(),
            way: if step.state == State::Fine {
                Way::Nowhere
            } else {
                step.way
            },
        });
    }
    if let Some(cases) = looked.cases {
        let new = |c: &&Case| c.last + 14 * 86_400 > looked.now;
        let worst = cases
            .iter()
            .filter(new)
            .max_by_key(|c| c.crashes + c.freezes);
        let count: usize = { cases.iter().filter(new) }
            .map(|c| c.crashes + c.freezes)
            .sum();
        all.push(Finding {
            part: Part::Apps,
            name: "Crashes in two weeks".into(),
            level: match count {
                0 => Level::Good,
                1 | 2 => Level::Unknown,
                _ => Level::Warning,
            },
            value: match worst {
                None => "None".into(),
                Some(c) => format!("{count}, most often {}", crate::diagnose::plain(&c.app)),
            },
            text: worst.map_or_else(
                || "Nothing crashed or froze.".into(),
                |c| format!("{} {}", c.answer, c.step),
            ),
            way: if worst.is_some() {
                Way::Crashes
            } else {
                Way::Nowhere
            },
        });
    }
    if let Some((times, days)) = looked.stutters.filter(|(_, days)| *days > 0) {
        let each = times as f64 / days as f64;
        all.push(Finding {
            part: Part::Speed,
            name: "Stutters".into(),
            level: if each > 5.0 {
                Level::Warning
            } else {
                Level::Good
            },
            value: format!("{times} in {days} {}", if days == 1 { "day" } else { "days" }),
            text: if each > 5.0 && looked.helps {
                "It stands still often. Automatic help works against it. Its page says what the reason was each time."
            } else if each > 5.0 {
                "It stands still often. Turn on automatic help, and see on its page at which hours it happens."
            } else {
                "A few short ones are normal."
            }
            .into(),
            way: if each > 5.0 {
                Way::Autopilot
            } else {
                Way::Nowhere
            },
        });
    }
    if let Some(answer) = looked.internet {
        for step in &answer.steps {
            all.push(Finding {
                part: Part::Internet,
                name: step.name.into(),
                level: step.level,
                value: step.word.into(),
                text: step.detail.clone(),
                way: if step.level == Level::Good {
                    Way::Nowhere
                } else {
                    Way::Network
                },
            });
        }
    }
    all.sort_by_key(|f| f.part);
    all
}

/// The places of what is worth doing, the most important first.
pub fn to_do(all: &[Finding]) -> Vec<usize> {
    let mut list: Vec<usize> = (0..all.len())
        .filter(|&i| matches!(all[i].level, Level::Warning | Level::Danger))
        .collect();
    list.sort_by_key(|&i| std::cmp::Reverse(weight(&all[i])));
    list
}

/// The sentence at the top, and the numbers behind it.
pub fn verdict(all: &[Finding]) -> (String, String) {
    let of = |level: Level| all.iter().filter(|f| f.level == level).count();
    let (bad, look, open) = (of(Level::Danger), of(Level::Warning), of(Level::Unknown));
    let title = match (bad, look) {
        // Good shape is only said when most of it was really seen.
        (0, 0) if of(Level::Good) <= open => "Too little could be read to say".into(),
        (0, 0) => "This laptop is in good shape".to_string(),
        (0, 1) => "One thing is worth doing".into(),
        (0, n) => format!("{n} things are worth doing"),
        (1, _) => "One thing needs you now".into(),
        (n, _) => format!("{n} things need you now"),
    };
    let mut text = format!("{} of {} checks are fine", of(Level::Good), all.len());
    if open > 0 {
        text += &format!(", {open} with a ? need your own look or gave no answer");
    }
    (title, text + ".")
}

/// Plain text for a message to someone who helps. No names of people, files or networks.
pub fn report(all: &[Finding]) -> String {
    let (title, text) = verdict(all);
    let mut out = format!("Headroom, check of the whole laptop\r\n{title}. {text}\r\n");
    let line = |f: &Finding| {
        let mark = match f.level {
            Level::Good => "ok",
            Level::Warning => "look",
            Level::Danger => "act",
            Level::Unknown => "?",
        };
        // The way to the internet names the network, so only the word is given.
        format!("[{mark}] {}: {}\r\n", f.name, f.value)
    };
    for part in Part::ALL {
        let mut own = all.iter().filter(|f| f.part == part).peekable();
        if own.peek().is_some() {
            out += &format!("\r\n{}\r\n", part.word());
            out.extend(own.map(line));
        }
    }
    out
}

/// The place in Windows, for the words on a button.
pub fn button(way: Way) -> &'static str {
    match way {
        Way::Nowhere => "",
        Way::Windows(Place::Security) => "Open Windows Security",
        Way::Windows(Place::Update) => "Open Windows Update",
        Way::Windows(Place::Apps) => "Open installed apps",
        Way::Windows(Place::Power) => "Open power settings",
        Way::Windows(_) => "Open settings",
        Way::Startup => "Choose which start",
        Way::Programs => "Go through the apps",
        Way::Space | Way::Clean => "Free up space",
        Way::Options => "Look through them",
        Way::Battery => "See the battery",
        Way::Cooling => "Check the cooling",
        Way::Autopilot => "Open automatic help",
        Way::Backup => "Open Windows Backup",
        Way::Devices => "See the parts",
        Way::Hands => "Test by hand",
        Way::Memory => "See the memory",
        Way::Processor => "See the processor",
        Way::Storage => "See the storage",
        Way::Network => "See the network",
        Way::Apps => "See the apps",
        Way::Crashes => "See what crashed",
        Way::Laptop => "See this laptop",
        Way::Whole => "Check the whole laptop",
        Way::Since => "See what changed",
        Way::Changes => "See the changes",
        Way::Settings => "Open the settings",
        Way::Fix => "Fix a problem",
        Way::Frozen => "See why apps froze",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{checkup, deep, safety};

    fn looked<'a>(checks: &'a [Check], inside: &'a [Detail], safe: &'a [Detail]) -> Looked<'a> {
        Looked {
            checks,
            inside,
            safety: safe,
            now: 100 * 86_400,
            ..Looked::default()
        }
    }

    fn example() -> Vec<Finding> {
        let checks = checkup::checkup(&checkup::Facts {
            system_drive: Some(("C:".into(), 1 << 30, 200 << 30)),
            ..Default::default()
        });
        let inside = deep::inspect(&deep::Inside {
            memory: 8 << 30,
            slow_drive: Some(true),
            guards: Some(vec![]),
            ..Default::default()
        });
        let safe = safety::inspect(&safety::Guarding {
            guards: Some(vec![]),
            remote: Some(true),
            ..Default::default()
        });
        findings(&looked(&checks, &inside, &safe))
    }

    #[test]
    fn nothing_is_said_twice() {
        let all = example();
        let mut names: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
        names.sort_unstable();
        let many = names.len();
        names.dedup();
        assert_eq!(names.len(), many);
        assert!(!names.contains(&"Antivirus programs") && names.contains(&"Virus protection"));
    }

    #[test]
    fn danger_comes_first_and_then_what_matters_most() {
        let all = example();
        let order: Vec<&str> = to_do(&all)
            .into_iter()
            .map(|i| all[i].name.as_str())
            .collect();
        assert_eq!(order[..2], ["Free space", "Virus protection"]);
        let place = |name: &str| order.iter().position(|n| *n == name);
        assert!(place("Windows drive") < place("Remote Desktop"));
        assert_eq!(verdict(&all).0, "2 things need you now");
    }

    #[test]
    fn what_is_fine_has_no_button_and_every_button_has_words() {
        for f in example() {
            if f.level == Level::Good {
                assert_eq!(f.way, Way::Nowhere, "{}", f.name);
            }
            assert_eq!(button(f.way).is_empty(), f.way == Way::Nowhere);
        }
    }

    #[test]
    fn an_empty_look_claims_nothing() {
        let all = findings(&Looked::default());
        assert!(all.is_empty());
        assert_eq!(verdict(&all).1, "0 of 0 checks are fine.");
        assert!(verdict(&all).0.contains("Too little"));
        // Windows gave no answer to anything, so nothing may be called fine.
        let quiet = findings(&looked(
            &[],
            &deep::inspect(&deep::Inside::default()),
            &safety::inspect(&safety::Guarding::default()),
        ));
        let fine: Vec<_> = quiet.iter().filter(|f| f.level == Level::Good).collect();
        assert!(
            fine.is_empty(),
            "{:?}",
            fine.iter().map(|f| (&f.name, &f.value)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn nobody_is_told_to_switch_on_what_is_on() {
        let text = |helps| {
            let all = findings(&Looked {
                stutters: Some((149, 3)),
                helps,
                ..Looked::default()
            });
            all[0].text.clone()
        };
        assert!(text(false).contains("Turn on") && !text(true).contains("Turn on"));
    }

    #[test]
    fn the_report_names_every_finding() {
        let all = example();
        let text = report(&all);
        assert!(all.iter().all(|f| text.contains(&f.name)));
        assert!(text.contains("Safety") && !text.contains("Internet\r\n"));
    }
}
