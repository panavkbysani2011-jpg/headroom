//! "What is RAM?" in plain words. And questions that are answered by reading a list of Windows at that moment, found by
//! their meaning among the examples in `questions.txt`.

use crate::{
    begin::Way,
    explore::{Around, Item, Meanings, Row, item},
    find,
    reply::{Bar, Does, Reply},
};
use headroom_net as net;
use std::sync::OnceLock;

struct Term {
    names: Vec<&'static str>,
    title: &'static str,
    text: &'static str,
    way: Option<Way>,
}

fn way(name: &str) -> Option<Way> {
    Some(match name {
        "memory" => Way::Memory,
        "processor" => Way::Processor,
        "storage" => Way::Storage,
        "network" => Way::Network,
        "battery" => Way::Battery,
        "apps" => Way::Apps,
        "laptop" => Way::Laptop,
        "cooling" => Way::Cooling,
        "programs" => Way::Programs,
        "crashes" => Way::Crashes,
        "startup" => Way::Startup,
        "autopilot" => Way::Autopilot,
        "clean" => Way::Clean,
        "safe" => Way::Whole,
        _ => return None,
    })
}

fn terms() -> &'static [Term] {
    static ALL: OnceLock<Vec<Term>> = OnceLock::new();
    ALL.get_or_init(|| {
        { include_str!("terms.txt").lines() }
            .filter(|l| !l.starts_with('#'))
            .filter_map(|line| {
                let parts: Vec<&str> = line.split('|').collect();
                let [names, title, text, leads] = parts[..] else {
                    return None;
                };
                Some(Term {
                    names: names.split(',').collect(),
                    title,
                    text,
                    way: way(leads),
                })
            })
            .collect()
    })
}

/// The answer if somebody asks what a word means, and only that.
pub fn explain(text: &str) -> Option<Reply> {
    const ASKING: [&[&str]; 16] = [
        &["what", "is"],
        &["whats"],
        &["what", "are"],
        &["what", "does"],
        &["what", "do"],
        &["explain"],
        &["define"],
        &["meaning", "of"],
        &["what", "exactly", "is"],
        &["tell", "me", "what"],
        &["can", "you", "explain"],
        &["can", "you", "tell", "me", "what"],
        &["how", "does"],
        &["why", "do", "i", "need"],
        &["what", "s"],
        &["whats", "the", "meaning", "of"],
    ];
    const SMALL: [&str; 17] = [
        "a", "an", "the", "mean", "means", "is", "are", "even", "please", "exactly", "do", "does",
        "for", "work", "works", "stand", "actually",
    ];
    let words = find::words(text);
    let asked = { ASKING.iter() }
        .filter(|a| words.len() > a.len() && words.iter().zip(**a).all(|(w, a)| w == a))
        .map(|a| a.len())
        .max()?;
    // "How does the wifi" alone is no such question, "how does the wifi work" is.
    if words[0] == "how" && !matches!(words.last().map(String::as_str), Some("work" | "works")) {
        return None;
    }
    let rest: Vec<&str> = { words[asked..].iter().map(String::as_str) }
        .filter(|w| !SMALL.contains(w))
        .collect();
    let rest = rest.join(" ");
    let term = terms().iter().find(|t| t.names.contains(&rest.as_str()))?;
    Some(Reply {
        title: term.title.into(),
        text: term.text.into(),
        button: match &term.way {
            Some(Way::Whole) => "Check how safe it is",
            Some(_) => "Show me here",
            None => "",
        },
        does: term.way.map(Does::Go),
        ..Reply::default()
    })
}

/// How something is done in Windows. Fixed texts, checked by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HowTo {
    pub title: &'static str,
    pub text: &'static str,
    /// The page of Windows' own Settings, or nothing.
    pub page: &'static str,
}

