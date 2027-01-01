//! Joins the readings, the settings and the window.

use crate::{
    charts,
    doctor::{self, Kind, News, Post},
    keeper::{self, Order, Smooth},
    kit::{self, Record},
    letters, look,
    sampler::{self, Ask, Readings, Wish},
    settings::{
        self, Corners, FONTS, FirstPage, Look, Place, SPACE_ALERTS, SPACINGS, SPEEDS, Settings,
        TEXT_SIZES,
    },
    tasks::{self, Job, Kind as Task, Line},
    tray::Face,
    trial,
    ui::{
        AppRow, ChangeRow, Changes, Charts, CheckRow, Clean, CleanPhase, DayBar, DaysRow, Doctor,
        DriveRow, FactRow, FileRow, HeapRow, HiddenRow, LearnedRow, LineRow, Live, Main, MapRow,
        MessageRow, Options, Page, Phase, Question, ReadingRow, Report, ReportPhase, ServiceRow,
        StartRow, Startup, Status, StepRow, Swatch, Theme, Tools, TopicRow, Trial, TrialPhase,
        TrialRow, VolumeRow,
    },
    watchdog,
};
pub use headroom_core::duration_text;
use headroom_core::{
    self as core, App, Memory, Process,
    auto::{Eager, Rules},
    changes::{Entry, How, State as ChangeState},
    checkup::{self, BatteryWear, Check, DriveHealth, Facts, Level, Topic},
    diagnose::{self, Action, Answer, Look as Seen},
    history::{self, History, Series, speed_text},
    notices,
    pace::{self, Pace, Why},
    readings::{About, Reading, Unit},
    receipt::{self, Rest, Room},
    records::Trouble,
    size_text, topics,
    trial::{Done, Pick, Round},
};
use headroom_win::{Snapshot, Switches};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

/// The reading that both the processor and the battery page show.
const CHIP_POWER: &str = "Power of the processor chip";
const STARTUP_EVERY: Duration = Duration::from_secs(6 * 3600);
/// Apps that start later wait at least this long, and at most that long.
const LATER: (Duration, Duration) = (Duration::from_secs(60), Duration::from_secs(300));
const WHISPER: Duration = Duration::from_secs(3600);
/// After that the message about full memory is no news any more.
const ALARM_OLD: Duration = Duration::from_secs(120);
/// How long automatic help rests after two bad starts.
const CAREFUL: Duration = Duration::from_secs(86_400);
const TOP: usize = 5;
/// So many of them are on Home.
const BIGGEST: usize = 4;
const MOST_LEARNED: usize = 10;
/// Lines on the History page.
/// Letters of an answer in the report.
const LONGEST_ANSWER: usize = 500;
const MOST_LINES: usize = 100;
/// From closing the window until its memory is given back.
const REST_AFTER: Duration = Duration::from_secs(20);
const TOAST: Duration = Duration::from_secs(10);
/// A graph with fewer seconds between two readings has no hole.
const HOLE: f64 = 6.0;
/// A shared settings file is a few lines. Anything larger is not one.
const LARGEST_SETTINGS: u64 = 64 * 1024;

/// Days of numbers before anything is said about habits.
const DAYS_KNOWN: usize = 3;
/// Programs that come and go, as when code is built, would otherwise be asked for all the time.
const NAMES_REST: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct State {
    pub settings: Settings,
    /// The last page before the one for reports.
    came_from: String,
    /// The small window, while it is open.
    pub quick: Option<crate::quick::Open>,
    /// Apps that were asked for the name their maker gave them, and when that was done last.
    named: std::collections::BTreeSet<String>,
    names_asked: Option<Instant>,
    /// The app that Home names while memory is nearly full.
    culprit: RefCell<core::named::Named>,
    /// What each app had read and written, and when. Only kept while the Storage page is open.
    carried: Option<(Instant, Carried)>,
    pub kit: kit::Kit,
    pub watchdog: watchdog::Page,
    pub past: crate::past::Page,
    pub growth: crate::growth::Page,
    pub routines: crate::routines::Page,
    pub home: crate::home::Page,
    /// The last half hour in words.
    pub last: crate::just::Last,
    pub develop: crate::develop::Page,
    /// What the apps did today, and in the last seven days.
    pub did: [Vec<headroom_core::today::Did>; 2],
    pub crashes: crate::crashes::Page,
    pub options: crate::options::Page,
    pub deeper: crate::deeper::Page,
    pub network: crate::network::Page,
    pub begin: crate::begin::Page,
    pub hands: crate::hands::Page,
    pub asking: crate::asking::Page,
    pub whole: crate::whole::Page,
    /// For the answers in the box on Home.
    pub asking_memory: Option<Memory>,
    pub battery: Option<core::checkup::Battery>,
    pub uptime: Option<u64>,
    /// How likely lag is, and why.
    pub risk: (f64, String),
    pub expects: Vec<(String, f64)>,
    pub warned: (f64, f64),
    /// How often automatic help made room so far, to mark each time once.
    made: u64,
    /// Files are in danger, by what Windows wrote down since the start.
    danger: Option<Trouble>,
    /// Automatic help rests until then.
    paused: Option<Instant>,
    /// What was asked with a key or in the menu of the icon, and its answer, until it was said.
    answer: Option<(&'static str, String)>,
    /// Memory is being freed for somebody who may not see the window.
    free_asked: bool,
    keys: Vec<headroom_win::Key>,
    /// Says at once which app comes to the front.
    front: Option<headroom_win::FrontWatch>,
    troubled: Option<headroom_win::RecordWatch>,
    /// The app everything else waits for.
    pub first: Option<String>,
    /// The app whose end the person waits for, and the message when it has come.
    pub waits: Option<String>,
    done: Option<String>,
    /// What automatic help has just done, for one message, and when the last one was sent.
    kicked: Option<String>,
    /// Which app fills the memory, until it was said or is old.
    alarm: Option<(String, Instant)>,
    whispered: Option<Instant>,
    /// Until when the apps that start later may still wait.
    later: Option<Instant>,
    record: Option<Record>,
    /// When the startup apps were last looked at, and the names of those that are new.
    startup_read: Option<Instant>,
    pub new_startup: Vec<String>,
    /// Those of them that were known but switched off.
    back_startup: Vec<String>,
    /// The last look at the places that Task Manager does not show, and whether the person asked for it.
    hidden: Option<headroom_win::Hidden>,
    hidden_asked: bool,
    /// The entries on screen: the file to show, and what to switch.
    hidden_rows: Vec<(String, Option<core::startup::Item>)>,
    fresh_hidden: core::hidden::Fresh,
    /// The settings before a reset or a loaded file, for Undo.
    before: Option<Settings>,
    asks: Option<Sender<Ask>>,
    /// Names of apps that are calm now, in small letters.
    pub calm: Vec<String>,
    changes: Vec<Entry>,
    /// Apps that save power without the charger, and the watts with and without.
    saves: (Vec<String>, Option<(f64, f64)>),
    /// The other lines of History: startup apps and moved files.
    lines: Vec<Line>,
    /// What the last look found.
    found: Vec<headroom_win::Found>,
    pub items: Vec<core::startup::Item>,
    task_news: Arc<std::sync::Mutex<std::collections::VecDeque<tasks::News>>>,
    stop_look: Arc<AtomicBool>,
    /// Tests look here for what would have been done.
    #[cfg(test)]
    pub jobs: Vec<Job>,
    wish: Option<Wish>,
    processes: Vec<Process>,
    sampled: Option<f64>,
    pub apps: Vec<App>,
    readings: core::readings::Readings,
    pub wear: Option<BatteryWear>,
    drive_health: Option<Vec<DriveHealth>>,
    speed: Option<u32>,
    pub theme: Option<Theme>,
    pub space: Option<(u64, u64)>,
    pub connected: Option<bool>,
    /// How full the battery is, 0 to 1, while no charger is in.
    pub charge: Option<f64>,
    pub draining: Option<bool>,
    weak_charger: (headroom_core::battery::Weak, bool),
    /// The last message through Windows, for a click on it.
    said: Option<notices::Notice>,
    /// For the icon: how full the memory is, in steps, and whether something is under pressure.
    /// Share of the memory in use, and whether something is under pressure.
    icon: Option<(f64, bool)>,
    switches: Option<Switches>,
    toast: slint::Timer,
    check: Running,
    /// The rules the reading thread knows.
    rules: Option<Rules>,
    test: Test,
}

impl State {
    pub fn asks(&self) -> Option<&Sender<Ask>> {
        self.asks.as_ref()
    }
}

/// The blind test.
#[derive(Default)]
struct Test {
    number: u32,
    stop: Arc<AtomicBool>,
    post: trial::Post,
    rounds: Vec<Round>,
    seconds: (f64, f64),
    done: Vec<Done>,
}

/// The check on the "Fix a problem" page.
#[derive(Default)]
struct Running {
    kind: Kind,
    /// Counts the runs, so late news of a cancelled one is not shown.
    number: u32,
    stop: Arc<AtomicBool>,
    post: Post,
    answer: Option<Answer>,
    look: Option<Seen>,
    /// The app that was just calmed, and the look before that.
    fixed: Option<(String, Seen)>,
}

/// Lists on screen. They live as long as the window, so rows keep their place and nothing flickers.
#[derive(Clone, Default)]
struct Lists {
    apps: Rc<VecModel<AppRow>>,
    checks: Rc<VecModel<CheckRow>>,
    receipt: Rc<VecModel<LineRow>>,
    memory_map: Rc<VecModel<MapRow>>,
    busiest: Rc<VecModel<LineRow>>,
    biggest: Rc<VecModel<LineRow>>,
    writers: Rc<VecModel<LineRow>>,
    energy: Rc<VecModel<LineRow>>,
    gauges: Rc<VecModel<LineRow>>,
    readings: Rc<VecModel<ReadingRow>>,
    cores: Rc<VecModel<f32>>,
    core_notes: Rc<VecModel<SharedString>>,
    volumes: Rc<VecModel<VolumeRow>>,
    changes: Rc<VecModel<ChangeRow>>,
    /// Processor, disk, battery, network.
    facts: [Rc<VecModel<FactRow>>; 4],
}

#[derive(Clone)]
pub struct Controller {
    pub window: slint::Weak<Main>,
    state: Rc<RefCell<State>>,
    pub history: charts::Shared,
    lists: Lists,
}

/// Changes rows in place, so the list keeps its scroll position and nothing flickers.
/// What Headroom may do with one app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    Decide,
    /// It stands still whenever it is in the background.
    Pause,
    Never,
}

impl Rule {
    pub const ALL: [Rule; 3] = [Rule::Decide, Rule::Pause, Rule::Never];
}

pub fn rule_of(settings: &Settings, name: &str) -> Rule {
    let has = |list: &[String]| list.iter().any(|a| a == name);
    if has(&settings.protected) {
        Rule::Never
    } else if has(&settings.pausing) {
        Rule::Pause
    } else {
        Rule::Decide
    }
}

/// Where somebody finds more about a message.
fn page_about(what: notices::Notice) -> Page {
    use notices::Notice;
    match what {
        Notice::Newer => Page::Home,
        Notice::Drive | Notice::Space => Page::Storage,
        Notice::Promised => Page::Memory,
        Notice::Charger | Notice::Ending => Page::Battery,
        Notice::Startup => Page::Startup,
        Notice::Stuck | Notice::Changed => Page::Watchdog,
    }
}

fn update<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        match model.row_data(i) {
            None => model.push(row),
            Some(old) if old != row => model.set_row_data(i, row),
            Some(_) => {}
        }
    }
}

/// Made-up readings for the component gallery and the test pictures.
pub fn sample_history() -> charts::Shared {
    let mut history = History::default();
    for i in 0..300 {
        let wave = |middle: f64, size: f64, slow: f64| {
            Some(middle + size * (f64::from(i) / slow).sin() * (f64::from(i) / 3.1).cos())
        };
        history.push(
            f64::from(i * 2),
            2.0,
            [
                wave(0.62, 0.04, 20.0),
                wave(0.3, 0.22, 7.0),
                wave(0.2, 0.18, 5.0),
                wave(2.6e6, 2.2e6, 9.0),
                wave(5e5, 3e5, 12.0),
                wave(0.12, 0.1, 8.0),
                Some(0.9 - f64::from(i) / 1500.0),
                wave(66.0, 6.0, 25.0),
                wave(2600.0, 700.0, 7.0),
                wave(12.0, 6.0, 7.0),
            ],
        );
    }
    Rc::new(RefCell::new(history))
}

fn fact(name: &str, value: impl Into<SharedString>, meaning: impl Into<SharedString>) -> FactRow {
    FactRow {
        name: name.into(),
        value: value.into(),
        meaning: meaning.into(),
    }
}

fn percent(share: Option<f64>) -> String {
    share.map_or_else(|| "Not known".into(), |s| format!("{:.0}%", s * 100.0))
}

fn speed(value: Option<f64>) -> String {
    value.map_or_else(|| "Not known".into(), speed_text)
}

fn used_of(memory: &Memory) -> String {
    let used = size_text(memory.used);
    let total = size_text(memory.total);
    // "4.8 of 7.7 GB" when the units match.
    let used = match (used.strip_suffix(" GB"), total.ends_with(" GB")) {
        (Some(short), true) => short.to_string(),
        _ => used,
    };
    format!("{used} of {total}")
}

pub fn status(level: Level) -> Status {
    match level {
        Level::Good => Status::Good,
        Level::Warning => Status::Warning,
        Level::Danger => Status::Danger,
        Level::Unknown => Status::Unknown,
    }
}

fn check_row(check: &Check) -> CheckRow {
    CheckRow {
        name: check.name.into(),
        word: check.word.into(),
        proof: check.proof.as_str().into(),
        advice: check.advice.into(),
        status: status(check.level),
        page: match check.topic {
            // A restart is not explained on any page.
            _ if check.name == "Last restart" => Page::Home,
            Topic::Memory => Page::Memory,
            Topic::Processor => Page::Processor,
            Topic::Storage => Page::Storage,
            Topic::Battery => Page::Battery,
            Topic::Network => Page::Network,
        },
    }
}

/// Bytes by the name of the app.
type Carried = std::collections::BTreeMap<String, u64>;

/// Who read and wrote most between two looks. An app that was closed meanwhile has less than before and is left out.
fn writers(old: &Carried, new: &Carried, seconds: f64) -> Vec<LineRow> {
    let mut rates: Vec<(&String, f64)> = { new.iter() }
        .filter_map(|(app, bytes)| {
            let more = bytes.checked_sub(*old.get(app)?)?;
            Some((app, more as f64 / seconds.max(0.1)))
        })
        // Less than this is only the clock of an app that waits.
        .filter(|(_, rate)| *rate >= 20_000.0)
        .collect();
    rates.sort_by(|a, b| b.1.total_cmp(&a.1));
    // One MB a second fills the bar at least, so little does not look like much.
    let most = rates.first().map_or(0.0, |r| r.1).max(1e6);
    { rates.into_iter().take(TOP) }
        .map(|(app, rate)| LineRow {
            name: core::diagnose::plain(app).into(),
            key: app.as_str().into(),
            size: speed_text(rate).into(),
            bar: (rate / most) as f32,
            open: 1,
            ..Default::default()
        })
        .collect()
}

/// Which programs are never touched, whatever is switched on.
fn fixed_text(all: &[String]) -> String {
    if all.is_empty() {
        return String::new();
    }
    // A name of more than one word is one that people can read.
    let known: Vec<String> = { all.iter().map(|a| core::diagnose::plain(a)) }
        .filter(|name| name.contains(' '))
        .take(6)
        .collect();
    let some = if known.is_empty() {
        String::new()
    } else {
        format!(" Among them: {}.", known.join(", "))
    };
    format!(
        "{} programs that run now belong to Windows, protect this laptop or work for another account. Nothing in Headroom can change them.{some}",
        all.len()
    )
}

/// Who used the power: minutes of battery while there is no charger, watts while there is one.
/// How long the rush after signing in took, start by start.
fn show_signin(startup: &Startup, told: &core::signin::Told) {
    let most = told.starts.iter().map(|s| s.1).fold(1.0, f64::max);
    let now = crate::keeper::now();
    let bars = told.starts.iter().map(|(at, seconds)| DayBar {
        share: (seconds / most) as f32,
        text: format!(
            "{}: quiet after {}",
            crate::keeper::ago(*at, now),
            core::signin::time(*seconds)
        )
        .into(),
    });
    let newest = told.starts.last();
    startup.set_signin(DaysRow {
        name: "After signing in".into(),
        value: newest
            .map_or_else(String::new, |n| core::signin::time(n.1))
            .into(),
        meaning: "until the laptop was quiet, the last time. One bar for each start.".into(),
        bars: ModelRc::new(VecModel::from(bars.collect::<Vec<_>>())),
        unit: "starts".into(),
    });
    startup.set_signin_note(
        if newest.is_none() {
            "Headroom measures how long the laptop is busy after you sign in, and compares it when you switch off an app here. The first time appears after your next sign-in, if automatic help is on."
        } else {
            told.change.as_str()
        }
        .into(),
    );
}

/// Says why there is no list yet, instead of leaving a gap.
fn no_energy(live: &Live, list: &VecModel<LineRow>, on: bool) {
    if on && list.row_count() > 0 {
        return;
    }
    list.set_vec(Vec::new());
    live.set_power_title("Who uses the power".into());
    live.set_power_note(
        if on {
            "The first numbers come after about three minutes, if this laptop measures its own power."
        } else {
            "Headroom only measures this while automatic help is on. It is off now."
        }
        .into(),
    );
}

/// What saving power does, and what it brings once that was measured.
fn saving_fact((apps, watts): &(Vec<String>, Option<(f64, f64)>)) -> Option<FactRow> {
    if apps.is_empty() && watts.is_none() {
        return None;
    }
    let names: Vec<String> = apps.iter().map(|app| core::diagnose::plain(app)).collect();
    let now = match names.len() {
        0 => "Nothing needs it right now.".into(),
        _ => format!(
            "{} work economically until you open them or plug in.",
            names.join(", ")
        ),
    };
    let measured = match watts {
        Some((with, without)) => {
            format!(" Measured on this laptop: {with:.1} W with it, {without:.1} W without.")
        }
        None => " Headroom still measures what it saves.".into(),
    };
    let count = match apps.len() {
        0 => "Ready".into(),
        1 => "1 app".into(),
        n => format!("{n} apps"),
    };
    Some(fact("Saving power", count, now + &measured))
}

fn show_energy(live: &Live, list: &VecModel<LineRow>, told: &core::energy::Told) {
    let time = duration_text(told.seconds as u64);
    let rest = told.drain.map(|d| (d - told.chip).max(0.0));
    live.set_power_title(
        if told.plugged {
            "Who uses the power"
        } else {
            "Who used up the battery"
        }
        .into(),
    );
    live.set_power_note(
        match (told.drain, rest) {
            (Some(all), Some(rest)) if !told.plugged => format!(
                "In {time} without the charger the laptop took {all:.1} W on average: {:.1} W the processor, {rest:.1} W the screen, the Wi-Fi and everything else. The minutes are what each app cost. An estimate from its work.",
                told.chip
            ),
            _ => format!(
                "In the last {time} the processor took {:.1} W on average. {:.1} W of it goes even with nothing to do. The rest is shared out by the work of each app, so it is an estimate.",
                told.chip, told.idle
            ),
        }
        .into(),
    );
    let most = told.apps.first().map_or(1.0, |a| a.1);
    let rows = { told.apps.iter() }.take(TOP).map(|(app, watts)| LineRow {
        name: core::diagnose::plain(app).into(),
        key: app.as_str().into(),
        size: match told.minutes(*watts) {
            Some(minutes) if minutes >= 1.0 => format!("{minutes:.0} min"),
            Some(_) => "under 1 min".into(),
            None => format!("{watts:.1} W"),
        }
        .into(),
        bar: (watts / most) as f32,
        open: 1,
        ..Default::default()
    });
    update(list, rows.collect());
}

pub fn row(
    app: &App,
    largest: u64,
    processor_known: bool,
    calm: &[String],
    protected: &[String],
) -> AppRow {
    let name = core::plain_name(&app.name);
    AppRow {
        calm: calm.contains(&name),
        protected: protected.contains(&name),
        fixed: core::guard::untouchable(&name),
        name: core::diagnose::plain(&app.name).into(),
        key: app.name.as_str().into(),
        memory: size_text(app.memory).into(),
        processor: if processor_known {
            format!("{:.0}%", app.cpu * 100.0).into()
        } else {
            "Waiting".into()
        },
        processes: app.processes.to_string().into(),
        share: (app.memory as f64 / largest.max(1) as f64) as f32,
    }
}

/// The table of exact numbers that belongs to a page.
fn about_of(page: Page) -> Option<About> {
    match page {
        Page::Memory => Some(About::Memory),
        Page::Processor => Some(About::Processor),
        Page::Storage => Some(About::Storage),
        Page::Battery => Some(About::Battery),
        Page::Network => Some(About::Network),
        _ => None,
    }
}

