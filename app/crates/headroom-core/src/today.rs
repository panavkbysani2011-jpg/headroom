//! What every app did today and in the last days: how long the processor worked for it, what it read and wrote, and how
//! long the person used it. Names of apps and sums only.

use crate::{aware::Seen, numbers::Number, plain_name};
use std::collections::{BTreeMap, HashMap};

pub const KIND: &str = "did-";
/// Nobody uses one app longer without a pause between two looks, so more was sleep.
const LONGEST: f64 = 600.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    pub app: String,
    /// Seconds that one processor would have worked for it.
    pub work: f64,
    /// Bytes read and written.
    pub traffic: f64,
    /// Seconds in front.
    pub front: f64,
}

/// Work and bytes, by number and start of the process.
type Counts = HashMap<(u32, u64), (u64, u64)>;

/// Collects between two savings.
#[derive(Debug, Default)]
pub struct Ledger {
    /// Work and bytes of every process at the last look.
    before: Option<(f64, Counts)>,
    fresh: BTreeMap<String, Did>,
}

impl Ledger {
    /// Called about once a minute. `front` is the app in front, or `None` while nobody is there.
    pub fn look(&mut self, now: f64, seen: &[Seen], front: Option<&str>) {
        let new: HashMap<_, _> = seen
            .iter()
            .map(|p| ((p.pid, p.started), (p.cpu_time, p.bytes)))
            .collect();
        if let Some((then, old)) = self.before.take() {
            for p in seen {
                // A program that started since then is counted from its beginning.
                let (work, bytes) = old.get(&(p.pid, p.started)).copied().unwrap_or((0, 0));
                let work = p.cpu_time.saturating_sub(work) as f64 / 1e7;
                let traffic = p.bytes.saturating_sub(bytes) as f64;
                if work > 0.0 || traffic > 0.0 {
                    let one = self.one(&plain_name(&p.app));
                    one.work += work;
                    one.traffic += traffic;
                }
            }
            let time = now - then;
            if let Some(front) = front.filter(|_| time > 0.0 && time <= LONGEST) {
                self.one(front).front += time;
            }
        }
        self.before = Some((now, new));
    }

    fn one(&mut self, app: &str) -> &mut Did {
        self.fresh.entry(app.into()).or_insert_with(|| Did {
            app: app.into(),
            ..Did::default()
        })
    }

    /// What is new since the last saving, to be added to the numbers of that day.
    pub fn take(&mut self, day: &str, clock: u64) -> Vec<Number> {
        let mut all = Vec::new();
        for (app, did) in std::mem::take(&mut self.fresh) {
            // Hundreds of small helpers that did nothing worth a line.
            if did.work < 0.5 && did.traffic < 5e6 && did.front < 1.0 {
                continue;
            }
            for (what, value) in [
                ("work", did.work),
                ("traffic", did.traffic),
                ("front", did.front),
            ] {
                if value > 0.0 {
                    all.push(Number {
                        kind: format!("{KIND}{what}"),
                        a: app.clone(),
                        b: day.into(),
                        value,
                        at: clock,
                    });
                }
            }
        }
        all
    }

    /// The sums of these days, with what was not saved yet if `today` is one of them. The hardest worker first.
    pub fn sums(&self, saved: &[Number], from: &str, today: &str) -> Vec<Did> {
        let mut all: BTreeMap<String, Did> = BTreeMap::new();
        if today >= from {
            all.extend(
                self.fresh
                    .iter()
                    .map(|(app, did)| (app.clone(), did.clone())),
            );
        }
        for n in saved.iter().filter(|n| n.b.as_str() >= from) {
            let one = all.entry(n.a.clone()).or_insert_with(|| Did {
                app: n.a.clone(),
                ..Did::default()
            });
            match n.kind.strip_prefix(KIND) {
                Some("work") => one.work += n.value,
                Some("traffic") => one.traffic += n.value,
                Some("front") => one.front += n.value,
                _ => {}
            }
        }
        let mut list: Vec<Did> = all.into_values().collect();
        list.sort_by(|a, b| b.work.total_cmp(&a.work));
        list
    }
}

