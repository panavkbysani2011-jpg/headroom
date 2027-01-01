//! The user's choices, in one small file.

use headroom_core::{
    auto::{Eager, Rules},
    notices::{Notice, Told},
    routine::{MOST, Routine},
    smooth::Cause,
};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Windows,
    Paper,
    Ink,
    Classic,
    Pulse,
    /// Worked out from the person's own background colour.
    Own,
}

impl Look {
    pub const ALL: [Look; 6] = [
        Look::Windows,
        Look::Paper,
        Look::Ink,
        Look::Classic,
        Look::Pulse,
        Look::Own,
    ];
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    /// What the look uses.
    #[default]
    Look,
    Square,
    Soft,
    Round,
}

impl Corners {
    pub const ALL: [Corners; 4] = [
        Corners::Look,
        Corners::Square,
        Corners::Soft,
        Corners::Round,
    ];
}

/// The page that opens when the window is opened for the first time after a start.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FirstPage {
    #[default]
    Home,
    Autopilot,
    Apps,
}

impl FirstPage {
    pub const ALL: [FirstPage; 3] = [FirstPage::Home, FirstPage::Autopilot, FirstPage::Apps];
}

/// Window position in screen pixels, size in unscaled pixels.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: f32,
    pub height: f32,
}

/// All come with Windows, except Geist, which is inside Headroom.
pub const FONTS: [&str; 5] = ["Geist", "Segoe UI", "Verdana", "Georgia", "Comic Sans MS"];
pub const TEXT_SIZES: [u32; 3] = [100, 115, 130];
pub const SPACINGS: [u32; 3] = [75, 100, 125];
pub const SPACE_ALERTS: [u32; 3] = [0, 20, 50];
pub const SPEEDS: [u32; 3] = [1, 2, 5];

/// Programs that build or run other programs. For most people a busy one is a problem, for these it is their work.
const BUILDERS: [&str; 22] = [
    "cargo",
    "rustc",
    "rust-analyzer",
    "cl",
    "link",
    "msbuild",
    "clang",
    "clang-cl",
    "gcc",
    "g++",
    "cc1plus",
    "ld",
    "ninja",
    "cmake",
    "go",
    "java",
    "javac",
    "gradle",
    "node",
    "python",
    "docker",
    "vmmemwsl",
];

/// Of those, the ones that can stand still for a while without losing a connection or their work.
const CAN_WAIT: [&str; 12] = [
    "rustc",
    "cl",
    "link",
    "clang",
    "clang-cl",
    "gcc",
    "g++",
    "cc1plus",
    "ld",
    "javac",
    "build_script_build",
    "clippy-driver",
];

