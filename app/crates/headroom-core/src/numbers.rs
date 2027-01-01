//! Small numbers that are remembered: habits, times, and one value a day. All kept in one table.

/// After this many days an old count weighs half.
const HALF: f64 = 14.0 * 86_400.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    pub kind: String,
    pub a: String,
    pub b: String,
    pub value: f64,
    /// Seconds since 1970.
    pub at: u64,
}

/// What a count is still worth now.
pub fn faded((value, at): (f64, u64), now: u64) -> f64 {
    value * 0.5_f64.powf(now.saturating_sub(at) as f64 / HALF)
}

/// How long an app takes from its start to its first window. New times weigh more, so a repaired laptop shows soon.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Opening {
    pub times: u32,
    /// Seconds.
    pub usual: f64,
}

impl Opening {
    pub fn with(self, seconds: f64) -> Self {
        let times = self.times.saturating_add(1);
        let weight = 1.0 / f64::from(times.min(5));
        Opening {
            times,
            usual: self.usual + weight * (seconds - self.usual),
        }
    }
}

/// What one day was like.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    /// Such as 2026-01-31.
    pub day: String,
    /// Free bytes on the Windows drive, the last value of the day.
    pub free: Option<f64>,
    pub stutters: f64,
    /// The usual share of memory in use.
    pub memory: Option<f64>,
    /// The share of the day in which memory was short.
    pub short: Option<f64>,
    /// Hours in which somebody was at the laptop, and the stutters of these hours.
    pub used: Option<(f64, f64)>,
    /// What the help gave on that day.
    pub gains: crate::growth::Gains,
}

/// Whether more memory would be felt here, from the days that are known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum More {
    NotKnown,
    /// The share of time in which memory was short.
    No(f64),
    Sometimes(f64),
    Yes(f64),
}

pub fn more_memory(days: &[Day]) -> More {
    let known: Vec<f64> = days.iter().filter_map(|d| d.short).collect();
    if known.len() < 3 {
        return More::NotKnown;
    }
    match known.iter().sum::<f64>() / known.len() as f64 {
        s if s < 0.02 => More::No(s),
        s if s < 0.10 => More::Sometimes(s),
        s => More::Yes(s),
    }
}

/// Puts the numbers of the days together, the oldest first.
pub fn days(all: &[Number]) -> Vec<Day> {
    let mut days: std::collections::BTreeMap<&str, (Day, f64, f64)> = Default::default();
    let mut short = std::collections::BTreeMap::new();
    for n in all.iter().filter(|n| n.kind == "day") {
        let (day, sum, looks) = days.entry(&n.b).or_default();
        match n.a.as_str() {
            "free" => day.free = Some(n.value),
            "stutters" => day.stutters = n.value,
            "memory" => *sum = n.value,
            "looks" => *looks = n.value,
            "used" => day.used.get_or_insert_default().0 = n.value / 3600.0,
            "felt" => day.used.get_or_insert_default().1 = n.value,
            "short" => {
                short.insert(n.b.as_str(), n.value);
            }
            word => day.gains.read(word, n.value),
        }
    }
    let one = |(name, (day, sum, looks)): (&str, (Day, f64, f64))| Day {
        day: name.into(),
        memory: (looks > 0.0).then(|| sum / looks),
        short: short
            .get(name)
            .filter(|_| looks > 0.0)
            .map(|s| (s / looks).min(1.0)),
        ..day
    };
    days.into_iter().map(one).collect()
}

/// Days until the drive is full, if free space goes on falling as in these days. None if it does not fall, or if
/// there are too few days to tell. The largest and the
/// smallest changes are left out, so one large download does not count.
pub fn full_in(days: &[Day]) -> Option<f64> {
    let free: Vec<(f64, f64)> = days
        .iter()
        .enumerate()
        .filter_map(|(i, d)| Some((i as f64, d.free?)))
        .collect();
    if free.len() < 5 {
        return None;
    }
    let mut steps: Vec<f64> = free
        .windows(2)
        .map(|w| (w[0].1 - w[1].1) / (w[1].0 - w[0].0))
        .collect();
    steps.sort_by(f64::total_cmp);
    let usual = &steps[steps.len() / 4..steps.len() - steps.len() / 4];
    let lost = usual.iter().sum::<f64>() / usual.len() as f64;
    (lost > 0.0).then(|| free.last().map_or(0.0, |f| f.1) / lost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_put_together_from_its_numbers() {
        let number = |a: &str, b: &str, value| Number {
            kind: "day".into(),
            a: a.into(),
            b: b.into(),
            value,
            at: 0,
        };
        let all = [
            number("free", "2026-01-06", 7.0),
            number("free", "2026-01-05", 9.0),
            number("memory", "2026-01-05", 30.0),
            number("looks", "2026-01-05", 60.0),
            number("stutters", "2026-01-05", 4.0),
            number("short", "2026-01-05", 3.0),
        ];
        let days = days(&all);
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].free, days[0].memory), (Some(9.0), Some(0.5)));
        assert_eq!((days[0].stutters, days[1].memory), (4.0, None));
        assert_eq!((days[0].short, days[1].short), (Some(0.05), None));
        assert_eq!(more_memory(&days), More::NotKnown);
        assert_eq!(
            more_memory(&vec![days[0].clone(); 5]),
            More::Sometimes(0.05)
        );
    }

    #[test]
    fn it_tells_when_the_drive_is_full() {
        let days = |free: &[f64]| -> Vec<Day> {
            free.iter()
                .map(|f| Day {
                    free: Some(*f),
                    ..Day::default()
                })
                .collect()
        };
        assert_eq!(
            full_in(&days(&[50.0, 48.0, 46.0, 44.0, 42.0, 40.0])),
            Some(20.0)
        );
        assert_eq!(full_in(&days(&[50.0, 48.0])), None, "too few days");
        assert_eq!(full_in(&days(&[40.0, 42.0, 44.0, 46.0, 48.0])), None);
        // One large download on a drive that does not fill up otherwise.
        assert_eq!(
            full_in(&days(&[90.0, 90.0, 90.0, 40.0, 40.0, 40.0, 40.0, 40.0])),
            None
        );
    }

    #[test]
    fn a_count_halves_in_two_weeks() {
        assert_eq!(faded((4.0, 0), 14 * 86_400), 2.0);
        assert_eq!(faded((4.0, 100), 0), 4.0, "a clock that was set back");
    }

    #[test]
    fn the_usual_time_follows_a_change() {
        let mut opening = Opening::default();
        for _ in 0..10 {
            opening = opening.with(8.0);
        }
        assert_eq!((opening.times, opening.usual), (10, 8.0));
        for _ in 0..10 {
            opening = opening.with(2.0);
        }
        assert!(opening.usual < 3.0);
    }
}
