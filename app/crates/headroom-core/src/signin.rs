//! How long the rush after signing in takes: from the moment of signing in until the laptop is quiet. Measured at every
//! start, so that switching off a startup app can show whether it helped.

use crate::numbers::Number;

/// Where the times are kept. `a` is the moment.
pub const KIND: &str = "signin";
/// Headroom has to be there early enough, in seconds after signing in. Otherwise the rush may be over already.
pub const LATEST: f64 = 120.0;
/// Quiet for so long means that it is over, and not only a pause.
const HOLD: f64 = 20.0;
/// Longer than this it is no rush, but somebody at work.
pub const MOST: f64 = 600.0;
/// Between two looks. More means that the laptop slept.
const GAP: f64 = 30.0;
/// Starts before and after a change that make a comparison fair.
const FAIR: usize = 3;
/// How many starts are shown and compared.
const SHOWN: usize = 14;

/// Watches one start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rush {
    last: Option<f64>,
    quiet: Option<f64>,
    over: bool,
}

impl Rush {
    /// `since` is seconds since signing in, `busy` the share of the processor, `drive` that of the busiest drive.
    /// Tells the length once, when it is known.
    pub fn look(&mut self, since: f64, busy: Option<f64>, drive: Option<f64>) -> Option<f64> {
        if self.over {
            return None;
        }
        let first = self.last.is_none();
        let gap = self.last.map_or(0.0, |last| since - last);
        self.last = Some(since);
        if (first && since > LATEST) || !(0.0..=GAP).contains(&gap) {
            self.over = true;
            return None;
        }
        if since >= MOST {
            self.over = true;
            return Some(MOST);
        }
        // Without a reading nothing is known about this second.
        let calm = busy? < 0.35 && drive.unwrap_or(0.0) < 0.6;
        if !calm {
            self.quiet = None;
            return None;
        }
        let from = *self.quiet.get_or_insert(since);
        if since - from < HOLD {
            return None;
        }
        self.over = true;
        Some(from)
    }

    pub fn over(&self) -> bool {
        self.over
    }
}

pub fn number(at: u64, seconds: f64) -> Number {
    Number {
        kind: KIND.into(),
        a: format!("{at:012}"),
        b: String::new(),
        value: seconds,
        at,
    }
}

/// A startup app that the person switched.
#[derive(Clone, Debug, PartialEq)]
pub struct Turned {
    pub at: u64,
    pub name: String,
    pub on: bool,
}

