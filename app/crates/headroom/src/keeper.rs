//! Makes and undoes changes. Lives on the reading thread, so there is one owner and nothing can overlap.

use crate::diary::Diary;
use crate::nap::{Nap, Sleeper};
use crate::ready::{self, Act, Place, Ready};
use crate::settings;
use headroom_core::{
    App, Process,
    again::{self, Thing},
    air::{self, Air},
    auto::{Eager, GROWS, Helper, Learned, Load, Rest, Rules, Verdict, judge, with_equals},
    aware::{self, Aware, Seen},
    before::{ARRIVES, Guess},
    blame::Alarm,
    budget::Budget,
    changes::{Change, Entry, How, Journal, Laptop, State, change, entries, free_children, undo},
    diagnose::plain,
    done::Waiting,
    fit::Fit,
    foresee::{Foresight, Look, Proof, View},
    freeze::{self, Freezes, Recorder},
    growth::Gain,
    guard::{self, Moment, Part, Refusal, check, standing_down},
    hold::{self, Hold},
    live::{Flips, Mark, Silence, Silent, Step, Why},
    missing::Missing,
    model::{Advice, Model, Own as Taught, advise},
    moment,
    next::HARDLY,
    numbers::{Day, Number, Opening},
    omens::{Omen, Omens},
    past::{self, Minute},
    play::{self, Room, Session},
    promise::{self, Left},
    records::{self, Record, Trouble},
    risk::{Answer, LIMIT, Risk},
    saving::{Saving, savers},
    size_text,
    smooth::{Cause, Hitch, Lookout, Signs},
    story::{Event, IN_TIME, Reading, Usual, What},
    today::Did,
    watch::{Found, Habit, Holds, Kind, Watch, Whole},
};
use headroom_store::Store;
use headroom_win::{Strain, Windows};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    io,
    path::PathBuf,
    process::Child,
    sync::{
        Mutex,
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Calm(String),
    Undo(i64),
    UndoAll,
    /// What Headroom may do by itself, and what it must never touch.
    Rules(Rules),
    /// Starts learning about apps from the beginning.
    ForgetLearned,
    /// The person says that it is slow right now.
    SlowNow,
    /// Everything else waits for this app, until it is closed or `None` comes.
    First(Option<String>),
    /// Stands still until the person points at it or opens it.
    Pause(String),
    /// The same, asked for by the emergency window, which waits for the answer.
    Wait(String),
    /// Goes on again.
    Wake(String),
    /// The person wants to know when the work of this app is over, or not any more.
    Tell(Option<String>),
    /// The person wants the app that does nothing any more to be ended by force, or wants to go on waiting.
    Stuck(bool),
    /// What the person pressed and closed on Home.
    /// Puts these numbers in the place of the earlier ones of this kind.
    Keep(&'static str, Vec<Number>),
    /// The moment of a rule of the person has come. By the key of the rule.
    RuleBegan(String),
    /// What was open before the restart was opened again.
    Back,
    /// The person has read this and does not want to see it any more, by its text.
    Seen(String),
    /// The person pressed "Free memory". From now on more of it is kept free.
    Hold,
}

/// Minutes that are over and not yet written down. The page that looks back needs them too.
static FRESH: Mutex<Vec<Minute>> = Mutex::new(Vec::new());

/// Who works for whom, and how likely each app is needed soon. Renewed every minute, for the page of one app.
static NEEDS: Mutex<(BTreeMap<String, Vec<String>>, BTreeMap<String, f64>)> =
    Mutex::new((BTreeMap::new(), BTreeMap::new()));

/// What Headroom thinks this app is needed for.
pub fn needed_text(app: &str) -> Option<String> {
    let known = NEEDS.lock().ok()?;
    let owners = known.0.get(app).map_or(&[][..], Vec::as_slice);
    aware::needed_text(owners, known.1.get(app).copied())
}

/// Everything known about this time, hour by hour, the oldest first. Reads the drive, so never on the thread of the window.
pub fn past_of(from: u64, to: u64, mut each: impl FnMut(Vec<Minute>)) {
    let (store, _) = match journal_file().and_then(|file| Store::open(&file)) {
        Ok(store) => store,
        Err(_) => return,
    };
    // Taken first. What is written down in between comes twice then, and is not missing.
    let mut fresh = FRESH.lock().map(|f| f.clone()).unwrap_or_default();
    // Without the drive the newest minutes are still there.
    let _ = store.past(from, to, |minutes| {
        fresh.retain(|m| minutes.iter().all(|old| old.at != m.at));
        each(minutes);
    });
    fresh.retain(|m| (from..to).contains(&m.at));
    if !fresh.is_empty() {
        each(fresh);
    }
}

/// An app that waits because the person wants it.
struct Asked {
    app: String,
    batch: i64,
    /// For the one app that goes first, not because of a rule of its own.
    for_one: bool,
}

/// How often it looks whether an app with a rule of its own runs.
const ASKED_EVERY: f64 = 10.0;
/// Seconds between two questions which programs talk to each other.
const LINKS_EVERY: f64 = 10.0;
/// Seconds without a key or a movement after which nobody counts as being there.
const THERE: u64 = 60;
/// Seconds after signing in in which it offers to open everything again.
const BACK_SHOWN: f64 = 5400.0;
/// The charge seen last, to know at which one a battery gave up, and those charges.
const BATTERY_LAST: &str = "battery-last";
const BATTERY_END: &str = "battery-end";
/// How often each rule of the person was used, one number for each day.
const RULE_USED: &str = "rule-used";
/// Lines of the record that are held in memory.
const EVENTS_KEPT: usize = 5000;
const CHARGING: f64 = 101.0;
/// Looking for documents in folders for temporary files.
const LOOSE_EVERY: f64 = 600.0;
/// How often it looks at the charger, the speaker and the like.
const AROUND: f64 = 5.0;
/// Seconds after the end of a change in which it can still be the reason for a freeze. Windows takes five to see one.
const LET_GO: f64 = 12.0;
/// An app that must be left alone is not asked about again for this long.
const ASKED_REST: f64 = 120.0;
/// Windows starts the taskbar again within a few seconds. After this long it does not come by itself.
const TASKBAR_GONE: f64 = 20.0;
/// Seconds between two looks at who uses the microphone.
const LIVE_EVERY: f64 = 10.0;
const DEVICES_EVERY: f64 = 900.0;
/// How long it waits before it tries to open the list of changes again.
const REOPEN: Duration = Duration::from_secs(20);
const FOUND_SHOWN: f64 = 6.0 * 3600.0;
/// Nobody plays that long without a pause. Then it was forgotten.
const FIRST_MOST: f64 = 6.0 * 3600.0;

/// An app that caused trouble so often within this time stays slow in the background for as long again.
const OFTEN: usize = 3;
const OFTEN_WITHIN: f64 = 3600.0;
/// Seconds the app in front goes first after it was opened, and after the laptop woke up.
const OPENS: f64 = 15.0;
const WAKES: f64 = 60.0;
/// Room for the next app is made at most this often.
const ROOM_EVERY: f64 = 600.0;
/// Seconds in the background before an app with the rule "Pause it" stands still.
const PAUSE_AFTER: f64 = 60.0;
/// A paused app goes on for a moment after this many seconds, so that messages arrive and connections live.
const BREATH: u64 = 300;
const BREATH_FOR: f64 = 20.0;
/// Seconds an app that fills the memory has after it was calmed, before it is paused.
const GROWN_ON: f64 = 6.0;
/// Seconds between two looks for apps that should save power. Two looks further apart than 20 s say nothing.
const SAVE_EVERY: f64 = 15.0;
/// One that may not be changed is not asked about again for this long.
const SAVE_REST: f64 = 600.0;
/// Resting apps are asked for a reserve of memory at most this often.
/// Seconds between two times that everything at rest is cleared. Sooner would only take what is needed again.
const CLEAR_AGAIN: f64 = 900.0;
/// Seconds until it is clear how much stayed free.
const CLEARED: f64 = 8.0;
const RESERVE_EVERY: f64 = 120.0;
/// Less than this is no mark on the graph.
const SHOWN: u64 = 50 << 20;
/// Seconds before the same app is asked for the reserve again.
const GIVES_AGAIN: f64 = 900.0;
/// Seconds between two glances at the processor, with and without the charger. One costs a few millionths of a second.
const GLANCES: (f64, f64) = (0.5, 1.0);
/// After an overload was caught it glances again only after this long. The usual looks go on.
const GLANCED: f64 = 5.0;
/// The same if nothing could be slowed down then, because the app in front does all the work.
const GLANCED_IN_VAIN: f64 = 30.0;
/// The app in front goes first for this long after the last sign of trouble.
const LEADS_FOR: f64 = 20.0;

/// A change Headroom made by itself that is still active.
struct Own {
    at: f64,
    app: String,
    batch: i64,
    cause: Cause,
    /// Made before anything was felt, so it stays at least until then.
    until: f64,
}

/// A warning about something that was not there yet.
struct Warned {
    cause: Cause,
    at: f64,
    /// Empty if it was left alone on purpose.
    apps: Vec<String>,
    felt: bool,
}

/// Seconds after a warning in which a stutter counts as the one that was foreseen.
const WARNED: f64 = 30.0;
/// Seconds between two warnings about the same thing.
const WARN_AGAIN: f64 = 60.0;

/// A change Headroom is trying by itself. The same small task is timed before and after.
struct Try {
    cause: Cause,
    /// What the model expects from it.
    advice: Advice,
    /// Apps to calm, or that are calm now, with their batches.
    apps: Vec<(String, i64)>,
    before: Option<f64>,
    time: Receiver<f64>,
}

/// What the Home page tells about automatic help.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Smooth {
    /// Stutters that were felt in the last day, and how many of those were not the laptop but the app itself.
    pub hitches: usize,
    pub app_itself: usize,
    /// How often help was measured to work, or made room in memory.
    pub eased: usize,
    /// Milliseconds the app in front took to answer.
    pub answer: Option<f64>,
    /// What is under pressure right now.
    pub trouble: Option<Cause>,
    pub stage: Stage,
    /// An app that does not answer and does nothing any more. Only the person decides about it.
    pub stuck: Option<String>,
    /// Where memory, drive, heat and processor are heading.
    pub ahead: Vec<View>,
    /// How likely lag is in the next ten seconds, and what worries the model most.
    pub risk: Answer,
    /// Apps that were opened in advance and wait in the taskbar.
    pub ready: Vec<String>,
    /// Apps that will probably be opened soon, with the chance and the reason.
    pub expects: Vec<(String, f64, String)>,
    /// Apps opened in advance: how many were used, and how many not.
    pub guessed: (f64, f64),
    /// Seconds of waiting that this spared, from how long those apps usually take to open here.
    pub spared: f64,
    /// The last two minutes of the chance of lag, seconds ago and chance.
    pub risks: Vec<(f64, f64)>,
    /// How many of its warnings were right here, and how many were judged.
    pub warned: (f64, f64),
    /// The app in front, while it goes before all others.
    pub leading: Option<String>,
    /// Apps that stand still.
    pub paused: Vec<String>,
    /// How often it made room in memory, and how much came free the last time.
    pub made: (u64, u64),
    /// How often warnings were right and helping early paid off.
    pub proof: Proof,
    /// Apps that are usually followed by trouble here.
    pub omens: Vec<(String, Omen)>,
}

/// Where the loop is right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Watching,
    Trouble(Cause),
    /// The first of two times is being taken.
    Choosing {
        cause: Cause,
        apps: Vec<String>,
    },
    /// The apps are calm, and the second time is being taken.
    Trying {
        cause: Cause,
        apps: Vec<String>,
        before: f64,
    },
    /// It helped, or was not measured, and stays until the trouble is over.
    Keeping {
        cause: Cause,
        apps: Vec<String>,
        times: Option<(f64, f64)>,
    },
}

/// One app and what calming it would bring, asked while the Watchdog page is open.
#[derive(Clone, Debug, PartialEq)]
pub struct WhatIf {
    pub app: String,
    pub processor: f64,
    pub traffic: f64,
    pub memory: u64,
    /// How many times faster other things would get, and the chance that this is real help.
    pub times: f64,
    pub chance: f64,
    /// Why it is left alone whatever the model says. Empty if it may be calmed.
    pub kept: String,
}

/// The reasons that decide the lane of an app on the page Automatic help.
pub const IN_USE: &str = "You are using it";
pub const WANTED: &str = "You seem to wait for its work";
pub const CALM: &str = "Slowed down now";

/// Everything the watchdog remembers, for its page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    /// The last 30 days, the newest first.
    pub events: Vec<Event>,
    /// What is usual here: middle, and what nearly every reading stays under.
    pub usual: Vec<(Reading, Option<(f64, f64)>)>,
    /// Slow troubles that were found since Headroom started.
    pub found: Vec<Found>,
    /// What the apps that run now usually hold, the largest first.
    pub habits: Vec<(String, Habit)>,
    /// Apps that take longest to open.
    pub openings: Vec<(String, Opening)>,
    /// How often the guess of the next app was right, and how often a plain one would have been.
    pub guesses: Option<(f64, f64)>,
    /// The last 30 days, the oldest first.
    pub days: Vec<Day>,
    /// What was learned about the cards on Home.
    pub taste: Vec<Number>,
    /// Every window that stopped answering, and what was overloaded then.
    pub freezes: Freezes,
    /// What was learned about how the person asks, and how the last check of the whole laptop ended.
    pub asked: Vec<Number>,
    pub checked: Vec<Number>,
    /// What was going on at the last stops, the newest first.
    pub moments: Vec<moment::Moment>,
    /// Strength of the Wi-Fi and its change in ten minutes, and the share of data that was sent again.
    pub air: (Option<(f64, f64)>, Option<f64>),
    /// Documents that were changed today in a folder that gets emptied.
    pub loose: Vec<std::path::PathBuf>,
    /// Helpers in the background that stopped coming.
    pub missing: Vec<Missing>,
    /// What was open before the restart and is not open now.
    pub back: Vec<Thing>,
    /// Apps that are open but were not looked at for days: name, days, bytes.
    pub forgotten: Vec<(String, u64, u64)>,
    /// The charge at which the battery stopped before.
    pub battery_end: Option<f64>,
    /// Watts while apps in the background save power, and without that.
    pub watts: Option<(f64, f64)>,
    /// How often the person's own rules were used, by rule and day.
    pub rules: Vec<Number>,
}

/// The day on the clock of this laptop.
pub fn day_of(at: u64) -> String {
    let ahead = headroom_core::today::ahead(now(), &headroom_win::local_time());
    headroom_core::today::date(at, ahead)
}

/// Whether it has a window at all. Without one nobody can open it, so nothing would wake it.
fn has_window(app: &str) -> bool {
    let windows = headroom_win::windowed();
    let seen = |part: &Part| windows.iter().any(|(pid, _)| *pid == part.pid);
    headroom_win::parts(app).is_ok_and(|parts| parts.iter().any(seen))
}

/// A person can see a window of this app right now.
fn in_view(app: &str) -> bool {
    let windows = headroom_win::windowed();
    let seen = |part: &Part| windows.contains(&(part.pid, true));
    headroom_win::parts(app).is_ok_and(|parts| parts.iter().any(seen))
}

/// One slow look at everything that changes in minutes.
struct Slow {
    holds: Vec<Holds>,
    whole: Whole,
    then: Instant,
    all: Vec<Process>,
    seen: Vec<Seen>,
    air: Air,
    power: headroom_core::energy::Now,
    graphics: Option<f64>,
    /// Goes back and forth, because opening it takes a while.
    meter: Option<headroom_win::Meter>,
    /// Only if it was time to ask.
    rare: Option<Rare>,
    loose: Option<Vec<std::path::PathBuf>>,
    open: Vec<Thing>,
    /// Apps that can be opened again without a question from Windows.
    places: Vec<Place>,
}

/// The open apps, with what they hold. Those that run as administrator are left out.
fn places(open: &[Thing], seen: &[Seen]) -> Vec<Place> {
    let place = |thing: &Thing| {
        let Thing::App(app, place) = thing else {
            return None;
        };
        let parts: Vec<&Seen> = seen.iter().filter(|s| s.app == *app).collect();
        let ours = parts.iter().all(|s| !headroom_win::as_administrator(s.pid));
        (ours && !parts.is_empty()).then(|| Place {
            app: app.clone(),
            place: place.clone(),
            memory: parts.iter().map(|s| s.memory).sum(),
        })
    };
    open.iter().filter_map(place).collect()
}
/// What is asked only now and then: devices that do not work, and what harmful programs like to change.
type Rare = (Vec<(String, u32)>, Vec<(Mark, String)>);

/// Seconds after signing in when apps start up and get in each other's way.
const SIGN_IN: f64 = 180.0;
/// An app whose window comes to the front this soon after its start was opened just now. On a slow laptop that takes long.
const OPENED: f64 = 60.0;
/// Seconds after which it has its window and most of its memory.
const PLACE_AFTER: f64 = 12.0;
/// For opening early, a list of running apps may be this many seconds old.
const RAN: f64 = 4.0;
/// Looking which programs run is not free, so it is not done with every reading.
const EXAM_EVERY: f64 = 10.0;
const DAY: f64 = 86_400.0;
/// Troubles older than three months do not say much about today.
const TROUBLES_SHOWN: u64 = 90 * 86_400;
/// Seconds without any input until nobody is there.
const AWAY: u64 = 180;
/// Its own work is judged by the average of this many seconds.
const OWN_EVERY: f64 = 60.0;
/// The model must see at least this chance of real help. Below it nothing is touched.
const WORTH: f64 = 0.2;
/// With this chance it may act before the rules call it trouble. In the exam it was right in 9 of 10 cases like that.
const SURE: f64 = 0.5;
/// How often the times of an untroubled laptop are taken, to know what is usual.
const USUAL_EVERY: f64 = 1200.0;
/// A stutter is written down at most this often. All of them are counted.
const WRITTEN_EVERY: f64 = 30.0;

/// Times the small task, or small reads from the drive, without waiting here. So giving an app back never has to
/// wait for it.
fn time_work(cause: Cause, settle: Duration) -> Receiver<f64> {
    let (tell, time) = channel();
    std::thread::spawn(move || {
        std::thread::sleep(settle);
        let time = if cause == Cause::Drive {
            crate::trial::drive_apart()
        } else {
            crate::trial::open_apart()
        };
        if let Some(time) = time {
            // Fails only if nobody waits for it any more.
            let _ = tell.send(time);
        }
    });
    time
}