/// The first letter or digit in this text, as a capital one. Empty if there is none.
pub fn one_letter(text: &str) -> String {
    let mut letters = text.chars().filter(char::is_ascii_alphanumeric);
    letters
        .next()
        .map_or_else(String::new, |c| c.to_ascii_uppercase().to_string())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    /// "#RRGGBB", or empty for the look's own colour.
    pub accent: String,
    pub font: String,
    /// Percent.
    pub text_size: u32,
    /// "#RRGGBB", used by the Own look.
    pub background: String,
    /// Distances, in percent.
    pub spacing: u32,
    pub corners: Corners,
    pub strong_lines: bool,
    /// Seconds between readings.
    pub every: u32,
    pub less_movement: bool,
    pub advanced: bool,
    /// This person builds programs: the tools for that are never slowed down.
    pub coder: bool,
    pub hide_sidebar: bool,
    pub sidebar_right: bool,
    /// Help without a click when the laptop stutters. The first start asks, and it is never carried to another laptop.
    pub automatic: bool,
    pub eager: Eager,
    /// One silent message when automatic help made a difference, at most once an hour.
    pub say_help: bool,
    /// Act when trouble is coming, not only when it is there. Only together with `automatic`.
    pub ahead: bool,
    /// Which troubles automatic help may do something about. Only together with `automatic`.
    pub help_processor: bool,
    pub help_memory: bool,
    pub help_drive: bool,
    pub help_heat: bool,
    /// Pause an app that fills the memory, before the laptop stands still. Only together with `automatic`.
    pub help_pause: bool,
    /// Let browsers sleep that nobody looked at for ten minutes. Only together with `automatic`.
    pub sleep_browsers: bool,
    /// Open an app a little before the person usually does. Only together with `automatic`.
    pub open_early: bool,
    /// Without the charger, let apps in the background work economically. Only together with `automatic`.
    pub save_power: bool,
    /// Move old temporary files away every week, while nobody uses the laptop. Only together with `automatic`.
    pub auto_clean: bool,
    /// When that was last done, in seconds since 1970.
    pub last_clean: u64,
    /// Startup apps that Headroom opens a little later than Windows would. Stays on this laptop.
    pub delayed: Vec<String>,
    /// Apps that are never touched. Stays on this laptop, because it names apps.
    pub protected: Vec<String>,
    /// Apps that stand still while they are in the background. Stays on this laptop.
    pub pausing: Vec<String>,
    /// Windows, Alt and a letter work in every program.
    pub slow_key: bool,
    /// The letters for: it is slow right now, free memory, open Headroom. An empty one is not used.
    pub key_letters: [String; 3],
    /// The one for the emergency window. Not in the list above, because older settings have three there.
    pub help_letter: String,
    /// The one for the small window with the memory.
    pub quick_letter: String,
    /// A click on the icon next to the clock opens the small window, not the large one.
    pub quick_click: bool,
    /// "When this is so, do that." Stays on this laptop, because the rules name apps.
    pub own_rules: Vec<Routine>,
    /// The power mode before a rule changed it, and the one it set. One for the charger and one for the battery.
    pub rule_power_charger: Option<(u8, u8)>,
    pub rule_power_battery: Option<(u8, u8)>,
    /// Which parts Home shows: the rest of the laptop, what fills the memory, automatic help.
    pub home: [bool; 3],
    /// Seldom messages through Windows.
    pub messages: bool,
    /// The kinds that the person does not want to hear about.
    pub muted: Vec<Notice>,
    /// Steps of "Set up this laptop" that the person marked as done. Stays on this laptop.
    pub set_up: Vec<String>,
    /// The page that opens first.
    pub first_page: FirstPage,
    /// Say when less than this many GB are free. 0 means only when the drive is almost full.
    pub space_alert: u32,
    pub watch_startup: bool,
    /// The icon next to the clock shows how full the memory is.
    pub live_icon: bool,
    /// It shows how full the memory is as a number.
    pub icon_number: bool,
    /// Apps that started with Windows when the person last looked. Stays on this laptop.
    pub known_startup: Vec<String>,
    /// Those that were off, so that one that switches itself on again is noticed.
    pub off_startup: Vec<String>,
    /// The same for the places that Task Manager does not show, and what disappeared from there.
    pub known_hidden: Vec<String>,
    pub gone_hidden: Vec<String>,
    /// One line of readings a minute, for up to 7 days.
    pub long_recording: bool,
    /// The power mode before Headroom changed it, and when. One for the charger and one for the battery.
    pub power_charger: Option<(u8, u64)>,
    pub power_battery: Option<(u8, u64)>,
    /// Writes down which app is in front. Off until the person turns it on, and never carried to another laptop.
    pub remember_switches: bool,
    /// Numbers go to the maker once an hour. Off until the person has finished the page that shows it,
    /// where the switch is on beforehand. Never carried to another laptop.
    pub sharing: bool,
    /// Sharing was switched off while installing. Then the page that shows it starts with the switch off.
    pub declined: bool,
    /// The random number under which they are sent. It stays after a no, so that what was sent can still be deleted.
    pub log_number: String,
    /// What this laptop is used for: school, games, pictures, code, browsing.
    pub uses: [bool; 5],
    /// The message about the tray has been shown.
    pub close_explained: bool,
    /// The walkthrough has been finished or skipped.
    pub toured: bool,
    /// Which pages are opened most, so that Home shows what this person comes for. Stays on this laptop.
    pub visits: Vec<headroom_core::mine::Visit>,
    /// Messages sent in the last week.
    pub told: Vec<Told>,
    /// The newest Headroom that a message was about, so that it comes once.
    pub told_newer: String,
    pub place: Option<Place>,
}

