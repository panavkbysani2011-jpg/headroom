//! What Headroom tells its maker, and only if the person said yes: one line for each hour, and one for each thing it found
//! or did. Numbers and a few fixed words. Never a name of a file, a window, a site or a person, never what was typed. An
//! app only by name if nearly everybody knows it, otherwise "other". Everything is counted here and sent elsewhere.

use crate::smooth::Cause;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Things in one hour. More tells nothing new.
const MOST_AN_HOUR: u32 = 120;
/// Lines that wait for the internet. The database takes nothing older than a week anyway.
const MOST: usize = 1500;
const KEPT: u64 = 7 * 86_400;
/// Lines in one letter.
pub const LETTER: usize = 400;

/// How apps are called in the log, and the beginnings of their programs.
const KNOWN: [(&str, &[&str]); 98] = [
    ("chrome", &["chrome"]),
    ("edge", &["msedge"]),
    ("firefox", &["firefox"]),
    ("brave", &["brave"]),
    ("opera", &["opera"]),
    ("vivaldi", &["vivaldi"]),
    ("arc", &["arc"]),
    ("whatsapp", &["whatsapp"]),
    ("discord", &["discord"]),
    ("telegram", &["telegram"]),
    ("signal", &["signal"]),
    ("slack", &["slack"]),
    ("teams", &["ms-teams", "teams"]),
    ("zoom", &["zoom"]),
    ("skype", &["skype"]),
    ("messenger", &["messenger"]),
    ("steam", &["steam", "steamwebhelper"]),
    ("epic-games", &["epicgameslauncher"]),
    ("minecraft", &["minecraft", "minecraftlauncher"]),
    ("roblox", &["robloxplayerbeta", "roblox"]),
    ("valorant", &["valorant-win64-shipping", "valorant"]),
    ("fortnite", &["fortniteclient-win64-shipping"]),
    ("gta", &["gta5", "gta5_enhanced"]),
    ("counter-strike", &["cs2", "csgo"]),
    ("league-of-legends", &["league of legends", "leagueclient"]),
    ("genshin-impact", &["genshinimpact"]),
    ("riot-client", &["riotclientservices", "riot client"]),
    ("xbox", &["xboxpcapp", "gamebar"]),
    ("ea-app", &["eadesktop"]),
    ("battle-net", &["battle.net"]),
    ("word", &["winword"]),
    ("excel", &["excel"]),
    ("powerpoint", &["powerpnt"]),
    ("outlook", &["outlook", "olk"]),
    ("onenote", &["onenote"]),
    ("acrobat", &["acrobat", "acrord32"]),
    ("libreoffice", &["soffice", "soffice.bin"]),
    ("notion", &["notion"]),
    ("obsidian", &["obsidian"]),
    ("notepad", &["notepad"]),
    ("notepad-plus-plus", &["notepad++"]),
    ("vscode", &["code"]),
    ("visual-studio", &["devenv"]),
    ("intellij", &["idea64"]),
    ("pycharm", &["pycharm64"]),
    ("android-studio", &["studio64"]),
    ("antigravity", &["antigravity"]),
    ("cursor", &["cursor"]),
    ("git", &["git"]),
    ("node", &["node"]),
    ("python", &["python", "pythonw"]),
    ("java", &["java", "javaw"]),
    ("docker", &["docker desktop", "com.docker.backend"]),
    ("rust-compiler", &["rustc", "cargo"]),
    ("c-compiler", &["cl", "gcc", "clang"]),
    ("terminal", &["windowsterminal", "powershell", "cmd"]),
    ("unity", &["unity", "unity hub"]),
    ("unreal", &["unrealeditor"]),
    ("arduino", &["arduino ide", "arduino"]),
    ("spotify", &["spotify"]),
    ("vlc", &["vlc"]),
    ("netflix", &["netflix"]),
    ("itunes", &["itunes"]),
    ("photos", &["photos", "microsoft.photos"]),
    ("obs", &["obs64"]),
    ("audacity", &["audacity"]),
    ("media-player", &["microsoft.media.player", "wmplayer"]),
    ("photoshop", &["photoshop"]),
    ("illustrator", &["illustrator"]),
    ("premiere", &["adobe premiere pro"]),
    ("after-effects", &["afterfx"]),
    ("lightroom", &["lightroom"]),
    ("figma", &["figma"]),
    ("canva", &["canva"]),
    ("blender", &["blender"]),
    ("gimp", &["gimp-2.10", "gimp"]),
    ("inkscape", &["inkscape"]),
    ("davinci-resolve", &["resolve"]),
    ("capcut", &["capcut"]),
    ("onedrive", &["onedrive"]),
    ("google-drive", &["googledrivefs"]),
    ("dropbox", &["dropbox"]),
    ("winrar", &["winrar"]),
    ("seven-zip", &["7zfm", "7zg"]),
    ("qbittorrent", &["qbittorrent"]),
    ("explorer", &["explorer"]),
    ("defender", &["msmpeng"]),
    ("windows-update", &["tiworker", "wuauclt", "usoclient"]),
    ("search", &["searchhost", "searchindexer"]),
    ("widgets", &["widgets", "widgetservice"]),
    ("phone-link", &["phoneexperiencehost"]),
    ("edge-webview", &["msedgewebview2"]),
    (
        "compressed-memory",
        &["memory compression", "memcompression"],
    ),
    ("task-manager", &["taskmgr"]),
    ("headroom", &["headroom"]),
    ("claude", &["claude"]),
    ("chatgpt", &["chatgpt"]),
    ("copilot", &["copilot"]),
];