/// What answers a question.
#[derive(Clone, Copy, Debug)]
pub enum Source {
    List(&'static Item),
    HowTo(HowTo),
    /// The readings of this laptop, as for a sentence with this meaning.
    Meaning(&'static str),
}

/// Every example question and what answers it.
fn questions() -> &'static [(Source, &'static str)] {
    static ALL: OnceLock<Vec<(Source, &str)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let lines = |text: &'static str| text.lines().filter(|l| !l.starts_with('#'));
        let lists = lines(include_str!("questions.txt"))
            .filter_map(|l| l.split_once('|'))
            .filter_map(|(id, question)| Some((Source::List(item(id)?), question)));
        let texts = [include_str!("answers.txt"), include_str!("basics.txt")];
        let answers = texts.into_iter().flat_map(lines).flat_map(|line| {
            let parts: Vec<&str> = line.split('|').collect();
            let (how, questions) = match parts[..] {
                [title, text, page, questions] => (HowTo { title, text, page }, questions),
                _ => return Vec::new(),
            };
            { questions.split(';') }
                .map(|q| (Source::HowTo(how), q))
                .collect()
        });
        let meant = lines(include_str!("meant.txt"))
            .filter_map(|l| l.split_once('|'))
            .map(|(meaning, question)| (Source::Meaning(meaning), question));
        lists.chain(answers).chain(meant).collect()
    })
}

/// Where each question stands, worked out beforehand like `find.bin`.
fn table() -> &'static [u8] {
    include_bytes!("questions.bin")
}

const SMALL: f32 = 400.0;
const ROW: usize = 4 + net::SIZE;
/// Nearer than this, it asks for the same thing.
const SAME: f32 = 0.72;
/// Near enough if there is no better idea what the sentence means.
const CLOSE: f32 = 0.58;