/// One choice for all of automatic help: gentle, balanced, strong. When it steps in, and then in the order of
/// `Settings::helps`.
const AMOUNTS: [(Eager, [bool; 9]); 3] = [
    (
        Eager::Late,
        [false, true, true, true, true, false, false, false, false],
    ),
    (
        Eager::Normal,
        [true, true, true, true, true, true, false, true, false],
    ),
    (Eager::Early, [true; 9]),
];

impl Settings {
    /// Acting ahead, and then each kind of help as the page lists them.
    pub fn helps(&mut self) -> [&mut bool; 9] {
        [
            &mut self.ahead,
            &mut self.help_processor,
            &mut self.help_memory,
            &mut self.help_drive,
            &mut self.help_heat,
            &mut self.help_pause,
            &mut self.open_early,
            &mut self.save_power,
            &mut self.sleep_browsers,
        ]
    }

    /// Which of the three it is. `None` is a mix of the person's own.
    pub fn amount(&self) -> Option<usize> {
        let now = (self.eager, self.clone().helps().map(|on| *on));
        AMOUNTS.iter().position(|amount| *amount == now)
    }

    pub fn choose_amount(&mut self, index: usize) {
        if let Some((eager, helps)) = AMOUNTS.get(index) {
            self.eager = *eager;
            for (to, on) in self.helps().into_iter().zip(helps) {
                *to = *on;
            }
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::Windows,
            accent: String::new(),
            font: FONTS[0].into(),
            text_size: 100,
            background: "#1E2A38".into(),
            spacing: 100,
            corners: Corners::Look,
            strong_lines: false,
            every: 2,
            less_movement: false,
            advanced: false,
            coder: false,
            hide_sidebar: false,
            sidebar_right: false,
            automatic: true,
            eager: Eager::Normal,
            say_help: false,
            ahead: true,
            help_processor: true,
            help_memory: true,
            help_drive: true,
            help_heat: true,
            help_pause: true,
            // Messages in a browser come later while it sleeps. So the person says yes first.
            sleep_browsers: false,
            // Opening apps nobody asked for would surprise most people. The first start asks.
            open_early: false,
            save_power: true,
            auto_clean: true,
            last_clean: 0,
            delayed: Vec::new(),
            protected: Vec::new(),
            pausing: Vec::new(),
            slow_key: true,
            key_letters: ["H".into(), String::new(), String::new()],
            help_letter: "E".into(),
            quick_letter: "C".into(),
            quick_click: true,
            own_rules: Vec::new(),
            rule_power_charger: None,
            rule_power_battery: None,
            home: [true; 3],
            messages: true,
            muted: Vec::new(),
            set_up: Vec::new(),
            first_page: FirstPage::Home,
            space_alert: 0,
            watch_startup: true,
            live_icon: true,
            icon_number: false,
            known_startup: Vec::new(),
            off_startup: Vec::new(),
            known_hidden: Vec::new(),
            gone_hidden: Vec::new(),
            long_recording: false,
            power_charger: None,
            power_battery: None,
            remember_switches: false,
            sharing: false,
            declined: false,
            log_number: String::new(),
            uses: [false; 5],
            close_explained: false,
            toured: false,
            visits: Vec::new(),
            told: Vec::new(),
            told_newer: String::new(),
            place: None,
        }
    }
}

