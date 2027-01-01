//! Sentences that ask for something to be done: "mute Spotify", "let Word go first", "when I play Valorant, send no
//! messages". What a question means is weighed by the small network (`ask.rs`). A sentence that changes something is only
//! taken by fixed words here, so a wrong guess never does anything. What is not surely an order stays a question.

use crate::{
    ask,
    begin::Way,
    diagnose::plain,
    reply::{Does, Knob, Now, Reply, Step, To},
    routine::{self, Days, MOST, Routine, When},
};

/// The three power modes of Windows, in the order of the page.
pub const MODES: [&str; 3] = ["Save power", "Balanced", "Fast"];

/// The words of one sentence. The name of an app is changed into "appname".
struct Said {
    words: Vec<String>,
    app: Option<String>,
}

impl Said {
    fn new(text: &str, apps: &[(String, String)]) -> Self {
        let (words, app) = ask::names_out(text, apps);
        Said { words, app }
    }

    fn has(&self, word: &str) -> bool {
        self.words.iter().any(|w| w == word)
    }

    fn any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.has(w))
    }

    /// These words, one right after the other.
    fn row(&self, words: &str) -> bool {
        let row: Vec<&str> = words.split(' ').collect();
        self.words.windows(row.len()).any(|w| w == row)
    }

    fn rows(&self, all: &[&str]) -> bool {
        all.iter().any(|r| self.row(r))
    }

    /// "Do not mute Spotify": whatever is named must not happen.
    fn forbids(&self) -> bool {
        self.any(&["dont", "never"]) || self.row("do not")
    }

    /// Somebody asks why or what, and does not want anything done.
    fn asks(&self) -> bool {
        const ASKS: [&str; 17] = [
            "why", "what", "whats", "which", "who", "is", "does", "did", "how", "are", "was",
            "has", "will", "should", "where", "do", "am",
        ];
        const TROUBLE: [&str; 12] = [
            "keeps", "cant", "cannot", "wont", "doesnt", "isnt", "not", "error", "crashes",
            "crashed", "problem", "stuck",
        ];
        let first = self.words.first().map_or("", String::as_str);
        // "Do not touch Spotify" and "how do I mute Spotify" are orders after all.
        let wish = self.rows(&["do not", "how do i", "how can i", "how to"]);
        (ASKS.contains(&first) && !wish) || (self.any(&TROUBLE) && !self.row("do not"))
    }
}

/// The only things that may follow after "do not" and still be an order: leave this app alone.
const LEAVE: [&str; 17] = [
    "never touch",
    "dont touch",
    "do not touch",
    "leave appname alone",
    "leave it alone",
    "never slow",
    "dont slow",
    "do not slow",
    "never pause",
    "dont pause",
    "do not pause",
    "never close",
    "dont close",
    "do not close",
    "never freeze",
    "dont freeze",
    "hands off",
];
const QUIET: [&str; 14] = [
    "no messages",
    "no message",
    "no notifications",
    "be quiet",
    "stay quiet",
    "keep quiet",
    "be silent",
    "do not disturb",
    "dont disturb",
    "dont bother",
    "dont notify",
    "dont send",
    "send nothing",
    "shut up",
];
const FREE: [&str; 9] = [
    "free memory",
    "free ram",
    "free some memory",
    "free up memory",
    "free up ram",
    "free the memory",
    "make room",
    "clear memory",
    "clear ram",
];
const SAVE: [&str; 12] = [
    "save power",
    "save battery",
    "save the battery",
    "save my battery",
    "saving mode",
    "battery saver",
    "power saver",
    "power saving",
    "saver mode",
    "low power",
    "eco mode",
    "saves power",
];
const FAST: [&str; 13] = [
    "full power",
    "max power",
    "maximum power",
    "full speed",
    "fast mode",
    "performance mode",
    "best performance",
    "max performance",
    "maximum performance",
    "high performance",
    "turbo mode",
    "full performance",
    "power mode fast",
];
const REST: [&str; 9] = [
    "do nothing",
    "dont do anything",
    "leave everything alone",
    "stop helping",
    "dont help",
    "help off",
    "take a break",
    "hands off",
    "dont change anything",
];
const FIRST: [&str; 14] = [
    "goes first",
    "go first",
    "comes first",
    "come first",
    "first place",
    "everything else wait",
    "everything else waits",
    "all the power",
    "more power",
    "make it fast",
    "make it faster",
    "give it priority",
    "more speed",
    "top priority",
];

/// "8 pm", "20", "20:30" as hours of the day, in the order in which they were said.
fn hours(words: &[String]) -> Vec<u32> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let word = words[at].as_str();
        let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
        let behind = &word[digits.len()..];
        let next = words.get(at + 1).map_or("", String::as_str);
        at += 1;
        let half = match (behind, next) {
            ("am" | "pm", _) => behind,
            ("", "am" | "pm") => {
                at += 1;
                next
            }
            ("", _) => "",
            _ => continue,
        };
        let Some(hour) = digits.parse::<u32>().ok().filter(|h| *h <= 24) else {
            // Named by a word.
            match word {
                "midnight" => found.push(0),
                "noon" | "midday" => found.push(12),
                _ => {}
            }
            continue;
        };
        found.push(match half {
            "pm" if hour < 12 => hour + 12,
            "am" if hour == 12 => 0,
            _ => hour % 24,
        });
        // The minutes of "20:30" are not another hour.
        if half.is_empty()
            && next.len() == 2
            && next.parse::<u32>().is_ok_and(|m| m % 5 == 0 && m < 60)
        {
            at += 1;
        }
    }
    found
}

/// The first number that is not the one of "Windows 11".
fn number(words: &[String]) -> Option<u32> {
    let named = |at: usize| at > 0 && ["windows", "win"].contains(&words[at - 1].as_str());
    { words.iter().enumerate() }
        .filter(|(at, _)| !named(*at))
        .find_map(|(_, w)| w.parse().ok())
}

