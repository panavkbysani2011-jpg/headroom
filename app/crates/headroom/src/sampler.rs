//! Takes the readings on its own thread, so a slow answer from Windows never freezes the window.

use crate::keeper::{self, Keeper, Order, Smooth, WhatIf};
use headroom_core::{
    CpuTimes, Memory, Process,
    auto::Learned,
    changes::Entry,
    records::{Record, Trouble},
};
use headroom_win::{DepthReader, Sensors, Snapshot};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// What the window needs right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    /// False while the window is hidden. Then only memory and processor are read, which costs almost nothing.
    pub open: bool,
    pub graphics: bool,
    /// A page that shows what lies below the surface is open.
    pub depth: bool,
    /// The page of the watchdog is open, so the model is asked about every app.
    pub watchdog: bool,
    pub seconds: u32,
}

/// What the window can send to the thread.
pub enum Ask {
    Wish(Wish),
    Order(Order),
    /// This app has just come to the front.
    Front(headroom_win::Front),
    /// What Windows wrote down about trouble. True: just now, and not read from its log.
    Troubles(Vec<Record>, bool),
    /// Headroom ends. Said in words, because a helper that still waits holds a sender for a while.
    End,
}

#[derive(Default)]
pub struct Readings {
    /// Seconds since Headroom started.
    pub time: f64,
    pub seconds: f64,
    pub memory: Option<Memory>,
    pub processor: Option<f64>,
    pub snapshot: Option<Snapshot>,
    /// Free and total bytes of the Windows drive, read every ten minutes even while hidden.
    pub space: Option<(u64, u64)>,
    pub processes: Option<Result<Vec<Process>, String>>,
    /// The history of changes, when there is news.
    pub changes: Option<Vec<Entry>>,
    /// A sentence for the person.
    pub said: Option<String>,
    /// What Headroom does by itself. Empty when that is off.
    pub helping: String,
    pub smooth: Smooth,
    /// Help has just made a difference. For one quiet message.
    pub kicked: Option<String>,
    /// Memory is almost full, and this app does it.
    pub alarm: Option<String>,
    /// The answer to "it is slow right now".
    pub answer: Option<String>,
    /// The app everything else waits for.
    pub first: Option<String>,
    /// The app whose end the person waits for, and the sentence when it has come.
    pub waits: Option<String>,
    pub done: Option<String>,
    /// What was learned about apps, when there is news.
    pub learned: Option<Vec<Learned>>,
    /// What the watchdog remembers, when there is news.
    pub story: Option<keeper::Memory>,
    /// What the apps did today and in the last seven days, if there is news.
    pub did: Option<[Vec<headroom_core::today::Did>; 2]>,
    /// Who uses the power, if there is news.
    pub energy: Option<headroom_core::energy::Told>,
    /// Apps that save power without the charger, and the watts with and without it.
    pub saves: (Vec<String>, Option<(f64, f64)>),
    pub what_if: Option<Vec<WhatIf>>,
    /// The last minutes in words, while the page that shows them is open.
    pub last: Option<crate::just::Last>,
    /// Crashes and other troubles of the last months, when there is news.
    pub troubles: Option<Vec<Record>>,
    /// Files are in danger, by something that has just happened.
    pub danger: Option<Trouble>,
}

/// Both readers count from here, so their readings fit into one graph.
fn begun() -> Instant {
    static BEGUN: OnceLock<Instant> = OnceLock::new();
    *BEGUN.get_or_init(Instant::now)
}

/// When, how full the memory was, and how busy the processor.
pub type Pulse = (f64, Option<f64>, Option<f64>);

/// Two cheap values a second, kept for the time in which the large look or the window is stuck. Without them the graphs
/// had a hole just when it got interesting.
static PULSES: Mutex<VecDeque<Pulse>> = Mutex::new(VecDeque::new());
/// About five minutes.
const PULSES_KEPT: usize = 300;

/// What was seen between two moments.
pub fn pulses(from: f64, to: f64) -> Vec<Pulse> {
    let Ok(all) = PULSES.lock() else {
        return Vec::new();
    };
    all.iter()
        .filter(|(at, ..)| *at > from && *at < to)
        .copied()
        .collect()
}

/// Whether the window is open, for the small reader.
static OPEN: AtomicBool = AtomicBool::new(false);

fn beat(open: &AtomicBool, stop: &AtomicBool) {
    headroom_win::first_in_line();
    let mut before = headroom_win::cpu_times();
    while !stop.load(Ordering::Relaxed) {
        // Nobody sees a graph while the window is closed.
        let wait = if open.load(Ordering::Relaxed) { 1 } else { 5 };
        std::thread::sleep(Duration::from_secs(wait));
        if wait > 1 {
            before = headroom_win::cpu_times();
            continue;
        }
        let now = headroom_win::cpu_times();
        let busy = std::mem::replace(&mut before, now)
            .zip(now)
            .and_then(|(old, new)| headroom_core::busy(old, new));
        let memory = headroom_win::memory().map(|m| m.share());
        if let Ok(mut all) = PULSES.lock() {
            all.push_back((begun().elapsed().as_secs_f64(), memory, busy));
            while all.len() > PULSES_KEPT {
                all.pop_front();
            }
        }
    }
}

