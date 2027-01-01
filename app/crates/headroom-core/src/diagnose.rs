//! Turns ten seconds of readings into one answer: what slows the laptop down, how sure that is, and what helps.
//! Pure rules, so every fault can be tested without a slow laptop.

use crate::{
    Memory,
    checkup::{Battery, Level},
    size_text,
};
use std::{collections::BTreeMap, sync::RwLock};

/// One app's part of the work, on average over the look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    /// Small letters, without ".exe".
    pub app: String,
    /// Share of the whole processor.
    pub processor: f64,
    pub memory: u64,
    /// Bytes read and written each second. Includes the network, so it is only a hint about the drive.
    pub traffic: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DriveLoad {
    /// Letters, such as "C:" or "D: E:".
    pub name: String,
    pub busy: f64,
    /// Average time one request takes, in milliseconds.
    pub wait: Option<f64>,
}

/// What was measured during the look. None means Windows gave no answer.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub cores: u32,
    pub memory: Option<Memory>,
    /// Pages fetched from the drive each second. High when memory is short.
    pub fetched: Option<f64>,
    /// Memory that drivers hold and that cannot be moved to the drive.
    pub drivers: Option<u64>,
    pub processor: Option<f64>,
    /// How much of its speed the laptop allows the processor. Below 1 when hot or short of power.
    pub limit: Option<f64>,
    pub heat: Option<f64>,
    pub drives: Option<Vec<DriveLoad>>,
    pub apps: Option<Vec<Load>>,
    /// Apps with a window that does not answer.
    pub frozen: Vec<String>,
    pub battery: Option<Battery>,
    pub saver: Option<bool>,
    /// Name, free bytes and total bytes of the Windows drive.
    pub space: Option<(String, u64, u64)>,
    pub uptime: u64,
    /// Milliseconds a small test task took: the waiting that a person feels.
    pub task: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sure {
    Sure,
    Likely,
    NotSure,
}

impl Sure {
    pub fn word(self) -> &'static str {
        match self {
            Sure::Sure => "Sure",
            Sure::Likely => "Likely",
            Sure::NotSure => "Not sure",
        }
    }

    pub fn sentence(self) -> &'static str {
        match self {
            Sure::Sure => "Sure. The readings prove it.",
            Sure::Likely => "Likely. The readings fit, but something else could cause it too.",
            Sure::NotSure => "Not sure.",
        }
    }
}

/// The one thing the button does. Opening a page never changes anything by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Nothing,
    Calm(String),
    SeeApps,
    CheckInternet,
    /// Turns the sound of the laptop on, at a normal volume.
    SoundOn,
    /// Turns the sound of one app on again.
    AppSound(String),
    MicrophoneOn,
    /// A page of Windows' own settings, from a fixed list.
    Open(Place),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Apps,
    Backup,
    Battery,
    Bluetooth,
    Camera,
    Display,
    Flight,
    Microphone,
    Network,
    Notifications,
    Power,
    Printers,
    Security,
    SignIn,
    Sound,
    Startup,
    Storage,
    Update,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub name: &'static str,
    pub level: Level,
    pub word: &'static str,
    pub detail: String,
}

/// The same shape for every check, so there is one screen for all of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub title: String,
    pub sure: Sure,
    pub level: Level,
    /// What it means and what to do.
    pub advice: String,
    /// Where Windows shows the same thing.
    pub see: &'static str,
    pub action: Action,
    /// Everything that was checked, also what was fine and what could not be checked.
    pub steps: Vec<Step>,
}

const GIB: u64 = 1 << 30;
const BUSY: f64 = 0.85;
/// A drive that needs this long for one request makes people wait. An SSD needs less than 1.
const SLOW_WAIT: f64 = 25.0;

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

/// What the makers of programs call them. Task Manager shows the same names. Filled while Headroom runs.
static SAID: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// Keeps the name that a maker wrote into a program, if it can be read and fits into a line.
pub fn call(app: &str, said: &str) {
    let said = said.trim();
    let fits = (2..=40).contains(&said.chars().count())
        && said.chars().any(char::is_alphabetic)
        && !said.chars().any(char::is_control)
        && !said.to_lowercase().ends_with(".exe");
    if let Some(mut all) = SAID.write().ok().filter(|_| fits) {
        all.insert(crate::plain_name(app), said.into());
    }
}

