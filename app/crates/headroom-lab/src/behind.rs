//! How long a window in the background needs to answer while the laptop is overloaded: left alone, held back the old way
//! (the lowest level of everything) and in milder ways. After five seconds Windows calls it "Not responding". And how much
//! the person in front gains when the app that causes the overload is the one held back.

use crate::{
    load::{Dice, fill, random_reads},
    victim::{USUAL, full_speed},
};
use headroom_core::changes::{Laptop, Speed};
use std::{
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, FindWindowW, MSG, PM_REMOVE, PeekMessageW, SMTO_NORMAL,
        SW_SHOWNOACTIVATE, SendMessageTimeoutW, ShowWindow, WM_NULL, WS_EX_NOACTIVATE,
        WS_OVERLAPPEDWINDOW,
    },
};

const TITLE: &str = "Headroom lab: a window in the background";
const LONGEST: u32 = 15_000;

type Way = fn(Speed) -> Speed;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// An app that works in the same thread that serves its window, as many do: it uses its memory and reads a little.
pub fn window(big: &Path, mib: usize) {
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0u8; 1]);
        std::process::exit(0);
    });
    let mut dice = Dice(3);
    let mut all = vec![0u64; mib * (1 << 20) / 8];
    fill(&mut all, &mut dice);
    let (class, text) = (wide("STATIC"), wide(TITLE));
    // SAFETY: null terminated texts; everything else may be null. This thread makes the window and serves it.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE,
            class.as_ptr(),
            text.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            40,
            40,
            260,
            90,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        ShowWindow(window, SW_SHOWNOACTIVATE);
    }
    let part = all.len() / 8;
    loop {
        // SAFETY: an empty message that Windows fills in.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
        let from = dice.below(8) * part;
        for value in all[from..from + part].iter_mut().step_by(512) {
            *value = value.wrapping_add(1);
        }
        let mut left = 10;
        random_reads(big, 64, dice.next(), |_| {
            left -= 1;
            left > 0
        });
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn start(words: &[&str]) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .args(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
}

/// Milliseconds until the window answered an empty message. Longer than the limit counts as the limit.
fn answer() -> Option<f64> {
    let title = wide(TITLE);
    // SAFETY: the text ends with a null; the class may be left out.
    let window = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if window.is_null() {
        return None;
    }
    let (begun, mut result) = (Instant::now(), 0);
    // SAFETY: the message is empty, so no pointer goes to the other program.
    unsafe { SendMessageTimeoutW(window, WM_NULL, 0, 0, SMTO_NORMAL, LONGEST, &mut result) };
    Some(begun.elapsed().as_secs_f64() * 1000.0)
}

fn at(sorted: &[f64], share: f64) -> f64 {
    let last = sorted.len().saturating_sub(1);
    sorted
        .get((last as f64 * share).round() as usize)
        .copied()
        .unwrap_or(f64::NAN)
}

pub fn run(rounds: usize, seconds: f64, spec: &str, big: &str) -> std::io::Result<()> {
    full_speed();
    let ways: [(&str, Way); 5] = [
        ("left alone", |s| s),
        ("lowest level", Speed::calmer),
        ("one step behind", |s| Speed {
            priority: 0x4000,
            memory: 3,
            ..s
        }),
        ("economical", |s| Speed {
            throttle: (1, 1),
            memory: 3,
            ..s
        }),
        ("memory first", |s| Speed { memory: 1, ..s }),
    ];
    let mut answers: [Vec<f64>; 5] = Default::default();
    let mut tasks: [Vec<f64>; 5] = Default::default();
    // The same small task while the load itself is held back.
    let mut gains: [Vec<f64>; 5] = Default::default();
    // All but half a gigabyte is taken, and most of that is used all the time.
    let free = headroom_win::free_memory().unwrap_or(0) >> 20;
    let take = free.saturating_sub(500 + 300).min(5_000);
    println!("{free} MB free, {take} MB are taken");
    let mut hog = start(&["hog", &format!("mem:{take}:60,{spec}"), big])?;
    std::thread::sleep(Duration::from_secs(8));
    let mut dice = Dice(rounds as u64 + 40);
    for round in 0..rounds {
        let mut order = [0, 1, 2, 3, 4];
        for i in (1..5).rev() {
            order.swap(i, dice.below(i + 1));
        }
        for way in order {
            let mut child = start(&["behindwindow", big, "300"])?;
            // It must be there and working before anything is changed.
            let begun = Instant::now();
            while answer().is_none() && begun.elapsed().as_secs() < 60 {
                std::thread::sleep(Duration::from_millis(100));
            }
            std::thread::sleep(Duration::from_secs(2));
            let all = headroom_win::everything().unwrap_or_default();
            if let Some(one) = all.iter().find(|s| s.pid == child.id()) {
                headroom_win::Windows.set_speed(one.pid, one.started, ways[way].1(USUAL))?;
            }
            let begun = Instant::now();
            while begun.elapsed().as_secs_f64() < seconds {
                answers[way].extend(answer());
                tasks[way].push(headroom_win::small_task());
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            let all = headroom_win::everything().unwrap_or_default();
            if let Some(one) = all.iter().find(|s| s.pid == hog.id()) {
                headroom_win::Windows.set_speed(one.pid, one.started, ways[way].1(USUAL))?;
                std::thread::sleep(Duration::from_millis(500));
                let begun = Instant::now();
                while begun.elapsed().as_secs_f64() < seconds / 2.0 {
                    gains[way].push(headroom_win::small_task());
                    std::thread::sleep(Duration::from_millis(50));
                }
                headroom_win::Windows.set_speed(one.pid, one.started, USUAL)?;
            }
            println!("round {round}: {} done", ways[way].0);
        }
    }
    let _ = hog.kill();
    let _ = hog.wait();
    for (way, (name, _)) in ways.iter().enumerate() {
        let (list, task, gain) = (&mut answers[way], &mut tasks[way], &mut gains[way]);
        list.sort_by(f64::total_cmp);
        task.sort_by(f64::total_cmp);
        gain.sort_by(f64::total_cmp);
        let over = |limit: f64| list.iter().filter(|a| **a >= limit).count();
        println!(
            "{name}: {} answers, middle {:.0} ms, 95 of 100 under {:.0}, longest {:.0}, over 1 s {}, over 5 s {}. Small task {:.0} ms, with the load held back {:.0} ms",
            list.len(),
            at(list, 0.5),
            at(list, 0.95),
            at(list, 1.0),
            over(1_000.0),
            over(5_000.0),
            at(task, 0.5),
            at(gain, 0.5)
        );
    }
    Ok(())
}