/// Each line starts where the one above ends, so the bars walk down to the total.
/// The receipt in three groups: apps, Windows, and what is ready to use. In simple mode the last one is one line.
fn receipt_rows(lines: &[receipt::Line], total: u64, exact: bool) -> Vec<LineRow> {
    use receipt::Kind::{App, Empty, Others, Ready, Shared, Squeezed, Windows};
    let share = |bytes: u64| (bytes as f64 / total.max(1) as f64) as f32;
    let largest = lines
        .first()
        .filter(|l| l.kind == App)
        .map_or(1, |l| l.bytes.max(1));
    let mut rows = Vec::new();
    let mut start = 0;
    type Belongs = fn(receipt::Kind) -> bool;
    let groups: [(&str, Belongs); 3] = [
        ("In your apps", |k| matches!(k, App | Others(_))),
        ("Windows and shared", |k| {
            matches!(k, Windows | Squeezed | Shared)
        }),
        ("Free", |k| matches!(k, Ready | Empty)),
    ];
    for (tone, (name, mine)) in groups.into_iter().enumerate() {
        let sum: u64 = lines.iter().filter(|l| mine(l.kind)).map(|l| l.bytes).sum();
        rows.push(LineRow {
            name: name.into(),
            note: "".into(),
            size: size_text(sum).into(),
            start: share(start),
            share: share(sum),
            head: true,
            tone: tone as i32,
            ..Default::default()
        });
        for line in lines.iter().filter(|l| mine(l.kind)) {
            let (name, note, open) = match line.kind {
                App => (core::diagnose::plain(&line.name), "", 1),
                Others(1) => ("1 other app".into(), "", 2),
                Others(n) => (format!("{n} other apps"), "", 2),
                Windows => (
                    "Windows and drivers".into(),
                    "Only a restart makes it smaller.",
                    0,
                ),
                Squeezed => (
                    "Squeezed memory of your apps".into(),
                    "Packed by Windows, because memory is short.",
                    0,
                ),
                Shared => (
                    "Shared or not known".into(),
                    "Used by several apps at once.",
                    0,
                ),
                Ready => ("Kept ready".into(), "Given back at once when needed.", 0),
                Empty => ("Empty".into(), "", 0),
            };
            if exact || tone == 0 {
                rows.push(LineRow {
                    name: name.into(),
                    key: line.name.as_str().into(),
                    note: note.into(),
                    size: size_text(line.bytes).into(),
                    bar: if line.kind == App {
                        (line.bytes as f64 / largest as f64) as f32
                    } else {
                        0.0
                    },
                    start: share(start),
                    share: share(line.bytes),
                    head: false,
                    tone: tone as i32,
                    open,
                });
            }
            start += line.bytes;
        }
    }
    rows
}

/// The same as boxes: apps at the left, then Windows, then what is free. Each part is as wide as its share.
fn memory_map(rows: &[LineRow]) -> Vec<MapRow> {
    /// Roughly how much wider than high the map is, so that boxes come out close to squares.
    const WIDE: f64 = 3.2;
    let mut map = Vec::new();
    for head in rows.iter().filter(|r| r.head && r.share > 0.0) {
        let mut inside: Vec<&LineRow> = { rows.iter() }
            .filter(|r| !r.head && r.tone == head.tone && r.share > 0.0)
            .collect();
        inside.sort_by(|a, b| b.share.total_cmp(&a.share));
        let sizes: Vec<u64> = inside.iter().map(|r| (r.share * 1e9) as u64).collect();
        let wide = f64::from(head.share) * WIDE;
        for (row, area) in inside.iter().zip(core::boxes::boxes(&sizes, wide)) {
            map.push(MapRow {
                name: row.name.clone(),
                key: row.key.clone(),
                size: row.size.clone(),
                note: row.note.clone(),
                x: head.start + area.x as f32 * head.share,
                y: area.y as f32,
                width: area.width as f32 * head.share,
                height: area.height as f32,
                tone: row.tone,
                open: row.open,
            });
        }
    }
    map
}

/// Everything the open pages can show as an exact number.
/// "Core 1" and so on. The names stay for as long as the program runs, because the readings are kept by name.
fn core_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| (1..=256).map(|i| format!("Core {i}")).collect())
}

fn exact(memory: Option<&Memory>, processor: Option<f64>, s: &Snapshot) -> Vec<Reading> {
    use About::{Battery, Network, Storage};
    use Unit::{Bytes, Celsius, Count, Megahertz, Moment, Share, Speed, Watts};
    let none = headroom_win::Depth::default();
    let d = s.depth.as_ref().unwrap_or(&none);
    let bytes = |b: Option<u64>| b.map(|b| b as f64);
    let ready = |from: usize, to: usize| {
        d.lists
            .map(|l| l.ready[from..to].iter().sum::<u64>() as f64)
    };
    let battery = s.battery.as_ref();
    let mut list = Vec::new();
    let mut add = |about, name, unit, value, source| {
        list.push(Reading {
            about,
            name,
            source,
            unit,
            value,
        });
    };
    let m = About::Memory;
    add(
        m,
        "In use",
        Bytes,
        memory.map(|m| m.used as f64),
        "GlobalMemoryStatusEx",
    );
    add(
        m,
        "Promised to apps",
        Bytes,
        bytes(s.promised.map(|p| p.0)),
        "GetPerformanceInfo, CommitTotal",
    );
    add(
        m,
        "Most promised since restart",
        Bytes,
        bytes(d.promised_most),
        "GetPerformanceInfo, CommitPeak",
    );
    add(
        m,
        "Page file in use",
        Share,
        d.page_file.map(|p| p.0),
        "Paging File, % Usage",
    );
    add(
        m,
        "Pages read back a second",
        Count,
        d.fetched,
        "Memory, Pages Input/sec",
    );
    add(
        m,
        "Waiting to be written",
        Bytes,
        bytes(d.lists.map(|l| l.changed)),
        "NtQuerySystemInformation 80, modified lists",
    );
    add(
        m,
        "Kept ready, important",
        Bytes,
        ready(5, 8),
        "NtQuerySystemInformation 80, standby 5 to 7",
    );
    add(
        m,
        "Kept ready, normal",
        Bytes,
        ready(2, 5),
        "NtQuerySystemInformation 80, standby 2 to 4",
    );
    add(
        m,
        "Kept ready, first to go",
        Bytes,
        ready(0, 2),
        "NtQuerySystemInformation 80, standby 0 and 1",
    );
    add(
        m,
        "Empty",
        Bytes,
        bytes(d.lists.map(|l| l.empty)),
        "NtQuerySystemInformation 80, zeroed and free lists",
    );
    add(
        m,
        "Windows and drivers",
        Bytes,
        bytes(d.kernel),
        "Memory, resident pools, drivers and code",
    );
    add(
        m,
        "Used by graphics",
        Bytes,
        bytes(d.graphics_memory),
        "GPU Adapter Memory, shared and dedicated",
    );
    let p = About::Processor;
    add(p, "Busy", Share, processor, "GetSystemTimes");
    add(
        p,
        "Speed",
        Megahertz,
        d.megahertz,
        "Processor Information, Actual Frequency",
    );
    add(
        p,
        "Power of the chip",
        Watts,
        d.watts,
        "Energy Meter, RAPL package",
    );
    add(
        p,
        "Firmware limit",
        Share,
        d.limit,
        "Processor Information, % Performance Limit. 100% is no limit",
    );
    add(
        p,
        "Heat limit",
        Share,
        d.heat_limit,
        "Thermal Zone Information, % Passive Limit. 100% is no limit",
    );
    add(
        p,
        "Heat",
        Celsius,
        s.heat,
        "Thermal Zone Information, the hottest zone",
    );
    add(
        p,
        "Time in apps",
        Share,
        d.work.map(|w| w[0]),
        "Processor Information, % User Time",
    );
    add(
        p,
        "Time in Windows",
        Share,
        d.work.map(|w| w[1]),
        "Processor Information, % Privileged Time without drivers",
    );
    add(
        p,
        "Time in drivers",
        Share,
        d.work.map(|w| w[2]),
        "Processor Information, % DPC Time and % Interrupt Time",
    );
    add(
        p,
        "Graphics",
        Share,
        s.graphics,
        "GPU Engine, the busiest kind of work",
    );
    // More than two chips are not known in any laptop.
    let words = [
        [
            "Graphics chip, heat",
            "Graphics chip, speed",
            "Graphics chip, fan",
        ],
        [
            "Second chip, heat",
            "Second chip, speed",
            "Second chip, fan",
        ],
    ];
    for (chip, [heat, speed, fan]) in d.chips.iter().zip(words) {
        let source = "D3DKMTQueryAdapterInfo, ADAPTER_PERFDATA";
        add(p, heat, Celsius, chip.heat, source);
        let source = "D3DKMTQueryAdapterInfo, NODE_PERFDATA";
        add(p, speed, Megahertz, chip.megahertz, source);
        let source = "D3DKMTQueryAdapterInfo, FanRPM, turns a minute";
        add(p, fan, Count, chip.fan.map(f64::from), source);
    }
    let resting = d.cores.iter().filter(|(_, rests)| *rests).count() as f64;
    add(
        p,
        "Cores resting",
        Count,
        (!d.cores.is_empty()).then_some(resting),
        "Processor Information, Parking Status, how many cores Windows has parked",
    );
    for ((speed, _), name) in d.cores.iter().zip(core_names().iter().map(String::as_str)) {
        let source = "Processor Information, Actual Frequency of this core";
        add(p, name, Megahertz, Some(*speed), source);
    }
    add(
        Storage,
        "Busy",
        Share,
        s.disk,
        "PhysicalDisk, 100 minus % Idle Time, the busiest drive",
    );
    add(
        Storage,
        "Reading",
        Speed,
        s.disk_read,
        "PhysicalDisk, Disk Read Bytes/sec, all drives",
    );
    add(
        Storage,
        "Writing",
        Speed,
        s.disk_write,
        "PhysicalDisk, Disk Write Bytes/sec, all drives",
    );
    add(
        Storage,
        "Time for one read",
        Moment,
        d.drive.map(|d| d[0]),
        "PhysicalDisk, Avg. Disk sec/Read, the slowest drive",
    );
    add(
        Storage,
        "Time for one write",
        Moment,
        d.drive.map(|d| d[1]),
        "PhysicalDisk, Avg. Disk sec/Write, the slowest drive",
    );
    add(
        Storage,
        "Waiting requests",
        Count,
        d.drive.map(|d| d[2]),
        "PhysicalDisk, Current Disk Queue Length",
    );
    add(
        Battery,
        "Charge",
        Share,
        battery.map(|b| f64::from(b.percent) / 100.0),
        "GetSystemPowerStatus",
    );
    add(
        Battery,
        "Power out of the battery",
        Watts,
        battery
            .and_then(|b| b.rate)
            .filter(|r| *r < 0)
            .map(|r| -f64::from(r) / 1000.0),
        "SYSTEM_BATTERY_STATE, Rate",
    );
    add(
        Battery,
        "Power into the battery",
        Watts,
        battery
            .and_then(|b| b.rate)
            .filter(|r| *r > 0)
            .map(|r| f64::from(r) / 1000.0),
        "SYSTEM_BATTERY_STATE, Rate",
    );
    add(
        Battery,
        CHIP_POWER,
        Watts,
        d.watts,
        "Energy Meter, RAPL package",
    );
    add(
        Network,
        "Coming in",
        Speed,
        s.download,
        "GetIfTable2, InOctets of real adapters",
    );
    add(
        Network,
        "Going out",
        Speed,
        s.upload,
        "GetIfTable2, OutOctets of real adapters",
    );
    list
}

fn drive_rows(drives: Vec<headroom_win::Drive>) -> Vec<DriveRow> {
    drives
        .into_iter()
        .map(|drive| {
            let (word, status) = match drive.health {
                "healthy" => ("Healthy", Status::Good),
                "warning" => ("Warning from Windows", Status::Warning),
                "unhealthy" => ("Failing, save your files", Status::Danger),
                _ => ("Health not known", Status::Unknown),
            };
            DriveRow {
                name: drive.name.into(),
                detail: format!("{}, {}", drive.kind, size_text(drive.bytes)).into(),
                word: word.into(),
                status,
            }
        })
        .collect()
}

