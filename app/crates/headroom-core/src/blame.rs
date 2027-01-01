//! Memory is almost full, and somebody has to be told which app does it. The one that grew the most is named first, not
//! the one that is easiest to slow down. When it is not clear, nobody is blamed.

use crate::{auto::Load, size_text};
use std::collections::{HashMap, VecDeque};

/// Seconds that memory must be this short. A short peak is over before anybody has read a message.
const LASTS: f64 = 15.0;
/// One message an hour.
const AGAIN: f64 = 3_600.0;
/// Seconds that are looked back, and between two looks that are kept.
const BACK: f64 = 600.0;
const STEP: f64 = 10.0;
/// So much more, or this share of all memory, is worth a name.
const GREW: u64 = 400 << 20;
const HOLDS: f64 = 0.15;

#[derive(Clone, Debug, PartialEq)]
pub struct Blame {
    /// In small letters and without ".exe".
    pub app: String,
    pub holds: u64,
    /// Bytes more than before, and in how many seconds. None if it is only the largest.
    pub grew: Option<(u64, f64)>,
}

impl Blame {
    /// `name` as people know it. `left_alone` if Headroom was told not to touch it.
    pub fn text(&self, name: &str, left_alone: bool) -> String {
        let mut text = match self.grew {
            Some((more, time)) => format!(
                "{name} took {} more in {} and holds {} now.",
                size_text(more),
                span(time),
                size_text(self.holds)
            ),
            None => format!("{name} holds the most: {}.", size_text(self.holds)),
        };
        text += if left_alone {
            " Headroom does not touch it, because your settings say so. Close it if you can."
        } else {
            " Save your work, then pause or close it in Headroom."
        };
        text
    }
}

fn span(seconds: f64) -> String {
    match (seconds / 60.0).round() {
        m if m < 2.0 => "the last minute".into(),
        m => format!("the last {m:.0} minutes"),
    }
}

/// Watches while memory is short.
#[derive(Debug, Default)]
pub struct Alarm {
    since: Option<f64>,
    said: Option<f64>,
    seen: VecDeque<(f64, HashMap<String, u64>)>,
}

impl Alarm {
    /// Whether the apps have to be asked for. That costs a little, so it is only done when memory is short.
    pub fn wants(free: u64, tight: f64) -> bool {
        (free as f64) < tight * 0.5
    }

    /// Remembers how much each app holds, whenever that is known anyway. Times are seconds since Headroom started.
    pub fn note(&mut self, now: f64, loads: &[Load]) {
        if self.seen.back().is_some_and(|(at, _)| now - at < STEP) || loads.is_empty() {
            return;
        }
        let all = loads.iter().map(|l| (l.app.clone(), l.memory)).collect();
        self.seen.push_back((now, all));
        while self.seen.front().is_some_and(|(at, _)| now - at > BACK) {
            self.seen.pop_front();
        }
    }

    /// Whom to name, at most once an hour. `size` is all memory of the laptop.
    pub fn look(&mut self, now: f64, short: bool, size: u64, loads: &[Load]) -> Option<Blame> {
        if !short {
            self.since = None;
            return None;
        }
        let since = *self.since.get_or_insert(now);
        if now - since < LASTS || self.said.is_some_and(|at| now - at < AGAIN) {
            return None;
        }
        let blame = self.culprit(now, size, loads)?;
        self.said = Some(now);
        Some(blame)
    }

    fn culprit(&self, now: f64, size: u64, loads: &[Load]) -> Option<Blame> {
        // Parts of Windows hold what others asked them for, and nobody can close them.
        let real = || loads.iter().filter(|l| !of_windows(&l.app));
        let grew = self.seen.front().and_then(|(then, before)| {
            // One that was not there before took all it holds since then.
            let more = |l: &Load| {
                l.memory
                    .saturating_sub(before.get(&l.app).copied().unwrap_or(0))
            };
            let most = real().max_by_key(|l| more(l))?;
            (more(most) >= GREW).then(|| Blame {
                app: most.app.clone(),
                holds: most.memory,
                grew: Some((more(most), now - then)),
            })
        });
        grew.or_else(|| {
            let most = real().max_by_key(|l| l.memory)?;
            (most.memory as f64 >= size as f64 * HOLDS).then(|| Blame {
                app: most.app.clone(),
                holds: most.memory,
                grew: None,
            })
        })
    }
}

