//! What the help adds up to, day by day, so that a person can see it grow (or not). Every number here was counted or
//! measured on this laptop. What was never measured is said to be not known, and never shown as nothing.

use crate::{numbers::Day, size_text};

/// Days in the picture.
pub const SHOWN: usize = 30;
/// Hours of use before a rate is worth a word.
const HOURS: f64 = 3.0;
/// Guesses before their share is worth a word.
const GUESSES: f64 = 20.0;

/// One thing that is counted for each day. Kept as words, so the file on the drive stays readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    /// Seconds nobody had to wait, because the app was open already.
    Spared,
    /// Bytes that came free by themselves.
    Freed,
    /// Watt hours that the battery kept, measured against the time without saving.
    Energy,
    /// Guesses of the next app, how many were right, and how many a plain rule would have had.
    Guessed,
    Right,
    Plain,
    /// Warnings of the lag model that could be judged, and how many of them were right.
    Warned,
    Came,
    /// Seconds with the charger in, seconds of them with a battery that was full, and seconds that were hot.
    Plugged,
    Full,
    Hot,
}

impl Gain {
    pub const ALL: [Gain; 11] = [
        Gain::Spared,
        Gain::Freed,
        Gain::Energy,
        Gain::Guessed,
        Gain::Right,
        Gain::Plain,
        Gain::Warned,
        Gain::Came,
        Gain::Plugged,
        Gain::Full,
        Gain::Hot,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Gain::Spared => "spared",
            Gain::Freed => "freed",
            Gain::Energy => "energy",
            Gain::Guessed => "guessed",
            Gain::Right => "guessed right",
            Gain::Plain => "guessed plain",
            Gain::Warned => "warned",
            Gain::Came => "warned right",
            Gain::Plugged => "plugged",
            Gain::Full => "plugged full",
            Gain::Hot => "hot",
        }
    }
}

/// The counts of one day, or those since the last saving.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gains([Option<f64>; Gain::ALL.len()]);

impl Gains {
    pub fn add(&mut self, gain: Gain, value: f64) {
        if value.is_finite() {
            *self.0[gain as usize].get_or_insert(0.0) += value;
        }
    }

    /// None if it was never counted on that day.
    pub fn get(&self, gain: Gain) -> Option<f64> {
        self.0[gain as usize]
    }

    /// Reads one number of a day. Unknown words are from another version and mean nothing here.
    pub fn read(&mut self, word: &str, value: f64) {
        if let Some(gain) = Gain::ALL.into_iter().find(|g| g.word() == word) {
            self.add(gain, value);
        }
    }

    /// Everything that was counted, and starts again from nothing.
    pub fn take(&mut self) -> Vec<(&'static str, f64)> {
        let all = std::mem::take(self);
        { Gain::ALL.into_iter() }
            .filter_map(|gain| Some((gain.word(), all.get(gain)?)))
            .collect()
    }
}

/// One graph: a name, the number that sums it up, what that number means, and a point for each day.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    pub name: &'static str,
    /// Empty until there is something to say.
    pub total: String,
    pub says: String,
    /// It adds up from day to day. Otherwise each day stands for itself.
    pub sums: bool,
    /// The height of each day from 0 to 1, the oldest first. None where nothing is known.
    pub days: Vec<Option<f64>>,
    /// What a plain rule would have had, on the same scale. Empty if there is nothing to compare with.
    pub plain: Vec<Option<f64>>,
    /// What the top of the scale stands for.
    pub top: String,
    /// The words for each day.
    pub words: Vec<String>,
}

pub fn seconds_text(seconds: f64) -> String {
    match seconds {
        s if s < 90.0 => format!("{s:.0} s"),
        s if s < 90.0 * 60.0 => format!("{:.0} min", s / 60.0),
        s => {
            let minutes = (s / 60.0).round() as u64;
            format!("{} h {} min", minutes / 60, minutes % 60)
        }
    }
}

/// "3" and "13 min" as "3.2 h".
fn short_hours(hours: &str, rest: &str) -> String {
    let minutes = rest.split(' ').next().and_then(|m| m.parse::<f64>().ok());
    let hours = hours.parse::<f64>().unwrap_or_default();
    format!("{:.1} h", hours + minutes.unwrap_or_default() / 60.0)
}

