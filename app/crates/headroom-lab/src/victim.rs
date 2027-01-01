//! The app a person would be using: a window in front that has to draw 60 pictures a second, think, read and open
//! things. How late it gets is what lag is.

use crate::load::{Dice, fill, open, random_reads, think};
use headroom_core::changes::{Laptop, Speed};
use std::{
    io::BufRead,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Media::timeBeginPeriod,
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentProcess, SetProcessAffinityMask},
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetForegroundWindow, GetMessageW,
        GetWindowThreadProcessId, HWND_TOPMOST, MSG, SWP_SHOWWINDOW, SetForegroundWindow,
        SetWindowPos, TranslateMessage, WS_CAPTION, WS_EX_TOPMOST, WS_POPUP,
    },
};

pub const USUAL: Speed = Speed {
    priority: 0x20,
    throttle: (1, 0),
    drive: 2,
    memory: 5,
};

pub fn full_speed() {
    if let Some((pid, started)) = headroom_win::myself() {
        let _ = headroom_win::Windows.set_speed(pid, started, USUAL);
    }
}

/// Only the first processors, as if the laptop had no more. Programs started from here get the same.
pub fn pin(count: u32) {
    let all = headroom_win::processors().min(63);
    let mask = (1usize << count.clamp(1, all)) - 1;
    // SAFETY: our own process; a mask that is not possible is refused.
    unsafe { SetProcessAffinityMask(GetCurrentProcess(), mask) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn window() {
    std::thread::spawn(|| {
        let (class, text) = (wide("STATIC"), wide("Headroom lab: click here once"));
        // SAFETY: null terminated texts; everything else may be null. The thread that makes the window serves it.
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST,
                class.as_ptr(),
                text.as_ptr(),
                WS_POPUP | WS_CAPTION,
                40,
                40,
                420,
                160,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            SetWindowPos(window, HWND_TOPMOST, 40, 40, 420, 160, SWP_SHOWWINDOW);
            SetForegroundWindow(window);
            let mut message = MSG::default();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    });
}

fn in_front() -> bool {
    let mut pid = 0;
    // SAFETY: a null window is refused; writes one number.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

fn sum(list: &mut [f64]) -> (f64, f64) {
    if list.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    list.sort_by(f64::total_cmp);
    let mean = list.iter().sum::<f64>() / list.len() as f64;
    (mean, list[(list.len() * 95 / 100).min(list.len() - 1)])
}

/// frame mean, frame p95, share of late frames, think mean, think p95, read mean, read p95, open, small task, in front
fn measure(file: &Path, turns: u32) -> [f64; 10] {
    let beat = Duration::from_micros(16_667);
    let mut frames = Vec::new();
    let mut next = Instant::now() + beat;
    for _ in 0..30 {
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        think(turns / 2);
        // From when the picture was due to start until it is done.
        frames.push(next.elapsed().as_secs_f64() * 1e3);
        next = (next + beat).max(Instant::now());
    }
    let late = frames.iter().filter(|f| **f > 16.667).count() as f64 / frames.len() as f64;
    let mut thoughts = Vec::new();
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_millis(200) {
        let one = Instant::now();
        think(turns);
        thoughts.push(one.elapsed().as_secs_f64() * 1e3);
    }
    let mut reads = Vec::new();
    let begun = Instant::now();
    random_reads(file, 4, begun.elapsed().as_nanos() as u64 + 77, |took| {
        reads.push(took.as_secs_f64() * 1e3);
        begun.elapsed() < Duration::from_millis(300)
    });
    let mut opened: Vec<f64> = (0..3)
        .filter_map(|_| open("nothing").map(|d| d.as_secs_f64() * 1e3))
        .collect();
    opened.sort_by(f64::total_cmp);
    let tasks: Vec<f64> = (0..2)
        .filter_map(|_| open("task").map(|d| d.as_secs_f64() * 1e3))
        .collect();
    let (f, t, r) = (sum(&mut frames), sum(&mut thoughts), sum(&mut reads));
    [
        f.0,
        f.1,
        late,
        t.0,
        t.1,
        r.0,
        r.1,
        opened.get(1).copied().unwrap_or(f64::NAN),
        tasks.iter().sum::<f64>() / tasks.len() as f64,
        f64::from(u8::from(in_front())),
    ]
}

/// Memory of its own that this app comes back to after a while, as when a person goes back to another document.
struct Cold {
    blocks: Vec<Vec<u64>>,
    next: usize,
}

impl Cold {
    fn new() -> Self {
        let mut dice = Dice(21);
        let blocks = (0..40).map(|_| {
            let mut block = vec![0u64; (4 << 20) / 8];
            fill(&mut block, &mut dice);
            block
        });
        Cold {
            blocks: blocks.collect(),
            next: 0,
        }
    }

    /// Everything back into memory, so that each telling begins the same.
    fn warm(&mut self) {
        for _ in 0..self.blocks.len() {
            self.again();
        }
    }

    /// The part that was left alone the longest. Milliseconds.
    fn again(&mut self) -> f64 {
        let count = self.blocks.len();
        self.next = (self.next + 1) % count;
        let begun = Instant::now();
        for value in self.blocks[self.next].iter_mut().step_by(512) {
            *value = value.wrapping_add(1);
        }
        begun.elapsed().as_secs_f64() * 1e3
    }
}

/// A short look that fits into a second: picture time (the slowest twentieth), share of late pictures, a thought, a
/// read, going back to something old, and opening something.
fn pulse(file: &Path, turns: u32, cold: &mut Cold) -> [f64; 6] {
    let beat = Duration::from_micros(16_667);
    let mut frames = Vec::new();
    let mut next = Instant::now() + beat;
    for _ in 0..12 {
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        think(turns / 2);
        frames.push(next.elapsed().as_secs_f64() * 1e3);
        next = (next + beat).max(Instant::now());
    }
    let late = frames.iter().filter(|f| **f > 16.667).count() as f64 / frames.len() as f64;
    let mut thoughts = Vec::new();
    for _ in 0..4 {
        let one = Instant::now();
        think(turns);
        thoughts.push(one.elapsed().as_secs_f64() * 1e3);
    }
    let mut reads = Vec::new();
    let begun = Instant::now();
    random_reads(
        file,
        4,
        headroom_win::idle_seconds() + 77 + cold.next as u64,
        |took| {
            reads.push(took.as_secs_f64() * 1e3);
            reads.len() < 60 && begun.elapsed() < Duration::from_millis(80)
        },
    );
    let (f, t, r) = (sum(&mut frames), sum(&mut thoughts), sum(&mut reads));
    let opened = open("nothing").map_or(f64::NAN, |d| d.as_secs_f64() * 1e3);
    [f.1, late, t.0, r.1, cold.again(), opened]
}

/// Opening something large: asks for memory and uses it. Seconds.
fn touch(mib: usize) -> f64 {
    let mut dice = Dice(3);
    let begun = Instant::now();
    let mut all = Vec::new();
    for _ in 0..mib / 16 {
        let mut block = vec![0u64; (16 << 20) / 8];
        fill(&mut block, &mut dice);
        all.push(block);
    }
    std::hint::black_box(&all);
    begun.elapsed().as_secs_f64()
}

/// Answers `measure` and `touch 400` with one line each, until its input closes.
pub fn run(file: &Path) {
    full_speed();
    window();
    // SAFETY: only asks for finer timers for this program.
    unsafe { timeBeginPeriod(1) };
    // How much work is about 7 milliseconds here, when nothing else runs.
    let mut best = f64::MAX;
    for _ in 0..20 {
        let one = Instant::now();
        think(200_000);
        best = best.min(one.elapsed().as_secs_f64());
    }
    let turns = (200_000.0 * 0.007 / best) as u32;
    let mut cold = None;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let answer = match line.split_once(' ') {
            Some(("cores", count)) => {
                pin(count.parse().unwrap_or(64));
                vec![0.0]
            }
            Some(("touch", size)) => vec![touch(size.parse().unwrap_or(100))],
            _ if line == "warm" => {
                cold.get_or_insert_with(Cold::new).warm();
                vec![0.0]
            }
            _ if line == "pulse" => pulse(file, turns, cold.get_or_insert_with(Cold::new)).to_vec(),
            _ => measure(file, turns).to_vec(),
        };
        let words: Vec<String> = answer.iter().map(|v| format!("{v:.4}")).collect();
        println!("{}", words.join(","));
    }
}