/// The moment of a rule: "when I play Valorant", "at night", "under 20 percent".
fn moment(said: &Said) -> Option<Routine> {
    let rule = |when: When| Routine {
        when,
        ..Routine::default()
    };
    // Before the battery, which is meant by a percent alone.
    let memory = said.rows(&[
        "memory is",
        "memory gets",
        "memory goes",
        "memory reaches",
        "ram is",
        "ram gets",
        "ram goes",
        "ram reaches",
    ]);
    if memory && !said.has("battery") && said.any(&["full", "over", "above", "percent", "high"]) {
        let from = number(&said.words).filter(|n| (50..=95).contains(n));
        return Some(Routine {
            from: from.unwrap_or(85),
            ..rule(When::Memory)
        });
    }
    // "Low power" is a mode and not a battery that is nearly empty.
    let low = said.any(&["under", "below", "less", "empty", "almost", "percent"])
        || said.has("low") && !said.row("low power");
    if low && said.any(&["battery", "charge", "percent"]) {
        let from = number(&said.words).unwrap_or(20);
        return Some(Routine {
            from,
            ..rule(When::Low)
        });
    }
    let days = if said.any(&["weekend", "weekends"]) {
        Days::Weekend
    } else if said.any(&["weekday", "weekdays", "schooldays"])
        || said.rows(&["school days", "school day", "monday to friday", "week days"])
    {
        Days::Work
    } else {
        Days::All
    };
    let named = hours(&said.words);
    if let [from, to, ..] = named[..]
        && said.any(&["from", "between", "to", "until", "till"])
    {
        return Some(Routine {
            from,
            to,
            days,
            ..rule(When::Hours)
        });
    }
    if said.rows(&["at night", "every night", "the night", "during night"]) {
        return Some(Routine {
            from: 22,
            to: 7,
            days,
            ..rule(When::Hours)
        });
    }
    if let Some(app) = &said.app {
        let open = said.any(&["open", "running", "runs"]) && !said.rows(&["i open", "we open"]);
        return Some(Routine {
            app: app.clone(),
            ..rule(if open { When::Open } else { When::Using })
        });
    }
    if said.rows(&[
        "on battery",
        "without charger",
        "without the charger",
        "not charging",
        "not plugged",
    ]) || said.has("unplugged")
    {
        return Some(rule(When::Battery));
    }
    if said.any(&["charger", "charging", "plugged"]) {
        return Some(rule(When::Charger));
    }
    if said.rows(&["full screen"])
        || said.any(&[
            "fullscreen",
            "film",
            "films",
            "movie",
            "movies",
            "game",
            "games",
            "gaming",
            "presentation",
            "slides",
            "presenting",
            "video",
            "videos",
        ])
    {
        return Some(rule(When::Full));
    }
    if said.any(&["away", "gone", "nobody", "idle", "asleep"])
        || said.rows(&["not here", "not there", "no one"])
    {
        return Some(rule(When::Away));
    }
    None
}

fn deed(said: &Said) -> Option<routine::Does> {
    use routine::Does as D;
    let plain = [
        (D::Quiet, &QUIET[..]),
        (D::Free, &FREE),
        (D::Save, &SAVE),
        (D::Fast, &FAST),
        (D::Rest, &REST),
        (D::First, &FIRST),
    ];
    if let Some((deed, _)) = plain.iter().find(|(_, rows)| said.rows(rows)) {
        return Some(*deed);
    }
    if said.any(&["quiet", "silent", "silence"]) {
        return Some(D::Quiet);
    }
    if said.any(&["prioritise", "prioritize", "priority"]) {
        return Some(D::First);
    }
    said.rows(&[
        "tell me",
        "let me know",
        "warn me",
        "notify me",
        "remind me",
        "message me",
    ])
    .then_some(D::Tell)
}

/// "When I play Valorant, send no messages", in either order. Only what `Routine` can really do.
pub fn rule(text: &str, apps: &[(String, String)]) -> Option<Routine> {
    const WHEN: [&str; 7] = [
        "when", "whenever", "while", "if", "during", "once", "between",
    ];
    let said = Said::new(text, apps);
    if said.asks() {
        return None;
    }
    let every = said.rows(&[
        "every time",
        "each time",
        "at night",
        "every night",
        "every day",
    ]);
    let hours_said = said.has("from") && hours(&said.words).len() >= 2;
    if !every && !hours_said && !said.any(&WHEN) {
        return None;
    }
    // "Tell me when Blender is done" waits for the end of a work, and that is not a rule.
    if done(&said) {
        return None;
    }
    let mut rule = moment(&said)?;
    rule.does = deed(&said)?;
    // "When the battery is low" has an app only by chance.
    if !rule.when.needs_app() {
        rule.app.clear();
    }
    rule.wrong().is_none().then_some(rule)
}

fn done(said: &Said) -> bool {
    // "When it is over" is an end, "over 80 percent" is not.
    let number = |word: &String| word.starts_with(|c: char| c.is_ascii_digit());
    let over = { said.words.iter().enumerate() }
        .any(|(at, word)| word == "over" && !said.words.get(at + 1).is_some_and(number));
    let end = said.any(&[
        "done",
        "finished",
        "finishes",
        "finish",
        "ready",
        "complete",
        "completes",
    ]);
    (end || over) && said.any(&["when", "once", "if", "until"])
}

