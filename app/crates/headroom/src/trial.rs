//! Runs the blind test. Everything it slows down or speeds up is a copy of Headroom that it starts and ends itself.

use headroom_core::{
    changes::{Laptop, Speed},
    guard,
    programs::{Cooling, cooling},
    trial::{self, Done, Round},
};
use headroom_win::{Sensors, Windows};
use std::{
    collections::VecDeque,
    hash::{BuildHasher, Hasher, RandomState},
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Pieces of work in one run. About 3 seconds with Calm on the test laptop, and 6 without.
const PIECES: usize = 24;
const LONGEST: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub enum News {
    /// Which run, 0 or 1, and the share that is done.
    Step(usize, f32),
    Done((f64, f64)),
    Failed(&'static str),
}

/// News of a round, with its number.
pub type Post = Arc<Mutex<VecDeque<(u32, News)>>>;

pub fn rounds() -> [Round; trial::ROUNDS] {
    // The standard library makes a new random key every time.
    trial::rounds(|| RandomState::new().build_hasher().finish())
}

/// Ends the program it holds, whatever happens.
struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        // Fails only if it has ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Helper {
    fn start(word: &str, more: &str) -> Option<Self> {
        let (pid, started) = headroom_win::myself()?;
        Command::new(std::env::current_exe().ok()?)
            .args([word, &pid.to_string(), &started.to_string(), more])
            .stdout(Stdio::piped())
            .spawn()
            .ok()
            .map(Helper)
    }

    fn lines(&mut self) -> Option<impl Iterator<Item = String> + use<>> {
        Some(
            BufReader::new(self.0.stdout.take()?)
                .lines()
                .map_while(Result::ok),
        )
    }
}

/// Ends this helper together with the Headroom that started it, or after a while.
fn end_with(pid: u32, started: u64, longest: Duration) {
    std::thread::spawn(move || {
        headroom_win::wait_for_end(pid, started);
        std::process::exit(0);
    });
    std::thread::spawn(move || {
        std::thread::sleep(longest);
        std::process::exit(0);
    });
}

fn say(word: &str) {
    let mut out = std::io::stdout();
    // Nobody listens any more, so there is no reason to go on.
    if writeln!(out, "{word}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// Normal priority at full speed. Asked for by name, because Windows holds back a program whose window is out of
/// sight, and everything it starts: on the busy test laptop the small task then took 2500 ms and not 300.
/// Without this the numbers would depend on where Headroom's window is, and flatter Calm.
const USUAL: Speed = Speed {
    priority: 0x20,
    throttle: (1, 0),
    drive: 2,
    memory: 5,
};

/// Sets the speed of this helper itself. True if Windows says that it worked.
fn set_own(speed: Speed) -> bool {
    let set = headroom_win::myself().and_then(|(pid, started)| {
        Windows.set_speed(pid, started, speed).ok()??;
        Windows.speed(pid, started).ok()?
    });
    set == Some(speed)
}

/// The helper that keeps the whole processor busy.
pub fn busy(pid: u32, started: u64, calm: bool) {
    end_with(pid, started, LONGEST);
    if !set_own(if calm { Speed::CALM } else { USUAL }) {
        return;
    }
    for _ in 0..headroom_win::processors() * 2 {
        std::thread::spawn(|| {
            loop {
                std::hint::spin_loop();
            }
        });
    }
    say("ready");
    std::thread::sleep(LONGEST);
}

/// The helper whose work the person watches.
pub fn work(pid: u32, started: u64) {
    end_with(pid, started, LONGEST);
    if !set_own(USUAL) {
        return;
    }
    for _ in 0..PIECES {
        headroom_win::small_task();
        say("piece");
    }
}

/// One small task, for timing how long opening a program takes.
pub fn open(pid: u32, started: u64) {
    end_with(pid, started, LONGEST);
    if set_own(USUAL) {
        say(&headroom_win::small_task().to_string());
    }
}

/// The helper that times the small task: the middle one of five, in milliseconds.
pub fn time(pid: u32, started: u64) {
    end_with(pid, started, LONGEST);
    if !set_own(USUAL) {
        return;
    }
    let mut all = [0.0; 5].map(|_: f64| {
        std::thread::sleep(Duration::from_millis(100));
        headroom_win::small_task()
    });
    all.sort_by(f64::total_cmp);
    say(&all[2].to_string());
}

/// Seconds of full work in the cooling check.
const STRAIN: usize = 60;

/// The helper that works on every core and says each second how much it did.
pub fn strain_helper(pid: u32, started: u64) {
    static DONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    end_with(pid, started, Duration::from_secs(STRAIN as u64 + 10));
    if !set_own(USUAL) {
        return;
    }
    for _ in 0..headroom_win::processors() {
        std::thread::spawn(|| {
            let mut number = 1.000_1_f64;
            loop {
                for _ in 0..10_000 {
                    number = std::hint::black_box(number * 1.000_000_1 + 0.1).sqrt();
                }
                DONE.fetch_add(1, Ordering::Relaxed);
            }
        });
    }
    let (mut last, mut then) = (0, Instant::now());
    for _ in 0..STRAIN {
        std::thread::sleep(Duration::from_secs(1));
        let (now, all) = (Instant::now(), DONE.load(Ordering::Relaxed));
        // On a busy laptop a second is not always a second.
        say(&((all - last) as f64 / (now - then).as_secs_f64()).to_string());
        (last, then) = (all, now);
    }
}

/// The cooling check. None if it was stopped or could not run.
pub fn strain(stop: &AtomicBool, tell: &dyn Fn(f32)) -> Option<Cooling> {
    if headroom_win::running().map_or(true, |all| guard::standing_down(&all)) {
        return None;
    }
    let mut sensors = Sensors::new();
    let mut helper = Helper::start("--strain", "")?;
    let (mut pace, mut heat) = (Vec::new(), Vec::new());
    for line in helper.lines()? {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        pace.push(line.parse().ok()?);
        heat.extend(sensors.read(false).heat);
        tell(pace.len() as f32 / STRAIN as f32);
    }
    cooling(&pace, &heat)
}

/// How long the Windows drive takes for one small piece, in milliseconds, past everything Windows remembers.
pub fn read_drive(pid: u32, started: u64) {
    end_with(pid, started, Duration::from_secs(10));
    if set_own(USUAL)
        && let Some(time) = headroom_win::drive_time(Duration::from_millis(1200))
    {
        say(&time.to_string());
    }
}

pub fn drive_apart() -> Option<f64> {
    Helper::start("--read", "")?.lines()?.next()?.parse().ok()
}

/// Times the small task in a program of its own, as ordinary work in the background is.
pub fn time_apart() -> Option<f64> {
    Helper::start("--time", "")?.lines()?.next()?.parse().ok()
}

/// Milliseconds from starting a small program until it has done the small task. This is what opening something
/// feels like, and it is what the model was taught with. The mean of two, because one can be chance.
pub fn open_apart() -> Option<f64> {
    let begun = Instant::now();
    for _ in 0..2 {
        Helper::start("--open", "")?.lines()?.next()?;
    }
    Some(begun.elapsed().as_secs_f64() * 1000.0 / 2.0)
}

/// One run: seconds the work took. None if it was stopped or a helper did not do its part.
fn run_once(calm: bool, stop: &AtomicBool, tell: &dyn Fn(f32)) -> Option<f64> {
    let mut busy = Helper::start("--busy", if calm { "calm" } else { "usual" })?;
    busy.lines()?.find(|line| line == "ready")?;
    std::thread::sleep(Duration::from_millis(500));
    let mut work = Helper::start("--work", "")?;
    let start = Instant::now();
    let mut done = 0;
    for _ in work.lines()? {
        done += 1;
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        tell(done as f32 / PIECES as f32);
    }
    (done == PIECES).then(|| start.elapsed().as_secs_f64())
}

/// Both runs of one round. After `stop` is set nothing more is told.
pub fn run(round: Round, stop: &AtomicBool, tell: &dyn Fn(News)) {
    let news = (|| {
        if headroom_win::running().is_ok_and(|all| guard::standing_down(&all)) {
            return News::Failed(
                "Exam or anti-cheat software is running, so Headroom starts nothing now.",
            );
        }
        let mut seconds = [0.0; 2];
        for (index, calm) in [round.0, round.1].into_iter().enumerate() {
            tell(News::Step(index, 0.0));
            std::thread::sleep(Duration::from_secs(1));
            match run_once(calm, stop, &|share| tell(News::Step(index, share))) {
                Some(time) => seconds[index] = time,
                None => return News::Failed("The test could not run. Nothing was changed."),
            }
        }
        News::Done(seconds.into())
    })();
    if !stop.load(Ordering::Relaxed) {
        tell(news);
    }
}

/// Adds a finished test to the table in Headroom's folder.
pub fn save(all: &[Done]) -> std::io::Result<()> {
    let folder = crate::settings::folder().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("blind-test.csv");
    let mut text = trial::table(crate::keeper::now(), all);
    if !path.exists() {
        text.insert_str(0, trial::HEADER);
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}