pub fn native_handle(window: &slint::Window) -> Option<isize> {
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

impl Controller {
    pub fn state(&self) -> &RefCell<State> {
        &self.state
    }

    pub fn window(&self) -> &slint::Weak<Main> {
        &self.window
    }

    pub fn new(window: &Main, settings: Settings) -> Self {
        let this = Controller {
            window: window.as_weak(),
            state: Rc::new(RefCell::new(State {
                settings,
                speed: headroom_win::processor_speed(),
                ..Default::default()
            })),
            history: Rc::default(),
            lists: Lists::default(),
        };
        let lists = &this.lists;
        window.set_apps(lists.apps.clone().into());
        window
            .global::<Changes>()
            .set_rows(lists.changes.clone().into());
        let live = window.global::<Live>();
        live.set_checks(lists.checks.clone().into());
        live.set_receipt(lists.receipt.clone().into());
        let receipt = lists.receipt.clone();
        live.on_line_at(move |at| {
            // The named line if there is one here, otherwise its group.
            let here = |r: &LineRow| at >= r.start && at < r.start + r.share;
            let find = |head| receipt.iter().position(|r| r.head == head && here(&r));
            find(false).or_else(|| find(true)).map_or(-1, |i| i as i32)
        });
        live.set_busiest(lists.busiest.clone().into());
        live.set_biggest(lists.biggest.clone().into());
        live.set_memory_map(lists.memory_map.clone().into());
        this.connect_pictures(window);
        let names = window.global::<crate::ui::Names>();
        names.on_plain(|app| core::diagnose::plain(&app).into());
        names.on_untouchable(|app| core::guard::untouchable(&core::plain_name(&app)));
        live.set_writers(lists.writers.clone().into());
        live.set_power_users(lists.energy.clone().into());
        let copy = this.clone();
        live.on_apps_text(move || {
            if let Some(window) = copy.window.upgrade() {
                copy.toast(&window, "Copied. Paste it into a message or a table.", "");
            }
            let mut text = "App\tMemory\tProcessor\tParts\r\n".to_string();
            for a in &copy.state.borrow().apps {
                text += &format!(
                    "{}\t{}\t{:.1}%\t{}\r\n",
                    core::diagnose::plain(&a.name),
                    size_text(a.memory),
                    a.cpu * 100.0,
                    a.processes
                );
            }
            text.into()
        });
        live.set_gauges(lists.gauges.clone().into());
        live.set_readings(lists.readings.clone().into());
        let copy = this.clone();
        live.on_readings_text(move || {
            let Some(window) = copy.window.upgrade() else {
                return SharedString::default();
            };
            copy.toast(&window, "Copied. Paste it into a message or a table.", "");
            let state = copy.state.borrow();
            let text: Vec<String> = match (window.get_page(), about_of(window.get_page())) {
                (Page::Deeper, _) => About::ALL.map(|a| state.readings.text(a)).to_vec(),
                (_, about) => about.map(|a| state.readings.text(a)).into_iter().collect(),
            };
            text.join("\n").into()
        });
        let again = this.clone();
        live.on_readings_again(move || {
            again.state.borrow_mut().readings.clear();
            again.lists.readings.set_vec(Vec::new());
        });
        live.set_cores(lists.cores.clone().into());
        live.set_core_notes(lists.core_notes.clone().into());
        live.set_volumes(lists.volumes.clone().into());
        let [processor, disk, battery, network] = &lists.facts;
        live.set_processor_facts(processor.clone().into());
        live.set_disk_facts(disk.clone().into());
        live.set_battery_facts(battery.clone().into());
        live.set_network_facts(network.clone().into());
        window.set_about(
            format!(
                "Version {}. Free and open source under GPL 3.0. Built with Slint. Letters: Geist, under the SIL Open Font License 1.1. Understanding of sentences: all-MiniLM-L6-v2 by sentence-transformers, Apache License 2.0, made smaller.",
                env!("CARGO_PKG_VERSION")
            )
            .into(),
        );
        let side = 64;
        let pixels =
            slint::SharedPixelBuffer::clone_from_slice(&crate::mark::mark(side), side, side);
        window.set_mark(slint::Image::from_rgba8(pixels));
        show_choices(window);
        charts::connect(window, &this.history);
        this.connect(window);
        this.show_settings(window);
        if !this.state.borrow().settings.toured {
            window.set_tour(0);
        }
        this
    }

    pub fn listen(&self, asks: Sender<Ask>) {
        {
            let mut state = self.state.borrow_mut();
            let tell = asks.clone();
            // In the tests the real apps of this laptop would mix with the made up ones.
            state.front = (!cfg!(test))
                .then(|| {
                    headroom_win::FrontWatch::new(move |front| {
                        // Fails only if the app is closing.
                        let _ = tell.send(Ask::Front(front));
                    })
                })
                .flatten();
            state.troubled = (!cfg!(test))
                .then(|| {
                    let tell = asks.clone();
                    headroom_win::RecordWatch::new(move |record| {
                        let _ = tell.send(Ask::Troubles(vec![record], true));
                    })
                })
                .flatten();
            if !cfg!(test) {
                let tell = asks.clone();
                std::thread::spawn(move || {
                    // Starting comes first. Then what Windows wrote down while Headroom did not run.
                    std::thread::sleep(Duration::from_secs(15));
                    let _ = tell.send(Ask::Troubles(headroom_win::records(30 * 86_400), false));
                });
            }
            state.asks = Some(asks);
            state.rules = None;
        }
        self.send_rules();
    }

    /// Tells the reading thread what Headroom may do by itself.
    pub fn send_rules(&self) {
        let mut rules = self.state.borrow().settings.rules();
        rules.on &= self.state.borrow().paused.is_none() && !self.resting_by_rule();
        let known = self.state.borrow_mut().rules.replace(rules.clone());
        if known.as_ref() != Some(&rules) {
            self.order(Order::Rules(rules));
        }
    }

    /// Lets the reading thread finish, and ends the record of app switches. Windows ends every thread before the last
    /// things are cleared away, and waiting for the record then ended Headroom as a crash.
    pub fn stop_listening(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(asks) = &state.asks {
            // Fails only if it has ended already.
            let _ = asks.send(Ask::End);
        }
        (state.asks, state.front, state.troubled) = (None, None, None);
        state.switches = None;
    }

    pub fn order(&self, order: Order) {
        if let Some(asks) = &self.state.borrow().asks {
            // Fails only if the app is closing, and then everything is undone anyway.
            let _ = asks.send(Ask::Order(order));
        }
    }

    pub fn wish(&self, window: &Main) -> Wish {
        Wish {
            open: window.window().is_visible() && !window.window().is_minimized(),
            graphics: window.get_page() == Page::Processor,
            depth: about_of(window.get_page()).is_some() || window.get_page() == Page::Deeper,
            watchdog: window.get_page() == Page::Watchdog,
            seconds: self.state.borrow().settings.every,
        }
    }

    /// Tells the reading thread when the window's needs have changed.
    fn tell(&self, window: &Main) {
        let wish = self.wish(window);
        self.mind_deeper(wish.open && window.get_page() == Page::Deeper);
        self.mind_answers(wish.open.then(|| window.get_page()));
        self.mind_network(wish.open.then(|| window.get_page()));
        let mut state = self.state.borrow_mut();
        if state.wish.replace(wish) != Some(wish)
            && let Some(asks) = &state.asks
        {
            // Fails only if the thread has ended, which happens when the app closes.
            let _ = asks.send(Ask::Wish(wish));
        }
    }

    fn connect(&self, window: &Main) {
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window.upgrade() {
                    act(&this, &window);
                }
            }
        };
        window.on_keep_running(on(|this, window| {
            this.change(window, |s| s.close_explained = true);
            this.hide(window);
        }));
        window.on_quit(on(|this, window| this.quit(window)));
        window.on_page_changed(on(|this, window| {
            crate::pictures::page_changed();
            // Nobody watches the test any more, and it keeps the laptop busy.
            let screen = window.global::<Trial>();
            if window.get_page() != Page::Trial && screen.get_phase() != TrialPhase::Result {
                this.stop_trial();
                screen.set_phase(TrialPhase::Start);
            }
            if matches!(window.get_page(), Page::Startup | Page::Begin | Page::Whole) {
                this.state.borrow_mut().items.clear();
                this.start_job(Job::List);
            }
            if window.get_page() == Page::Startup && this.state.borrow().hidden_asked {
                this.start_job(Job::Hidden(true));
            }
            this.open_kit_page(window);
            this.open_begin(window);
            this.open_whole(window);
            this.open_develop(window);
            if window.get_page() == Page::Deeper {
                this.show_deeper(window);
            }
            if window.get_page() == Page::Options {
                this.show_options(window);
            }
            if window.get_page() == Page::Settings {
                let on = headroom_win::starts_with_windows();
                window.global::<Options>().set_starts(on);
            }
            this.came_to(window);
            this.tell(window);
        }));
        let this = self.clone();
        window.on_tour_done(move |step| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            this.change(&window, |s| {
                // Whoever goes away with Esc has not said yes to help.
                if step < 2 && !s.toured {
                    s.automatic = false;
                }
                s.toured = true;
            });
            // The first answer comes at once, without looking for a button.
            if step == 3 {
                this.go(&window, headroom_core::begin::Way::Whole);
            }
        });
        window.on_save_settings(on(|this, window| this.save_settings_file(window)));
        window.on_load_settings(on(|this, window| this.load_settings_file(window)));
        window
            .global::<Charts>()
            .on_save_readings(on(|this, window| this.save_readings(window)));
        window.global::<Live>().on_copy_report(on(|this, window| {
            this.toast(
                window,
                "Copied. Paste it into a message to someone who helps you.",
                "",
            );
        }));
        window.on_reset_settings(on(|this, window| {
            let new = this.state.borrow().settings.reset();
            this.replace(window, new, "Settings are back to how they started");
        }));
        window.on_undo_reset(on(|this, window| {
            let before = this.state.borrow_mut().before.take();
            if let Some(before) = before {
                this.change(window, |s| *s = before);
                this.toast(window, "Your settings are back", "");
            }
        }));
        let this = self.clone();
        window.on_say(move |text| {
            if let Some(window) = this.window.upgrade() {
                this.toast(&window, &text, "");
            }
        });
        let this = self.clone();
        window.on_settings_read(move |text| {
            if let Some(window) = this.window.upgrade() {
                this.use_shared(&window, &text);
            }
        });
        let this = self.clone();
        window.on_health_known(move |words| {
            let list = words.split_whitespace().map(health).collect::<Vec<_>>();
            this.state.borrow_mut().drive_health = (!list.is_empty()).then_some(list);
        });
        let this = self.clone();
        window.on_wear_known(move |design, full, cycles| {
            let positive = |n: i32| u64::try_from(n).unwrap_or_default();
            this.state.borrow_mut().wear = Some(BatteryWear {
                design: positive(design),
                full: positive(full),
                cycles: u32::try_from(cycles).ok().filter(|n| *n > 0),
            });
        });
        window.on_dismiss_toast(on(|_, window| window.set_toast("".into())));

        let this = self.clone();
        window.on_searched(move |_| {
            if let Some(window) = this.window.upgrade() {
                this.show_apps(&window);
            }
        });
        window.on_choose_look(self.chooser(|s, i| pick(&Look::ALL, i, &mut s.look)));
        window.on_choose_text_size(self.chooser(|s, i| pick(&TEXT_SIZES, i, &mut s.text_size)));
        window.on_choose_speed(self.chooser(|s, i| pick(&SPEEDS, i, &mut s.every)));
        window.on_choose_font(self.chooser(|s, i| {
            let mut font = FONTS[0];
            pick(&FONTS, i, &mut font);
            s.font = font.into();
        }));
        window.on_choose_accent(self.chooser(|s, i| {
            let accent = usize::try_from(i).ok().and_then(|i| look::ACCENTS.get(i));
            s.accent = accent.map_or_else(String::new, |rgb| format!("#{rgb:06X}"));
        }));
        window.on_choose_still(self.chooser(|s, on| s.less_movement = on));
        window.on_choose_advanced(self.chooser(|s, on| s.advanced = on));
        window.on_choose_level(self.chooser(|s, level| s.set_level(level)));
        window.on_choose_closed(self.chooser(|s, on| s.hide_sidebar = on));
        window.on_choose_side(self.chooser(|s, on| s.sidebar_right = on));
        self.connect_options(window);
        self.connect_deeper(window);
        self.connect_doctor(window);
        self.connect_kit(window);
        self.connect_crashes(window);
        self.connect_choices(window);
        self.connect_extras(window);
        self.connect_watchdog(window);
        self.connect_just(window);
        self.connect_network(window);
        self.connect_begin(window);
        self.connect_hands(window);
        self.connect_talk(window);
        self.connect_whole(window);
        self.connect_since(window);
        self.connect_past(window);
        self.connect_growth(window);
        self.connect_rules(window);
        self.connect_account(window);
        self.connect_file(window);
        self.connect_one_app(window);
        self.connect_did(window);
        self.connect_home(window);
        self.connect_develop(window);
        self.connect_menu(window);
        let this = self.clone();
        window
            .global::<Live>()
            .on_resume(move |app| this.order(Order::Wake(app.into())));
        let this = self.clone();
        window
            .global::<Live>()
            .on_let_wait(move |app| this.order(Order::Pause(app.into())));
        let changes = window.global::<Changes>();
        let this = self.clone();
        changes.on_calm(move |app| {
            let name = headroom_win::app_name(&app);
            let paused = this.state.borrow().calm.contains(&name);
            let order = if paused { Order::Wake } else { Order::Pause };
            this.order(order(app.into()));
        });
        let this = self.clone();
        changes.on_undo(move |kind, batch| {
            let mut which = Task::Calm;
            pick(&Task::ALL, kind, &mut which);
            match which {
                Task::Calm => this.order(Order::Undo(batch.into())),
                Task::Startup => this.start_job(Job::UndoSwitch(batch.into())),
                Task::Files => this.start_job(Job::PutBack(Some(batch.into()))),
                Task::Power => {
                    if let Some(window) = this.window.upgrade() {
                        this.undo_power(&window, batch);
                    }
                }
            }
        });
        let this = self.clone();
        changes.on_undo_all(move || {
            this.undo_all();
        });
        let this = self.clone();
        changes.on_protect(move |app| this.protect(&app));
        self.connect_trial(window);
        self.connect_tasks(window);
        let this = self.clone();
        window.on_type_accent(move |text| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            if text.trim().is_empty() {
                this.change(&window, |s| s.accent.clear());
            } else if let Some(rgb) = core::colour::parse_colour(&text) {
                this.change(&window, |s| s.accent = format!("#{rgb:06X}"));
            } else {
                this.toast(
                    &window,
                    "A colour code looks like #0B57B8. Nothing was changed.",
                    "",
                );
            }
        });
        let this = self.clone();
        window.window().on_close_requested(move || {
            if let Some(window) = this.window.upgrade() {
                if this.state.borrow().settings.close_explained {
                    this.hide(&window);
                } else {
                    window.set_question(Question::Closing);
                }
            }
            CloseRequestResponse::KeepWindowShown
        });
    }

    fn undo_all(&self) {
        self.order(Order::UndoAll);
        self.start_job(Job::UndoAll);
        if let Some(window) = self.window.upgrade() {
            self.undo_power_now(&window);
        }
    }

    /// What was chosen in the menu of the icon next to the clock.
    fn connect_menu(&self, window: &Main) {
        let this = self.clone();
        window.global::<Live>().on_rest(move |on| {
            this.pause(on.then_some(Duration::from_secs(3600)));
            // The button answers at once, not with the next reading.
            if let Some(window) = this.window.upgrade() {
                window.global::<Live>().set_resting(on);
            }
        });
        let this = self.clone();
        window.on_menu_asked(move |word| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            match word.as_str() {
                "slow" => {
                    this.show(&window);
                    window.global::<Doctor>().invoke_run(0);
                    window.set_page(Page::Fix);
                }
                "tools" => {
                    this.show(&window);
                    window.set_page(Page::Fix);
                }
                "settings" => {
                    this.show(&window);
                    window.set_page(Page::Settings);
                }
                // A click on a message of Windows opens the page it was about.
                "message" => {
                    let said = this.state.borrow_mut().said.take();
                    this.show(&window);
                    if let Some(page) = said.map(page_about) {
                        window.set_page(page);
                    }
                }
                "undo" => this.undo_all(),
                "slownow" => this.order(Order::SlowNow),
                "free" => this.free_from_outside(&window),
                // The first start has questions, and they are in the large window.
                "quick" if this.state.borrow().settings.toured => this.turn_quick(),
                "quick" => this.show(&window),
                "click" => {
                    let small = {
                        let settings = &this.state.borrow().settings;
                        settings.quick_click && settings.toured
                    };
                    if small {
                        this.show_quick();
                    } else {
                        this.show(&window);
                    }
                }
                "open" => {
                    let own = headroom_win::own_name();
                    if this.wish(&window).open
                        && own.is_some()
                        && headroom_win::front() == own
                        && !this.quick_in_front()
                    {
                        this.hide(&window);
                    } else {
                        this.show(&window);
                    }
                }
                crate::asked::CAREFUL => {
                    this.show(&window);
                    this.start_carefully(&window, true);
                }
                "shield" => this.shield_last(&window),
                "pause15" => this.pause(Some(Duration::from_secs(15 * 60))),
                "pause60" => this.pause(Some(Duration::from_secs(60 * 60))),
                "resume" => this.pause(None),
                // Only from outside, see asked.rs.
                other => match other.split_once(':') {
                    Some(("calm", app)) => this.order(Order::Calm(app.into())),
                    // From the emergency window.
                    Some(("wait", app)) => this.order(Order::Wait(app.into())),
                    Some(("go", app)) => this.order(Order::Wake(app.into())),
                    Some(("tell", app)) => this.order(Order::Tell(Some(app.into()))),
                    Some(("first", app)) => {
                        this.order(Order::First((!app.is_empty()).then(|| app.into())))
                    }
                    _ => {}
                },
            }
        });
    }

    /// "Never touch the app I just used", from the menu of the icon.
    fn shield_last(&self, window: &Main) {
        let Some(app) = self.last_used() else {
            return self.toast(window, "Headroom has not seen you use an app yet.", "");
        };
        let name = core::diagnose::plain(&app);
        if !self.state.borrow().settings.protected.contains(&app) {
            self.set_rule(&app, Rule::Never);
        }
        self.say_soon(
            "Protected",
            format!("Headroom never touches {name} from now on."),
        );
    }

    /// Says something to a person who may not see the window, without waiting for the next readings.
    pub fn say_soon(&self, about: &'static str, text: String) {
        self.state.borrow_mut().answer = Some((about, text));
        // Fails only if the app is closing.
        let _ = self
            .window
            .upgrade_in_event_loop(|window| window.invoke_readings_ready());
    }

    /// Free memory, from the menu of the icon or with keys. The page may be closed, so the answer is said.
    fn free_from_outside(&self, window: &Main) {
        let tools = window.global::<Tools>();
        if tools.get_freeing() {
            let text = "That was done a moment ago. Headroom still counts what comes back.";
            return self.say_soon("Free memory", text.into());
        }
        self.state.borrow_mut().free_asked = true;
        tools.invoke_free();
    }

    /// The first answer after `free_from_outside`. Where the answer can be read already, it is not said twice.
    pub fn freed(&self, window: &Main, text: &str) {
        let asked = std::mem::take(&mut self.state.borrow_mut().free_asked);
        let seen = self.wish(window).open && matches!(window.get_page(), Page::Home | Page::Memory);
        if asked && !seen {
            self.say_soon("Free memory", text.into());
        }
    }

    /// Lets automatic help rest for a while. What it changed is undone at once.
    fn pause(&self, time: Option<Duration>) {
        self.state.borrow_mut().paused = time.map(|t| Instant::now() + t);
        self.send_rules();
        if time.is_some() {
            self.order(Order::UndoAll);
        }
    }

    /// Headroom ended badly twice in a row, so nothing is changed until the person says so.
    pub fn start_carefully(&self, window: &Main, asked: bool) {
        self.pause(Some(CAREFUL));
        self.toast(
            window,
            if asked {
                "Opened carefully, because you held Shift. Automatic help rests for a day, and what it changed is undone. The menu of the icon can switch it on again."
            } else {
                "Headroom stopped twice right after it started. Automatic help rests for a day. The menu of the icon can switch it on again."
            },
            "",
        );
    }

    /// The answer to "it is slow right now". Somebody waits for it, so it is said even while the window is closed.
    pub fn say_answer(&self, window: &Main, send: impl FnOnce(&str, &str) -> bool) {
        let Some((about, text)) = self.state.borrow_mut().answer.take() else {
            return;
        };
        if self.wish(window).open || !send(about, &text) {
            self.toast(window, &text, "");
        }
    }

    /// Takes the keys that say "it is slow", or gives them back.
    fn set_slow_key(&self, window: &Main) {
        let (wanted, letters) = {
            let settings = &self.state.borrow().settings;
            let mut letters = settings.key_letters.to_vec();
            letters.push(settings.help_letter.clone());
            letters.push(settings.quick_letter.clone());
            (settings.slow_key, letters)
        };
        // The old ones first, otherwise they would be in the way of the new ones.
        let old = std::mem::take(&mut self.state.borrow_mut().keys);
        if !old.is_empty() {
            drop(old);
            // Windows needs a moment to take them back. Without it the same keys would look taken.
            std::thread::sleep(Duration::from_millis(60));
        }
        let mut taken = vec![false; letters.len()];
        for (i, letter) in letters.iter().enumerate() {
            let Some(letter) = letter.chars().next().filter(|_| wanted && !cfg!(test)) else {
                continue;
            };
            let weak = self.window.clone();
            let help = headroom_win::ShowSignal::new(crate::emergency::SIGNAL);
            let key = headroom_win::Key::new(letter, move || {
                const WORDS: [&str; 5] = ["slownow", "free", "open", "", "quick"];
                let Some(word) = WORDS.get(i).filter(|word| !word.is_empty()) else {
                    // Not through this window, because it may hang as well.
                    if let Some(help) = &help {
                        help.send();
                    }
                    return;
                };
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(move |window| {
                    window.invoke_menu_asked((*word).into());
                });
            });
            taken[i] = key.is_none();
            self.state.borrow_mut().keys.extend(key);
        }
        window.global::<Options>().set_keys_taken(kit::model(taken));
    }

    /// Automatic help is switched on, and it is resting now.
    pub fn help_state(&self) -> (bool, bool) {
        let state = self.state.borrow();
        (state.settings.automatic, state.paused.is_some())
    }

    /// Protects an app, or stops protecting it.
    fn protect(&self, app: &str) {
        let was = self
            .state
            .borrow()
            .settings
            .protected
            .contains(&core::plain_name(app));
        self.set_rule(app, if was { Rule::Decide } else { Rule::Never });
    }

    /// What Headroom may do with this app. The person's word counts more than anything it learned.
    pub fn set_rule(&self, app: &str, rule: Rule) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let name = core::plain_name(app);
        let was = rule_of(&self.state.borrow().settings, &name);
        self.change(&window, |s| {
            s.protected.retain(|p| *p != name);
            s.pausing.retain(|p| *p != name);
            match rule {
                Rule::Decide => {}
                Rule::Pause => s.pausing.push(name.clone()),
                Rule::Never => s.protected.push(name.clone()),
            }
        });
        self.show_apps(&window);
        self.show_one_app(&window);
        let app = core::diagnose::plain(app);
        let text = match (rule, was) {
            (Rule::Decide, Rule::Never) => format!("{app} is not protected any more."),
            (Rule::Decide, _) => format!("Headroom decides about {app} by itself."),
            (Rule::Pause, _) => {
                format!(
                    "{app} stands still when you have not used it for a minute. It goes on when you point at it."
                )
            }
            (Rule::Never, _) => format!("{app} is protected. Headroom never touches it."),
        };
        self.toast(&window, &text, "");
    }

    fn connect_trial(&self, window: &Main) {
        let screen = window.global::<Trial>();
        screen.set_rounds(core::trial::ROUNDS as i32);
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window.upgrade() {
                    act(&this, &window);
                }
            }
        };
        screen.on_begin(on(|this, window| {
            this.begin_trial(window, trial::rounds().into());
        }));
        screen.on_stop(on(|this, window| {
            this.stop_trial();
            window.global::<Trial>().set_phase(TrialPhase::Start);
        }));
        screen.on_copy_report(on(|this, window| this.toast(window, "Copied.", "")));
        let this = self.clone();
        screen.on_answer(move |index| {
            let mut pick = Pick::Same;
            self::pick(&Pick::ALL, index, &mut pick);
            if let Some(window) = this.window.upgrade() {
                this.answer_trial(&window, pick);
            }
        });
        window.on_trial_news(on(|this, window| {
            let post = this.state.borrow().test.post.clone();
            loop {
                let next = post.lock().ok().and_then(|mut list| list.pop_front());
                let Some((number, news)) = next else {
                    break;
                };
                if number == this.state.borrow().test.number {
                    this.show_trial(window, news);
                }
            }
        }));
    }

    fn connect_tasks(&self, window: &Main) {
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window.upgrade() {
                    act(&this, &window);
                }
            }
        };
        let clean = window.global::<Clean>();
        clean.on_look(on(|this, window| {
            window.global::<Clean>().set_phase(CleanPhase::Looking);
            this.start_job(Job::Look);
        }));
        clean.on_stop(on(|this, window| {
            this.state.borrow().stop_look.store(true, Ordering::Relaxed);
            window.global::<Clean>().set_phase(CleanPhase::Start);
        }));
        clean.on_move(on(|this, window| {
            let found = std::mem::take(&mut this.state.borrow_mut().found);
            if !found.is_empty() {
                window.global::<Clean>().set_phase(CleanPhase::Working);
                this.start_job(Job::Move(found));
            }
        }));
        clean.on_put_back(on(|this, _| this.start_job(Job::PutBack(None))));
        clean.on_destroy(on(|this, _| this.start_job(Job::Destroy)));
        clean.on_open_windows(on(|this, window| {
            this.open_place(window, diagnose::Place::Storage);
        }));
        let startup = window.global::<Startup>();
        startup.on_open_windows(on(|this, window| {
            this.open_place(window, diagnose::Place::Startup);
        }));
        let this = self.clone();
        startup.on_turn(move |index| {
            let item = usize::try_from(index)
                .ok()
                .and_then(|i| this.state.borrow().items.get(i).cloned());
            if let Some(item) = item {
                let on = !item.on;
                if let Some(window) = this.window.upgrade() {
                    // Switched by hand means now, or not at all.
                    this.change(&window, |s| s.delayed.retain(|key| *key != item.key));
                }
                this.start_job(Job::Turn(item, on));
            }
        });
        startup.on_look_deeper(on(|this, window| {
            window.global::<Startup>().set_looking(true);
            this.state.borrow_mut().hidden_asked = true;
            this.start_job(Job::Hidden(true));
        }));
        startup.on_open_security(on(|this, window| {
            this.open_place(window, diagnose::Place::Security);
        }));
        let this = self.clone();
        startup.on_show_file(move |index| {
            let file = usize::try_from(index)
                .ok()
                .and_then(|i| this.state.borrow().hidden_rows.get(i).map(|r| r.0.clone()));
            if let (Some(file), Some(window)) = (file, this.window.upgrade()) {
                this.show_in_windows(&window, std::path::Path::new(&file));
            }
        });
        let this = self.clone();
        startup.on_turn_hidden(move |index| {
            let item = usize::try_from(index)
                .ok()
                .and_then(|i| this.state.borrow().hidden_rows.get(i).cloned());
            if let Some((_, Some(item))) = item {
                let on = !item.on;
                this.start_job(Job::Turn(item, on));
            }
        });
        let this = self.clone();
        startup.on_later(move |index| {
            let item = usize::try_from(index)
                .ok()
                .and_then(|i| this.state.borrow().items.get(i).cloned());
            let (Some(item), Some(window)) = (item, this.window.upgrade()) else {
                return;
            };
            let waits = this.state.borrow().settings.delayed.contains(&item.key);
            if !waits && !window.global::<Options>().get_starts() {
                let text = "Headroom has to start with Windows for this. Switch that on in Settings first.";
                return this.toast(&window, text, "");
            }
            this.change(&window, |s| {
                s.delayed.retain(|key| *key != item.key);
                if !waits {
                    s.delayed.push(item.key.clone());
                }
            });
            // Windows must not start it as well. Later off means that Windows starts it again.
            this.start_job(Job::Turn(item, waits));
        });
        window.on_task_news(on(|this, window| {
            let post = this.state.borrow().task_news.clone();
            while let Some(news) = post.lock().ok().and_then(|mut list| list.pop_front()) {
                this.show_task(window, news);
            }
        }));
    }

    /// Puts the records right after the last run, and deletes files that have waited long enough.
    pub fn begin_tasks(&self, signed_in: bool) {
        if signed_in && !self.state.borrow().settings.delayed.is_empty() {
            self.state.borrow_mut().later = Some(Instant::now());
        }
        self.start_job(Job::Begin);
        self.look_at_startup();
    }

    /// Opens the apps that start later, once the rush after signing in is over.
    fn start_later(&self) {
        let Some(begun) = self.state.borrow().later else {
            return;
        };
        let busy = self.history.borrow().average(Series::Processor, 20.0);
        let waited = begun.elapsed();
        let quiet = waited >= LATER.0 && busy.is_some_and(|b| b < 0.5);
        if !quiet && waited < LATER.1 {
            return;
        }
        let list = {
            let mut state = self.state.borrow_mut();
            if state.items.is_empty() {
                // The list is still being read.
                return;
            }
            state.later = None;
            let delayed = &state.settings.delayed;
            let list = state.items.iter();
            // One that was switched on again has been started by Windows.
            list.filter(|i| !i.on && delayed.contains(&i.key))
                .cloned()
                .collect::<Vec<_>>()
        };
        if !list.is_empty() {
            self.start_job(Job::StartLater(list));
        }
    }

    /// Without Headroom nobody would open them later, so Windows starts them again.
    fn end_delays(&self, window: &Main) {
        let items: Vec<_> = {
            let state = self.state.borrow();
            let delayed = &state.settings.delayed;
            let waiting = state.items.iter();
            waiting
                .filter(|i| !i.on && delayed.contains(&i.key))
                .cloned()
                .collect()
        };
        self.change(window, |s| s.delayed.clear());
        for item in items {
            self.start_job(Job::Turn(item, true));
        }
    }

    /// Moves old temporary files away once a week, or sooner when space is short, but only while nobody is there.
    fn tidy_up(&self, window: &Main) {
        let now = crate::keeper::now();
        let due = {
            let state = self.state.borrow();
            let short = state
                .space
                .is_some_and(|(free, total)| free < 10 << 30 || free.saturating_mul(20) < total);
            let since = now.saturating_sub(state.settings.last_clean);
            state.settings.automatic
                && state.settings.auto_clean
                && state.paused.is_none()
                && since >= if short { 86_400 } else { 7 * 86_400 }
        };
        if self.state.borrow().settings.last_clean == 0 {
            // The first week is for getting to know Headroom.
            self.state.borrow_mut().settings.last_clean = now;
            self.save(window);
            return;
        }
        // An almost empty battery is for the person, not for tidying up.
        let power = || headroom_win::battery().is_none_or(|b| b.plugged || b.percent >= 30);
        if due && (cfg!(test) || headroom_win::idle_seconds() >= 300 && power()) {
            self.state.borrow_mut().settings.last_clean = now;
            self.save(window);
            self.start_job(Job::Tidy);
        }
    }

    /// Memory is almost full: says which app does it. The rules behind it allow one an hour. Not while Headroom is open,
    /// where the page of help says it, and not in a talk.
    pub fn say_alarm(&self, window: &Main, send: impl FnOnce(&str, &str) -> bool) {
        let Some((text, at)) = self.state.borrow_mut().alarm.take() else {
            return;
        };
        let wanted = self.state.borrow().settings.messages && !self.wish(window).open;
        if !wanted || at.elapsed() > ALARM_OLD {
            return;
        }
        if !send("Memory is almost full", &text) {
            // Something fills the screen, for example. It may be over in a moment.
            self.state.borrow_mut().alarm = Some((text, at));
        }
    }

    /// One silent message when help has made a difference. At most one an hour, never while Headroom is open.
    pub fn say_help(&self, window: &Main, send: impl FnOnce(&str, &str) -> bool) {
        let Some(text) = self.state.borrow_mut().kicked.take() else {
            return;
        };
        let state = self.state.borrow();
        let lately = state.whispered.is_some_and(|t| t.elapsed() < WHISPER);
        if state.settings.say_help && !lately && !self.wish(window).open {
            drop(state);
            if send("Headroom stepped in", &text) {
                self.state.borrow_mut().whispered = Some(Instant::now());
            }
        }
    }

    /// The person asked for this message, so it comes in any case.
    pub fn say_done(&self, window: &Main, send: impl FnOnce(&str, &str) -> bool) {
        let Some(text) = self.state.borrow_mut().done.take() else {
            return;
        };
        if self.wish(window).open || !send("You asked to be told", &text) {
            self.toast(window, &text, "");
        }
    }

    fn look_at_startup(&self) {
        self.state.borrow_mut().startup_read = Some(Instant::now());
        self.start_job(Job::List);
        // An almost empty battery is for the person, not for looking around.
        let power = headroom_win::battery().is_none_or(|b| b.plugged || b.percent >= 30);
        if power && self.state.borrow().settings.watch_startup {
            self.start_job(Job::Hidden(false));
        }
    }

    /// Remembers what starts in the places that Task Manager does not show, and finds out what is new there.
    fn note_hidden(&self, window: &Main, found: &headroom_win::Hidden) {
        use core::hidden::{compare, keys, learn};
        let looking = window.get_page() == Page::Startup && self.wish(window).open;
        let now = keys(&found.list, &found.folders);
        let mut borrowed = self.state.borrow_mut();
        let state = &mut *borrowed;
        let settings = &mut state.settings;
        let before = (settings.known_hidden.clone(), settings.gone_hidden.clone());
        let fresh = compare(
            &settings.known_hidden,
            &mut settings.gone_hidden,
            &now,
            &found.blind,
        );
        // What is marked on the page stays marked while the person is reading it.
        if !looking || fresh != core::hidden::Fresh::default() {
            state.fresh_hidden = fresh;
        }
        if looking || settings.known_hidden.is_empty() {
            learn(
                &mut settings.known_hidden,
                &mut settings.gone_hidden,
                &now,
                &found.blind,
            );
        }
        let changed = before.0 != settings.known_hidden || before.1 != settings.gone_hidden;
        drop(borrowed);
        if changed {
            self.save(window);
        }
    }

    /// Whether something came to a place that hardly any honest program uses, or came back after it was gone.
    fn odd_newcomer(&self) -> bool {
        let state = self.state.borrow();
        let Some(found) = &state.hidden else {
            return false;
        };
        let settings = &state.settings;
        // Once the person has seen the page, everything on it is known and nothing is gone.
        let news = |key: &String| {
            !settings.known_hidden.contains(key) || settings.gone_hidden.contains(key)
        };
        let odd: Vec<core::hidden::Found> = { found.list.iter() }
            .filter(|f| core::hidden::judge(f, &found.folders).level >= core::hidden::Level::Look)
            .cloned()
            .collect();
        core::hidden::keys(&odd, &found.folders).iter().any(news)
    }

    fn show_hidden(&self, window: &Main) {
        use core::hidden::{Level, Spot, heaps, judge, shown, summary};
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let Some(found) = &state.hidden else {
            return;
        };
        let startup = window.global::<Startup>();
        let (list, folders) = (&found.list, &found.folders);
        let mut keep = Vec::new();
        let mut rows = Vec::new();
        let fresh = |f: &core::hidden::Found| {
            let key = f.key();
            if state.fresh_hidden.back.contains(&key) {
                "It was gone and has come back."
            } else if state.fresh_hidden.new.contains(&key) {
                "New since you last looked."
            } else {
                ""
            }
        };
        let odd = shown(list, folders);
        // What is new is told even if nothing about it is odd.
        let usual = { list.iter() }
            .filter(|f| f.on && !fresh(f).is_empty())
            .filter(|f| judge(f, folders).level == Level::Usual)
            .map(|f| (f, judge(f, folders)));
        for (one, judged) in odd.into_iter().chain(usual) {
            let (place, meaning) = one.spot.told();
            let maker = one.maker.trim_end_matches('.');
            let maker = if maker.is_empty() {
                String::new()
            } else {
                format!("Made by {maker}.")
            };
            let detail = [fresh(one), &judged.why, &maker];
            let detail: Vec<&str> = detail.into_iter().filter(|t| !t.is_empty()).collect();
            let (status, word) = match judged.level {
                _ if !one.on => (Status::Unknown, "Switched off"),
                Level::Odd => (Status::Warning, "Unusual"),
                Level::Look => (Status::Unknown, "Worth a look"),
                Level::Leftover => (Status::Unknown, "Left over"),
                Level::Usual => (Status::Good, "Usual"),
            };
            // A long command would push everything else off the page.
            let mut line: String = one.line.chars().take(160).collect();
            if line.len() < one.line.len() {
                line += " and more";
            }
            rows.push(HiddenRow {
                name: one.name.as_str().into(),
                place: format!("{place}. {meaning}.").into(),
                detail: detail.join(" ").into(),
                line: line.into(),
                status,
                word: word.into(),
                can_show: !one.missing && !one.file.is_empty() && one.spot != Spot::Browser,
                can_turn: one.own.is_some(),
                on: one.on,
            });
            let item = one.own.as_ref().map(|key| core::startup::Item {
                place: core::startup::Place::Hidden,
                key: key.clone(),
                name: one.name.clone(),
                app: String::new(),
                maker: one.maker.clone(),
                on: one.on,
                missing: one.missing,
            });
            keep.push((one.file.clone(), item));
        }
        let heaps = heaps(list, folders).into_iter().map(|h| {
            let (name, meaning) = h.spot.told();
            HeapRow {
                name: name.into(),
                meaning: meaning.into(),
                names: h.names.into(),
                count: h.count.to_string().into(),
            }
        });
        startup.set_heaps(ModelRc::new(VecModel::from(heaps.collect::<Vec<_>>())));
        startup.set_hidden_note(summary(list, folders, &found.blind).into());
        startup.set_hidden(ModelRc::new(VecModel::from(rows)));
        startup.set_looking(false);
        state.hidden_rows = keep;
    }

    /// Finds out which startup apps came since the person last saw the list.
    fn note_startup(&self, window: &Main, items: &[core::startup::Item]) {
        let names = || items.iter().map(|i| i.key.clone()).collect::<Vec<_>>();
        // On these two pages the person switches them.
        let own = matches!(window.get_page(), Page::Startup | Page::History);
        let looking = own && self.wish(window).open;
        let mut state = self.state.borrow_mut();
        let known = &state.settings.known_startup;
        let new: Vec<String> = if known.is_empty() {
            Vec::new()
        } else {
            let new = items.iter().filter(|i| {
                let back = !looking && state.settings.off_startup.contains(&i.key);
                i.on && i.name != "Headroom" && (back || !known.contains(&i.key))
            });
            new.map(|i| i.key.clone()).collect()
        };
        let learn = (known.is_empty() || looking) && *known != names();
        let mut off = state.settings.off_startup.clone();
        if looking {
            off.clear();
        }
        for item in items.iter().filter(|i| !i.on) {
            if !off.contains(&item.key) {
                off.push(item.key.clone());
            }
        }
        let learn_off = off != state.settings.off_startup;
        if !looking || !new.is_empty() {
            let known = &state.settings.known_startup;
            state.back_startup = { new.iter() }
                .filter(|k| known.contains(*k))
                .cloned()
                .collect();
            state.new_startup = new;
        }
        if learn {
            state.settings.known_startup = names();
        }
        if learn || learn_off {
            state.settings.off_startup = off;
            drop(state);
            self.save(window);
        }
    }

    fn start_job(&self, job: Job) {
        let stop = Arc::new(AtomicBool::new(false));
        if job == Job::Look {
            self.state.borrow_mut().stop_look = stop.clone();
        }
        #[cfg(test)]
        {
            self.state.borrow_mut().jobs.push(job);
        }
        #[cfg(not(test))]
        {
            let (post, weak) = (self.state.borrow().task_news.clone(), self.window.clone());
            std::thread::spawn(move || {
                let news = tasks::run(job, &stop);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(mut list) = post.lock() {
                    list.push_back(news);
                }
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_task_news());
            });
        }
    }

    #[cfg(test)]
    pub fn jobs(&self) -> Vec<Job> {
        std::mem::take(&mut self.state.borrow_mut().jobs)
    }

    pub fn show_task(&self, window: &Main, news: tasks::News) {
        let clean = window.global::<Clean>();
        if let Some((found, left)) = news.found {
            let size: u64 = found.iter().map(|f| f.facts.size).sum();
            let rows = found.iter().map(|f| {
                let full = f.full();
                let part = |p: Option<&std::ffi::OsStr>| {
                    p.unwrap_or_default().to_string_lossy().to_string()
                };
                FileRow {
                    name: part(full.file_name()).into(),
                    place: part(full.parent().map(|p| p.as_os_str())).into(),
                    size: core::small_size_text(f.facts.size).into(),
                }
            });
            clean.set_rows(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
            clean.set_title(if found.is_empty() {
                "Nothing to move. Apps and Windows have already tidied up here.".into()
            } else {
                format!(
                    "{}, {}. Nothing has moved yet.",
                    core::clean::files_text(found.len()),
                    size_text(size)
                )
                .into()
            });
            clean.set_left(core::clean::left_text(&left).into());
            clean.set_phase(CleanPhase::Found);
            self.state.borrow_mut().found = found;
        } else if clean.get_phase() == CleanPhase::Working {
            clean.set_phase(CleanPhase::Start);
        }
        clean.set_held(match news.held {
            (0, _) => "".into(),
            (count, size) => format!(
                "Headroom keeps {}, {}.",
                core::clean::files_text(count),
                size_text(size)
            )
            .into(),
        });
        if let Some(told) = news.signin {
            show_signin(&window.global::<Startup>(), &told);
        }
        if let Some(teams) = news.teams {
            let startup = window.global::<Startup>();
            startup.set_services_note(core::services::note(&teams).into());
            let rows = teams.into_iter().map(|t| ServiceRow {
                name: t.name.into(),
                detail: t.detail.into(),
                size: size_text(t.memory).into(),
            });
            startup.set_services(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
        }
        if let Some(hidden) = news.hidden {
            self.note_hidden(window, &hidden);
            self.state.borrow_mut().hidden = Some(hidden);
            self.show_hidden(window);
        }
        if let Some(mut items) = news.items {
            self.note_startup(window, &items);
            // A row must not jump away from the finger that has just switched it.
            let shown = &self.state.borrow().items.clone();
            let place = |i: &core::startup::Item| {
                let same = |s: &core::startup::Item| (s.place, &s.key) == (i.place, &i.key);
                shown.iter().position(same).unwrap_or(usize::MAX)
            };
            items.sort_by_key(place);
            self.show_startup(window, &items);
            self.state.borrow_mut().items = items;
            self.show_begin(window);
        }
        if news.forgot {
            self.state.borrow_mut().changes.retain(|e| e.state.open());
        }
        self.state.borrow_mut().lines = news.lines;
        self.show_changes(window);
        if let Some(said) = news.said {
            self.toast(window, &said, "");
        }
    }

    /// What the person and the app itself did with it in the last days. Empty before some days are known.
    fn used_lately(&self, app: &str) -> String {
        let state = self.state.borrow();
        if app.is_empty() || state.watchdog.memory.days.len() < DAYS_KNOWN {
            return String::new();
        }
        let did = state.did[1].iter().find(|d| d.app == app);
        let holds = { state.apps.iter() }
            .find(|a| core::plain_name(&a.name) == app)
            .map_or(String::new(), |a| {
                format!(" It holds {} right now.", size_text(a.memory))
            });
        let time = core::today::time_text;
        match did {
            Some(d) if d.front >= 60.0 => {
                format!(
                    "You used it for {} in the last 7 days.{holds}",
                    time(d.front)
                )
            }
            Some(d) if d.work >= 60.0 => format!(
                "Never in front in the last 7 days, but it worked for {} in the background.{holds}",
                time(d.work)
            ),
            _ => format!("Never in front in the last 7 days, and it hardly worked.{holds}"),
        }
    }

    fn show_startup(&self, window: &Main, items: &[core::startup::Item]) {
        use core::startup::Place as From;
        let rows = items.iter().map(|item| {
            let mut detail = Vec::new();
            if self.state.borrow().new_startup.contains(&item.key) {
                let back = self.state.borrow().back_startup.contains(&item.key);
                detail.push(if back {
                    "It was off and has been switched on again since you last looked.".to_string()
                } else {
                    "New since you last looked.".to_string()
                });
            }
            let later = self.state.borrow().settings.delayed.contains(&item.key) && !item.on;
            if later {
                detail.push(
                    "Headroom opens it a minute or more after you sign in, when the laptop is quieter.".into(),
                );
            }
            if item.missing {
                detail.push("The program is not there any more, so nothing starts.".to_string());
            }
            if !item.maker.is_empty() {
                detail.push(format!("Made by {}.", item.maker.trim_end_matches('.')));
            }
            match item.place {
                From::Mine | From::Folder => {}
                From::Everyone => detail
                    .push("For everyone on this laptop. Change it in Windows Settings.".into()),
                From::Task => detail.push("A planned task. Task Manager does not show it.".into()),
                From::LockedTask => detail.push(
                    "A planned task that an administrator set up. Change it in Task Scheduler.".into(),
                ),
                From::Store => {
                    detail.push("Microsoft Store app. Change it in Windows Settings.".into())
                }
                // These have a card of their own.
                From::Hidden => {}
            }
            StartRow {
                r#use: self.used_lately(&item.app).into(),
                name: item.name.as_str().into(),
                detail: detail.join(" ").into(),
                on: item.on,
                can: core::startup::Place::CHANGEABLE.contains(&item.place),
                can_wait: core::startup::Place::CAN_WAIT.contains(&item.place),
                later,
            }
        });
        let startup = window.global::<Startup>();
        startup.set_rows(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
        let on = items.iter().filter(|i| i.on).count();
        startup.set_note(format!("{on} of {} start with Windows.", items.len()).into());
    }

    pub fn begin_trial(&self, window: &Main, rounds: Vec<Round>) {
        {
            let test = &mut self.state.borrow_mut().test;
            test.rounds = rounds;
            test.done.clear();
        }
        self.next_round(window);
    }

    fn stop_trial(&self) {
        let test = &mut self.state.borrow_mut().test;
        test.stop.store(true, Ordering::Relaxed);
        test.number += 1;
    }

    fn next_round(&self, window: &Main) {
        self.stop_trial();
        let stop = Arc::new(AtomicBool::new(false));
        let (number, post, round, at) = {
            let test = &mut self.state.borrow_mut().test;
            let at = test.done.len();
            let Some(round) = test.rounds.get(at).copied() else {
                return;
            };
            test.stop = stop.clone();
            (test.number, test.post.clone(), round, at)
        };
        window.global::<Trial>().set_round(at as i32 + 1);
        self.show_trial(window, trial::News::Step(0, 0.0));
        // The pictures and tests bring their own news.
        if cfg!(test) {
            return;
        }
        let weak = self.window.clone();
        std::thread::spawn(move || {
            trial::run(round, &stop, &|news| {
                if let Ok(mut list) = post.lock() {
                    list.push_back((number, news));
                }
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_trial_news());
            });
        });
    }

    pub fn show_trial(&self, window: &Main, news: trial::News) {
        let screen = window.global::<Trial>();
        match news {
            trial::News::Step(run, share) => {
                screen.set_run(run as i32);
                screen.set_share(share);
                screen.set_phase(TrialPhase::Running);
            }
            trial::News::Done(seconds) => {
                self.state.borrow_mut().test.seconds = seconds;
                screen.set_phase(TrialPhase::Ask);
            }
            trial::News::Failed(why) => {
                screen.set_phase(TrialPhase::Start);
                self.toast(window, why, "");
            }
        }
    }

    fn answer_trial(&self, window: &Main, pick: Pick) {
        let screen = window.global::<Trial>();
        if screen.get_phase() != TrialPhase::Ask {
            return;
        }
        let done = {
            let test = &mut self.state.borrow_mut().test;
            let Some(round) = test.rounds.get(test.done.len()).copied() else {
                return;
            };
            test.done.push(Done {
                round,
                pick,
                seconds: test.seconds,
            });
            if test.done.len() < test.rounds.len() {
                None
            } else {
                Some(test.done.clone())
            }
        };
        let Some(done) = done else {
            return self.next_round(window);
        };
        let (title, meaning) = core::trial::result(&done);
        let mut report = format!("Headroom blind test: {title}\r\n{meaning}\r\n");
        let mut rows = Vec::new();
        for (d, n) in done.iter().zip(1..) {
            let (first, second) = d.seconds;
            let truth = format!("{}. {first:.1} s and {second:.1} s.", d.truth_text());
            let said = format!("You said: {}", d.pick.word());
            report += &format!("Round {n}. {said}. {truth}\r\n");
            rows.push(TrialRow {
                name: format!("Round {n}").into(),
                answer: said.into(),
                truth: truth.into(),
                status: if d.right() {
                    Status::Good
                } else {
                    Status::Unknown
                },
            });
        }
        screen.set_title(title.into());
        screen.set_meaning(meaning.into());
        screen.set_rows(ModelRc::new(VecModel::from(rows)));
        screen.set_report(report.into());
        screen.set_phase(TrialPhase::Result);
        if trial::save(&done).is_err() {
            self.toast(
                window,
                "The answers could not be saved. Copy them as text.",
                "",
            );
        }
    }

    fn connect_options(&self, window: &Main) {
        let options = window.global::<Options>();
        options.on_choose_automatic(self.chooser(|s, on| s.automatic = on));
        let this = self.clone();
        options.on_choose_starts(move |on| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            // Tests must not change what starts on the laptop they run on.
            let done = cfg!(test)
                || std::env::current_exe()
                    .and_then(|own| headroom_win::start_with_windows(on.then_some(&*own)))
                    .is_ok();
            if done {
                window.global::<Options>().set_starts(on);
                if !on {
                    this.end_delays(&window);
                }
            } else {
                this.toast(
                    &window,
                    "Windows did not allow it. Nothing was changed. You can choose it in Windows Settings under Apps, Startup.",
                    "",
                );
            }
        });
        options.on_choose_eager(self.chooser(|s, i| pick(&Eager::ALL, i, &mut s.eager)));
        let this = self.clone();
        options.on_unprotect(move |app| this.protect(&app));
        options.on_choose_spacing(self.chooser(|s, i| pick(&SPACINGS, i, &mut s.spacing)));
        options.on_choose_corners(self.chooser(|s, i| pick(&Corners::ALL, i, &mut s.corners)));
        options.on_choose_strong_lines(self.chooser(|s, on| s.strong_lines = on));
        options.on_choose_messages(self.chooser(|s, on| s.messages = on));
        options.on_choose_remembering(self.chooser(|s, on| s.remember_switches = on));
        options
            .on_choose_space_alert(self.chooser(|s, i| pick(&SPACE_ALERTS, i, &mut s.space_alert)));
        options.on_choose_icon(self.chooser(|s, index: i32| {
            (s.live_icon, s.icon_number) = (index == 1, index == 2);
        }));
        options.on_choose_quick_click(self.chooser(|s, on| s.quick_click = on));
        options.on_choose_home(self.pair(|s, index, on| {
            if let Some(part) = s.home.get_mut(index) {
                *part = on;
            }
        }));
        options.on_choose_use(self.pair(|s, index, on| {
            if let Some(use_) = s.uses.get_mut(index) {
                *use_ = on;
                letters::uses(&s.uses);
            }
            // Tools for building programs are then never slowed down.
            if headroom_core::mine::USES.get(index) == Some(&"code") {
                s.coder = on;
            }
        }));
        self.connect_letters(window);
        self.connect_report(window);
        let this = self.clone();
        options.on_type_key(move |index, text| {
            if let (Some(window), Ok(index)) = (this.window.upgrade(), usize::try_from(index)) {
                let letter = crate::settings::one_letter(&text);
                let double = !letter.is_empty() && {
                    let settings = &this.state.borrow().settings;
                    settings.key_letters.contains(&letter)
                        || settings.help_letter == letter
                        || settings.quick_letter == letter
                };
                if double {
                    this.show_settings(&window);
                    return this.toast(&window, "Another line has this letter already.", "");
                }
                this.change(&window, |s| match s.key_letters.get_mut(index) {
                    Some(place) => *place = letter,
                    None if index == 3 => s.help_letter = letter,
                    None => s.quick_letter = letter,
                });
                this.set_slow_key(&window);
            }
        });
        let this = self.clone();
        options.on_check_number(move || {
            let weak = this.window.clone();
            std::thread::spawn(move || {
                let sum = std::env::current_exe().and_then(|own| headroom_win::sha256(&own));
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(move |window| {
                    window.global::<Options>().set_number(
                        sum.unwrap_or_else(|error| format!("Windows said: {error}"))
                            .into(),
                    );
                });
            });
        });
        let this = self.clone();
        options.on_choose_slow_key(move |on| {
            if let Some(window) = this.window.upgrade() {
                this.change(&window, |s| s.slow_key = on);
                this.set_slow_key(&window);
            }
        });
        self.set_slow_key(window);
        options.on_choose_recording(self.chooser(|s, on| s.long_recording = on));
        let this = self.clone();
        options.on_open_data(move || {
            let shown =
                settings::folder().map(|f| headroom_win::show_in_folder(&f.join("settings.toml")));
            if let (None | Some(Err(_)), Some(window)) = (shown, this.window.upgrade()) {
                this.toast(&window, "Windows could not open the folder.", "");
            }
        });
        let this = self.clone();
        options.on_forget_history(move || this.start_job(Job::Forget));
        let this = self.clone();
        options.on_show_results(move || {
            if let Some(window) = this.window.upgrade() {
                this.show_results(&window);
            }
        });
        let this = self.clone();
        options.on_find(move |text| {
            if let Some(window) = this.window.upgrade() {
                let settings = &this.state.borrow().settings;
                let found = crate::found::find(&text, settings.advanced, settings.automatic);
                window.global::<Options>().set_found(kit::model(found));
            }
        });
        let this = self.clone();
        options.on_copied_results(move || {
            if let Some(window) = this.window.upgrade() {
                this.toast(&window, "Copied. Read it before you give it to anyone.", "");
            }
        });
        options.on_choose_say_help(self.chooser(|s, on| s.say_help = on));
        options.on_choose_ahead(self.chooser(|s, on| s.ahead = on));
        options.on_choose_amount(self.chooser(|s, index: i32| {
            s.choose_amount(usize::try_from(index).unwrap_or(usize::MAX));
        }));
        options.on_choose_help_with(self.pair(|s, index, on| {
            // The first one is acting ahead, and has a switch of its own.
            if let Some(which) = s.helps().into_iter().nth(index + 1) {
                *which = on;
            }
        }));
        options.on_choose_message(self.pair(|s, index, on| {
            if let Some(what) = notices::Notice::ALL.get(index) {
                s.muted.retain(|m| m != what);
                if *what == notices::Notice::Startup {
                    s.watch_startup = on;
                }
                if !on {
                    s.muted.push(*what);
                }
            }
        }));
        options.on_choose_first_page(self.chooser(|s, index: i32| {
            let page = usize::try_from(index)
                .ok()
                .and_then(|i| FirstPage::ALL.get(i));
            s.first_page = page.copied().unwrap_or_default();
        }));
        options.on_choose_auto_clean(self.chooser(|s, on| s.auto_clean = on));
        let this = self.clone();
        options.on_forget_learned(move || {
            this.forget_past();
            this.order(Order::ForgetLearned);
        });
        let this = self.clone();
        options.on_show_readings(move || {
            let shown = readings_file().map(|path| headroom_win::show_in_folder(&path));
            if let (None | Some(Err(_)), Some(window)) = (shown, this.window.upgrade()) {
                this.toast(&window, "Windows could not open the folder.", "");
            }
        });
        let this = self.clone();
        options.on_delete_readings(move || {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            this.change(&window, |s| s.long_recording = false);
            let gone = readings_file().is_some_and(|path| fs::remove_file(path).is_ok());
            this.show_recording(&window);
            let said = if gone {
                "The long recording is deleted"
            } else {
                "The recording could not be deleted. It has stopped."
            };
            this.toast(&window, said, "");
        });
        let this = self.clone();
        options.on_delete_all(move || {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            // Stops the recordings first, so the files are not in use.
            this.change(&window, |s| {
                s.long_recording = false;
                s.remember_switches = false;
            });
            let stuck = { [readings_file(), record_file()].into_iter().flatten() }
                .filter(|path| path.exists() && fs::remove_file(path).is_err())
                .count();
            this.show_recording(&window);
            this.show_record(&window);
            this.order(Order::ForgetLearned);
            this.start_job(Job::Forget);
            this.toast(
                &window,
                if stuck == 0 {
                    "All your data is deleted"
                } else {
                    "A recording is still in use and could not be deleted. Try again."
                },
                "",
            );
        });
        let this = self.clone();
        options.on_type_background(move |text| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            if let Some(rgb) = core::colour::parse_colour(&text) {
                this.change(&window, |s| s.background = format!("#{rgb:06X}"));
            } else {
                this.toast(
                    &window,
                    "A colour code looks like #1E2A38. Nothing was changed.",
                    "",
                );
            }
        });
        let this = self.clone();
        options.on_show_record(move || {
            let shown = record_file().map(|path| headroom_win::show_in_folder(&path));
            if let (None | Some(Err(_)), Some(window)) = (shown, this.window.upgrade()) {
                this.toast(&window, "Windows could not open the folder.", "");
            }
        });
        let this = self.clone();
        options.on_delete_record(move || {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            // Stops the record first, so the file is not in use.
            this.change(&window, |s| s.remember_switches = false);
            let gone = record_file().is_some_and(|path| fs::remove_file(path).is_ok());
            this.show_record(&window);
            this.toast(
                &window,
                if gone {
                    "The record is deleted"
                } else {
                    "The record could not be deleted. It has stopped."
                },
                "",
            );
        });
    }

    /// Starts or stops the record of app switches to match the setting, and says how far it is.
    fn show_record(&self, window: &Main) {
        let Some(path) = record_file() else {
            return;
        };
        let wanted = self.state.borrow().settings.remember_switches;
        let mut recorded = headroom_win::switches_recorded(&path);
        let full = recorded.is_some_and(|(first, _)| headroom_win::record_is_full(first));
        {
            let mut state = self.state.borrow_mut();
            if !wanted || full {
                state.switches = None;
            } else if state.switches.is_none() && !cfg!(test) {
                // Without a recorder the text below says that it is not running.
                state.switches = Switches::start(&path).ok();
                recorded = headroom_win::switches_recorded(&path);
            }
        }
        let running = self.state.borrow().switches.is_some() || cfg!(test);
        let count = recorded.map_or(0, |(_, count)| count);
        let note = match (wanted, full) {
            (_, true) => format!("The four weeks are complete: {count} switches."),
            (true, _) if !running => "Windows did not allow it.".into(),
            (true, _) => format!("Recording while Headroom runs: {count} switches so far."),
            (false, _) if count > 0 => format!("Stopped. {count} switches are kept."),
            (false, _) => String::new(),
        };
        let options = window.global::<Options>();
        options.set_remembering(wanted && !full);
        options.set_remembered(note.into());
        options.set_has_record(path.exists());
    }

    /// Starts or stops the long recording to match the setting, and says how far it is.
    fn show_recording(&self, window: &Main) {
        let Some(path) = readings_file() else {
            return;
        };
        let mut state = self.state.borrow_mut();
        let wanted = state.settings.long_recording;
        if !wanted {
            state.record = None;
        } else if state.record.is_none() && !cfg!(test) {
            state.record = Record::open(path.clone()).ok();
        }
        let text = match &state.record {
            Some(record) if record.full() => "The 7 days are complete.".to_string(),
            Some(record) => format!(
                "Recording while Headroom runs: {} lines so far.",
                record.lines()
            ),
            None if wanted && !cfg!(test) => "Windows did not allow it.".into(),
            None => String::new(),
        };
        let options = window.global::<Options>();
        options.set_recording(wanted);
        options.set_recorded(text.into());
        options.set_has_readings(path.exists());
    }

    fn write_recording(&self, window: &Main) {
        let history = self.history.borrow();
        let minute = |series| history.average(series, 60.0);
        let share = |series| minute(series).map(|s| s * 100.0);
        let mut state = self.state.borrow_mut();
        let space = state
            .space
            .map(|(free, _)| free as f64 / f64::from(1 << 30));
        let Some(record) = state.record.as_mut().filter(|r| r.due()) else {
            return;
        };
        let values = [
            share(Series::Memory),
            share(Series::Processor),
            share(Series::Battery),
            minute(Series::Heat),
            space,
        ];
        // Right after the start nothing is measured yet, and a line of gaps helps nobody.
        if values[0].is_none() {
            return;
        }
        let worked = record.write(&headroom_win::local_time(), values).is_ok();
        drop((state, history));
        if worked {
            self.show_recording(window);
        }
    }

    /// Sends the most important message that is due, if any. `send` says whether Windows took it.
    pub fn send_notice(&self, window: &Main, send: impl FnOnce(&str, &str) -> bool) {
        let wanted = {
            let settings = &self.state.borrow().settings;
            settings.messages && !settings.muted.contains(&notices::Notice::Newer)
        };
        if wanted && !self.quiet() {
            letters::look_by_itself();
        }
        // The line on Home comes by itself too, also while somebody is looking.
        let newer = letters::newer();
        let number = newer.as_ref().map_or("", |(number, _)| number);
        if window.global::<Report>().get_newer() != number {
            self.show_newer(window, None);
        }
        // Someone who is looking at Headroom needs no message from it.
        if self.wish(window).open || !self.state.borrow().settings.messages {
            return;
        }
        let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
            return;
        };
        let now = now.as_secs();
        let newcomer = self.odd_newcomer();
        let due = {
            let state = self.state.borrow();
            let failing = state.danger.is_some()
                || state
                    .drive_health
                    .as_ref()
                    .is_some_and(|all| all.contains(&DriveHealth::Failing));
            let new = state.settings.watch_startup && (newcomer || !state.new_startup.is_empty());
            let limit = state.settings.space_alert.into();
            let stuck = state.watchdog.stuck.then_some(notices::Notice::Stuck);
            let changed = state
                .watchdog
                .has(headroom_core::watch::Kind::Changed)
                .then_some(notices::Notice::Changed);
            let end = state.watchdog.memory.battery_end;
            let ending = headroom_win::battery()
                .is_some_and(|b| headroom_core::battery::near_the_end(b.percent, b.plugged, end))
                .then_some(notices::Notice::Ending);
            ending
                .into_iter()
                .chain(stuck)
                .chain(changed)
                .chain(notices::needed(
                    failing,
                    state.space,
                    state.watchdog.has(headroom_core::watch::Kind::Promised),
                    state.weak_charger.1,
                    limit,
                    new,
                ))
                .chain(
                    { newer.as_ref() }
                        .filter(|(number, _)| *number != state.settings.told_newer)
                        .map(|_| notices::Notice::Newer),
                )
                .filter(|what| !state.settings.muted.contains(what))
                .find(|what| notices::allowed(&state.settings.told, *what, now))
        };
        // Not while somebody talks to people. It stays due.
        if let Some(what) = due.filter(|_| headroom_win::on_air(now).is_empty()) {
            let (title, text) = what.words();
            let news = newer.filter(|_| what == notices::Notice::Newer);
            let text = match &news {
                Some((_, words)) if !words.is_empty() => {
                    let end = if words.ends_with('.') { "" } else { "." };
                    format!("{words}{end} {text}")
                }
                _ => text.into(),
            };
            if send(title, &text) {
                let mut state = self.state.borrow_mut();
                notices::remember(&mut state.settings.told, what, now);
                state.said = Some(what);
                if let Some((number, _)) = news {
                    state.settings.told_newer = number;
                }
                drop(state);
                self.save(window);
            }
        }
    }

    /// A callback that changes one setting.
    fn chooser<T: 'static>(&self, edit: fn(&mut Settings, T)) -> impl Fn(T) + 'static {
        let this = self.clone();
        move |value| {
            if let Some(window) = this.window.upgrade() {
                this.change(&window, |s| edit(s, value));
            }
        }
    }

    /// A callback that switches one line of a list.
    fn pair(&self, edit: fn(&mut Settings, usize, bool)) -> impl Fn(i32, bool) + 'static {
        let this = self.clone();
        move |index, on| {
            if let (Some(window), Ok(index)) = (this.window.upgrade(), usize::try_from(index)) {
                this.change(&window, |s| edit(s, index, on));
            }
        }
    }

    pub fn change(&self, window: &Main, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.state.borrow_mut().settings);
        self.show_settings(window);
        self.save(window);
        self.tell(window);
        self.send_rules();
    }

    /// Home learns from the pages that are opened.
    fn came_to(&self, window: &Main) {
        let page = page_word(window.get_page());
        self.show_newer(window, None);
        if window.get_page() == Page::Report {
            self.open_report(window);
        } else {
            self.state.borrow_mut().came_from = page.clone();
        }
        crate::letters::note(&headroom_core::letter::Thing {
            place: Some(page.clone()),
            ..crate::letters::thing("page")
        });
        if window.get_page() == Page::Home {
            return self.show_mine(window);
        }
        let today = keeper::now() / 86_400;
        headroom_core::mine::came(&mut self.state.borrow_mut().settings.visits, &page, today);
        self.save(window);
    }

    /// The numbers and the ways that this person comes for.
    fn show_mine(&self, window: &Main) {
        let state = self.state.borrow();
        let (visits, uses) = (&state.settings.visits, &state.settings.uses);
        let today = keeper::now() / 86_400;
        let battery = cfg!(test) || headroom_win::battery().is_some();
        let (three, learned) = headroom_core::mine::glances(visits, uses, battery, today);
        let pages = |words: Vec<&str>| kit::model(words.into_iter().filter_map(page_of).collect());
        let options = window.global::<Options>();
        options.set_glances(pages(three));
        options.set_glances_learned(learned);
        options.set_ways(pages(headroom_core::mine::ways(visits, today)));
        options.set_uses(kit::model(uses.to_vec()));
    }

    /// The part of the settings about the log for the maker.
    fn connect_letters(&self, window: &Main) {
        let options = window.global::<Options>();
        let this = self.clone();
        options.on_forget_ways(move || {
            if let Some(window) = this.window.upgrade() {
                this.change(&window, |s| s.visits.clear());
                this.toast(&window, "Home starts to learn again", "");
            }
        });
        let this = self.clone();
        options.on_choose_sharing(move |on| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            let known = this.state.borrow().settings.log_number.clone();
            let number = Some(known).filter(|n| !n.is_empty());
            let number = number.or_else(|| on.then(letters::number).flatten());
            if on && number.is_none() {
                return this.toast(
                    &window,
                    "Windows gave no random number, so nothing is sent.",
                    "",
                );
            }
            letters::choose(number.as_deref().filter(|_| on));
            if on && !this.state.borrow().settings.sharing {
                letters::uses(&this.state.borrow().settings.uses);
            }
            this.change(&window, |s| {
                (s.sharing, s.log_number) = (on, number.unwrap_or_default());
            });
        });
        let this = self.clone();
        options.on_see_sent(move || {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            match letters::last_letter().filter(|path| path.exists()) {
                Some(path) => {
                    if headroom_win::show_in_folder(&path).is_err() {
                        this.toast(&window, "Windows could not open the folder.", "");
                    }
                }
                None => this.toast(&window, "Nothing was sent yet, so there is no letter.", ""),
            }
        });
        let this = self.clone();
        options.on_forget_sent(move || {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            let number = this.state.borrow().settings.log_number.clone();
            if number.is_empty() {
                return this.toast(&window, "Nothing was ever sent from this laptop.", "");
            }
            letters::choose(None);
            this.change(&window, |s| s.sharing = false);
            this.apart(move |tell| tell(kit::News::Forgot(letters::forget(&number))));
        });
    }

    fn connect_report(&self, window: &Main) {
        let page = window.global::<Report>();
        let this = self.clone();
        page.on_send(move || {
            if let Some(window) = this.window.upgrade() {
                this.send_report(&window);
            }
        });
        let this = self.clone();
        page.on_begin(move |kind, text| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            let page = window.global::<Report>();
            page.set_kind(kind);
            page.set_text(text);
            page.set_phase(ReportPhase::Writing);
            window.set_page(Page::Report);
        });
        let this = self.clone();
        page.on_look_newer(move || {
            if let Some(window) = this.window.upgrade() {
                if headroom_core::store::from_store() {
                    let said = "The Microsoft Store brings new versions by itself. Its page for updates is open.";
                    window.global::<Report>().set_looked(said.into());
                    headroom_win::open_store_updates();
                    return;
                }
                window.global::<Report>().set_looked("Looking".into());
                this.apart(|tell| tell(kit::News::Looked(letters::look_newer())));
            }
        });
        let this = self.clone();
        page.on_get_newer(move || {
            if let Some(window) = this.window.upgrade()
                && !headroom_win::open_download()
            {
                this.toast(&window, "Windows could not open that page.", "");
            }
        });
    }

    /// What goes along is shown before anything can be sent.
    fn open_report(&self, window: &Main) {
        let page = window.global::<Report>();
        page.set_note("".into());
        if page.get_phase() == ReportPhase::Failed || page.get_phase() == ReportPhase::Sent {
            page.set_phase(ReportPhase::Writing);
        }
        let from = self.state.borrow().came_from.clone();
        let mistake = crate::settings::last_mistake();
        let along = core::report::goes_along(&from, &letters::laptop(), mistake.as_deref());
        page.set_along(along.into());
    }

    fn send_report(&self, window: &Main) {
        let page = window.global::<Report>();
        let text = core::report::tidy(&page.get_text());
        if !core::report::enough(&text) {
            page.set_note("Write a few words first, so that it can be found and repaired.".into());
            return;
        }
        page.set_note("".into());
        page.set_phase(ReportPhase::Sending);
        let kind = usize::try_from(page.get_kind()).unwrap_or(0);
        let (from, person) = {
            let state = self.state.borrow();
            let settings = &state.settings;
            let person = settings.sharing.then(|| settings.log_number.clone());
            (state.came_from.clone(), person)
        };
        self.apart(move |tell| {
            let arrived = letters::report(kind, &text, &from, person.as_deref());
            tell(kit::News::Reported(arrived));
        });
    }

    pub fn reported(&self, window: &Main, arrived: bool) {
        let page = window.global::<Report>();
        if arrived {
            page.set_text("".into());
            page.set_phase(ReportPhase::Sent);
        } else {
            page.set_phase(ReportPhase::Failed);
            page.set_note("It could not be sent, probably because there is no internet. Your words are still here, so press Send again later.".into());
        }
    }

    /// `reached` is only given after somebody asked for it.
    pub fn show_newer(&self, window: &Main, reached: Option<bool>) {
        let page = window.global::<Report>();
        let (number, words) = letters::newer().unwrap_or_default();
        if let Some(reached) = reached {
            let said = match (reached, number.is_empty()) {
                (false, _) => "The internet did not answer. Try again later.".into(),
                (true, true) => "This is the newest version.".into(),
                (true, false) => format!("Version {number} is ready. {words}"),
            };
            page.set_looked(said.into());
        }
        page.set_newer(number.into());
        page.set_newer_words(words.into());
    }

    /// The database has answered whether everything of this laptop is gone.
    pub fn forgot(&self, window: &Main, gone: bool) {
        if gone {
            self.change(window, |s| s.log_number.clear());
        }
        let said = if gone {
            "Everything this laptop sent is deleted, and sending is off"
        } else {
            "Sending is off, but the internet did not answer. Try again later to delete what was sent."
        };
        self.toast(window, said, "");
    }

    /// Changes every setting at once, with Undo.
    fn replace(&self, window: &Main, new: Settings, said: &str) {
        let before = self.state.borrow().settings.clone();
        self.change(window, |s| *s = new);
        self.state.borrow_mut().before = Some(before);
        self.toast(window, said, "Undo");
    }

    fn save(&self, window: &Main) {
        let result = settings::save(&self.state.borrow().settings);
        if result.is_err() {
            self.toast(
                window,
                "Could not save your settings. They last until you quit.",
                "",
            );
        }
    }

    fn show_settings(&self, window: &Main) {
        self.apply_look(window);
        let state = self.state.borrow();
        let settings = &state.settings;
        fn place<T: PartialEq>(list: &[T], item: &T) -> i32 {
            list.iter().position(|x| x == item).map_or(-1, |i| i as i32)
        }
        window.set_look(place(&Look::ALL, &settings.look));
        window.set_font(place(&FONTS, &settings.font.as_str()));
        window.set_text_size(place(&TEXT_SIZES, &settings.text_size));
        window.set_speed(place(&SPEEDS, &settings.every));
        window.set_still_chosen(settings.less_movement);
        window.set_advanced(settings.advanced);
        window.set_coder(settings.coder);
        window.set_level(settings.level());
        window.set_closed_chosen(settings.hide_sidebar);
        window.set_on_right(settings.sidebar_right);
        window.set_accent_text(settings.accent.as_str().into());
        let asked = core::colour::parse_colour(&settings.accent);
        window.set_accent(asked.map_or(-1, |rgb| match place(&look::ACCENTS, &rgb) {
            -1 => -2,
            i => i,
        }));
        let used = look::accent(settings, state.theme.unwrap_or(Theme::Paper)).map(|c| c.0);
        window.set_accent_note(if used == asked {
            "Pick one or type a code. Headroom keeps it readable.".into()
        } else {
            format!(
                "Shown as #{:06X}, because your colour is hard to read on this look.",
                used.unwrap_or_default()
            )
            .into()
        });
        let options = window.global::<Options>();
        options.set_spacing(place(&SPACINGS, &settings.spacing));
        options.set_corners(place(&Corners::ALL, &settings.corners));
        options.set_strong_lines(settings.strong_lines);
        options.set_background(settings.background.as_str().into());
        let own = look::own_palette(settings);
        window.get_looks().set_row_data(
            Look::ALL.len() - 1,
            swatch("Your own", [own.canvas, own.text, own.accent], false),
        );
        options.set_own_look(settings.look == Look::Own);
        options.set_automatic(settings.automatic);
        options.set_say_help(settings.say_help);
        options.set_ahead(settings.ahead);
        options.set_amount(settings.amount().map_or(-1, |index| index as i32));
        options.set_help_with(crate::kit::model(vec![
            settings.help_processor,
            settings.help_memory,
            settings.help_drive,
            settings.help_heat,
            settings.help_pause,
            settings.open_early,
            settings.save_power,
            settings.sleep_browsers,
        ]));
        options.set_kinds(crate::kit::model(
            { notices::Notice::ALL.iter() }
                .map(|what| MessageRow {
                    name: what.words().0.into(),
                    detail: what.when().into(),
                    on: !settings.muted.contains(what)
                        && (*what != notices::Notice::Startup || settings.watch_startup),
                })
                .collect(),
        ));
        options.set_first_page(place(&FirstPage::ALL, &settings.first_page));
        options.set_auto_clean(settings.auto_clean);
        options.set_eager(place(&Eager::ALL, &settings.eager));
        options.set_protected(ModelRc::new(VecModel::from_iter(
            settings.protected.iter().map(SharedString::from),
        )));
        options.set_messages(settings.messages);
        options.set_space_alert(place(&SPACE_ALERTS, &settings.space_alert));
        options.set_icon(if settings.icon_number {
            2
        } else {
            i32::from(settings.live_icon)
        });
        options.set_quick_click(settings.quick_click);
        options.set_home_shows(kit::model(settings.home.to_vec()));
        options.set_sharing(settings.sharing);
        options.set_from_store(headroom_core::store::from_store());
        options.set_sharing_answered(
            settings.toured || settings.declined || !settings.log_number.is_empty(),
        );
        options.set_sharing_note(letters::standing(settings.sharing).into());
        options.set_letters(kit::model(
            settings
                .key_letters
                .iter()
                .chain([&settings.help_letter, &settings.quick_letter])
                .map(SharedString::from)
                .collect(),
        ));
        options.set_slow_key(settings.slow_key);
        options.set_pausing(ModelRc::new(VecModel::from_iter(
            settings.pausing.iter().map(SharedString::from),
        )));
        drop(state);
        self.show_mine(window);
        self.show_record(window);
        self.show_recording(window);
    }

    pub fn apply_look(&self, window: &Main) {
        let theme = look::apply(window, &self.state.borrow().settings);
        // The own look can turn from light to dark without becoming another look.
        let changed = self.state.borrow_mut().theme.replace(theme) != Some(theme);
        if changed || theme == Theme::Own {
            self.dark_title_bar(window, theme);
        }
    }

    /// Asks for a place on another thread, does the work there, and says how it went.
    pub fn with_file(
        &self,
        window: &Main,
        ask: impl FnOnce(isize) -> Option<PathBuf> + Send + 'static,
        work: impl FnOnce(PathBuf) -> std::io::Result<String> + Send + 'static,
        then: fn(&Main, String),
    ) {
        let owner = native_handle(window.window()).unwrap_or_default();
        let weak = self.window.clone();
        std::thread::spawn(move || {
            let Some(path) = ask(owner) else {
                return;
            };
            let result = work(path);
            // Fails only if the app is already closing.
            let _ = weak.upgrade_in_event_loop(move |window| match result {
                Ok(text) => then(&window, text),
                Err(error) => {
                    window.invoke_say(format!("That did not work. Windows said: {error}").into());
                }
            });
        });
    }

    fn save_settings_file(&self, window: &Main) {
        let Ok(text) = self.state.borrow().settings.to_share() else {
            return self.toast(window, "Could not write your settings as text.", "");
        };
        self.with_file(
            window,
            |owner| headroom_win::ask_save(owner, "headroom-settings", "Headroom settings", "toml"),
            move |path| fs::write(path, text).map(|()| "Settings saved".into()),
            |window, said| window.invoke_say(said.into()),
        );
    }

    /// Sums that say how much Headroom helped here. The person copies them, nothing is sent.
    fn show_results(&self, window: &Main) {
        let state = self.state.borrow();
        let settings = &state.settings;
        let yes = |on: bool| if on { "on" } else { "off" }.to_string();
        let mut laptop = vec![("Headroom", env!("CARGO_PKG_VERSION").to_string())];
        if let Some(build) = headroom_win::windows_build() {
            laptop.push(("Windows build", build.to_string()));
        }
        if let Ok(chip) = std::env::var("PROCESSOR_IDENTIFIER") {
            laptop.push(("Processor", chip));
        }
        if let Some(memory) = headroom_win::memory() {
            laptop.push(("Memory", size_text(memory.total)));
        }
        laptop.push(("Processor threads", headroom_win::processors().to_string()));
        laptop.push(("Automatic help", yes(settings.automatic)));
        laptop.push(("Early opening", yes(settings.open_early)));
        laptop.push((
            "Clearing memory of Windows",
            yes(window.global::<Tools>().get_deeper()),
        ));
        let events = &state.watchdog.memory.events;
        let mut text = core::results::results(&laptop, events, crate::keeper::now());
        text += &match crate::settings::last_mistake() {
            Some(mistake) => format!("\r\nLast mistake of Headroom itself: {mistake}"),
            None => "\r\nMistakes of Headroom itself: none noted".into(),
        };
        let options = window.global::<Options>();
        let feels = usize::try_from(options.get_feels()).ok();
        if let Some(feels) = feels.and_then(|i| ["faster", "the same", "slower"].get(i)) {
            text += &format!("\r\nThe laptop feels: {feels}");
        }
        for (about, said) in [
            ("Unclear or not working", options.get_unclear()),
            ("Missed", options.get_missed()),
        ] {
            let said: String = said.trim().chars().take(LONGEST_ANSWER).collect();
            if !said.is_empty() {
                text += &format!("\r\n{about}: {said}");
            }
        }
        options.set_results(text.into());
    }

    fn save_readings(&self, window: &Main) {
        let table = self.history.borrow().table();
        self.with_file(
            window,
            |owner| {
                headroom_win::ask_save(owner, "headroom-readings", "Table for spreadsheets", "csv")
            },
            move |path| fs::write(path, table).map(|()| "Readings of the last hour saved".into()),
            |window, said| window.invoke_say(said.into()),
        );
    }

    fn load_settings_file(&self, window: &Main) {
        self.with_file(
            window,
            |owner| headroom_win::ask_open(owner, "Headroom settings", "toml"),
            |path| {
                if fs::metadata(&path)?.len() > LARGEST_SETTINGS {
                    return Ok(String::new());
                }
                // Text that cannot be read is treated like any other wrong file.
                Ok(fs::read_to_string(path).unwrap_or_default())
            },
            |window, text| window.invoke_settings_read(text.into()),
        );
    }

    pub fn use_shared(&self, window: &Main, text: &str) {
        let new = Settings::from_shared(text, &self.state.borrow().settings);
        match new {
            Some(new) => self.replace(window, new, "Settings loaded"),
            None => self.toast(
                window,
                "That is not a Headroom settings file. Nothing was changed.",
                "",
            ),
        }
    }

    fn dark_title_bar(&self, window: &Main, theme: Theme) {
        if let Some(handle) = native_handle(window.window()) {
            let settings = &self.state.borrow().settings;
            let colours = look::title_bar(settings, theme);
            headroom_win::title_bar(handle, look::dark(settings, theme), colours);
            headroom_win::no_second_name(handle);
        }
    }

    pub fn toast(&self, window: &Main, text: &str, action: &str) {
        window.set_toast(text.into());
        window.set_toast_action(action.into());
        let weak = self.window.clone();
        self.state
            .borrow()
            .toast
            .start(slint::TimerMode::SingleShot, TOAST, move || {
                if let Some(window) = weak.upgrade() {
                    window.set_toast("".into());
                }
            });
    }

    pub fn restore_place(&self, window: &Main) {
        let Some(place) = self.state.borrow().settings.place else {
            return;
        };
        let scale = window.window().scale_factor();
        if (300.0..=10_000.0).contains(&place.width) && (300.0..=10_000.0).contains(&place.height) {
            window
                .window()
                .set_size(slint::LogicalSize::new(place.width, place.height));
        }
        // The screen it was on may be unplugged now.
        if headroom_win::on_a_screen(place.x, place.y, (place.width * scale) as u32) {
            window
                .window()
                .set_position(slint::PhysicalPosition::new(place.x, place.y));
        }
    }

    fn keep_place(&self, window: &Main) {
        let window = window.window();
        if !window.is_visible() || window.is_minimized() || window.is_maximized() {
            return;
        }
        let (at, size) = (
            window.position(),
            window.size().to_logical(window.scale_factor()),
        );
        self.state.borrow_mut().settings.place = Some(Place {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
        });
    }

    fn hide(&self, window: &Main) {
        self.keep_place(window);
        self.save(window);
        // Fails only if the window is already gone.
        let _ = window.hide();
        if window.global::<Trial>().get_phase() != TrialPhase::Result {
            self.stop_trial();
            window.global::<Trial>().set_phase(TrialPhase::Start);
        }
        self.tell(window);
        self.rest_soon();
    }

    /// Without a window most of what was drawn and read is not needed any more, so its memory goes back to Windows. A
    /// little later, because somebody who has just closed it may open it again.
    pub fn rest_soon(&self) {
        let this = self.clone();
        slint::Timer::single_shot(REST_AFTER, move || {
            let open = this.window.upgrade().is_some_and(|w| this.wish(&w).open);
            if !cfg!(test) && !open && this.state.borrow().quick.is_none() {
                headroom_win::rest_myself();
            }
        });
    }

    pub fn show(&self, window: &Main) {
        if !window.window().is_visible() {
            if window.show().is_err() {
                return;
            }
            self.restore_place(window);
        }
        window.window().set_minimized(false);
        if let Some(theme) = self.state.borrow().theme {
            self.dark_title_bar(window, theme);
        }
        if let Some(handle) = native_handle(window.window()) {
            headroom_win::bring_forward(handle);
        }
        self.tell(window);
    }

    pub fn quit(&self, window: &Main) {
        self.keep_place(window);
        self.save(window);
        // Fails only if the loop has already stopped.
        let _ = slint::quit_event_loop();
    }

    /// Shows new readings. Returns the text for the tray icon.
    pub fn show_readings(&self, window: &Main, readings: Readings) -> String {
        let headline = readings.memory.as_ref().map_or_else(
            || "Memory could not be read.".to_string(),
            |m| format!("Memory is {:.0}% used.", m.share() * 100.0),
        );
        let headline = readings.processor.map_or(headline.clone(), |busy| {
            format!("{headline} The processor is {:.0}% busy.", busy * 100.0)
        });
        if let Some(said) = &readings.said {
            self.toast(window, said, "");
        }
        if let Some(changes) = readings.changes {
            let open = changes.iter().filter(|e| e.state.open());
            let calm = open.filter(|e| e.how == How::Pause);
            let calm = calm.map(|e| e.app.clone()).collect();
            let mut state = self.state.borrow_mut();
            (state.calm, state.changes) = (calm, changes);
        }
        self.show_changes(window);
        {
            let mut state = self.state.borrow_mut();
            state.first = readings.first;
            state.waits = readings.waits;
            state.done = readings.done.or(state.done.take());
        }
        if let Some(answer) = readings.answer {
            self.state.borrow_mut().answer = Some(("It is slow right now", answer));
        }
        if let Some(text) = readings.alarm {
            self.state.borrow_mut().alarm = Some((text, Instant::now()));
        }
        if readings.kicked.is_some() {
            self.state.borrow_mut().kicked = readings.kicked;
        }
        if let Some(learned) = readings.learned {
            show_learned(window, &learned);
            self.show_known(window, &learned);
        }
        if let Some(all) = &readings.troubles {
            self.show_troubles(window, all);
        }
        if let Some(did) = readings.did {
            self.state.borrow_mut().did = did;
            self.show_did(window);
        }
        self.state.borrow_mut().saves = readings.saves;
        if let Some(told) = readings.energy {
            show_energy(&window.global::<Live>(), &self.lists.energy, &told);
        } else {
            let on = self.state.borrow().settings.automatic;
            no_energy(&window.global::<Live>(), &self.lists.energy, on);
        }
        if readings.danger.is_some() {
            self.state.borrow_mut().danger = readings.danger;
        }
        if let Some(story) = readings.story {
            self.show_more_memory(window, &story.days);
            let taste = || headroom_core::suggest::Taste::from_numbers(&story.taste);
            self.state.borrow_mut().home.taste.get_or_insert_with(taste);
            {
                let mut state = self.state.borrow_mut();
                let learned = || core::ask::Learned::from_numbers(&story.asked);
                state.asking.learned.get_or_insert_with(learned);
                if state.whole.last.is_none() {
                    state.whole.last = crate::whole::from_numbers(&story.checked);
                }
            }
            self.state.borrow_mut().watchdog.memory = story;
            self.show_memory(window);
            self.show_growth(window);
            if window.get_page() == Page::Settings {
                self.show_rules(window);
            }
        }
        if let Some(last) = readings.last {
            self.state.borrow_mut().last = last;
            self.show_just(window);
        }
        self.state.borrow_mut().watchdog.stuck = readings.smooth.stuck.is_some();
        let used = readings.memory.as_ref().map(Memory::share);
        let trouble = readings.smooth.trouble.is_some();
        self.state.borrow_mut().icon = used.map(|share| (share, trouble));
        self.show_loop(
            window,
            &readings.smooth,
            [used, readings.processor],
            readings.what_if.as_deref(),
        );
        self.show_smooth(window, &readings.smooth);
        let full = readings.memory.as_ref().map(core::Memory::share);
        self.mind_rules(window, readings.time, full);
        self.start_later();
        self.tidy_up(window);
        self.mind_offers(window);
        window
            .global::<Live>()
            .set_helping(if self.state.borrow().paused.is_some() {
                "Resting. It goes on by itself.".into()
            } else if self.resting_by_rule() && !readings.helping.is_empty() {
                "Resting, because one of your own rules says so.".into()
            } else {
                readings.helping.as_str().into()
            });
        if readings.space.is_some() {
            self.state.borrow_mut().space = readings.space;
        }
        let snapshot = readings.snapshot.unwrap_or_default();
        {
            let mut state = self.state.borrow_mut();
            state.connected = snapshot.connected;
            state.asking_memory.clone_from(&readings.memory);
            state.battery.clone_from(&snapshot.battery);
            state.uptime = Some(snapshot.uptime);
            let alone = snapshot.battery.as_ref().filter(|b| !b.plugged);
            state.charge = alone.map(|b| f64::from(b.percent) / 100.0);
        }
        self.state.borrow_mut().draining = snapshot.battery.as_ref().map(|b| {
            // A full battery may lose a little on purpose.
            b.plugged && b.percent < 95 && b.rate.is_some_and(|r| r < -1000)
        });
        if let Some(battery) = &snapshot.battery {
            let mut state = self.state.borrow_mut();
            let draining = state.draining == Some(true);
            let left = state
                .weak_charger
                .0
                .see(readings.time, battery.percent, draining);
            state.weak_charger.1 = left.is_some();
        }
        let since = {
            let mut history = self.history.borrow_mut();
            let since = readings.time - history.latest_time();
            if since > HOLE.max(2.5 * readings.seconds) {
                let mut none = [None; history::Series::ALL.len()];
                for (at, memory, busy) in sampler::pulses(history.latest_time(), readings.time) {
                    (none[0], none[1]) = (memory, busy);
                    history.push(at, readings.seconds, none);
                }
            }
            history.push(
                readings.time,
                readings.seconds,
                [
                    readings.memory.as_ref().map(Memory::share),
                    readings.processor,
                    snapshot.disk,
                    snapshot.download,
                    snapshot.upload,
                    snapshot.graphics,
                    snapshot
                        .battery
                        .as_ref()
                        .map(|b| f64::from(b.percent) / 100.0),
                    snapshot.heat,
                    snapshot.depth.as_ref().and_then(|d| d.megahertz),
                    snapshot.depth.as_ref().and_then(|d| d.watts),
                ],
            );
            since
        };
        charts::advance(window, since);
        self.write_recording(window);
        let over = self
            .state
            .borrow()
            .paused
            .is_some_and(|t| Instant::now() >= t);
        if over {
            self.pause(None);
        }
        let due = self.state.borrow().startup_read;
        if due.is_some_and(|t| t.elapsed() >= STARTUP_EVERY) {
            self.look_at_startup();
        }
        self.tell(window);
        let (Some(processes), true) = (readings.processes, self.wish(window).open) else {
            // Out of sight, nothing is drawn.
            self.state.borrow_mut().sampled = None;
            return headline;
        };

        self.apply_look(window);
        let mut errors = Vec::new();
        if readings.memory.is_none() {
            errors.push("GlobalMemoryStatusEx gave no answer".to_string());
        }
        match processes {
            Ok(processes) => self.take_processes(processes, readings.time),
            Err(error) => errors.push(format!("Process list: {error}")),
        }
        window.set_error(errors.join("\n").into());
        { self.history.borrow_mut() }.push_who(&self.state.borrow().apps, &snapshot.cores);
        self.show_apps(window);
        self.show_writers(window);
        if window.get_page() == Page::Settings {
            let names = window.global::<crate::ui::Names>();
            names.set_fixed(fixed_text(&core::guard::all_untouchable()).into());
        }
        self.show_one_app(window);
        self.show_checkup(window, readings.memory.as_ref(), &snapshot);
        self.show_live(
            window,
            readings.memory.as_ref(),
            readings.processor,
            &snapshot,
        );
        headline
    }

    fn show_smooth(&self, window: &Main, smooth: &Smooth) {
        let (times, more) = smooth.made;
        if times > self.state.borrow().made {
            self.state.borrow_mut().made = times;
            let mut history = self.history.borrow_mut();
            let now = history.latest_time();
            history.mark(now, &format!("Headroom made room: {}", size_text(more)));
        }
        let live = window.global::<Live>();
        live.set_resting(self.state.borrow().paused.is_some());
        live.set_stutters(match smooth.hitches {
            0 => "None noticed".into(),
            1 => "1 noticed".into(),
            n => format!("{n} noticed").into(),
        });
        live.set_stutters_note(match (smooth.hitches, smooth.app_itself) {
            (0, _) => "In the last day, while Headroom ran".into(),
            (_, 0) => "Something held the laptop up".into(),
            (all, own) if all == own => "Those apps were slow by themselves".into(),
            (_, own) => format!("{own} of them: the app itself was slow").into(),
        });
        live.set_eased(match smooth.eased {
            0 => "Not needed yet".into(),
            1 => "Once".into(),
            n => format!("{n} times").into(),
        });
        live.set_pressure(
            smooth
                .trouble
                .map_or("Nothing", |cause| match cause {
                    core::smooth::Cause::Memory => "Memory is full",
                    core::smooth::Cause::Drive => "The drive is behind",
                    core::smooth::Cause::Heat => "Heat",
                    core::smooth::Cause::Processor => "The processor",
                })
                .into(),
        );
        crate::watchdog::show_mind(&live, smooth);
        {
            let mut state = self.state.borrow_mut();
            state.risk = (smooth.risk.chance, crate::watchdog::chance_text(smooth));
            state.expects = { smooth.expects.iter() }
                .map(|(app, chance, _)| (app.clone(), *chance))
                .collect();
            state.warned = smooth.warned;
        }
        if let Some(answer) = smooth.answer {
            live.set_answer(if answer < 1.0 {
                "Under 1 ms".into()
            } else {
                format!("{answer:.0} ms").into()
            });
        }
    }

    /// The open change of an app, if it is calm now.
    fn calm_batch(&self, app: &str) -> Option<i64> {
        let state = self.state.borrow();
        let active = |e: &&Entry| e.state.open() && e.how.holds_back() && e.app == app;
        state.changes.iter().find(active).map(|e| e.batch)
    }

    fn connect_doctor(&self, window: &Main) {
        let doctor = window.global::<Doctor>();
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window.upgrade() {
                    act(&this, &window);
                }
            }
        };
        let this = self.clone();
        doctor.on_run(move |index| {
            if let (Some(window), Some(kind)) = (
                this.window.upgrade(),
                usize::try_from(index).ok().and_then(|i| Kind::ALL.get(i)),
            ) {
                this.state.borrow_mut().check.fixed = None;
                this.start_check(&window, *kind);
            }
        });
        doctor.on_again(on(|this, window| {
            let kind = this.state.borrow().check.kind;
            this.state.borrow_mut().check.fixed = None;
            this.start_check(window, kind);
        }));
        let leave = |this: &Controller, window: &Main| {
            let mut state = this.state.borrow_mut();
            state.check.stop.store(true, Ordering::Relaxed);
            state.check.number += 1;
            state.check.fixed = None;
            window.global::<Doctor>().set_phase(Phase::Start);
        };
        doctor.on_stop(on(leave));
        doctor.on_back(on(leave));
        doctor.on_act(on(|this, window| this.act_on_answer(window)));
        doctor.on_copy_report(on(|this, window| {
            this.toast(
                window,
                "Copied. Paste it into a message to someone who helps you.",
                "",
            );
        }));
        let this = self.clone();
        doctor.on_helped(move |yes| {
            let Some(window) = this.window.upgrade() else {
                return;
            };
            window.global::<Doctor>().set_ask_helped(false);
            let fixed = this.state.borrow_mut().check.fixed.take();
            let batch = fixed.and_then(|(app, _)| this.calm_batch(&app));
            match batch {
                Some(batch) if !yes => {
                    this.order(Order::Undo(batch));
                    this.toast(&window, "Undone. Everything is as it was before.", "");
                }
                Some(_) => this.toast(
                    &window,
                    "It stays slowed down until you open that app again or press Undo under Changes made.",
                    "",
                ),
                None => this.toast(&window, "It has already ended by itself.", ""),
            }
        });
        let this = self.clone();
        doctor.on_open_place(move |index| {
            let topic = usize::try_from(index)
                .ok()
                .and_then(|i| topics::TOPICS.get(i));
            if let (Some(window), Some(place)) =
                (this.window.upgrade(), topic.and_then(|t| t.place))
            {
                this.open_place(&window, place);
            }
        });
        show_topics(window, "");
        window.on_check_news(on(|this, window| {
            let post = this.state.borrow().check.post.clone();
            loop {
                // One at a time, so the lock is free again before anything is drawn.
                let next = post.lock().ok().and_then(|mut list| list.pop_front());
                let Some((number, news)) = next else {
                    break;
                };
                if number == this.state.borrow().check.number {
                    this.show_news(window, news);
                }
            }
        }));
    }

    pub fn icon_state(&self) -> Face {
        let state = self.state.borrow();
        let settings = &state.settings;
        match state.icon {
            Some((share, trouble)) if settings.icon_number => {
                Face::Number((share * 100.0).round() as u8, trouble)
            }
            Some((share, trouble)) if settings.live_icon => {
                Face::Block((share * crate::tray::STEPS).round() as u8, trouble)
            }
            _ => Face::Plain,
        }
    }

    /// Memory and share of the processor of one app, by its plain name.
    pub fn app_use(&self, name: &str) -> Option<(u64, f64)> {
        let state = self.state.borrow();
        let mut apps = state.apps.iter();
        let app = apps.find(|a| core::plain_name(&a.name) == name)?;
        Some((app.memory, app.cpu))
    }

    /// Plugged in, and the battery still gets emptier. Asked for the deep check.
    pub fn draining(&self) -> Option<bool> {
        self.state.borrow().draining
    }

    /// The page the person wants to see first.
    pub fn open_first(&self, window: &Main) {
        window.set_page(match self.state.borrow().settings.first_page {
            FirstPage::Home => Page::Home,
            FirstPage::Autopilot => Page::Watchdog,
            FirstPage::Apps => Page::Apps,
        });
    }

    pub fn open_place(&self, window: &Main, place: diagnose::Place) {
        if !headroom_win::open(place) {
            self.toast(window, "Windows could not open that page.", "");
        }
    }

    pub fn start_check(&self, window: &Main, kind: Kind) {
        let stop = Arc::new(AtomicBool::new(false));
        let (number, post) = {
            let check = &mut self.state.borrow_mut().check;
            check.stop.store(true, Ordering::Relaxed);
            check.stop = stop.clone();
            check.number += 1;
            check.kind = kind;
            (check.number, check.post.clone())
        };
        self.show_news(window, News::Step(0.0, "Starting".into()));
        // The pictures and tests bring their own news.
        if cfg!(test) {
            return;
        }
        let weak = self.window.clone();
        std::thread::spawn(move || {
            doctor::run(kind, &stop, &|news| {
                if let Ok(mut list) = post.lock() {
                    list.push_back((number, news));
                }
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_check_news());
            });
        });
    }

    fn act_on_answer(&self, window: &Main) {
        let action = self
            .state
            .borrow()
            .check
            .answer
            .as_ref()
            .map(|a| a.action.clone());
        match action.clone() {
            None | Some(Action::Nothing) => {}
            Some(Action::SeeApps) => window.set_page(Page::Apps),
            Some(Action::CheckInternet) => self.start_check(window, Kind::Internet),
            Some(Action::Open(place)) => self.open_place(window, place),
            Some(Action::SoundOn | Action::MicrophoneOn | Action::AppSound(_)) => {
                let kind = self.state.borrow().check.kind;
                let worked = match &action {
                    Some(Action::AppSound(app)) => headroom_win::mute(app, false),
                    _ => headroom_win::turn_on(kind == Kind::Talk),
                };
                if worked {
                    // The same look again shows if it helped.
                    self.start_check(window, kind);
                } else {
                    self.toast(window, "Windows did not allow it.", "");
                }
            }
            Some(Action::Calm(app)) => {
                let look = self.state.borrow().check.look.clone();
                self.order(Order::Calm(app.clone()));
                // The same look again shows if it made a difference.
                self.state.borrow_mut().check.fixed = look.map(|look| (app, look));
                self.start_check(window, Kind::Slow);
            }
        }
    }

    pub fn show_news(&self, window: &Main, news: News) {
        let doctor = window.global::<Doctor>();
        let kind = self.state.borrow().check.kind;
        doctor.set_name(kind.title().into());
        match news {
            News::Step(share, text) => {
                doctor.set_share(share);
                doctor.set_doing(text.into());
                doctor.set_phase(Phase::Running);
            }
            News::Failed => {
                doctor.set_phase(Phase::Start);
                self.toast(
                    window,
                    "Windows gave no readings. Try again in a minute.",
                    "",
                );
            }
            News::Done(answer, look) => {
                self.show_comparison(&doctor, look.as_deref());
                doctor.set_title(answer.title.as_str().into());
                // A list of things to do is not a guess, and what is missing is in its title.
                let sure = if kind == Kind::Class {
                    ""
                } else {
                    answer.sure.sentence()
                };
                doctor.set_sure(sure.into());
                doctor.set_see(answer.see.into());
                let calm = match &answer.action {
                    Action::Calm(app) => self.calm_batch(app).is_some(),
                    _ => false,
                };
                let advice = if calm {
                    "It is slowed down already. If the laptop still feels slow, close it."
                } else {
                    &answer.advice
                };
                doctor.set_advice(advice.into());
                // Nothing to press for an app that is calm already.
                let button = if calm {
                    String::new()
                } else {
                    doctor::button(&answer.action)
                };
                doctor.set_button(button.into());
                doctor.set_report(doctor::report(kind, &answer).into());
                let steps = answer.steps.iter().map(|step| StepRow {
                    name: step.name.into(),
                    word: step.word.into(),
                    detail: step.detail.as_str().into(),
                    status: status(step.level),
                });
                doctor.set_steps(ModelRc::new(VecModel::from_iter(steps)));
                let check = &mut self.state.borrow_mut().check;
                check.answer = Some(*answer);
                check.look = look.map(|look| *look);
                doctor.set_phase(Phase::Answer);
            }
        }
    }

    fn show_comparison(&self, doctor: &Doctor, after: Option<&Seen>) {
        let fixed = self.state.borrow().check.fixed.clone();
        let still = fixed
            .as_ref()
            .is_some_and(|(app, _)| self.calm_batch(app).is_some());
        let text = match (&fixed, after) {
            (Some(_), _) if !still => {
                "Headroom did not keep the change, so there is nothing to compare. Changes made shows what happened.".into()
            }
            (Some((_, before)), Some(after)) => diagnose::compare(before, after).map_or_else(
                || "The difference could not be measured.".into(),
                |(text, _)| text,
            ),
            _ => String::new(),
        };
        doctor.set_compared(text.into());
        doctor.set_ask_helped(still);
    }

    pub fn show_changes(&self, window: &Main) {
        let state = self.state.borrow();
        let now = keeper::now();
        let place = |kind: Task| Task::ALL.iter().position(|k| *k == kind).unwrap_or(0) as i32;
        let mut rows: Vec<(u64, ChangeRow)> = Vec::new();
        for entry in &state.changes {
            rows.push((
                entry.at,
                ChangeRow {
                    kind: place(Task::Calm),
                    batch: i32::try_from(entry.batch).unwrap_or_default(),
                    app: core::diagnose::plain(&entry.app).into(),
                    what: keeper::what(entry).into(),
                    when: keeper::ago(entry.at, now).into(),
                    word: keeper::state_word(entry.state).into(),
                    note: entry.note.as_str().into(),
                    status: match entry.state {
                        ChangeState::Undone | ChangeState::Kept | ChangeState::Closed => {
                            Status::Good
                        }
                        ChangeState::Failed => Status::Warning,
                        ChangeState::Planned | ChangeState::Active => Status::Unknown,
                    },
                    active: entry.state.open(),
                },
            ));
        }
        let power = kit::power_lines(&state.settings);
        for line in state.lines.iter().chain(&power) {
            rows.push((
                line.at,
                ChangeRow {
                    kind: place(line.kind),
                    batch: i32::try_from(line.batch).unwrap_or_default(),
                    app: line.name.as_str().into(),
                    what: line.what.as_str().into(),
                    when: keeper::ago(line.at, now).into(),
                    word: line.word.into(),
                    note: line.note.as_str().into(),
                    status: match (line.active, line.good) {
                        (true, _) => Status::Unknown,
                        (_, true) => Status::Good,
                        (_, false) => Status::Warning,
                    },
                    active: line.active,
                },
            ));
        }
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let active = state.changes.iter().any(|e| e.state.open())
            || !power.is_empty()
            || state.lines.iter().any(|l| l.active);
        // What can still be undone is never cut off.
        let rows = rows.into_iter().map(|(_, row)| row).enumerate();
        let rows = rows.filter(|(i, row)| *i < MOST_LINES || row.active);
        update(&self.lists.changes, rows.map(|(_, row)| row).collect());
        window.global::<Changes>().set_any_active(active);
    }

    /// `time` is when they were read, in seconds. A busy laptop shows them later, and that must not change the shares.
    fn take_processes(&self, processes: Vec<Process>, time: f64) {
        let now = Instant::now();
        let mut state = self.state.borrow_mut();
        let elapsed = state
            .sampled
            .replace(time)
            .map_or(0, |then| ((time - then).max(0.0) * 1e7) as u64);
        state.apps = core::apps(
            &state.processes,
            &processes,
            elapsed,
            headroom_win::processors(),
        );
        state.processes = processes;
        // Whoever is new is asked for its proper name, all of them together and not more often than this.
        let new = { state.apps.iter() }
            .map(|a| core::plain_name(&a.name))
            .filter(|a| !state.named.contains(a))
            .collect::<Vec<_>>();
        let rested = state.names_asked.is_none_or(|t| now - t >= NAMES_REST);
        if new.is_empty() || !rested {
            return;
        }
        let known = state.named.clone();
        state.names_asked = Some(now);
        state.named.extend(new);
        drop(state);
        self.apart(move |_| {
            for (part, said) in headroom_win::makers_names(&known) {
                core::diagnose::call(&part.app, &said);
                core::guard::look_at(&part);
            }
        });
    }

    /// Costs one question to Windows with each reading, so it is only asked while somebody looks.
    fn show_writers(&self, window: &Main) {
        if cfg!(test) {
            return;
        }
        let live = window.global::<Live>();
        let mut state = self.state.borrow_mut();
        if window.get_page() != Page::Storage {
            if state.carried.take().is_some() {
                live.set_writers_known(false);
                update(&self.lists.writers, Vec::new());
            }
            return;
        }
        let (now, carried) = (Instant::now(), headroom_win::traffic());
        if let Some((then, old)) = &state.carried {
            let seconds = (now - *then).as_secs_f64();
            update(&self.lists.writers, writers(old, &carried, seconds));
            live.set_writers_known(true);
        }
        state.carried = Some((now, carried));
    }

    fn show_checkup(&self, window: &Main, memory: Option<&Memory>, snapshot: &Snapshot) {
        let live = window.global::<Live>();
        let history = self.history.borrow();
        let state = self.state.borrow();
        // Windows is nearly always on C:, but not always.
        let letter = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let system = snapshot
            .volumes
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(&letter))
            .map(|v| (v.name.clone(), v.free, v.total));
        if let Some((_, free, total)) = &system {
            live.set_free(size_text(*free).into());
            live.set_used_share((1.0 - *free as f64 / (*total).max(1) as f64) as f32);
            live.set_free_note(format!("of {}", size_text(*total)).into());
        }
        let checks = checkup::checkup(&Facts {
            memory: memory.cloned(),
            processor_average: history.average(Series::Processor, 30.0),
            disk_average: history.average(Series::Disk, 30.0),
            heat_average: history.average(Series::Heat, 30.0),
            system_drive: system,
            drive_health: state.drive_health.clone(),
            battery: snapshot.battery.clone(),
            wear: state.wear.clone(),
            connected: snapshot.connected,
            uptime_seconds: snapshot.uptime,
        });
        state.whole.checks.borrow_mut().clone_from(&checks);
        live.set_verdict(checkup::verdict(&checks).into());
        live.set_why(match (checkup::headline(&checks), state.apps.first()) {
            (Some(worst), _) => format!("{}. {}", worst.proof, worst.advice).into(),
            (None, Some(_)) => "Nothing is slowing it down right now.".into(),
            (None, None) => SharedString::default(),
        });
        live.set_report(checkup::report(&checks).into());
        update(&self.lists.checks, checks.iter().map(check_row).collect());
    }

    fn show_live(
        &self,
        window: &Main,
        memory: Option<&Memory>,
        processor: Option<f64>,
        s: &Snapshot,
    ) {
        let live = window.global::<Live>();
        let mut state = self.state.borrow_mut();
        let advanced = state.settings.advanced;
        live.set_beat(!live.get_beat());
        live.set_memory(memory.map_or_else(|| "Not known".into(), used_of).into());
        live.set_memory_share(percent(memory.map(Memory::share)).into());
        live.set_memory_level(memory.map_or(0.0, Memory::share) as f32);
        live.set_processor_level(processor.unwrap_or(0.0) as f32);
        live.set_processor(percent(processor).into());
        live.set_disk(percent(s.disk).into());
        live.set_download(speed(s.download).into());
        live.set_traffic(format!("{} down, {} up", speed(s.download), speed(s.upload)).into());
        live.set_graphics(
            s.graphics
                .map_or_else(|| "Waiting".into(), |g| percent(Some(g)))
                .into(),
        );
        live.set_heat(
            s.heat
                .map_or_else(String::new, |h| format!("{h:.0} °C"))
                .into(),
        );
        let depth = |of: fn(&headroom_win::Depth) -> Option<f64>, series: Series| {
            let value = s.depth.as_ref().and_then(of);
            value.map_or_else(String::new, |v| series.text(v)).into()
        };
        live.set_speed(depth(|d| d.megahertz, Series::Speed));
        live.set_power(depth(|d| d.watts, Series::Power));
        update(
            &self.lists.cores,
            s.cores.iter().map(|c| *c as f32).collect(),
        );

        if s.depth.is_some() {
            state.readings.push(&exact(memory, processor, s));
        }
        let abouts = match window.get_page() {
            Page::Deeper => About::ALL.to_vec(),
            page => about_of(page).into_iter().collect(),
        };
        let all = abouts.len() > 1;
        if !abouts.is_empty() {
            let rows = abouts.into_iter().flat_map(|about| {
                // The battery page also shows what the processor takes. On the page with all parts that would be there twice.
                state
                    .readings
                    .rows(about)
                    .into_iter()
                    // One line for each core would push everything else off that page.
                    .filter(move |r| !all || r.name != CHIP_POWER && !r.name.starts_with("Core "))
                    .enumerate()
                    .map(move |(i, r)| ReadingRow {
                        group: if i == 0 { about.word() } else { "" }.into(),
                        name: r.name.into(),
                        now: r.now.into(),
                        low: r.low.into(),
                        average: r.average.into(),
                        high: r.high.into(),
                        source: r.source.into(),
                        place: r.place.map_or(-1.0, |p| p as f32),
                        part: about.word().into(),
                    })
            });
            update(&self.lists.readings, rows.collect());
        }
        if let (Some(memory), false) = (memory, state.apps.is_empty()) {
            self.show_receipt(&live, &state, memory, s);
        }
        self.show_pace(&live, &state, processor, s);
        let [processor_facts, disk_facts, battery_facts, network_facts] = &self.lists.facts;

        let mut rows = vec![fact(
            "Running for",
            duration_text(s.uptime),
            "Since the last restart. Shut down does not always count as one.",
        )];
        if let (Some(base), Some(clock)) = (state.speed, s.clock) {
            let ghz = |mhz: f64| format!("{:.1} GHz", mhz / 1000.0);
            rows.insert(
                0,
                fact(
                    "Speed now",
                    ghz(f64::from(base) * clock),
                    format!("Its normal speed is {}.", ghz(base.into())),
                ),
            );
        }
        if advanced {
            rows.push(fact(
                "Logical cores",
                s.cores.len().to_string(),
                "How many things it can do at the same moment.",
            ));
        }
        let depth = s.depth.as_ref();
        if advanced {
            for chip in depth.map(|d| d.chips.as_slice()).unwrap_or_default() {
                // The heat comes first, because only the first one is large.
                let said = [
                    chip.heat.map(|c| format!("{c:.0} °C")),
                    chip.megahertz.map(|m| format!("{m:.0} MHz")),
                    chip.fan.map(|f| format!("Fan: {f} turns a minute")),
                ];
                let mut said = said.into_iter().flatten();
                if let Some(first) = said.next() {
                    let more: Vec<String> = [chip.name.clone()].into_iter().chain(said).collect();
                    rows.push(fact(
                        "Graphics chip",
                        first,
                        format!("{}.", more.join(". ")),
                    ));
                }
            }
        }
        update(processor_facts, rows);
        let notes = { depth.map(|d| d.cores.as_slice()).unwrap_or_default().iter() }
            .map(|(speed, rests)| match rests {
                true => "Resting".into(),
                false => format!("{:.1} GHz", speed / 1000.0).into(),
            })
            .collect();
        update(&self.lists.core_notes, notes);

        update(
            disk_facts,
            vec![
                fact(
                    "Reading",
                    speed(s.disk_read),
                    "All drives together, right now.",
                ),
                fact(
                    "Writing",
                    speed(s.disk_write),
                    "All drives together, right now.",
                ),
            ],
        );
        update(
            &self.lists.volumes,
            s.volumes
                .iter()
                .map(|v| {
                    let share = 1.0 - v.free as f64 / v.total as f64;
                    let (word, status) = if share > 0.95 {
                        ("Almost full", Status::Danger)
                    } else if share > 0.88 {
                        ("Filling up", Status::Warning)
                    } else {
                        ("Enough space", Status::Good)
                    };
                    VolumeRow {
                        name: v.name.as_str().into(),
                        free: size_text(v.free).into(),
                        detail: format!("free of {}", size_text(v.total)).into(),
                        share: share as f32,
                        word: word.into(),
                        status,
                    }
                })
                .collect(),
        );

        let mut rows = Vec::new();
        if let Some(battery) = &s.battery {
            live.set_battery(format!("{}%", battery.percent).into());
            live.set_battery_level(f32::from(battery.percent) / 100.0);
            live.set_battery_note(
                if battery.plugged {
                    "Plugged in"
                } else {
                    "On battery"
                }
                .into(),
            );
            rows.push(fact(
                "Power",
                if battery.plugged {
                    "Plugged in"
                } else {
                    "On battery"
                },
                match battery.seconds_left {
                    Some(left) if !battery.plugged => format!(
                        "About {} left, if you keep working like this. Windows' guess.",
                        duration_text(left.into())
                    ),
                    _ => "Windows gives no time estimate right now.".into(),
                },
            ));
            rows.extend(saving_fact(&state.saves));
            if let Some(rate) = battery.rate {
                let watts = format!("{:.1} W", f64::from(rate.abs()) / 1000.0);
                rows.push(match rate {
                    1.. => fact("Charging with", watts, "Power going into the battery."),
                    ..=-500 => fact(
                        "Using",
                        watts,
                        "Power leaving the battery. Less means it lasts longer.",
                    ),
                    // It could take more and does not: somebody told it to stop there.
                    _ if battery.plugged && (50..=95).contains(&battery.percent) => fact(
                        "Charging",
                        "Stopped",
                        "It looks like a charge limit of the maker. That is good for the battery.",
                    ),
                    _ => fact(
                        "Battery power",
                        "Resting",
                        "Almost nothing is going in or out.",
                    ),
                });
            }
            // When it can be taken along is what people plan with.
            if let (Some(wear), Some(rate)) =
                (&state.wear, battery.rate.filter(|_| battery.plugged))
            {
                let at = |goal: f64| {
                    let share = f64::from(battery.percent) / 100.0;
                    let time = core::battery::until(share, goal, wear.full, rate)?;
                    let text = headroom_win::explore::local_text(
                        crate::keeper::now() as i64 + time as i64,
                    );
                    Some(text.rsplit(", ").next()?.to_string())
                };
                if let Some(full) = at(0.99) {
                    let text = match at(0.8) {
                        Some(most) => {
                            format!("80% at about {most}. The last fifth always takes longest.")
                        }
                        None => "An estimate. The last fifth always takes longest.".into(),
                    };
                    rows.push(fact("Full at about", full, text));
                }
            }
            if let Some(wear) = &state.wear {
                if let Some(share) = wear.share() {
                    rows.push(fact(
                        "Still holds",
                        percent(Some(share)),
                        format!(
                            "{:.1} of {:.1} Wh when new.",
                            wear.full as f64 / 1000.0,
                            wear.design as f64 / 1000.0
                        ),
                    ));
                }
                if let Some(cycles) = wear.cycles {
                    rows.push(fact(
                        "Charge cycles",
                        cycles.to_string(),
                        "One cycle is one full battery used, even in small parts.",
                    ));
                }
            }
        } else {
            live.set_battery("".into());
        }
        update(battery_facts, rows);

        let mut rows = vec![fact(
            "Connection",
            match s.connected {
                Some(true) => "Connected",
                Some(false) => "Not connected",
                None => "Not known",
            },
            "The link to your router. It does not prove that the internet works.",
        )];
        if let (true, Some(adapter)) = (advanced, &s.adapter) {
            rows.push(fact(
                "Adapter",
                adapter.as_str(),
                "The part inside the laptop that connects.",
            ));
        }
        if let Some(cost) = state.network.cost {
            use headroom_win::Cost;
            let (value, meaning) = match cost {
                Cost::Free => (
                    "Not limited",
                    "Windows sees no data limit here. For a phone hotspot, switch on Metered connection in its Wi-Fi settings.",
                ),
                Cost::Counted => (
                    "Limited",
                    "Windows holds back its updates and OneDrive here. Other apps may still use as much as they like.",
                ),
                Cost::NearlyUp => (
                    "Nearly used up",
                    "The limit that is set in Windows is close or reached. The list above shows who used most.",
                ),
            };
            rows.push(fact("Data limit", value, meaning));
        }
        update(network_facts, rows);
    }

    fn show_receipt(&self, live: &Live, state: &State, memory: &Memory, s: &Snapshot) {
        let depth = s.depth.as_ref();
        let ready = s.cached.unwrap_or(0);
        let rest = Rest {
            kernel: depth.and_then(|d| d.kernel).or(s.drivers),
            // Without the exact list: what is free, without what is kept ready.
            empty: depth.and_then(|d| d.lists).map(|l| l.empty).or(Some(
                (memory.total - memory.used.min(memory.total)).saturating_sub(ready),
            )),
        };
        let lines = receipt::receipt(memory, &state.apps, rest, TOP);
        let rows = receipt_rows(&lines, memory.total, state.settings.advanced);
        let part = |tone| {
            let head = rows.iter().find(|r| r.head && r.tone == tone);
            head.map_or(0.0, |r| r.share)
        };
        live.set_in_apps(part(0));
        live.set_in_windows(part(1));
        // Only apps that can be opened with a click. The bars compare them with the largest.
        let mut biggest: Vec<LineRow> = { rows.iter() }
            .filter(|r| !r.head && r.open == 1)
            .take(BIGGEST)
            .cloned()
            .collect();
        let most = biggest.first().map_or(1.0, |r| r.share).max(f32::EPSILON);
        for row in &mut biggest {
            row.bar = row.share / most;
        }
        update(&self.lists.biggest, biggest);
        // One that waits already is not named again: more cannot be done for it.
        let may: Vec<(&str, u64)> = { state.apps.iter() }
            .filter(|app| {
                let name = core::plain_name(&app.name);
                !core::guard::untouchable(&name) && !state.calm.contains(&name)
            })
            .filter(|app| { rows.iter() }.any(|r| r.open == 1 && r.key == app.name))
            .map(|app| (app.name.as_str(), app.memory))
            .collect();
        let mut culprit = state.culprit.borrow_mut();
        let named = { culprit.look(memory.share(), &may) }
            .and_then(|name| rows.iter().find(|r| r.key == name).cloned());
        live.set_culprit(named.unwrap_or_default());
        update(
            &self.lists.memory_map,
            memory_map(&receipt_rows(&lines, memory.total, true)),
        );
        update(&self.lists.receipt, rows);
        let left = memory.total.saturating_sub(memory.used);
        live.set_room(format!("{} free", size_text(left)).into());
        let tight = memory.total - receipt::tight(memory.total);
        live.set_tight_from((tight as f64 / memory.total.max(1) as f64) as f32);
        live.set_tight_text(format!("tight from {}", size_text(tight)).into());
        live.set_memory_total(size_text(memory.total).into());
        let (word, status, text) = match receipt::room(memory, depth.and_then(|d| d.fetched)) {
            Room::Enough => (
                "Enough room",
                Status::Good,
                "Memory in use is normal. Empty memory does not make a laptop faster.",
            ),
            Room::Tight => (
                "Getting tight",
                Status::Warning,
                "One more large app could slow the laptop down.",
            ),
            Room::Short => (
                "Running short",
                Status::Danger,
                "Apps have to wait for the drive. Closing the largest one you do not need helps most.",
            ),
        };
        live.set_room_word(word.into());
        live.set_room_status(status);
        live.set_room_text(text.into());

        let mut gauges = Vec::new();
        let mut gauge = |name: &str, used: u64, most: u64| {
            let share = used as f64 / most.max(1) as f64;
            gauges.push(LineRow {
                name: name.into(),
                note: format!(
                    "{} left of {}",
                    size_text(most.saturating_sub(used)),
                    size_text(most)
                )
                .into(),
                size: format!("{:.0}%", share * 100.0).into(),
                bar: share as f32,
                ..Default::default()
            });
        };
        gauge("Memory", memory.used, memory.total);
        if let Some((promised, most)) = s.promised {
            gauge("Promised to apps", promised, most);
            // The limit is the memory and the page file together.
            if let Some((share, _)) = depth.and_then(|d| d.page_file) {
                let file = most.saturating_sub(memory.total);
                gauge("Page file on the drive", (file as f64 * share) as u64, file);
            }
        }
        update(&self.lists.gauges, gauges);
    }

    fn show_pace(&self, live: &Live, state: &State, processor: Option<f64>, s: &Snapshot) {
        let depth = s.depth.as_ref();
        let why = pace::why(&Pace {
            busy: processor,
            clock: s.clock,
            limit: depth.and_then(|d| d.limit),
            heat_limit: depth.and_then(|d| d.heat_limit),
        });
        live.set_pace_word(why.map_or("Waiting", Why::word).into());
        live.set_pace_status(match why {
            None => Status::Unknown,
            Some(Why::Heat | Why::Firmware | Why::Slow) => Status::Warning,
            Some(_) => Status::Good,
        });
        let speed = state.speed.zip(s.clock).map(|(base, clock)| {
            format!(
                "It runs at {:.1} GHz now. ",
                f64::from(base) * clock / 1000.0
            )
        });
        live.set_pace_text(
            format!(
                "{}{}",
                speed.unwrap_or_default(),
                why.map_or("", Why::sentence)
            )
            .into(),
        );
        live.set_one_full(pace::one_full(&s.cores));

        // Always the same number of lines, otherwise the graph below would jump up and down. Those that do equally little
        // stay in the order of their memory, so they do not change places all the time.
        let mut busiest: Vec<&App> = state.apps.iter().collect();
        busiest.sort_by_key(|a| std::cmp::Reverse((a.cpu * 1000.0).round() as u64));
        // Small shares would be invisible, so the longest bar is the busiest app, but never a full one for nothing.
        let most = busiest.first().map_or(0.0, |a| a.cpu).max(0.1);
        let mut rows: Vec<LineRow> = busiest
            .iter()
            .take(TOP)
            .map(|app| LineRow {
                name: core::diagnose::plain(&app.name).into(),
                key: app.name.as_str().into(),
                size: format!("{:.1}%", app.cpu * 100.0).into(),
                bar: (app.cpu / most) as f32,
                open: 1,
                ..Default::default()
            })
            .collect();
        if !state.apps.is_empty() {
            rows.push(LineRow {
                name: format!("All {} apps", state.apps.len()).into(),
                open: 2,
                ..Default::default()
            });
        }
        update(&self.lists.busiest, rows);
    }

    fn show_apps(&self, window: &Main) {
        let state = self.state.borrow();
        let mut found = core::matching(&state.apps, &window.get_search());
        let order = window.get_apps_order();
        let only = window.get_apps_only();
        let frozen = if only == 4 {
            headroom_win::frozen()
        } else {
            Vec::new()
        };
        found.retain(|a| {
            let name = core::plain_name(&a.name);
            match only {
                1 => a.cpu >= 0.02,
                2 => state.calm.contains(&name),
                3 => state.settings.protected.contains(&name),
                4 => frozen.contains(&name),
                _ => true,
            }
        });
        // They come sorted by memory.
        match order {
            1 => found.sort_by(|a, b| b.cpu.total_cmp(&a.cpu)),
            2 => found.sort_by_key(|a| a.name.to_lowercase()),
            _ => {}
        }
        let largest = state.apps.first().map_or(0, |app| app.memory);
        let known = state.apps.iter().any(|app| app.cpu > 0.0);
        update(
            &self.lists.apps,
            found
                .iter()
                .map(|app| row(app, largest, known, &state.calm, &state.settings.protected))
                .collect(),
        );
        window.set_apps_note(
            format!(
                "{} apps are running. {}, updated every {} s.",
                state.apps.len(),
                match order {
                    1 => "Busiest first",
                    2 => "From A to Z",
                    _ => "Largest first",
                },
                state.settings.every
            )
            .into(),
        );
    }

    /// Drive health and battery wear hardly change and are slow to ask for, so they are read once, on their own thread.
    pub fn read_slow_facts(&self) {
        let window = self.window.clone();
        std::thread::spawn(move || {
            let drives = headroom_win::drives().ok();
            // Fails only if the app is already closing.
            let _ = window.upgrade_in_event_loop(move |window| {
                let note = match &drives {
                    Some(_) => "",
                    None => "Windows did not say how healthy the drives are.",
                };
                window.set_drives_note(note.into());
                let words = drives
                    .iter()
                    .flatten()
                    .map(|d| d.health)
                    .collect::<Vec<_>>();
                window.set_drives(ModelRc::new(VecModel::from(drive_rows(
                    drives.unwrap_or_default(),
                ))));
                window.invoke_health_known(words.join(" ").into());
            });
            let wear = headroom_win::battery_wear().unwrap_or_default();
            let _ = window.upgrade_in_event_loop(move |window| {
                window.invoke_wear_known(
                    wear.design as i32,
                    wear.full as i32,
                    wear.cycles.unwrap_or_default() as i32,
                );
            });
        });
    }
}