pub(crate) fn of_windows(app: &str) -> bool {
    matches!(
        app,
        "system"
            | "memory compression"
            | "memcompression"
            | "registry"
            | "secure system"
            | "svchost"
            | "dwm"
            | "csrss"
            | "explorer"
            | "msmpeng"
            | "headroom"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u64 = 8 << 30;

    fn load(app: &str, megabytes: u64) -> Load {
        Load {
            app: app.into(),
            memory: megabytes << 20,
            ..Load::default()
        }
    }

    #[test]
    fn the_app_that_grew_is_named_and_not_the_largest() {
        let mut alarm = Alarm::default();
        alarm.note(0.0, &[load("browser", 2_000), load("build", 100)]);
        let now = [load("browser", 2_050), load("build", 1_900)];
        assert_eq!(alarm.look(300.0, true, SIZE, &now), None, "it has to last");
        let blame = alarm.look(316.0, true, SIZE, &now).expect("somebody");
        assert_eq!(blame.app, "build");
        assert_eq!(blame.grew, Some((1_800 << 20, 316.0)));
        assert!(blame.text("Build", false).contains("the last 5 minutes"));
        assert!(blame.text("Build", true).contains("your settings say so"));
        assert_eq!(alarm.look(400.0, true, SIZE, &now), None, "once an hour");
        assert!(alarm.look(4_000.0, true, SIZE, &now).is_some());
    }

    #[test]
    fn a_new_app_counts_with_all_it_holds() {
        let mut alarm = Alarm::default();
        alarm.note(0.0, &[load("browser", 2_000)]);
        let now = [load("browser", 2_000), load("game", 3_000)];
        let _ = alarm.look(10.0, true, SIZE, &now);
        let blame = alarm.look(60.0, true, SIZE, &now).expect("the game");
        assert_eq!((blame.app.as_str(), blame.holds), ("game", 3_000 << 20));
    }

    #[test]
    fn without_a_clear_answer_nobody_is_blamed() {
        let mut alarm = Alarm::default();
        let many: Vec<Load> = (0..20).map(|i| load(&format!("app{i}"), 300)).collect();
        alarm.note(0.0, &many);
        let _ = alarm.look(1.0, true, SIZE, &many);
        assert_eq!(alarm.look(60.0, true, SIZE, &many), None);
        // The largest is told as the largest, not as one that grew.
        let mut one = many.clone();
        one.push(load("mail", 2_500));
        let mut alarm = Alarm::default();
        alarm.note(0.0, &one);
        let _ = alarm.look(1.0, true, SIZE, &one);
        let blame = alarm.look(60.0, true, SIZE, &one).expect("the largest");
        assert_eq!((blame.app.as_str(), blame.grew), ("mail", None));
        assert!(blame.text("Mail", false).contains("holds the most"));
    }

    #[test]
    fn windows_itself_is_not_blamed_and_a_short_peak_is_no_news() {
        let mut alarm = Alarm::default();
        let now = [load("memory compression", 4_000), load("svchost", 2_000)];
        let _ = alarm.look(0.0, true, SIZE, &now);
        assert_eq!(alarm.look(30.0, true, SIZE, &now), None);
        let app = [load("browser", 4_000)];
        let mut alarm = Alarm::default();
        for at in [0.0, 20.0, 40.0] {
            assert_eq!(alarm.look(at, true, SIZE, &app), None);
            assert_eq!(alarm.look(at + 10.0, false, SIZE, &app), None);
        }
    }

    #[test]
    fn the_list_of_the_past_stays_small() {
        let mut alarm = Alarm::default();
        for at in 0..5_000 {
            alarm.note(f64::from(at), &[load("browser", 100)]);
        }
        assert!(alarm.seen.len() <= 62, "{}", alarm.seen.len());
        assert!(Alarm::wants(200 << 20, 573e6) && !Alarm::wants(400 << 20, 573e6));
    }
}
