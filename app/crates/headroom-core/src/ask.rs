//! The box where a person asks in their own words. A small language network (`headroom-net`) reads the sentence, and a model
//! that was taught with sentences, 286 of them real questions of other people, finds out which of 49 meanings it has
//! (`tools/lab/teach_ask.py`). The answer is then put together from the readings of this laptop
//! by fixed rules, so it can be wrong about what was meant, but it cannot make a number up. All of it stays here.

use crate::{numbers::Number, words};
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

const BOXES: usize = 4096;
/// How much each kind of sign counts. The same numbers as in the teaching.
const WORD: f64 = 1.0;
const PIECE: f64 = 0.5;
const SAME_AS: f64 = 1.0;
const PAIR: f64 = 0.7;
/// Below this it does not answer but asks what was meant.
pub const GUESS: f64 = 0.3;
/// From here on it does not offer other meanings.
pub const SURE: f64 = 0.8;
/// One correction moves a sentence this far.
const STEP: f64 = 2.5;
/// Never further away from what it was taught.
const FAR: f64 = 8.0;
pub const KIND: &str = "ask";
const YEAR: u64 = 365 * 86_400;

struct Taught {
    names: Vec<&'static str>,
    scale: f64,
    start: Vec<f64>,
    weights: &'static [u8],
    /// How much each number of a sentence's place among all sentences counts for each meaning.
    places: Vec<f32>,
    same: HashMap<&'static str, Vec<usize>>,
}

fn taught() -> &'static Taught {
    static ONCE: OnceLock<Taught> = OnceLock::new();
    ONCE.get_or_init(|| {
        let file: &'static [u8] = include_bytes!("ask.bin");
        let end = file.iter().position(|b| *b == 0).unwrap_or(0);
        let names: Vec<&str> = std::str::from_utf8(&file[..end])
            .unwrap_or("")
            .lines()
            .collect();
        let number = |i: usize| {
            let at = end + 1 + i * 4;
            let four = file.get(at..at + 4).and_then(|b| b.try_into().ok());
            f64::from(four.map_or(0.0, f32::from_le_bytes))
        };
        let mut same: HashMap<&str, Vec<usize>> = HashMap::new();
        for (n, line) in include_str!("ask-same.txt").lines().enumerate() {
            for word in line.split_whitespace() {
                let all = same.entry(word).or_default();
                if !all.contains(&n) {
                    all.push(n);
                }
            }
        }
        let begin = end + 1 + 4 * (names.len() + 1);
        let last = begin + names.len() * BOXES;
        let (four, _) = file.get(last..).unwrap_or(&[]).as_chunks::<4>();
        Taught {
            scale: number(0),
            start: (1..=names.len()).map(number).collect(),
            weights: file.get(begin..last).unwrap_or(&[]),
            places: four.iter().map(|b| f32::from_le_bytes(*b)).collect(),
            names,
            same,
        }
    })
}

fn split(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '\u{2019}'], "")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// "sloooow" is slow and "freeee" is free. Real words have a letter at most twice in a row.
fn unstretched(word: String) -> String {
    let letters: Vec<char> = word.chars().collect();
    let long = |run: &[char]| {
        run.len() == 3 && run[0] == run[1] && run[1] == run[2] && run[0].is_alphabetic()
    };
    if !letters.windows(3).any(long) {
        return word;
    }
    let shorter = |most: usize| -> String {
        let mut out: Vec<char> = Vec::new();
        for run in letters.chunk_by(|a, b| a == b) {
            // Few words end in one e, such as "freeee" and "threee".
            let keep = match run {
                ['e', _, _, ..] => 2,
                [_, _, _, ..] => most,
                _ => run.len(),
            };
            out.extend(&run[..keep]);
        }
        out.into_iter().collect()
    };
    let twice = shorter(2);
    if taught().same.contains_key(twice.as_str()) {
        twice
    } else {
        shorter(1)
    }
}