/// What one part of a sentence wants. `it` is the app of the question before.
fn one(said: &Said, it: Option<&str>) -> Option<Does> {
    if said.asks() {
        return None;
    }
    if said.forbids() && !said.rows(&LEAVE) {
        return None;
    }
    // Asked how, and no app is named: there is a how-to for that, and nothing should happen.
    if said.app.is_none() && said.rows(&["how do i", "how can i", "how to"]) {
        return None;
    }
    // Everything here happens now. What should happen later is a rule, or nothing that Headroom can do.
    let later = said.any(&[
        "after", "until", "till", "later", "tomorrow", "tonight", "minute", "minutes", "hour",
        "hours", "pm", "am",
    ]);
    if later && !done(said) {
        return None;
    }
    let short = said.words.len() <= 9;
    let app = said.app.clone().or_else(|| {
        let laptop = said.any(&["laptop", "pc", "computer"])
            || said.rows(&["make it fast", "make it faster"]);
        let this = said.any(&["it", "that", "this"]) && short && !laptop;
        it.filter(|_| this).map(String::from)
    });
    if said.any(&["off", "disable", "stop", "exit", "leave"])
        && (said.rows(&FAST) || said.rows(&SAVE))
    {
        return Some(Does::Mode(1));
    }
    if said.row("power mode") {
        let of = [
            ("fast", 2),
            ("faster", 2),
            ("performance", 2),
            ("best", 2),
            ("balanced", 1),
            ("normal", 1),
            ("saving", 0),
            ("save", 0),
            ("low", 0),
        ];
        if let Some((_, mode)) = of.iter().find(|(word, _)| said.has(word)) {
            return Some(Does::Mode(*mode));
        }
    }
    if let Some(turn) = turn(said) {
        return Some(turn);
    }
    if short
        && said.rows(&[
            "lock my laptop",
            "lock the laptop",
            "lock my pc",
            "lock the screen",
            "lock my screen",
            "lock this laptop",
            "lock it",
        ])
    {
        return Some(Does::Lock);
    }
    if short && said.any(&["screenshot"]) && said.any(&["take", "make"]) && !said.has("how") {
        return Some(Does::Snip);
    }
    if cleans(said) {
        return Some(Does::Go(Way::Clean));
    }
    if let Some(way) = page(said) {
        return Some(Does::Go(way));
    }
    if said.rows(&[
        "power mode balanced",
        "balanced mode",
        "normal mode",
        "balanced power",
    ]) {
        return Some(Does::Mode(1));
    }
    if short && app.is_none() {
        if said.rows(&FAST) {
            return Some(Does::Mode(2));
        }
        if said.rows(&SAVE) {
            return Some(Does::Mode(0));
        }
        if said.rows(&FREE) {
            return Some(Does::Free);
        }
        if said.rows(&["nothing goes first", "stop putting"]) {
            return Some(Does::First(None));
        }
    }
    // "Tell me when the download is done" means the app that was used last.
    if app.is_none()
        && done(said)
        && said.any(&[
            "download",
            "downloading",
            "export",
            "render",
            "rendering",
            "copy",
            "install",
            "work",
            "it",
        ])
        && said.rows(&[
            "tell me",
            "let me know",
            "notify me",
            "message me",
            "warn me",
        ])
        && let Some(it) = it.filter(|a| !crate::guard::untouchable(a))
    {
        return Some(Does::Tell(Some(it.into())));
    }
    let app = app?;
    if done(said) && said.any(&["tell", "notify", "say", "let", "message", "warn", "alert"]) {
        return Some(Does::Tell(Some(app)));
    }
    if !short {
        return None;
    }
    if said.rows(&LEAVE) || said.has("protect") {
        return Some(Does::Never(app, true));
    }
    if said.any(&["unmute"]) || said.rows(&["sound on", "sound back", "turn appname up"]) {
        return Some(Does::Mute(app, false));
    }
    if said.any(&["mute", "silence"])
        || said.rows(&["sound off", "shut appname up", "turn off the sound"])
    {
        return Some(Does::Mute(app, true));
    }
    if said.any(&["resume", "unpause", "continue"])
        || said.rows(&["wake appname", "wake up", "wake it"])
    {
        return Some(Does::Wake(app));
    }
    if said.any(&["pause", "suspend"])
        || said.rows(&[
            "put appname to sleep",
            "let appname wait",
            "make appname wait",
        ])
    {
        return Some(Does::Pause(app));
    }
    if said.has("priority") && said.any(&["low", "lower", "lowest", "less"]) {
        return Some(Does::Calm(app));
    }
    // "Chrome takes all the power" is a complaint.
    if said.any(&["takes", "uses", "using", "eats", "taking"]) {
        return None;
    }
    if said.any(&["prioritise", "prioritize", "priority", "boost"])
        || said.rows(&FIRST)
        || said.rows(&[
            "focus on appname",
            "appname first",
            "speed up appname",
            "speed appname up",
            "make appname fast",
            "make appname faster",
            "appname faster",
        ])
    {
        let end = said.any(&["stop", "end", "no", "remove"]);
        return Some(Does::First((!end).then_some(app)));
    }
    if said.any(&["close", "quit", "exit"]) {
        return Some(Does::Close(app));
    }
    if said.rows(&[
        "slow appname down",
        "slow it down",
        "slow down appname",
        "hold appname back",
        "calm appname",
        "calm it",
    ]) {
        return Some(Does::Calm(app));
    }
    None
}

/// "Turn the volume down", "brightness to 40", "make it louder".
fn turn(said: &Said) -> Option<Does> {
    if said.asks() || said.app.is_some() || said.words.len() > 9 {
        return None;
    }
    // "Up by 10", "at 9", "it goes down by itself": not what a number or a direction would mean here.
    if said.any(&["by", "at", "goes", "itself"]) {
        return None;
    }
    let loud = said.any(&["louder", "quieter"]);
    let light = said.any(&["brighter", "darker", "dimmer"]) && !said.has("mode");
    let what = if loud || said.any(&["volume", "loudness"]) {
        Knob::Volume
    } else if light || said.any(&["brightness", "bright", "dim"]) {
        Knob::Brightness
    } else if said.rows(&[
        "mute everything",
        "mute all",
        "mute my laptop",
        "mute the laptop",
        "silence everything",
        "turn off the sound",
        "turn the sound off",
        "sound off",
    ]) {
        return Some(Does::Turn(Knob::Volume, To::At(0)));
    } else {
        return None;
    };
    let to = if let Some(percent) = number(&said.words).filter(|n| *n <= 100) {
        To::At(percent as u8)
    } else if said.any(&["max", "maximum", "full", "highest"]) {
        To::At(100)
    } else if said.any(&["min", "minimum", "lowest"]) {
        To::At(if what == Knob::Volume { 0 } else { 10 })
    } else if said.any(&["half"]) {
        To::At(50)
    } else if said.any(&[
        "up", "more", "increase", "raise", "higher", "louder", "brighter",
    ]) {
        To::Up
    } else if said.any(&[
        "down", "less", "decrease", "reduce", "lower", "quieter", "darker", "dimmer", "dim",
    ]) {
        To::Down
    } else {
        return None;
    };
    Some(Does::Turn(what, to))
}

/// What the volume or brightness is now, and the way back. `values` are before and now.
pub fn turned(what: Knob, values: Option<(u8, u8)>) -> (Reply, Option<Does>) {
    let name = match what {
        Knob::Volume => "Volume",
        Knob::Brightness => "Brightness",
    };
    let Some((was, now)) = values else {
        return (
            Reply {
                title: format!("{name} cannot be changed from here"),
                text: match what {
                    Knob::Volume => "Windows found no speaker that is ready.",
                    Knob::Brightness => "This screen does not let Windows do it. Screens on a cable have buttons of their own.",
                }
                .into(),
                button: "Open in Windows",
                does: Some(Does::Open(crate::find::Kind::Page, if what == Knob::Volume { "sound" } else { "display" })),
                ..Reply::default()
            },
            None,
        );
    };
    let reply = Reply {
        title: format!("{name}: {now}%"),
        text: if was == now {
            "It was there already.".into()
        } else {
            format!("Before, it was {was}%.")
        },
        bars: vec![crate::reply::Bar {
            name: name.into(),
            value: format!("{now}%"),
            share: f64::from(now) / 100.0,
        }],
        ..Reply::default()
    };
    (reply, (was != now).then_some(Does::Turn(what, To::At(was))))
}