/// A name that people know. For most apps it is the one their maker gave them, otherwise the name of the file.
pub fn plain(app: &str) -> String {
    let known = match crate::plain_name(app).as_str() {
        "chrome" => "Google Chrome",
        "msedge" => "Microsoft Edge",
        "msedgewebview2" => "Edge WebView (a browser inside other apps)",
        "firefox" => "Firefox",
        "winword" => "Word",
        "powerpnt" => "PowerPoint",
        "excel" => "Excel",
        "ms-teams" => "Microsoft Teams",
        "whatsapp" | "whatsapp.root" => "WhatsApp",
        "explorer" => "File Explorer and the taskbar",
        "dwm" => "Windows' screen drawing",
        "system" => "Windows and its drivers",
        "memory compression" => "Memory that Windows squeezed to save room",
        "svchost" => "Windows services",
        "msmpeng" => "Windows antivirus",
        other => {
            if let Some(said) = SAID.read().ok().and_then(|all| all.get(other).cloned()) {
                return said;
            }
            let app = app.strip_suffix(".exe").unwrap_or(app);
            let mut letters = app.chars();
            return letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            });
        }
    };
    known.into()
}

/// The same for several names with commas between them.
pub fn plain_list(apps: &str) -> String {
    let names: Vec<String> = apps.split(", ").map(plain).collect();
    names.join(", ")
}

/// Windows' own programs, and what they are doing.
fn windows_job(app: &str) -> Option<&'static str> {
    Some(match app {
        "msmpeng" | "mpdefendercoreservice" => "checking files for viruses",
        "tiworker" | "trustedinstaller" | "mousocoreworker" | "wuauclt" | "usoclient" => {
            "installing updates"
        }
        "searchindexer" | "searchprotocolhost" | "searchfilterhost" => {
            "making a list of your files for Search"
        }
        "compattelrunner" => "checking which updates fit this laptop",
        "mrt" => "looking for harmful software",
        "defrag" => "tidying the drive",
        _ => return None,
    })
}

struct Cause {
    title: String,
    sure: Sure,
    level: Level,
    advice: String,
    see: &'static str,
    action: Action,
}

/// The app with most of the work, if one clearly has it.
fn leader(apps: &[Load], part: impl Fn(&Load) -> f64) -> Option<&Load> {
    let all: f64 = apps.iter().map(&part).sum();
    apps.iter()
        .max_by(|a, b| part(a).total_cmp(&part(b)))
        .filter(|a| all > 0.0 && part(a) >= all / 2.0)
}

const PROCESSES: &str = "Task Manager shows this on its Processes page.";
const PERFORMANCE: &str = "Task Manager shows this on its Performance page.";