/// Headroom's own window is in front. Windows favours that, so a measurement would say nothing.
fn watched() -> bool {
    headroom_win::front().is_none_or(|front| Some(front) == headroom_win::own_name())
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

/// The clock of the habits: seconds since 1970 and the hour of the day. A long test jumps from one invented day to the
/// next with a file that says by how many seconds. It counts only together with a data folder of its own.
fn habit_clock() -> (u64, u8) {
    static JUMPS: std::sync::LazyLock<Option<PathBuf>> = std::sync::LazyLock::new(|| {
        std::env::var_os("HEADROOM_DATA")?;
        Some(PathBuf::from(std::env::var_os("HEADROOM_CLOCK")?))
    });
    let jump = JUMPS.as_ref().and_then(|file| {
        let text = std::fs::read_to_string(file).ok()?;
        text.trim().parse::<u64>().ok()
    });
    let hour = u64::from(headroom_win::local_hour());
    let jump = jump.unwrap_or(0);
    let past = headroom_win::local_time();
    let minutes = past.get(14..16).and_then(|m| m.parse().ok()).unwrap_or(0);
    let hour = (hour * 3600 + minutes * 60 + jump) / 3600 % 24;
    (now() + jump, hour as u8)
}

pub fn journal_file() -> io::Result<PathBuf> {
    let folder = settings::folder().ok_or_else(|| io::Error::other("no settings folder"))?;
    Ok(folder.join("journal.db"))
}

fn parts_text(count: usize) -> String {
    if count == 1 {
        "1 part".into()
    } else {
        format!("{count} parts")
    }
}

pub struct Keeper {
    store: io::Result<Store>,
    /// When it last tried to open the list of changes again.
    reopened: Option<Instant>,
    open: Vec<Change>,
    watcher: Option<Child>,
    /// Headroom is about to end as it should, so the helper is not needed any more.
    closing: bool,
    /// Something to tell the person.
    said: Option<String>,
    /// The history on screen is out of date.
    stale: bool,
    rules: Rules,
    helper: Helper,
    start: Instant,
    own: Vec<Own>,
    trying: Option<Try>,
    strain: Option<Strain>,
    lookout: Lookout,
    foresight: Foresight,
    omens: Omens,
    /// What was going on when something froze, and all freezes until now.
    recorder: Recorder,
    /// What goes on, minute by minute, for looking back.
    past: past::Recorder,
    freezes: Freezes,
    /// Silent windows of apps that Headroom held back when they fell silent.
    held_silent: Vec<Silent>,
    /// Apps that were held back until a moment ago, and when that ended.
    let_go: Vec<(String, f64)>,
    proof: Proof,
    warned: Option<Warned>,
    /// When it last warned.
    warned_at: f64,
    /// What `wanted` is about has not happened yet, and this says why it is expected.
    early: Option<String>,
    /// Who played sound, and when that was asked.
    heard: RefCell<Option<(f64, Option<Vec<u32>>)>>,
    /// Whether apps save power without the charger, and what that brings.
    saving: Saving,
    saving_looked: f64,
    /// Some app saves, or would.
    could_save: bool,
    /// Apps that keep their full speed without the charger until then, because the person or a rule said so.
    full_speed: HashMap<String, f64>,
    /// Keeps memory free, at a pace that pays. What each app gave comes from another thread.
    hold: Hold,
    /// Makes room for a game when it opens.
    room: Room,
    /// How long a known game runs and how often it stutters, for the log.
    session: Session,
    giving: Option<Receiver<HashMap<String, (u64, u64)>>>,
    /// How often it made room, and what came free the last time.
    made: (u64, u64),
    /// The parts a paused app had when it was paused.
    sleeping: HashMap<String, Vec<u32>>,
    /// What was promised to each app at the last look, while there is almost nothing left. And who was stopped for it.
    promises: Option<(f64, Vec<(String, u64)>)>,
    stopped_full: Vec<String>,
    /// A build that waits until nobody uses the laptop.
    build_waits: Option<String>,
    /// When resting apps were last asked for a reserve of memory.
    reserved: f64,
    /// Whether memory of Windows may be cleared too, and when that was asked.
    deeper: Option<(f64, bool)>,
    /// When everything at rest was cleared last, and what was free just before, until the effect is written down.
    cleared: f64,
    clearing: Option<u64>,
    /// Seconds until the next time. Longer if it gave little.
    clear_again: f64,
    /// When an app last gave memory back before it was short.
    gave: HashMap<String, f64>,
    /// The last glance at the processor: when, its times, and how many in a row were full.
    glance: Option<(f64, headroom_core::CpuTimes, u32)>,
    /// When glances found an overload, and how busy it was.
    spike: Option<(f64, f64)>,
    signs: Signs,
    /// Trouble that was seen, and until when it is worth asking which apps cause it.
    wanted: Option<(Cause, bool, f64)>,
    /// When each app was last in front.
    used: HashMap<String, f64>,
    learned: Vec<Learned>,
    learned_stale: bool,
    troubles_stale: bool,
    danger: Option<Trouble>,
    exam_looked: Option<f64>,
    /// Which apps run, and when that was asked.
    ran: RefCell<Option<(f64, Vec<String>)>>,
    /// Apps through which somebody is heard or seen right now, and when that was last looked at.
    live: Vec<String>,
    live_looked: Option<f64>,
    exam: bool,
    /// When help made a difference.
    eased: Vec<f64>,
    /// A sentence for a message through Windows: help has just made a difference.
    kicked: Option<String>,
    /// Names the app that fills the memory in an emergency, and the sentence about it.
    alarm: Alarm,
    alarmed: Option<String>,
    /// The app whose end the person waits for. Until then the laptop stays awake.
    waiting: Option<(Waiting, Option<headroom_win::Awake>)>,
    waiting_looked: f64,
    /// That end, in a sentence.
    done: Option<String>,
    signed_in: bool,
    /// `None` only if the file inside the program were damaged. Then the rules decide alone, as before.
    model: Option<Model>,
    /// Since when the model is sure that something would help, though the rules see no trouble.
    sure_since: Option<f64>,
    watch: Watch,
    /// The slow look that is on its way, and when the last one began.
    slow: Option<Receiver<Slow>>,
    /// Reads how much the processor takes. Asked for once, because not every laptop can tell.
    meter: Option<headroom_win::Meter>,
    metered: bool,
    energy: headroom_core::energy::Energy,
    energy_stale: bool,
    /// The time after signing in, and how far the own clock is behind it.
    rush: headroom_core::signin::Rush,
    signed: Option<f64>,
    slow_looked: Option<f64>,
    /// When the place of an app that was just opened is looked up, and the look itself.
    placing: Option<(f64, Option<Receiver<Vec<Place>>>)>,
    budget: Budget,
    asked: Vec<Asked>,
    asked_looked: f64,
    /// Until when apps that could not be asked are left alone.
    asked_rest: HashMap<String, f64>,
    /// The app everything waits for, and since when.
    first: Option<(String, f64)>,
    /// When the person said that it is slow, and what holds it up.
    slow_said: Option<(f64, Cause)>,
    answer: Option<String>,
    /// When its own work was last read, and how much it was then.
    own_work: Option<(f64, f64)>,
    /// When the battery was looked at, its percent, and whether the charger was in.
    battery: Option<(u64, u8, bool)>,
    slow_before: Option<(Instant, Vec<Process>)>,
    diary: Diary,
    aware: Aware,
    /// When the connections between programs were last asked for.
    linked: f64,
    aware_looked: f64,
    /// Windows that do not answer, and the one that the person has to decide about.
    silence: Silence,
    stuck: Option<Silent>,
    charger: Flips,
    /// Since when the taskbar is gone, and when it was started again. It was seen before if this is `Some`.
    taskbar: Option<(Option<f64>, Vec<f64>)>,
    devices_looked: Option<f64>,
    /// What harmful programs like to change, as it was at the last look.
    marks: Vec<(Mark, String)>,
    /// The charge at the last look, and whether it was plugged in.
    charge: Option<(u8, bool)>,
    /// The whole laptop stood still: when, and for how many seconds. Written down a little later, see `stood_still`.
    stood: Option<(f64, f64)>,
    found: Vec<(f64, Found)>,
    usual: Vec<(Reading, Usual)>,
    usual_saved: f64,
    timing: Option<(Reading, Receiver<f64>)>,
    timed: f64,
    written: Option<f64>,
    /// The page of the watchdog is out of date.
    memory_stale: bool,
    /// The events of the last 30 days, the newest first. Read from the drive once, and after that only added to.
    events: Option<Vec<Event>>,
    /// Degrees at the last look, and when the watts were last read.
    heat: Option<f64>,
    watts_read: Option<f64>,
    /// How busy the graphics chip was and how fast the processor ran, at the last look.
    graphics: Option<f64>,
    speed: Option<f64>,
    air: air::Watch,
    just: headroom_core::just::Just,
    just_looked: f64,
    /// What was open before this start, only after a restart of the laptop.
    before: Vec<Number>,
    /// `None` until it was looked at.
    open_things: Option<Vec<Thing>>,
    forgotten: Vec<(String, u64, u64)>,
    keep_open: again::Keep,
    loose: Vec<std::path::PathBuf>,
    loose_looked: Option<f64>,
    /// The charge that was written down last, 101 while the charger is in.
    charge_kept: Option<f64>,
    /// The charge that an earlier run saw last, and when.
    charge_before: Option<(u64, f64)>,
    /// There is more to say about what the apps did today.
    did_stale: bool,
    /// The page of the watchdog is open, so apps are looked at all the time.
    page: bool,
    /// The last answer of `loads`, and when it was given.
    loaded: Option<(f64, Vec<Load>)>,
    /// Says every second how likely lag is.
    risk: Risk,
    /// Opens apps before they are asked for.
    ready: Ready,
    nap: Nap,
    /// Apps that the person paused with a click. They end when the person opens them.
    by_hand: Vec<String>,
    /// When help against each app was needed, in the last hour.
    often: HashMap<String, Vec<f64>>,
    /// The app that fills the screen, while busy apps wait for it.
    fills: Option<String>,
    /// When room was last made for the next app.
    roomy: Option<f64>,
    /// Until when the app in front goes first, and apps that may not.
    leads: f64,
    leads_rest: HashMap<String, f64>,
    /// Before and after of the help that is active now.
    kept: Option<(f64, f64)>,
}

impl Keeper {
    /// Opens the journal and first of all undoes whatever an earlier run left behind.
    pub fn new() -> Self {
        let mut said = None;
        let store = journal_file()
            .and_then(|file| Store::open(&file))
            .map(|(store, damaged)| {
                if damaged {
                    said = Some("The list of changes was damaged. A copy is kept and a new one was started. Restart the laptop to end any change that was still active.".into());
                }
                store
            });
        let mut this = Keeper {
            store,
            reopened: None,
            open: Vec::new(),
            watcher: None,
            closing: false,
            said,
            stale: true,
            rules: Rules::default(),
            helper: Helper::default(),
            start: Instant::now(),
            own: Vec::new(),
            trying: None,
            strain: None,
            lookout: Lookout::default(),
            foresight: Foresight::default(),
            omens: Omens::default(),
            recorder: Recorder::default(),
            past: past::Recorder::default(),
            freezes: Freezes::default(),
            held_silent: Vec::new(),
            let_go: Vec::new(),
            proof: Proof::default(),
            warned: None,
            warned_at: -WARN_AGAIN,
            early: None,
            heard: RefCell::new(None),
            saving: Saving::default(),
            saving_looked: -SAVE_EVERY,
            could_save: false,
            full_speed: Default::default(),
            hold: Hold::default(),
            room: Room::default(),
            session: Session::default(),
            giving: None,
            made: (0, 0),
            sleeping: HashMap::new(),
            promises: None,
            stopped_full: Vec::new(),
            build_waits: None,
            reserved: -RESERVE_EVERY,
            deeper: None,
            cleared: -CLEAR_AGAIN,
            clearing: None,
            clear_again: CLEAR_AGAIN,
            gave: HashMap::new(),
            glance: None,
            spike: None,
            signs: Signs::default(),
            wanted: None,
            used: HashMap::new(),
            learned: Vec::new(),
            learned_stale: true,
            troubles_stale: true,
            danger: None,
            exam_looked: None,
            ran: RefCell::default(),
            live: Vec::new(),
            live_looked: None,
            exam: false,
            eased: Vec::new(),
            kicked: None,
            alarm: Alarm::default(),
            alarmed: None,
            waiting: None,
            waiting_looked: 0.0,
            done: None,
            // In the test with a movable clock nobody signs in.
            signed_in: std::env::args().any(|word| word == "--hidden")
                && std::env::var_os("HEADROOM_CLOCK").is_none(),
            model: Model::shipped(),
            sure_since: None,
            watch: Watch::default(),
            slow: None,
            meter: None,
            metered: false,
            energy: Default::default(),
            energy_stale: true,
            rush: Default::default(),
            signed: None,
            slow_looked: None,
            placing: None,
            budget: Budget::default(),
            asked: Vec::new(),
            asked_looked: 0.0,
            asked_rest: HashMap::new(),
            first: None,
            slow_said: None,
            answer: None,
            own_work: None,
            battery: None,
            slow_before: None,
            diary: Diary::default(),
            aware: Aware::default(),
            linked: -LINKS_EVERY,
            aware_looked: 0.0,
            silence: Silence::default(),
            stuck: None,
            charger: Flips::default(),
            taskbar: None,
            devices_looked: None,
            marks: Vec::new(),
            charge: None,
            stood: None,
            found: Vec::new(),
            usual: Reading::ALL.map(|r| (r, Usual::default())).into(),
            usual_saved: 0.0,
            timing: None,
            timed: 0.0,
            written: None,
            memory_stale: true,
            events: None,
            heat: None,
            watts_read: None,
            graphics: None,
            speed: None,
            did_stale: true,
            air: air::Watch::default(),
            just: headroom_core::just::Just::default(),
            just_looked: 0.0,
            before: Vec::new(),
            open_things: None,
            forgotten: Vec::new(),
            keep_open: again::Keep::default(),
            loose: Vec::new(),
            loose_looked: None,
            charge_kept: None,
            charge_before: None,
            page: false,
            loaded: None,
            risk: Risk::default(),
            nap: Nap::default(),
            ready: Ready::default(),
            by_hand: Vec::new(),
            often: HashMap::new(),
            fills: None,
            roomy: None,
            leads: 0.0,
            leads_rest: HashMap::new(),
            kept: None,
        };
        if let Ok(Ok(usual)) = this.store.as_ref().map(Store::usual) {
            this.usual = usual;
        }
        if let Ok(Ok(habits)) = this.store.as_ref().map(Store::habits) {
            this.watch.habits = habits;
        }
        if let Ok(store) = &this.store {
            this.diary = Diary::read(store);
            // Whoever only starts Headroom again still has everything open.
            if this.signed_in {
                this.before = store.numbers(again::KIND).unwrap_or_default();
            }
            let last = store.numbers(BATTERY_LAST).unwrap_or_default();
            this.charge_before = last.first().map(|n| (n.at, n.value));
            this.aware.know_windows(this.diary.known());
            this.aware
                .read_numbers(&store.numbers("job-").unwrap_or_default());
            this.omens = Omens::from_numbers(&store.numbers("omen").unwrap_or_default());
            this.freezes = Freezes::from_numbers(&store.numbers(freeze::KIND).unwrap_or_default());
            if this.freezes.is_empty() {
                // The first start with this list. What was noticed before is not lost.
                let old = store.events(now().saturating_sub(14 * 86_400));
                this.freezes = Freezes::from_record(&old.unwrap_or_default(), day_of);
            }
            this.lookout.wary = this.freezes.wary(now());
            // Counting began anew with each start, so the pages said that nothing was noticed.
            let day = store
                .events(now().saturating_sub(DAY as u64))
                .unwrap_or_default();
            let since = |event: &Event| -(now().saturating_sub(event.at) as f64);
            let felt = day.iter().filter(|e| e.what == What::Stutter);
            this.lookout.remember(
                { felt }
                    .map(|e| Hitch {
                        at: since(e),
                        cause: e.cause,
                    })
                    .collect(),
            );
            this.eased = { day.iter() }.filter(|e| e.helped()).map(since).collect();
            this.proof = Proof::from_numbers(&store.numbers("ahead").unwrap_or_default());
            this.saving = Saving::from_numbers(&store.numbers("saving").unwrap_or_default());
            this.risk = Risk::from_numbers(&store.numbers("risk").unwrap_or_default());
            this.ready = Ready::from_numbers(
                &store.numbers("before-").unwrap_or_default(),
                &store.numbers("place").unwrap_or_default(),
            );
        }
        this.read_learned();
        this.look();
        if !this.open.is_empty() {
            this.undo_where(|_| true);
            this.said = Some(if this.open.is_empty() {
                "Headroom was stopped last time before it could tidy up. Everything is back to how it was.".into()
            } else {
                "Headroom was stopped last time, and some changes are still active. See Changes made."
                    .into()
            });
        }
        if let Ok(store) = &this.store {
            // Old lines that stay a little longer do no harm.
            let _ = store.tidy(now());
        }
        this
    }

    fn look(&mut self) {
        if let Ok(open) = self.store.as_ref().map(Journal::open) {
            match open {
                Ok(open) => self.open = open,
                Err(error) => {
                    self.said = Some(format!("The list of changes cannot be read: {error}"))
                }
            }
            let asleep = self.open.iter().filter(|c| c.how == How::Pause);
            let asleep = asleep.map(|c| Sleeper {
                app: c.app.clone(),
                pid: c.pid,
                started: c.started,
            });
            self.nap.watch(asleep.collect());
        }
    }

    fn undo_where(&mut self, which: impl Fn(&Change) -> bool) {
        let time = self.time();
        let Ok(store) = &mut self.store else {
            return;
        };
        self.let_go.retain(|(_, at)| time - at < LET_GO);
        let ends = { self.open.iter() }.filter(|c| c.how.holds_back() && which(c));
        let ends = ends.map(|c| (c.app.clone(), time));
        self.let_go.extend(ends);
        // How long an app stood still. An app has many parts, and one line is enough.
        let mut woken: Vec<&Change> = { self.open.iter() }
            .filter(|c| c.how == How::Pause && which(c))
            .collect();
        woken.sort_by_key(|c| c.batch);
        woken.dedup_by_key(|c| c.batch);
        for change in woken {
            crate::letters::note(&headroom_core::letter::Thing {
                app: Some(change.app.clone()),
                lasted_ms: Some(now().saturating_sub(change.at) as f64 * 1000.0),
                ..crate::letters::thing("went-on")
            });
        }
        match undo(store, &Windows, now(), &which) {
            Ok(0) => {}
            Ok(_) => self.said = Some("Windows did not allow everything to be undone. It is still listed under Changes made, so you can try again.".into()),
            Err(error) => self.said = Some(format!("Could not undo: {error}")),
        }
        self.stale = true;
        self.look();
    }

    pub fn obey(&mut self, order: Order) {
        match order {
            Order::Calm(app) => {
                self.said = Some(match self.calm(&headroom_win::app_name(&app)) {
                    Ok(Ok(0)) => format!("{} is slowed down already.", plain(&app)),
                    Ok(Ok(count)) => format!(
                        "{} is slowed down now: {} leave more for your other apps.",
                        plain(&app),
                        parts_text(count)
                    ),
                    Ok(Err(refusal)) => {
                        format!(
                            "Headroom left {} alone, because {}.",
                            plain(&app),
                            refusal.reason()
                        )
                    }
                    Err(error) => format!("Nothing was changed. {error}"),
                });
            }
            Order::Keep(kind, numbers) => {
                if let Ok(store) = &mut self.store {
                    // Lost at worst, and then learned again.
                    let _ = store.keep_numbers(kind, &numbers);
                }
            }
            Order::Undo(batch) => {
                self.leave_alone(|own| own == batch);
                let saved = { self.open.iter() }.filter(|c| c.batch == batch && c.how == How::Save);
                self.full_speed
                    .extend(saved.map(|c| (c.app.clone(), f64::INFINITY)));
                self.undo_where(|c| c.batch == batch);
            }
            Order::UndoAll => {
                self.leave_alone(|_| true);
                let saved = self.those(How::Save).into_iter();
                self.full_speed
                    .extend(saved.map(|app| (app, f64::INFINITY)));
                self.undo_where(|_| true);
            }
            Order::RuleBegan(rule) => {
                let one = Number {
                    kind: RULE_USED.into(),
                    a: rule,
                    b: headroom_win::local_time().chars().take(10).collect(),
                    value: 1.0,
                    at: self::now(),
                };
                if let Ok(store) = &mut self.store {
                    // Only this count would be missing.
                    let _ = store.day_numbers(&[(one, true)]);
                }
                self.memory_stale = true;
            }
            Order::Back => {
                self.before.clear();
                self.memory_stale = true;
            }
            Order::ForgetLearned => {
                self.before.clear();
                let worked = self
                    .store
                    .as_ref()
                    .is_ok_and(|s| s.forget_learned().is_ok());
                self.said = Some(
                    if worked {
                        self.past = past::Recorder::default();
                        self.events = None;
                        if let Ok(mut fresh) = FRESH.lock() {
                            fresh.clear();
                        }
                        self.usual = Reading::ALL.map(|r| (r, Usual::default())).into();
                        self.found.clear();
                        self.watch.habits.clear();
                        self.diary = Diary::default();
                        self.aware.forget();
                        self.omens = Omens::default();
                        self.freezes = Freezes::default();
                        self.lookout.wary.clear();
                        self.proof = Proof::default();
                        self.saving = Saving::default();
                        self.risk = Risk::default();
                        self.ready = Ready::default();
                        self.memory_stale = true;
                        "Headroom starts learning again."
                    } else {
                        "What was learned could not be deleted. Try again."
                    }
                    .into(),
                );
                self.read_learned();
            }
            Order::SlowNow => self.slow_now(),
            Order::Tell(app) => {
                self.waiting = app.map(|app| {
                    let app = headroom_win::app_name(&app);
                    let awake = headroom_win::Awake::new(
                        "Headroom waits until the work of an app is done.",
                    );
                    (Waiting::new(app), awake)
                });
                self.waiting_looked = 0.0;
            }
            Order::Pause(app) => self.pause_by_hand(&headroom_win::app_name(&app)),
            Order::Wait(app) => {
                self.pause_by_hand(&headroom_win::app_name(&app));
                if let Some(said) = &self.said {
                    crate::asked::answer(said);
                }
            }
            Order::Wake(app) => {
                let app = headroom_win::app_name(&app);
                self.wake(&app, 3600.0);
                self.said = Some(format!("{} goes on again.", plain(&app)));
            }
            Order::First(app) => self.set_first(app.map(|a| headroom_win::app_name(&a))),
            Order::Stuck(end) => self.decide_stuck(end),
            Order::Hold => {
                let now = self.time();
                self.hold.ask(now);
            }
            Order::Seen(text) => {
                self.found.retain(|(_, f)| f.text != text);
                self.memory_stale = true;
            }
            Order::Rules(rules) => {
                self.undo_where(|c| rules.protected.contains(&c.app));
                let ruled = |app: &String| rules.pausing.contains(app);
                let sleeps = |app: &str| rules.sleep && hold::BROWSERS.contains(&app);
                self.stop_waiting(|a| !a.for_one && !ruled(&a.app) && !sleeps(&a.app));
                let by_hand = std::mem::take(&mut self.by_hand);
                self.undo_where(|c| {
                    let sleeps = rules.sleep && hold::BROWSERS.contains(&c.app.as_str());
                    let wanted =
                        rules.pausing.contains(&c.app) || by_hand.contains(&c.app) || sleeps;
                    c.how == How::Pause && !wanted
                });
                self.by_hand = by_hand;
                // A new rule is tried at once.
                (self.asked_looked, self.asked_rest) = (0.0, HashMap::new());
                if !rules.on {
                    self.stop_helping();
                }
                self.rules = rules;
            }
        }
    }

    /// The person undid something Headroom did by itself, so it does not do that again until it is restarted.
    fn leave_alone(&mut self, which: impl Fn(i64) -> bool) {
        let now = self.time();
        for asked in self.asked.iter().filter(|a| which(a.batch)) {
            self.asked_rest.insert(asked.app.clone(), now + 3600.0);
        }
        self.asked.retain(|a| !which(a.batch));
        for own in &self.own {
            if which(own.batch) {
                self.helper.rest(&own.app, Rest::Undone, now);
            }
        }
        self.own.retain(|own| !which(own.batch));
        if let Some(trying) = &mut self.trying {
            trying.apps.retain(|(_, batch)| !which(*batch));
            if trying.apps.is_empty() {
                self.trying = None;
            }
        }
    }

    /// It is slowed down, paused or goes first. One that only saves power can still be told to wait.
    fn held(&self, app: &str) -> bool {
        { self.open.iter() }.any(|c| c.app == app && c.how != How::Save)
    }

    /// Without the charger, apps in the background work economically.
    fn save_power(&mut self) {
        let now = self.time();
        let may = self.rules.on && self.rules.save && !self.exam;
        let plugged = self.charge.map(|(_, plugged)| plugged);
        let wanted = self.saving.now(now, plugged.filter(|_| may));
        let saves = self.open.iter().any(|c| c.how == How::Save);
        if saves && !wanted {
            self.undo_where(|c| c.how == How::Save);
        }
        let every = SAVE_EVERY * f64::from(self.budget.pace());
        if !may || plugged != Some(false) || now - self.saving_looked < every {
            return;
        }
        self.saving_looked = now;
        let loads = self.loads();
        let mut keep = self.rules.protected.clone();
        keep.extend(self.wanted_apps(false));
        self.full_speed.retain(|_, until| *until > now);
        keep.extend(self.full_speed.keys().cloned());
        let list = savers(&loads, &keep);
        self.could_save = !list.is_empty() || (saves && wanted);
        if !wanted {
            return;
        }
        for app in list {
            if self.open.iter().any(|c| c.app == app) {
                continue;
            }
            if !matches!(self.make(&app, How::Save), Ok(Ok(1..))) {
                // It plays sound, is a part of Windows or belongs to someone else. Some of that passes.
                self.full_speed.insert(app, now + SAVE_REST);
                continue;
            }
            let batch = { self.open.iter().rev() }.find(|c| c.app == app && c.how == How::Save);
            if let Some(batch) = batch.map(|c| c.batch) {
                self.note(
                    batch,
                    "The charger is out, so it works in a way that needs less power. It has its full speed again when you open it or plug in.",
                );
            }
        }
    }

    /// Apps that save power now, and the watts with and without when they are known.
    pub fn saves(&self) -> (Vec<String>, Option<(f64, f64)>) {
        (self.those(How::Save), self.saving.told())
    }

    /// Puts back apps that waited because the person wanted it.
    fn stop_waiting(&mut self, which: impl Fn(&Asked) -> bool) {
        let over: Vec<i64> = self
            .asked
            .iter()
            .filter(|a| which(a))
            .map(|a| a.batch)
            .collect();
        if !over.is_empty() {
            self.asked.retain(|a| !over.contains(&a.batch));
            self.undo_where(|c| over.contains(&c.batch));
        }
    }

    fn paused(&self, app: &str) -> bool {
        self.open
            .iter()
            .any(|c| c.how == How::Pause && c.app == app)
    }

    /// Lets an app stand still on a click.
    fn pause_by_hand(&mut self, app: &str) {
        self.asked_rest.remove(app);
        let name = plain(app);
        self.said = Some(match self.make(app, How::Pause) {
            Ok(Ok(0)) => format!("{name} could not be paused."),
            Ok(Ok(_)) => {
                self.by_hand.push(app.into());
                format!(
                    "{name} is paused and uses nothing but its memory. It goes on as soon as you point at it or open it."
                )
            }
            Ok(Err(refusal)) => format!("{name} was not paused, because {}.", refusal.reason()),
            Err(error) => format!("Nothing was changed. {error}"),
        });
    }

    /// Lets a paused app go on. It is not paused again for this many seconds.
    fn wake(&mut self, app: &str, rest: f64) {
        self.asked_rest.insert(app.into(), self.time() + rest);
        self.asked.retain(|a| a.app != app);
        self.undo_where(|c| c.how == How::Pause && c.app == app);
    }

    /// Paused apps that the pointer has woken, and those whose time is over.
    fn look_at_paused(&mut self) {
        for app in self.nap.woken() {
            self.wake(&app, PAUSE_AFTER);
        }
        // A link that is clicked in another app starts the browser once more, and that new part waits for the old ones.
        let asleep = self.those(How::Pause);
        self.sleeping.retain(|app, _| asleep.contains(app));
        for app in asleep {
            let parts = headroom_win::numbers(&app).unwrap_or_default();
            let known = self.sleeping.entry(app.clone());
            let known = known.or_insert_with(|| parts.clone());
            if parts.iter().any(|pid| !known.contains(pid)) {
                self.sleeping.remove(&app);
                self.wake(&app, PAUSE_AFTER);
            }
        }
        let now = self::now();
        let long = |c: &&Change| c.how == How::Pause && now.saturating_sub(c.at) >= BREATH;
        let mut long: Vec<String> = { self.open.iter().filter(long) }
            .map(|c| c.app.clone())
            .collect();
        long.dedup();
        for app in long {
            self.wake(&app, BREATH_FOR);
        }
    }

    /// Lets the app in front go before all others while the laptop is under pressure, or soon will be. This helps also
    /// against what may not be slowed down, such as Windows itself.
    fn lead(&mut self) {
        let now = self.time();
        let work = |cause| matches!(cause, Cause::Processor | Cause::Heat | Cause::Drive);
        let pressed = self.lookout.present(now).is_some_and(work)
            || (self.risk.now.chance >= LIMIT && self.risk.now.because.is_some_and(|b| work(b.0)));
        if pressed {
            self.leads = now + LEADS_FOR;
        }
        if now >= self.leads || !self.rules.on {
            if self.open.iter().any(|c| c.how == How::First) {
                self.undo_where(|c| c.how == How::First);
            }
            return;
        }
        let Some(front) = headroom_win::front() else {
            return;
        };
        let rests = self.leads_rest.get(&front).is_some_and(|t| now < *t);
        if rests || self.open.iter().any(|c| c.app == front) {
            return;
        }
        if !matches!(self.make(&front, How::First), Ok(Ok(1..))) {
            self.leads_rest.insert(front, now + ASKED_REST);
            return;
        }
        let batch = self.open.iter().rev().find(|c| c.app == front);
        if let Some(batch) = batch.map(|c| c.batch) {
            self.note(batch, "You use it, so it got the power first.");
        }
    }

    /// Opens an app before the person asks for it, if this is a good moment.
    fn get_ready(&mut self) {
        if !(self.rules.ready && self.rules.ahead) {
            return;
        }
        self.look_for_places();
        let time = self.time();
        if !self.ready.due(time) {
            return;
        }
        let tight = self.signs.size.map(Foresight::tight);
        let Some((free, tight)) = headroom_win::free_memory().zip(tight) else {
            return;
        };
        let trouble = self.lookout.present(time).is_some() || self.risk.now.chance >= LIMIT;
        let good = !trouble && !self.away() && self.live.is_empty() && !self.signed_in_lately();
        let moment = ready::Moment {
            good: good && headroom_win::power_to_spare() && headroom_win::good_moment(),
            // More than what is tight stays free, so it is never this that fills the memory.
            room: (free as f64 - 1.2 * tight).max(0.0) as u64,
            short: free as f64 <= tight,
            ..self.moment_now()
        };
        if !self.ready.expects(&moment).is_empty() {
            crate::sampler::trace(
                &format!(
                    "- expects {:?}, good {}, hands off {}, room {} MB, lag {:.2}",
                    self.ready.expects(&moment),
                    moment.good,
                    moment.still,
                    moment.room >> 20,
                    self.risk.now.chance
                ),
                Instant::now(),
            );
        }
        let done = match self.ready.look(&moment) {
            None => return,
            Some(Act::Room(app)) => {
                let early = self.roomy.is_some_and(|t| time - t < ROOM_EVERY);
                if !early && self.wanted.is_none() && self.trying.is_none() {
                    self.roomy = Some(time);
                    self.wanted = Some((Cause::Memory, false, time + 6.0));
                    self.early = Some(format!(
                        "Room for {}, which you will probably open soon.",
                        plain(&app)
                    ));
                }
                return;
            }
            Some(Act::Warm(app, place)) => {
                std::thread::spawn(move || headroom_win::warm(std::path::Path::new(&place)));
                crate::sampler::trace(&format!("- warmed {app}"), Instant::now());
                return;
            }
            Some(Act::Open(app, place, why)) => {
                let thing = Thing::App(app.clone(), place);
                std::thread::spawn(move || headroom_win::open_again(&thing));
                format!("Opened {} before you need it. {why}", plain(&app))
            }
            Some(Act::Close(app)) => {
                headroom_win::ask_to_close(&app);
                format!("Closed {} again, because you did not need it.", plain(&app))
            }
        };
        self.write_down(Event {
            at: self::now(),
            what: What::Acted,
            cause: None,
            apps: String::new(),
            times: None,
            expected: None,
            text: done,
        });
    }

    /// What opening apps in advance has to know, without whether it is a good moment for that.
    fn moment_now(&self) -> ready::Moment {
        let time = self.time();
        let mut ran = self.ran.borrow_mut();
        // Asking for the list costs more than all other questions of a round, and it is needed several times.
        if ran.as_ref().is_none_or(|(at, _)| time - at >= RAN) {
            *ran = Some((time, headroom_win::running().unwrap_or_default()));
        }
        let mut running = ran.as_ref().map(|r| r.1.clone()).unwrap_or_default();
        // Never touched means never opened, too.
        running.extend(self.rules.protected.iter().cloned());
        let (now, hour) = habit_clock();
        ready::Moment {
            time,
            now,
            hour,
            arriving: self.arriving(),
            still: headroom_win::idle_seconds(),
            running,
            ..ready::Moment::default()
        }
    }

    fn arriving(&self) -> bool {
        self.signed_in && self.time() < ARRIVES
    }

    fn signed_in_lately(&self) -> bool {
        self.signed_in && self.time() < SIGN_IN
    }

    /// A build that fills the memory waits while somebody uses the laptop, and goes on when they are away. Compilers are
    /// protected for people who write code, and one of them can stop a whole laptop for a long time.
    fn let_builds_wait(&mut self) {
        let idle = headroom_win::idle_seconds();
        if let Some(app) = self.build_waits.clone() {
            if idle >= promise::AWAY {
                self.build_waits = None;
                self.wake(&app, 0.0);
            } else if !self.paused(&app) {
                // It has its moment in between, it ended, or the person let it go on.
                self.build_waits = None;
            }
            return;
        }
        let Some((free, tight)) =
            headroom_win::free_memory().zip(self.signs.size.map(Foresight::tight))
        else {
            return;
        };
        let loads = self.loaded.as_ref().map_or(&[][..], |(_, loads)| loads);
        let builds = &self.rules.builds;
        let Some(app) = promise::build_to_wait(loads, builds, free, tight, idle).map(String::from)
        else {
            return;
        };
        let now = self.time();
        let rests = self.asked_rest.get(&app).is_some_and(|t| now < *t);
        if !self.rules.on || !self.rules.pause || rests || self.paused(&app) || in_view(&app) {
            return;
        }
        let protected = self.rules.protected.clone();
        self.rules.protected.retain(|p| *p != app);
        let made = self.make(&app, How::Pause);
        self.rules.protected = protected;
        if !matches!(made, Ok(Ok(1..))) {
            return;
        }
        let text = format!(
            "{} filled the memory while you use the laptop, so it waits. Nothing of its work is lost. It goes on when you have been away for two minutes, or when you undo this.",
            plain(&app)
        );
        let batch = { self.open.iter().rev() }.find(|c| c.app == app && c.how == How::Pause);
        let done = [(app.clone(), batch.map_or(0, |c| c.batch))];
        self.note(done[0].1, &text);
        self.write_down(Self::event(What::Acted, Cause::Memory, &done, text.clone()));
        self.build_waits = Some(app);
        self.kept = None;
        self.kicked = Some(text);
    }

    /// Memory stays almost full although everything was done that may be done. Then the person has to know which app it is,
    /// also when Headroom may not touch that one.
    fn name_the_cause(&mut self) {
        let Some((free, size)) = headroom_win::free_memory().zip(self.signs.size) else {
            return;
        };
        let now = self.time();
        let short = Alarm::wants(free, Foresight::tight(size));
        if !short {
            self.alarm.look(now, false, size, &[]);
            return;
        }
        let loads = self.loads();
        // One that stands still already is not the news.
        let awake: Vec<Load> = { loads.into_iter() }
            .filter(|l| !self.paused(&l.app))
            .collect();
        let Some(blame) = self.alarm.look(now, true, size, &awake) else {
            return;
        };
        let builds = &self.rules.builds;
        let alone = self.rules.protected.contains(&blame.app) || builds.contains(&blame.app);
        let text = blame.text(&plain(&blame.app), alone);
        let done = [(blame.app, 0)];
        self.write_down(Self::event(
            What::Found,
            Cause::Memory,
            &done,
            format!("{}{text}", headroom_core::suggest::FULL),
        ));
        self.alarmed = Some(text);
    }

    /// The last thing before everything stands still: memory is all but full, and an app in the background takes more
    /// and more although Windows already takes its memory first.
    fn stop_growing(&mut self) {
        let now = self.time();
        let Some((free, tight)) =
            headroom_win::free_memory().zip(self.signs.size.map(Foresight::tight))
        else {
            return;
        };
        if !self.rules.pause || free as f64 > tight * 0.7 {
            return;
        }
        let grown = self.own.iter().filter(|own| own.cause == Cause::Memory);
        let grown = grown.filter(|own| now - own.at >= GROWN_ON && !self.paused(&own.app));
        let Some(app) = { grown }
            .find(|own| self.grows(&own.app))
            .map(|own| own.app.clone())
        else {
            return;
        };
        // A window in view that stands still is called "Not responding" by Windows, and rightly so.
        let rests = self.asked_rest.get(&app).is_some_and(|t| now < *t);
        let rests = rests || in_view(&app) || !has_window(&app);
        if rests || !matches!(self.make(&app, How::Pause), Ok(Ok(1..))) {
            return;
        }
        let text = format!(
            "Memory was all but full, and {} took more and more. It stands still now, so that the laptop does not. It goes on when you point at it or open it.",
            plain(&app)
        );
        let batch = { self.open.iter().rev() }.find(|c| c.app == app && c.how == How::Pause);
        let done = [(app, batch.map_or(0, |c| c.batch))];
        self.note(done[0].1, &text);
        self.write_down(Self::event(What::Acted, Cause::Memory, &done, text.clone()));
        self.kept = None;
        self.kicked = Some(text);
    }

    /// Windows has almost nothing left to promise. When nothing is left, every app that asks for a little ends at once, and
    /// what was not saved is lost. So the one in the background that takes more and more stands still until there is room.
    fn stop_running_out(&mut self) {
        let Some((given, most)) = headroom_win::promised() else {
            return;
        };
        let left = promise::left(given, most);
        if left == Left::Enough {
            for app in std::mem::take(&mut self.stopped_full) {
                if self.paused(&app) {
                    self.wake(&app, BREATH_FOR);
                }
            }
        }
        if left != Left::AlmostNothing || !self.rules.pause {
            self.promises = None;
            return;
        }
        let (now, all) = (self.time(), headroom_win::promises());
        let Some((at, before)) = self.promises.replace((now, all.clone())) else {
            return;
        };
        for app in promise::takers(&before, &all, now - at) {
            let rests = self.asked_rest.get(&app).is_some_and(|t| now < *t);
            if rests || self.paused(&app) || in_view(&app) || !has_window(&app) {
                continue;
            }
            if !matches!(self.make(&app, How::Pause), Ok(Ok(1..))) {
                continue;
            }
            let text = format!(
                "Windows had almost no memory left to give, and {} took more and more. When nothing is left, apps end at once and unsaved work is lost. So it stands still until there is room again.",
                plain(&app)
            );
            let batch = { self.open.iter().rev() }.find(|c| c.app == app && c.how == How::Pause);
            let done = [(app.clone(), batch.map_or(0, |c| c.batch))];
            self.note(done[0].1, &text);
            self.write_down(Self::event(What::Acted, Cause::Memory, &done, text.clone()));
            self.stopped_full.push(app);
            self.kept = None;
            self.kicked = Some(text);
            return;
        }
    }

    fn set_first(&mut self, app: Option<String>) {
        self.stop_waiting(|a| a.for_one);
        self.asked_rest.clear();
        self.said = Some(match (&app, &self.first) {
            (Some(app), _) => format!(
                "{} has full speed now, until you close it or press Stop. Busy apps in the background are slowed down.",
                plain(app)
            ),
            (None, Some((old, _))) => format!("{} runs like the others again.", plain(old)),
            (None, None) => "Nothing had full speed.".into(),
        });
        let now = self.time();
        self.first = app.map(|app| (app, now));
    }

    /// The app everything waits for.
    pub fn first(&self) -> Option<String> {
        self.first.as_ref().map(|(app, _)| app.clone())
    }

    /// The person says that it is slow. Nothing has to last first, and a cause below the usual limits counts too.
    fn slow_now(&mut self) {
        let now = self.time();
        if self.exam || !self.rules.on {
            self.answer = Some(if self.exam {
                "Exam or anti-cheat software is running, so Headroom changes nothing.".into()
            } else {
                "Automatic help is off or resting. Switch it on, then try again.".into()
            });
            return;
        }
        let cause = self.signs.closest();
        let front = headroom_win::front().unwrap_or_default();
        let share = |v: Option<f64>| v.map_or("not known".into(), |v| format!("{:.0}%", v * 100.0));
        let state = format!(
            "The processor is {} busy, memory is {} full, the drive is {} busy.",
            share(self.signs.busy),
            share(self.signs.free.map(|f| 1.0 - f)),
            share(self.signs.drive.map(|(b, _)| b))
        );
        self.write_down(Event {
            at: self::now(),
            what: What::Stutter,
            cause,
            apps: front.clone(),
            times: None,
            expected: None,
            text: format!("You said it was slow. {state}"),
        });
        match cause {
            Some(cause) => {
                self.wanted = Some((cause, true, now + 10.0));
                self.slow_said = Some((now, cause));
            }
            None => {
                self.answer = Some(format!(
                    "The laptop has room. {state} So it is {} itself, the internet or a website. \"Is it my internet?\" can tell.",
                    if front.is_empty() { "the app" } else { &front }
                ));
            }
        }
    }

    /// What came of it, when that is known.
    pub fn answer(&mut self) -> Option<String> {
        if let Some((at, cause)) = self.slow_said {
            let names = |list: Vec<&str>| {
                let list: Vec<String> = list.into_iter().map(plain).collect();
                list.join(", ")
            };
            let held = format!("Held up by {}.", cause.words());
            let own: Vec<&str> = self.own.iter().map(|o| o.app.as_str()).collect();
            let text = if let Some(trying) = &self.trying {
                let apps = trying.apps.iter().map(|(a, _)| a.as_str()).collect();
                Some(format!(
                    "{held} Trying now whether {} can wait.",
                    names(apps)
                ))
            } else if !own.is_empty() {
                Some(format!("{held} Slowed down now: {}.", names(own)))
            } else if self.time() - at > 8.0 {
                Some(format!(
                    "{held} But no app in the background can be made to wait for that. It is the app you use, Windows itself or a driver."
                ))
            } else {
                None
            };
            if text.is_some() {
                self.slow_said = None;
                self.answer = text;
            }
        }
        self.answer.take()
    }

    /// Lets the apps wait that the person chose, if the guard rules allow it.
    fn keep_asked(&mut self, loads: &[Load]) {
        let now = self.time();
        if now - self.asked_looked < ASKED_EVERY * f64::from(self.budget.pace())
            || (self.rules.pausing.is_empty()
                && !self.rules.sleep
                && self.by_hand.is_empty()
                && self.first.is_none()
                && self.fills.is_none()
                && self.played().is_none())
        {
            return;
        }
        self.asked_looked = now;
        let running = headroom_win::running().unwrap_or_default();
        if let Some((first, since)) = self.first.clone()
            && (!running.contains(&first) || now - since > FIRST_MOST)
        {
            self.set_first(None);
        }
        let away = |app: &str| now - self.used.get(app).unwrap_or(&0.0);
        self.by_hand.retain(|app| running.contains(app));
        let ruled = self.rules.pausing.iter().filter(|_| self.rules.on);
        let ruled = ruled.filter(|app| running.contains(app) && away(app) >= PAUSE_AFTER);
        let mut still: Vec<String> = ruled.chain(&self.by_hand).cloned().collect();
        let sleepy: Vec<String> = if self.rules.on && self.rules.sleep {
            let waits = self.wanted_apps(false);
            let quiet = loads.iter().filter(|l| {
                hold::may_sleep(&l.app, l.away, l.processor, l.traffic)
                    && !waits.contains(&l.app)
                    && !self.rules.protected.contains(&l.app)
                    && !still.contains(&l.app)
            });
            quiet.map(|l| l.app.clone()).collect()
        } else {
            Vec::new()
        };
        still.extend(sleepy.iter().cloned());
        still.dedup();
        for app in still {
            let resting = self.asked_rest.get(&app).is_some_and(|t| now < *t);
            if resting || self.paused(&app) {
                continue;
            }
            if !matches!(self.make(&app, How::Pause), Ok(Ok(1..))) {
                self.asked_rest.insert(app, now + ASKED_REST);
                continue;
            }
            let batch = { self.open.iter().rev() }.find(|c| c.app == app && c.how == How::Pause);
            if let Some(batch) = batch.map(|c| c.batch) {
                let text = if sleepy.contains(&app) {
                    // Nothing takes it back now, so this is the memory that stays free.
                    self.trim_resting(&[(app.clone(), batch)]);
                    "You had not looked at it for ten minutes, so it sleeps. It goes on when you point at it or open it."
                } else {
                    "You asked for this. It goes on when you point at it or open it."
                };
                self.note(batch, text);
                self.asked.push(Asked {
                    app,
                    batch,
                    for_one: false,
                });
            }
        }
        if let Some((first, _)) = self.first.clone() {
            let busy = headroom_core::asked::for_one(&first, loads);
            let why = format!(
                "It waits for {}, because you asked for that.",
                plain(&first)
            );
            self.hold_back(&first, busy, &why);
            return;
        }
        // A game, a film or a presentation. Every hiccup is seen there.
        let fills = self.played();
        if fills != self.fills {
            self.stop_waiting(|a| a.for_one);
            self.fills = fills;
        }
        if let Some(front) = self.fills.clone() {
            let busy = headroom_core::asked::for_one(&front, loads);
            let why = if play::is_game(&front) {
                format!("It waits while you play {}.", plain(&front))
            } else {
                format!("It waits, because {} fills the screen.", plain(&front))
            };
            self.hold_back(&front, busy, &why);
        }
    }

    /// The app in front if it fills the screen, or a game that runs in a window.
    fn played(&self) -> Option<String> {
        if !self.rules.on {
            return None;
        }
        headroom_win::front().filter(|app| play::is_game(app) || headroom_win::full_screen())
    }

    /// Lets these wait for the one app that the person chose or that fills the screen.
    fn hold_back(&mut self, first: &str, busy: Vec<String>, why: &str) {
        let now = self.time();
        for app in busy {
            // What works for the one itself must not wait for it.
            if self.aware.works_for(&app).any(|owner| owner == first) {
                continue;
            }
            let resting = self.asked_rest.get(&app).is_some_and(|t| now < *t);
            // What waits already, for whatever reason, is fine.
            if resting || self.held(&app) {
                continue;
            }
            let done = matches!(self.calm(&app), Ok(Ok(1..)));
            let batch = self.open.iter().rev().find(|c| c.app == app);
            match batch.map(|c| c.batch).filter(|_| done) {
                Some(batch) => {
                    self.note(batch, why);
                    self.asked.push(Asked {
                        app,
                        batch,
                        for_one: true,
                    });
                }
                None => {
                    self.asked_rest.insert(app, now + ASKED_REST);
                }
            }
        }
    }

    fn stop_helping(&mut self) {
        // Its own click started the one that goes first, but pausing means that nothing is touched.
        self.first = None;
        self.by_hand.clear();
        self.leads = 0.0;
        self.stop_waiting(|_| true);
        self.undo_where(|c| !matches!(c.how, How::Calm | How::Ease));
        (self.trying, self.wanted) = (None, None);
        let own: Vec<i64> = self.own.drain(..).map(|own| own.batch).collect();
        if !own.is_empty() {
            self.undo_where(|c| own.contains(&c.batch));
        }
    }

    fn stage(&self) -> Stage {
        if let Some(trying) = &self.trying {
            let apps = trying.apps.iter().map(|(app, _)| app.clone()).collect();
            let cause = trying.cause;
            return match trying.before {
                Some(before) => Stage::Trying {
                    cause,
                    apps,
                    before,
                },
                None => Stage::Choosing { cause, apps },
            };
        }
        if let Some(first) = self.own.first() {
            return Stage::Keeping {
                cause: first.cause,
                apps: self.own.iter().map(|own| own.app.clone()).collect(),
                times: self.kept,
            };
        }
        let trouble = self.lookout.present(self.time());
        trouble.map_or(Stage::Watching, Stage::Trouble)
    }

    fn time(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn note(&mut self, batch: i64, note: &str) {
        if let Ok(store) = &self.store {
            // The change itself is written down already. Without the note only its explanation is missing.
            let _ = store.note(batch, note);
        }
        self.stale = true;
    }

    fn read_learned(&mut self) {
        if let Ok(learned) = self.store.as_ref().map(Store::learned) {
            self.learned = learned.unwrap_or_default();
        }
        self.learned_stale = true;
    }

    fn learn(&mut self, app: &str, helped: bool, expected: f64, measured: f64) {
        let own = self.taught(app).learn(expected, measured);
        if let Ok(store) = &self.store {
            // Without it the app is only asked again sooner.
            let _ = store.learn(app, helped, own, now());
        }
        self.read_learned();
    }

    /// What this laptop taught about an app.
    fn taught(&self, app: &str) -> Taught {
        let known = self.learned.iter().find(|l| l.app == app);
        known.map_or(Taught::default(), |l| l.own)
    }

    fn write_down(&mut self, event: Event) {
        if event.helped() {
            let now = self.time();
            self.eased.retain(|t| now - t < DAY);
            self.eased.push(now);
        }
        if let Ok(store) = &self.store {
            // The page would miss one line. Nothing else depends on it.
            let _ = store.add_event(&event);
        }
        if event.what == What::Stutter {
            self.session.stutter();
        }
        if let Some(mut thing) = headroom_core::letter::from_record(&event) {
            let apps = event.apps.split(", ").filter(|app| !app.is_empty());
            thing.parts = (event.what == What::Acted).then_some(apps.clone().count() as u32);
            let plays = headroom_win::front().is_some_and(|app| play::is_game(&app));
            thing.place = plays.then(|| "while-game".into());
            crate::letters::note(&thing);
            // Each app that was touched, so that one that suffers from it can be found.
            for app in apps.skip(1).take(4) {
                crate::letters::note(&headroom_core::letter::Thing {
                    app: Some(app.into()),
                    also: true,
                    ..thing.clone()
                });
            }
        }
        if let Some(events) = &mut self.events {
            events.insert(0, event);
        }
        self.memory_stale = true;
    }

    fn event(what: What, cause: Cause, apps: &[(String, i64)], text: String) -> Event {
        let names: Vec<&str> = apps.iter().map(|(app, _)| app.as_str()).collect();
        Event {
            at: now(),
            what,
            cause: Some(cause),
            apps: names.join(", "),
            times: None,
            expected: None,
            text,
        }
    }

    /// Asks the model about these apps. Without a model all of them are chosen, as the rules say.
    fn advice(&self, loads: &[Load], apps: &[String]) -> Advice {
        let front = headroom_win::front();
        let own = headroom_win::own_name();
        let others = |l: &&Load| Some(&l.app) != front.as_ref() && Some(&l.app) != own.as_ref();
        let loads: Vec<Load> = loads.iter().filter(others).cloned().collect();
        match &self.model {
            Some(model) => advise(
                model,
                (&self.signs, headroom_win::processors()),
                &loads,
                apps,
                |app| self.taught(app),
            ),
            None => Advice {
                apps: apps.to_vec(),
                gain: 0.0,
                chance: 1.0,
            },
        }
    }

    /// Keeps the charge, so the next start knows how much was left when everything stopped.
    fn keep_charge(&mut self) {
        let Some((at, percent, plugged)) = self.battery else {
            return;
        };
        let value = if plugged {
            CHARGING
        } else {
            f64::from(percent)
        };
        if self.charge_kept == Some(value) {
            return;
        }
        if let Ok(store) = &mut self.store {
            let number = Number {
                kind: BATTERY_LAST.into(),
                a: String::new(),
                b: String::new(),
                value,
                at,
            };
            if store.keep_numbers(BATTERY_LAST, &[number]).is_ok() {
                self.charge_kept = Some(value);
            }
        }
    }

    /// Compares what Windows wrote down with the charge that was seen last before this start.
    fn judge_the_end(&mut self, list: &[Record]) {
        let Some(end) = self
            .charge_before
            .and_then(|last| headroom_core::battery::ended_at(last, list))
        else {
            return;
        };
        let at = self.charge_before.take().map_or(0, |(at, _)| at);
        if let Ok(store) = &mut self.store {
            let number = Number {
                kind: BATTERY_END.into(),
                a: String::new(),
                b: at.to_string(),
                value: end,
                at,
            };
            // One line less in the record is all that is lost.
            let _ = store.day_numbers(&[(number, false)]);
        }
        self.write_down(Event {
            at: self::now(),
            what: What::Found,
            cause: None,
            apps: String::new(),
            times: None,
            expected: None,
            text: format!("The laptop went off by itself with {end:.0}% left in the battery. An old battery does that. Headroom warns before it gets there again."),
        });
    }

    /// Two looks are a minute apart. If the clock says hours, the laptop slept in between.
    fn look_at_the_battery(&mut self) {
        let new = headroom_win::battery().map(|b| (self::now(), b.percent, b.plugged));
        let old = std::mem::replace(&mut self.battery, new);
        if let Some(((then, before, false), (at, after, false))) = old.zip(new)
            && let Some(text) =
                records::sleep_loss(at.saturating_sub(then) as f64 / 3600.0, before, after)
        {
            self.write_down(Event {
                at,
                what: What::Found,
                cause: None,
                apps: String::new(),
                times: None,
                expected: None,
                text,
            });
        }
    }

    /// Measures what Headroom itself uses while its window is closed, and how much longer it waits because of that.
    /// An open window is drawn for the person, so that time does not count.
    pub fn pace(&mut self, open: bool) -> u32 {
        let now = self.time();
        if open {
            self.own_work = None;
            return 1;
        }
        match self.own_work {
            Some((then, _)) if now - then < OWN_EVERY => {}
            Some((then, before)) => {
                let work = headroom_win::own_work().unwrap_or(before);
                self.own_work = Some((now, work));
                let all = (now - then) * f64::from(headroom_win::processors().max(1));
                let share = (work - before) / all;
                crate::letters::own_share(share);
                // Looking half as often is part of normal life. Only what is left after that is worth telling.
                if self.budget.judge(share) && self.budget.pace() > 2 {
                    self.write_down(Event {
                        at: self::now(),
                        what: What::Found,
                        cause: None,
                        apps: "headroom".into(),
                        times: None,
                        expected: None,
                        text: format!(
                            "Headroom itself used {:.1}% of the processor for a minute. That is more than it may, so it now looks {} times less often.",
                            share * 100.0,
                            self.budget.pace()
                        ),
                    });
                }
            }
            None => self.own_work = headroom_win::own_work().map(|work| (now, work)),
        }
        self.budget.pace()
    }

    /// How long it takes until the laptop is quiet after signing in. Only for a start that Windows made itself.
    fn watch_the_rush(&mut self, now: f64) {
        if !self.signed_in || self.rush.over() {
            return;
        }
        if self.signed.is_none() {
            // If Windows does not tell it, this counts as too late.
            let since = headroom_win::since_sign_in().unwrap_or(f64::MAX);
            self.signed = Some(since - now);
        }
        let since = now + self.signed.unwrap_or(0.0);
        let drive = self.signs.drive.map(|d| d.0);
        if let Some(seconds) = self.rush.look(since, self.signs.busy, drive)
            && let Ok(store) = &mut self.store
        {
            let number = headroom_core::signin::number(self::now(), seconds);
            // One start less in the comparison is all that is lost.
            let _ = store.day_numbers(&[(number, false)]);
        }
    }

    /// Once in a while, on a thread of its own: what every app holds. Finds what grows slowly.
    fn look_slowly(&mut self) {
        let now = self.time();
        if let Some(waiting) = &self.slow {
            match waiting.try_recv() {
                Ok(looked) => {
                    self.slow = None;
                    self.judge_slowly(now, looked);
                }
                Err(TryRecvError::Disconnected) => self.slow = None,
                Err(TryRecvError::Empty) => {}
            }
            return;
        }
        // A small laptop is asked less often. The look itself takes about the same time everywhere.
        let every = Fit::of(self.signs.size).slow_look * f64::from(self.budget.pace());
        if self.slow_looked.is_some_and(|t| now - t < every) {
            return;
        }
        self.slow_looked = Some(now);
        self.look_at_the_battery();
        self.keep_charge();
        let devices = self.devices_looked.is_none_or(|t| now - t >= DEVICES_EVERY);
        if devices {
            self.devices_looked = Some(now);
        }
        // Nobody can have changed a document while nobody was there.
        let loose = self.loose_looked.is_none_or(|t| now - t >= LOOSE_EVERY)
            && !self.away()
            && !headroom_win::nearly_empty();
        if loose {
            self.loose_looked = Some(now);
        }
        let (tell, look) = channel();
        let new = !std::mem::replace(&mut self.metered, true);
        let meter = self.meter.take();
        std::thread::spawn(move || {
            let chip = meter.as_ref().and_then(headroom_win::Meter::watts);
            let battery = headroom_win::battery();
            let power = headroom_core::energy::Now {
                plugged: battery.as_ref().is_none_or(|b| b.plugged),
                chip,
                drain: { battery.and_then(|b| b.rate) }
                    .filter(|rate| *rate < 0)
                    .map(|rate| f64::from(-rate) / 1000.0),
            };
            let mut holds = headroom_win::holds();
            let (drawing, graphics) = headroom_win::graphics();
            for (app, share) in drawing {
                if let Some(app) = holds.get_mut(&app) {
                    app.graphics = share;
                }
            }
            let list = holds.into_values().collect();
            let all = headroom_win::processes().unwrap_or_default();
            let seen = headroom_win::everything().unwrap_or_default();
            // Nobody listens any more when automatic help was just switched off.
            let devices = devices.then(|| (headroom_win::broken_devices(), headroom_win::marks()));
            let loose = loose.then(headroom_win::loose_documents).flatten();
            let open = headroom_win::open_now(&seen);
            let _ = tell.send(Slow {
                power,
                graphics,
                meter: if new {
                    headroom_win::Meter::new()
                } else {
                    meter
                },
                loose,
                places: places(&open, &seen),
                open,
                holds: list,
                whole: headroom_win::whole(),
                then: Instant::now(),
                all,
                seen,
                air: headroom_win::air(),
                rare: devices,
            });
        });
        self.slow = Some(look);
    }

    fn forgotten_among(&self, open: &[Thing], seen: &[Seen]) -> Vec<(String, u64, u64)> {
        let now = self::now();
        let front = headroom_win::front();
        let one = |thing: &Thing| {
            let Thing::App(app, _) = thing else {
                return None;
            };
            if Some(app) == front.as_ref() || self.rules.protected.contains(app) {
                return None;
            }
            let parts = seen.iter().filter(|s| s.app == *app);
            let memory = parts.clone().map(|s| s.memory).sum();
            // Windows counts in ten-millionths of a second since 1601.
            let started = parts.map(|s| s.started).min()? / 10_000_000;
            let started = started.saturating_sub(11_644_473_600);
            Some((app.clone(), memory, started, self.diary.last(app)))
        };
        let open: Vec<_> = open.iter().filter_map(one).collect();
        if open.is_empty() {
            return Vec::new();
        }
        let days = self.store.as_ref().ok().and_then(|s| s.numbers("day").ok());
        let days = days.unwrap_or_default();
        let lately = days
            .iter()
            .filter(|d| now.saturating_sub(d.at) < 3 * 86_400);
        let used: std::collections::BTreeSet<_> = lately.map(|d| &d.b).collect();
        headroom_core::suggest::forgotten(&open, used.len(), now)
    }

    fn judge_slowly(&mut self, now: f64, slow: Slow) {
        let Slow {
            mut holds,
            whole,
            then,
            all,
            seen,
            air,
            power,
            graphics,
            meter,
            rare,
            loose,
            open,
            places,
        } = slow;
        self.aware.links = headroom_win::talks();
        self.aware.tie(&seen);
        guard::need(self.wanted_apps(true));
        if let Ok(mut known) = NEEDS.lock() {
            *known = (self.aware.all_ties(), self.diary.needs(self::now()));
        }
        self.ready.know(places);
        self.graphics = graphics;
        self.meter = meter;
        if let Some(watts) = power.drain.filter(|_| !power.plugged) {
            self.saving.read(now, watts, self.could_save);
            let saves = self.open.iter().any(|c| c.how == How::Save);
            let gone = self.watts_read.replace(now).map_or(0.0, |then| now - then);
            // Only from the difference that was measured here. If saving costs more than it gives, that counts too.
            if let Some((with, without)) = self.saving.told().filter(|_| saves && gone < 300.0) {
                let kept = (without - with) * gone / 3600.0;
                self.diary.gains.add(Gain::Energy, kept);
            }
        } else {
            self.watts_read = None;
        }
        self.energy.look(now, &seen, power);
        self.energy_stale = true;
        // Later than this nobody wants everything back.
        if now > BACK_SHOWN && !self.before.is_empty() {
            self.before.clear();
        }
        if let Some(list) = self.keep_open.look(open.clone())
            && let Ok(store) = &mut self.store
        {
            // Without this list only the offer after the next restart is missing.
            let _ = store.keep_numbers(again::KIND, &again::numbers(&list, self::now()));
        }
        let forgotten = self.forgotten_among(&open, &seen);
        if forgotten.len() != self.forgotten.len() {
            self.memory_stale = true;
        }
        self.forgotten = forgotten;
        self.open_things = Some(open);
        if let Some(loose) = loose.filter(|l| *l != self.loose) {
            self.loose = loose;
            self.memory_stale = true;
        }
        for found in self.air.see(now, air) {
            self.find(found);
        }
        let (devices, marks) = rare.unzip();
        let front = headroom_win::front();
        if let Some(app) = front.as_ref().filter(|app| {
            !self.open.iter().any(|c| c.app == **app)
                && Some(*app) != headroom_win::own_name().as_ref()
        }) {
            let parts = seen.iter().filter(|s| s.app == *app);
            let speeds: Vec<_> = parts
                .filter_map(|s| Windows.speed(s.pid, s.started).ok()?)
                .collect();
            for found in self.watch.slowed(now, app, &speeds) {
                self.find(found);
            }
        }
        let used = front.as_deref().filter(|_| !self.away());
        self.diary.did.look(now, &seen, used);
        self.did_stale = true;
        if let Some((before, old)) = &self.slow_before {
            let ticks = (then - *before).as_nanos() as u64 / 100;
            for app in headroom_core::apps(old, &all, ticks, whole.processors) {
                let name = headroom_core::plain_name(&app.name);
                if let Some(one) = holds.iter_mut().find(|h| h.app == name) {
                    one.processor = app.cpu;
                }
            }
        }
        self.slow_before = Some((then, all));
        for app in &mut holds {
            app.away = if Some(&app.app) == front.as_ref() {
                0.0
            } else {
                now - self.used.get(&app.app).unwrap_or(&0.0)
            };
        }
        let own = headroom_win::own_name();
        holds.retain(|h| Some(&h.app) != own.as_ref());
        for found in self.watch.see(now, &holds, &whole) {
            self.find(found);
        }
        if let Some(broken) = &devices {
            for found in self.watch.devices(now, broken) {
                self.find(found);
            }
        }
        if let Some(marks) = marks {
            for (_, text, advice) in headroom_core::live::changed(&self.marks, &marks) {
                self.find(Found {
                    kind: Kind::Changed,
                    app: String::new(),
                    text,
                    advice: advice.into(),
                });
            }
            self.marks = marks;
        }
        // An app that was closed, or a device that works again, needs no advice any more.
        // What belongs to no app goes after some hours. If it is still there, it is found again.
        self.found.retain(|(at, f)| match (f.kind, &devices) {
            (Kind::Device, Some(broken)) => broken.iter().any(|(name, _)| *name == f.app),
            (Kind::Device, None) => true,
            _ if f.app.is_empty() => now - at < FOUND_SHOWN,
            _ => holds.iter().any(|h| h.app == f.app),
        });
        self.memory_stale = true;
    }

    /// Learns what is usual on this laptop, while nothing is wrong.
    fn know_usual(&mut self, busy: Option<f64>) {
        let now = self.time();
        let memory = self.signs.free.map(|f| 1.0 - f);
        for (reading, value) in [(Reading::Memory, memory), (Reading::Processor, busy)] {
            let place = self.usual.iter_mut().find(|(r, _)| *r == reading);
            if let Some(((_, usual), value)) = place.zip(value) {
                usual.add(reading, value);
            }
        }
        if let Some((reading, waiting)) = &self.timing {
            match waiting.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(time) => {
                    let place = self.usual.iter_mut().find(|(r, _)| r == reading);
                    if let Some((_, usual)) = place {
                        usual.add(*reading, time);
                    }
                    self.memory_stale = true;
                }
                Err(TryRecvError::Disconnected) => {}
            }
            self.timing = None;
        }
        let quiet = self.lookout.present(now).is_none() && self.trying.is_none();
        let calm = busy.is_some_and(|b| b < 0.5) && quiet;
        if calm && now - self.timed >= USUAL_EVERY / 2.0 && !watched() {
            self.timed = now;
            // One after the other, because they take turns.
            let turn = ((now / (USUAL_EVERY / 2.0)) as u64).is_multiple_of(2);
            let (reading, cause) = if turn {
                (Reading::Task, Cause::Processor)
            } else {
                (Reading::Drive, Cause::Drive)
            };
            self.timing = Some((reading, time_work(cause, Duration::ZERO)));
        }
        if now - self.usual_saved >= 300.0 {
            self.usual_saved = now;
            if let Ok(store) = &mut self.store {
                // At worst the last five minutes are missing.
                let _ = store.keep_usual(&self.usual);
                let _ = store.keep_habits(&self.watch.habits, self::now());
            }
        }
    }

    /// Writes down that something was felt.
    fn felt(&mut self, now: f64) {
        self.diary.felt(headroom_win::idle_seconds() < THERE);
        if self.written.is_some_and(|t| now - t < WRITTEN_EVERY) {
            return;
        }
        let Some(hitch) = self.lookout.hitches(now).next_back().copied() else {
            return;
        };
        self.written = Some(now);
        let front = headroom_win::front().unwrap_or_default();
        let long = self
            .signs
            .answer
            .into_iter()
            .chain(self.signs.gap)
            .fold(0.0, f64::max);
        let why = hitch.cause.map_or(
            "The laptop had room, so it was the app itself or a driver".to_string(),
            |cause| format!("Held up by {}", cause.words()),
        );
        // Windows' own work is the most common reason, and nothing is broken then.
        let loads = self.loaded.as_ref().map_or(&[][..], |(_, loads)| loads);
        let job = loads
            .iter()
            .filter(|l| l.processor >= 0.1 || l.traffic >= 5e6)
            .max_by(|a, b| a.processor.total_cmp(&b.processor))
            .and_then(|l| headroom_core::deep::windows_job(&l.app));
        let job = job
            .filter(|_| hitch.cause.is_some())
            .map_or(String::new(), |job| {
                format!(" {job}, and that ends by itself.")
            });
        self.write_down(Event {
            at: self::now(),
            what: What::Stutter,
            cause: hitch.cause,
            apps: front,
            times: None,
            expected: None,
            text: format!("Stood still for {long:.0} ms. {why}.{job}"),
        });
        self.keep_moment();
    }

    /// For the page of the watchdog, if it changed since the last time.
    pub fn memory(&mut self) -> Option<Memory> {
        if !std::mem::take(&mut self.memory_stale) {
            return None;
        }
        let since = now().saturating_sub(30 * 86_400);
        if self.events.is_none() {
            self.events = self.store.as_ref().ok().and_then(|s| s.events(since).ok());
        }
        if let Some(events) = &mut self.events {
            events.retain(|e| e.at >= since);
            events.truncate(EVENTS_KEPT);
        }
        let events = self.events.clone();
        let usual = self.usual.iter().map(|(reading, usual)| {
            let pair = usual.under(*reading, 0.5).zip(usual.under(*reading, 0.95));
            (*reading, pair)
        });
        let running = self.watch.habits.iter().filter(|(_, h)| h.now > 0);
        let mut habits: Vec<_> = running.map(|(app, h)| (app.clone(), *h)).collect();
        habits.sort_by_key(|(_, h)| std::cmp::Reverse(h.now));
        let days = self.store.as_ref().ok().and_then(|s| s.numbers("day").ok());
        let mut days = headroom_core::numbers::days(&days.unwrap_or_default());
        days.drain(..days.len().saturating_sub(30));
        let taste = self
            .store
            .as_ref()
            .ok()
            .and_then(|s| s.numbers("card-").ok());
        let moments = self.store.as_ref().ok().and_then(|s| s.moments().ok());
        let numbers = |kind| self.store.as_ref().ok().and_then(|s| s.numbers(kind).ok());
        let today: String = headroom_win::local_time().chars().take(10).collect();
        let did = numbers(headroom_core::today::KIND).unwrap_or_default();
        let mut missing = headroom_core::missing::missing(&did, &today);
        // Windows brings and takes its own parts as it likes.
        missing.retain(|m| !headroom_win::windows_has(&m.app));
        Some(Memory {
            loose: self.loose.clone(),
            missing,
            back: { self.open_things.as_ref() }.map_or_else(Vec::new, |open| {
                again::offer(&self.before, open, self::now())
            }),
            forgotten: self.forgotten.clone(),
            battery_end: numbers(BATTERY_END)
                .and_then(|all| all.iter().map(|n| n.value).reduce(f64::max)),
            watts: self.saving.told(),
            rules: numbers(RULE_USED).unwrap_or_default(),
            taste: taste.unwrap_or_default(),
            freezes: self.freezes.clone(),
            asked: numbers(headroom_core::ask::KIND).unwrap_or_default(),
            checked: numbers(crate::whole::KIND).unwrap_or_default(),
            moments: moments.unwrap_or_default(),
            openings: self.diary.slow_openings(),
            air: (self.air.strength(), self.air.again()),
            guesses: self.diary.record(now()),
            days,
            habits,
            events: events.unwrap_or_default(),
            usual: usual.collect(),
            found: self.found.iter().map(|(_, f)| f.clone()).collect(),
        })
    }

    /// What the apps did today and in the last seven days, while somebody can see it.
    pub fn did(&mut self, open: bool) -> Option<[Vec<Did>; 2]> {
        if !open || !std::mem::take(&mut self.did_stale) {
            return None;
        }
        let store = self.store.as_ref().ok()?;
        let today: String = headroom_win::local_time().chars().take(10).collect();
        let week = headroom_core::today::days_before(&today, 6)?;
        Some([
            self.diary.did_since(store, &today, &today),
            self.diary.did_since(store, &week, &today),
        ])
    }

    /// Who uses the power, if there is news.
    pub fn energy(&mut self, open: bool) -> Option<headroom_core::energy::Told> {
        if !open || !std::mem::take(&mut self.energy_stale) {
            return None;
        }
        self.energy.told()
    }

    /// What calming each app would bring right now, the most first. Changes nothing.
    pub fn what_if(&mut self, open: bool) -> Option<Vec<WhatIf>> {
        self.page = open;
        if !open {
            return None;
        }
        if !self.rules.on || self.exam {
            return Some(Vec::new());
        }
        let loads = self.loads();
        let front = headroom_win::front();
        let own = headroom_win::own_name();
        let waited = self.wanted_apps(false);
        let mut list: Vec<WhatIf> = loads
            .iter()
            .filter(|l| l.processor >= 0.005 || l.traffic >= 2e5 || l.memory >= 150 << 20)
            .filter(|l| Some(&l.app) != own.as_ref())
            .map(|l| {
                let advice = self.advice(&loads, std::slice::from_ref(&l.app));
                let kept = if Some(&l.app) == front.as_ref() {
                    IN_USE.into()
                } else if self.rules.protected.contains(&l.app) {
                    "You protected it".into()
                } else if self.own.iter().any(|own| own.app == l.app) {
                    CALM.into()
                } else if waited.contains(&l.app) {
                    WANTED.into()
                } else {
                    String::new()
                };
                WhatIf {
                    app: l.app.clone(),
                    processor: l.processor,
                    traffic: l.traffic,
                    memory: l.memory,
                    times: advice.gain.exp(),
                    chance: advice.chance,
                    kept,
                }
            })
            .collect();
        list.sort_by(|a, b| b.chance.total_cmp(&a.chance));
        list.truncate(12);
        for one in list.iter_mut().filter(|w| w.kept.is_empty()) {
            if let Ok(Err(refusal)) = self.may(&one.app) {
                one.kept = refusal.reason().to_string();
            }
        }
        Some(list)
    }

    /// Notes what this day is like. Costs nothing but a short write every ten minutes.
    /// Only if the person said yes, and only while somebody uses the laptop.
    fn tell_the_maker(&mut self, memory: Option<f64>, there: bool) {
        if there && crate::letters::wants_look() {
            let loads = self.loaded.as_ref().map_or(&[][..], |(_, loads)| loads);
            let mut apps: Vec<&str> = loads.iter().map(|l| l.app.as_str()).collect();
            apps.sort_unstable();
            apps.dedup();
            crate::letters::look(headroom_core::letter::Look {
                helps: self.rules.on,
                memory,
                processor: self.signs.busy,
                drive: self.signs.drive.map(|(busy, _)| busy),
                on_battery: self.charge.is_some_and(|(_, plugged)| !plugged),
                apps: apps.len() as u32,
                graphics: self.graphics,
                heat: self.heat,
                speed: self.speed,
                ..Default::default()
            });
        }
        // Nothing goes online while an exam runs.
        if !self.exam {
            crate::letters::tick();
        }
    }

    fn note_day(&mut self) {
        let memory = headroom_win::memory().map(|m| m.used as f64 / m.total.max(1) as f64);
        self.diary.look(memory);
        // When nothing else asks about the apps, one look a minute is enough for looking back.
        if self.time() - self.aware_looked >= 50.0 {
            self.loads();
        }
        let there = headroom_win::idle_seconds() < THERE;
        self.tell_the_maker(memory, there);
        let seconds = self.diary.there(self.time(), there);
        self.diary.wears(seconds, self.charge, self.heat);
        let tight = self.signs.size.map(Foresight::tight);
        if tight
            .zip(headroom_win::free_memory())
            .is_some_and(|(tight, free)| free as f64 <= tight)
        {
            self.diary.short();
        }
        if let Ok(store) = &mut self.store {
            let day: String = headroom_win::local_time().chars().take(10).collect();
            let free = headroom_win::system_drive().map(|(_, free, _)| free);
            if self.diary.save(store, self::now(), &day, free) {
                // Tried again with the next saving if it fails.
                let _ = store.keep_numbers("job-", &self.aware.numbers());
                let _ = store.keep_numbers("omen", &self.omens.numbers(self::now()));
                let _ = store.keep_numbers("ahead", &self.proof.numbers(self::now()));
                let _ = store.keep_numbers(freeze::KIND, &self.freezes.numbers(self::now()));
                let _ = store.keep_numbers("saving", &self.saving.numbers(self::now()));
                let _ = store.keep_numbers("risk", &self.risk.numbers(self::now()));
                let _ = store.keep_numbers("before-", &self.ready.habits.numbers());
                let _ = store.keep_numbers("place", &self.ready.places(self::now()));
                self.memory_stale = true;
                self.keep_past();
            }
        }
    }

    /// Writes down what was learned since the last time. Called at the end.
    /// The last thing before Headroom ends.
    pub fn keep_all(&mut self) {
        self.closing = true;
        if let Ok(mut fresh) = FRESH.lock() {
            fresh.extend(self.past.take_all());
        }
        self.diary.due();
        self.note_day();
        crate::letters::keep();
    }

    /// The signs of stutter. Nothing is asked of other windows while exam or anti-cheat software runs.
    fn look_out(&mut self, busy: Option<f64>) {
        let now = self.time();
        let front = headroom_win::front();
        let game = front.as_deref().filter(|app| play::is_game(app));
        if let Some(played) = self.session.look(now, game) {
            crate::letters::note(&headroom_core::letter::Thing {
                app: Some(played.app),
                by_itself: Some(self.rules.on),
                place: Some("played".into()),
                lasted_ms: Some(played.seconds * 1000.0),
                parts: Some(played.stutters),
                ..crate::letters::thing("opened")
            });
        }
        if let Some(front) = front {
            self.used.insert(front, now);
        }
        if self.exam_looked.is_none_or(|t| now - t >= EXAM_EVERY) {
            self.exam_looked = Some(now);
            self.exam = headroom_win::running().map_or(true, |all| standing_down(&all));
        }
        if self.exam || !self.rules.on || cfg!(test) {
            (self.strain, self.wanted) = (None, None);
            (self.silence, self.stuck) = (Silence::default(), None);
            (self.slow, self.timing, self.sure_since) = (None, None, None);
            self.signs = Signs::default();
            self.lookout.restart();
            self.foresight.restart();
            self.risk.restart();
            if self.open.iter().any(|c| c.how == How::First) {
                self.undo_where(|c| c.how == How::First);
            }
            (self.warned, self.early) = (None, None);
            return;
        }
        if self.live_looked.is_none_or(|t| now - t >= LIVE_EVERY) {
            self.live_looked = Some(now);
            self.live = headroom_win::on_air(self::now());
        }
        let Some(strain) = &mut self.strain else {
            // Counters need two looks.
            self.strain = Strain::start();
            return;
        };
        let looked = Instant::now();
        self.signs = strain.read(busy);
        self.recorder.look(now, &self.signs);
        crate::sampler::trace("-- read", looked);
        if self.signs.jammed() {
            crate::sampler::trace("-- everything stands in line", looked);
        }
        let look = Look {
            signs: self.signs,
            room: headroom_win::free_memory(),
            promised: headroom_win::promised().map(|(now, _)| now),
            heat: strain.heat(),
        };
        self.heat = look.heat;
        self.speed = strain.speed();
        self.foresight.see(now, look);
        let seen = self.lookout.see(now, &self.signs);
        if seen.felt {
            self.felt(now);
            self.hold.felt(now);
        }
        self.hold_free(now);
        let helped = self.open.iter().any(|c| c.how != How::Save) || self.trying.is_some();
        let share = headroom_win::promised().map(|(now, most)| now as f64 / most.max(1) as f64);
        let lag = seen.felt || seen.act.is_some();
        let judged = self.risk.warned;
        self.risk.see(now, &self.signs, share, (lag, helped));
        let (came, warned) = self.risk.warned;
        if warned > judged.1 {
            self.diary.gains.add(Gain::Warned, warned - judged.1);
            self.diary.gains.add(Gain::Came, came - judged.0);
        }
        self.lead();
        self.get_ready();
        crate::sampler::trace("-- felt", looked);
        self.look_at_now(now);
        crate::sampler::trace("-- now", looked);
        self.watch_the_rush(now);
        self.look_slowly();
        crate::sampler::trace("-- slowly", looked);
        self.know_usual(busy);
        crate::sampler::trace("-- usual", looked);
        // The glances have seen it for a second already.
        let caught = self.spike.is_some_and(|(at, _)| now - at < 0.5) && self.signs.jammed();
        if let Some(cause) = seen.act.or(caught.then_some(Cause::Processor)) {
            // Which app it is can only be told from two looks, so the answer may come with the next reading.
            self.wanted = Some((cause, seen.felt, now + 10.0));
            self.early = None;
            self.omens.trouble(cause, now);
        }
        self.omens.settle(now, self::now());
        self.look_ahead(now, seen.felt);
        if self
            .wanted
            .is_some_and(|(cause, ..)| self.rules.skip.contains(&cause))
        {
            (self.wanted, self.early) = (None, None);
        }
        if let Some((cause, ..)) = self.wanted.filter(|(_, _, until)| now > *until) {
            let early = self.early.take();
            self.wanted = None;
            if let Some(why) = early.filter(|_| cause == Cause::Memory) {
                self.nothing_to_give(now, &why);
            }
        }
    }

    /// Memory runs out, and there is no app that may be touched, for example because the one in front fills it.
    fn nothing_to_give(&mut self, now: f64, why: &str) {
        self.warned_at = now;
        let loads = self.loads();
        let most = { loads.iter() }.max_by(|a, b| a.grows.total_cmp(&b.grows));
        let Some(most) = most.filter(|l| l.grows >= GROWS) else {
            return;
        };
        let name = plain(&most.app);
        self.write_down(Event {
            at: self::now(),
            what: What::Left,
            cause: Some(Cause::Memory),
            apps: most.app.clone(),
            times: None,
            expected: None,
            text: format!(
                "{why} {name} takes {} more each second. There was nothing that Headroom may take from others, so save your work there.",
                size_text(most.grows as u64)
            ),
        });
    }

    /// Memory is almost short, and nobody types right now. Then resting apps give some back before it is felt: on the real
    /// laptop four of five stutters came from full memory.
    /// If the person allowed it, everything at rest gives back what it does not use, services of Windows too. The app in
    /// front, sound and protected apps keep theirs. It happens beside this thread, because it takes a second.
    fn clear_everything(&mut self) {
        let now = self.time();
        if now - self.cleared < self.clear_again || self.clearing.is_some() {
            return;
        }
        if self.deeper.is_none_or(|(at, _)| now - at > 600.0) {
            self.deeper = Some((now, headroom_win::can_purge()));
        }
        if !self.deeper.is_some_and(|(_, may)| may) {
            return;
        }
        self.cleared = now;
        self.clearing = headroom_win::free_memory();
        let protected = self.rules.protected.clone();
        std::thread::spawn(move || {
            headroom_win::purge(headroom_win::USUAL, &headroom_win::left_alone(&protected));
        });
    }

    /// Keeps memory free until Headroom ends, as often as it pays. Never while somebody types, and never taken from the
    /// app in front, one that was used a moment ago, sound, or one that needs its memory back at once.
    fn hold_free(&mut self, now: f64) {
        if self.rules.skip.contains(&Cause::Memory) {
            return;
        }
        if let Some(Ok(apps)) = self.giving.as_ref().map(|one| one.try_recv()) {
            self.hold.gave(apps);
            self.giving = None;
        }
        let Some((free, total)) = headroom_win::free_memory().zip(self.signs.size) else {
            return;
        };
        if let Some(more) = self.hold.settled(now, free).filter(|m| *m >= SHOWN) {
            self.made = (self.made.0 + 1, more);
            self.diary.gains.add(Gain::Freed, more as f64);
        }
        if let Some(names) = self.hold.to_judge(now) {
            self.hold.judge(now, free, &headroom_win::held(&names));
        }
        // Whoever plays has no quiet moment. Room is made while the game loads, when nobody minds. What fills the screen is
        // treated like one, so a game that nobody has heard of gets the same.
        let game = self.played();
        let tight = Foresight::tight(total);
        let opens = self.room.due(now, game.as_deref(), free, total, tight);
        let quiet = (2..AWAY).contains(&headroom_win::idle_seconds());
        if self.trying.is_some()
            || self.clearing.is_some()
            || self.budget.pace() > 1
            || !(opens || quiet && self.hold.due(now, free, total))
            || headroom_win::nearly_empty()
        {
            return;
        }
        if opens {
            self.room.done(now);
        }
        let mut spared = self.rules.protected.clone();
        spared.extend(self.hold.spared(now));
        spared.extend(self.wanted_apps(false));
        // A game often starts from a browser, and that is then the largest one behind it.
        let most = if opens { 0.5 } else { HARDLY };
        let needs = self.diary.needs(self::now()).into_iter();
        spared.extend(needs.filter(|(_, need)| *need >= most).map(|(app, _)| app));
        self.hold.begun(now, free);
        let (send, receive) = channel();
        self.giving = Some(receive);
        std::thread::spawn(move || {
            let mut names = headroom_win::running().unwrap_or_default();
            names.sort();
            names.dedup();
            let before = headroom_win::held(&names);
            headroom_win::trim_apps(&spared);
            std::thread::sleep(Duration::from_secs(1));
            let after = headroom_win::held(&names);
            let both = |(app, had): (String, u64)| {
                let has = *after.get(&app)?;
                Some((app, (had, has)))
            };
            // Nobody listens any more if Headroom is about to end.
            let _ = send.send(before.into_iter().filter_map(both).collect());
        });
    }

    fn write_down_cleared(&mut self) {
        if self.time() - self.cleared < CLEARED {
            return;
        }
        let Some((before, after)) = self.clearing.take().zip(headroom_win::free_memory()) else {
            return;
        };
        let more = after.saturating_sub(before);
        let worth = more >= 150 << 20;
        self.clear_again = if worth {
            CLEAR_AGAIN
        } else {
            4.0 * CLEAR_AGAIN
        };
        if worth {
            self.diary.gains.add(Gain::Freed, more as f64);
            self.write_down(Event {
                at: self::now(),
                what: What::Acted,
                cause: Some(Cause::Memory),
                apps: String::new(),
                times: None,
                expected: None,
                text: format!(
                    "Memory was short. Everything at rest gave back what it did not use, services of Windows too. {} more was free {CLEARED:.0} seconds later.",
                    size_text(more)
                ),
            });
        }
    }

    fn reserve_due(&self, now: f64) -> bool {
        // Where full memory froze windows before, more is kept free.
        let known = self.lookout.wary.contains(&Cause::Memory);
        let reserve = if known { 2.2 } else { 1.6 };
        let tight = self.signs.size.map(Foresight::tight);
        let little = headroom_win::free_memory()
            .zip(tight)
            .is_some_and(|(free, tight)| (free as f64) < tight * reserve);
        little
            && now - self.reserved >= RESERVE_EVERY
            && (4..AWAY).contains(&headroom_win::idle_seconds())
    }

    /// Ends the warning whose time is over, and gives a new one if something is coming.
    fn look_ahead(&mut self, now: f64, felt: bool) {
        if let Some(warned) = &mut self.warned {
            warned.felt |= felt;
        }
        if let Some(warned) = self.warned.take_if(|w| now - w.at >= WARNED) {
            let helped = !warned.apps.is_empty();
            self.proof.add(helped, warned.felt);
            if helped && !warned.felt {
                self.write_down(Event {
                    at: self::now(),
                    what: What::Acted,
                    cause: Some(warned.cause),
                    apps: warned.apps.join(", "),
                    times: None,
                    expected: None,
                    text: IN_TIME.into(),
                });
            }
        }
        let free = self.wanted.is_none() && self.trying.is_none() && self.warned.is_none();
        let wait = now - self.warned_at < WARN_AGAIN;
        if !self.rules.ahead || !free || wait || !self.own.is_empty() || self.proof.useless() {
            return;
        }
        // Memory that is short already is the work of the lookout. For the others the first second counts: an overload
        // that has just begun is not felt yet, but it is after three.
        let sudden = |cause| matches!(cause, Cause::Processor | Cause::Drive);
        let coming = self.foresight.coming().into_iter();
        let next = { coming }.find(|c| c.within > 0.0 || sudden(c.cause));
        if let Some(coming) = next {
            self.wanted = Some((coming.cause, false, now + 6.0));
            self.early = Some(coming.text());
            return;
        }
        if self.reserve_due(now) {
            self.reserved = now;
            self.wanted = Some((Cause::Memory, false, now + 6.0));
            self.early = Some(
                "Little memory was left, and your hands were off the keyboard for a moment.".into(),
            );
            return;
        }
        // No line leads there yet, but the model has seen this before.
        let Answer { chance, because } = self.risk.now;
        if let Some((cause, _)) = because.filter(|_| chance >= LIMIT) {
            self.wanted = Some((cause, false, now + 6.0));
            self.early = Some(format!(
                "Lag was {:.0}% likely within ten seconds, mostly because of {}.",
                chance * 100.0,
                cause.words()
            ));
        }
    }

    /// Something is coming. Every fifth time it is left alone, to know whether acting early is worth it.
    fn act_ahead(&mut self, cause: Cause, apps: Vec<(String, i64)>, why: &str) {
        let now = self.time();
        self.warned_at = now;
        let mut warned = Warned {
            cause,
            at: now,
            apps: Vec::new(),
            felt: false,
        };
        if self.proof.leave_next() {
            let text = format!(
                "{why} Nothing was done this time, on purpose. Only so can Headroom tell whether acting early helps you."
            );
            self.write_down(Self::event(What::Left, cause, &apps, text));
            self.warned = Some(warned);
            return;
        }
        let before = headroom_win::free_memory();
        let done = self.calm_all(&apps, cause, &format!("{why} It acted before that."));
        if done.is_empty() {
            return;
        }
        let mut text = format!("{why} These were slowed down before anything was felt.");
        if cause == Cause::Memory {
            self.trim_resting(&done);
            self.gave.extend(done.iter().map(|d| (d.0.clone(), now)));
            let more = before
                .zip(headroom_win::free_memory())
                .map_or(0, |(old, new)| new.saturating_sub(old));
            let growing: Vec<String> = { done.iter() }
                .filter(|d| self.grows(&d.0))
                .map(|d| plain(&d.0))
                .collect();
            text = if growing.is_empty() {
                format!(
                    "{why} Apps you had not used for a while gave back {}.",
                    size_text(more)
                )
            } else {
                format!(
                    "{why} {} took more and more, so Windows now takes its memory first and not that of the app you use.",
                    growing.join(" and ")
                )
            };
        }
        for own in &mut self.own {
            if done.iter().any(|d| d.1 == own.batch) {
                own.until = now + WARNED;
            }
        }
        for (_, batch) in &done {
            self.note(*batch, &text);
        }
        warned.apps = done.iter().map(|d| d.0.clone()).collect();
        self.kept = None;
        self.write_down(Self::event(What::Acted, cause, &done, text));
        self.warned = Some(warned);
    }

    /// What can only be seen while it happens, and what is done about it at once.
    fn look_at_now(&mut self, now: f64) {
        let silent = headroom_win::silent();
        if !silent.is_empty() || self.silence.any() {
            self.look_at_silent(now, &silent);
        }
        self.charge = headroom_win::battery().map(|b| (b.percent, b.plugged));
        if self
            .charger
            .see(now, self.charge.map(|(_, plugged)| plugged))
        {
            self.find(Found {
                kind: Kind::Charger,
                app: String::new(),
                text: "The charger went off and on at least 6 times in 10 minutes.".into(),
                advice: "Look whether the plug is loose at the laptop, at the charger and in the wall. A cable that is broken inside does the same.".into(),
            });
        }
        self.look_at_taskbar(now);
        self.write_down_the_stop(now);
    }

    /// The person has decided about the app that does nothing any more.
    fn decide_stuck(&mut self, end: bool) {
        let Some(one) = self.stuck.take().filter(|_| end) else {
            return;
        };
        // It may have come back while the person was reading.
        if !headroom_win::silent().contains(&one) {
            self.said = Some(format!("{} answers again, so nothing was ended.", one.app));
            return;
        }
        self.said = Some(match headroom_win::end_by_force(&one) {
            Ok(()) => format!("{} was ended. You can open it again.", one.app),
            Err(error) => format!("{} could not be ended. Windows said: {error}", one.app),
        });
    }

    /// The laptop was asleep. Everything in the background wants to catch up now.
    pub fn back_again(&mut self) {
        self.leads = self.time() + WAKES;
    }

    /// The laptop was asleep this many hours.
    pub fn woke_up(&mut self, hours: f64) {
        self.stood = None;
        let (Some((before, false)), Some(after)) = (self.charge, headroom_win::battery()) else {
            return;
        };
        if let Some(text) = headroom_core::live::night(before, after.percent, hours) {
            self.find(Found {
                kind: Kind::Night,
                app: String::new(),
                text,
                advice: "Something kept it half awake. Take out USB devices before closing the lid. For a whole night, shut it down or use Hibernate.".into(),
            });
        }
    }

    /// The whole laptop stood still, so not even the first in line was served. Some laptops do not say that they went to
    /// sleep, so this waits for the record of Windows about it.
    pub fn stood_still(&mut self, seconds: f64) {
        if self.rules.on && headroom_win::idle_seconds() < 120 {
            self.stood = Some((self.time(), seconds));
        }
    }

    /// The minute before, for whoever wants to know later what was going on. The line in the record has the same time.
    fn keep_moment(&mut self) {
        let loads = self.loads();
        let own = headroom_win::own_name();
        let others: Vec<Load> = loads
            .into_iter()
            .filter(|l| Some(&l.app) != own.as_ref())
            .collect();
        let moment = moment::Moment::new(now(), self.foresight.points_before(), &others);
        if let Ok(store) = &mut self.store {
            // Only this picture would be missing.
            let _ = store.keep_moment(&moment);
        }
    }

    /// Written at once. Whoever switches off a frozen laptop would lose it otherwise.
    fn keep_freezes(&mut self) {
        if let Ok(store) = &mut self.store {
            // Only this count would be missing.
            let _ = store.keep_numbers(freeze::KIND, &self.freezes.numbers(self::now()));
        }
        self.memory_stale = true;
    }

    fn write_down_the_stop(&mut self, now: f64) {
        let Some((_, seconds)) = self.stood.take_if(|(at, _)| now - *at >= 20.0) else {
            return;
        };
        let mut freeze = { &self.recorder }.judge("", now - seconds, now, Why::Stuck, false);
        freeze.seconds = seconds;
        freeze.cause = freeze.cause.or(self.lookout.present(now));
        self.freezes.add(&freeze, self::now(), &day_of(self::now()));
        self.lookout.wary = self.freezes.wary(self::now());
        self.keep_freezes();
        self.write_down(Event {
            at: self::now(),
            what: What::Stutter,
            cause: freeze.cause,
            apps: "the whole laptop".into(),
            times: None,
            expected: None,
            text: freeze.text(plain),
        });
        self.keep_moment();
    }

    fn look_at_silent(&mut self, now: f64, silent: &[Silent]) {
        let loads = self.loads();
        let all = f64::from(headroom_win::processors().max(1));
        self.recorder.apps(now, &loads);
        let uses = |app: &str| {
            let load = loads.iter().find(|l| l.app == app)?;
            Some((load.processor * all, load.traffic))
        };
        let there = |one: &Silent| headroom_win::runs(one);
        for step in self.silence.see(now, silent, uses, there) {
            match step {
                Step::Help(one) => {
                    // Whatever holds it up is eased, if there is anything. And it is never kept slow itself.
                    let own = self.own.iter().any(|own| own.app == one.app);
                    let holds =
                        { self.open.iter() }.any(|c| c.app == one.app && c.how.holds_back());
                    let held = { self.let_go.iter() }
                        .any(|(app, at)| *app == one.app && now - at < LET_GO);
                    if own || holds || held {
                        self.held_silent.push(one.clone());
                    }
                    if own {
                        self.end(
                            &one.app,
                            Rest::Used,
                            "It stopped answering, so it has its full speed again.",
                        );
                    }
                    if let Some(cause) = self.signs.trouble(true) {
                        self.wanted = Some((cause, true, now + 10.0));
                    }
                }
                Step::Ask(one) => {
                    // Parts of Windows and of other people are never ended.
                    let may = headroom_win::parts(&one.app)
                        .is_ok_and(|parts| headroom_core::guard::may_close(&parts).is_ok());
                    if may {
                        self.stuck = Some(one);
                    }
                }
                Step::Over(one, seconds, why, gone) => {
                    if self.stuck.as_ref() == Some(&one) {
                        self.stuck = None;
                    }
                    let held = self.held_silent.contains(&one);
                    self.held_silent.retain(|s| *s != one);
                    let end = if gone { " Then it was closed." } else { "" };
                    let freeze = { &self.recorder }.judge(&one.app, now - seconds, now, why, held);
                    self.freezes.add(&freeze, self::now(), &day_of(self::now()));
                    self.lookout.wary = self.freezes.wary(self::now());
                    self.keep_freezes();
                    self.write_down(Event {
                        at: self::now(),
                        what: What::Stutter,
                        cause: freeze.cause,
                        apps: one.app.clone(),
                        times: None,
                        expected: None,
                        text: format!("{}{end}", freeze.text(plain)),
                    });
                    self.keep_moment();
                }
            }
        }
    }

    /// The taskbar and the desktop belong to one program. If it is gone and Windows does not bring it back, Headroom does.
    fn look_at_taskbar(&mut self, now: f64) {
        let there = headroom_win::taskbar().is_some();
        let Some((gone, starts)) = &mut self.taskbar else {
            // Right after signing in it may not be there yet.
            self.taskbar = there.then(|| (None, Vec::new()));
            return;
        };
        if there {
            *gone = None;
            return;
        }
        let since = *gone.get_or_insert(now);
        starts.retain(|t| now - t < 3600.0);
        if now - since < TASKBAR_GONE || starts.len() >= 2 {
            return;
        }
        starts.push(now);
        *gone = None;
        if headroom_win::start_taskbar().is_ok() {
            self.write_down(Event {
                at: self::now(),
                what: What::Acted,
                cause: None,
                apps: "explorer".into(),
                times: None,
                expected: None,
                text: "The taskbar and the desktop were gone for 20 seconds, so Headroom started them again.".into(),
            });
        }
    }

    /// Something slow was found. It is shown until it is over, and written down.
    fn find(&mut self, found: Found) {
        crate::letters::note(&headroom_core::letter::Thing {
            app: (!found.app.is_empty()).then(|| found.app.clone()),
            by_itself: Some(true),
            ..crate::letters::thing(headroom_core::letter::found_word(found.kind))
        });
        self.write_down(Event {
            at: self::now(),
            what: What::Found,
            cause: None,
            apps: found.app.clone(),
            times: None,
            expected: None,
            text: format!("{}: {} {}", found.kind.title(), found.text, found.advice),
        });
        self.found
            .retain(|(_, f)| (f.kind, &f.app) != (found.kind, &found.app));
        self.found.push((self.time(), found));
        self.memory_stale = true;
    }

    /// What each app uses now. Empty at the first call, because it takes two looks.
    fn loads(&mut self) -> Vec<Load> {
        let now = self.time();
        if let Some((_, loads)) = self.loaded.as_ref().filter(|(t, _)| now - t < 0.4) {
            // Two questions right after each other. The time between them would be too short to count anything.
            return loads.clone();
        }
        let loads = self.look_at_apps();
        self.alarm.note(now, &loads);
        self.loaded = Some((now, loads.clone()));
        loads
    }

    fn look_at_apps(&mut self) -> Vec<Load> {
        let Some(seen) = headroom_win::everything() else {
            return Vec::new();
        };
        let now = self.time();
        let idle = headroom_win::idle_seconds() as f64;
        if let Some(front) = headroom_win::front() {
            self.aware.front(&front, now, self::now());
        }
        let early = self.signed_in && now < SIGN_IN;
        if now - self.linked >= LINKS_EVERY {
            self.linked = now;
            self.aware.links = headroom_win::talks();
        }
        self.aware.look(now, self::now(), &seen, idle, early);
        self.aware_looked = now;
        guard::need(self.wanted_apps(true));
        let needs = self.diary.needs(self::now());
        let front = headroom_win::front();
        // A program without a window is needed as much as the app that it works for.
        let need = |app: &String| {
            let all = std::iter::once(app).chain(self.aware.works_for(app));
            all.map(|app| match needs.get(app) {
                _ if front.as_ref() == Some(app) => 1.0,
                need => need.copied().unwrap_or(0.0),
            })
            .fold(0.0, f64::max)
        };
        let all = f64::from(headroom_win::processors().max(1));
        let loads: Vec<Load> = self
            .aware
            .uses
            .iter()
            .map(|(app, one)| Load {
                app: app.clone(),
                processor: (one.processor / all).min(1.0),
                traffic: one.traffic,
                memory: one.memory,
                grows: one.grows,
                // One that was never in front has been in the background since Headroom started.
                away: now - self.used.get(app).unwrap_or(&0.0),
                need: need(app),
            })
            .collect();
        if let Some(memory) = headroom_win::memory() {
            let share = memory.used as f64 / memory.total.max(1) as f64;
            self.past.look(self::now(), share, &loads);
            let done = self.past.take();
            if !done.is_empty()
                && let Ok(mut fresh) = FRESH.lock()
            {
                fresh.extend(done);
            }
        }
        loads
    }

    /// Writes the past down. What cannot be written waits for the next time, but not for ever.
    fn keep_past(&mut self) {
        let Ok(store) = &mut self.store else { return };
        let Ok(mut fresh) = FRESH.lock() else { return };
        if store.keep_past(&fresh).is_ok() || fresh.len() > 600 {
            fresh.clear();
        }
    }

    /// Apps that keep their speed, because the person waits for them.
    fn wanted_apps(&self, felt: bool) -> Vec<String> {
        let idle = headroom_win::idle_seconds() as f64;
        self.aware.wanted(self.time(), now(), idle, felt)
    }

    /// Nobody is at the laptop, and it is not on battery. Then all work may go on at full speed.
    fn nobody_waits(&self) -> bool {
        self.away() && headroom_win::plugged_in() == Some(true)
    }

    /// Nobody touched anything for a while, and nothing asks for the screen to stay on.
    pub fn away(&self) -> bool {
        headroom_win::idle_seconds() >= AWAY && !headroom_win::screen_kept_on()
    }

    /// Looks for apps that hold up everything else. Called with every reading.
    pub fn help(&mut self, busy: Option<f64>) {
        let begun = Instant::now();
        // What the glances saw is newer than the average since the last look.
        let spike = self.spike.filter(|(at, _)| self.time() - at < 0.5);
        let busy = match spike {
            Some((_, full)) => Some(busy.unwrap_or(0.0).max(full)),
            None => busy,
        };
        // Without the list of changes nothing may be changed. One failed opening must not end help for the whole day.
        if self.store.is_err() && self.reopened.is_none_or(|t| t.elapsed() >= REOPEN) {
            self.reopened = Some(begun);
            if let Ok((store, _)) = journal_file().and_then(|file| Store::open(&file)) {
                self.store = Ok(store);
                self.look();
            }
        }
        self.look_out(busy);
        crate::sampler::trace("- signs", begun);
        self.note_day();
        crate::sampler::trace("- day", begun);
        if self.first.is_none() {
            self.keep_asked(&[]);
        }
        self.let_builds_wait();
        self.stop_growing();
        self.stop_running_out();
        self.name_the_cause();
        // It undoes what is left after a crash and starts Headroom again, so it is there from the beginning.
        if self.watcher.is_none() && self.time() > 20.0 && !cfg!(test) {
            // Tried again with the next look.
            self.watcher = watch().ok();
        }
        self.save_power();
        self.write_down_cleared();
        if self.trying.is_some() {
            return;
        }
        let mut rules = self.rules.clone();
        rules.fit = Fit::of(self.signs.size);
        if self.signed_in && self.time() < SIGN_IN {
            // Right after signing in many apps start at once, and waiting is what people feel then.
            rules.eager = Eager::Early;
        }
        if !self.live.is_empty() {
            // Somebody is talking to people. Waiting for a stutter would be too late, and others would hear it.
            rules.eager = Eager::Early;
            rules.protected.extend(self.live.iter().cloned());
        }
        let eased: Vec<(String, Cause)> = self
            .own
            .iter()
            .filter(|own| own.cause != Cause::Processor && !self.lookout.still(own.cause))
            .filter(|own| self.time() >= own.until)
            .map(|own| (own.app.clone(), own.cause))
            .collect();
        for (app, cause) in eased {
            let note = match cause {
                Cause::Memory => "There is room in memory again.",
                Cause::Drive => "The drive is free again.",
                Cause::Heat | Cause::Processor => "The processor runs freely again.",
            };
            self.end(&app, Rest::GivenBack, note);
        }
        if self.nobody_waits() {
            let apps: Vec<String> = self.own.iter().map(|own| own.app.clone()).collect();
            for app in apps {
                self.end(
                    &app,
                    Rest::GivenBack,
                    "Nobody was at the laptop, so everything could work at full speed.",
                );
            }
            (self.wanted, self.early) = (None, None);
            return;
        }
        // Something may be worth doing before it counts as trouble. The model tells.
        let early = self.signs.busy.is_some_and(|b| b >= 0.4)
            || self.signs.drive.is_some_and(|(_, waiting)| waiting >= 1.0);
        let look = self.first.is_some()
            || self.wanted.is_some()
            || early
            || Helper::worth_a_look(&rules, busy);
        if self.own.is_empty() && !look && !self.page {
            // Work is followed from its start, so that it is known later whether somebody waits for it.
            let works = busy.is_some_and(|b| b * f64::from(headroom_win::processors()) >= 0.25);
            let due = self.time() - self.aware_looked >= 4.0 * f64::from(self.budget.pace());
            if works && due {
                self.loads();
            } else if !works {
                self.aware.rest(self.time());
            }
            // Lets it forget how long the laptop was busy.
            self.helper.choose(&rules, 0.0, None, &[], &[]);
            return;
        }
        let loads = self.loads();
        crate::sampler::trace("- loads", begun);
        if loads.is_empty() {
            return;
        }
        if self.first.is_some() {
            self.keep_asked(&loads);
        }
        let now = self.time();
        let calm: Vec<String> = self
            .own
            .iter()
            .filter(|own| own.cause == Cause::Processor)
            .map(|own| own.app.clone())
            .collect();
        let apps: Vec<App> = loads
            .iter()
            .map(|l| App {
                name: l.app.clone(),
                processes: 1,
                memory: l.memory,
                cpu: l.processor,
            })
            .collect();
        for app in self.helper.finished(now, &apps, &calm) {
            if self.own.iter().any(|own| own.app == app && now < own.until) {
                continue;
            }
            self.end(&app, Rest::GivenBack, "It has finished its work.");
        }
        // An app that froze while it was held back is never held back again as long as that counts.
        rules.protected.extend(self.freezes.alone(self::now()));
        // Somebody waits for what these do. Holding them up would make Headroom the cause of waiting.
        let felt = self.wanted.is_some_and(|(_, felt, _)| felt);
        let surely = self.wanted_apps(true);
        let back: Vec<String> = self
            .own
            .iter()
            .filter(|own| surely.contains(&own.app))
            .map(|own| own.app.clone())
            .collect();
        for app in back {
            self.end(
                &app,
                Rest::Wanted,
                "You seem to wait for its work, so it has its full speed again.",
            );
        }
        rules.protected.extend(self.wanted_apps(felt));
        let jam = self.signs.jammed()
            && self
                .wanted
                .is_some_and(|(cause, ..)| cause == Cause::Processor)
            && self.early.is_none();
        if jam {
            self.helper.no_doubts();
        }
        // What never helped is left alone. A jam is different: the small test does not see what slowing down does then.
        let time = self::now();
        let never = self.learned.iter().filter(|l| !jam && l.hopeless(time));
        rules.protected.extend(never.map(|l| l.app.clone()));
        let held = self.open.iter().filter(|c| c.how != How::Save);
        let mut calm: Vec<String> = held.map(|c| c.app.clone()).collect();
        calm.sort();
        calm.dedup();
        let (cause, chosen) = match self.wanted {
            Some((cause, felt, _)) => {
                if cause == Cause::Memory {
                    self.clear_everything();
                    // What grew back since the last reserve is needed there. Taking it again would only cost time.
                    if self.early.is_some() && now - self.reserved < 7.0 {
                        self.gave.retain(|_, at| now - *at < GIVES_AGAIN);
                        rules.protected.extend(self.gave.keys().cloned());
                    }
                }
                let list = self
                    .helper
                    .relieve(&rules, now, (cause, felt || jam), &loads, &calm);
                (cause, list)
            }
            None => {
                let some = self.helper.choose(&rules, now, busy, &apps, &calm);
                if some.is_empty() {
                    self.foresee(&rules, now, &loads, &calm)
                } else {
                    (Cause::Processor, some)
                }
            }
        };
        // Windows favours Headroom's own window when it is in front, and then the small task says nothing.
        let early = self.early.take_if(|_| self.wanted.is_some());
        let task = matches!(cause, Cause::Processor | Cause::Heat) && early.is_none() && !jam;
        if chosen.is_empty() || (task && watched()) {
            // The other app may be the one that grows, so there is nothing to ask. It looks again with the next reading.
            self.early = early;
            return;
        }
        let mut may = Vec::new();
        for app in chosen {
            match self.may(&app) {
                Ok(Ok(_)) => may.push((app, 0)),
                Ok(Err(refusal)) => self.helper.rest(&app, Rest::Refused(refusal), now),
                Err(_) => self
                    .helper
                    .rest(&app, Rest::Refused(Refusal::NotKnown), now),
            }
        }
        if may.is_empty() {
            return;
        }
        self.wanted = None;
        if let Some(why) = early {
            self.act_ahead(cause, may, &why);
            return;
        }
        if jam {
            // In a long test a browser opened in 1.6 seconds with this and in 4.5 without, while the small test saw no
            // difference in every third case.
            self.go_first(cause, may, "The processor was overloaded: as much work as it can do stood in line behind it. So the busiest apps in the background were slowed down at once. That was not tested first, because every second counts then.");
            return;
        }
        let mut advice = Advice::default();
        if cause != Cause::Memory {
            let names: Vec<String> = may.iter().map(|(app, _)| app.clone()).collect();
            advice = self.advice(&loads, &names);
            if advice.chance < WORTH {
                let text = format!(
                    "The laptop was under pressure, but slowing apps down would hardly help here: {}.",
                    chance_text(advice.chance)
                );
                let mut event = Self::event(What::Left, cause, &may, text);
                event.expected = Some((advice.gain.exp(), advice.chance));
                self.write_down(event);
                for load in loads.iter().filter(|l| names.contains(&l.app)) {
                    self.helper.doubt(load, now);
                }
                return;
            }
            let group = with_equals(&advice.apps, &names, &loads, cause);
            may.retain(|(app, _)| group.contains(app));
        }
        match cause {
            Cause::Memory => self.make_room(may),
            // Only the Windows drive can be timed, because Headroom has a file there.
            Cause::Drive if !self.signs.main_drive => self.go_first(cause, may, "It kept a drive busy, so it was slowed down there. The effect was not measured."),
            // The test starts small programs, and that is no time for tests.
            _ if !self.live.is_empty() => self.go_first(cause, may, "An app uses the microphone or the camera. So the busy ones are slowed down at once, without a test before. The effect was not measured."),
            _ => {
                self.trying = Some(Try {
                    cause,
                    advice,
                    apps: may,
                    before: None,
                    time: time_work(cause, Duration::ZERO),
                });
            }
        }
    }

    /// The rules see no trouble yet. If the model is sure for some seconds that waiting could be spared, it says so.
    fn foresee(
        &mut self,
        rules: &Rules,
        now: f64,
        loads: &[Load],
        calm: &[String],
    ) -> (Cause, Vec<String>) {
        let drive = self.signs.drive.is_some_and(|(_, waiting)| waiting >= 1.0);
        let cause = if drive {
            Cause::Drive
        } else {
            Cause::Processor
        };
        let apps = self.helper.relieve(rules, now, (cause, false), loads, calm);
        if self.model.is_none() || self.advice(loads, &apps).chance < SURE {
            self.sure_since = None;
            return (cause, Vec::new());
        }
        let since = *self.sure_since.get_or_insert(now);
        if now - since < 4.0 {
            return (cause, Vec::new());
        }
        self.sure_since = None;
        (cause, apps)
    }

    /// Calms these apps and keeps them in the list of own changes. Gives the ones that are calm now.
    fn calm_all(&mut self, apps: &[(String, i64)], cause: Cause, note: &str) -> Vec<(String, i64)> {
        // The last door. Whatever wanted this, the person said no to it in Settings.
        if self.rules.skip.contains(&cause) {
            return Vec::new();
        }
        let now = self.time();
        self.helper.tried(now);
        let mut done = Vec::new();
        for (app, _) in apps {
            let answer = self.calm(app);
            if let Err(error) = &answer {
                crate::sampler::trace(&format!("- could not calm {app}: {error}"), Instant::now());
            }
            let why = match answer {
                Ok(Ok(1..)) => {
                    let change = self.open.iter().rev().find(|c| c.app == *app);
                    if let Some(batch) = change.map(|c| c.batch) {
                        self.own.push(Own {
                            at: now,
                            app: app.clone(),
                            batch,
                            cause,
                            until: 0.0,
                        });
                        self.note(batch, note);
                        done.push((app.clone(), batch));
                    }
                    continue;
                }
                Ok(Err(refusal)) => refusal,
                // Calm already, or not possible.
                Ok(Ok(0)) | Err(_) => Refusal::NotKnown,
            };
            self.helper.rest(app, Rest::Refused(why), now);
        }
        done
    }

    fn grows(&self, app: &str) -> bool {
        // One that Headroom has just opened itself only gets to its usual size.
        if self.ready.waiting().iter().any(|a| a == app) {
            return false;
        }
        let loads = self.loaded.as_ref().map_or(&[][..], |(_, loads)| loads);
        loads.iter().any(|l| l.app == app && l.grows >= GROWS)
    }

    /// Takes back what resting apps hold. One that grows is using its memory and would only ask for it again.
    fn trim_resting(&self, done: &[(String, i64)]) {
        for change in &self.open {
            if done.iter().any(|d| d.1 == change.batch) && !self.grows(&change.app) {
                headroom_win::trim(change.pid, change.started);
            }
        }
    }

    /// Memory is short: apps that nobody used for a while give theirs back, and Windows takes theirs first.
    fn make_room(&mut self, apps: Vec<(String, i64)>) {
        let before = headroom_win::free_memory();
        let done = self.calm_all(&apps, Cause::Memory, "Memory was full.");
        self.trim_resting(&done);
        let more = before
            .zip(headroom_win::free_memory())
            .map_or(0, |(old, new)| new.saturating_sub(old));
        if done.is_empty() {
            return;
        }
        let (growing, resting): (Vec<_>, Vec<_>) = done.into_iter().partition(|d| self.grows(&d.0));
        if !growing.is_empty() {
            let text = "Memory was full and this app took more and more. So Windows now takes its memory first, and not that of the app you use.";
            for (_, batch) in &growing {
                self.note(*batch, text);
            }
            self.write_down(Self::event(
                What::Acted,
                Cause::Memory,
                &growing,
                text.into(),
            ));
        }
        let done = resting;
        if done.is_empty() {
            return;
        }
        let text = format!(
            "Memory was full, and you had not used it for a while. Together {} came free at once. How long that lasts depends on your apps.",
            size_text(more)
        );
        // Nothing came free, so there is no reason to keep it.
        if more < 20 << 20 {
            for (app, _) in &done {
                self.end(
                    app,
                    Rest::GivenBack,
                    "Almost no memory came free, so it was taken back.",
                );
            }
            return;
        }
        for (_, batch) in &done {
            self.note(*batch, &text);
        }
        self.kept = None;
        self.diary.gains.add(Gain::Freed, more as f64);
        self.write_down(Self::event(What::Acted, Cause::Memory, &done, text));
        // Less than this is not worth a word.
        if more >= 100 << 20 {
            let text = "Memory was full. Apps you are not using gave some back.";
            self.stepped_in(&done, text);
        }
    }

    /// There is nothing to time, or no time for it, so this only says what it did.
    fn go_first(&mut self, cause: Cause, apps: Vec<(String, i64)>, text: &str) {
        let done = self.calm_all(&apps, cause, text);
        if !done.is_empty() {
            self.kept = None;
            self.write_down(Self::event(What::Acted, cause, &done, text.into()));
        }
    }

    fn stepped_in(&mut self, apps: &[(String, i64)], text: &str) {
        let now = self.time();
        for (app, _) in apps {
            let times = self.often.entry(app.clone()).or_default();
            times.retain(|t| now - t < OFTEN_WITHIN);
            times.push(now);
            if times.len() >= OFTEN
                && let Some(own) = self.own.iter_mut().find(|own| own.app == *app)
            {
                own.until = own.until.max(now + OFTEN_WITHIN);
            }
        }
        let names: Vec<String> = apps.iter().map(|(app, _)| plain(app)).collect();
        self.kicked = Some(format!("{text} Slowed down: {}.", names.join(", ")));
    }

    /// Undoes something Headroom did by itself, and writes down why.
    fn end(&mut self, app: &str, why: Rest, note: &str) {
        let Some(at) = self.own.iter().position(|own| own.app == app) else {
            return;
        };
        let batch = self.own.remove(at).batch;
        let earlier = self.store.as_ref().ok().and_then(|s| s.notes().ok());
        let earlier = earlier.and_then(|mut all| all.remove(&batch));
        let note = format!("{} {note}", earlier.unwrap_or_default());
        self.note(batch, note.trim());
        let now = self.time();
        self.helper.rest(app, why, now);
        self.undo_where(|c| c.batch == batch);
        // Paused as well, because it filled the memory. Then that is over too.
        if self.paused(app) && !self.asked.iter().any(|a| a.app == app) {
            self.undo_where(|c| c.app == app && c.how == How::Pause);
        }
    }

    /// Goes on with the change that is being tried, when its measurement is ready.
    fn go_on(&mut self) {
        let Some(mut trying) = self.trying.take() else {
            return;
        };
        let time = match trying.time.try_recv() {
            Ok(time) => time,
            Err(TryRecvError::Empty) => {
                self.trying = Some(trying);
                return;
            }
            Err(TryRecvError::Disconnected) => f64::NAN,
        };
        let now = self.time();
        self.helper.tried(now);
        let drive = trying.cause == Cause::Drive;
        let fair = time.is_finite() && (drive || !watched());
        let Some(before) = trying.before else {
            if !fair {
                return;
            }
            trying.apps = self.calm_all(&trying.apps, trying.cause, "Being tested.");
            if trying.apps.is_empty() {
                return;
            }
            trying.before = Some(time);
            trying.time = time_work(trying.cause, Duration::from_millis(500));
            self.trying = Some(trying);
            return;
        };
        // Those that ended in the meantime have their reason written down already.
        let own = |batch: i64| self.own.iter().any(|own| own.batch == batch);
        trying.apps.retain(|(_, batch)| own(*batch));
        if trying.apps.is_empty() {
            return;
        }
        if !fair {
            for (app, batch) in &trying.apps {
                self.note(*batch, "");
                self.end(
                    app,
                    Rest::GivenBack,
                    "The test was disturbed, so it was undone.",
                );
            }
            return;
        }
        let verdict = judge(before, time);
        let times = if drive {
            format!(
                "A small read from the drive took {before:.1} ms before and {time:.1} ms after."
            )
        } else {
            format!("Opening a small program took {before:.0} ms before and {time:.0} ms after.")
        };
        let helped = verdict == Verdict::Helped;
        // With several apps nobody knows which one made no difference, so only success teaches something.
        let alone = trying.apps.len() == 1;
        let measured = (before / time.max(0.001)).ln();
        let expected = trying.advice.gain;
        let what = if helped { What::Eased } else { What::Undone };
        let mut event = Self::event(what, trying.cause, &trying.apps, times.clone());
        event.times = Some((before, time));
        if self.model.is_some() {
            event.expected = Some((expected.exp(), trying.advice.chance));
        }
        self.write_down(event);
        for (app, batch) in &trying.apps {
            self.note(*batch, &times);
            if helped || alone {
                self.learn(app, helped, expected, measured);
            }
            let why = match verdict {
                Verdict::Helped => continue,
                Verdict::NoHelp => "That is no real difference, so it was undone.",
                Verdict::Worse => "That is worse, so it was undone.",
            };
            self.end(app, Rest::Judged(verdict), why);
        }
        self.kept = helped.then_some((before, time));
        if helped {
            let what = match trying.cause {
                Cause::Drive => "The drive was behind.",
                Cause::Heat => "Heat slowed the laptop down.",
                Cause::Memory | Cause::Processor => "The processor was overloaded.",
            };
            let faster = before / time.max(0.01);
            let text = format!("{what} A test now runs {faster:.1} times as fast.");
            self.stepped_in(&trying.apps, &text);
        }
    }

    /// Something is under pressure and nothing has helped yet, so it is worth looking more often.
    pub fn alert(&self) -> bool {
        // When what can be done is done, hurrying helps nobody.
        self.own.is_empty() && (self.wanted.is_some() || self.lookout.new_trouble(self.time()))
    }

    pub fn smooth(&self) -> Smooth {
        let now = self.time();
        let hitches: Vec<_> = self.lookout.hitches(now).collect();
        Smooth {
            hitches: hitches.len(),
            app_itself: hitches.iter().filter(|h| h.cause.is_none()).count(),
            eased: self.eased.iter().filter(|t| now - **t < DAY).count(),
            answer: self.signs.answer,
            trouble: self.lookout.present(now),
            stage: self.stage(),
            stuck: self.stuck.as_ref().map(|one| one.app.clone()),
            // Drawn only while the page is open.
            ahead: if self.page {
                self.foresight.views()
            } else {
                Vec::new()
            },
            proof: self.proof,
            risk: self.risk.now,
            ready: self.ready.waiting(),
            expects: if self.rules.ready {
                let moment = self.moment_now();
                let list = self.ready.expects(&moment);
                let told = |g: Guess| (g.app.clone(), g.chance, ready::reason(&g, moment.hour));
                list.into_iter().take(3).map(told).collect()
            } else {
                Vec::new()
            },
            guessed: self.ready.habits.record(habit_clock().0),
            spared: self.ready.habits.spared,
            risks: self.risk.picture(),
            warned: self.risk.warned,
            leading: self.those(How::First).pop(),
            paused: self.those(How::Pause),
            made: self.made,
            omens: if self.page {
                self.omens.all(self::now())
            } else {
                Vec::new()
            },
        }
    }

    /// The apps this was done to, each once.
    fn those(&self, how: How) -> Vec<String> {
        let some = self.open.iter().filter(|c| c.how == how);
        let mut list: Vec<String> = some.map(|c| c.app.clone()).collect();
        list.sort();
        list.dedup();
        list
    }

    /// Notices what people notice: the charger, the network, the speaker, drives and screens.
    pub fn look_around(&mut self) {
        let now = self.time();
        let every = AROUND * f64::from(self.budget.pace());
        if now - self.just_looked >= every && !(self.just_looked > 0.0 && self.away()) {
            self.just_looked = now;
            self.just.look(now, headroom_win::state());
        }
    }

    pub fn last(&self, open: bool) -> Option<crate::just::Last> {
        let (time, now) = (self.time(), self::now());
        open.then(|| crate::just::Last {
            lines: { self.just.lines(time).into_iter() }
                .map(|l| (now.saturating_sub((time - l.at) as u64), l))
                .collect(),
            pushy: self.just.pushy(),
        })
    }

    /// Looks whether the work is over that the person waits for.
    pub fn follow(&mut self) {
        let now = self.time();
        let Some((waiting, _)) = &mut self.waiting else {
            return;
        };
        if now - self.waiting_looked < 3.0 {
            return;
        }
        self.waiting_looked = now;
        let text = headroom_win::everything().and_then(|seen| waiting.look(now, &seen));
        if let Some(text) = &text {
            crate::sampler::trace(&format!("- told: {text}"), Instant::now());
            (self.done, self.waiting) = (Some(text.clone()), None);
        }
    }

    pub fn waits_for(&self) -> Option<String> {
        self.waiting
            .as_ref()
            .map(|(waiting, _)| waiting.app.clone())
    }

    pub fn done(&mut self) -> Option<String> {
        self.done.take()
    }

    /// Which app fills the memory, for one message in an emergency.
    pub fn alarmed(&mut self) -> Option<String> {
        self.alarmed.take()
    }

    pub fn kicked(&mut self) -> Option<String> {
        self.kicked.take()
    }

    /// What was learned, if it changed since the last time.
    pub fn learned(&mut self) -> Option<Vec<Learned>> {
        std::mem::take(&mut self.learned_stale).then(|| self.learned.clone())
    }

    /// Writes down what Windows said about trouble, because Windows itself forgets it after some weeks.
    pub fn remember(&mut self, list: &[Record], just_now: bool) {
        if list.is_empty() {
            return;
        }
        if let Ok(store) = &mut self.store {
            // Read again from Windows at the next start if it fails.
            let _ = store.add_troubles(list);
        }
        self.troubles_stale = true;
        self.judge_the_end(list);
        if just_now {
            for one in list.iter().filter(|r| r.what == Trouble::Crash) {
                crate::letters::note(&headroom_core::letter::Thing {
                    app: Some(one.name.clone()),
                    ..crate::letters::thing("app-crashed")
                });
            }
        }
        if list.iter().any(|r| r.what == Trouble::Asleep) {
            self.stood = None;
        }
        if just_now && list.iter().any(|r| r.what == Trouble::Names) && self.rules.on {
            self.forget_addresses();
        }
        if just_now {
            self.danger = list.iter().map(|r| r.what).find(|w| w.is_danger());
        }
    }

    /// An old address of a site can be the reason that nobody answers. Windows asks again after this. It costs nothing.
    fn forget_addresses(&mut self) {
        if headroom_win::forget_addresses() {
            self.write_down(Event {
                at: self::now(),
                what: What::Acted,
                cause: None,
                apps: String::new(),
                times: None,
                expected: None,
                text: "Nobody answered when Windows looked for a site, so Headroom emptied the list of remembered addresses.".into(),
            });
        }
    }

    pub fn troubles(&mut self) -> Option<Vec<Record>> {
        let since = now().saturating_sub(TROUBLES_SHOWN);
        std::mem::take(&mut self.troubles_stale)
            .then(|| self.store.as_ref().ok()?.troubles(since).ok())
            .flatten()
    }

    pub fn danger(&mut self) -> Option<Trouble> {
        self.danger.take()
    }

    /// One line about what Headroom does by itself. Empty when that is off.
    pub fn helping(&self) -> String {
        if !self.rules.on {
            return String::new();
        }
        if self.store.is_err() {
            return "It cannot help now, because its list of changes does not open. It tries again by itself.".into();
        }
        if self.exam {
            return "Automatic help stands still, because exam or anti-cheat software is running."
                .into();
        }
        let names = |list: Vec<&str>| {
            let list: Vec<String> = list.into_iter().map(plain).collect();
            list.join(" and ")
        };
        if let Some(trying) = &self.trying {
            return format!(
                "Testing whether slowing {} down makes a difference.",
                names(trying.apps.iter().map(|(app, _)| app.as_str()).collect())
            );
        }
        if let Some((first, _)) = &self.first {
            return format!(
                "{} has full speed. Busy apps in the background are slowed down.",
                plain(first)
            );
        }
        match self.own.as_slice() {
            [] if !self.live.is_empty() => format!(
                "{} uses the microphone or the camera, so it gets all the power it needs.",
                names(self.live.iter().map(String::as_str).collect())
            ),
            [] => "Watching. Nothing needs help right now.".into(),
            [..] if self.own.len() <= 2 => format!(
                "Slowed {} down, because of {}.",
                names(self.own.iter().map(|own| own.app.as_str()).collect()),
                self.own[0].cause.words()
            ),
            more => format!(
                "Slowed {} apps in the background down, because of {}.",
                more.len(),
                more[0].cause.words()
            ),
        }
    }

    /// Who plays sound, at most a second old. Asking costs 7 ms, and several apps are often looked at together.
    fn sound(&self) -> Option<Vec<u32>> {
        let mut heard = self.heard.borrow_mut();
        let now = self.time();
        if heard.as_ref().is_none_or(|(at, _)| now - at >= 1.0) {
            *heard = Some((now, headroom_win::sound()));
        }
        heard.as_ref().and_then(|(_, list)| list.clone())
    }

    /// Asks the guard rules about an app. Gives its parts if it may be touched.
    fn may(&self, app: &str) -> io::Result<Result<Vec<Part>, Refusal>> {
        let parts = headroom_win::parts(app)?;
        let moment = Moment {
            running: headroom_win::running()?,
            front: headroom_win::front(),
            sound: self.sound(),
            protected: self.rules.protected.clone(),
        };
        Ok(check(&parts, &moment).map(|()| parts))
    }

    fn calm(&mut self, app: &str) -> io::Result<Result<usize, Refusal>> {
        self.make(app, How::Calm)
    }

    fn make(&mut self, app: &str, how: How) -> io::Result<Result<usize, Refusal>> {
        let parts = if how == How::First {
            // It is in front and may play sound, and both are no reason against going first. The rest of the rules stays.
            let parts = headroom_win::parts(app)?;
            let moment = Moment {
                running: headroom_win::running()?,
                front: None,
                sound: Some(Vec::new()),
                protected: self.rules.protected.clone(),
            };
            check(&parts, &moment).map(|()| parts)
        } else {
            self.may(app)?
        };
        let how = match &parts {
            Ok(parts) if how == How::Calm => {
                let with = headroom_win::windowed();
                let window = { parts.iter() }.any(|p| with.iter().any(|(pid, _)| *pid == p.pid));
                if window { How::Ease } else { how }
            }
            _ => how,
        };
        let store = match &mut self.store {
            Ok(store) => store,
            Err(error) => {
                return Err(io::Error::other(format!(
                    "The list of changes cannot be written: {error}"
                )));
            }
        };
        let parts = match parts {
            Ok(parts) => parts,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // Before the change, so there is no moment without someone to undo it.
        self.watcher = Some(match self.watcher.take() {
            Some(watcher) => watcher,
            None => watch()?,
        });
        let count = change(store, &Windows, &parts, now(), how);
        self.stale = true;
        self.look();
        count.map(Ok)
    }

    /// Looks after the changes that are active: ends them when the app is used again, and when it must stand down.
    pub fn step(&mut self) {
        if !self.open.is_empty() {
            // Another start of Headroom with --restore may have undone them.
            self.look();
            self.look_at_paused();
            let front = headroom_win::front();
            let exam = headroom_win::running().is_ok_and(|all| standing_down(&all));
            // Low priority can make sound stutter, so an app that starts to play is let go.
            let sound = self.sound().unwrap_or_default();
            let others = self.open.iter().filter(|c| c.how != How::First);
            let heard = others.filter(|c| sound.contains(&c.pid));
            let heard: Vec<String> = heard.map(|c| c.app.clone()).collect();
            // What does not work now is tried again at the next look.
            free_children(&Windows, &self.open.iter().collect::<Vec<_>>());
            let over = |c: &Change| {
                let first = c.how == How::First;
                exam || heard.contains(&c.app)
                    || (front.as_deref() == Some(&c.app)) != first
                    || matches!(Windows.speed(c.pid, c.started), Ok(None))
            };
            if self.open.iter().any(over) {
                self.undo_where(over);
            }
            self.asked
                .retain(|a| self.open.iter().any(|c| c.batch == a.batch));
            let ended = |batch: &i64| !self.open.iter().any(|c| c.batch == *batch);
            let ended: Vec<String> = self
                .own
                .iter()
                .filter(|own| ended(&own.batch))
                .map(|own| own.app.clone())
                .collect();
            for app in ended {
                if front.as_deref() == Some(&app) {
                    self.end(&app, Rest::Used, "You opened it again.");
                } else if heard.contains(&app) {
                    self.end(&app, Rest::GivenBack, "It started to use sound.");
                } else {
                    self.end(&app, Rest::GivenBack, "");
                }
            }
        }
        self.go_on();
        if self.closing
            && self.open.is_empty()
            && let Some(mut watcher) = self.watcher.take()
        {
            // It only waits, so ending it can break nothing. It fails only if it has ended.
            let _ = watcher.kill();
            let _ = watcher.wait();
        }
    }

    /// How soon the next glance at the processor is due. Only while somebody uses the laptop.
    pub fn next_glance(&self) -> Option<Duration> {
        let wait = if self.own.is_empty() {
            GLANCED_IN_VAIN
        } else {
            GLANCED
        };
        let caught = self.spike.is_some_and(|(at, _)| self.time() - at < wait);
        let off = !self.rules.on || !self.rules.ahead || self.exam;
        if off || caught || self.budget.pace() > 1 || headroom_win::idle_seconds() >= 60 {
            return None;
        }
        let plugged = self.charge.is_none_or(|(_, plugged)| plugged);
        let every = if plugged { GLANCES.0 } else { GLANCES.1 };
        let since = self.glance.map_or(every, |(at, ..)| self.time() - at);
        Some(Duration::from_secs_f64((every - since).clamp(0.05, every)))
    }

    /// A glance at nothing but how busy the processor is. True if it was full twice in a row, so that a real look has to
    /// come now and not in some seconds.
    pub fn glance(&mut self) -> bool {
        if self
            .next_glance()
            .is_none_or(|due| due.as_secs_f64() > 0.06)
        {
            return false;
        }
        let now = self.time();
        let Some(times) = headroom_win::cpu_times() else {
            return false;
        };
        let old = self.glance.replace((now, times, 0));
        // Too long ago to say something about this moment.
        let Some((_, before, full)) = old.filter(|(at, ..)| now - at < 2.5) else {
            return false;
        };
        let Some(busy) = headroom_core::busy(before, times).filter(|b| *b >= 0.95) else {
            return false;
        };
        self.glance = Some((now, times, full + 1));
        if full == 0 {
            // Which app it is can only be told from two looks. This is the first.
            self.loads();
            return false;
        }
        self.spike = Some((now, busy));
        self.glance = None;
        true
    }

    /// How soon the next look must come while something is changed. Apps that come to the front do not wait for it.
    pub fn soon(&self) -> Option<Duration> {
        if self.trying.is_some() || self.slow_said.is_some() {
            Some(Duration::from_secs(1))
        } else {
            // This look costs the most of all, so it obeys the limit for its own work too.
            let paused = self.open.iter().any(|c| c.how == How::Pause);
            // Without the charger looking costs what should be saved, and nothing is slow by this.
            let saves = self.open.iter().all(|c| c.how == How::Save);
            let seconds = match (paused, saves) {
                (true, _) => 1,
                (_, true) => 10,
                _ => 3,
            } * u64::from(self.budget.pace());
            (!self.open.is_empty()).then_some(Duration::from_secs(seconds))
        }
    }

    /// An app that the person opens gets its full speed back at once.
    /// `age` is how many seconds ago it was started.
    pub fn came_forward(&mut self, front: &headroom_win::Front) {
        let (app, age) = (front.app.as_str(), front.age);
        let now = self.time();
        self.just.front(now, app, front.part, front.came);
        if Some(app) != headroom_win::own_name().as_deref() {
            if front.age.is_some_and(|age| age < OPENED) {
                self.learn_habit(app);
            }
            // Right after signing in everything is slow, and apps open by themselves.
            let age = age.filter(|_| !self.signed_in || now > SIGN_IN);
            // One that Headroom opened did not take that long to open. It waited.
            let age = age.filter(|_| !self.ready.waiting().iter().any(|a| a == app));
            self.diary
                .came_forward(app, age, self::now(), headroom_win::local_hour());
            let moment = self.moment_now();
            let was = self.ready.waiting().iter().any(|a| a == app);
            if self.ready.came(app, &moment) {
                headroom_win::make_small(app);
            } else if was && let Some(seconds) = self.diary.usual(app) {
                self.ready.habits.spared(seconds);
                self.diary.gains.add(Gain::Spared, seconds);
            }
            // Its first window soon after its start: the person has just opened it.
            if let Some(age) = age.filter(|age| *age < 30.0) {
                self.risk.opened(now - age);
                self.just_opened(app, now);
            }
        }
        self.used.insert(app.into(), now);
        self.aware.front(app, now, self::now());
        // The person opened it, so a click that paused it is over.
        self.by_hand.retain(|a| a != app);
        // Alt and Tab, the taskbar and the Start menu belong to these. The next click may open any app.
        if ["explorer", "startmenuexperiencehost", "searchhost"].contains(&app) {
            let asleep = self.open.iter().filter(|c| c.how == How::Pause);
            let asleep: Vec<String> = asleep.map(|c| c.app.clone()).collect();
            for app in asleep {
                self.wake(&app, PAUSE_AFTER);
            }
        }
        if { self.open.iter() }.any(|c| (c.app == app) != (c.how == How::First)) {
            self.undo_where(|c| (c.app == app) != (c.how == How::First));
            self.step();
        }
    }

    /// The person opened an app. Minutes after signing in count most of all, because that is when habits show.
    fn learn_habit(&mut self, app: &str) {
        if !self.ready.waiting().iter().any(|a| a == app) {
            let arriving = self.arriving();
            let (now, hour) = habit_clock();
            self.ready.habits.opened(app, now, hour, arriving);
        }
        // The slow look finds it too, but an app that is closed again within a minute would never be known.
        if !self.ready.knows(app) && self.placing.is_none() {
            self.placing = Some((self.time() + PLACE_AFTER, None));
        }
    }

    fn look_for_places(&mut self) {
        let now = self.time();
        let found = match &self.placing {
            Some((at, None)) if now >= *at => {
                let (tell, look) = channel();
                std::thread::spawn(move || {
                    let seen = headroom_win::everything().unwrap_or_default();
                    let _ = tell.send(places(&headroom_win::open_now(&seen), &seen));
                });
                self.placing = Some((now, Some(look)));
                return;
            }
            Some((_, Some(look))) => match look.try_recv() {
                Ok(list) => list,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Vec::new(),
            },
            _ => return,
        };
        self.ready.know(found);
        self.placing = None;
    }

    /// If trouble usually follows this app, room is made now and not when it is felt.
    fn just_opened(&mut self, app: &str, now: f64) {
        self.leads = self.leads.max(now + OPENS);
        let omen = self.omens.expects(app, self::now());
        self.omens.opened(app, now, self::now());
        let free = self.wanted.is_none() && self.trying.is_none() && self.warned.is_none();
        let may = self.rules.on && self.rules.ahead && !self.exam && !self.proof.useless();
        if let Some(omen) = omen.filter(|_| free && may && self.own.is_empty()) {
            self.wanted = Some((omen.cause, false, now + 6.0));
            self.early = Some(format!(
                "After {} opens, {} usually follows on this laptop.",
                plain(app),
                omen.cause.words()
            ));
        }
    }

    pub fn said(&mut self) -> Option<String> {
        self.said.take()
    }

    pub fn has_news(&self) -> bool {
        self.stale || self.said.is_some()
    }

    /// The history, if it changed since the last time.
    pub fn news(&mut self) -> Option<Vec<Entry>> {
        if !std::mem::take(&mut self.stale) {
            return None;
        }
        let store = self.store.as_ref().ok()?;
        let mut notes = store.notes().unwrap_or_default();
        let mut list = entries(&store.recent().ok()?);
        for entry in &mut list {
            if let Some(note) = notes.remove(&entry.batch) {
                (entry.auto, entry.note) = (true, note);
            }
        }
        Some(list)
    }
}

/// "3 of 10 such tries help"
fn chance_text(chance: f64) -> String {
    match (chance * 10.0).round() as u32 {
        0 => "fewer than 1 of 10 such tries help".into(),
        tens => format!("about {tens} of 10 such tries help"),
    }
}

/// A second, tiny Headroom that waits for this one to end and then puts everything back.
fn watch() -> io::Result<Child> {
    let (pid, started) =
        headroom_win::myself().ok_or_else(|| io::Error::other("Windows gave no answer"))?;
    use std::os::windows::process::CommandExt;
    // If the program that started Headroom takes everything down with it, the watcher must stay to put things back.
    const BREAKAWAY: u32 = 0x0100_0000;
    let start = |flags| {
        std::process::Command::new(std::env::current_exe()?)
            .args(["--watch", &pid.to_string(), &started.to_string()])
            .creation_flags(flags)
            .spawn()
    };
    // Not everywhere is that allowed.
    start(BREAKAWAY).or_else(|_| start(0))
}

/// Headroom was started by its helper, because it had crashed.
pub const AGAIN: &str = "--again";
/// One that crashes sooner than this after its start would crash again.
const LIVED: u64 = 120;

/// For the watcher: Headroom crashed, so it is started again, without a window. Windows may have run out of memory, so
/// this waits for some first, up to ten minutes.
pub fn come_back(started: u64) {
    // Windows counts in steps of a ten millionth of a second.
    let lived = headroom_win::now_in_windows_time().saturating_sub(started) / 10_000_000;
    if lived < LIVED {
        return;
    }
    // Asked now, because it may be better in a moment.
    let short = headroom_win::promised()
        .is_some_and(|(given, most)| promise::left(given, most) != Left::Enough);
    for _ in 0..200 {
        std::thread::sleep(Duration::from_secs(3));
        let room = headroom_win::promised();
        if room.is_none_or(|(given, most)| promise::left(given, most) != Left::AlmostNothing) {
            break;
        }
    }
    if let Some(Ok((store, _))) = journal_file().ok().map(|file| Store::open(&file)) {
        let text = if short {
            "Headroom ended by itself, probably because Windows had no memory left to give. All its changes were undone, and it started again."
        } else {
            "Headroom ended by itself. That is a mistake in Headroom. All its changes were undone, and it started again."
        };
        // Only this line would be missing.
        let _ = store.add_event(&Event {
            at: now(),
            what: What::Found,
            cause: None,
            apps: "headroom".into(),
            times: None,
            expected: None,
            text: text.into(),
        });
    }
    // Nobody is there who could be told if this fails.
    let _ =
        std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(AGAIN).spawn());
}

/// Undoes everything. For the watcher and for `--restore`. False if something could not be undone.
pub fn restore() -> bool {
    let Ok(file) = journal_file() else {
        return false;
    };
    if !file.exists() {
        return true;
    }
    (0..5).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        Store::open(&file)
            .and_then(|(mut store, _)| undo(&mut store, &Windows, now(), |_| true))
            .is_ok_and(|left| left == 0)
    })
}

