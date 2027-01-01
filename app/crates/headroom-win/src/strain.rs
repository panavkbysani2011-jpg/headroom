//! The signs of stutter: what is under pressure, how long the app in front takes to answer, and gaps in drawing.

use crate::{
    pdh::{Counter, Query},
    processors,
    system::memory,
};
use headroom_core::smooth::Signs;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Graphics::Dwm::DwmFlush,
    System::{
        SystemInformation::GetTickCount,
        Threading::{
            GetCurrentThread, SetThreadInformation, SetThreadPriority,
            THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_HIGHEST, ThreadPowerThrottling,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
            WM_NULL,
        },
    },
};

const EVERY: Duration = Duration::from_secs(1);
const LONGEST: u32 = 2_000;

/// Seconds since a key or the mouse was last used.
pub fn idle_seconds() -> u64 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the structure says its own size.
    if unsafe { GetLastInputInfo(&mut last) } == 0 {
        return 0;
    }
    // SAFETY: takes nothing. Both count from the same start and may roll over.
    u64::from(unsafe { GetTickCount() }.wrapping_sub(last.dwTime)) / 1000
}

/// Milliseconds the window in front took to answer an empty message, the way Windows itself finds frozen apps.
/// None for our own window, and when that app may not be asked.
fn answer() -> Option<f64> {
    // SAFETY: takes nothing; a null window is refused by the next calls.
    let window = crate::front::real(unsafe { GetForegroundWindow() });
    let mut pid = 0;
    // SAFETY: writes one number.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let start = Instant::now();
    let mut result = 0;
    // SAFETY: the message is empty, so no pointer goes to the other program.
    let answered = unsafe {
        SendMessageTimeoutW(
            window,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG,
            LONGEST,
            &mut result,
        )
    } != 0;
    let took = start.elapsed().as_secs_f64() * 1000.0;
    // A quick no means that we may not ask, for example an app that runs as administrator.
    (answered || took >= 200.0).then_some(took)
}

/// Milliseconds between two pictures that Windows puts on the screen. Nothing while the screen is off.
fn gap() -> Option<f64> {
    if !crate::screen_on() {
        return None;
    }
    // SAFETY: takes nothing and waits for the next picture.
    if unsafe { DwmFlush() } != 0 {
        return None;
    }
    let start = Instant::now();
    // SAFETY: as above.
    let shown = unsafe { DwmFlush() } == 0;
    // It may have gone dark in the middle.
    (shown && crate::screen_on()).then(|| start.elapsed().as_secs_f64() * 1000.0)
}

/// Windows slows down a program without a window, and then we would measure ourselves.
fn full_speed() {
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: our own thread; the size matches the structure. If it fails the readings are only less exact.
    unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        )
    };
}

/// For a thread that has little to do, but must do it at once when everything else is overloaded.
pub fn first_in_line() {
    full_speed();
    // SAFETY: our own thread. If it fails the thread only waits its turn.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

type Worst = Arc<Mutex<(Option<f64>, Option<f64>)>>;

/// Looks at the app in front and at the screen once a second, on a thread of its own.
struct Pulse {
    worst: Worst,
    stop: Arc<AtomicBool>,
}

impl Pulse {
    fn start() -> Self {
        let (worst, stop) = (Worst::default(), Arc::new(AtomicBool::new(false)));
        let (place, ended) = (worst.clone(), stop.clone());
        std::thread::spawn(move || {
            full_speed();
            while !ended.load(Ordering::Relaxed) {
                std::thread::sleep(EVERY);
                let (answer, gap) = (answer(), gap());
                if let Ok(mut worst) = place.lock() {
                    // `max` of an option keeps the one that is there.
                    let more = |old: Option<f64>, new: Option<f64>| match (old, new) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (a, b) => a.or(b),
                    };
                    *worst = (more(worst.0, answer), more(worst.1, gap));
                }
            }
        });
        Pulse { worst, stop }
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct Strain {
    query: Query,
    queue: Option<Counter>,
    fetched: Option<Counter>,
    idle: Option<Counter>,
    waiting: Option<Counter>,
    limit: Option<Counter>,
    heat: Option<Counter>,
    speed: Option<Counter>,
    pulse: Pulse,
}

impl Strain {
    pub fn start() -> Option<Self> {
        let query = Query::open()?;
        let this = Strain {
            queue: query.add(r"\System\Processor Queue Length"),
            fetched: query.add(r"\Memory\Pages Input/sec"),
            idle: query.add(r"\PhysicalDisk(*)\% Idle Time"),
            waiting: query.add(r"\PhysicalDisk(*)\Avg. Disk Queue Length"),
            limit: query.add(r"\Processor Information(_Total)\% Performance Limit"),
            heat: query.add(r"\Thermal Zone Information(*)\Temperature"),
            speed: query.add(r"\Processor Information(_Total)\% Processor Performance"),
            pulse: Pulse::start(),
            query,
        };
        this.query.collect();
        Some(this)
    }

    /// The hottest place that this laptop tells, in degrees, as it was at the last `read`.
    pub fn heat(&self) -> Option<f64> {
        let all = self.query.many(self.heat).into_iter();
        all.map(|(_, kelvin)| kelvin - 273.15)
            .filter(|c| (1.0..130.0).contains(c))
            .reduce(f64::max)
    }

    /// How fast the processor ran up to the last `read`. 1 is its normal speed.
    pub fn speed(&self) -> Option<f64> {
        { self.query.one(self.speed) }
            .map(|s| s / 100.0)
            .filter(|s| (0.01..10.0).contains(s))
    }

    /// What happened since the last call. `busy` is read already.
    pub fn read(&mut self, busy: Option<f64>) -> Signs {
        self.query.collect();
        let all = self.query.many(self.waiting);
        let system = std::env::var("SystemDrive").ok();
        let drives = self.query.many(self.idle).into_iter();
        let drive = drives
            .filter(|(name, _)| name != "_Total")
            .map(|(name, idle)| {
                let waiting = all.iter().find(|(n, _)| *n == name);
                let busy = (1.0 - idle / 100.0).clamp(0.0, 1.0);
                let main = system.as_ref().is_some_and(|s| name.contains(s.as_str()));
                (busy, waiting.map_or(0.0, |(_, count)| *count), main)
            })
            // The one that holds people up: busy, with others waiting.
            .max_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)));
        let worst = self.pulse.worst.lock();
        let (answer, gap) = worst.map_or((None, None), |mut w| std::mem::take(&mut *w));
        let memory = memory();
        Signs {
            busy,
            queue: self
                .query
                .one(self.queue)
                .map(|waiting| waiting / f64::from(processors())),
            fetched: self.query.one(self.fetched),
            free: memory.as_ref().map(|m| 1.0 - m.share()),
            size: memory.map(|m| m.total),
            drive: drive.map(|(busy, waiting, _)| (busy, waiting)),
            main_drive: drive.is_some_and(|d| d.2),
            limit: self.query.one(self.limit).map(|l| l / 100.0),
            answer,
            gap,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signs_of_this_laptop_are_read() {
        let mut strain = Strain::start().expect("counters");
        std::thread::sleep(Duration::from_millis(2500));
        let signs = strain.read(Some(0.5));
        println!("{signs:?}, unused for {} s", idle_seconds());
        assert!(signs.queue.is_some_and(|q| q >= 0.0));
        assert!(signs.fetched.is_some() && signs.limit.is_some());
        assert!(strain.speed().is_some());
        assert!(signs.free.is_some_and(|f| (0.0..1.0).contains(&f)));
        assert!(signs.drive.is_some_and(|(busy, _)| busy <= 1.0));
    }
}