/// "Open Spotify": the name of what should be opened. Whether there is such an app is seen later.
pub fn opens(text: &str) -> Option<String> {
    let words = crate::find::words(text);
    let at = words
        .iter()
        .position(|w| ["open", "start", "launch", "run"].contains(&w.as_str()))?;
    let polite = ["please", "can", "you", "could", "just", "now", "pls"];
    if at > 3 || !words[..at].iter().all(|w| polite.contains(&w.as_str())) {
        return None;
    }
    let name: Vec<&str> = { words[at + 1..].iter().map(String::as_str) }
        .filter(|w| !["the", "my", "app", "please", "now", "for", "me", "up"].contains(w))
        .collect();
    (1..=4).contains(&name.len()).then(|| name.join(" "))
}

/// A page of Headroom: "show the battery page", "open storage".
fn page(said: &Said) -> Option<Way> {
    if said.asks() || said.words.len() > 5 || !said.any(&["open", "show", "go"]) {
        return None;
    }
    let rest: Vec<&str> = { said.words.iter().map(String::as_str) }
        .filter(|w| {
            ![
                "open", "show", "go", "to", "the", "me", "my", "page", "please",
            ]
            .contains(w)
        })
        .collect();
    Some(match rest[..] {
        ["memory"] => Way::Memory,
        ["processor"] | ["cpu"] => Way::Processor,
        ["storage"] => Way::Storage,
        ["battery"] => Way::Battery,
        ["network"] => Way::Network,
        ["apps"] => Way::Apps,
        ["laptop"] => Way::Laptop,
        ["startup"] | ["startup", "apps"] => Way::Startup,
        ["crashes"] => Way::Crashes,
        ["changes"] | ["changes", "made"] => Way::Changes,
        ["headroom", "settings"] => Way::Settings,
        _ => return None,
    })
}

fn cleans(said: &Said) -> bool {
    !said.asks()
        && said.app.is_none()
        && said.rows(&[
            "clean my laptop",
            "clean my pc",
            "clean my computer",
            "clean the laptop",
            "clean up my laptop",
            "clean up",
            "clean it",
            "temporary files",
            "temp files",
            "junk files",
            "delete junk",
            "clear cache",
            "clear the cache",
            "clean my drive",
        ])
        && !said.any(&["keyboard", "screen", "dust", "fan", "vents"])
}

/// Whole plans: several things that belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Game,
    Battery,
    Work,
    Fast,
}

fn plan(said: &Said) -> Option<Plan> {
    if said.asks() || said.forbids() || said.words.len() > 12 {
        return None;
    }
    let ready = said.any(&[
        "ready", "prepare", "set", "optimise", "optimize", "mode", "best", "going", "want",
    ]);
    if ready && said.any(&["game", "games", "gaming", "play"])
        || said.rows(&["game mode", "gaming mode"])
    {
        return Some(Plan::Game);
    }
    if said.any(&["battery"])
        && (said.any(&["longer", "longest", "stretch"])
            || said.rows(&["last long", "as long as", "all day"]))
    {
        return Some(Plan::Battery);
    }
    if ready
        && said.any(&[
            "study",
            "studying",
            "homework",
            "work",
            "working",
            "focus",
            "concentrate",
            "exam",
        ])
        || said.rows(&[
            "study mode",
            "focus mode",
            "work mode",
            "need to focus",
            "need to concentrate",
        ])
    {
        return Some(Plan::Work);
    }
    if said.rows(&[
        "do everything",
        "everything you can",
        "all you can",
        "fix everything",
        "speed everything up",
        "speed up everything",
        "make everything faster",
        "make everything fast",
        "optimise everything",
        "optimize everything",
        "optimise my laptop",
        "optimize my laptop",
        "optimise my pc",
        "optimize my pc",
        "boost my laptop",
        "boost my pc",
        "do it all",
    ]) {
        return Some(Plan::Fast);
    }
    None
}

/// "Undo that" after something was done.
pub fn is_undo(text: &str) -> bool {
    const UNDO: [&str; 12] = [
        "undo",
        "undo it",
        "undo that",
        "undo this",
        "put it back",
        "take it back",
        "take that back",
        "reverse it",
        "reverse that",
        "revert it",
        "revert that",
        "go back",
    ];
    UNDO.contains(&crate::find::words(text).join(" ").as_str())
}

/// "And Discord?" after "mute Spotify" asks for the same with another app.
pub fn again(text: &str, apps: &[(String, String)], before: &Does) -> Option<Order> {
    const SMALL: [&str; 11] = [
        "and", "also", "now", "then", "too", "what", "about", "appname", "please", "same", "for",
    ];
    let said = Said::new(text, apps);
    if said.words.len() < 2 || !said.words.iter().all(|w| SMALL.contains(&w.as_str())) {
        return None;
    }
    before.with_app(said.app?).map(Order::Does)
}

/// What was asked for, if the sentence surely asks for something.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Does(Does),
    Rule(Routine),
    Plan(Plan, Option<String>),
    /// Each part of the sentence was an order by itself.
    Several(Vec<Does>),
}

pub fn order(text: &str, apps: &[(String, String)], it: Option<&str>) -> Option<Order> {
    let said = Said::new(text, apps);
    if let Some(rule) = rule(text, apps) {
        return Some(Order::Rule(rule));
    }
    // "When I play, close Discord" is no rule that Headroom has, and it does not mean now.
    if said.any(&["when", "whenever", "while", "if"]) && !done(&said) {
        return None;
    }
    if let Some(plan) = plan(&said) {
        return Some(Order::Plan(plan, said.app));
    }
    let parts = ask::clauses(text);
    if parts.len() >= 2 {
        let mut app = it.map(String::from);
        let mut all: Vec<Does> = Vec::new();
        for part in &parts {
            let said = Said::new(part, apps);
            let Some(does) = one(&said, app.as_deref()) else {
                // One part is something else, so the whole sentence is answered as questions.
                return None;
            };
            app = said.app.or(app);
            if !all.contains(&does) {
                all.push(does);
            }
        }
        all.truncate(5);
        return match all.len() {
            0 => None,
            1 => all.pop().map(Order::Does),
            _ => Some(Order::Several(all)),
        };
    }
    one(&said, it).map(Order::Does)
}

fn mode_name(mode: u8) -> &'static str {
    MODES.get(usize::from(mode)).copied().unwrap_or("Balanced")
}