const SPACE_EVERY: Duration = Duration::from_secs(600);

pub struct Sampler {
    cpu: Option<CpuTimes>,
    sensors: Option<Sensors>,
    depth: Option<DepthReader>,
    space_read: Option<Instant>,
}

impl Sampler {
    pub fn new() -> Self {
        Sampler {
            cpu: headroom_win::cpu_times(),
            sensors: None,
            depth: None,
            space_read: None,
        }
    }

    pub fn read(&mut self, wish: Wish) -> Readings {
        let cpu = headroom_win::cpu_times();
        let earlier = std::mem::replace(&mut self.cpu, cpu);
        let mut readings = Readings {
            seconds: wish.seconds.into(),
            memory: headroom_win::memory(),
            processor: earlier
                .zip(cpu)
                .and_then(|(old, new)| headroom_core::busy(old, new)),
            ..Default::default()
        };
        if self.space_read.is_none_or(|t| t.elapsed() >= SPACE_EVERY) {
            self.space_read = Some(Instant::now());
            readings.space = headroom_win::system_drive().map(|(_, free, total)| (free, total));
        }
        if wish.open {
            let sensors = self.sensors.get_or_insert_with(Sensors::new);
            let mut snapshot = sensors.read(wish.graphics);
            if !wish.depth {
                self.depth = None;
            } else if let Some(reader) = &self.depth {
                snapshot.depth = Some(reader.read());
            } else {
                self.depth = DepthReader::new();
            }
            readings.snapshot = Some(snapshot);
            readings.processes = Some(headroom_win::processes().map_err(|e| e.to_string()));
        } else {
            (self.sensors, self.depth) = (None, None);
        }
        readings.time = begun().elapsed().as_secs_f64();
        readings
    }
}

/// For developers: with HEADROOM_TRACE set to 1 every round says how long its parts took. Nothing else is written.
pub fn trace(what: &str, since: Instant) {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("HEADROOM_TRACE").is_some_and(|v| v == "1"));
    if *ON && let Ok(folder) = crate::keeper::journal_file() {
        use std::io::Write;
        let file = folder.with_file_name("trace.txt");
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(file);
        if let Ok(mut file) = file {
            // Only for looking at, so a line that is lost does not matter.
            let _ = writeln!(
                file,
                "{} {what} {:.3}",
                crate::keeper::now(),
                since.elapsed().as_secs_f64()
            );
        }
    }
}

/// Ends by itself when the sender is dropped or `send` says stop. Undoes every change before it ends.
fn run(asks: &Receiver<Ask>, wish: Wish, send: impl FnMut(Readings) -> bool) {
    let mut keeper = Keeper::new();
    read_until_told(asks, wish, send, &mut keeper);
    keeper.keep_all();
    keeper.obey(Order::UndoAll);
    keeper.step();
}