/// The name of an app as it may be sent.
pub fn app_word(app: &str) -> &'static str {
    let app = app.trim().to_lowercase();
    let app = app.strip_suffix(".exe").unwrap_or(&app);
    { KNOWN.iter() }
        .find(|(_, all)| all.contains(&app))
        .map_or("other", |(name, _)| name)
}

/// A place in the program or a page. None if it could be anything else, such as a sentence or a path.
pub fn place_word(place: &str) -> Option<String> {
    let small = |c: char| c.is_ascii_lowercase();
    let page = place.len() <= 30
        && place.starts_with(small)
        && place.chars().all(|c| small(c) || c == '-');
    let line = place.split_once(".rs:").is_some_and(|(file, line)| {
        (1..=30).contains(&file.len())
            && file.chars().all(|c| small(c) || c == '_')
            && (1..=5).contains(&line.len())
            && line.chars().all(|c| c.is_ascii_digit())
    });
    (page || line).then(|| place.into())
}

/// Where a mistake happened, from the text that was written down about it: "crates\headroom\src\app.rs:12:5".
pub fn mistake_place(text: &str) -> Option<String> {
    let end = text.find(".rs:")? + 4;
    let line: String = { text[end..].chars() }
        .take_while(char::is_ascii_digit)
        .collect();
    let start = text[..end].rfind(['\\', '/', ' '])? + 1;
    place_word(&format!("{}{line}", &text[start..end]))
}

/// This laptop, as roughly as it is useful.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Laptop {
    pub version: String,
    pub windows: u32,
    pub memory_gb: u32,
    pub threads: u32,
    /// Who made the processor: intel, amd, arm or other.
    #[serde(default)]
    pub chip: String,
    /// Size of the drive that Windows is on.
    #[serde(default)]
    pub drive_gb: Option<u32>,
}

/// From what Windows calls the processor. Only the maker is kept, never the model.
pub fn chip_word(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    let is = |word: &str| name.contains(word);
    if is("genuineintel") {
        "intel"
    } else if is("authenticamd") {
        "amd"
    } else if name.starts_with("arm") || is("qualcomm") {
        "arm"
    } else {
        "other"
    }
}