impl Settings {
    /// Keeps what is about this laptop and this person's progress, not a choice on the Settings page.
    fn keeping(self, own: &Self) -> Self {
        Settings {
            close_explained: own.close_explained,
            toured: own.toured,
            told: own.told.clone(),
            told_newer: own.told_newer.clone(),
            remember_switches: own.remember_switches,
            sharing: own.sharing,
            declined: own.declined,
            log_number: own.log_number.clone(),
            uses: own.uses,
            visits: own.visits.clone(),
            known_startup: own.known_startup.clone(),
            off_startup: own.off_startup.clone(),
            known_hidden: own.known_hidden.clone(),
            gone_hidden: own.gone_hidden.clone(),
            long_recording: own.long_recording,
            power_charger: own.power_charger,
            power_battery: own.power_battery,
            automatic: own.automatic,
            last_clean: own.last_clean,
            delayed: own.delayed.clone(),
            protected: own.protected.clone(),
            pausing: own.pausing.clone(),
            own_rules: own.own_rules.clone(),
            rule_power_charger: own.rule_power_charger,
            rule_power_battery: own.rule_power_battery,
            set_up: own.set_up.clone(),
            place: own.place,
            ..self
        }
    }

    /// 0 simple, 1 numbers, 2 numbers for somebody who builds programs.
    pub fn level(&self) -> i32 {
        match (self.advanced, self.coder) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }

    pub fn set_level(&mut self, level: i32) {
        (self.advanced, self.coder) = (level > 0, level == 2);
    }

    pub fn rules(&self) -> Rules {
        let mut protected = self.protected.clone();
        if self.coder {
            protected.extend(BUILDERS.map(String::from));
        }
        // What the person protected by hand is never touched, whatever happens.
        let builds = { CAN_WAIT.iter().map(|b| b.to_string()) }
            .filter(|b| self.coder && !self.protected.contains(b))
            .collect();
        Rules {
            // Nothing happens by itself before the first questions are over.
            on: self.automatic && self.toured,
            eager: self.eager,
            ahead: self.ahead,
            skip: [
                (self.help_processor, Cause::Processor),
                (self.help_memory, Cause::Memory),
                (self.help_drive, Cause::Drive),
                (self.help_heat, Cause::Heat),
            ]
            .into_iter()
            .filter_map(|(on, cause)| (!on).then_some(cause))
            .collect(),
            protected,
            builds,
            pausing: self.pausing.clone(),
            pause: self.help_pause,
            sleep: self.sleep_browsers,
            ready: self.open_early,
            save: self.save_power,
            // The reading thread knows the size of the laptop and sets it.
            fit: Default::default(),
        }
    }

    /// What "Reset settings" gives. Protected apps stay protected.
    pub fn reset(&self) -> Self {
        Settings {
            remember_switches: false,
            long_recording: false,
            automatic: true,
            ..Settings::default().keeping(self)
        }
    }

    /// Anything the app does not know goes back to its default, so a file edited by hand is harmless.
    fn checked(mut self) -> Self {
        let usual = Settings::default();
        if !FONTS.contains(&self.font.as_str()) {
            self.font = usual.font;
        }
        if !TEXT_SIZES.contains(&self.text_size) {
            self.text_size = usual.text_size;
        }
        if !SPACE_ALERTS.contains(&self.space_alert) {
            self.space_alert = usual.space_alert;
        }
        if !SPACINGS.contains(&self.spacing) {
            self.spacing = usual.spacing;
        }
        if headroom_core::colour::parse_colour(&self.background).is_none() {
            self.background = usual.background;
        }
        for letter in &mut self.key_letters {
            *letter = one_letter(letter);
        }
        self.help_letter = one_letter(&self.help_letter);
        self.quick_letter = one_letter(&self.quick_letter);
        // Somebody may have given this letter to another line before the small window existed.
        if self.key_letters.contains(&self.quick_letter) || self.help_letter == self.quick_letter {
            self.quick_letter.clear();
        }
        self.own_rules.truncate(MOST);
        if !SPEEDS.contains(&self.every) {
            self.every = usual.every;
        }
        if headroom_core::colour::parse_colour(&self.accent).is_none() {
            self.accent = usual.accent;
        }
        self
    }

    /// The choices as text for another laptop, without the window place.
    pub fn to_share(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(&self.clone().keeping(&Settings::default()))
    }