/// Fire, water and swollen batteries. A miss would be dangerous, so this does not depend on the model alone.
fn dangerous(words: &[String]) -> bool {
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let wet = [
        "water", "milk", "coffee", "tea", "juice", "cola", "coke", "soda", "beer", "wine", "drink",
        "soup", "liquid", "lemonade",
    ];
    let went = [
        "poured", "pour", "spilled", "spilt", "spill", "dropped", "fell", "knocked", "splashed",
        "over", "into", "keyboard", "keys",
    ];
    let burns = [
        "smoke", "smoking", "smokes", "sparks", "flames", "burnt", "burning",
    ];
    (any(&wet) && any(&went))
        || any(&["spilled", "spilt"])
        || (any(&burns)
            && any(&[
                "smell", "smells", "smelling", "laptop", "charger", "battery", "out", "from", "it",
                "pc", "computer",
            ]))
        || (any(&["battery", "case", "bottom", "touchpad"])
            && any(&[
                "swollen", "bulging", "bulges", "swelling", "puffed", "bloated",
            ]))
}

/// "It was fine last week", "slow since the update", "what changed?" It asks for a time and not for a reason, which the
/// table does not tell apart. The time is in the words themselves.
fn before_it_was_fine(words: &[String]) -> bool {
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let bad = [
        "slow", "slower", "sluggish", "lags", "lag", "lagging", "laggy", "crashes", "crash",
        "crashing", "freezes", "freezing", "stutters", "hangs", "worse", "bad", "broken",
    ];
    let good = [
        "fast", "faster", "fine", "quick", "quicker", "smooth", "good", "well", "ok", "okay",
        "normal", "better",
    ];
    let then = [
        "yesterday",
        "week",
        "weeks",
        "month",
        "months",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "days",
    ];
    let came = ["update", "updated", "updates", "installed", "installing"];
    let asks = any(&["what", "anything", "something", "whats"]) && any(&["changed", "different"]);
    (asks && !any(&["headroom", "you"]))
        || (any(&bad) && any(&["since", "after"]) && (any(&then) || any(&came)))
        || (any(&good) && any(&["used"]) && any(&["to"]) && any(&["be", "run", "work"]))
        || (any(&good)
            && any(&["was", "were", "worked", "ran"])
            && (any(&then) || any(&["before", "until"])))
}

fn number_of(text: &str) -> usize {
    let mut h: u32 = 0x811C_9DC5;
    for b in text.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    (h ^ (h >> 15)) as usize % BOXES
}

/// The signs in a sentence, each with its weight. Must be the same as in the teaching.
fn signs(words: &[String]) -> Vec<(usize, f64)> {
    let mut all: BTreeMap<usize, f64> = BTreeMap::new();
    let mut put = |text: &str, much: f64| {
        let at = all.entry(number_of(text)).or_insert(0.0);
        *at = at.max(much);
    };
    let same = &taught().same;
    for w in words {
        put(&format!("w{w}"), WORD);
        let long: Vec<char> = format!("^{w}$").chars().collect();
        for piece in long.windows(3) {
            put(&format!("c{}", piece.iter().collect::<String>()), PIECE);
        }
    }
    let group = |w: &String| {
        same.get(w.as_str())
            .map_or_else(|| w.clone(), |g| format!("s{}", g[0]))
    };
    for w in words {
        for n in same.get(w.as_str()).into_iter().flatten() {
            put(&format!("s{n}"), SAME_AS);
        }
    }
    for pair in words.windows(2) {
        put(&format!("q{} {}", group(&pair[0]), group(&pair[1])), PAIR);
    }
    let edge = |i: usize| match i {
        0 => "^",
        i if i > words.len() => "$",
        i => words[i - 1].as_str(),
    };
    for i in 0..=words.len() {
        put(&format!("p{} {}", edge(i), edge(i + 1)), PAIR);
    }
    let size = all.values().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
    all.into_iter().map(|(at, v)| (at, v / size)).collect()
}

/// What the person showed by choosing another meaning. Only numbers are kept, never the sentence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Learned {
    moved: BTreeMap<(usize, String), (f64, u64)>,
}