fn read_until_told(
    asks: &Receiver<Ask>,
    mut wish: Wish,
    mut send: impl FnMut(Readings) -> bool,
    keeper: &mut Keeper,
) {
    let mut sampler = Sampler::new();
    let mut next = Instant::now();
    let mut stepped = Instant::now();
    loop {
        OPEN.store(wish.open, Ordering::Relaxed);
        let mut wait = next.saturating_duration_since(Instant::now());
        if let Some(soon) = keeper.soon() {
            wait = wait.min(soon.saturating_sub(stepped.elapsed()));
        }
        if let Some(glance) = keeper.next_glance() {
            wait = wait.min(glance);
        }
        let (clock, awake) = (Instant::now(), headroom_win::awake());
        let answer = asks.recv_timeout(wait);
        headroom_win::look_at_buttons();
        if let Some(seconds) = headroom_core::live::stood_still(
            wait.as_secs_f64(),
            headroom_win::awake() - awake,
            clock.elapsed().as_secs_f64(),
        ) {
            keeper.stood_still(seconds);
        }
        let asleep = clock.elapsed().as_secs_f64() - (headroom_win::awake() - awake);
        if asleep >= 60.0 {
            keeper.back_again();
        }
        if asleep >= 3600.0 {
            keeper.woke_up(asleep / 3600.0);
        }
        match answer {
            Ok(Ask::Order(order)) => {
                keeper.obey(order);
                next = Instant::now();
                continue;
            }
            Ok(Ask::Front(front)) => {
                keeper.came_forward(&front);
                continue;
            }
            Ok(Ask::Troubles(list, now)) => {
                keeper.remember(&list, now);
                continue;
            }
            Ok(Ask::Wish(new)) => {
                // Opening the window or a page should show numbers at once.
                if (new.open && !wish.open)
                    || (new.graphics && !wish.graphics)
                    || (new.depth && !wish.depth)
                    || (new.watchdog && !wish.watchdog)
                {
                    next = Instant::now();
                }
                wish = new;
                continue;
            }
            Ok(Ask::End) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if keeper.glance() {
            next = Instant::now();
        }
        // The look at what is changed costs more than a glance, so it keeps its own time.
        let due = keeper.soon().is_some_and(|soon| stepped.elapsed() >= soon);
        if due || Instant::now() >= next {
            stepped = Instant::now();
            keeper.step();
        }
        if Instant::now() < next && !keeper.has_news() {
            continue;
        }
        trace("step", clock);
        let mut readings = sampler.read(wish);
        trace("read", clock);
        keeper.help(readings.processor);
        trace("help", clock);
        readings.helping = keeper.helping();
        readings.smooth = keeper.smooth();
        readings.kicked = keeper.kicked();
        readings.alarm = keeper.alarmed();
        readings.answer = keeper.answer();
        readings.first = keeper.first();
        keeper.follow();
        keeper.look_around();
        readings.last = keeper.last(wish.open && wish.watchdog);
        readings.waits = keeper.waits_for();
        readings.done = keeper.done();
        readings.learned = keeper.learned();
        readings.story = keeper.memory();
        readings.did = keeper.did(wish.open);
        readings.energy = keeper.energy(wish.open);
        readings.saves = keeper.saves();
        readings.what_if = keeper.what_if(wish.open && wish.watchdog);
        readings.troubles = keeper.troubles();
        readings.danger = keeper.danger();
        readings.changes = keeper.news();
        readings.said = keeper.said();
        if !send(readings) {
            return;
        }
        // Trouble cannot wait for the next usual look.
        let seconds = if keeper.alert() {
            1
        } else {
            wish.seconds.max(1)
        };
        // With nobody there, there is nothing to hurry for.
        let seconds = if !wish.open && keeper.away() {
            seconds.max(10)
        } else {
            seconds
        };
        let seconds = seconds * keeper.pace(wish.open);
        next = Instant::now() + Duration::from_secs(seconds.into());
    }
}

pub fn start(
    wish: Wish,
    send: impl FnMut(Readings) -> bool + Send + 'static,
) -> (Sender<Ask>, JoinHandle<()>) {
    let (sender, receiver) = channel();
    let thread = std::thread::spawn(move || {
        headroom_win::first_in_line();
        begun();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        // Nobody waits for it: it only sleeps and reads.
        std::thread::spawn(move || beat(&OPEN, &ended));
        run(&receiver, wish, send);
        stop.store(true, Ordering::Relaxed);
    });
    (sender, thread)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_reader_fills_a_hole_with_real_values() {
        let (open, stop) = (AtomicBool::new(true), AtomicBool::new(false));
        let from = begun().elapsed().as_secs_f64();
        std::thread::scope(|scope| {
            scope.spawn(|| beat(&open, &stop));
            std::thread::sleep(Duration::from_millis(3400));
            stop.store(true, Ordering::Relaxed);
        });
        let seen = pulses(from, f64::MAX);
        assert!((2..=4).contains(&seen.len()), "{seen:?}");
        assert!(
            seen.iter()
                .all(|(_, m, _)| m.is_some_and(|m| (0.0..=1.0).contains(&m)))
        );
        assert!(pulses(from, from).is_empty());
    }

    #[test]
    fn a_hidden_window_costs_only_two_cheap_readings() {
        let mut sampler = Sampler::new();
        let wish = |open| Wish {
            open,
            graphics: false,
            depth: false,
            watchdog: false,
            seconds: 2,
        };
        let open = sampler.read(wish(true));
        assert!(open.snapshot.is_some() && open.processes.is_some());
        let hidden = sampler.read(wish(false));
        assert!(hidden.memory.is_some());
        assert!(hidden.snapshot.is_none() && hidden.processes.is_none());
        assert!(sampler.sensors.is_none(), "counters are closed");
        assert!(hidden.time >= open.time);
    }

    #[test]
    fn it_ends_at_once_although_somebody_still_holds_a_sender() {
        let wish = Wish {
            open: false,
            graphics: false,
            depth: false,
            watchdog: false,
            seconds: 60,
        };
        let (asks, thread) = start(wish, |_| true);
        let held = asks.clone();
        asks.send(Ask::End).expect("listening");
        let begin = Instant::now();
        thread.join().expect("ends");
        assert!(begin.elapsed() < Duration::from_secs(8));
        drop(held);
    }

    #[test]
    fn the_thread_answers_a_new_wish_at_once_and_stops_when_asked() {
        let (tell, heard) = channel();
        let wish = Wish {
            open: false,
            graphics: false,
            depth: false,
            watchdog: false,
            seconds: 60,
        };
        let (wishes, thread) = start(wish, move |r| tell.send(r.snapshot.is_some()).is_ok());
        let wait = Duration::from_secs(20);
        assert_eq!(heard.recv_timeout(wait), Ok(false));
        wishes
            .send(Ask::Wish(Wish { open: true, ..wish }))
            .expect("listening");
        assert_eq!(
            heard.recv_timeout(wait),
            Ok(true),
            "without waiting a minute"
        );
        drop(wishes);
        assert_eq!(
            heard.recv_timeout(wait),
            Err(RecvTimeoutError::Disconnected)
        );
        thread.join().expect("ends");
    }
}