    /// Reads a shared file. None if it is not a Headroom settings file.
    pub fn from_shared(text: &str, own: &Self) -> Option<Self> {
        let table: toml::Table = toml::from_str(text).ok()?;
        if !table.contains_key("look") {
            return None;
        }
        let new: Settings = toml::from_str(text).ok()?;
        Some(new.checked().keeping(own))
    }
}

/// Every file Headroom ever makes in its folder. Removing it deletes these and nothing else.
pub const FILES: [&str; 20] = [
    "log-waiting.json",
    "log-sent.txt",
    "answer.txt",
    "account.bin",
    "crash.txt",
    "asked.txt",
    "asked.old",
    "starting.txt",
    "settings.toml",
    "settings.new",
    "settings.damaged.toml",
    "journal.db",
    "journal.db-journal",
    "journal.db-wal",
    "journal.db-shm",
    "trace.txt",
    "journal.damaged.db",
    "blind-test.csv",
    "app-switches.csv",
    "readings.csv",
];

/// `HEADROOM_DATA` replaces the folder, so the check script never touches the real settings.
pub fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        // Windows uses the numbers of programs again, so a folder of an older run may stand there, with its settings.
        static FRESH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let own = FRESH.get_or_init(|| {
            let folder = format!("headroom-test-{}", std::process::id());
            let own = std::env::temp_dir().join(folder);
            // Not there is the usual case.
            let _ = fs::remove_dir_all(&own);
            own
        });
        return Some(own.clone());
    }
    std::env::var_os("HEADROOM_DATA")
        .map(PathBuf::from)
        .or_else(headroom_win::store_folder)
        .or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Headroom")))
}

fn file() -> Option<PathBuf> {
    Some(folder()?.join("settings.toml"))
}

/// The settings, and true if the file could not be understood. That file is kept under another name.
pub fn load_or_repair() -> (Settings, bool) {
    let Some(path) = file() else {
        return (Settings::default(), false);
    };
    let damaged = fs::read(&path).is_ok_and(|bytes| {
        String::from_utf8(bytes).map_or(true, |text| toml::from_str::<Settings>(&text).is_err())
    });
    if damaged {
        // Without a copy the app still opens with the usual settings.
        let _ = fs::copy(&path, path.with_extension("damaged.toml"));
    }
    (load(), damaged)
}

/// What Headroom did wrong last, if it ever ended because of a mistake of its own.
fn mistake() -> Option<PathBuf> {
    Some(folder()?.join("crash.txt"))
}

pub fn last_mistake() -> Option<String> {
    let text = fs::read_to_string(mistake()?).ok()?;
    // A person reads it before giving it to anyone.
    Some(text.chars().take(600).collect())
}

/// Writes down where Headroom made a mistake, just before it ends because of it. Otherwise nobody could repair it.
pub fn note_mistakes() {
    std::panic::set_hook(Box::new(|what| {
        let Some(path) = mistake() else { return };
        let text = format!(
            "Headroom {}, {}: {what}",
            env!("CARGO_PKG_VERSION"),
            headroom_win::local_time()
        );
        // Nothing more can be done for it now.
        let _ = fs::write(path, text);
    }));
}

fn starting() -> Option<PathBuf> {
    Some(folder()?.join("starting.txt"))
}

/// Notes that Headroom starts. True if it ended badly right after the last two starts. Then it should change nothing by
/// itself, because it may be the reason.
pub fn begin() -> bool {
    let Some(path) = starting() else {
        return false;
    };
    let before: u32 = fs::read_to_string(&path)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0);
    // Without the note there is only no safe start.
    let _ = fs::create_dir_all(path.parent().unwrap_or(&path));
    let _ = fs::write(&path, (before + 1).min(9).to_string());
    before >= 2
}

/// It has run for a while, or it was closed as it should be.
pub fn settled() {
    if let Some(path) = starting() {
        // Missing already is fine.
        let _ = fs::remove_file(path);
    }
}

/// A missing or damaged file gives the defaults: settings must never stop the app from opening.
pub fn load() -> Settings {
    file()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| toml::from_str::<Settings>(&text).ok())
        .unwrap_or_default()
        .checked()
}