/// One look at the laptop. Shares from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub at: u64,
    pub helps: bool,
    pub memory: Option<f64>,
    pub processor: Option<f64>,
    pub drive: Option<f64>,
    pub own_mb: u64,
    pub own_share: Option<f64>,
    pub on_battery: bool,
    pub apps: u32,
    pub graphics: Option<f64>,
    /// °C at the hottest place.
    pub heat: Option<f64>,
    /// 1 is the normal speed of the processor. It can be more.
    pub speed: Option<f64>,
    pub drive_free: Option<f64>,
    /// Since Windows started.
    pub uptime_hours: Option<u64>,
}

/// Something that was found or done.
#[derive(Clone, Debug, Default)]
pub struct Thing {
    pub at: u64,
    pub what: &'static str,
    pub app: Option<String>,
    pub cause: Option<Cause>,
    pub by_itself: Option<bool>,
    pub helped: Option<bool>,
    pub place: Option<String>,
    pub lasted_ms: Option<f64>,
    /// Milliseconds of the same small task before and after.
    pub times: Option<(f64, f64)>,
    pub freed: Option<(u64, u64)>,
    /// How many apps were touched together, or how often a game stuttered.
    pub parts: Option<u32>,
    /// One more app of the same thing, so it is not counted again.
    pub also: bool,
}

/// What the record says about itself, as a line of the log. Things that were found come by their kind instead.
pub fn from_record(event: &crate::story::Event) -> Option<Thing> {
    use crate::story::What;
    let text = &event.text;
    let what = match event.what {
        What::Stutter if text.contains("answer") => "hung",
        What::Stutter => "stutter",
        What::Eased => "eased",
        What::Acted if text.contains("stands still now") => "paused",
        What::Acted if text.contains("came free") => "freed",
        What::Acted => "calmed",
        What::Undone => "undone",
        What::Left => "left-alone",
        What::Found => return None,
    };
    let lasted = text.split_once("Stood still for ").and_then(|(_, rest)| {
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        rest[number.len()..]
            .starts_with(" ms")
            .then_some(number)?
            .parse()
            .ok()
    });
    Some(Thing {
        at: event.at,
        what,
        app: event
            .apps
            .split(", ")
            .next()
            .filter(|a| !a.is_empty())
            .map(Into::into),
        cause: event.cause,
        by_itself: (event.what != What::Stutter).then_some(true),
        helped: event.times.map(|(before, after)| after < before),
        place: None,
        lasted_ms: lasted,
        times: event.times,
        ..Thing::default()
    })
}

/// How something that was found is called in the log.
pub fn found_word(kind: crate::watch::Kind) -> &'static str {
    use crate::watch::Kind;
    match kind {
        Kind::Leak => "leak",
        Kind::Objects => "objects",
        Kind::Promised => "promised",
        Kind::Drivers => "drivers",
        Kind::Graphics => "graphics",
        Kind::Runaway => "runaway",
        Kind::Grown => "grown",
        Kind::Handles => "handles",
        Kind::Copies => "copies",
        Kind::Filling => "filling",
        Kind::Device => "device",
        Kind::Charger => "charger",
        _ => "warned",
    }
}

/// Sum and number, for a middle.
type Sum = (f64, u32);

fn add(sum: &mut Sum, value: Option<f64>) {
    if let Some(value) = value.filter(|v| v.is_finite()) {
        *sum = (sum.0 + value, sum.1 + 1);
    }
}

fn percent((sum, count): Sum) -> u32 {
    whole(sum / f64::from(count.max(1)) * 100.0, 100.0)
}

fn whole(value: f64, most: f64) -> u32 {
    value.round().clamp(0.0, most) as u32
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Hour {
    /// Hours since 1970.
    hour: u64,
    helps: bool,
    minutes: BTreeSet<u8>,
    battery: BTreeSet<u8>,
    stutters: u32,
    still_ms: f64,
    /// By memory, processor, drive and heat.
    by: [u32; 4],
    hung: u32,
    crashed: u32,
    memory: Sum,
    most: f64,
    processor: Sum,
    eased: u32,
    acted: u32,
    undone: u32,
    freed_mb: u64,
    faster: Sum,
    own_mb: u64,
    own: Sum,
    mistakes: u32,
    apps: u32,
    lines: [[Sum; 12]; 3],
    things: u32,
    #[serde(default)]
    more: More,
}

/// What came later. An hour that an older Headroom kept does not have it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct More {
    graphics: Sum,
    heat: Option<f64>,
    speed: Option<f64>,
    drive_free: Option<f64>,
    uptime: Option<u64>,
    health: Option<f64>,
}