/// Names every cause that the readings prove, the most certain first.
pub fn why_slow(look: &Look) -> Answer {
    use Level::{Danger, Good, Unknown, Warning};
    let mut causes: Vec<Cause> = Vec::new();
    let mut steps = Vec::new();
    let mut step = |name, level, word, detail: String| {
        steps.push(Step {
            name,
            level,
            word,
            detail,
        });
    };
    let no_answer = || "Windows gave no answer".to_string();
    let apps = look.apps.as_deref().unwrap_or_default();

    if let Some(app) = look.frozen.first() {
        let app = plain(app);
        let list: Vec<String> = look.frozen.iter().map(|a| plain(a)).collect();
        let list = list.join(", ");
        step("Open windows", Danger, "Not responding", list);
        causes.push(Cause {
            title: format!("{app} is not responding"),
            sure: Sure::Sure,
            level: Danger,
            advice: "Give it a minute, because it may still be working. If it stays like this, close it in Task Manager (Ctrl+Shift+Esc). Work that is not saved in that app will be lost.".into(),
            see: PROCESSES,
            action: Action::Nothing,
        });
    } else {
        step(
            "Open windows",
            Good,
            "All respond",
            "No window is frozen".into(),
        );
    }

    // Before the drive, because a lack of memory also keeps the drive busy.
    if let Some(memory) = &look.memory {
        let share = memory.share();
        let fetched = look.fetched.unwrap_or(0.0);
        let mut detail = format!(
            "{} of {} in use",
            size_text(memory.used),
            size_text(memory.total)
        );
        let short = share >= 0.90 || (share >= 0.80 && fetched >= 1000.0);
        let moving = fetched >= 500.0;
        if short && moving {
            detail += ", and Windows keeps fetching pieces back from the drive";
        }
        let (level, word) = if short {
            (Danger, "Too little free")
        } else if share >= 0.80 {
            (Warning, "Getting full")
        } else {
            (Good, "Enough room")
        };
        step("Memory", level, word, detail);
        let held = look.drivers.unwrap_or(0);
        if held as f64 >= memory.total as f64 * 0.2 {
            step(
                "Drivers",
                Warning,
                "Hold a lot",
                format!("{} of memory that cannot be freed", size_text(held)),
            );
            causes.push(Cause {
                title: "A driver is holding too much memory".into(),
                sure: Sure::Likely,
                level: Warning,
                advice: "Closing apps will not give it back. Save your work and choose Restart. If it comes back within days, look for a newer driver from the maker of your laptop.".into(),
                see: "Task Manager calls this \"Non-paged pool\" on its Memory page.",
                action: Action::Nothing,
            });
        }
        if short {
            let largest = apps.iter().max_by_key(|a| a.memory);
            let mut advice = largest.map_or_else(
                || "Close apps or browser tabs you do not need.".to_string(),
                |a| {
                    format!(
                        "{} uses the most: {}. Close apps or browser tabs you do not need.",
                        plain(&a.app),
                        size_text(a.memory)
                    )
                },
            );
            if memory.total <= 9 * GIB {
                advice += " If this happens often, more memory would help this laptop more than any setting.";
            }
            causes.push(Cause {
                title: "Your open apps need more memory than is free".into(),
                sure: if share >= 0.90 && moving {
                    Sure::Sure
                } else {
                    Sure::Likely
                },
                level: Danger,
                advice,
                see: PERFORMANCE,
                action: Action::SeeApps,
            });
        }
    } else {
        step("Memory", Unknown, "Not checked", no_answer());
    }

    match (look.limit, look.heat) {
        (None, None) => step("Heat and speed limit", Unknown, "Not checked", no_answer()),
        (limit, heat) => {
            let limited = limit.is_some_and(|l| l < 0.85);
            let hot = heat.is_some_and(|h| h >= 85.0);
            let very_hot = heat.is_some_and(|h| h >= 95.0);
            let mut facts = Vec::new();
            if let Some(heat) = heat {
                facts.push(format!("{heat:.0} °C"));
            }
            if let Some(limit) = limit {
                facts.push(format!(
                    "the processor may use {} of its speed",
                    percent(limit)
                ));
            }
            let (level, word) = match (limited, hot) {
                (true, _) => (Danger, "Held back"),
                (false, true) => (Warning, "Hot"),
                _ => (Good, "No limit"),
            };
            step("Heat and speed limit", level, word, facts.join(", "));
            if limited || very_hot {
                let because_hot = hot || very_hot;
                causes.push(Cause {
                    title: if because_hot {
                        "The laptop is hot and slows itself down"
                    } else {
                        "The laptop is holding its processor back"
                    }
                    .into(),
                    sure: if limited && hot { Sure::Sure } else { Sure::Likely },
                    level: Danger,
                    advice: if because_hot {
                        "Put it on a hard, flat surface and keep the air vents clear. If it gets this hot without heavy work, the vents may need cleaning."
                    } else {
                        "This often comes from a weak charger or a power-saving mode. Use the charger that came with the laptop and check the power mode."
                    }
                    .into(),
                    see: PERFORMANCE,
                    action: if because_hot {
                        Action::Nothing
                    } else {
                        Action::Open(Place::Power)
                    },
                });
            }
        }
    }

    match &look.drives {
        None => step("Drives", Unknown, "Not checked", no_answer()),
        Some(drives) => {
            let worst = drives.iter().max_by(|a, b| a.busy.total_cmp(&b.busy));
            let detail = |d: &DriveLoad| {
                let wait = d
                    .wait
                    .filter(|w| *w >= 1.0)
                    .map(|w| format!(", {w:.0} ms for each request"));
                format!(
                    "{} busy {} of the time{}",
                    d.name,
                    percent(d.busy),
                    wait.unwrap_or_default()
                )
            };
            match worst {
                None => step(
                    "Drives",
                    Unknown,
                    "Not checked",
                    "Windows lists no drive".into(),
                ),
                Some(d) if d.busy < BUSY => step("Drives", Good, "Keeping up", detail(d)),
                Some(d) => {
                    step("Drives", Danger, "Very busy", detail(d));
                    let slow = d.wait.is_some_and(|w| w >= SLOW_WAIT);
                    let who = leader(apps, |a| a.traffic);
                    let job = who.and_then(|a| windows_job(&a.app));
                    let mut advice = match (job, who) {
                        (Some(job), _) => {
                            format!("Windows is probably {job}. Leave the laptop on and plugged in, and it stops by itself.")
                        }
                        (None, Some(a)) => format!(
                            "{} reads and writes the most. Let it finish, or close it if you do not need it now.",
                            plain(&a.app)
                        ),
                        (None, None) => "No single app stands out. After starting up or during an update this is normal and stops by itself.".into(),
                    };
                    if slow {
                        advice += " If this is a hard disk and not an SSD, an SSD would help more than any setting.";
                    }
                    causes.push(Cause {
                        title: format!("Apps are waiting for drive {}", d.name),
                        sure: if slow { Sure::Sure } else { Sure::Likely },
                        level: Danger,
                        advice,
                        see: PERFORMANCE,
                        action: Action::Nothing,
                    });
                }
            }
        }
    }

    match look.processor {
        None => step("Processor", Unknown, "Not checked", no_answer()),
        Some(share) => {
            let busy = share >= BUSY;
            // Squeezing memory is what Windows does when memory is full. It is no app that anybody could close.
            let apps: Vec<Load> = { apps.iter() }
                .filter(|a| a.app != "memory compression")
                .cloned()
                .collect();
            let apps = &apps[..];
            let top = leader(apps, |a| a.processor);
            let most = apps
                .iter()
                .max_by(|a, b| a.processor.total_cmp(&b.processor));
            let core = 1.0 / f64::from(look.cores.max(1));
            let mut detail = format!("{} busy", percent(share));
            if let Some(a) = most.filter(|a| a.processor >= 0.01) {
                detail += &format!(", most by {} ({})", plain(&a.app), percent(a.processor));
            }
            // One part that never rests fills one core, which the average hides.
            let stuck = most.filter(|a| !busy && look.cores > 1 && a.processor >= core * 0.9);
            step(
                "Processor",
                if busy {
                    Danger
                } else if stuck.is_some() {
                    Warning
                } else {
                    Good
                },
                if busy {
                    "Very busy"
                } else if stuck.is_some() {
                    "One app works hard"
                } else {
                    "Has time to spare"
                },
                detail,
            );
            if busy {
                let job = top.and_then(|a| windows_job(&a.app));
                causes.push(match (job, top) {
                    (Some(job), _) => Cause {
                        title: format!("Windows is {job}"),
                        sure: Sure::Sure,
                        level: Warning,
                        advice: "This is useful work and stops by itself. Leave the laptop on and plugged in for a while.".into(),
                        see: PROCESSES,
                        action: Action::Nothing,
                    },
                    (None, Some(a)) => Cause {
                        title: format!("{} is keeping the processor busy", plain(&a.app)),
                        sure: Sure::Sure,
                        level: Danger,
                        advice: format!("It uses {} of the whole processor. Slowing it down leaves more for your other apps. It helps most with work behind the window in front. You can undo it at any time.", percent(a.processor)),
                        see: PROCESSES,
                        action: Action::Calm(a.app.clone()),
                    },
                    (None, None) => Cause {
                        title: "Many apps together keep the processor busy".into(),
                        sure: if apps.is_empty() { Sure::Likely } else { Sure::Sure },
                        level: Danger,
                        advice: "No single app stands out. Close what you do not need.".into(),
                        see: PROCESSES,
                        action: Action::SeeApps,
                    },
                });
            } else if let Some(a) = stuck.filter(|a| windows_job(&a.app).is_none()) {
                causes.push(Cause {
                    title: format!("{} is working without a pause", plain(&a.app)),
                    sure: Sure::Likely,
                    level: Warning,
                    advice: "It fills one part of the processor, so that app itself may feel slow, and the laptop gets warm. The rest of the laptop has time to spare. If you are not using it for heavy work, close it and open it again.".into(),
                    see: PROCESSES,
                    action: Action::Calm(a.app.clone()),
                });
            }
        }
    }

    match look.saver {
        None => {}
        Some(false) => step(
            "Battery saver",
            Good,
            "Off",
            "It is not holding back speed".into(),
        ),
        Some(true) => {
            step(
                "Battery saver",
                Warning,
                "On",
                "Windows works slower to save power".into(),
            );
            causes.push(Cause {
                title: "Battery saver is on".into(),
                sure: Sure::Likely,
                level: Warning,
                advice: "It makes the battery last longer by working slower. Plug the laptop in, or turn it off if you need speed now.".into(),
                see: "The battery icon next to the clock shows it.",
                action: Action::Open(Place::Battery),
            });
        }
    }

    match &look.space {
        None => step("Free space", Unknown, "Not checked", no_answer()),
        Some((name, free, total)) => {
            let full = *free < 5 * GIB || (*free as f64) < *total as f64 * 0.03;
            step(
                "Free space",
                if full { Danger } else { Good },
                if full { "Almost none" } else { "Enough" },
                format!("{name} has {} free", size_text(*free)),
            );
            if full {
                causes.push(Cause {
                    title: format!("Drive {name} is almost full"),
                    sure: Sure::Likely,
                    level: Danger,
                    advice: "Windows needs space to move things out of memory and to update. Remove large files you do not need.".into(),
                    see: "File Explorer shows this under This PC.",
                    action: Action::Open(Place::Storage),
                });
            }
        }
    }

    if look.uptime < 600 && !causes.is_empty() {
        causes.push(Cause {
            title: "The laptop started a few minutes ago".into(),
            sure: Sure::Likely,
            level: Warning,
            advice: "Apps that open at the start need a few minutes. If it is like this every day, turn off the ones you do not need.".into(),
            see: "Task Manager lists them on its Startup apps page.",
            action: Action::Open(Place::Startup),
        });
        // While it is still starting, that explains the busy drive and processor better than any app.
        if causes[0].sure != Sure::Sure {
            causes.rotate_right(1);
        }
    }
    finish(causes, steps, look)
}