impl Learned {
    pub fn from_numbers(all: &[Number]) -> Self {
        let moved = { all.iter() }
            .filter(|n| n.kind == KIND)
            .filter_map(|n| Some(((n.a.parse().ok()?, n.b.clone()), (n.value, n.at))))
            .collect();
        Learned { moved }
    }

    pub fn numbers(&self, now: u64) -> Vec<Number> {
        { self.moved.iter() }
            .filter(|(_, (_, at))| at + YEAR > now)
            .map(|((sign, meaning), (value, at))| Number {
                kind: KIND.into(),
                a: sign.to_string(),
                b: meaning.clone(),
                value: *value,
                at: *at,
            })
            .collect()
    }

    /// `right` is what was meant, `wrong` what the box took it for.
    pub fn correct(
        &mut self,
        text: &str,
        apps: &[(String, String)],
        right: &str,
        wrong: &str,
        now: u64,
    ) {
        let (words, _) = names_out(text, apps);
        for (sign, much) in signs(&words) {
            for (meaning, way) in [(right, STEP), (wrong, -STEP)] {
                if right == wrong || meaning.is_empty() {
                    continue;
                }
                let one = self
                    .moved
                    .entry((sign, meaning.into()))
                    .or_insert((0.0, now));
                *one = ((one.0 + way * much).clamp(-FAR, FAR), now);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.moved.is_empty()
    }

    /// How often it was corrected. Every correction has its own time.
    pub fn times(&self) -> usize {
        let times: std::collections::BTreeSet<u64> =
            self.moved.values().map(|(_, at)| *at).collect();
        times.len()
    }
}

/// Names that are also everyday words. They only count as an app if nothing else would make sense.
const EVERYDAY: [&str; 77] = [
    "settings",
    "search",
    "system",
    "windows",
    "host",
    "app",
    "service",
    "start",
    "microsoft",
    "video",
    "photos",
    "camera",
    "clock",
    "phone",
    "store",
    "tips",
    "registry",
    "runtime",
    "the",
    "input",
    "shell",
    "text",
    "client",
    "driver",
    "security",
    "health",
    "secure",
    "memory",
    "console",
    "this",
    "game",
    "games",
    "gaming",
    "battery",
    "laptop",
    "computer",
    "screen",
    "sound",
    "volume",
    "power",
    "drivers",
    "update",
    "updates",
    "updater",
    "network",
    "internet",
    "wifi",
    "bluetooth",
    "videos",
    "picture",
    "pictures",
    "file",
    "files",
    "folder",
    "time",
    "keyboard",
    "mouse",
    "touchpad",
    "printer",
    "fan",
    "heat",
    "space",
    "storage",
    "startup",
    "background",
    "message",
    "messages",
    "error",
    "free",
    "fast",
    "slow",
    "study",
    "work",
    "school",
    "class",
    "call",
    "meeting",
];
/// Apps that many people know. They are understood even if they do not run now.
const KNOWN: [&str; 46] = [
    "chrome",
    "edge",
    "brave",
    "firefox",
    "opera",
    "discord",
    "spotify",
    "teams",
    "zoom",
    "word",
    "excel",
    "powerpoint",
    "outlook",
    "steam",
    "minecraft",
    "valorant",
    "roblox",
    "fortnite",
    "photoshop",
    "premiere",
    "whatsapp",
    "vscode",
    "onedrive",
    "notepad",
    "obs",
    "vlc",
    "telegram",
    "slack",
    "canva",
    "blender",
    "unity",
    "figma",
    "youtube",
    "netflix",
    "skype",
    "itunes",
    "antigravity",
    "anydesk",
    "teamviewer",
    "mcafee",
    "norton",
    "epic",
    "ctfmon",
    "vmmem",
    "svchost",
    "msmpeng",
];

/// The words, with the name of an app changed into one word for all apps, and that app.
/// `apps` has the plain name of each and what its maker calls it.
pub(crate) fn names_out(text: &str, apps: &[(String, String)]) -> (Vec<String>, Option<String>) {
    let mut words: Vec<String> = split(text).into_iter().map(unstretched).collect();
    let mut found: Option<(usize, usize, String)> = None;
    for (key, title) in apps {
        let mut names = vec![split(key), split(title)];
        // "Google Chrome" is called Chrome, and "Microsoft Word" is called Word.
        if let [_, last] = names[1].as_slice() {
            names.push(vec![last.clone()]);
        }
        for name in names {
            let plain = name.len() == 1 && EVERYDAY.contains(&name[0].as_str());
            if name.is_empty() || plain || name.concat().len() < 3 {
                continue;
            }
            let at = words.windows(name.len()).position(|w| w == name);
            if let Some(at) = at
                && found.as_ref().is_none_or(|(_, long, _)| name.len() > *long)
            {
                found = Some((at, name.len(), key.clone()));
            }
        }
    }
    if found.is_none() {
        found = { words.iter() }
            .position(|w| KNOWN.contains(&w.as_str()))
            .map(|at| (at, 1, words[at].clone()));
    }
    let Some((at, long, app)) = found else {
        return (words, None);
    };
    words.splice(at..at + long, ["appname".to_string()]);
    (words, Some(app))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meant {
    pub meaning: &'static str,
    pub sure: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Understood {
    /// The likeliest first, at most three.
    pub meant: Vec<Meant>,
    pub app: Option<String>,
    /// Asks about a time before today.
    pub past: bool,
}

fn weigh(words: &[String], learned: &Learned) -> Vec<Meant> {
    let model = taught();
    let signs = signs(words);
    let said: Vec<&str> = { words.iter() }
        .map(|w| if w == "appname" { "app" } else { w })
        .collect();
    let place = headroom_net::place(&said);
    let mut points = model.start.clone();
    for (m, point) in points.iter_mut().enumerate() {
        let row = &model.weights[(m * BOXES).min(model.weights.len())..];
        for (sign, much) in &signs {
            let weight = row.get(*sign).map_or(0.0, |w| f64::from(w.cast_signed()));
            *point += weight * model.scale * much;
        }
        let row = &model.places[(m * place.len()).min(model.places.len())..];
        *point += f64::from(row.iter().zip(&place).map(|(a, b)| a * b).sum::<f32>());
        if !learned.is_empty() {
            for (sign, much) in &signs {
                let own = learned.moved.get(&(*sign, model.names[m].to_string()));
                *point += own.map_or(0.0, |(v, _)| v * much);
            }
        }
    }
    let most = points.iter().copied().fold(f64::MIN, f64::max);
    let all: f64 = points.iter().map(|p| (p - most).exp()).sum();
    let mut meant: Vec<Meant> = { model.names.iter().zip(&points) }
        .map(|(meaning, p)| Meant {
            meaning,
            sure: (p - most).exp() / all,
        })
        .collect();
    meant.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    meant.truncate(3);
    meant
}

/// What was asked before, so that "and Discord?" makes sense.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Before {
    pub meaning: String,
    pub app: Option<String>,
}

fn is_one_of(text: &[String], list: &[&str]) -> bool {
    list.contains(&text.join(" ").as_str())
}

/// "Yes, do it" after an answer with a button.
pub fn is_yes(text: &str) -> bool {
    const YES: [&str; 18] = [
        "yes",
        "yeah",
        "yep",
        "yes please",
        "yes do it",
        "do it",
        "do that",
        "sure",
        "ok do it",
        "go ahead",
        "please do",
        "please do it",
        "yea",
        "ya",
        "yup",
        "ok",
        "okay",
        "do it please",
    ];
    is_one_of(&split(text), &YES)
}

pub fn is_no(text: &str) -> bool {
    const NO: [&str; 9] = [
        "no",
        "nope",
        "no thanks",
        "dont",
        "do not",
        "nah",
        "stop",
        "never mind",
        "leave it",
    ];
    is_one_of(&split(text), &NO)
}

/// The parts of a sentence that ask for different things: "the wifi is slow and my battery drains".
pub(crate) fn clauses(text: &str) -> Vec<String> {
    let text = format!(" {} ", text.to_lowercase());
    let cut = [
        " and also ",
        " and ",
        " but ",
        " also ",
        " plus ",
        ", ",
        ". ",
        "? ",
        "! ",
        "; ",
    ]
    .iter()
    .fold(text, |t, sign| t.replace(sign, "\n"));
    { cut.lines().map(|l| l.trim().to_string()) }
        .filter(|l| split(l).len() >= 2)
        .collect()
}

/// Takes a few hundredths of a second. More than one if the person asks for more than one thing.
pub fn understand(
    text: &str,
    apps: &[(String, String)],
    before: Option<&Before>,
    learned: &Learned,
) -> Vec<Understood> {
    let one = |text: &str| -> Understood {
        let (words, app) = names_out(text, apps);
        let past = words.iter().any(|w| {
            [
                "yesterday",
                "week",
                "days",
                "monday",
                "month",
                "lately",
                "before",
            ]
            .contains(&w.as_str())
        });
        // "And Discord?" asks the same again about another app.
        let small = [
            "and", "what", "about", "how", "for", "now", "then", "ok", "appname", "is", "it",
        ];
        let again =
            app.is_some() && words.len() > 1 && words.iter().all(|w| small.contains(&w.as_str()));
        let about = ["and", "about"]
            .iter()
            .any(|w| words.iter().any(|x| x == w));
        if let Some(before) = before.filter(|b| again && about && b.app.is_some()) {
            let known = { taught().names.iter() }.find(|n| **n == before.meaning);
            if let Some(meaning) = known {
                let meant = vec![Meant { meaning, sure: 1.0 }];
                return Understood { meant, app, past };
            }
        }
        // "Why is it so big?" asks about the app of the question before.
        let it = words.iter().any(|w| w == "it" || w == "that");
        let mut meant = weigh(&words, learned);
        if dangerous(&words) {
            let danger = { taught().names.iter() }.find(|n| **n == "danger");
            meant.retain(|m| m.meaning != "danger");
            meant.splice(0..0, danger.map(|meaning| Meant { meaning, sure: 1.0 }));
            meant.truncate(3);
        } else if before_it_was_fine(&words) {
            meant.insert(
                0,
                Meant {
                    meaning: "changed",
                    sure: 1.0,
                },
            );
            meant.truncate(3);
        }
        let of_app = meant
            .first()
            .is_some_and(|m| ["app", "close", "calm", "remove"].contains(&m.meaning));
        let app = app.or_else(|| before.filter(|_| it && of_app).and_then(|b| b.app.clone()));
        Understood { meant, app, past }
    };
    if split(text).is_empty() {
        return Vec::new();
    }
    let whole = one(text);
    let parts = clauses(text);
    if parts.len() >= 2 {
        let mut all: Vec<Understood> = Vec::new();
        for part in parts.iter().map(|p| one(p)) {
            let Some(top) = part.meant.first() else {
                continue;
            };
            let new = all
                .iter()
                .all(|u| u.meant[0].meaning != top.meaning || u.app != part.app);
            if top.sure >= 0.6 && !["none", "hello"].contains(&top.meaning) && new {
                all.push(part);
            }
        }
        if all.len() >= 2 {
            all.truncate(2);
            return all;
        }
    }
    vec![whole]
}

/// What the person is asked if the sentence was not clear.
pub fn question(meaning: &str) -> &'static str {
    match meaning {
        "slow" => "The laptop is slow",
        "memory" => "What uses the memory?",
        "free" => "Make it faster now",
        "processor" => "What is running now?",
        "heat" => "It is hot or loud",
        "battery" => "The battery",
        "wear" => "Is the battery worn?",
        "space" => "I need more space",
        "big" => "What takes the most space?",
        "internet" => "The internet",
        "startup" => "What starts with Windows?",
        "crash" => "What crashed?",
        "safe" => "Is this laptop safe?",
        "update" => "Windows updates",
        "restart" => "When was the last restart?",
        "check" => "Check the whole laptop",
        "specs" => "What is inside this laptop?",
        "upgrade" => "Would new parts help?",
        "changed" => "It was fine before. What changed?",
        "did" => "What did Headroom do?",
        "lag" => "Will it lag soon?",
        "app" => "Tell me about an app",
        "close" => "Close an app",
        "calm" => "Slow an app down",
        "class" => "Is it ready for a class or call?",
        "leave" => "Can I close the laptop?",
        "sound" => "There is no sound",
        "microphone" => "The microphone",
        "camera" => "The camera",
        "bluetooth" => "Bluetooth",
        "usb" => "A USB device",
        "display" => "A second screen",
        "printer" => "The printer",
        "black" => "The screen is black or frozen",
        "open" => "An app does not open",
        "popups" => "Ads and pop-ups",
        "virus" => "I may have a virus",
        "scam" => "Somebody wants money or access",
        "danger" => "Smoke, liquid or a swollen battery",
        "failing" => "Files are gone",
        "backup" => "Are my files saved twice?",
        "learned" => "What have you learned?",
        "privacy" => "What do you know about me?",
        "option" => "Change a Windows setting",
        "remove" => "Remove an app",
        "hands" => "Test the keys and the screen",
        "auto" => "Automatic help",
        "today" => "What did I use today?",
        "hello" => "What can I ask?",
        _ => "Something else",
    }
}

/// All meanings, for tests and for the page that says what can be asked.
pub fn meanings() -> &'static [&'static str] {
    &taught().names
}

/// For the settings page of Windows that a sentence asks for: the words without the asking.
pub fn wish(text: &str) -> String {
    const ASKING: [&str; 34] = [
        "turn", "on", "off", "i", "want", "how", "do", "to", "can", "you", "please", "the", "my",
        "make", "windows", "change", "hide", "show", "get", "rid", "of", "disable", "enable",
        "switch", "in", "a", "stop", "put", "see", "me", "is", "it", "use", "should",
    ];
    let kept: Vec<String> = { split(text).into_iter() }
        .filter(|w| !ASKING.contains(&w.as_str()))
        .collect();
    kept.join(" ")
}

/// Whether two texts are about the same, for the search in lists. Kept here so the page needs one place only.
pub fn best(text: &str, among: &[(&str, &str)]) -> Option<usize> {
    words::rank(text, among).first().copied()
}

#[cfg(test)]
mod tests {
    #[test]
    fn danger_is_never_missed_and_not_seen_everywhere() {
        let top = |text: &str| {
            understand(text, &[], None, &Learned::default())
                .remove(0)
                .meant[0]
                .clone()
        };
        for text in [
            "my little brother poured milk over the keys",
            "coffee fell on it",
            "there is smoke from the charger",
            "the bottom is bulging",
            "it smells burnt",
        ] {
            assert_eq!(top(text).meaning, "danger", "{text}");
        }
        for text in ["why is it hot", "my battery is old", "burning a cd"] {
            assert_ne!(top(text).meaning, "danger", "{text}");
        }
    }