/// The days of the picture, the oldest first. A day without a record is None.
fn placed<'a>(names: &[String], days: &'a [Day]) -> Vec<Option<&'a Day>> {
    let find = |name: &String| days.iter().find(|d| d.day == *name);
    names.iter().map(find).collect()
}

/// A graph that adds up. Before the first day with a count there is nothing, after it the line never breaks.
fn sum(
    name: &'static str,
    days: &[Option<&Day>],
    of: impl Fn(&Day) -> Option<f64>,
    show: impl Fn(f64) -> String,
) -> Curve {
    let mut total: Option<f64> = None;
    let mut values = Vec::new();
    let mut words = Vec::new();
    for day in days {
        let one = day.and_then(&of);
        if let Some(one) = one {
            *total.get_or_insert(0.0) += one;
        }
        values.push(total);
        words.push(match (one, total) {
            (_, None) => "Not counted yet".into(),
            (None, Some(sum)) => format!("{} so far, nothing on this day", show(sum)),
            (Some(one), Some(sum)) => format!("{} so far, {} on this day", show(sum), show(one)),
        });
    }
    let top = { values.iter().flatten() }.fold(0.0_f64, |a, b| a.max(*b));
    Curve {
        name,
        total: total.map_or(String::new(), &show),
        sums: true,
        // Hours alone, because beside the scale there is room for a few letters only.
        top: { show(top) }
            .split_once(" h ")
            .map_or_else(|| show(top), |(h, rest)| short_hours(h, rest)),
        days: scaled(&values, top),
        words,
        ..Curve::default()
    }
}