/// The day this many days earlier, both such as 2026-01-31.
pub fn days_before(day: &str, back: i64) -> Option<String> {
    let mut parts = day.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    // Days since 1 March of year 0, because leap days are then at the end of a year.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let all = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - back;
    let mut year = all * 400 / 146_097 + 1;
    let start = |y: i64| y * 365 + y / 4 - y / 100 + y / 400;
    while start(year) > all {
        year -= 1;
    }
    let rest = all - start(year);
    let month = (rest * 5 + 2) / 153;
    let day = rest - (month * 153 + 2) / 5 + 1;
    let (year, month) = if month < 10 {
        (year, month + 3)
    } else {
        (year + 1, month - 9)
    };
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Seconds that the clock on the wall is ahead of the world clock, less than zero in the west. `wall` is such as
/// "2026-12-27 19:30". In steps of 15 minutes, because that is how time zones differ.
pub fn ahead(now: u64, wall: &str) -> i64 {
    let gap = crate::records::seconds(&format!("{wall}:00")).map_or(0, |w| w as i64 - now as i64);
    (gap as f64 / 900.0).round() as i64 * 900
}

/// The day of a moment on the clock on the wall, such as "2026-12-28".
pub fn date(at: u64, ahead: i64) -> String {
    let days = (at as i64 + ahead).div_euclid(86_400) + 719_468;
    // Counted from the first of March, so the day that only some years have is the last one.
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let month = (5 * rest + 2) / 153;
    let date = rest - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{date:02}")
}

#[cfg(test)]
#[test]
fn a_moment_has_the_right_date() {
    for text in [
        "1970-01-01",
        "2024-02-29",
        "2024-03-01",
        "2026-12-28",
        "2100-03-01",
    ] {
        let at = crate::records::seconds(&format!("{text} 12:00:00")).expect("a time");
        assert_eq!(date(at, 0), text);
        assert_eq!(date(at, 3_600 * 11), text);
        assert_ne!(date(at, 3_600 * 13), text);
    }
}

/// "2 h 5 min", "3 min", "20 s"
pub fn time_text(seconds: f64) -> String {
    match seconds {
        s if s < 60.0 => format!("{s:.0} s"),
        s if s < 3570.0 => format!("{:.0} min", s / 60.0),
        s => {
            let minutes = (s / 60.0).round();
            format!(
                "{:.0} h {:.0} min",
                (minutes / 60.0).floor(),
                minutes % 60.0
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wall_clock_may_be_ahead_or_behind() {
        // 2026-03-04 10:00:00 in Greenwich.
        let now = 1_772_618_400;
        assert_eq!(ahead(now, "2026-03-04 13:00"), 3 * 3600);
        assert_eq!(ahead(now, "2026-03-04 05:00"), -5 * 3600);
        assert_eq!(ahead(now, "2026-03-03 23:00"), -11 * 3600);
        assert_eq!(ahead(now, "?"), 0);
    }

    fn seen(pid: u32, app: &str, seconds: u64, bytes: u64) -> Seen {
        Seen {
            pid,
            app: app.into(),
            started: 1,
            cpu_time: seconds * 10_000_000,
            bytes,
            ..Seen::default()
        }
    }

    #[test]
    fn it_adds_up_what_was_done_between_two_looks() {
        let mut ledger = Ledger::default();
        ledger.look(0.0, &[seen(1, "Game.exe", 500, 7)], Some("game"));
        assert!(
            ledger.sums(&[], "", "2026-01-05").is_empty(),
            "what was before does not count"
        );
        ledger.look(
            60.0,
            &[
                seen(1, "Game.exe", 530, 1_000_007),
                seen(2, "Game.exe", 4, 0),
                seen(3, "tool.exe", 9, 0),
            ],
            Some("game"),
        );
        let list = ledger.sums(&[], "2026-01-05", "2026-01-05");
        assert_eq!(list[0].app, "game");
        assert_eq!(
            (list[0].work, list[0].traffic, list[0].front),
            (34.0, 1e6, 60.0)
        );
        assert_eq!((list[1].app.as_str(), list[1].front), ("tool", 0.0));

        let saved = ledger.take("2026-01-05", 9);
        assert!(ledger.sums(&[], "", "2026-01-05").is_empty(), "taken");
        ledger.look(70.0, &[seen(1, "Game.exe", 540, 1_000_007)], None);
        let list = ledger.sums(&saved, "2026-01-05", "2026-01-06");
        assert_eq!((list[0].work, list[0].front), (44.0, 60.0));
        assert_eq!(
            ledger.sums(&saved, "2026-01-06", "2026-01-06")[0].work,
            10.0
        );
    }

    #[test]
    fn sleep_is_not_time_in_front() {
        let mut ledger = Ledger::default();
        ledger.look(0.0, &[seen(1, "a", 1, 0)], Some("a"));
        ledger.look(30_000.0, &[seen(1, "a", 3, 0)], Some("a"));
        let list = ledger.sums(&[], "", "x");
        assert_eq!((list[0].work, list[0].front), (2.0, 0.0));
    }

    #[test]
    fn a_week_before_is_found_in_every_month() {
        for (day, back, then) in [
            ("2026-12-25", 6, "2026-12-19"),
            ("2026-01-03", 6, "2025-12-28"),
            ("2024-03-01", 1, "2024-02-29"),
            ("2026-03-01", 1, "2026-02-28"),
            ("2026-03-01", 0, "2026-03-01"),
            ("2025-12-31", 365, "2024-12-31"),
        ] {
            assert_eq!(days_before(day, back).as_deref(), Some(then));
        }
        assert_eq!(days_before("today", 1), None);
    }

    #[test]
    fn times_are_short_to_read() {
        assert_eq!(time_text(20.4), "20 s");
        assert_eq!(time_text(200.0), "3 min");
        assert_eq!(time_text(7_500.0), "2 h 5 min");
        assert_eq!(time_text(3_599.0), "1 h 0 min");
    }
}
