//! "Tell me when it is done": follows one app and everything it started until their work has ended.

use crate::aware::Seen;
use std::collections::HashMap;

/// It must have worked this long before quiet means anything.
const WORKED: f64 = 5.0;
/// Many jobs pause for a moment between two steps.
const QUIET: f64 = 25.0;
/// Two looks further apart than this, for example because the laptop slept, say nothing about the time between.
const GAP: f64 = 90.0;
/// A tenth of one processor, and a megabyte a second.
const SMALL: (f64, f64) = (0.1, 1e6);
/// These start everything the person opens, so what they started is not their work.
const SHELL: [&str; 4] = ["explorer", "svchost", "services", "sihost"];

/// Start, processor time and bytes of each process at the last look.
type Counted = HashMap<u32, (u64, u64, u64)>;

#[derive(Debug, Default)]
pub struct Waiting {
    pub app: String,
    last: Option<(f64, Counted)>,
    /// Seconds.
    worked: f64,
    quiet: f64,
    /// Processors, and bytes a second, while it works.
    usual: (f64, f64),
}

pub fn span_text(seconds: f64) -> String {
    let some = |number: f64, name: &str| match number.round() as u64 {
        1 => format!("1 {name}"),
        n => format!("{n} {name}s"),
    };
    match seconds {
        s if s < 90.0 => some(s, "second"),
        s if s < 5400.0 => some(s / 60.0, "minute"),
        s => some(s / 3600.0, "hour"),
    }
}

/// The app itself and all that it started, directly or not.
fn family<'a>(app: &str, seen: &'a [Seen]) -> Vec<&'a Seen> {
    let by_pid: HashMap<u32, &Seen> = seen.iter().map(|s| (s.pid, s)).collect();
    let belongs = |one: &Seen| {
        let mut one = one;
        for _ in 0..12 {
            if one.app == app {
                return true;
            }
            match by_pid.get(&one.parent) {
                // A number is given out again, so a parent that is younger is somebody else.
                Some(up) if up.started <= one.started && up.pid != one.pid => one = up,
                _ => return false,
            }
        }
        false
    };
    let alone = SHELL.contains(&app);
    seen.iter()
        .filter(|s| if alone { s.app == app } else { belongs(s) })
        .collect()
}

impl Waiting {
    pub fn new(app: String) -> Self {
        Waiting {
            app,
            ..Default::default()
        }
    }

    /// The sentence for the person, once it is over.
    pub fn look(&mut self, now: f64, seen: &[Seen]) -> Option<String> {
        let own = family(&self.app, seen);
        let app = crate::diagnose::plain(&self.app);
        if !own.iter().any(|s| s.app == self.app) {
            return Some(if self.last.is_none() {
                format!("{app} does not run.")
            } else if self.worked > 0.0 {
                format!("{app} has ended. It worked for {}.", span_text(self.worked))
            } else {
                format!("{app} has ended.")
            });
        }
        let new: Counted = { own.iter() }
            .map(|s| (s.pid, (s.started, s.cpu_time, s.bytes)))
            .collect();
        let old = self.last.replace((now, new));
        let (then, old) = old.filter(|(then, _)| now > *then && now - then <= GAP)?;
        let seconds = now - then;
        let (mut work, mut bytes) = (0, 0);
        for s in &own {
            let (cpu, moved) = match old.get(&s.pid) {
                Some((started, cpu, moved)) if *started == s.started => (*cpu, *moved),
                _ => (0, 0),
            };
            work += s.cpu_time.saturating_sub(cpu);
            bytes += s.bytes.saturating_sub(moved);
        }
        let fast = (work as f64 / 1e7 / seconds, bytes as f64 / seconds);
        let works = fast.0 >= (self.usual.0 / 5.0).max(SMALL.0)
            || fast.1 >= (self.usual.1 / 5.0).max(SMALL.1);
        if works {
            // A pause in between was part of the work.
            self.worked += seconds + self.quiet;
            self.quiet = 0.0;
            let part = (seconds / 30.0).min(1.0);
            self.usual.0 += part * (fast.0 - self.usual.0);
            self.usual.1 += part * (fast.1 - self.usual.1);
            return None;
        }
        if self.worked == 0.0 {
            return None;
        }
        self.quiet += seconds;
        (self.quiet >= QUIET && self.worked >= WORKED).then(|| {
            format!(
                "{app} seems done. It worked for {} and has been quiet since.",
                span_text(self.worked)
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(pid: u32, parent: u32, app: &str, cpu: f64, bytes: u64) -> Seen {
        Seen {
            pid,
            parent,
            started: u64::from(pid),
            app: app.into(),
            cpu_time: (cpu * 1e7) as u64,
            bytes,
            ..Default::default()
        }
    }

    /// A terminal that itself does nothing, and a build it started.
    fn run(work: impl Fn(f64) -> f64, until: f64) -> Option<(f64, String)> {
        let mut waiting = Waiting::new("terminal".into());
        let (mut now, mut cpu) = (0.0, 0.0);
        while now < until {
            now += 3.0;
            cpu += 3.0 * work(now);
            let seen = [
                one(1, 0, "terminal", 0.0, 0),
                one(2, 1, "shell", 0.0, 0),
                one(3, 2, "build", cpu, 0),
                one(9, 0, "other", 50.0 * now, 0),
            ];
            if let Some(text) = waiting.look(now, &seen) {
                return Some((now, text));
            }
        }
        None
    }

    #[test]
    fn the_end_of_the_work_is_told_once_it_is_sure() {
        let (at, text) = run(|t| if t <= 120.0 { 2.0 } else { 0.01 }, 400.0).expect("done");
        assert!((140.0..160.0).contains(&at), "{at}");
        assert!(
            text.starts_with("Terminal seems done. It worked for 2 minutes"),
            "{text}"
        );
        // A short pause is not the end.
        let paused = |t: f64| {
            if t > 60.0 && t < 78.0 || t > 200.0 {
                0.0
            } else {
                2.0
            }
        };
        let (at, _) = run(paused, 400.0).expect("done");
        assert!(at > 200.0, "{at}");
        assert!(run(|_| 0.0, 900.0).is_none(), "nothing has begun yet");
        assert!(run(|_| 1.0, 900.0).is_none(), "it still works");
    }

    #[test]
    fn an_app_that_closes_is_done() {
        let mut waiting = Waiting::new("copy".into());
        assert!(waiting.look(1.0, &[one(1, 0, "copy", 0.0, 0)]).is_none());
        assert!(
            waiting
                .look(4.0, &[one(1, 0, "copy", 0.0, 90_000_000)])
                .is_none()
        );
        let text = waiting.look(7.0, &[]).expect("over");
        assert_eq!(text, "Copy has ended. It worked for 3 seconds.");
        let mut never = Waiting::new("ghost".into());
        assert_eq!(never.look(1.0, &[]).as_deref(), Some("Ghost does not run."));
    }

    #[test]
    fn times_are_said_in_the_unit_that_fits() {
        let texts = [1.0, 80.0, 100.0, 1500.0, 9000.0].map(span_text);
        assert_eq!(
            texts,
            [
                "1 second",
                "80 seconds",
                "2 minutes",
                "25 minutes",
                "3 hours"
            ]
        );
    }
}