#[cfg(test)]
fn number_of(text: &str) -> u32 {
    text.bytes().fold(0x811C_9DC5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// What answers this question, and how near the closest example is, 0 to 1.
pub fn nearest(place: &net::Place) -> Option<(Source, f32)> {
    let rows = table().as_chunks::<ROW>().0;
    { questions().iter().zip(rows) }
        .map(|((source, _), row)| {
            let far: f32 = { row[4..].iter().zip(place) }
                .map(|(a, b)| f32::from(a.cast_signed()) * b)
                .sum();
            (*source, far / SMALL)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The answer, if an example is near enough. A list is read first, so its answer comes a moment later.
/// `lost` if the sentence itself is no help.
pub fn answer(place: &net::Place, lost: bool) -> Option<Reply> {
    let (source, _) = near_enough(place, lost)?;
    Some(match source {
        Source::List(item) => reading(item),
        Source::HowTo(how) => Reply {
            title: how.title.into(),
            text: how.text.into(),
            button: if how.page.is_empty() {
                ""
            } else {
                "Open in Windows"
            },
            does: (!how.page.is_empty()).then_some(Does::Open(find::Kind::Page, how.page)),
            ..Reply::default()
        },
        Source::Meaning(_) => return None,
    })
}

fn near_enough(place: &net::Place, lost: bool) -> Option<(Source, f32)> {
    let least = if lost { CLOSE } else { SAME };
    nearest(place).filter(|(_, near)| *near >= least)
}

/// If this meaning says little about what would help: small talk, something else, or only a guess.
pub fn is_lost(meaning: &str, sure: f64) -> bool {
    matches!(meaning, "hello" | "none" | "learned" | "privacy") || sure < 0.55
}

/// What is meant, if an example about this very laptop is the nearest one.
pub fn meant(place: &net::Place, lost: bool) -> Option<&'static str> {
    match near_enough(place, lost)?.0 {
        Source::Meaning(meaning) => Some(meaning),
        _ => None,
    }
}

/// Shown while the list is read.
pub fn reading(item: &Item) -> Reply {
    Reply {
        title: "Looking".into(),
        text: format!("Headroom asks Windows for: {}.", item.title),
        does: Some(Does::Read(item.id)),
        at_once: true,
        ..Reply::default()
    }
}

/// The answer from the rows that were read just now.
pub fn read(item: &'static Item, rows: &[Row], words: &Meanings, around: &Around) -> Reply {
    let lines = item.lines(rows, words, around);
    let all = lines.len();
    let bars = { lines.into_iter().take(5) }.map(|(_, line)| Bar {
        name: line.name,
        value: line.value,
        share: if item.ranked { line.share } else { -1.0 },
    });
    let bars: Vec<Bar> = bars.collect();
    let title = match (&bars[..], all) {
        ([], _) => format!("{}: nothing found", item.title),
        ([one], _) if one.value.is_empty() => one.name.clone(),
        ([one], _) => format!("{}: {}", one.name, one.value),
        (_, all) => format!("{}: {all}", item.title),
    };
    Reply {
        title,
        text: if all > 5 {
            format!("{}. Read just now. These are five of them.", item.detail)
        } else {
            format!("{}. Read just now.", item.detail)
        },
        bars: if all > 1 { bars } else { vec![] },
        button: "Show everything about it",
        does: Some(Does::Open(find::Kind::Detail, item.id)),
        ..Reply::default()
    }
}

/// Windows did not give the list.
pub fn closed(item: &'static Item, why: String) -> Reply {
    Reply {
        title: format!("{}: Windows did not say", item.title),
        text: why,
        button: "Try it on its page",
        does: Some(Does::Open(find::Kind::Detail, item.id)),
        ..Reply::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(source: &Source) -> &'static str {
        match source {
            Source::List(item) => item.id,
            Source::HowTo(how) => how.title,
            Source::Meaning(meaning) => meaning,
        }
    }

    /// After a change of any question: HEADROOM_WRITE=1 cargo test -p headroom-core the_questions_fit
    #[test]
    fn the_questions_fit_their_table() {
        let written = |text: &str| text.lines().filter(|l| !l.starts_with('#')).count();
        let lists = questions()
            .iter()
            .filter(|(s, _)| matches!(s, Source::List(_)))
            .count();
        assert_eq!(
            lists,
            written(include_str!("questions.txt")),
            "a list that is not there"
        );
        let mut titles: Vec<&str> = Vec::new();
        for (source, _) in questions() {
            if let Source::HowTo(how) = source {
                let page = |t: &&find::Thing| t.kind == find::Kind::Page && t.key == how.page;
                assert!(
                    how.page.is_empty() || find::things().iter().any(|t| page(&t)),
                    "{}",
                    how.page
                );
                assert!(
                    how.text.ends_with('.') && !how.text.contains(['\u{2014}', '\u{2013}']),
                    "{}",
                    how.title
                );
                titles.push(how.title);
            }
        }
        titles.dedup();
        assert_eq!(
            titles.len(),
            written(include_str!("answers.txt")) + written(include_str!("basics.txt")),
            "a line with a fault"
        );
        let rows = table().as_chunks::<ROW>().0;
        let fits = rows.len() == questions().len() && { questions().iter().zip(rows) }
            .all(|((_, q), row)| row[..4] == number_of(q).to_le_bytes());
        if !fits && std::env::var_os("HEADROOM_WRITE").is_some() {
            let mut file = Vec::new();
            for (_, question) in questions() {
                file.extend(number_of(question).to_le_bytes());
                let place = find::place_of(question);
                file.extend(place.map(|v| (v * SMALL).round().clamp(-127.0, 127.0) as i8 as u8));
            }
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/questions.bin");
            std::fs::write(path, file).expect("written");
            return;
        }
        assert!(fits, "questions.bin is older than the questions");
    }

    /// Which part answers, and with what, in the order in which the ask box tries them.
    fn answered(text: &str) -> (String, f64) {
        if let Some(reply) = crate::small::answer(text, "2026-12-31 09:41") {
            return (reply.title, 1.0);
        }
        if let Some(reply) = crate::order::order(text, &[], None) {
            return (format!("order {reply:?}"), 1.0);
        }
        if let Some(reply) = explain(text) {
            return (reply.title, 1.0);
        }
        let got = crate::ask::understand(text, &[], None, &crate::ask::Learned::default());
        let first = got.first().map(|g| &g.meant[0]);
        let lost = first.is_none_or(|m| is_lost(m.meaning, m.sure));
        if let Some((source, near)) = near_enough(&find::place_of(text), lost) {
            return (name(&source).into(), f64::from(near));
        }
        got.first().map_or((String::new(), 0.0), |first| {
            (first.meant[0].meaning.into(), first.meant[0].sure)
        })
    }

    #[test]
    fn everyday_questions_get_a_fitting_answer() {
        for exam in [
            include_str!("../../../../tools/lab/ask-basic-exam.txt"),
            include_str!("../../../../tools/lab/ask-basic-exam-2.txt"),
            include_str!("../../../../tools/lab/ask-basic-exam-3.txt"),
            include_str!("../../../../tools/lab/ask-basic-exam-4.txt"),
        ] {
            let lines: Vec<(&str, &str)> = { exam.lines().filter(|l| !l.starts_with('#')) }
                .filter_map(|l| l.split_once('|'))
                .collect();
            let mut wrong = 0;
            for (want, text) in &lines {
                let (got, sure) = answered(text);
                if !want.split(',').any(|w| got.starts_with(w)) {
                    wrong += 1;
                    println!("{text:<55} want {want:<28} got {got} {sure:.2}");
                }
            }
            println!("{} of {} right", lines.len() - wrong, lines.len());
            assert!(
                wrong * 20 <= lines.len(),
                "more than one in twenty is wrong"
            );
        }
    }

    /// Sentences that are not in the file. The first word is the list that should answer.
    #[test]
    fn the_same_question_in_other_words_finds_the_same_list() {
        let asked = [
            ("processor", "what cpu is in my computer"),
            ("graphics", "what gpu do i have"),
            ("neighbours", "what other devices are connected to my wifi"),
            ("setup", "whats my ip"),
            ("windows", "what windows version is this"),
            ("system", "what laptop model is this"),
            ("bluetooth", "show my paired bluetooth devices"),
            ("drive-health", "is this an ssd or hdd"),
            ("listening", "what ports are open on my laptop"),
            ("heard", "has any app used my webcam"),
            ("battery-cycles", "battery cycle count"),
            ("guards", "what antivirus is installed"),
            ("modules", "what speed is my memory"),
            ("wifi", "how good is my wifi signal"),
            ("programs", "list installed programs"),
            ("clock", "what time zone am i in"),
            ("usb", "what usb devices are plugged in"),
            ("people", "what user accounts exist on this pc"),
            ("Take a screenshot", "how can i screenshot"),
            ("See the Wi-Fi password", "i forgot my wifi password"),
            (
                "Put two windows side by side",
                "how to have two windows on one screen",
            ),
            ("Get a deleted file back", "recover a file i deleted"),
            ("Reset this laptop", "how to factory reset this pc"),
            ("Keep the screen on", "my screen turns off too quickly"),
            (
                "Connect a Bluetooth device",
                "how to connect airpods to my laptop",
            ),
            (
                "Change the background",
                "how can i change my desktop picture",
            ),
            ("Print something", "how can i print a page"),
            ("Turn the screen around", "my display is rotated"),
        ];
        let wrong: Vec<String> = { asked.iter() }
            .filter_map(|(id, text)| {
                let (found, near) = nearest(&find::place_of(text))?;
                let name = name(&found);
                (name != *id || near < SAME).then(|| format!("{text}: {name} {near:.2}"))
            })
            .collect();
        assert!(wrong.len() <= 2, "{wrong:#?}");
    }

    #[test]
    fn what_belongs_to_another_answer_is_not_read_from_a_list() {
        for text in [
            "why is my laptop slow",
            "free some memory",
            "my wifi does not work",
            "is my laptop safe",
            "what crashed yesterday",
            "how much space is left",
            "my battery is swollen",
            "what is the capital of france",
            "there is no sound",
            "bluetooth does not connect",
        ] {
            let (found, near) = nearest(&find::place_of(text)).expect("a nearest one");
            let left = near < SAME || matches!(found, Source::Meaning(_));
            assert!(left, "{text}: {} {near:.2}", name(&found));
        }
    }

    #[test]
    fn every_meaning_in_the_examples_exists() {
        for (source, question) in questions() {
            if let Source::Meaning(meaning) = source {
                assert!(crate::ask::meanings().contains(meaning), "{question}");
            }
        }
    }

    #[test]
    fn words_are_explained_and_problems_are_not() {
        assert_eq!(
            explain("What is RAM?").expect("known").title,
            "Memory (RAM)"
        );
        assert_eq!(
            explain("what does throttling mean").expect("known").title,
            "Throttling"
        );
        assert!(explain("whats a page file").is_some());
        assert!(explain("explain dns please").is_some());
        for text in [
            "what is using my ram",
            "what is wrong with my battery",
            "is my ram full",
            "ram",
        ] {
            assert_eq!(explain(text), None, "{text}");
        }
        for term in terms() {
            let r = explain(&format!("what is {}", term.names[0])).expect(term.title);
            assert!(
                !r.text.contains(['\u{2014}', '\u{2013}']) && r.text.ends_with('.'),
                "{}",
                r.title
            );
            assert_eq!(r.button.is_empty(), r.does.is_none(), "{}", r.title);
        }
        assert!(terms().len() >= 50, "{}", terms().len());
        for (number, line) in include_str!("terms.txt")
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.starts_with('#'))
        {
            let leads = line.rsplit('|').next().unwrap_or_default();
            assert!(
                leads.is_empty() || way(leads).is_some(),
                "line {number}: {leads}"
            );
        }
    }
}