/// "5 minutes ago"
pub fn ago(then: u64, now: u64) -> String {
    let (count, unit) = match now.saturating_sub(then) {
        ..60 => return "just now".into(),
        s @ ..3600 => (s / 60, "minute"),
        s @ ..86_400 => (s / 3600, "hour"),
        s => (s / 86_400, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

pub fn what(entry: &Entry) -> String {
    let by = if entry.auto { " by itself" } else { "" };
    let done = match entry.how {
        How::Calm => "Slowed down",
        How::Ease => "Slowed down a little",
        How::Pause => "Paused",
        How::First => "Given full speed",
        How::Save => "Set to save power",
    };
    format!("{done}{by}, {}", parts_text(entry.parts))
}

pub fn state_word(state: State) -> &'static str {
    match state {
        State::Planned | State::Active => "In effect",
        State::Undone => "Undone",
        State::Kept => "Partly undone",
        State::Closed => "App closed",
        State::Failed => "Did not work",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_naturally() {
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(100, 160), "1 minute ago");
        assert_eq!(ago(0, 7300), "2 hours ago");
        assert_eq!(ago(0, 3 * 86_400), "3 days ago");
        assert_eq!(ago(500, 100), "just now", "the clock went back");
    }

    #[test]
    fn windows_itself_is_refused_with_a_reason() {
        let mut keeper = Keeper::new();
        keeper.obey(Order::Calm("explorer".into()));
        let said = keeper.said().expect("answers");
        assert!(
            said.starts_with("Headroom left File Explorer and the taskbar alone"),
            "{said}"
        );
        assert!(keeper.watcher.is_none(), "nothing to watch");
        keeper.obey(Order::Calm("no-such-app".into()));
        assert!(keeper.said().expect("answers").contains("not running"));
        assert!(keeper.open.is_empty());
    }
}
