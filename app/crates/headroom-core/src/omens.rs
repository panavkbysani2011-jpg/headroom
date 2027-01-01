//! Learns what comes before trouble on this laptop: "within a minute after this app opens, memory gets short".
//! Then room can be made before the app needs it. Names of apps and counts only.

use crate::{
    numbers::{Number, faded},
    smooth::Cause,
};
use std::collections::BTreeMap;

/// Trouble this many seconds after the start of an app is counted for it.
pub const AFTER: f64 = 60.0;
/// Seen fewer times, it may be chance.
const LEAST: f64 = 3.0;
/// It must happen at least this often, and this many times as often as after other apps.
const OFTEN: f64 = 0.5;
const MORE: f64 = 1.5;

/// How often an app was opened, and how often each kind of trouble followed. Old counts fade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Count {
    opened: f64,
    trouble: [f64; 4],
    at: u64,
}

impl Count {
    fn now(self, now: u64) -> Count {
        let worth = faded((1.0, self.at), now);
        Count {
            opened: self.opened * worth,
            trouble: self.trouble.map(|t| t * worth),
            at: now,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Omen {
    pub cause: Cause,
    /// Of ten starts, this many were followed by it. 0 to 1.
    pub chance: f64,
    pub times: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Omens {
    apps: BTreeMap<String, Count>,
    /// Apps that were just opened: when, and what followed so far.
    fresh: Vec<(String, f64, [bool; 4])>,
}

fn place(cause: Cause) -> usize {
    Cause::ALL.iter().position(|c| *c == cause).unwrap_or(0)
}

impl Omens {
    /// An app was started by the person. `now` is seconds since Headroom started, `clock` since 1970.
    pub fn opened(&mut self, app: &str, now: f64, clock: u64) {
        self.settle(now, clock);
        // An app that opens a second window is not a new start.
        if !self.fresh.iter().any(|(name, ..)| name == app) {
            self.fresh.push((app.into(), now, [false; 4]));
        }
    }

    /// Something was under pressure or felt.
    pub fn trouble(&mut self, cause: Cause, now: f64) {
        for (_, at, seen) in &mut self.fresh {
            // What was there already when the app started is not because of it.
            if now - *at > 1.0 && now - *at <= AFTER {
                seen[place(cause)] = true;
            }
        }
    }

    /// Counts the starts whose minute is over. True if something new was learned.
    pub fn settle(&mut self, now: f64, clock: u64) -> bool {
        let (over, still): (Vec<_>, Vec<_>) = std::mem::take(&mut self.fresh)
            .into_iter()
            .partition(|(_, at, _)| now - at > AFTER);
        self.fresh = still;
        for (app, _, seen) in &over {
            let mut count = self.apps.get(app).copied().unwrap_or_default().now(clock);
            count.opened += 1.0;
            for (sum, there) in count.trouble.iter_mut().zip(seen) {
                *sum += f64::from(u8::from(*there));
            }
            self.apps.insert(app.clone(), count);
        }
        !over.is_empty()
    }

    /// What will probably follow the start of this app.
    pub fn expects(&self, app: &str, clock: u64) -> Option<Omen> {
        let own = self.apps.get(app)?.now(clock);
        // Fading must not make three starts into 2.9.
        if own.opened < LEAST * 0.9 {
            return None;
        }
        let others = self
            .apps
            .iter()
            .filter(|(name, _)| *name != app)
            .map(|(_, c)| c.now(clock));
        let mut all = Count::default();
        for one in others {
            all.opened += one.opened;
            for (sum, more) in all.trouble.iter_mut().zip(one.trouble) {
                *sum += more;
            }
        }
        Cause::ALL
            .into_iter()
            .map(|cause| {
                let i = place(cause);
                // One start in four with trouble is assumed at first, so three of three is not yet certain.
                let chance = (own.trouble[i] + 0.25) / (own.opened + 1.0);
                let usual = (all.trouble[i] + 0.25) / (all.opened + 1.0);
                (cause, chance, usual)
            })
            .filter(|(_, chance, usual)| *chance >= OFTEN && *chance >= usual * MORE)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(cause, chance, _)| Omen {
                cause,
                chance,
                times: own.opened,
            })
    }

    /// Everything it expects, the surest first.
    pub fn all(&self, clock: u64) -> Vec<(String, Omen)> {
        let mut list: Vec<_> = self
            .apps
            .keys()
            .filter_map(|app| Some((app.clone(), self.expects(app, clock)?)))
            .collect();
        list.sort_by(|a, b| b.1.chance.total_cmp(&a.1.chance));
        list
    }

    pub fn numbers(&self, clock: u64) -> Vec<Number> {
        let mut all = Vec::new();
        for (app, count) in &self.apps {
            let count = count.now(clock);
            if count.opened < 0.3 {
                continue;
            }
            let mut put = |b: &str, value| {
                all.push(Number {
                    kind: "omen".into(),
                    a: app.clone(),
                    b: b.into(),
                    value,
                    at: clock,
                });
            };
            put("opened", count.opened);
            for cause in Cause::ALL {
                let times = count.trouble[place(cause)];
                if times > 0.0 {
                    put(cause.word(), times);
                }
            }
        }
        all
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let mut omens = Omens::default();
        for n in all.iter().filter(|n| n.value.is_finite() && n.value >= 0.0) {
            let count = omens.apps.entry(n.a.clone()).or_default();
            count.at = n.at;
            if n.b == "opened" {
                count.opened = n.value;
            } else if let Some(cause) = Cause::ALL.into_iter().find(|c| c.word() == n.b) {
                count.trouble[place(cause)] = n.value;
            }
        }
        omens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn learned() -> Omens {
        let mut omens = Omens::default();
        for day in 0..5 {
            let now = f64::from(day) * 1000.0;
            omens.opened("game", now, 0);
            omens.trouble(Cause::Memory, now + 20.0);
            omens.trouble(Cause::Memory, now + 21.0);
            omens.opened("notes", now + 300.0, 0);
            omens.settle(now + 500.0, 0);
        }
        omens
    }

    #[test]
    fn it_learns_which_app_brings_trouble() {
        let omens = learned();
        let omen = omens.expects("game", 0).expect("knows it");
        assert_eq!(omen.cause, Cause::Memory);
        assert!(omen.chance > 0.8 && omen.times == 5.0, "{omen:?}");
        assert_eq!(omens.expects("notes", 0), None);
        assert_eq!(omens.expects("never seen", 0), None);
        assert_eq!(omens.all(0).len(), 1);
    }

    #[test]
    fn trouble_that_is_always_there_belongs_to_no_app() {
        let mut omens = Omens::default();
        for i in 0..8 {
            let now = f64::from(i) * 500.0;
            omens.opened(if i % 2 == 0 { "a" } else { "b" }, now, 0);
            omens.trouble(Cause::Drive, now + 10.0);
            omens.settle(now + 100.0, 0);
        }
        assert_eq!(omens.expects("a", 0), None);
    }

    #[test]
    fn it_comes_back_from_the_drive_and_forgets_slowly() {
        let omens = learned();
        let back = Omens::from_numbers(&omens.numbers(0));
        assert_eq!(back.expects("game", 0), omens.expects("game", 0));
        let later = 60 * 86_400;
        assert_eq!(back.expects("game", later), None, "two months without it");
    }
}
