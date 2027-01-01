//! Without the charger, apps in the background run in the economical way of the processor ("efficiency mode" in the Task
//! Manager). Every fourth ten minutes they do not, so that the watts of both can be compared on this very laptop.

use crate::{auto::Load, numbers::Number};

/// Seconds until it is decided anew whether to save.
const ROUND: f64 = 600.0;
/// The battery tells an average of the last minute or so, so the start of a round says nothing about it.
const SETTLES: f64 = 90.0;
/// An app that was used just now may be used again at once.
const AWAY: f64 = 120.0;
/// Share of the whole processor. Less than this costs next to nothing, so there is nothing to spare either.
const WORKS: f64 = 0.004;
const MOST: usize = 8;
/// Readings of each kind, one a minute, before anything is said about it.
const ENOUGH: f64 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Saving {
    /// When the charger was pulled out.
    since: Option<f64>,
    /// How many readings, and the sum of their watts.
    with: (f64, f64),
    without: (f64, f64),
}

impl Saving {
    /// True if apps should save power now. `plugged` is None if Windows does not say, and then nothing is done.
    pub fn now(&mut self, time: f64, plugged: Option<bool>) -> bool {
        if plugged != Some(false) {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(time);
        ((time - since) / ROUND) as u64 % 4 != 3
    }

    /// `any`: there is an app that saves, or would save now.
    pub fn read(&mut self, time: f64, watts: f64, any: bool) {
        let Some(since) = self
            .since
            .filter(|_| any && watts.is_finite() && watts > 0.0)
        else {
            return;
        };
        let past = time - since;
        if past % ROUND < SETTLES {
            return;
        }
        let one = if (past / ROUND) as u64 % 4 == 3 {
            &mut self.without
        } else {
            &mut self.with
        };
        *one = (one.0 + 1.0, one.1 + watts);
        // Old readings fade, because apps and batteries change.
        if one.0 > 600.0 {
            *one = (one.0 / 2.0, one.1 / 2.0);
        }
    }

    /// Watts with and without. None until there is enough of both.
    pub fn told(&self) -> Option<(f64, f64)> {
        let mean = |(n, sum): (f64, f64)| (n >= ENOUGH).then(|| sum / n);
        mean(self.with).zip(mean(self.without))
    }

    pub fn numbers(&self, at: u64) -> Vec<Number> {
        let all = [
            ("with", self.with.0),
            ("with watts", self.with.1),
            ("without", self.without.0),
            ("without watts", self.without.1),
        ];
        all.map(|(a, value)| Number {
            kind: "saving".into(),
            a: a.into(),
            b: String::new(),
            value,
            at,
        })
        .into()
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let value = |name: &str| {
            let found = all.iter().find(|n| n.a == name).map(|n| n.value);
            found.filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0)
        };
        Saving {
            since: None,
            with: (value("with"), value("with watts")),
            without: (value("without"), value("without watts")),
        }
    }
}

/// Apps in the background that really use the processor, the busiest first.
pub fn savers(loads: &[Load], keep: &[String]) -> Vec<String> {
    let mut list: Vec<&Load> = loads
        .iter()
        .filter(|l| l.away >= AWAY && l.processor >= WORKS && !keep.contains(&l.app))
        .collect();
    list.sort_by(|a, b| b.processor.total_cmp(&a.processor));
    list.truncate(MOST);
    list.into_iter().map(|l| l.app.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_saves_only_without_the_charger_and_leaves_every_fourth_round_out() {
        let mut saving = Saving::default();
        assert!(!saving.now(0.0, Some(true)) && !saving.now(1.0, None));
        let rounds: Vec<bool> = (0..8)
            .map(|round| saving.now(100.0 + f64::from(round) * ROUND, Some(false)))
            .collect();
        assert_eq!(rounds, [true, true, true, false, true, true, true, false]);
        assert!(!saving.now(9000.0, Some(true)));
        assert!(saving.now(9001.0, Some(false)), "it starts anew");
    }

    #[test]
    fn it_says_nothing_before_it_has_measured_enough_of_both() {
        let mut saving = Saving::default();
        let minutes = |saving: &mut Saving, from: u32, to: u32| {
            for minute in from..to {
                let time = f64::from(minute) * 60.0;
                let on = saving.now(time, Some(false));
                // The first minutes of a round still show the round before.
                let fresh = time % ROUND < SETTLES;
                saving.read(
                    time,
                    if fresh {
                        99.0
                    } else if on {
                        6.0
                    } else {
                        7.5
                    },
                    true,
                );
            }
        };
        minutes(&mut saving, 0, 60);
        assert_eq!(saving.told(), None);
        minutes(&mut saving, 60, 200);
        assert_eq!(saving.told(), Some((6.0, 7.5)));
        let kept = Saving::from_numbers(&saving.numbers(5));
        assert_eq!(kept.told(), saving.told());
        // Nothing to save, or no reading.
        let old = saving;
        saving.read(300.0, 5.0, false);
        saving.read(300.0, f64::NAN, true);
        assert_eq!(saving, old);
    }

    #[test]
    fn only_apps_that_work_behind_the_others_save() {
        let load = |app: &str, processor, away| Load {
            app: app.into(),
            processor,
            away,
            ..Load::default()
        };
        let loads = [
            load("editor", 0.3, 0.0),
            load("just left", 0.2, 30.0),
            load("asleep", 0.001, 900.0),
            load("sync", 0.02, 900.0),
            load("browser", 0.1, 900.0),
            load("wanted", 0.4, 900.0),
        ];
        assert_eq!(savers(&loads, &["wanted".into()]), ["browser", "sync"]);
    }
}