/// Where app switches are written down, if the person wants that.
fn record_file() -> Option<PathBuf> {
    Some(settings::folder()?.join("app-switches.csv"))
}

/// What was learned about apps, in plain words.
fn show_learned(window: &Main, learned: &[core::auto::Learned]) {
    let now = crate::keeper::now();
    let times = |n: u32| match n {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    let rows = learned.iter().take(MOST_LEARNED).map(|l| {
        let what = match (l.helped, l.failed) {
            (0, failed) => format!("Slowing it down made no difference, {}.", times(failed)),
            (helped, 0) => format!("Slowing it down made other work faster, {}.", times(helped)),
            (helped, failed) => format!(
                "Slowing it down helped {} and made no difference {}.",
                times(helped),
                times(failed)
            ),
        };
        let then = if l.hopeless(now) {
            " So Headroom leaves it alone for a week."
        } else {
            ""
        };
        LearnedRow {
            name: core::diagnose::plain(&l.app).into(),
            detail: format!("{what}{then}").into(),
        }
    });
    let options = window.global::<Options>();
    options.set_learned(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
}

fn readings_file() -> Option<PathBuf> {
    Some(settings::folder()?.join("readings.csv"))
}

fn health(word: &str) -> DriveHealth {
    match word {
        "healthy" => DriveHealth::Healthy,
        "warning" => DriveHealth::Warning,
        "unhealthy" => DriveHealth::Failing,
        _ => DriveHealth::Unknown,
    }
}

/// The problems that fit what was typed.
pub fn show_topics(window: &Main, search: &str) {
    let rows = topics::find(search).into_iter().map(|topic| TopicRow {
        title: topic.title.into(),
        steps: topic.steps.into(),
        button: topic.place.map_or("", doctor::place_button).into(),
        place: topics::TOPICS
            .iter()
            .position(|t| t.title == topic.title)
            .map_or(-1, |i| i as i32),
        urgent: topic.urgent,
        tools: ModelRc::new(VecModel::from_iter(
            { topics::tools(topic.title).into_iter() }.map(|i| i as i32),
        )),
        check: Kind::for_topic(topic.title)
            .and_then(|kind| Kind::ALL.iter().position(|k| *k == kind))
            .map_or(-1, |i| i as i32),
    });
    window
        .global::<Doctor>()
        .set_topics(ModelRc::new(VecModel::from_iter(rows)));
}

/// Index from the screen into a fixed list. An index outside it changes nothing.
/// The short name of a page, "one-app" for `Page::OneApp`.
fn page_word(page: Page) -> String {
    let mut word = String::new();
    for letter in format!("{page:?}").chars() {
        if letter.is_ascii_uppercase() && !word.is_empty() {
            word.push('-');
        }
        word.push(letter.to_ascii_lowercase());
    }
    word
}

/// The pages that Home can show or offer.
fn page_of(word: &str) -> Option<Page> {
    [
        Page::Processor,
        Page::Storage,
        Page::Battery,
        Page::Network,
        Page::Apps,
        Page::Startup,
        Page::Crashes,
        Page::History,
        Page::Watchdog,
        Page::Whole,
        Page::Clean,
        Page::Space,
        Page::Programs,
        Page::Options,
        Page::Memory,
        Page::Laptop,
        Page::Develop,
    ]
    .into_iter()
    .find(|page| page_word(*page) == word)
}

fn pick<T: Copy>(list: &[T], index: i32, to: &mut T) {
    if let Some(item) = usize::try_from(index).ok().and_then(|i| list.get(i)) {
        *to = *item;
    }
}

fn swatch(name: &str, [canvas, ink, accent]: [u32; 3], square: bool) -> Swatch {
    Swatch {
        name: name.into(),
        canvas: look::color(canvas),
        ink: look::color(ink),
        accent: look::color(accent),
        square,
    }
}

fn show_choices(window: &Main) {
    window.set_looks(ModelRc::new(VecModel::from(vec![
        swatch("Same as Windows", [0x8A857C, 0xFFFFFF, 0x82B1FF], false),
        swatch("Paper", [0xF6F5F1, 0x171512, 0x1460D2], false),
        swatch("Ink", [0x121110, 0xEDEAE4, 0x82B1FF], false),
        swatch("Classic", [0xFFFFFF, 0x000000, 0x000000], true),
        swatch("Pulse", [0x0B0F12, 0xECF2F4, 0x5FE3C0], true),
        // Filled in with the person's own colours by `show_settings`.
        Swatch::default(),
    ])));
    window.set_accents(ModelRc::new(VecModel::from_iter(
        look::ACCENTS.map(look::color),
    )));
    window.set_fonts(ModelRc::new(VecModel::from_iter(
        FONTS.map(|name| SharedString::from(name.trim_end_matches(" MS"))),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_of_the_memory_has_no_gap_and_nothing_twice() {
        let gib: u64 = 1 << 30;
        let memory = Memory {
            total: 8 * gib,
            used: 6 * gib,
        };
        let apps: Vec<App> = (1..12)
            .map(|i| App {
                name: format!("app{i}"),
                processes: 1,
                memory: gib / i,
                cpu: 0.0,
            })
            .collect();
        let rest = Rest {
            kernel: Some(gib),
            empty: Some(gib / 2),
        };
        let lines = receipt::receipt(&memory, &apps, rest, TOP);
        let map = memory_map(&receipt_rows(&lines, memory.total, true));
        let all: f32 = map.iter().map(|b| b.width * b.height).sum();
        assert!(
            (all - 1.0).abs() < 0.01,
            "together they are everything: {all}"
        );
        for (i, a) in map.iter().enumerate() {
            assert!(a.x >= -0.001 && a.x + a.width <= 1.001 && a.y + a.height <= 1.001);
            for b in &map[i + 1..] {
                let wide = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
                let high = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
                assert!(
                    wide < 0.002 || high < 0.002,
                    "{} lies on {}",
                    a.name,
                    b.name
                );
            }
        }
    }

    #[test]
    fn who_reads_and_writes_most_comes_from_two_looks() {
        let at = |list: &[(&str, u64)]| -> Carried {
            list.iter().map(|(app, n)| (app.to_string(), *n)).collect()
        };
        let old = at(&[
            ("zz_a", 100),
            ("zz_b", 5_000_000),
            ("zz_c", 10),
            ("zz_gone", 7),
        ]);
        let new = at(&[
            ("zz_a", 8_000_100),
            // One of its parts was closed, so nothing can be said.
            ("zz_b", 1_000_000),
            // Next to nothing.
            ("zz_c", 30_000),
            // Not there before: it did not do all of this just now.
            ("zz_new", 90_000_000),
        ]);
        let rows = writers(&old, &new, 2.0);
        let said: Vec<_> = rows
            .iter()
            .map(|r| (r.key.as_str(), r.size.as_str()))
            .collect();
        assert_eq!(said, [("zz_a", speed_text(4e6).as_str())]);
        assert_eq!(rows[0].bar, 1.0);
        // Little stays a short bar.
        let rows = writers(&old, &at(&[("zz_a", 200_100)]), 2.0);
        assert!((rows[0].bar - 0.1).abs() < 0.001);
    }
}