fn finish(mut causes: Vec<Cause>, steps: Vec<Step>, look: &Look) -> Answer {
    // Stable, so causes that are equally certain keep the order they were checked in.
    causes.sort_by_key(|c| c.sure != Sure::Sure);
    if let Some(first) = causes.first() {
        let also: Vec<&str> = causes[1..].iter().map(|c| c.title.as_str()).collect();
        let mut advice = first.advice.clone();
        if !also.is_empty() {
            advice += &format!(" Also found: {}.", also.join("; "));
        }
        return Answer {
            title: first.title.clone(),
            sure: first.sure,
            level: first.level,
            advice,
            see: first.see,
            action: first.action.clone(),
            steps,
        };
    }
    let missing = steps.iter().any(|s| s.level == Level::Unknown);
    let days = look.uptime / 86_400;
    let mut advice =
        String::from("Slowness comes and goes. Press the button again while it is slow.");
    if days >= 7 {
        advice += &format!(
            " The laptop has been on for {days} days, so choosing Restart is a good first step."
        );
    }
    advice += " If only websites are slow, check the internet instead.";
    Answer {
        title: if missing {
            "I am not sure. Some things could not be checked"
        } else {
            "Nothing slowed the laptop down in these 10 seconds"
        }
        .into(),
        sure: Sure::NotSure,
        level: Level::Unknown,
        advice,
        see: "",
        action: Action::CheckInternet,
        steps,
    }
}