fn stamp(at: u64) -> String {
    let rest = at % 86_400;
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        crate::today::date(at, 0),
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

impl Hour {
    fn line(&self, person: &str, laptop: &Laptop) -> Option<Value> {
        if self.minutes.is_empty() || laptop.windows < 19_045 || laptop.memory_gb == 0 {
            return None;
        }
        let more = &self.more;
        let most = |n: u32, most: u32| n.min(most);
        let row = |line: &[Sum; 12]| -> Vec<u32> {
            { line.iter() }
                .filter(|s| s.1 > 0)
                .map(|s| percent(*s))
                .collect()
        };
        let stutters = most(self.stutters, 10_000);
        // Never more reasons than stutters, or the database says no.
        let mut left = stutters;
        let by = self.by.map(|n| {
            let n = n.min(left);
            left -= n;
            n
        });
        Some(json!({
            "person": person,
            "hour": stamp(self.hour * 3600),
            "version": laptop.version,
            "windows": laptop.windows,
            "memory_gb": laptop.memory_gb.min(512),
            "threads": laptop.threads.clamp(1, 512),
            "helps": self.helps,
            "minutes": self.minutes.len(),
            "stutters": stutters,
            "still_ms": whole(self.still_ms, 3_600_000.0),
            "from_memory": by[0],
            "from_processor": by[1],
            "from_drive": by[2],
            "from_heat": by[3],
            "hung": most(self.hung, 1000),
            "crashed": most(self.crashed, 1000),
            "memory_middle": percent(self.memory),
            "memory_most": whole(self.most * 100.0, 100.0),
            "processor_middle": percent(self.processor),
            "eased": most(self.eased, 10_000),
            "acted": most(self.acted, 10_000),
            "undone": most(self.undone, 10_000),
            "freed_mb": self.freed_mb.min(10_000_000),
            "faster": (self.faster.1 > 0).then(|| (self.faster.0 / f64::from(self.faster.1)).clamp(0.1, 100.0)),
            "own_mb": self.own_mb.min(10_000),
            "own_processor": (self.own.0 / f64::from(self.own.1.max(1)) * 100.0).clamp(0.0, 100.0),
            "own_errors": most(self.mistakes, 1000),
            "battery_minutes": self.battery.len(),
            "apps_open": most(self.apps, 1000),
            "line_memory": row(&self.lines[0]),
            "line_processor": row(&self.lines[1]),
            "line_drive": row(&self.lines[2]),
            "chip": (!laptop.chip.is_empty()).then_some(&laptop.chip),
            "drive_gb": laptop.drive_gb.filter(|gb| (1..=100_000).contains(gb)),
            "drive_free": more.drive_free.map(|f| whole(f * 100.0, 100.0)),
            "battery_health": more.health.map(|h| whole(h * 100.0, 120.0)),
            "uptime_hours": more.uptime.map(|h| h.min(100_000)),
            "graphics_middle": (more.graphics.1 > 0).then(|| percent(more.graphics)),
            "heat_most": more.heat.map(|c| whole(c, 130.0)),
            "clock_low": more.speed.map(|s| whole(s * 100.0, 1000.0)),
        }))
    }
}

/// What waits to be sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Post {
    /// A random number, made from nothing of the laptop.
    pub person: String,
    laptop: Laptop,
    now: Hour,
    hours: Vec<(u64, Value)>,
    things: Vec<(u64, Value)>,
    /// Second and number of the last thing, because several can happen in one second.
    last: (u64, u32),
    /// The mistake of Headroom that was written down last, so that it is not told twice.
    mistake: String,
    /// What the battery still holds, 1 as when it was new.
    #[serde(default)]
    health: Option<f64>,
    /// How full memory, processor and drive were at the last look.
    #[serde(default)]
    full: [Option<f64>; 3],
}