/// Writes a new file first and then swaps it in, so a power cut cannot leave half a file.
pub fn save(settings: &Settings) -> io::Result<()> {
    let path = file().ok_or_else(|| io::Error::other("no settings folder"))?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = toml::to_string(settings).map_err(io::Error::other)?;
    let fresh = path.with_extension("new");
    fs::write(&fresh, text)?;
    fs::rename(fresh, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_choice_sets_all_of_automatic_help() {
        let mut own = Settings::default();
        assert_eq!(own.amount(), Some(1), "new laptops begin balanced");
        for index in [0, 2, 1] {
            own.choose_amount(index);
            assert_eq!(own.amount(), Some(index));
        }
        assert!(own == Settings::default(), "and nothing else changed");
        own.help_heat = false;
        assert_eq!(own.amount(), None, "a mix of their own");
        own.choose_amount(7);
        assert_eq!(own.amount(), None);
    }

    #[test]
    fn two_bad_starts_make_the_next_one_careful() {
        settled();
        assert!(!begin() && !begin());
        assert!(begin(), "twice it did not get far");
        settled();
        assert!(!begin());
        settled();
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            look: Look::Ink,
            advanced: true,
            place: Some(Place {
                x: -5,
                y: 7,
                width: 960.0,
                height: 640.0,
            }),
            ..Default::default()
        };
        let text = toml::to_string(&settings).expect("writes");
        assert_eq!(toml::from_str::<Settings>(&text).expect("reads"), settings);
    }

    #[test]
    fn old_files_with_missing_or_extra_lines_still_open() {
        let read: Settings = toml::from_str("advanced = true\nsomething_old = 3").expect("reads");
        assert!(read.advanced && read.look == Look::Windows);
    }

    #[test]
    fn reset_keeps_what_is_not_on_the_page() {
        let before = Settings {
            look: Look::Paper,
            close_explained: true,
            remember_switches: true,
            ..Default::default()
        };
        let after = before.reset();
        assert!(!after.remember_switches);
        assert!(after.close_explained && after.look == Look::Windows);
    }

    #[test]
    fn a_shared_file_brings_choices_but_not_the_window_place() {
        let place = Some(Place {
            x: 1,
            y: 2,
            width: 900.0,
            height: 600.0,
        });
        let theirs = Settings {
            look: Look::Pulse,
            accent: "#0B57B8".into(),
            remember_switches: true,
            place,
            ..Default::default()
        };
        let text = theirs.to_share().expect("writes");
        assert!(!text.contains("width"), "{text}");
        let own = Settings {
            toured: true,
            ..Default::default()
        };
        let read = Settings::from_shared(&text, &own).expect("reads");
        assert!(
            !read.remember_switches,
            "a file can never turn the record on"
        );
        assert!(read.look == Look::Pulse && read.toured && read.place.is_none());
        assert_eq!(Settings::from_shared("name = \"other app\"", &own), None);
        assert_eq!(Settings::from_shared("not a settings file", &own), None);
    }

    #[test]
    fn odd_values_go_back_to_the_defaults() {
        let text = "look = \"ink\"\nfont = \"Wingdings\"\ntext_size = 9000\nevery = 0\nspacing = 7\nbackground = \"x\"\naccent = \"red\"";
        let read = Settings::from_shared(text, &Settings::default()).expect("reads");
        assert_eq!(
            read,
            Settings {
                look: Look::Ink,
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_build_may_wait_unless_the_person_protected_it() {
        let mut own = Settings::default();
        assert!(
            own.rules().builds.is_empty(),
            "only for people who write code"
        );
        own.set_level(2);
        let rules = own.rules();
        assert!(
            rules.builds.iter().any(|b| b == "rustc")
                && rules.protected.iter().any(|p| p == "rustc")
        );
        assert!(
            !rules.builds.iter().any(|b| b == "node"),
            "it may be a server"
        );
        own.protected.push("rustc".into());
        assert!(!own.rules().builds.iter().any(|b| b == "rustc"));
    }
}