/// Compares two looks after a fix. True if the difference is large.
/// Measured on the test laptop: with Headroom in front Calm changes nothing, behind another window the task takes
/// less than half as long. So "no difference" has to say what was not measured.
pub fn compare(before: &Look, after: &Look) -> Option<(String, bool)> {
    let (old, new) = (before.task?, after.task?);
    let better = new <= old * 0.8;
    let text = if better {
        format!(
            "A small test task took {old:.0} ms before and takes {new:.0} ms now. Other apps wait less."
        )
    } else {
        format!(
            "A small test task took {old:.0} ms before and takes {new:.0} ms now. That is not a real difference for the window in front, which Windows favours anyway. Work behind it may still wait less."
        )
    };
    Some((text, better))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn load(app: &str, processor: f64) -> Load {
        Load {
            app: app.into(),
            processor,
            memory: GIB / 4,
            traffic: 0.0,
        }
    }

    fn healthy() -> Look {
        Look {
            cores: 8,
            memory: Some(Memory {
                used: 4 * GIB,
                total: 8 * GIB,
            }),
            fetched: Some(50.0),
            drivers: Some(GIB / 2),
            processor: Some(0.1),
            limit: Some(1.0),
            heat: Some(60.0),
            drives: Some(vec![DriveLoad {
                name: "C:".into(),
                busy: 0.05,
                wait: Some(0.3),
            }]),
            apps: Some(vec![load("notes", 0.03), load("browser", 0.05)]),
            frozen: vec![],
            battery: None,
            saver: Some(false),
            space: Some(("C:".into(), 100 * GIB, 238 * GIB)),
            uptime: 90_000,
            task: Some(10.0),
        }
    }

    fn answer(change: impl Fn(&mut Look)) -> Answer {
        let mut look = healthy();
        change(&mut look);
        why_slow(&look)
    }

    #[test]
    fn apps_get_the_name_their_maker_gave_them() {
        assert_eq!(plain("zz_helper.exe"), "Zz_helper");
        call("ZZ_Helper.exe", " Sample Helper ");
        assert_eq!(plain("zz_helper"), "Sample Helper");
        // Nobody can read these, so the old name stays.
        let long = "x".repeat(41);
        for bad in ["", "1", "12.0", "helper.exe", "two\nlines", &long] {
            call("zz_helper", bad);
        }
        assert_eq!(
            plain_list("zz_helper, chrome"),
            "Sample Helper, Google Chrome"
        );
        // A program cannot take the name of a part of Windows.
        call("msmpeng", "Something else");
        assert_eq!(plain("MsMpEng.exe"), "Windows antivirus");
    }

    #[test]
    fn a_healthy_laptop_is_not_given_a_made_up_cause() {
        let found = answer(|_| {});
        assert_eq!(found.sure, Sure::NotSure);
        assert!(found.title.starts_with("Nothing slowed"));
        assert!(found.steps.iter().all(|s| s.level == Level::Good));
    }

    #[test]
    fn missing_readings_are_admitted() {
        let found = why_slow(&Look::default());
        assert!(found.title.starts_with("I am not sure"));
        let unknown = |s: &&Step| s.level == Level::Unknown;
        assert_eq!(found.steps.iter().filter(unknown).count(), 5);
    }

    #[test]
    fn every_fault_is_named() {
        type Edit = fn(&mut Look);
        let cases: [(Edit, &str, Sure); 14] = [
            (
                |l| l.frozen = vec!["notes".into()],
                "Notes is not responding",
                Sure::Sure,
            ),
            (
                |l| {
                    l.memory.as_mut().expect("set").used = 75 * GIB / 10;
                    l.fetched = Some(900.0);
                },
                "Your open apps need more memory than is free",
                Sure::Sure,
            ),
            (
                |l| l.memory.as_mut().expect("set").used = 75 * GIB / 10,
                "Your open apps need more memory than is free",
                Sure::Likely,
            ),
            (
                |l| l.drivers = Some(2 * GIB),
                "A driver is holding too much memory",
                Sure::Likely,
            ),
            (
                |l| {
                    l.limit = Some(0.6);
                    l.heat = Some(92.0);
                },
                "The laptop is hot and slows itself down",
                Sure::Sure,
            ),
            (
                |l| l.limit = Some(0.6),
                "The laptop is holding its processor back",
                Sure::Likely,
            ),
            (
                |l| l.drives.as_mut().expect("set")[0].busy = 0.97,
                "Apps are waiting for drive C:",
                Sure::Likely,
            ),
            (
                |l| {
                    l.drives.as_mut().expect("set")[0].busy = 0.97;
                    l.drives.as_mut().expect("set")[0].wait = Some(80.0);
                },
                "Apps are waiting for drive C:",
                Sure::Sure,
            ),
            (
                |l| {
                    l.processor = Some(0.95);
                    l.apps.as_mut().expect("set").push(load("game", 0.8));
                },
                "Game is keeping the processor busy",
                Sure::Sure,
            ),
            (
                |l| {
                    l.processor = Some(0.95);
                    l.apps.as_mut().expect("set").push(load("msmpeng", 0.8));
                },
                "Windows is checking files for viruses",
                Sure::Sure,
            ),
            (
                |l| {
                    l.processor = Some(0.95);
                    l.apps = Some((0..20).map(|i| load(&format!("app {i}"), 0.045)).collect());
                },
                "Many apps together keep the processor busy",
                Sure::Sure,
            ),
            (
                // Windows squeezing memory is the largest here, but nobody can close it.
                |l| {
                    l.processor = Some(0.2);
                    let apps = l.apps.as_mut().expect("set");
                    apps.push(load("memory compression", 0.15));
                    apps.push(load("editor", 0.124));
                },
                "Editor is working without a pause",
                Sure::Likely,
            ),
            (
                |l| l.saver = Some(true),
                "Battery saver is on",
                Sure::Likely,
            ),
            (
                |l| l.space = Some(("C:".into(), 2 * GIB, 238 * GIB)),
                "Drive C: is almost full",
                Sure::Likely,
            ),
        ];
        for (edit, title, sure) in cases {
            let found = answer(edit);
            assert_eq!((found.title.as_str(), found.sure), (title, sure));
            assert!(
                !found.advice.contains("Also found"),
                "one cause: {}",
                found.advice
            );
        }
    }

    #[test]
    fn calm_is_offered_only_where_it_can_help() {
        let game = answer(|l| {
            l.processor = Some(0.95);
            l.apps.as_mut().expect("set").push(load("game", 0.8));
        });
        assert_eq!(game.action, Action::Calm("game".into()));
        let scan = answer(|l| {
            l.processor = Some(0.95);
            l.apps.as_mut().expect("set").push(load("msmpeng", 0.8));
        });
        assert_eq!(scan.action, Action::Nothing, "antivirus is never calmed");
    }

    #[test]
    fn the_certain_cause_comes_first_and_the_rest_is_mentioned() {
        let found = answer(|l| {
            l.saver = Some(true);
            l.frozen = vec!["notes".into()];
        });
        assert_eq!(found.title, "Notes is not responding");
        assert!(found.advice.contains("Also found: Battery saver is on."));
    }

    #[test]
    fn a_fresh_start_explains_a_busy_drive() {
        let found = answer(|l| {
            l.uptime = 120;
            l.drives.as_mut().expect("set")[0].busy = 0.97;
        });
        assert_eq!(found.title, "The laptop started a few minutes ago");
        assert_eq!(
            answer(|l| l.uptime = 120).sure,
            Sure::NotSure,
            "but not when all is well"
        );
    }

    #[test]
    fn a_fix_that_did_nothing_is_not_praised() {
        let at = |task| Look {
            task: Some(task),
            ..healthy()
        };
        assert!(compare(&at(40.0), &at(12.0)).expect("text").1);
        assert!(!compare(&at(12.0), &at(11.0)).expect("text").1);
        assert_eq!(compare(&at(12.0), &Look::default()), None);
    }
}
