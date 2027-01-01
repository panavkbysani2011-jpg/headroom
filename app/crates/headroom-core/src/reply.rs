//! Puts the answer to a question together from the readings of this laptop. Fixed sentences with measured numbers: if
//! something was not read, the answer says so. Nothing is done from here. A button does it, or the person says yes.

use crate::{
    App, Memory,
    ask::{Meant, Understood},
    begin::Way,
    cases::Case,
    checkup::Battery,
    diagnose::plain,
    duration_text,
    find::{Kind, Thing},
    plain_name,
    routine::Routine,
    size_text,
    story::{Event, What},
    today::Did,
};

const DAY: u64 = 86_400;
const GIB: u64 = 1 << 30;

/// What a button under an answer does. All of it exists elsewhere in the app too.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Go(Way),
    /// Asks background apps for memory. Harmless, so it is done at once if somebody asks for it.
    Free,
    /// The page of one app, where it can also be closed.
    App(String),
    Calm(String),
    /// The check that belongs to this problem.
    Check(&'static str),
    /// The first steps for this problem.
    Steps(&'static str),
    /// The list of Windows settings, already searched.
    Setting(String),
    /// "Is everything ready for a class?" and "Can I close it?"
    Ready,
    Leave,
    /// Something that was found by its meaning.
    Open(Kind, &'static str),
    /// One of the Windows switches, by its title, on or off. It can be undone like on its own page.
    Flip(&'static str, bool),
    Help(bool),
    /// The hour in which this moment lies, in seconds since 1970.
    Past(u64),
    Again,
    Data,
    /// Everything else waits for this app, or for none any more.
    First(Option<String>),
    /// One message when the work of this app is over, or not any more.
    Tell(Option<String>),
    Pause(String),
    Wake(String),
    /// The sound of one app, off if true.
    Mute(String, bool),
    /// The power mode, by its number in `order::MODES`.
    Mode(u8),
    /// Automatic help leaves this app alone, or decides by itself again.
    Never(String, bool),
    /// A rule of the person is added, or taken away.
    Rule(Routine, bool),
    /// Asks the app to close, after one more question.
    Close(String),
    /// The volume or the brightness of the laptop.
    Turn(Knob, To),
    /// Opens an app of the Start menu: its name and its address there.
    Start(String, String),
    /// Nobody gets in without the password. Everything stays open.
    Lock,
    /// The tool of Windows that takes a picture of the screen.
    Snip,
    /// Everything in `steps`.
    All,
    /// Reads one of the lists of Windows now and answers with it, by its id in `explore`.
    Read(&'static str),
}

impl Does {
    /// The app that it is about.
    pub fn app(&self) -> Option<&str> {
        match self {
            Does::App(app)
            | Does::Calm(app)
            | Does::Pause(app)
            | Does::Wake(app)
            | Does::Close(app)
            | Does::Mute(app, _)
            | Does::Never(app, _)
            | Does::First(Some(app))
            | Does::Tell(Some(app)) => Some(app),
            _ => None,
        }
    }

    /// The same with another app.
    pub fn with_app(&self, app: String) -> Option<Does> {
        Some(match self {
            Does::Calm(_) => Does::Calm(app),
            Does::Pause(_) => Does::Pause(app),
            Does::Wake(_) => Does::Wake(app),
            Does::Close(_) => Does::Close(app),
            Does::Mute(_, off) => Does::Mute(app, *off),
            Does::Never(_, on) => Does::Never(app, *on),
            Does::First(_) => Does::First(Some(app)),
            Does::Tell(_) => Does::Tell(Some(app)),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Volume,
    Brightness,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Up,
    Down,
    /// Percent.
    At(u8),
}

impl To {
    /// The new value from the one before, both in percent.
    pub fn from(self, was: u8) -> u8 {
        const STEP: u8 = 20;
        match self {
            To::Up => was.saturating_add(STEP).min(100),
            To::Down => was.saturating_sub(STEP),
            To::At(percent) => percent.min(100),
        }
    }
}

/// One line of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub text: String,
    pub does: Does,
}

/// One line with a bar, such as an app and its memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub name: String,
    pub value: String,
    /// 0 to 1. Below zero there is nothing to compare, and no bar is drawn.
    pub share: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub title: String,
    pub text: String,
    pub bars: Vec<Bar>,
    pub button: &'static str,
    pub does: Option<Does>,
    /// What people ask next.
    pub next: Vec<&'static str>,
    /// Read this before anything else.
    pub urgent: bool,
    /// What will be done one after the other, if there is more than one thing.
    pub steps: Vec<Step>,
    /// It was asked for in clear words, disturbs nothing and can be put back, so nobody has to click again.
    pub at_once: bool,
}

/// What is known at this moment. Anything that was not read stays `None` or empty.
#[derive(Default)]
pub struct Now<'a> {
    /// Seconds since 1970.
    pub now: u64,
    pub memory: Option<Memory>,
    pub apps: &'a [App],
    /// The app in front, so that it is not called a background app.
    pub processor: Option<f64>,
    pub heat: Option<f64>,
    pub battery: Option<&'a Battery>,
    /// 0 to 1.
    pub wear: Option<f64>,
    pub draining: bool,
    pub space: Option<(u64, u64)>,
    /// Seconds since the last restart.
    pub uptime: Option<u64>,
    /// Names of the apps that start with Windows.
    pub startup: Vec<&'a str>,
    /// Nothing before the record of Windows was read, which is not the same as an empty record.
    pub cases: Option<&'a [Case]>,
    pub events: &'a [Event],
    /// Chance of lag in ten seconds, 0 to 1, and what speaks for it.
    pub lag: Option<(f64, String)>,
    /// At which hours it stutters, in one sentence.
    pub hours: String,
    /// Apps that will probably be opened next, and the chance.
    pub expects: Vec<(String, f64)>,
    pub today: &'a [Did],
    pub week: &'a [Did],
    pub connected: Option<bool>,
    pub helps: bool,
    /// Installed apps that were not opened for three months.
    pub unopened: Vec<String>,
    /// Things that were open before the restart.
    pub back: usize,
    /// How often the lag warnings were right here, and all of them.
    pub warned: (f64, f64),
    /// How full the memory usually is, and how long a small read takes: middle and high.
    pub usual: [Option<(f64, f64)>; 2],
    /// Corrections in this box.
    pub corrected: usize,
    /// The power mode in use, by its number in `order::MODES`.
    pub mode: Option<u8>,
    /// The app that was in front last, except Headroom.
    pub front: Option<String>,
    /// The app for which everything else waits.
    pub first: Option<String>,
    /// The person's own rules.
    pub rules: &'a [Routine],
}

/// The names of the problems on the page "Fix a problem".
fn topic(meaning: &str) -> Option<&'static str> {
    Some(match meaning {
        "sound" => "No sound",
        "microphone" => "The microphone does not work",
        "camera" => "The camera does not work",
        "bluetooth" => "Bluetooth does not connect",
        "usb" => "A USB stick or device is not found",
        "display" => "A second screen stays black",
        "printer" => "The printer does not print",
        "black" => "The screen is black or frozen, but the laptop is on",
        "open" => "An app will not open or keeps closing",
        "popups" => "Too many pop-ups",
        "virus" => "I think I have a virus",
        "scam" => "A message or caller asks for money or remote access",
        "danger" => "Swollen battery, burning smell, smoke or a spill",
        "failing" => "The drive clicks, or files vanish",
        "backup" => "My files are only on this laptop",
        "update" => "Windows Update is stuck",
        "internet" => "The internet is slow or does not work",
        _ => return None,
    })
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {more}")
    }
}

fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

impl Now<'_> {
    pub fn runs(&self, name: &str) -> bool {
        self.app(name).is_some()
    }

    fn app(&self, name: &str) -> Option<&App> {
        self.apps.iter().find(|a| plain_name(&a.name) == name)
    }

    fn total(&self) -> f64 {
        self.memory.as_ref().map_or(1, |m| m.total.max(1)) as f64
    }

    fn by_memory(&self) -> Vec<Bar> {
        let mut apps: Vec<&App> = self.apps.iter().collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
        let most = apps.first().map_or(1, |a| a.memory.max(1)) as f64;
        { apps.iter().take(5) }
            .map(|a| Bar {
                name: plain(&a.name),
                value: size_text(a.memory),
                share: a.memory as f64 / most,
            })
            .collect()
    }

    fn by_processor(&self) -> Vec<Bar> {
        let mut apps: Vec<&App> = { self.apps.iter() }.filter(|a| a.cpu >= 0.005).collect();
        apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        { apps.iter().take(5) }
            .map(|a| Bar {
                name: plain(&a.name),
                value: percent(a.cpu),
                share: a.cpu.min(1.0),
            })
            .collect()
    }

    fn since(&self, what: What, days: u64) -> usize {
        let from = self.now.saturating_sub(days * DAY);
        { self.events.iter() }
            .filter(|e| e.what == what && e.at >= from)
            .count()
    }
}

fn slow(now: &Now) -> Reply {
    let mut because = Vec::new();
    if let Some(m) = now.memory.as_ref().filter(|m| m.share() >= 0.85) {
        because.push(format!("memory is {} full", percent(m.share())));
    }
    if let Some(p) = now.processor.filter(|p| *p >= 0.8) {
        because.push(format!("the processor is {} busy", percent(p)));
    }
    if let Some(h) = now.heat.filter(|h| *h >= 85.0) {
        because.push(format!("it is {h:.0} °C hot"));
    }
    let memory = now.memory.as_ref().is_some_and(|m| m.share() >= 0.85);
    let (title, text) = if because.is_empty() {
        (
            "Nothing is short at this moment".to_string(),
            "Memory, processor and heat have room now. Slowness often comes in short bursts, so let Headroom watch for ten seconds while you use the laptop.".to_string(),
        )
    } else {
        (
            format!("Right now {}", names(&because)),
            if memory {
                "That alone makes a laptop slow. Free memory first. If it comes back, watch for ten seconds to see which app it is."
            } else {
                "Watch for ten seconds, and Headroom names the app that holds the others up."
            }
            .into(),
        )
    };
    Reply {
        title,
        text,
        bars: if memory {
            now.by_memory()
        } else {
            now.by_processor()
        },
        button: if memory {
            "Free memory"
        } else {
            "Find the cause"
        },
        does: Some(if memory {
            Does::Free
        } else {
            Does::Check("The laptop is slow or stutters")
        }),
        next: vec![
            "When does it usually lag?",
            "What starts with Windows?",
            "Check my whole laptop",
        ],
        ..Reply::default()
    }
}

fn memory(now: &Now) -> Reply {
    let Some(m) = &now.memory else {
        return unread("How full the memory is");
    };
    let used = size_text(m.used);
    let full = m.share();
    Reply {
        title: format!("{used} of {} are in use", size_text(m.total)),
        text: match full {
            f if f >= 0.9 => {
                "That is nearly full, so Windows has to move things to the drive, and that is felt."
            }
            f if f >= 0.75 => {
                "That is fairly full. It works, but one more large app can make it slow."
            }
            _ => "There is room. Memory that is in use is not wasted: apps are faster with it.",
        }
        .into(),
        bars: now.by_memory(),
        button: "Free memory",
        does: Some(Does::Free),
        next: vec!["Do I need more memory?", "What is running now?"],
        ..Reply::default()
    }
}

fn enough(now: &Now) -> Reply {
    // Only from how full the memory usually is and how slow the drive is here.
    let total = now.memory.as_ref().map_or(0, |m| m.total);
    let advice =
        crate::deep::upgrade(total, now.usual[0], now.usual[1], None).filter(|_| total > 0);
    let Some((title, text)) = advice else {
        return Reply {
            title: "Headroom has not watched long enough".into(),
            text: "It has to see for some days how full the memory gets and how fast the drive is. Then it says what would help, or that nothing would.".into(),
            button: "See this laptop",
            does: Some(Does::Go(Way::Laptop)),
            next: vec!["What is inside this laptop?", "What uses the memory?"],
            ..Reply::default()
        };
    };
    let short = { now.events.iter() }
        .filter(|e| e.what == What::Stutter && e.cause == Some(crate::smooth::Cause::Memory))
        .count();
    let more = match short {
        0 => String::new(),
        n => format!(
            " Full memory was the reason for {}.",
            many(n, "stutter", "stutters")
        ),
    };
    Reply {
        title: title.into(),
        text: text + &more + " Whether a part can be changed depends on the model of your laptop.",
        button: "See this laptop",
        does: Some(Does::Go(Way::Laptop)),
        next: vec!["What is inside this laptop?", "What uses the memory?"],
        ..Reply::default()
    }
}

/// The answer when a sentence is about something that can be opened and not about a reading: "make the text bigger".
/// `meaning` is what the sentence was taken for. Nothing if what was found is not near enough for that.
pub fn found(meaning: &str, things: &[(&'static Thing, f32)]) -> Option<Reply> {
    let least = match meaning {
        "option" => 0.42,
        // It may well be about the laptop after all.
        "none" => 0.5,
        _ => return None,
    };
    let (thing, _) = things.first().filter(|(_, near)| *near >= least)?;
    Some(Reply {
        title: thing.title.into(),
        text: thing.shows.into(),
        button: match thing.kind {
            Kind::Page => "Open in Windows",
            Kind::Switch => "Switch it on",
            Kind::Command => "See the command",
            Kind::Steps => "See the first steps",
            Kind::Detail => "Show me",
        },
        does: Some(match thing.kind {
            Kind::Switch => Does::Flip(thing.key, true),
            kind => Does::Open(kind, thing.key),
        }),
        ..Reply::default()
    })
}

fn unread(what: &str) -> Reply {
    Reply {
        title: format!("{what} is not known yet"),
        text: "Windows did not say it, or Headroom has just started. Ask again in a minute.".into(),
        ..Reply::default()
    }
}

fn one_app(now: &Now, app: Option<&str>) -> Reply {
    let Some(name) = app else {
        return Reply {
            title: "Which app do you mean?".into(),
            text: "Write its name, for example: what is Chrome doing? These are the largest now."
                .into(),
            bars: now.by_memory(),
            button: "See all apps",
            does: Some(Does::Go(Way::Apps)),
            ..Reply::default()
        };
    };
    let shown = plain(name);
    let crashes: usize = { now.cases.unwrap_or_default().iter() }
        .filter(|c| plain_name(&c.app) == name)
        .map(|c| c.crashes + c.freezes)
        .sum();
    let Some(a) = now.app(name) else {
        return Reply {
            title: format!("{shown} is not running"),
            text: "So it takes nothing now. Its page says what is known about it.".into(),
            button: "Open its page",
            does: Some(Does::App(name.into())),
            ..Reply::default()
        };
    };
    let share = a.memory as f64 / now.total();
    let heavy = share >= 0.15 || a.cpu >= 0.25;
    let mut text = match crate::deep::windows_job(name) {
        Some(job) => format!("It belongs to Windows. {job}. "),
        None => String::new(),
    };
    text += if heavy {
        "That is a lot for one app on this laptop."
    } else {
        "That is not much."
    };
    if crashes > 0 {
        text += &format!(
            " It crashed or froze {} lately.",
            many(crashes, "time", "times")
        );
    }
    if let Some(did) = now.today.iter().find(|d| d.app == name && d.front >= 60.0) {
        text += &format!(
            " You used it for {} today.",
            duration_text(did.front as u64)
        );
    }
    Reply {
        title: format!(
            "{shown} takes {} and {} of the processor",
            size_text(a.memory),
            percent(a.cpu)
        ),
        text,
        bars: vec![
            Bar {
                name: "Of all memory".into(),
                value: percent(share),
                share,
            },
            Bar {
                name: "Of the processor".into(),
                value: percent(a.cpu),
                share: a.cpu.min(1.0),
            },
        ],
        button: "Open its page",
        does: Some(Does::App(name.into())),
        next: vec!["Slow it down", "What uses the memory?"],
        ..Reply::default()
    }
}

fn of_app(now: &Now, app: Option<&str>, meaning: &str) -> Reply {
    let Some(name) = app else {
        return Reply {
            title: match meaning {
                "close" => "Which app should be closed?",
                "calm" => "Which app should be held back?",
                _ => "Which app should go?",
            }
            .into(),
            text: "Write its name, or choose it on the page with all apps.".into(),
            bars: if meaning == "remove" {
                vec![]
            } else {
                now.by_memory()
            },
            button: "See all apps",
            does: Some(Does::Go(if meaning == "remove" {
                Way::Programs
            } else {
                Way::Apps
            })),
            ..Reply::default()
        };
    };
    let shown = plain(name);
    if now.app(name).is_none() {
        return Reply {
            title: format!("{shown} is not running"),
            text: "There is nothing to do.".into(),
            ..Reply::default()
        };
    }
    if meaning == "close" {
        return Reply {
            title: format!("Close {shown}?"),
            text: "It is closed as if you clicked its X, so it can still save your work. If it hangs, you can end it on its page.".into(),
            button: "Close it",
            does: Some(Does::Close(name.into())),
            ..Reply::default()
        };
    }
    Reply {
        title: format!("Slow {shown} down?"),
        text: "It goes on, but everything else goes first, and it gives back memory it does not use. You can undo it at any time.".into(),
        button: "Slow it down",
        does: Some(Does::Calm(name.into())),
        next: vec!["What did Headroom do?"],
        ..Reply::default()
    }
}

fn battery(now: &Now) -> Reply {
    let Some(b) = now.battery else {
        return Reply {
            title: "No battery was found".into(),
            text: "Windows does not report one. If this laptop has one, it may be empty or broken."
                .into(),
            ..Reply::default()
        };
    };
    let left = b.seconds_left.filter(|_| !b.plugged);
    let title = match left {
        Some(s) => format!("{}%, about {} left", b.percent, duration_text(u64::from(s))),
        None if b.plugged && now.draining => format!(
            "{}%, and it gets emptier although it is plugged in",
            b.percent
        ),
        None if b.plugged => format!("{}%, plugged in", b.percent),
        None => format!("{}%, on battery", b.percent),
    };
    let text = if now.draining {
        "The charger gives less than the laptop needs. Use the one that came with it."
    } else if b.plugged {
        "The time left is only known without the charger. The Battery page shows what drains it and how worn it is."
    } else {
        "The screen takes the most, so lower the brightness first. Then look which apps work in the background."
    };
    Reply {
        title,
        text: text.into(),
        bars: if b.plugged {
            vec![]
        } else {
            now.by_processor()
        },
        button: "See what drains it",
        does: Some(Does::Go(Way::Battery)),
        next: vec!["Is my battery worn?", "Slow background apps down"],
        ..Reply::default()
    }
}

fn space(now: &Now, biggest: bool) -> Reply {
    let Some((free, total)) = now.space else {
        return unread("How much space is left");
    };
    let share = 1.0 - free as f64 / total.max(1) as f64;
    Reply {
        title: format!("{} free of {}", size_text(free), size_text(total)),
        text: if biggest {
            "Headroom can show every folder and file by size. Nothing is deleted without your click, and what you delete goes to the Recycle Bin."
        } else if free < 20 * GIB {
            "That is little. Windows needs room for updates and for the times when memory is full."
        } else {
            "That is enough for Windows to work well."
        }
        .into(),
        bars: vec![Bar { name: "Full".into(), value: percent(share), share }],
        button: "Show what is large",
        does: Some(Does::Go(Way::Space)),
        next: vec!["Which apps do I never use?", "Are my files saved twice?"],
        ..Reply::default()
    }
}

/// Somebody asks about an app that hangs, not about one that closed.
fn hangs(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "respond",
        "freez",
        "froze",
        "hang",
        "stuck",
        "unresponsive",
        "not answer",
    ]
    .iter()
    .any(|word| text.contains(word))
}

/// What Headroom saw itself when windows stopped answering. `None` if it saw nothing, then the record of Windows speaks.
fn frozen(now: &Now, app: Option<&str>) -> Option<Reply> {
    let silent: Vec<&Event> = { now.events.iter() }
        .filter(|e| {
            e.at >= now.now.saturating_sub(14 * DAY)
                && e.text.contains(" did not answer for ")
                && app.is_none_or(|a| plain_name(&e.apps) == a)
        })
        .collect();
    let last = silent.iter().max_by_key(|e| e.at)?;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for event in &silent {
        *counts.entry(plain(&event.apps)).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let most = counts.first().map_or(1, |(_, n)| *n) as f64;
    let who = app.map_or_else(|| "Apps".into(), plain);
    Some(Reply {
        title: format!(
            "{who} stopped answering {} in 14 days",
            many(silent.len(), "time", "times")
        ),
        text: format!("The last time: {}", last.text),
        bars: { counts.into_iter().take(5) }
            .map(|(name, n)| Bar {
                name,
                value: n.to_string(),
                share: n as f64 / most,
            })
            .collect(),
        button: "See what was overloaded",
        does: Some(Does::Go(Way::Frozen)),
        next: vec!["What uses the memory?", "Keep it fast by yourself"],
        ..Reply::default()
    })
}

fn crash(now: &Now, app: Option<&str>, past: bool) -> Reply {
    let Some(cases) = now.cases else {
        return unread("What crashed");
    };
    let from = now
        .now
        .saturating_sub(if past { 7 * DAY } else { 14 * DAY });
    let mut own: Vec<&Case> = { cases.iter() }
        .filter(|c| c.last >= from && app.is_none_or(|a| plain_name(&c.app) == a))
        .collect();
    own.sort_by_key(|c| std::cmp::Reverse(c.crashes + c.freezes));
    let Some(worst) = own.first() else {
        return Reply {
            title: match app {
                Some(a) => format!("Windows wrote down no crash of {}", plain(a)),
                None => "Nothing crashed lately".into(),
            },
            text: "Windows keeps a record of crashes, and there is none in it. If an app closes without a trace, run it once more and ask again.".into(),
            button: "See the record",
            does: Some(Does::Go(Way::Crashes)),
            ..Reply::default()
        };
    };
    let count = |c: &Case| c.crashes + c.freezes;
    let most = count(worst).max(1) as f64;
    Reply {
        title: format!(
            "{} crashed or froze {}",
            plain(&worst.app),
            many(count(worst), "time", "times")
        ),
        text: format!("{} {}", worst.answer, worst.step),
        bars: { own.iter().take(5) }
            .map(|c| Bar {
                name: plain(&c.app),
                value: count(c).to_string(),
                share: count(c) as f64 / most,
            })
            .collect(),
        button: "See why",
        does: Some(Does::Go(Way::Crashes)),
        next: vec!["Is my drive healthy?", "Check my whole laptop"],
        ..Reply::default()
    }
}

fn restart(now: &Now) -> Reply {
    let Some(up) = now.uptime else {
        return unread("When it was last restarted");
    };
    let long = up >= 7 * DAY;
    Reply {
        title: format!("The last real restart was {} ago", duration_text(up)),
        text: if long {
            "That is long. Drivers and apps leave things behind, and only Restart cleans them up. Shut down often does not count. Save your work, then: Start, Power, Restart."
        } else {
            "That is fine. Once a week is enough. Choose Restart for it, because Shut down often does not count."
        }
        .into(),
        next: vec!["Is Windows up to date?", "What starts with Windows?"],
        ..Reply::default()
    }
}

fn startup(now: &Now) -> Reply {
    let all: Vec<String> = now
        .startup
        .iter()
        .take(4)
        .map(|s| (*s).to_string())
        .collect();
    let more = now.startup.len().saturating_sub(all.len());
    Reply {
        title: match now.startup.len() {
            0 => "No app starts with Windows".into(),
            n => many(n, "app starts with Windows", "apps start with Windows"),
        },
        text: match all.len() {
            0 => "So nothing of that kind slows the start down.".into(),
            _ => format!(
                "{}{}. Each one makes the start longer and takes memory all day. Turning one off does not remove it.",
                names(&all),
                if more > 0 {
                    format!(", and {more} more")
                } else {
                    String::new()
                }
            ),
        },
        button: "Choose which",
        does: Some(Does::Go(Way::Startup)),
        next: vec!["When was the last restart?", "Which apps do I never use?"],
        ..Reply::default()
    }
}

fn did(now: &Now) -> Reply {
    let (felt, eased) = (now.since(What::Stutter, 7), now.since(What::Eased, 7));
    let (acted, undone) = (now.since(What::Acted, 7), now.since(What::Undone, 7));
    let most = felt.max(eased).max(acted).max(1) as f64;
    let bar = |name: &str, n: usize| Bar {
        name: name.into(),
        value: n.to_string(),
        share: n as f64 / most,
    };
    Reply {
        title: match eased + acted {
            0 => "Headroom has not had to help in the last seven days".into(),
            n => format!("Headroom helped {} in seven days", many(n, "time", "times")),
        },
        text: if undone > 0 {
            format!(
                "{} it took back by itself, because it made no difference. You can undo everything else too.",
                many(undone, "change", "changes")
            )
        } else {
            "Every change is on the list and can be undone.".into()
        },
        bars: vec![
            bar("Stutters noticed", felt),
            bar("Help that was measured to work", eased),
            bar("Room made in memory", acted),
        ],
        button: "See the changes",
        does: Some(Does::Go(Way::Changes)),
        next: vec!["Will it lag soon?", "What have you learned?"],
        ..Reply::default()
    }
}

fn lag(now: &Now) -> Reply {
    let title = match &now.lag {
        Some((chance, _)) => format!(
            "The chance of lag in the next 10 seconds is {}",
            percent(*chance)
        ),
        None => "Headroom is still warming up".into(),
    };
    let mut text = now
        .lag
        .as_ref()
        .map(|(_, why)| why.clone())
        .unwrap_or_default();
    if !now.hours.is_empty() {
        text = format!("{text} {}", now.hours).trim().into();
    }
    if text.is_empty() {
        text = "It needs a minute of readings before it says anything.".into();
    }
    Reply {
        title,
        text,
        bars: { now.expects.iter().take(4) }
            .map(|(app, chance)| Bar {
                name: format!("Next you may open {}", plain(app)),
                value: percent(*chance),
                share: *chance,
            })
            .collect(),
        button: "Open automatic help",
        does: Some(Does::Go(Way::Autopilot)),
        next: vec!["Why is it slow?", "What did Headroom do?"],
        ..Reply::default()
    }
}

fn learned(now: &Now) -> Reply {
    let (right, all) = now.warned;
    let mut lines = vec![
        "Yes, there are four small models inside Headroom, and all of them run on this laptop without the internet.".to_string(),
        "One understands what you type here, one warns before lag, one chooses which help will work, and one guesses which app you open next.".into(),
    ];
    if all >= 10.0 {
        lines.push(format!(
            "Its lag warnings were right in {right:.0} of {all:.0} cases here."
        ));
    }
    if now.corrected > 0 {
        lines.push("It has learned from your corrections in this box.".into());
    }
    lines.push(
        "It is not a chatbot: every number comes from a reading, never from the model.".into(),
    );
    Reply {
        title: "What Headroom has learned here".into(),
        text: lines.join(" "),
        bars: { now.expects.iter().take(4) }
            .map(|(app, chance)| Bar {
                name: format!("Next you may open {}", plain(app)),
                value: percent(*chance),
                share: *chance,
            })
            .collect(),
        button: "See what it noticed",
        does: Some(Does::Go(Way::Autopilot)),
        next: vec!["Will it lag soon?", "What do you know about me?"],
        ..Reply::default()
    }
}

fn today(now: &Now, app: Option<&str>, past: bool) -> Reply {
    let list = if past { now.week } else { now.today };
    let when = if past {
        "in the last seven days"
    } else {
        "today"
    };
    let mut own: Vec<&Did> = { list.iter() }
        .filter(|d| d.front >= 60.0 && app.is_none_or(|a| d.app == a))
        .collect();
    own.sort_by(|a, b| b.front.total_cmp(&a.front));
    let all: f64 = own.iter().map(|d| d.front).sum();
    let most = own.first().map_or(1.0, |d| d.front.max(1.0));
    let back = now.back > 0 && app.is_none();
    Reply {
        title: if own.is_empty() {
            format!("Nothing was seen for longer than a minute {when}")
        } else if let Some(app) = app {
            format!(
                "You used {} for {} {when}",
                plain(app),
                duration_text(all as u64)
            )
        } else {
            format!("{} of use {when}", duration_text(all as u64))
        },
        text: if back {
            format!(
                "{} from before the restart can be opened again.",
                many(now.back, "thing", "things")
            )
        } else {
            "Counted while an app was in front and you were there. It stays on this laptop.".into()
        },
        bars: { own.iter().take(5) }
            .map(|d| Bar {
                name: plain(&d.app),
                value: duration_text(d.front as u64),
                share: d.front / most,
            })
            .collect(),
        button: if back { "Open them again" } else { "" },
        does: back.then_some(Does::Again),
        next: vec!["What will I open next?", "Which apps do I never use?"],
        ..Reply::default()
    }
}

fn unused(now: &Now) -> Reply {
    let few: Vec<String> = now.unopened.iter().take(4).cloned().collect();
    Reply {
        title: match now.unopened.len() {
            0 => "Go through your apps".into(),
            n => many(
                n,
                "app was not opened for three months",
                "apps were not opened for three months",
            ),
        },
        text: if few.is_empty() {
            "The list shows how large each one is and when you opened it last. Removing uses the app's own uninstaller.".into()
        } else {
            format!(
                "For example {}. Removing uses the app's own uninstaller.",
                names(&few)
            )
        },
        button: "Go through them",
        does: Some(Does::Go(Way::Programs)),
        next: vec!["What takes the most space?"],
        ..Reply::default()
    }
}

/// `text` is what the person typed.
pub fn reply(one: &Understood, text: &str, now: &Now) -> Reply {
    let meaning = one.meant.first().map_or("none", |m: &Meant| m.meaning);
    let app = one.app.as_deref();
    let go = |title: &str, text: &str, button: &'static str, way: Way| Reply {
        title: title.into(),
        text: text.into(),
        button,
        does: Some(Does::Go(way)),
        ..Reply::default()
    };
    if matches!(meaning, "crash" | "slow")
        && hangs(text)
        && let Some(answer) = frozen(now, app)
    {
        return answer;
    }
    if let Some(title) = topic(meaning) {
        let known = crate::topics::TOPICS.iter().find(|t| t.title == title);
        let urgent = known.is_some_and(|t| t.urgent);
        let checked = [
            "sound",
            "microphone",
            "camera",
            "bluetooth",
            "usb",
            "display",
            "printer",
            "backup",
            "internet",
        ]
        .contains(&meaning);
        return Reply {
            title: match (meaning, now.connected) {
                ("internet", Some(false)) => "This laptop is not connected to a network".into(),
                _ if checked => format!("{}?", crate::ask::question(meaning).trim_end_matches('?')),
                ("virus", _) => "This finds out if there is a virus".into(),
                ("scam", _) => "Do not pay and let nobody in".into(),
                ("update", _) => "Get Windows Update going".into(),
                ("danger", _) => "Switch it off and unplug it".into(),
                _ => title.into(),
            },
            text: if checked {
                "Headroom can look now and tell you what it found. Nothing is changed.".into()
            } else {
                known.map_or("", |t| t.steps).into()
            },
            button: if checked {
                "Check it now"
            } else {
                "Show the steps"
            },
            does: Some(if checked {
                Does::Check(title)
            } else {
                Does::Steps(title)
            }),
            urgent,
            ..Reply::default()
        };
    }
    let lower = text.to_lowercase();
    match meaning {
        "slow" => slow(now),
        "upgrade" => enough(now),
        "changed" => go(
            "On which day did it get worse?",
            "Headroom puts stutters, crashes and everything that was installed or updated in the last 30 days side by side.",
            "Look at the days",
            Way::Since,
        ),
        "memory" if ["need", "enough", "buy", "more", "suffice", "upgrade"].iter().any(|w| text.to_lowercase().contains(w)) => enough(now),
        "memory" => memory(now),
        "free" => Reply {
            title: "Making room now".into(),
            text: "Background apps are asked to give back what they have not used lately. Nothing is closed.".into(),
            does: Some(Does::Free),
            next: vec!["What uses the memory?", "Keep it fast by yourself"],
            ..Reply::default()
        },
        "processor" => {
            let bars = now.by_processor();
            Reply {
                title: now.processor.map_or_else(
                    || "How busy the processor is, is not known yet".into(),
                    |p| format!("The processor is {} busy", percent(p)),
                ),
                text: match bars.first() {
                    Some(b) => format!("{} works the most right now.", b.name),
                    None => "No app works noticeably at this moment.".into(),
                },
                bars,
                button: "See the processor",
                does: Some(Does::Go(Way::Processor)),
                next: vec!["Why is it hot?", "Why is it slow?"],
                ..Reply::default()
            }
        }
        "heat" => Reply {
            title: now.heat.map_or_else(
                || "This laptop does not tell its temperature".into(),
                |h| format!("It is {h:.0} °C inside"),
            ),
            text: match now.heat {
                Some(h) if h >= 90.0 => "That is too hot, and it slows itself down to stay safe. Put it on a hard surface, keep the vents free, and see which app works.",
                Some(h) if h >= 75.0 => "That is warm, as during a game or a video call. It is no danger. A hard surface and clean vents help.",
                Some(_) => "That is normal. A fan can still be heard when something works in the background.",
                None => "You can still find out if heat slows it down: the cooling check loads it for one minute.",
            }
            .into(),
            bars: now.by_processor(),
            button: "Check the cooling",
            does: Some(Does::Go(Way::Cooling)),
            next: vec!["What is running now?"],
            ..Reply::default()
        },
        "battery" => battery(now),
        "wear" => Reply {
            title: now.wear.map_or_else(
                || "This battery does not say how worn it is".into(),
                |w| format!("It still holds {} of what it did when new", percent(w)),
            ),
            text: match now.wear {
                Some(w) if w < 0.6 => "That is worn. A new battery would give back hours. A repair shop can put one in.",
                Some(w) if w < 0.8 => "Some wear, as after two or three years. A new one is not needed yet.",
                Some(_) => "That is good.",
                None => "Some makers show it in their own app.",
            }
            .into(),
            bars: now.wear.map_or_else(Vec::new, |w| vec![Bar { name: "Left of new".into(), value: percent(w), share: w.min(1.0) }]),
            button: "See the battery",
            does: Some(Does::Go(Way::Battery)),
            ..Reply::default()
        },
        "space" => space(now, false),
        "big" => space(now, true),
        "startup" => startup(now),
        "crash" => crash(now, app, one.past),
        "safe" => go(
            "Let Headroom look at 21 guards of this laptop",
            "Virus protection, firewall, updates, who can sign in, whether a thief could read the drive, and more. It takes a few seconds and changes nothing.",
            "Check how safe it is",
            Way::Whole,
        ),
        "restart" => restart(now),
        "check" => go(
            "A look at the whole laptop",
            "Speed, parts, battery, space, internet, apps, Windows and safety. It usually takes less than ten seconds, changes nothing, and tells you what is worth doing first.",
            "Check the whole laptop",
            Way::Whole,
        ),
        "specs" => go(
            &match (&now.memory, now.space) {
                (Some(m), Some((_, drive))) => format!(
                    "{} of memory, and {} on the Windows drive",
                    size_text(m.total),
                    size_text(drive)
                ),
                _ => "What is inside this laptop".into(),
            },
            "The page shows the processor, memory, drive, graphics and screen, without serial numbers. You can copy it.",
            "Show the rest",
            Way::Laptop,
        ),
        "did" if ["undo", "revert", "reverse", "back", "cancel"].iter().any(|w| lower.contains(w)) => go(
            "Everything can be put back",
            "The list shows each change with its own Undo, and one button that puts all of them back.",
            "Go to Undo",
            Way::Changes,
        ),
        "did" => did(now),
        "lag" => lag(now),
        "app" => one_app(now, app),
        "close" | "calm" => of_app(now, app, meaning),
        "remove" => unused(now),
        "class" => Reply {
            title: "Is everything ready?".into(),
            text: "Headroom looks at the internet, battery, microphone, waiting updates and space.".into(),
            button: "Check it now",
            does: Some(Does::Ready),
            ..Reply::default()
        },
        "leave" => Reply {
            title: "Can it be closed now?".into(),
            text: "Headroom looks for downloads, calls and work that is not saved.".into(),
            button: "Look now",
            does: Some(Does::Leave),
            ..Reply::default()
        },
        "learned" => learned(now),
        "privacy" => Reply {
            title: "Everything stays on this laptop".into(),
            text: "Headroom keeps readings, the times you use apps, and what it did. It reads no messages, passwords or contents of files. What you type here is not kept: if you correct it, only numbers are. You can look at all of it, and delete it.".into(),
            button: "See what is kept",
            does: Some(Does::Data),
            ..Reply::default()
        },
        "option" => Reply {
            title: "Windows settings with one switch".into(),
            text: "The list has the settings people look for, and each goes back with one click. If yours is not on it, Windows' own Settings app has a search too.".into(),
            button: "Find the setting",
            does: Some(Does::Setting(crate::ask::wish(text))),
            ..Reply::default()
        },
        "hands" => go(
            "Test the keys, the touchpad and the screen",
            "It takes two minutes. You press and look, because no program can feel a key.",
            "Start the test",
            Way::Hands,
        ),
        "auto" => {
            let stop = ["off", "stop", "dont", "don't", "not", "pause", "hands", "no "];
            let off = stop.iter().any(|w| text.to_lowercase().contains(w));
            let (title, button) = match (off, now.helps) {
                (true, true) => ("Automatic help is on", "Turn it off"),
                (true, false) => ("Automatic help is off already", ""),
                (false, false) => ("Automatic help is off", "Turn it on"),
                (false, true) => ("Automatic help is on already", ""),
            };
            Reply {
                title: title.into(),
                text: "With it, Headroom makes room and slows busy apps in the background down before the laptop stutters. Every step can be undone.".into(),
                button,
                does: (!button.is_empty()).then_some(Does::Help(!off)),
                next: vec!["What did Headroom do?"],
                ..Reply::default()
            }
        }
        "today" => today(now, app, one.past),
        "hello" => Reply {
            title: "Ask about this laptop in your own words".into(),
            text: "Ask why it is slow, what fills it, which devices are in your Wi-Fi, or what a word means. Or say what should be done: mute Spotify, get ready for a game, tell me when a download is done, or make a rule such as: at night, send no messages.".into(),
            next: vec!["Why is it slow?", "Get ready for a game", "Make the battery last longer", "Which devices are in my wifi?"],
            ..Reply::default()
        },
        _ => Reply {
            title: "That is not about this laptop".into(),
            text: "I can help with this laptop, with Windows and with computer words. For everything else, a search in your browser is the better place.".into(),
            next: vec!["What can I ask?", "Why is it slow?", "Check my whole laptop"],
            ..Reply::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ask::{Learned, meanings, understand};

    fn apps() -> Vec<App> {
        [("chrome.exe", 1_800_u64, 0.3), ("discord.exe", 400, 0.01)]
            .map(|(name, mb, cpu)| App {
                name: name.into(),
                processes: 3,
                memory: mb << 20,
                cpu,
            })
            .to_vec()
    }

    fn now(apps: &[App]) -> Now<'_> {
        Now {
            now: 1_000 * DAY,
            memory: Some(Memory {
                used: 7 * GIB,
                total: 8 * GIB,
            }),
            apps,
            processor: Some(0.4),
            heat: Some(64.0),
            space: Some((12 * GIB, 200 * GIB)),
            uptime: Some(9 * DAY),
            startup: vec!["Discord", "Teams"],
            ..Now::default()
        }
    }

    #[test]
    fn a_window_that_hung_is_answered_with_what_was_overloaded() {
        let (apps, mut now) = (apps(), now(&[]));
        now.apps = &apps;
        let one = |back: u64, app: &str| Event {
            at: now.now - back * DAY,
            what: crate::story::What::Stutter,
            cause: None,
            apps: app.into(),
            times: None,
            expected: None,
            text: format!("{app} did not answer for 9 seconds. Memory was full."),
        };
        let events = [
            one(1, "chrome"),
            one(3, "chrome"),
            one(2, "discord"),
            one(40, "chrome"),
        ];
        let question = "why does chrome say not responding";
        assert!(!hangs("why is it slow") && hangs(question));
        now.events = &events;
        let known = Understood {
            meant: vec![Meant {
                meaning: "crash",
                sure: 0.9,
            }],
            app: Some("chrome".into()),
            ..Understood::default()
        };
        let answer = reply(&known, question, &now);
        assert_eq!(
            answer.title,
            "Google Chrome stopped answering 2 times in 14 days"
        );
        assert!(answer.text.ends_with("Memory was full."), "{}", answer.text);
        assert_eq!(answer.does, Some(Does::Go(Way::Frozen)));
        now.events = &[];
        assert_ne!(
            reply(&known, question, &now).does,
            Some(Does::Go(Way::Frozen))
        );
    }

    fn ask(text: &str, now: &Now) -> Reply {
        let known = [
            ("chrome".to_string(), "Google Chrome".to_string()),
            ("discord".into(), "Discord".into()),
        ];
        let one = understand(text, &known, None, &Learned::default()).remove(0);
        reply(&one, text, now)
    }

    #[test]
    fn answers_carry_the_numbers_of_this_laptop() {
        let apps = apps();
        let now = now(&apps);
        let r = ask("what is using my memory", &now);
        assert!(r.title.contains("7.0 GB of 8.0 GB"), "{}", r.title);
        assert_eq!(r.bars[0].name, "Google Chrome");
        assert!(
            ask("how much does chrome use", &now)
                .title
                .contains("1.8 GB")
        );
        assert!(
            ask("how much space do i have", &now)
                .title
                .contains("12.0 GB free")
        );
        assert!(
            ask("when did i last restart", &now)
                .title
                .contains("9 days")
        );
        assert!(
            ask("why is it so slow", &now)
                .title
                .contains("memory is 88% full")
        );
        assert!(
            ask("what starts with windows", &now)
                .text
                .contains("Discord and Teams")
        );
    }

    #[test]
    fn every_meaning_has_an_answer_even_if_nothing_was_read() {
        for meaning in meanings() {
            let one = Understood {
                meant: vec![Meant { meaning, sure: 1.0 }],
                ..Understood::default()
            };
            for app in [None, Some("chrome".to_string())] {
                let r = reply(&Understood { app, ..one.clone() }, "x", &Now::default());
                assert!(!r.title.is_empty() && !r.text.is_empty(), "{meaning}");
                assert_eq!(
                    r.button.is_empty(),
                    r.does.is_none() || meaning == &"free",
                    "{meaning}"
                );
                if *meaning != "none" {
                    assert_ne!(r.title, "That is not about this laptop", "{meaning}");
                }
            }
        }
    }

    #[test]
    fn the_box_understands_its_own_suggestions() {
        let apps = apps();
        for meaning in meanings() {
            let one = Understood {
                meant: vec![Meant { meaning, sure: 1.0 }],
                ..Understood::default()
            };
            for next in reply(&one, "x", &now(&apps)).next {
                if next == "Slow it down" {
                    continue; // Needs the app of the question before.
                }
                let got = understand(next, &[], None, &Learned::default()).remove(0);
                let top = &got.meant[0];
                assert!(top.sure >= 0.5 && top.meaning != "none", "{next}: {top:?}");
            }
        }
    }

    #[test]
    fn an_unread_record_is_not_an_empty_one() {
        let apps = apps();
        let unread = ask("why does it keep crashing", &now(&apps));
        assert!(unread.title.contains("not known yet"), "{}", unread.title);
        let read = Now {
            cases: Some(&[]),
            ..now(&apps)
        };
        let read = ask("why does it keep crashing", &read);
        assert!(read.title.contains("Nothing crashed"), "{}", read.title);
    }

    #[test]
    fn new_parts_are_only_judged_from_what_was_seen_here() {
        let apps = apps();
        let r = ask("should i buy more memory", &now(&apps));
        assert!(r.title.contains("not watched long enough"), "{}", r.title);
        let seen = |high| Now {
            usual: [Some((0.6, high)), Some((0.2, 0.5))],
            ..now(&apps)
        };
        assert!(
            ask("should i buy more memory", &seen(0.95))
                .title
                .contains("More memory would help")
        );
        assert!(
            ask("should i buy more memory", &seen(0.7))
                .title
                .contains("change little")
        );
        assert_eq!(ask("undo everything", &now(&apps)).button, "Go to Undo");
    }

    /// To read answers by eye: HEADROOM_ASK holds sentences with a line for each.
    #[test]
    #[ignore = "prints answers to read"]
    fn say() {
        let apps = apps();
        let known = [
            ("chrome".to_string(), "Google Chrome".to_string()),
            ("discord".into(), "Discord".into()),
        ];
        let all = std::env::var("HEADROOM_ASK").unwrap_or_default();
        for text in all.lines() {
            for one in understand(text, &known, None, &Learned::default()) {
                let r = reply(&one, text, &now(&apps));
                let top: Vec<String> = { one.meant.iter() }
                    .map(|m| format!("{} {:.2}", m.meaning, m.sure))
                    .collect();
                println!("{text}\n   [{}] {} | {}", top.join(", "), r.title, r.button);
            }
        }
    }

    #[test]
    fn danger_is_urgent_and_shows_the_steps_at_once() {
        let r = ask("i spilled water on my laptop", &Now::default());
        assert!(r.urgent && r.text.contains("Unplug"));
        assert!(!ask("no sound", &Now::default()).urgent);
    }

    #[test]
    fn what_changes_something_waits_for_a_click() {
        let apps = apps();
        let r = ask("slow chrome down", &now(&apps));
        assert_eq!(r.does, Some(Does::Calm("chrome".into())));
        assert!(!r.button.is_empty());
        assert!(ask("close discord", &now(&apps)).title.starts_with("Close"));
        assert!(
            ask("close spotify", &now(&apps))
                .title
                .contains("not running")
        );
    }
}
