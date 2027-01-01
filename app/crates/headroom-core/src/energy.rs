//! Who uses the power. The processor tells how much it takes, and the work of each app tells whose part it is. What it
//! takes with nothing to do belongs to nobody. An estimate, and called so.

use crate::{aware::Seen, plain_name};
use std::collections::{BTreeMap, HashMap};

/// Longer between two looks was sleep.
const LONGEST: f64 = 600.0;
/// Before this everything is only the start of something.
const LEAST: f64 = 120.0;

/// What is known at one moment, in watts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub plugged: bool,
    /// The processor chip, on average since the last look.
    pub chip: Option<f64>,
    /// What leaves the battery.
    pub drain: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Part {
    /// Watts of the chip times its share of the work, summed over the seconds.
    of_chip: f64,
    /// Its share alone, so that the power of an idle chip can be taken out at the end.
    share: f64,
}

/// Work by number and start of the process.
type Work = HashMap<(u32, u64), u64>;

#[derive(Debug, Default)]
pub struct Energy {
    before: Option<(f64, Work)>,
    plugged: bool,
    seconds: f64,
    chip: f64,
    /// Watt seconds and the seconds they were seen in.
    drain: (f64, f64),
    /// The least the chip ever took here.
    idle: Option<f64>,
    parts: BTreeMap<String, Part>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub plugged: bool,
    pub seconds: f64,
    /// Watts on average.
    pub chip: f64,
    pub idle: f64,
    pub drain: Option<f64>,
    /// Watts on average, the most first.
    pub apps: Vec<(String, f64)>,
}

impl Told {
    /// Minutes of battery that this many watts cost in that time.
    pub fn minutes(&self, watts: f64) -> Option<f64> {
        let drain = self.drain.filter(|d| *d >= 1.0 && !self.plugged)?;
        Some(watts / drain * self.seconds / 60.0)
    }
}

impl Energy {
    /// Called about once a minute. Starts again whenever the charger comes or goes.
    pub fn look(&mut self, now: f64, seen: &[Seen], power: Now) {
        let new: Work = seen
            .iter()
            .map(|p| ((p.pid, p.started), p.cpu_time))
            .collect();
        let before = self.before.take();
        if self.plugged != power.plugged {
            *self = Energy {
                idle: self.idle,
                plugged: power.plugged,
                ..Energy::default()
            };
        } else if let Some((then, old)) = before {
            let time = now - then;
            if let Some(chip) = power.chip.filter(|_| time > 0.0 && time <= LONGEST) {
                self.add(time, chip, seen, &old);
                if let Some(drain) = power.drain.filter(|d| *d > 0.0) {
                    self.drain = (self.drain.0 + drain * time, self.drain.1 + time);
                }
            }
        }
        self.before = Some((now, new));
    }

    fn add(&mut self, time: f64, chip: f64, seen: &[Seen], old: &Work) {
        let mut works: BTreeMap<String, f64> = BTreeMap::new();
        for p in seen {
            let was = old.get(&(p.pid, p.started)).copied().unwrap_or(0);
            let more = p.cpu_time.saturating_sub(was) as f64;
            if more > 0.0 {
                *works.entry(plain_name(&p.app)).or_default() += more;
            }
        }
        let all: f64 = works.values().sum();
        if all <= 0.0 {
            return;
        }
        self.idle = Some(self.idle.map_or(chip, |least| least.min(chip)));
        self.seconds += time;
        self.chip += chip * time;
        for (app, work) in works {
            let part = self.parts.entry(app).or_default();
            part.of_chip += chip * time * work / all;
            part.share += time * work / all;
        }
    }

    /// Nothing before two minutes are known, or if this laptop does not measure its processor.
    pub fn told(&self) -> Option<Told> {
        if self.seconds < LEAST {
            return None;
        }
        let idle = self.idle.unwrap_or(0.0);
        let mut apps: Vec<(String, f64)> = { self.parts.iter() }
            .map(|(app, p)| {
                let watts = (p.of_chip - idle * p.share).max(0.0) / self.seconds;
                (app.clone(), watts)
            })
            // Less than this is nothing a battery would notice.
            .filter(|(_, watts)| *watts >= 0.02)
            .collect();
        apps.sort_by(|a, b| b.1.total_cmp(&a.1));
        Some(Told {
            plugged: self.plugged,
            seconds: self.seconds,
            chip: self.chip / self.seconds,
            idle,
            drain: (self.drain.1 > 0.0).then(|| self.drain.0 / self.drain.1),
            apps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(app: &str, pid: u32, seconds: f64) -> Seen {
        Seen {
            pid,
            app: app.into(),
            cpu_time: (seconds * 1e7) as u64,
            ..Seen::default()
        }
    }

    fn power(plugged: bool, chip: f64) -> Now {
        Now {
            plugged,
            chip: Some(chip),
            drain: (!plugged).then_some(10.0),
        }
    }

    #[test]
    fn the_work_of_each_app_says_whose_power_it_was() {
        let mut energy = Energy::default();
        // Unplugged at the first look, so everything starts there.
        energy.look(0.0, &[], power(false, 9.0));
        energy.look(
            0.0,
            &[seen("game", 1, 5.0), seen("mail", 2, 5.0)],
            power(false, 9.0),
        );
        // A quiet minute shows what the chip takes for nobody.
        energy.look(
            60.0,
            &[seen("game", 1, 5.3), seen("mail", 2, 5.1)],
            power(false, 2.0),
        );
        assert_eq!(energy.told(), None, "one minute says little");
        for minute in 2..=11 {
            let at = f64::from(minute);
            let list = [
                seen("game", 1, 5.3 + (at - 1.0) * 30.0),
                seen("mail", 2, 5.1 + (at - 1.0) * 10.0),
            ];
            energy.look(at * 60.0, &list, power(false, 10.0));
        }
        let told = energy.told().expect("eleven minutes");
        assert_eq!(told.idle, 2.0);
        assert_eq!(told.apps.len(), 2);
        // Ten of eleven minutes at eight watts above the idle chip, three quarters of it for the game.
        let expected = 8.0 * 0.75 * 10.0 / 11.0;
        assert!((told.apps[0].1 - expected).abs() < 0.01, "{told:?}");
        let sum: f64 = told.apps.iter().map(|a| a.1).sum();
        assert!(
            (sum + told.idle - told.chip).abs() < 0.01,
            "nothing is lost"
        );
        // Eleven minutes at ten watts: 5.45 watts are six of them.
        let minutes = told.minutes(told.apps[0].1).expect("on battery");
        assert!((minutes - 6.0).abs() < 0.01, "{minutes}");
    }

    #[test]
    fn the_charger_starts_it_again_and_sleep_does_not_count() {
        let mut energy = Energy {
            plugged: true,
            ..Energy::default()
        };
        for minute in 0..5 {
            let at = f64::from(minute);
            energy.look(at * 60.0, &[seen("game", 1, at)], power(true, 5.0));
        }
        let told = energy.told().expect("four minutes");
        assert_eq!((told.seconds, told.minutes(1.0)), (240.0, None));
        energy.look(9000.0, &[seen("game", 1, 9.0)], power(true, 5.0));
        assert_eq!(energy.told().expect("still").seconds, 240.0);
        energy.look(9060.0, &[seen("game", 1, 9.0)], power(false, 5.0));
        assert_eq!(energy.told(), None);
        let blind = Now::default();
        energy.look(9120.0, &[seen("game", 1, 19.0)], blind);
        energy.look(9620.0, &[seen("game", 1, 29.0)], blind);
        assert_eq!(energy.told(), None, "this laptop does not measure it");
    }
}
