//! Wakes a paused app before it is clicked. A paused window cannot answer a click, so this looks every moment where the
//! pointer is: over one of its windows, or over the taskbar, from where any app can be opened. It runs only while an app
//! is paused, and it wakes at once, without waiting for the thread that writes changes down.

use headroom_core::changes::Laptop;
use headroom_win::{Pointed, Windows, pointed_at, pointer};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Shorter than the time a hand needs from the edge of a window to a click.
const LOOKS: Duration = Duration::from_millis(80);

#[derive(Clone, Debug, PartialEq)]
pub struct Sleeper {
    pub app: String,
    pub pid: u32,
    pub started: u64,
}

#[derive(Default)]
struct Shared {
    asleep: Vec<Sleeper>,
    woken: Vec<String>,
    runs: bool,
    /// Where the pointer rested when the last app was paused, until it moves.
    rests: Option<(i32, i32)>,
}

/// The apps that the pointer wakes now. One that only rests on the taskbar, as after a click there, calls nobody.
fn called(asleep: &[Sleeper], pointed: Option<Pointed>, rests: bool) -> Vec<String> {
    let mut apps: Vec<String> = asleep
        .iter()
        .filter(|one| match pointed {
            Some(Pointed::Taskbar) => !rests,
            Some(Pointed::Window(pid)) => one.pid == pid,
            None => false,
        })
        .map(|one| one.app.clone())
        .collect();
    apps.sort();
    apps.dedup();
    apps
}

#[derive(Default)]
pub struct Nap(Arc<Mutex<Shared>>);

impl Nap {
    fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
        shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Who is paused now.
    pub fn watch(&self, asleep: Vec<Sleeper>) {
        let mut shared = Self::lock(&self.0);
        let any = !asleep.is_empty();
        if asleep.iter().any(|one| !shared.asleep.contains(one)) {
            shared.rests = pointer();
        }
        shared.asleep = asleep;
        if any && !shared.runs {
            shared.runs = true;
            let shared = self.0.clone();
            std::thread::spawn(move || Self::run(&shared));
        }
    }

    /// Those that were woken since the last question.
    pub fn woken(&self) -> Vec<String> {
        std::mem::take(&mut Self::lock(&self.0).woken)
    }

    fn run(shared: &Mutex<Shared>) {
        headroom_win::first_in_line();
        loop {
            {
                let mut shared = Self::lock(shared);
                if shared.asleep.is_empty() {
                    shared.runs = false;
                    return;
                }
                // A click there without any movement brings Windows to the front, and that wakes them too.
                shared.rests = shared.rests.filter(|place| pointer() == Some(*place));
                for app in called(&shared.asleep, pointed_at(), shared.rests.is_some()) {
                    for one in shared.asleep.iter().filter(|one| one.app == app) {
                        // Fails only if it has ended. The list of changes wakes it once more in any case.
                        let _ = Windows.pause(one.pid, one.started, false);
                    }
                    shared.asleep.retain(|one| one.app != app);
                    shared.woken.push(app);
                }
            }
            std::thread::sleep(LOOKS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_calls_the_whole_app_and_the_taskbar_calls_all() {
        let one = |app: &str, pid| Sleeper {
            app: app.into(),
            pid,
            started: 1,
        };
        let all = [one("chat", 1), one("chat", 2), one("game", 3)];
        assert_eq!(called(&all, Some(Pointed::Window(2)), true), ["chat"]);
        assert_eq!(called(&all, Some(Pointed::Window(9)), false), [""; 0]);
        assert_eq!(
            called(&all, Some(Pointed::Taskbar), false),
            ["chat", "game"]
        );
        assert_eq!(
            called(&all, Some(Pointed::Taskbar), true),
            [""; 0],
            "it only lies there"
        );
        assert_eq!(called(&all, None, false), [""; 0]);
    }
}