/// Sixteen bytes of chance in the usual way of writing them.
pub fn number(mut bytes: [u8; 16]) -> String {
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

impl Post {
    /// Goes on with what was kept, if it belongs to the same number.
    pub fn new(person: &str, laptop: Laptop, kept: &str) -> Self {
        let kept: Option<Post> = serde_json::from_str(kept).ok();
        Post {
            person: person.into(),
            laptop,
            ..kept.filter(|k| k.person == person).unwrap_or_default()
        }
    }

    pub fn text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// A new hour closes the one before.
    fn turn(&mut self, at: u64) {
        let hour = at / 3600;
        if self.now.hour == hour {
            return;
        }
        if let Some(line) = self.now.line(&self.person, &self.laptop) {
            self.hours.push((self.now.hour * 3600, line));
        }
        self.now = Hour {
            hour,
            more: More {
                health: self.health,
                ..More::default()
            },
            ..Hour::default()
        };
        self.hours
            .retain(|(then, _)| at.saturating_sub(*then) < KEPT);
        self.things
            .retain(|(then, _)| at.saturating_sub(*then) < KEPT);
        let over = self.things.len().saturating_sub(MOST);
        self.things.drain(..over);
    }

    pub fn look(&mut self, look: &Look) {
        self.turn(look.at);
        self.full = [look.memory, look.processor, look.drive].map(|v| v.filter(|v| v.is_finite()));
        let (now, minute) = (&mut self.now, (look.at % 3600 / 60) as u8);
        now.helps = look.helps;
        now.minutes.insert(minute);
        if look.on_battery {
            now.battery.insert(minute);
        }
        add(&mut now.memory, look.memory);
        add(&mut now.processor, look.processor);
        add(&mut now.own, look.own_share);
        now.most = now.most.max(look.memory.unwrap_or(0.0));
        now.own_mb = now.own_mb.max(look.own_mb);
        now.apps = now.apps.max(look.apps);
        let more = &mut now.more;
        let real = |value: Option<f64>| value.filter(|v| v.is_finite());
        add(&mut more.graphics, look.graphics);
        more.heat = more
            .heat
            .into_iter()
            .chain(real(look.heat))
            .reduce(f64::max);
        more.speed = { more.speed.into_iter() }
            .chain(real(look.speed))
            .reduce(f64::min);
        more.drive_free = real(look.drive_free).or(more.drive_free);
        more.uptime = look.uptime_hours.or(more.uptime);
        for (line, value) in { now.lines.iter_mut() }.zip([look.memory, look.processor, look.drive])
        {
            add(&mut line[usize::from(minute / 5)], value);
        }
    }

    /// It is asked once, because Windows takes a while to say it.
    pub fn battery_health(&mut self, share: f64) {
        self.health = Some(share).filter(|s| s.is_finite());
        self.now.more.health = self.health;
    }

    pub fn thing(&mut self, thing: &Thing) {
        self.turn(thing.at);
        let now = &mut self.now;
        match thing.what {
            _ if thing.also => {}
            "stutter" | "hung" => {
                now.stutters += 1;
                now.hung += u32::from(thing.what == "hung");
                now.still_ms += thing.lasted_ms.unwrap_or(0.0).max(0.0);
                match thing.cause {
                    Some(Cause::Memory) => now.by[0] += 1,
                    Some(Cause::Processor) => now.by[1] += 1,
                    Some(Cause::Drive) => now.by[2] += 1,
                    Some(Cause::Heat) => now.by[3] += 1,
                    None => {}
                }
            }
            "app-crashed" => now.crashed += 1,
            "eased" => now.eased += 1,
            "freed" | "calmed" | "paused" | "slept" => now.acted += 1,
            "undone" => now.undone += 1,
            "mistake" => now.mistakes += 1,
            _ => {}
        }
        if let Some((before, after)) = thing.times.filter(|t| t.1 > 0.0) {
            add(&mut now.faster, Some(before / after));
        }
        let mb = |bytes: u64| (bytes >> 20).min(600_000);
        if let Some((before, after)) = thing.freed {
            now.freed_mb += mb(after.saturating_sub(before));
        }
        now.things += 1;
        if now.things > MOST_AN_HOUR {
            return;
        }
        self.last = if self.last.0 == thing.at {
            (thing.at, self.last.1 + 1)
        } else {
            (thing.at, 0)
        };
        let small = |ms: f64| ms.clamp(0.0, 100_000.0);
        let line = json!({
            "person": self.person,
            "at": stamp(thing.at),
            "n": self.last.1.min(999),
            "version": self.laptop.version,
            "what": thing.what,
            "app": thing.app.as_deref().map(app_word),
            "cause": thing.cause.map(Cause::word),
            "by_itself": thing.by_itself,
            "helped": thing.helped,
            "place": thing.place.as_deref().and_then(place_word),
            "lasted_ms": thing.lasted_ms.map(|ms| whole(ms, 86_400_000.0)),
            "before_ms": thing.times.map(|t| small(t.0)),
            "after_ms": thing.times.map(|t| small(t.1)),
            "free_before_mb": thing.freed.map(|f| mb(f.0)),
            "free_after_mb": thing.freed.map(|f| mb(f.1)),
            "parts": thing.parts.map(|n| n.min(1000)),
            "memory": self.full[0].map(|v| whole(v * 100.0, 100.0)),
            "processor": self.full[1].map(|v| whole(v * 100.0, 100.0)),
            "drive": self.full[2].map(|v| whole(v * 100.0, 100.0)),
        });
        self.things.push((thing.at, line));
    }

    /// Headroom itself broke. `text` is what it wrote down about it then. True if that is new.
    pub fn broke(&mut self, at: u64, text: &str) -> bool {
        let first: String = text.chars().take(80).collect();
        if first.is_empty() || first == self.mistake {
            return false;
        }
        self.mistake = first;
        self.thing(&Thing {
            at,
            what: "mistake",
            app: Some("headroom".into()),
            place: mistake_place(text),
            ..Thing::default()
        });
        true
    }

    pub fn waits(&self) -> usize {
        self.hours.len() + self.things.len()
    }

    /// The oldest lines of one table: 0 are the hours, 1 are the things.
    pub fn letter(&self, table: usize, most: usize) -> Vec<Value> {
        let all = [&self.hours, &self.things][table.min(1)];
        all.iter()
            .take(most)
            .map(|(_, line)| line.clone())
            .collect()
    }

    /// These lines have arrived, or never will. Others may have come in the meantime.
    pub fn done(&mut self, table: usize, lines: &[Value]) {
        let all = if table == 0 {
            &mut self.hours
        } else {
            &mut self.things
        };
        all.retain(|(_, line)| !lines.contains(line));
    }
}

/// What to do after an answer of the database.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum After {
    /// They have arrived.
    Next,
    /// One line in there is not taken, so fewer at once.
    Fewer,
    /// This one line will never be taken.
    Drop,
    /// Not now.
    Later,
}

