//! Windows can promise its apps only so much memory: what is built in, and a file on the drive. When all of it is given
//! away, the next app that asks for a little gets a no, and most apps end at once then. This says when that is near, and
//! which app takes the rest.

use crate::auto::{GROWS, Load};

/// Where Windows stands: how much it may still promise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Enough,
    /// Not enough to let go of what was stopped, and no reason to stop something.
    Little,
    /// The next app that takes much may be the last one.
    AlmostNothing,
}

pub fn left(given: u64, most: u64) -> Left {
    let left = most.saturating_sub(given) as f64;
    // A share on large laptops. On small ones a browser alone asks for half a gigabyte at once.
    let room = (most as f64 * 0.06).max(700e6);
    if left < room {
        Left::AlmostNothing
    } else if left < room * 1.5 {
        Left::Little
    } else {
        Left::Enough
    }
}

/// The apps that take more and more, the fastest first. `before` and `now` are what was promised to each.
pub fn takers(before: &[(String, u64)], now: &[(String, u64)], seconds: f64) -> Vec<String> {
    // Too close together says nothing, too far apart is another time.
    if !(0.5..=15.0).contains(&seconds) {
        return Vec::new();
    }
    let mut list: Vec<(f64, &String)> = { now.iter() }
        .filter_map(|(app, bytes)| {
            // An app that has just started takes all of it now.
            let old = before
                .iter()
                .find(|(name, _)| name == app)
                .map_or(0, |b| b.1);
            let grows = (*bytes as f64 - old as f64) / seconds;
            (grows >= GROWS).then_some((grows, app))
        })
        .collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    list.into_iter().map(|(_, app)| app.clone()).collect()
}

/// Below this a build is not the reason why memory is short.
const LARGE: u64 = 700 << 20;
/// Seconds without a key or the mouse after which a build may go on.
pub const AWAY: u64 = 120;

/// The build that has to wait while somebody uses the laptop: the largest one, when memory is all but full. A build can
/// stand still without losing anything. `tight` is the free memory below which this laptop is short of it.
pub fn build_to_wait<'a>(
    loads: &'a [Load],
    builds: &[String],
    free: u64,
    tight: f64,
    idle: u64,
) -> Option<&'a str> {
    if idle >= AWAY || free as f64 > tight {
        return None;
    }
    let large = { loads.iter() }.filter(|l| l.memory >= LARGE && builds.contains(&l.app));
    large.max_by_key(|l| l.memory).map(|l| l.app.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_waits_only_while_somebody_is_there_and_memory_is_short() {
        let load = |app: &str, memory: u64| Load {
            app: app.into(),
            processor: 0.2,
            traffic: 0.0,
            memory,
            grows: 0.0,
            away: 900.0,
        };
        let loads = [
            load("browser", 5 * GIB),
            load("linker", GIB),
            load("compiler", 4 * GIB),
        ];
        let builds = ["linker".to_string(), "compiler".into()];
        let wait = |free, idle| build_to_wait(&loads, &builds, free, 1e9, idle);
        assert_eq!(wait(300 << 20, 0), Some("compiler"));
        assert_eq!(wait(2 * GIB, 0), None, "there is room");
        assert_eq!(wait(300 << 20, AWAY), None, "nobody is there");
        assert_eq!(build_to_wait(&loads, &[], 300 << 20, 1e9, 0), None);
        let small = [load("compiler", 100 << 20)];
        assert_eq!(build_to_wait(&small, &builds, 300 << 20, 1e9, 0), None);
    }

    const GIB: u64 = 1 << 30;

    #[test]
    fn it_is_seen_before_nothing_is_left() {
        assert_eq!(left(10 * GIB, 20 * GIB), Left::Enough);
        assert_eq!(left(19 * GIB, 20 * GIB), Left::AlmostNothing);
        assert_eq!(left(18 * GIB + GIB / 2, 20 * GIB), Left::Little);
        // A small laptop needs the same room for one browser.
        assert_eq!(left(5 * GIB + GIB / 2, 6 * GIB), Left::AlmostNothing);
        assert_eq!(left(7 * GIB, 6 * GIB), Left::AlmostNothing);
    }

    #[test]
    fn only_who_takes_more_and_more_is_named() {
        let list = |notes: u64, compiler: u64| {
            vec![
                ("large".to_string(), 6 * GIB),
                ("notes".into(), notes),
                ("compiler".into(), compiler),
            ]
        };
        let (before, now) = (list(GIB, GIB), list(GIB + (60 << 20), GIB + (400 << 20)));
        assert_eq!(takers(&before, &now, 2.0), ["compiler", "notes"]);
        assert_eq!(takers(&before, &now, 10.0), ["compiler"]);
        assert!(takers(&before, &now, 60.0).is_empty(), "too long ago");
        assert!(
            takers(&before, &before, 2.0).is_empty(),
            "large is no reason"
        );
    }
}