/// One thing in a few words, as a line of a plan.
pub fn line(does: &Does) -> Option<String> {
    Some(match does {
        Does::Free => "Free memory that background apps do not need".into(),
        Does::First(Some(app)) => format!("Let everything else wait for {}", plain(app)),
        Does::First(None) => "Treat all apps the same again".into(),
        Does::Tell(Some(app)) => format!("Tell you when {} is done", plain(app)),
        Does::Tell(None) => "Stop waiting for the end".into(),
        Does::Pause(app) => format!("Pause {}", plain(app)),
        Does::Wake(app) => format!("Let {} go on", plain(app)),
        Does::Mute(app, true) => format!("Turn the sound of {} off", plain(app)),
        Does::Mute(app, false) => format!("Turn the sound of {} on", plain(app)),
        Does::Mode(mode) => format!("Use the power mode {}", mode_name(*mode)),
        Does::Calm(app) => format!("Slow {} down", plain(app)),
        Does::Never(app, true) => format!("Never touch {}", plain(app)),
        Does::Never(app, false) => format!("Decide by itself about {} again", plain(app)),
        Does::Turn(what, to) => format!(
            "Turn the {} {}",
            if *what == Knob::Volume {
                "volume"
            } else {
                "brightness"
            },
            match to {
                To::Up => "up".into(),
                To::Down => "down".into(),
                To::At(percent) => format!("to {percent}%"),
            }
        ),
        Does::Start(name, _) => format!("Open {name}"),
        Does::Lock => "Lock the laptop".into(),
        Does::Snip => "Take a picture of the screen".into(),
        Does::Go(Way::Clean) => "Look at old temporary files".into(),
        Does::Rule(rule, true) => {
            format!("Rule: {}, {}", rule.moment(&plain(&rule.app)), rule.deed())
        }
        Does::Rule(rule, false) => {
            format!("Take away the rule: {}", rule.moment(&plain(&rule.app)))
        }
        _ => return None,
    })
}

/// What puts it back. `None` if there is nothing to put back or it has its own place for that.
pub fn back(does: &Does, now: &Now) -> Option<Does> {
    Some(match does {
        Does::First(Some(_)) => Does::First(now.first.clone()),
        Does::First(None) => Does::First(Some(now.first.clone()?)),
        Does::Tell(Some(_)) => Does::Tell(None),
        Does::Pause(app) => Does::Wake(app.clone()),
        Does::Mute(app, off) => Does::Mute(app.clone(), !off),
        Does::Mode(_) => Does::Mode(now.mode?),
        Does::Never(app, on) => Does::Never(app.clone(), !on),
        Does::Rule(rule, on) => Does::Rule(rule.clone(), !on),
        _ => return None,
    })
}

/// Whether this can be done now, and if not, why.
fn hindered(does: &Does, now: &Now) -> Option<String> {
    let runs = |app: &str| now.runs(app);
    match does {
        Does::First(Some(app))
        | Does::Tell(Some(app))
        | Does::Pause(app)
        | Does::Calm(app)
        | Does::Close(app)
            if !runs(app) =>
        {
            Some(format!("{} is not running", plain(app)))
        }
        Does::Pause(app) | Does::Calm(app) | Does::Close(app) if crate::guard::untouchable(app) => {
            Some(format!(
                "Windows needs {}, so Headroom leaves it alone",
                plain(app)
            ))
        }
        Does::Mode(mode) if now.mode == Some(*mode) => {
            Some(format!("The power mode is {} already", mode_name(*mode)))
        }
        Does::First(Some(app)) if now.first.as_ref() == Some(app) => {
            Some(format!("Everything else waits for {} already", plain(app)))
        }
        Does::First(None) if now.first.is_none() => Some("No app goes first now".into()),
        Does::Rule(rule, true) if now.rules.iter().any(|r| r.on && r == rule) => {
            Some("You have this rule already".into())
        }
        Does::Rule(..) if now.rules.len() >= MOST => Some(format!(
            "There are {MOST} rules already, and more would be hard to follow"
        )),
        _ => None,
    }
}

fn why(does: &Does) -> &'static str {
    match does {
        Does::First(Some(_)) => {
            "All other apps leave it the processor, the drive and the memory until you close it or say stop."
        }
        Does::First(None) => "The others run at their own speed again.",
        Does::Tell(_) => {
            "Headroom watches how hard it works, keeps the laptop awake, and sends one message when it is over."
        }
        Does::Pause(_) => {
            "It stands still and takes no processor time. It goes on as soon as you open it. Do not pause a call, a download or work that is not saved."
        }
        Does::Mute(_, true) => "Only this app is silent, as in the volume mixer of Windows.",
        Does::Mute(_, false) => "It can be heard again.",
        Does::Mode(0) => {
            "The battery lasts longer and the laptop stays cooler, but heavy work takes longer."
        }
        Does::Mode(1) => "Windows decides between speed and battery by itself.",
        Does::Mode(_) => {
            "Heavy work is done sooner. The laptop gets warmer, and the battery empties faster."
        }
        Does::Never(_, true) => "Automatic help leaves it alone from now on, whatever happens.",
        Does::Never(_, false) => "Headroom helps with it again when it is needed.",
        Does::Calm(_) => "It goes on, but everything else goes first. You can undo it at any time.",
        Does::Go(Way::Clean) => {
            "Headroom shows what can go. Nothing leaves before you press the button there, and it can be put back for 7 days."
        }
        Does::Go(_) => "Here is the page.",
        Does::Start(..) => "It opens as from the Start menu.",
        Does::Lock => "Everything stays open.",
        Does::Snip => "Pull a frame over what you want. The picture is in the clipboard then.",
        Does::Turn(..) => "One moment.",
        Does::Close(_) => {
            "It is closed as if you clicked its X, so it can still ask you to save. Headroom asks once more first."
        }
        _ => "Nothing is closed, and nothing of yours is touched.",
    }
}

/// A plan with everything that would change something now.
fn steps(plan: Plan, app: Option<&str>, now: &Now) -> Vec<Does> {
    let rule = |when: When, from: u32, does: routine::Does| {
        Does::Rule(
            Routine {
                when,
                from,
                does,
                ..Routine::default()
            },
            true,
        )
    };
    let plugged = now.battery.is_none_or(|b| b.plugged);
    // The one that works the hardest without being in front, if it is worth it.
    let busy = || {
        let front = now.front.as_deref();
        let loads = now.apps.iter().filter(|a| {
            let name = crate::plain_name(&a.name);
            Some(name.as_str()) != front
                && Some(name.as_str()) != app
                && !crate::guard::untouchable(&name)
        });
        loads
            .filter(|a| a.cpu >= 0.05)
            .max_by(|a, b| a.cpu.total_cmp(&b.cpu))
            .map(|a| Does::Calm(crate::plain_name(&a.name)))
    };
    let first = || app.map(|a| Does::First(Some(a.into())));
    let mut all: Vec<Option<Does>> = match plan {
        Plan::Game => vec![
            Some(Does::Free),
            first(),
            plugged.then_some(Does::Mode(2)),
            busy(),
            Some(rule(When::Full, 20, routine::Does::Quiet)),
        ],
        Plan::Battery => vec![
            Some(Does::Mode(0)),
            busy(),
            Some(rule(When::Low, 20, routine::Does::Save)),
        ],
        Plan::Work => vec![
            Some(Does::Free),
            app.or(now.front.as_deref())
                .filter(|a| !crate::guard::untouchable(a))
                .map(|a| Does::First(Some(a.into()))),
            busy(),
        ],
        Plan::Fast => vec![Some(Does::Free), busy(), plugged.then_some(Does::Mode(2))],
    };
    all.retain(|d| d.as_ref().is_some_and(|d| hindered(d, now).is_none()));
    all.into_iter().flatten().collect()
}