/// One line that is there already or that breaks a rule makes the database refuse the whole letter.
pub fn after(number: u32, answer: &str, lines: usize) -> After {
    match number {
        200..=299 => After::Next,
        400 | 409 | 422 if answer.contains("enough for today") => After::Later,
        400 | 409 | 422 if lines > 1 => After::Fewer,
        400 | 409 | 422 => After::Drop,
        _ => After::Later,
    }
}

/// The lines as the database wants them.
pub fn body(lines: &[Value]) -> String {
    Value::from(lines.to_vec()).to_string()
}

/// The lines as a person can read them.
pub fn plain(lines: &[Value]) -> String {
    let mut text = String::new();
    for line in lines {
        let Some(all) = line.as_object() else {
            continue;
        };
        for (name, value) in all.iter().filter(|(_, value)| !value.is_null()) {
            text += &format!("{}: {value}\r\n", name.replace('_', " "));
        }
        text += "\r\n";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post() -> Post {
        let laptop = Laptop {
            version: "0.1.0".into(),
            windows: 26_100,
            memory_gb: 8,
            threads: 12,
            chip: chip_word("Intel64 Family 6 Model 126, GenuineIntel").into(),
            drive_gb: Some(476),
        };
        Post::new(&number([7; 16]), laptop, "")
    }

    #[test]
    fn a_random_number_is_written_the_usual_way() {
        assert_eq!(number([0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }

    #[test]
    fn an_hour_becomes_one_line_when_it_is_over() {
        let mut post = post();
        let start = 1_798_600_000 / 3600 * 3600;
        post.battery_health(0.874);
        for minute in 0..60 {
            post.look(&Look {
                at: start + minute * 60,
                helps: true,
                memory: Some(0.5 + minute as f64 / 200.0),
                processor: Some(0.25),
                own_mb: 20,
                own_share: Some(0.001),
                on_battery: minute < 10,
                graphics: Some(0.2),
                heat: Some(40.0 + minute as f64 / 2.0),
                speed: Some(1.5 - minute as f64 / 100.0),
                drive_free: Some(0.25),
                uptime_hours: Some(30),
                ..Look::default()
            });
        }
        for (cause, ms) in [(Some(Cause::Memory), 400.0), (None, 300.0)] {
            post.thing(&Thing {
                at: start + 3599,
                what: "stutter",
                cause,
                lasted_ms: Some(ms),
                ..Thing::default()
            });
        }
        assert!(post.letter(0, 9).is_empty(), "the hour is not over");
        post.look(&Look {
            at: start + 3600,
            ..Look::default()
        });
        let (hours, all) = (post.letter(0, LETTER), post.letter(1, LETTER));
        assert_eq!(hours.len(), 1);
        let line = &hours[0];
        assert_eq!(line["minutes"], 60);
        assert_eq!(line["battery_minutes"], 10);
        assert_eq!(line["stutters"], 2);
        assert_eq!(
            (&line["chip"], &line["drive_gb"]),
            (&json!("intel"), &json!(476))
        );
        assert_eq!(
            (&line["drive_free"], &line["uptime_hours"]),
            (&json!(25), &json!(30))
        );
        assert_eq!(
            (&line["battery_health"], &line["graphics_middle"]),
            (&json!(87), &json!(20))
        );
        assert_eq!(
            (&line["heat_most"], &line["clock_low"]),
            (&json!(70), &json!(91))
        );
        assert_eq!(line["from_memory"], 1);
        assert_eq!(line["still_ms"], 700);
        assert_eq!(line["memory_most"], 80);
        assert_eq!(line["line_memory"].as_array().map(Vec::len), Some(12));
        assert_eq!(line["line_drive"].as_array().map(Vec::len), Some(0));
        assert_eq!((&all[0]["n"], &all[1]["n"]), (&json!(0), &json!(1)));
        assert!(plain(&hours).contains("stutters: 2\r\n"));
        post.done(0, &hours);
        post.done(1, &all[..1]);
        assert_eq!(post.waits(), 1, "only what has arrived is gone");
    }

    #[test]
    fn what_the_laptop_does_not_say_stays_empty() {
        let mut post = post();
        let start = 1_798_600_000 / 3600 * 3600;
        for at in [start, start + 3600] {
            post.look(&Look {
                at,
                ..Look::default()
            });
        }
        let line = &post.letter(0, 1)[0];
        for name in [
            "battery_health",
            "uptime_hours",
            "graphics_middle",
            "heat_most",
            "clock_low",
            "drive_free",
        ] {
            assert!(line[name].is_null(), "{name}");
        }
    }

    #[test]
    fn only_the_maker_of_the_processor_is_told() {
        assert_eq!(
            chip_word("AMD64 Family 25 Model 80 Stepping 0, AuthenticAMD"),
            "amd"
        );
        assert_eq!(
            chip_word("ARMv8 (64-bit) Family 8 Model 1, Qualcomm"),
            "arm"
        );
        assert_eq!(chip_word(""), "other");
    }

    #[test]
    fn what_an_older_headroom_kept_is_still_sent() {
        let mut one = post();
        one.thing(&Thing {
            at: 1_798_600_000,
            what: "opened",
            ..Thing::default()
        });
        let mut kept: Value = serde_json::from_str(&one.text().expect("text")).expect("json");
        let all = kept.as_object_mut().expect("an object");
        all.remove("health");
        for (part, name) in [("now", "more"), ("laptop", "chip"), ("laptop", "drive_gb")] {
            let part = all[part].as_object_mut().expect("an object");
            assert!(part.remove(name).is_some(), "{name}");
        }
        let kept = kept.to_string();
        assert_eq!(Post::new(&one.person, one.laptop.clone(), &kept).waits(), 1);
    }

    #[test]
    fn a_line_that_is_refused_never_holds_up_the_others() {
        assert_eq!(after(201, "", 9), After::Next);
        assert_eq!(after(409, "", 9), After::Fewer);
        assert_eq!(after(409, "", 1), After::Drop);
        assert_eq!(after(400, "enough for today", 1), After::Later);
        assert_eq!(after(500, "", 1), After::Later);
    }

    #[test]
    fn no_private_word_can_leave() {
        assert_eq!(app_word("WINWORD.EXE"), "word");
        assert_eq!(app_word("my secret diary"), "other");
        assert_eq!(place_word("home").as_deref(), Some("home"));
        for bad in ["", "My page", "c:\\users\\me", "hello world", "x.rs:123456"] {
            assert_eq!(place_word(bad), None, "{bad}");
        }
        let said = "Headroom 0.1.0, 2026-12-30: panicked at crates\\headroom\\src\\app.rs:120:9:\nC:\\Users\\Me\\a.txt";
        assert_eq!(mistake_place(said).as_deref(), Some("app.rs:120"));
        let mut post = post();
        post.thing(&Thing {
            at: 1_798_600_000,
            what: "page",
            app: Some("my secret diary".into()),
            place: Some("C:\\Users\\Me".into()),
            ..Thing::default()
        });
        let text = post.text().expect("text");
        assert!(
            !text.contains("secret") && !text.contains("Users"),
            "{text}"
        );
    }

    #[test]
    fn a_line_says_how_full_it_was_then_and_one_more_app_is_not_counted_twice() {
        let mut post = post();
        let at = 1_798_600_000;
        for (second, memory) in [(0, 0.5), (10, 0.9)] {
            post.look(&Look {
                at: at + second,
                memory: Some(memory),
                ..Look::default()
            });
        }
        for (app, also) in [("opera", false), ("antigravity", true)] {
            post.thing(&Thing {
                at: at + 11,
                what: "calmed",
                app: Some(app.into()),
                parts: Some(2),
                also,
                ..Thing::default()
            });
        }
        assert_eq!(post.now.acted, 1);
        let line = |n: usize| &post.things[n].1;
        assert_eq!(line(0)["memory"], 90, "not the middle of the hour");
        assert_eq!(
            (&line(1)["app"], &line(1)["parts"]),
            (&json!("antigravity"), &json!(2))
        );
    }

    #[test]
    fn what_waits_survives_a_restart_and_belongs_to_one_number() {
        let mut one = post();
        one.thing(&Thing {
            at: 1_798_600_000,
            what: "opened",
            ..Thing::default()
        });
        let kept = one.text().expect("text");
        assert_eq!(Post::new(&one.person, one.laptop.clone(), &kept).waits(), 1);
        assert_eq!(Post::new("other", one.laptop.clone(), &kept).waits(), 0);
        for _ in 0..500 {
            one.thing(&Thing {
                at: 1_798_600_001,
                what: "page",
                ..Thing::default()
            });
        }
        assert_eq!(one.waits(), MOST_AN_HOUR as usize);
    }
}
