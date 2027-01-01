//! Compares ways to clear memory on the real laptop: what comes free at once, and what is left of it after a minute.
//! `clear-try on` asks for the administrator once, `clear-try` measures, `clear-try off` takes it away.
use headroom_win::{CHANGED, FILES, PROGRAMS, TWINS, free_memory, purge, trim_apps};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

fn main() {
    let words: Vec<String> = std::env::args().collect();
    match words.get(1).map(String::as_str) {
        Some("--clear-on") => {
            std::process::exit(i32::from(headroom_win::settle_purge(true).is_err()))
        }
        Some("--clear-off") => {
            std::process::exit(i32::from(headroom_win::settle_purge(false).is_err()))
        }
        Some("--clear") => std::process::exit(i32::from(!headroom_win::purge_here(&words[2]))),
        Some("on") => return println!("on: {}", headroom_win::ask_purge(true)),
        Some("off") => return println!("still on: {}", headroom_win::ask_purge(false)),
        _ => {}
    }
    let free = || free_memory().unwrap_or(0) as i64 / 1_048_576;
    let all = PROGRAMS | FILES | CHANGED | TWINS;
    let ways: [(&str, u32); 4] = [
        ("the button until now", 0),
        ("every program", PROGRAMS),
        ("and files, changes", PROGRAMS | FILES | CHANGED),
        ("and twins", all),
    ];
    let wait: u64 = words.get(1).and_then(|n| n.parse().ok()).unwrap_or(25);
    for (name, what) in ways {
        let before = free();
        let start = Instant::now();
        if what == 0 {
            trim_apps(&[]);
        } else {
            purge(what, &[]);
        }
        let took = start.elapsed().as_millis();
        let mut line = format!("{name:22} before {before:5} MB, took {took:5} ms, more free after");
        let mut past = 0;
        for at in [1, 5, wait] {
            sleep(Duration::from_secs(at - past));
            past = at;
            line += &format!("  {at} s: {:+5}", free() - before);
        }
        println!("{line}");
    }
}