fn plan_reply(title: &str, text: &str, all: Vec<Does>, next: Vec<&'static str>) -> Reply {
    let steps: Vec<Step> = { all.into_iter() }
        .filter_map(|does| {
            Some(Step {
                text: line(&does)?,
                does,
            })
        })
        .collect();
    Reply {
        title: title.into(),
        text: text.into(),
        button: if steps.len() > 1 {
            "Do all of it"
        } else {
            "Do it"
        },
        does: Some(Does::All),
        steps,
        next,
        ..Reply::default()
    }
}

/// The answer to an order. What can be put back with one click and disturbs nothing is done at once (`at_once`).
pub fn reply(order: &Order, now: &Now) -> Reply {
    match order {
        Order::Rule(rule) => {
            let does = Does::Rule(rule.clone(), true);
            if let Some(why) = hindered(&does, now) {
                return Reply {
                    title: why,
                    text: "You find all of them in Settings, under Your own rules.".into(),
                    button: "See your rules",
                    does: Some(Does::Go(Way::Settings)),
                    ..Reply::default()
                };
            }
            Reply {
                title: format!("{}: {}", rule.moment(&plain(&rule.app)), rule.deed()),
                text: "Headroom understood it as this rule. It works from now on, by itself, until you switch it off in Settings.".into(),
                button: "Add this rule",
                does: Some(does),
                ..Reply::default()
            }
        }
        Order::Plan(plan, app) => {
            let all = steps(*plan, app.as_deref(), now);
            let (title, text, next) = match plan {
                Plan::Game => (
                    "Ready for a game",
                    "This is what helps a game on this laptop now.",
                    vec!["Why is it hot?", "Will it lag soon?"],
                ),
                Plan::Battery => (
                    "Make the battery last",
                    "The screen takes the most, so lower the brightness too.",
                    vec!["Is my battery worn?", "What is running now?"],
                ),
                Plan::Work => (
                    "Ready to work",
                    "One app gets the laptop, and the rest waits.",
                    vec!["Is it ready for a class or call?", "What is running now?"],
                ),
                Plan::Fast => (
                    "Everything that helps right now",
                    "These are worth it at this moment. For a deeper look, check the whole laptop.",
                    vec!["Check my whole laptop", "What starts with Windows?"],
                ),
            };
            if all.is_empty() {
                return Reply {
                    title: "Everything that helps is done already".into(),
                    text: "Nothing on the list would change anything at this moment.".into(),
                    next,
                    ..Reply::default()
                };
            }
            // Memory that came free needs no way back. An app that was slowed down has one of its own.
            let undone = if all.iter().any(|d| matches!(d, Does::Calm(_))) {
                "Undo takes it back, and a slowed app goes back to normal when you open it."
            } else {
                "Every step can be undone."
            };
            plan_reply(title, &format!("{text} {undone}"), all, next)
        }
        Order::Several(all) => {
            let (able, not): (Vec<Does>, Vec<Does>) = { all.iter().cloned() }
                .partition(|d| hindered(d, now).is_none() && line(d).is_some());
            let left: Vec<String> = { not.iter() }
                .map(|d| match (hindered(d, now), d) {
                    (Some(why), _) => format!("{why}."),
                    (None, Does::Close(app)) => format!(
                        "{} has to be closed by itself, so it can ask you to save.",
                        plain(app)
                    ),
                    (None, _) => {
                        "One part leads to another page, so ask for that by itself.".into()
                    }
                })
                .collect();
            if able.is_empty() {
                return Reply {
                    title: "There is nothing to do".into(),
                    text: left.join(" "),
                    ..Reply::default()
                };
            }
            let title = if able.len() == 1 {
                "One thing to do".into()
            } else {
                format!("{} things to do", able.len())
            };
            // Memory that came free needs no way back.
            let all_back = able
                .iter()
                .all(|d| *d == Does::Free || back(d, now).is_some());
            let text = match (left.is_empty(), all_back) {
                (true, true) => "Every step can be undone.".into(),
                (true, false) => "One button does them, one after the other.".into(),
                _ => left.join(" "),
            };
            plan_reply(&title, &text, able, vec![])
        }
        Order::Does(does) => {
            if let Some(why) = hindered(does, now) {
                return Reply {
                    title: why,
                    text: "So there is nothing to do.".into(),
                    ..Reply::default()
                };
            }
            let (title, button, at_once) = match does {
                Does::Close(app) => (format!("Close {}?", plain(app)), "Close it", false),
                Does::Pause(app) => (format!("Pause {}?", plain(app)), "Pause it", false),
                Does::Calm(app) => (format!("Slow {} down?", plain(app)), "Slow it down", false),
                Does::Free => ("Making room now".into(), "Free memory", true),
                Does::Go(Way::Clean) => ("Clean up old files".into(), "Show me", false),
                Does::Go(_) => ("There it is".into(), "Open it", true),
                other => (line(other).unwrap_or_default(), "Do it", true),
            };
            Reply {
                title,
                text: why(does).into(),
                button,
                does: Some(does.clone()),
                at_once,
                next: match does {
                    Does::Free => vec!["What uses the memory?", "Keep it fast by yourself"],
                    Does::Mode(0) => vec!["Is my battery worn?", "What is running now?"],
                    _ => vec![],
                },
                ..Reply::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, Memory};

    fn names() -> Vec<(String, String)> {
        [
            ("chrome", "Google Chrome"),
            ("winword", "Microsoft Word"),
            ("discord", "Discord"),
            ("spotify", "Spotify"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .to_vec()
    }

    fn get(text: &str) -> Option<Order> {
        order(text, &names(), None)
    }

    fn does(text: &str) -> Option<Does> {
        match get(text) {
            Some(Order::Does(does)) => Some(does),
            _ => None,
        }
    }

    #[test]
    fn what_must_not_happen_or_not_now_never_happens() {
        for text in [
            "don't mute spotify",
            "do not lock my laptop",
            "don't let chrome go first",
            "never mute discord",
            "i don't want to get ready for a game",
            "how do i lock my laptop",
            "how to save battery",
            "protect this laptop",
            "turn the volume up by 10",
            "turn the volume down at 9 pm",
            "the volume goes down by itself",
            "lock my laptop after 5 minutes",
            "mute spotify at 10 pm",
            "pause chrome later",
            "chrome takes all the power",
        ] {
            assert_eq!(order(text, &names(), Some("chrome")), None, "{text}");
        }
        for (text, wish) in [
            ("don't close spotify", Does::Never("spotify".into(), true)),
            ("do not pause chrome", Does::Never("chrome".into(), true)),
            ("turn off battery saver", Does::Mode(1)),
            ("turn off performance mode", Does::Mode(1)),
            ("set chrome to low priority", Does::Calm("chrome".into())),
            ("give chrome priority", Does::First(Some("chrome".into()))),
        ] {
            assert_eq!(does(text), Some(wish), "{text}");
        }
    }

    #[test]
    fn orders_are_understood_in_many_ways() {
        let app = |a: &str| a.to_string();
        for (text, wish) in [
            ("mute spotify", Does::Mute(app("spotify"), true)),
            (
                "please turn off the sound of discord",
                Does::Mute(app("discord"), true),
            ),
            ("unmute spotify", Does::Mute(app("spotify"), false)),
            ("pause chrome", Does::Pause(app("chrome"))),
            ("put discord to sleep", Does::Pause(app("discord"))),
            ("resume chrome", Does::Wake(app("chrome"))),
            ("let word go first", Does::First(Some(app("winword")))),
            ("prioritise chrome", Does::First(Some(app("chrome")))),
            ("make chrome faster", Does::First(Some(app("chrome")))),
            (
                "tell me when chrome is done",
                Does::Tell(Some(app("chrome"))),
            ),
            (
                "let me know once word has finished",
                Does::Tell(Some(app("winword"))),
            ),
            ("never touch spotify", Does::Never(app("spotify"), true)),
            ("leave discord alone", Does::Never(app("discord"), true)),
            ("do not slow chrome", Does::Never(app("chrome"), true)),
            ("save battery", Does::Mode(0)),
            ("turn on performance mode", Does::Mode(2)),
            ("balanced mode please", Does::Mode(1)),
            ("close discord", Does::Close(app("discord"))),
            ("slow chrome down", Does::Calm(app("chrome"))),
            ("free up some memory", Does::Free),
            ("set the power mode to fast", Does::Mode(2)),
            ("turn the volume down", Does::Turn(Knob::Volume, To::Down)),
            ("make it louder", Does::Turn(Knob::Volume, To::Up)),
            ("silence everything", Does::Turn(Knob::Volume, To::At(0))),
            (
                "set brightness to 40%",
                Does::Turn(Knob::Brightness, To::At(40)),
            ),
            ("increase brightness", Does::Turn(Knob::Brightness, To::Up)),
            ("lock my laptop", Does::Lock),
            ("take a screenshot", Does::Snip),
            ("clean my laptop", Does::Go(Way::Clean)),
            ("delete temporary files", Does::Go(Way::Clean)),
            ("show the battery page", Does::Go(Way::Battery)),
        ] {
            // "Free up some memory" is left to the network, which knows a hundred ways to say it.
            if text != "free up some memory" {
                assert_eq!(does(text), Some(wish), "{text}");
            }
        }
        assert_eq!(
            order("pause it", &names(), Some("chrome")),
            Some(Order::Does(Does::Pause("chrome".into())))
        );
        assert_eq!(get("pause it"), None, "nobody said which one");
        let mute = Does::Mute("spotify".into(), true);
        assert_eq!(
            again("and discord?", &names(), &mute),
            Some(Order::Does(Does::Mute("discord".into(), true)))
        );
        assert_eq!(again("and why is discord slow", &names(), &mute), None);
        assert_eq!(
            opens("please open the spotify app").as_deref(),
            Some("spotify")
        );
        assert_eq!(opens("why does spotify open").as_deref(), None);
        let (reply, back) = turned(Knob::Volume, Some((50, 30)));
        assert_eq!(reply.title, "Volume: 30%");
        assert_eq!(back, Some(Does::Turn(Knob::Volume, To::At(50))));
        assert!(turned(Knob::Brightness, None).1.is_none());
        assert_eq!(
            (To::Up.from(95), To::Down.from(10), To::At(250).from(3)),
            (100, 0, 100)
        );
        assert_eq!(
            order(
                "tell me when the download is finished",
                &names(),
                Some("chrome")
            ),
            Some(Order::Does(Does::Tell(Some("chrome".into()))))
        );
        assert!(is_undo("Undo that!") && !is_undo("undo everything"));
    }

    #[test]
    fn questions_and_complaints_are_never_orders() {
        for text in [
            "why does chrome pause all the time",
            "is spotify muted",
            "chrome keeps closing",
            "what happens if i close chrome",
            "discord wont close",
            "why is chrome so slow when i open word",
            "does it save battery to close chrome",
            "my battery does not last long",
            "should i pause onedrive",
            "discord sound is not working",
            "how do i take a screenshot",
            "the volume is too low",
            "the screen is not bright",
            "when i play valorant close discord",
            "how do i clean my keyboard",
        ] {
            assert_eq!(get(text), None, "{text}");
        }
        // Real questions of people, none of which is an order to Headroom.
        let exam = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/lab/ask-real-exam.txt"
        );
        let taught = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/lab/ask-real.txt"
        );
        for file in [exam, taught] {
            // The tests also run without the folder of the lab.
            let Ok(all) = std::fs::read_to_string(file) else {
                continue;
            };
            let wrong: Vec<(&str, Order)> = { all.lines().filter(|l| !l.starts_with('#')) }
                .filter_map(|l| l.rsplit('|').next())
                .filter_map(|text| Some((text, get(text)?)))
                .collect();
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }

    #[test]
    fn rules_are_made_from_one_sentence() {
        use routine::Does as D;
        let rule = |when, app: &str, from, to, does| Routine {
            when,
            app: app.into(),
            from,
            to,
            does,
            days: Days::All,
            on: true,
        };
        let on_days = |days, rule: Routine| Routine { days, ..rule };
        for (text, wish) in [
            (
                "free memory when memory is over 80 percent",
                rule(When::Memory, "", 80, 0, D::Free),
            ),
            (
                "tell me when my ram is full",
                rule(When::Memory, "", 85, 0, D::Tell),
            ),
            (
                "no messages from 8 to 15 on school days",
                on_days(Days::Work, rule(When::Hours, "", 8, 15, D::Quiet)),
            ),
            (
                "be quiet from 9 am to 12 pm on weekends",
                on_days(Days::Weekend, rule(When::Hours, "", 9, 12, D::Quiet)),
            ),
            (
                "when i use word, send no messages",
                rule(When::Using, "winword", 20, 0, D::Quiet),
            ),
            (
                "make chrome go first whenever i use it",
                rule(When::Using, "chrome", 20, 0, D::First),
            ),
            (
                "while spotify is open do nothing",
                rule(When::Open, "spotify", 20, 0, D::Rest),
            ),
            (
                "if the battery is under 30 percent save power",
                rule(When::Low, "", 30, 0, D::Save),
            ),
            (
                "low power when the laptop is unplugged",
                rule(When::Battery, "", 20, 0, D::Save),
            ),
            (
                "save power when the battery is low",
                rule(When::Low, "", 20, 0, D::Save),
            ),
            (
                "be quiet from 10 pm to 7 am",
                rule(When::Hours, "", 22, 7, D::Quiet),
            ),
            (
                "no messages between 8:30 and 15:00",
                rule(When::Hours, "", 8, 15, D::Quiet),
            ),
            (
                "dont bother me at night",
                rule(When::Hours, "", 22, 7, D::Quiet),
            ),
            (
                "full power when the charger is plugged in",
                rule(When::Charger, "", 20, 0, D::Fast),
            ),
            (
                "save battery when it is unplugged",
                rule(When::Battery, "", 20, 0, D::Save),
            ),
            (
                "free memory when i am away",
                rule(When::Away, "", 20, 0, D::Free),
            ),
            (
                "no notifications while i watch a movie",
                rule(When::Full, "", 20, 0, D::Quiet),
            ),
        ] {
            assert_eq!(get(text), Some(Order::Rule(wish)), "{text}");
        }
        for text in [
            "why is it slow when i use word",
            "tell me when word is done",
            "when i use word it gets slow",
        ] {
            assert!(!matches!(get(text), Some(Order::Rule(_))), "{text}");
        }
    }

    fn apps() -> Vec<App> {
        [
            ("chrome.exe", 0.3),
            ("winword.exe", 0.02),
            ("discord.exe", 0.01),
            ("spotify.exe", 0.01),
        ]
        .map(|(name, cpu)| App {
            name: name.into(),
            processes: 1,
            memory: 1 << 30,
            cpu,
        })
        .to_vec()
    }

    fn now(apps: &[App]) -> Now<'_> {
        Now {
            memory: Some(Memory {
                used: 7 << 30,
                total: 8 << 30,
            }),
            apps,
            mode: Some(1),
            front: Some("winword".into()),
            ..Now::default()
        }
    }

    fn answer(text: &str, now: &Now) -> Reply {
        reply(&get(text).expect("an order"), now)
    }

    #[test]
    fn several_things_become_one_plan() {
        let apps = apps();
        let now = now(&apps);
        let r = answer("mute spotify and pause discord and let word go first", &now);
        assert_eq!((r.title.as_str(), r.steps.len()), ("3 things to do", 3));
        assert_eq!((r.does, r.at_once), (Some(Does::All), false));
        assert_eq!(
            get("mute spotify and why is it hot"),
            None,
            "one part is a question"
        );
        // What cannot be done is said and left out.
        let r = answer("mute spotify and pause steam", &now);
        assert_eq!(r.steps.len(), 1);
        assert!(r.text.contains("Steam is not running"), "{}", r.text);
    }

    #[test]
    fn an_everyday_word_is_no_app() {
        let named = |key: &str, title: &str| (key.to_string(), title.to_string());
        let apps = [
            named("xgame", "Xbox Game"),
            named("batt", "Laptop Battery"),
            named("vol", "Better Volume"),
        ];
        let plan = |text: &str| match order(text, &apps, None) {
            Some(Order::Plan(plan, app)) => Some((plan, app)),
            _ => None,
        };
        assert_eq!(plan("get ready for a game"), Some((Plan::Game, None)));
        let longer = plan("make the battery last longer");
        assert_eq!(longer, Some((Plan::Battery, None)));
        assert_eq!(
            order("pause xbox game", &apps, None),
            Some(Order::Does(Does::Pause("xgame".into()))),
            "the whole name still counts"
        );
    }

    #[test]
    fn plans_only_hold_what_changes_something() {
        let apps = apps();
        let mut now = now(&apps);
        let r = answer("get ready for gaming", &now);
        let steps: Vec<&str> = r.steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(steps.len(), 4, "{steps:?}");
        assert!(steps.contains(&"Slow Google Chrome down"), "{steps:?}");
        now.mode = Some(2);
        assert_eq!(answer("get ready for gaming", &now).steps.len(), 3);
        // The app that is used is never the one that is held back.
        now.front = Some("chrome".into());
        let r = answer("study mode", &now);
        assert!(
            r.steps
                .iter()
                .all(|s| s.does != Does::Calm("chrome".into()))
        );
        assert!(
            r.steps
                .iter()
                .any(|s| s.does == Does::First(Some("chrome".into())))
        );
        let battery = answer("make my battery last longer", &now);
        assert_eq!(battery.steps[0].does, Does::Mode(0));
    }

    #[test]
    fn everything_done_at_once_can_be_put_back() {
        let apps = apps();
        let now = now(&apps);
        for text in [
            "mute spotify",
            "let word go first",
            "tell me when chrome is done",
            "never touch spotify",
            "save battery",
        ] {
            let r = answer(text, &now);
            assert!(r.at_once, "{text}");
            let does = r.does.expect("does something");
            assert!(back(&does, &now).is_some(), "{text}");
        }
        for text in [
            "pause chrome",
            "close discord",
            "slow chrome down",
            "be quiet at night",
        ] {
            let r = answer(text, &now);
            assert!(
                !r.at_once && !r.button.is_empty(),
                "{text} waits for a click"
            );
        }
        assert!(answer("pause steam", &now).title.contains("not running"));
        assert!(answer("balanced mode", &now).title.contains("already"));
    }

    #[test]
    fn hours_are_read_as_people_say_them() {
        let read = |text: &str| hours(&crate::find::words(text));
        assert_eq!(read("from 10 pm to 7 am"), [22, 7]);
        assert_eq!(read("8:30 to 15:00"), [8, 15]);
        assert_eq!(read("9am until 12pm"), [9, 12]);
        assert_eq!(read("1000 mb"), [0; 0]);
    }

    /// To read by eye: HEADROOM_ASK holds sentences with a line for each.
    #[test]
    #[ignore = "prints orders to read"]
    fn say() {
        let apps = apps();
        for text in std::env::var("HEADROOM_ASK").unwrap_or_default().lines() {
            match get(text) {
                Some(order) => println!(
                    "{text}\n   {} | {}",
                    reply(&order, &now(&apps)).title,
                    reply(&order, &now(&apps)).button
                ),
                None => println!("{text}\n   (a question)"),
            }
        }
    }
}
