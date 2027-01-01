//! Notices what is usually there and is not any more: a backup, a cloud app or a protection that stopped quietly.
//! Uses the record of each day. No list of names, so it works for any app.

use crate::{numbers::Number, today::KIND};
use std::collections::{BTreeMap, BTreeSet};

/// Days on which it must have run before anybody can call it usual.
const USUAL: usize = 7;
const SHARE: f64 = 0.85;
/// Days without it. One can be chance.
const GONE: usize = 2;
/// After this the person knows, or does not care.
const LATEST: usize = 14;
/// Seconds in front on one day. Apps that people open themselves come and go as people like.
const FRONT: f64 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub app: String,
    /// The last day on which it ran, such as 2026-01-31.
    pub last: String,
    /// Days the laptop was used since then.
    pub days: usize,
    /// It ran on so many of so many days before.
    pub usual: (usize, usize),
}

/// `numbers` are all of the kind `today::KIND`. Today does not count, because it is not over.
pub fn missing(numbers: &[Number], today: &str) -> Vec<Missing> {
    let past = || numbers.iter().filter(|n| n.b.as_str() < today);
    let days: BTreeSet<&str> = past().map(|n| n.b.as_str()).collect();
    let days: Vec<&str> = days.into_iter().collect();
    let still: BTreeSet<&str> = { numbers.iter() }
        .filter(|n| n.b == today)
        .map(|n| n.a.as_str())
        .collect();
    let mut apps: BTreeMap<&str, (BTreeSet<&str>, f64)> = BTreeMap::new();
    for n in past().filter(|n| n.kind.starts_with(KIND)) {
        let one = apps.entry(n.a.as_str()).or_default();
        one.0.insert(n.b.as_str());
        if n.kind.ends_with("front") {
            one.1 = one.1.max(n.value);
        }
    }
    let mut found: Vec<Missing> = apps
        .into_iter()
        .filter(|(app, (_, front))| *front < FRONT && !still.contains(app))
        .filter_map(|(app, (ran, _))| {
            let (first, last) = (*ran.first()?, *ran.last()?);
            let gone = days.iter().filter(|d| **d > last).count();
            let before = days.iter().filter(|d| **d >= first && **d <= last).count();
            let usual = ran.len() >= USUAL && ran.len() as f64 >= SHARE * before as f64;
            (usual && (GONE..=LATEST).contains(&gone)).then(|| Missing {
                app: app.into(),
                last: last.into(),
                days: gone,
                usual: (ran.len(), before),
            })
        })
        .collect();
    found.sort_by_key(|m| std::cmp::Reverse(m.usual.0));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(app: &str, days: impl IntoIterator<Item = u32>, front: f64) -> Vec<Number> {
        days.into_iter()
            .flat_map(|d| {
                [("work", 5.0), ("front", front)].map(|(what, value)| Number {
                    kind: format!("{KIND}{what}"),
                    a: app.into(),
                    b: format!("2026-03-{d:02}"),
                    value,
                    at: 0,
                })
            })
            .collect()
    }

    #[test]
    fn a_quiet_helper_that_stopped_is_noticed() {
        let mut all = ran("editor", 1..=20, 900.0);
        all.extend(ran("backup", 1..=15, 0.0));
        all.extend(ran("sync", (1..=15).filter(|d| *d != 4), 0.0));
        // Opened by hand until it was not needed any more.
        all.extend(ran("game", 1..=15, 3000.0));
        // Only now and then.
        all.extend(ran("updater", [1, 5, 9, 12, 13, 14, 15], 0.0));
        all.extend(ran("new", 13..=15, 0.0));
        let found = missing(&all, "2026-03-20");
        let names: Vec<&str> = found.iter().map(|m| m.app.as_str()).collect();
        assert_eq!(names, ["backup", "sync"]);
        assert_eq!(found[0].last, "2026-03-15");
        assert_eq!((found[0].days, found[1].usual), (4, (14, 15)));
    }

    #[test]
    fn one_day_is_chance_and_back_again_is_fine() {
        let mut all = ran("editor", 1..=20, 900.0);
        all.extend(ran("backup", 1..=18, 0.0));
        assert!(missing(&all, "2026-03-20").is_empty(), "one day only");
        all.retain(|n| n.a != "backup");
        all.extend(ran("backup", 1..=12, 0.0));
        assert_eq!(missing(&all, "2026-03-20").len(), 1);
        all.extend(ran("backup", [20], 0.0));
        assert!(
            missing(&all, "2026-03-20").is_empty(),
            "it runs again today"
        );
        assert!(missing(&[], "2026-03-20").is_empty());
    }

    #[test]
    fn days_on_which_the_laptop_was_off_do_not_count() {
        let mut all = ran("editor", (1..=10).chain(25..=26), 900.0);
        all.extend(ran("backup", 1..=10, 0.0));
        let found = missing(&all, "2026-03-27");
        assert_eq!(found[0].days, 2);
    }
}