    #[test]
    fn stretched_words_are_understood() {
        let words = |text: &str| names_out(text, &[]).0.join(" ");
        assert_eq!(
            words("sooo sloooow plsss freeee my 1000 mb"),
            "so slow pls free my 1000 mb"
        );
    }

    use super::*;

    fn apps() -> Vec<(String, String)> {
        [
            ("chrome", "Google Chrome"),
            ("winword", "Microsoft Word"),
            ("code", "Visual Studio Code"),
            ("systemsettings", "Settings"),
            ("discord", "Discord"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .to_vec()
    }

    fn first(text: &str) -> (String, Option<String>) {
        let all = understand(text, &apps(), None, &Learned::default());
        (all[0].meant[0].meaning.into(), all[0].app.clone())
    }

    #[test]
    fn everyday_questions_are_understood() {
        for (text, meaning) in [
            ("why is my laptop so slow", "slow"),
            ("what is eating my ram?", "memory"),
            ("free up some memory please", "free"),
            ("Is my laptop safe?", "safe"),
            ("check my whole laptop", "check"),
            ("my wifi doesn't work", "internet"),
            ("how long will my battery last", "battery"),
            ("i spilled water on my keyboard", "danger"),
            ("what have you learned about me", "learned"),
            ("what is the capital of france", "none"),
            ("why did chrome crash yesterday", "crash"),
            ("what can i delete", "big"),
        ] {
            assert_eq!(first(text).0, meaning, "{text}");
        }
    }

    #[test]
    fn apps_are_found_by_every_name_they_have() {
        for (text, app) in [
            ("close chrome", "chrome"),
            ("close google chrome", "chrome"),
            ("why is word so heavy", "winword"),
            ("quit visual studio code", "code"),
            ("close spotify", "spotify"),
        ] {
            assert_eq!(first(text).1.as_deref(), Some(app), "{text}");
        }
        assert_eq!(first("open the settings of windows").1, None);
    }

    #[test]
    fn two_wishes_in_one_sentence_get_two_answers() {
        let all = understand(
            "my wifi is slow and the battery drains fast",
            &apps(),
            None,
            &Learned::default(),
        );
        let got: Vec<&str> = all.iter().map(|u| u.meant[0].meaning).collect();
        assert_eq!(got, ["internet", "battery"]);
        let one = understand("mouse and keyboard", &apps(), None, &Learned::default());
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn a_short_question_goes_on_from_the_one_before() {
        let before = Before {
            meaning: "calm".into(),
            app: Some("chrome".into()),
        };
        let ask =
            |text: &str| understand(text, &apps(), Some(&before), &Learned::default()).remove(0);
        let next = ask("and discord?");
        assert_eq!(
            (next.meant[0].meaning, next.app.as_deref()),
            ("calm", Some("discord"))
        );
        assert_eq!(ask("what about word").app.as_deref(), Some("winword"));
        assert_eq!(ask("close it").app.as_deref(), Some("chrome"));
        assert!(is_yes("Yes, do it!") && is_no("no thanks") && !is_yes("yes my wifi is slow"));
    }

    #[test]
    fn a_correction_is_remembered_and_changes_little_else() {
        let text = "my thing goes brr";
        let mut learned = Learned::default();
        let was = weigh(&names_out(text, &apps()).0, &learned)[0].meaning;
        let right = if was == "heat" { "slow" } else { "heat" };
        for _ in 0..3 {
            learned.correct(text, &apps(), right, was, 100);
        }
        let now = |l: &Learned| understand(text, &apps(), None, l)[0].meant[0].meaning;
        assert_eq!(now(&learned), right);
        let kept = Learned::from_numbers(&learned.numbers(200));
        assert_eq!(now(&kept), right);
        let other =
            |l: &Learned| understand("what is eating my ram", &apps(), None, l)[0].meant[0].meaning;
        assert_eq!(other(&learned), "memory");
        assert!(learned.numbers(YEAR + 200).is_empty());
    }

    #[test]
    fn strange_texts_do_no_harm() {
        for text in [
            "",
            "   ",
            "?!",
            "ß漢字🙂",
            &"a".repeat(5000),
            "a and b and c, d. e",
        ] {
            for one in understand(text, &apps(), None, &Learned::default()) {
                assert!(one.meant.len() == 3 && one.meant[0].sure <= 1.0);
            }
        }
    }

    #[test]
    fn it_answers_as_fast_as_someone_types() {
        let start = std::time::Instant::now();
        for _ in 0..20 {
            understand(
                "why is my laptop so slow today",
                &apps(),
                None,
                &Learned::default(),
            );
        }
        // The first one reads the file. Without the help of the optimiser, and still nothing to wait for.
        assert!(start.elapsed().as_millis() < 4000, "{:?}", start.elapsed());
    }

    #[test]
    fn every_meaning_has_its_question() {
        assert_eq!(meanings().len(), 49);
        for m in meanings().iter().filter(|m| **m != "none") {
            assert_ne!(question(m), "Something else", "{m}");
        }
    }

    #[test]
    fn a_wish_for_a_setting_keeps_only_the_setting() {
        assert_eq!(wish("Turn off the widgets please"), "widgets");
        assert_eq!(wish("I want dark mode"), "dark mode");
    }
}