/// "1 min 20 s"
pub fn time(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    match (whole / 60, whole % 60) {
        _ if seconds >= MOST => "10 min or more".into(),
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

/// The one in the middle, so a single slow start with an update does not decide.
fn middle(list: &[&Number]) -> Option<f64> {
    let mut all: Vec<f64> = list.iter().map(|n| n.value).collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// Moment and seconds of each start, the oldest first.
    pub starts: Vec<(u64, f64)>,
    /// What the newest change did. Empty if there is nothing fair to say.
    pub change: String,
}

pub fn told(all: &[Number], turned: &[Turned]) -> Told {
    let mut list: Vec<&Number> = all.iter().filter(|n| n.kind == KIND).collect();
    list.sort_by_key(|n| n.at);
    let from = list.len().saturating_sub(SHOWN);
    let starts = list.iter().skip(from).map(|n| (n.at, n.value)).collect();
    Told {
        starts,
        change: change(&list, turned).unwrap_or_default(),
    }
}

/// Compares the starts before and after the newest change that has enough of both.
fn change(list: &[&Number], turned: &[Turned]) -> Option<String> {
    // The places in the list between which something was switched, the newest first.
    let mut places: Vec<usize> = { turned.iter() }
        .map(|t| list.partition_point(|n| n.at < t.at))
        .collect();
    places.sort_unstable();
    places.dedup();
    let mut i = places.len();
    while i > 0 {
        i -= 1;
        let here = places[i];
        // Only the starts between the change before and the one after it, so that one change is judged at a time.
        let begin = if i == 0 { 0 } else { places[i - 1] };
        let end = places.get(i + 1).copied().unwrap_or(list.len());
        let (before, after) = (list.get(begin..here)?, list.get(here..end)?);
        if before.len() < FAIR || after.len() < FAIR {
            continue;
        }
        let (old, new) = (middle(before)?, middle(after)?);
        let done: Vec<&Turned> = { turned.iter() }
            .filter(|t| list.partition_point(|n| n.at < t.at) == here)
            .collect();
        let what = match done.as_slice() {
            [one] => format!(
                "{} was switched {}",
                one.name,
                if one.on { "on" } else { "off" }
            ),
            all => format!("{} startup apps were switched", all.len()),
        };
        let counts = format!("{} starts before, {} after", before.len(), after.len());
        let far = (old - new).abs();
        return Some(if far < 10.0 || far < old * 0.15 {
            format!(
                "Since {what} there is no clear difference: usually {} before and {} now ({counts}).",
                time(old),
                time(new)
            )
        } else {
            format!(
                "Since {what} the laptop is quiet {} {}: usually after {}, and after {} before the change ({counts}).",
                time(far.min(MOST - 1.0)),
                if new < old { "sooner" } else { "later" },
                time(new),
                time(old)
            )
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One look every second.
    fn run(busy: impl Fn(u32) -> f64, from: u32, to: u32) -> Option<f64> {
        let mut rush = Rush::default();
        (from..to).find_map(|s| rush.look(f64::from(s), Some(busy(s)), None))
    }

    #[test]
    fn the_rush_ends_where_the_quiet_begins() {
        assert_eq!(run(|s| if s < 90 { 0.9 } else { 0.1 }, 15, 700), Some(90.0));
        // Ten quiet seconds are only a pause.
        let pause = |s| {
            if (40..50).contains(&s) || s > 100 {
                0.1
            } else {
                0.8
            }
        };
        assert_eq!(run(pause, 15, 700), Some(101.0));
        assert_eq!(run(|_| 0.9, 15, 700), Some(MOST));
    }

    #[test]
    fn a_start_that_was_not_seen_from_the_beginning_does_not_count() {
        assert_eq!(run(|_| 0.1, 200, 900), None, "Headroom came too late");
        let mut rush = Rush::default();
        assert_eq!(rush.look(20.0, Some(0.9), None), None);
        assert_eq!(rush.look(4000.0, Some(0.1), None), None, "it slept");
        assert!(rush.over());
        let mut rush = Rush::default();
        assert!((20..100).all(|s| rush.look(f64::from(s), Some(0.1), Some(0.9)).is_none()));
    }

    fn starts(values: &[f64]) -> Vec<Number> {
        { values.iter().enumerate() }
            .map(|(i, v)| number(1000 * (i as u64 + 1), *v))
            .collect()
    }

    fn off(at: u64, name: &str) -> Turned {
        Turned {
            at,
            name: name.into(),
            on: false,
        }
    }

    #[test]
    fn a_change_is_judged_only_with_enough_starts_on_both_sides() {
        let all = starts(&[120.0, 130.0, 125.0, 60.0, 70.0, 65.0]);
        let told = told(&all, &[off(3500, "Sample chat")]);
        assert_eq!(told.starts.len(), 6);
        assert!(told.change.contains("Sample chat was switched off"));
        assert!(told.change.contains("1 min sooner"), "{}", told.change);
        assert!(
            super::told(&all, &[off(5500, "Sample chat")])
                .change
                .is_empty()
        );
        assert!(super::told(&all, &[]).change.is_empty());
    }

    #[test]
    fn little_differences_are_called_none() {
        let all = starts(&[60.0, 66.0, 62.0, 58.0, 61.0, 57.0]);
        let told = told(&all, &[off(3500, "Sample chat"), off(3600, "Sample music")]);
        assert!(
            told.change.contains("no clear difference"),
            "{}",
            told.change
        );
        assert!(told.change.contains("2 startup apps"));
    }

    #[test]
    fn times_read_naturally() {
        let texts = [45.4, 60.0, 80.0, MOST].map(time);
        assert_eq!(texts, ["45 s", "1 min", "1 min 20 s", "10 min or more"]);
    }
}