fn scaled(values: &[Option<f64>], top: f64) -> Vec<Option<f64>> {
    let part = |v: f64| {
        if top > 0.0 {
            (v / top).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    values.iter().map(|v| v.map(part)).collect()
}

/// Parts of something in these days: how many, and out of how many.
fn parts(days: &[Option<&Day>], of: impl Fn(&Day) -> Option<(f64, f64)>) -> (f64, f64) {
    let all = days.iter().flatten().filter_map(|day| of(day));
    all.fold((0.0, 0.0), |sum, one| (sum.0 + one.0, sum.1 + one.1))
}

fn waiting(days: &[Option<&Day>]) -> Curve {
    let mut curve = sum(
        "Waiting spared",
        days,
        |d| d.gains.get(Gain::Spared),
        seconds_text,
    );
    curve.says = if curve.total.is_empty() {
        "Counts from the first app that is ready before you click it.".into()
    } else {
        "Apps that were ready before you clicked. Each counts as long as it usually takes to open here.".into()
    };
    curve
}

fn memory(days: &[Option<&Day>]) -> Curve {
    let show = |bytes: f64| size_text(bytes.max(0.0) as u64);
    let mut curve = sum(
        "Memory given back",
        days,
        |d| d.gains.get(Gain::Freed),
        show,
    );
    curve.says = if curve.total.is_empty() {
        "Counts from the first time that memory gets short.".into()
    } else {
        "Added up over all the times it made room. Apps take some of it again when they need it."
            .into()
    };
    curve
}

/// `watts` with saving and without it, as measured here.
fn battery(days: &[Option<&Day>], watts: Option<(f64, f64)>) -> Curve {
    const NAME: &str = "Battery gained";
    let Some((with, without)) = watts.filter(|w| w.0 > 0.0) else {
        return Curve {
            name: NAME,
            sums: true,
            says: "Not measured yet. It needs about an hour and a half without the charger, because it compares time with saving to time without.".into(),
            days: vec![None; days.len()],
            words: vec!["Not counted yet".into(); days.len()],
            ..Curve::default()
        };
    };
    // The energy that was kept, as time at the pace of now.
    let seconds = |d: &Day| Some(d.gains.get(Gain::Energy)?.max(0.0) / with * 3600.0);
    let mut curve = sum(NAME, days, seconds, seconds_text);
    curve.says = if without > with {
        format!(
            "Apps in the background work in the economical way. Measured here: {with:.1} watts with it, {without:.1} without."
        )
    } else {
        format!(
            "No gain could be measured here: {with:.1} watts with saving, {without:.1} without. So nothing is claimed."
        )
    };
    curve
}

/// Stutters in an hour of use, for days with enough of it.
fn rate(day: &Day) -> Option<f64> {
    let (hours, felt) = day.used?;
    (hours >= 0.5).then(|| felt / hours)
}

fn calm(days: &[Option<&Day>]) -> Curve {
    let values: Vec<Option<f64>> = days.iter().map(|d| d.and_then(rate)).collect();
    let top = { values.iter().flatten() }.fold(1.0_f64, |a, b| a.max(*b));
    let half = days.len().saturating_sub(7);
    let week = parts(&days[half..], |d| d.used.map(|(h, felt)| (felt, h)));
    let before = parts(&days[half.saturating_sub(7)..half], |d| {
        d.used.map(|(h, felt)| (felt, h))
    });
    let per = |(felt, hours): (f64, f64)| (hours >= HOURS).then(|| felt / hours);
    let says = match (per(week), per(before)) {
        (None, _) => "Not enough hours of use in this week yet.".into(),
        (Some(_), None) => "This week. There is no week before to compare with yet.".into(),
        (Some(now), Some(old)) if now < old * 0.85 => {
            format!("This week. It was {old:.1} in the week before, so it got better.")
        }
        (Some(now), Some(old)) if now > old * 1.15 => {
            format!(
                "This week. It was {old:.1} in the week before, so it got worse. Other apps or more work can do that too."
            )
        }
        (Some(_), Some(old)) => {
            format!("This week. Nearly the same as the {old:.1} of the week before.")
        }
    };
    Curve {
        name: "Stutters in an hour",
        total: per(week).map_or(String::new(), |r| format!("{r:.1}")),
        says,
        top: format!("{top:.0}"),
        words: { values.iter() }
            .map(|v| match v {
                Some(v) => format!("{v:.1} in an hour of use"),
                None => "Not used for half an hour".into(),
            })
            .collect(),
        days: scaled(&values, top),
        ..Curve::default()
    }
}

fn guesses(days: &[Option<&Day>]) -> Curve {
    let share = |d: &Day, gain: Gain| {
        let all = d.gains.get(Gain::Guessed).filter(|n| *n >= 5.0)?;
        Some(d.gains.get(gain).unwrap_or(0.0) / all)
    };
    let of = |gain: Gain| -> Vec<Option<f64>> { days.iter().map(|d| share((*d)?, gain)).collect() };
    let both = |gain: Gain| {
        parts(days, |d| {
            let all = d.gains.get(Gain::Guessed)?;
            Some((d.gains.get(gain).unwrap_or(0.0), all))
        })
    };
    let ((right, all), (plain, _)) = (both(Gain::Right), both(Gain::Plain));
    let known = all >= GUESSES;
    let says = if !known {
        "It guesses which app you open next, so that it can be ready. This fills up as you use your apps.".to_string()
    } else {
        let end = if right > plain {
            ""
        } else {
            ", so the model is no better than that yet"
        };
        format!(
            "Guesses of the next app that were right, out of {all:.0}. Always naming your most used apps would have had {:.0}%{end}.",
            plain / all * 100.0
        )
    };
    let (days, plain) = (of(Gain::Right), of(Gain::Plain));
    Curve {
        name: "Right guesses",
        total: if known {
            format!("{:.0}%", right / all * 100.0)
        } else {
            String::new()
        },
        says,
        top: "100%".into(),
        words: { days.iter().zip(&plain) }
            .map(|pair| match pair {
                (Some(right), Some(plain)) => format!(
                    "{:.0}% right, the plain rule {:.0}%",
                    right * 100.0,
                    plain * 100.0
                ),
                _ => "Too few guesses on this day".into(),
            })
            .collect(),
        days,
        plain,
        sums: false,
    }
}

/// All graphs. `names` are the days of the picture, the oldest first, such as 2026-01-31. What matters most comes first.
pub fn curves(names: &[String], days: &[Day], watts: Option<(f64, f64)>) -> Vec<Curve> {
    let days = placed(names, days);
    vec![
        calm(&days),
        waiting(&days),
        battery(&days, watts),
        memory(&days),
        guesses(&days),
    ]
}

/// The commands that draw these points, 0 to 1, in a space of so many pixels. Each point stands in the middle of its part
/// of the width. Where nothing is known the line stops, and a point that stands alone is a short stroke.
pub fn path(points: &[Option<f64>], width: f64, height: f64, area: bool) -> String {
    use std::fmt::Write;
    let step = width / points.len().max(1) as f64;
    let mut text = String::new();
    let mut from = 0;
    while from < points.len() {
        let Some(stretch) = points[from..].iter().position(Option::is_some) else {
            break;
        };
        let start = from + stretch;
        let known: Vec<f64> = points[start..].iter().map_while(|p| *p).collect();
        let at = |i: usize| (start + i) as f64 * step + step / 2.0;
        let y = |v: f64| height * (1.0 - v.clamp(0.0, 1.0));
        let last = known.len() - 1;
        // Half a part more at both ends, so that one point can be seen and two stretches do not look apart.
        let (left, right) = (at(0) - step / 2.0, at(last) + step / 2.0);
        // Writing into a text never fails.
        let _ = if area {
            write!(
                text,
                "M {left:.1} {height:.1} L {left:.1} {:.1} ",
                y(known[0])
            )
        } else {
            write!(text, "M {left:.1} {:.1} ", y(known[0]))
        };
        for (i, value) in known.iter().enumerate() {
            let _ = write!(text, "L {:.1} {:.1} ", at(i), y(*value));
        }
        let _ = write!(text, "L {right:.1} {:.1} ", y(known[last]));
        if area {
            let _ = write!(text, "L {right:.1} {height:.1} Z ");
        }
        from = start + known.len();
    }
    text
}

/// What wears a battery and a laptop out: hours in which it stood full on the charger, and hours in which it was hot.
/// For each day, and then one sentence about the last week.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wear {
    pub full: Vec<Option<f64>>,
    pub hot: Vec<Option<f64>>,
    pub says: String,
    /// The charger is in nearly all the time, so stopping at 80% would be worth it.
    pub rests_full: bool,
}

pub fn wear(names: &[String], days: &[Day]) -> Wear {
    let days = placed(names, days);
    let hours = |gain: Gain| -> Vec<Option<f64>> {
        let one = |d: &Day| {
            d.gains.get(Gain::Plugged)?;
            Some(d.gains.get(gain).unwrap_or(0.0) / 3600.0)
        };
        days.iter().map(|d| (*d).and_then(one)).collect()
    };
    let (full, hot) = (hours(Gain::Full), hours(Gain::Hot));
    let week = |all: &[Option<f64>]| {
        let known: Vec<f64> = { all.iter().rev().take(7) }.flatten().copied().collect();
        (known.iter().sum::<f64>(), known.len())
    };
    let ((stood, known), (warm, _)) = (week(&full), week(&hot));
    let mean = stood / known.max(1) as f64;
    let rests_full = known >= 3 && mean >= 3.0;
    let says = if known < 3 {
        "Fills up over the next days.".into()
    } else if rests_full {
        format!(
            "In the last week the battery stood full on the charger for {mean:.0} hours a day. That ages it. Pull the charger out when it is full, or let it stop at 80%."
        )
    } else if warm / known as f64 >= 2.0 {
        format!(
            "In the last week it was hot for {:.0} hours a day. Heat ages the battery and the fan. A hard surface and a clean fan help most.",
            warm / known as f64
        )
    } else {
        "Nothing in the last week wears it out more than it has to.".into()
    };
    Wear {
        full,
        hot,
        says,
        rests_full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("2026-03-{:02}", i + 1)).collect()
    }

    fn day(at: usize, gains: &[(Gain, f64)]) -> Day {
        let mut day = Day {
            day: format!("2026-03-{:02}", at + 1),
            ..Day::default()
        };
        for (gain, value) in gains {
            day.gains.add(*gain, *value);
        }
        day
    }

    fn one(all: &[Curve], name: &str) -> Curve {
        all.iter().find(|c| c.name == name).expect("there").clone()
    }

    #[test]
    fn help_adds_up_and_a_day_off_does_not_break_the_line() {
        let days = [
            day(1, &[(Gain::Spared, 4.0)]),
            day(3, &[(Gain::Spared, 12.0)]),
        ];
        let curve = one(&curves(&names(5), &days, None), "Waiting spared");
        assert_eq!(curve.total, "16 s");
        assert_eq!(
            curve.days,
            [None, Some(0.25), Some(0.25), Some(1.0), Some(1.0)]
        );
        assert_eq!(curve.words[0], "Not counted yet");
        assert!(curve.words[2].starts_with("4 s so far, nothing"));
        assert_eq!(curve.words[3], "16 s so far, 12 s on this day");
    }

    #[test]
    fn nothing_is_claimed_that_was_not_measured() {
        let all = curves(&names(30), &[], None);
        assert!(all.iter().all(|c| c.total.is_empty() && !c.says.is_empty()));
        assert!(all.iter().all(|c| c.days.len() == 30));
        // Saving that saves nothing is said, too.
        let days = [day(2, &[(Gain::Energy, -1.0)])];
        let curve = one(
            &curves(&names(5), &days, Some((8.0, 7.5))),
            "Battery gained",
        );
        assert_eq!(curve.total, "0 s");
        assert!(curve.says.starts_with("No gain"));
    }

    #[test]
    fn energy_becomes_time_at_the_pace_of_now() {
        let days = [day(0, &[(Gain::Energy, 3.0)])];
        let curve = one(
            &curves(&names(2), &days, Some((6.0, 7.5))),
            "Battery gained",
        );
        assert_eq!(curve.total, "30 min");
    }

    #[test]
    fn it_says_when_it_got_worse() {
        let with = |old: f64, new: f64| {
            let days: Vec<Day> = (0..14)
                .map(|i| Day {
                    used: Some((2.0, if i < 7 { old } else { new })),
                    ..day(i, &[])
                })
                .collect();
            one(&curves(&names(14), &days, None), "Stutters in an hour")
        };
        assert!(with(6.0, 2.0).says.contains("better"));
        assert_eq!(with(6.0, 2.0).total, "1.0");
        assert!(with(2.0, 6.0).says.contains("worse"));
        assert!(with(4.0, 4.2).says.contains("Nearly the same"));
    }

    #[test]
    fn the_guesses_stand_next_to_a_plain_rule() {
        let some = |right, plain| {
            [day(
                0,
                &[
                    (Gain::Guessed, 40.0),
                    (Gain::Right, right),
                    (Gain::Plain, plain),
                ],
            )]
        };
        let curve = one(&curves(&names(2), &some(30.0, 20.0), None), "Right guesses");
        assert_eq!((curve.total.as_str(), curve.days[0]), ("75%", Some(0.75)));
        assert_eq!(curve.plain[0], Some(0.5));
        assert!(!curve.says.contains("no better"));
        let curve = one(&curves(&names(2), &some(10.0, 20.0), None), "Right guesses");
        assert!(curve.says.contains("no better"));
    }

    #[test]
    fn a_battery_that_always_stands_full_is_told() {
        let days: Vec<Day> = (0..5)
            .map(|i| day(i, &[(Gain::Plugged, 30_000.0), (Gain::Full, 18_000.0)]))
            .collect();
        let told = wear(&names(5), &days);
        assert!(told.rests_full && told.says.contains("5 hours a day"));
        assert_eq!((told.full[0], told.hot[0]), (Some(5.0), Some(0.0)));
        assert!(!wear(&names(5), &days[..2]).rests_full);
    }

    #[test]
    fn what_was_counted_comes_back_from_its_words() {
        let mut gains = Gains::default();
        assert!(gains.take().is_empty());
        for (at, gain) in Gain::ALL.into_iter().enumerate() {
            assert_eq!(gain as usize, at);
            gains.add(gain, at as f64);
        }
        gains.add(Gain::Hot, f64::NAN);
        let mut read = Gains::default();
        for (word, value) in gains.take() {
            read.read(word, value);
        }
        assert_eq!(read.get(Gain::Hot), Some(10.0));
        assert_eq!(gains, Gains::default());
    }

    #[test]
    fn a_line_stops_where_nothing_is_known() {
        let points = [None, Some(1.0), Some(0.0), None, Some(0.5)];
        assert_eq!(
            path(&points, 50.0, 10.0, false),
            "M 10.0 0.0 L 15.0 0.0 L 25.0 10.0 L 30.0 10.0 M 40.0 5.0 L 45.0 5.0 L 50.0 5.0 "
        );
        assert!(path(&points, 50.0, 10.0, true).ends_with("L 50.0 10.0 Z "));
        assert_eq!(path(&[None, None], 50.0, 10.0, true), "");
        assert_eq!(path(&[], 50.0, 10.0, false), "");
    }

    #[test]
    fn times_are_short() {
        assert_eq!(seconds_text(42.4), "42 s");
        assert_eq!(seconds_text(600.0), "10 min");
        assert_eq!(seconds_text(7_500.0), "2 h 5 min");
        assert_eq!(short_hours("3", "13 min"), "3.2 h");
    }
}
