//! The past of a battery, from the report that Windows keeps: how much it held each month, how long it lasts, and the
//! last times it was used.

use crate::records::{Record, Trouble};

/// Windows sometimes counts days of sleep as use. Only what a laptop can really take is believed, in watts.
const BELIEVED: (f64, f64) = (2.0, 90.0);
/// A battery part that is used for less says nothing about how long it lasts.
const LEAST_MINUTES: f64 = 5.0;
/// Two parts that follow each other this closely, in minutes, are one use.
const SAME: f64 = 3.0;

/// A charger that gives less than the laptop uses. Seen by the percent, not by one look at the watts, because a short
/// rush of work empties the battery a little on any charger.
#[derive(Debug, Default)]
pub struct Weak(Option<(f64, u8)>);

impl Weak {
    /// `draining` says that it is plugged in and gets emptier. Gives the hours that are left, when that has gone on for
    /// long enough and leaves less than two.
    pub fn see(&mut self, now: f64, percent: u8, draining: bool) -> Option<f64> {
        if !draining {
            self.0 = None;
            return None;
        }
        let (since, from) = *self.0.get_or_insert((now, percent));
        let (hours, lost) = ((now - since) / 3600.0, from.saturating_sub(percent));
        let left = f64::from(percent) * hours / f64::from(lost.max(1));
        (hours >= 1.0 / 6.0 && lost >= 3 && left < 2.0).then_some(left)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub year: u32,
    /// 1 to 12
    pub month: u32,
    /// What it held when full, and when it was new.
    pub full: u64,
    pub design: u64,
    pub cycles: u32,
}

impl Month {
    pub fn share(&self) -> f64 {
        self.full as f64 / self.design.max(1) as f64
    }

    pub fn name(&self) -> String {
        const NAMES: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let name = NAMES.get(self.month.saturating_sub(1) as usize);
        format!("{} {}", name.copied().unwrap_or_default(), self.year)
    }
}

/// One time without the charger.
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    /// "2026-12-23T01:27:13", by the clock of the laptop.
    pub from: String,
    pub minutes: f64,
    /// Charge at the start and at the end, 0 to 1.
    pub start: f64,
    pub end: f64,
    pub watts: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    /// The oldest first.
    pub months: Vec<Month>,
    /// Hours of a full battery now and when it was new, at the usual use of the last months.
    pub hours: Option<(f64, f64)>,
    /// The newest first.
    pub uses: Vec<Use>,
}

/// What it held when full, what it held when new, and the cycles, one time that Windows looked.
type Look = (u64, u64, u32);

fn part<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = tag.split_once(&format!(" {name}=\""))?.1;
    Some(rest.split_once('"')?.0)
}

fn number(tag: &str, name: &str) -> Option<f64> {
    part(tag, name)?.parse().ok()
}

/// The insides of every tag that starts like this.
fn tags<'a>(text: &'a str, start: &'static str) -> impl Iterator<Item = &'a str> {
    let parts = text.split(start).skip(1);
    parts.filter_map(|t| t.split_once('>').map(|(tag, _)| tag))
}

/// Minutes from "P2DT3H14M11S".
fn minutes(text: &str) -> Option<f64> {
    let (days, time) = text.strip_prefix('P')?.split_once('T')?;
    let days: f64 = days
        .strip_suffix('D')
        .map_or(Some(0.0), |d| d.parse().ok())?;
    let (mut sum, mut digits) = (days * 1440.0, String::new());
    for c in time.chars() {
        let Some(size) = [('H', 60.0), ('M', 1.0), ('S', 1.0 / 60.0)]
            .iter()
            .find(|(unit, _)| *unit == c)
            .map(|(_, size)| size)
        else {
            digits.push(c);
            continue;
        };
        sum += digits.parse::<f64>().ok()? * size;
        digits.clear();
    }
    Some(sum)
}

/// Minutes since the start of the month. Good enough for things that follow each other.
fn clock(at: &str) -> Option<f64> {
    let part = |from: usize, to: usize| at.get(from..to)?.parse::<f64>().ok();
    Some(part(8, 10)? * 1440.0 + part(11, 13)? * 60.0 + part(14, 16)? + part(17, 19)? / 60.0)
}

/// Reads the report. None if there is no past in it.
pub fn read(text: &str) -> Option<Past> {
    let mut past = Past::default();
    let mut months: Vec<(u32, u32, Vec<Look>)> = Vec::new();
    let mut spent: Vec<(f64, f64)> = Vec::new();
    for tag in tags(text, "<HistoryEntry") {
        let at = part(tag, "LocalStartDate")?;
        let (year, month) = (at.get(..4)?.parse().ok()?, at.get(5..7)?.parse().ok()?);
        let full = number(tag, "FullChargeCapacity").unwrap_or_default() as u64;
        let design = number(tag, "DesignCapacity").unwrap_or_default() as u64;
        if full == 0 || design == 0 {
            continue;
        }
        let cycles = number(tag, "CycleCount").unwrap_or_default() as u32;
        match months.last_mut() {
            Some((y, m, list)) if (*y, *m) == (year, month) => list.push((full, design, cycles)),
            _ => months.push((year, month, vec![(full, design, cycles)])),
        }
        let time = part(tag, "ActiveDcTime")
            .and_then(minutes)
            .unwrap_or_default();
        let energy = number(tag, "ActiveDcEnergy").unwrap_or_default() / 1000.0;
        let watts = energy / (time / 60.0).max(0.001);
        if time >= LEAST_MINUTES && (BELIEVED.0..BELIEVED.1).contains(&watts) {
            spent.push((time / 60.0, energy));
        }
    }
    past.months = months
        .into_iter()
        .filter_map(|(year, month, mut list)| {
            // The value in the middle, because single ones jump by a tenth.
            list.sort_unstable();
            let (full, design, _) = *list.get(list.len() / 2)?;
            let cycles = list.iter().map(|l| l.2).max()?;
            Some(Month {
                year,
                month,
                full,
                design,
                cycles,
            })
        })
        .collect();
    let last = past.months.last()?;
    // The newest ones say most about how the laptop is used today.
    let newest = spent.iter().rev().take(20);
    let (hours, energy) = newest.fold((0.0, 0.0), |(h, e), (a, b)| (h + a, e + b));
    if hours > 1.0 {
        let watts = energy / hours;
        let lasts = |held: u64| held as f64 / 1000.0 / watts;
        past.hours = Some((lasts(last.full), lasts(last.design)));
    }
    past.uses = uses(text);
    Some(past)
}

fn uses(text: &str) -> Vec<Use> {
    struct One {
        from: String,
        end: f64,
        minutes: f64,
        charge: (f64, f64),
        full: f64,
    }
    let mut list: Vec<One> = Vec::new();
    for tag in tags(text, "<Drain") {
        let read = || {
            let from = part(tag, "LocalStartTimestamp")?;
            let (start, end) = (clock(from)?, clock(part(tag, "LocalEndTimestamp")?)?);
            let charge = (
                number(tag, "StartChargeCapacity")?,
                number(tag, "EndChargeCapacity")?,
            );
            let full = number(tag, "StartFullChargeCapacity").filter(|f| *f > 0.0)?;
            // The turn of a month is left out rather than guessed.
            (end >= start).then(|| (from.to_string(), start, end, charge, full))
        };
        let Some((from, start, end, charge, full)) = read() else {
            continue;
        };
        match list.last_mut() {
            Some(last)
                if (0.0..SAME).contains(&(start - last.end))
                    && charge.0 <= last.charge.1 + 200.0 =>
            {
                last.minutes += end - start;
                (last.end, last.charge.1) = (end, charge.1);
            }
            _ => list.push(One {
                from,
                end,
                minutes: end - start,
                charge,
                full,
            }),
        }
    }
    let kept = list
        .into_iter()
        .rev()
        // A charger that comes and goes is no use of the battery.
        .filter(|u| u.minutes >= LEAST_MINUTES && u.charge.1 < u.charge.0 * 0.99);
    kept.map(|u| Use {
        from: u.from,
        minutes: u.minutes,
        start: (u.charge.0 / u.full).min(1.0),
        end: (u.charge.1 / u.full).min(1.0),
        watts: (u.charge.0 - u.charge.1).max(0.0) / 1000.0 / (u.minutes / 60.0),
    })
    .collect()
}

/// At which charge the laptop went off by itself. `last` is the last charge seen without the charger, with its time in
/// seconds since 1970. `None` if it was shut down, or if the battery was simply empty.
pub fn ended_at(last: (u64, f64), records: &[Record]) -> Option<f64> {
    let (at, percent) = last;
    let sudden = records.iter().any(|r| {
        r.what == Trouble::Sudden
            && (at..at + 3 * 86_400).contains(&r.at)
            // A blue screen or the power button is not the battery.
            && r.value == 0
            && r.part.is_empty()
    });
    (sudden && (4.0..=70.0).contains(&percent)).then_some(percent)
}

/// Time to say so: it comes near the charge at which this battery stopped before.
pub fn near_the_end(percent: u8, plugged: bool, end: Option<f64>) -> bool {
    end.is_some_and(|end| !plugged && f64::from(percent) <= end + 8.0)
}

/// A battery takes its full power up to about here. After that it takes less and less.
const EASY: f64 = 0.8;

/// Seconds until it holds this share. `share` is what it holds now, `full` in milliwatt hours, `rate` in milliwatts.
/// An estimate: the last fifth is counted at half the power.
pub fn until(share: f64, goal: f64, full: u64, rate: i32) -> Option<f64> {
    // Below two watts the laptop itself uses nearly all of it, and any time would be made up.
    if rate < 2000 || full == 0 || share >= goal {
        return None;
    }
    let hours = |part: f64, power: f64| part.max(0.0) * full as f64 / power;
    let (rate, slow) = (f64::from(rate), share.max(EASY));
    let time = if share < EASY {
        hours(goal.min(EASY) - share, rate) + hours(goal - slow, rate / 2.0)
    } else {
        // It has slowed down already, and goes on doing so.
        hours(goal - share, rate / 2.0)
    };
    Some(time * 3600.0).filter(|t| *t < 86_400.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_old_battery_is_remembered_by_where_it_stopped() {
        use super::*;
        let gone = |at, value, part: &str| Record {
            at,
            value,
            part: part.into(),
            ..Record::new(Trouble::Sudden)
        };
        assert_eq!(ended_at((100, 22.0), &[gone(300, 0, "")]), Some(22.0));
        for other in [gone(50, 0, ""), gone(300, 0x1A, ""), gone(300, 0, "button")] {
            assert_eq!(ended_at((100, 22.0), &[other]), None);
        }
        assert_eq!(
            ended_at((100, 2.0), &[gone(300, 0, "")]),
            None,
            "it was empty"
        );
        assert!(near_the_end(29, false, Some(22.0)));
        assert!(!near_the_end(29, true, Some(22.0)) && !near_the_end(40, false, Some(22.0)));
        assert!(!near_the_end(5, false, None));
    }

    #[test]
    fn the_last_fifth_takes_longer() {
        let hours = |share, goal| super::until(share, goal, 40_000, 20_000).map(|t| t / 3600.0);
        let close = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-6);
        assert!(close(hours(0.3, 0.8), 1.0));
        assert!(close(hours(0.3, 1.0), 1.8));
        assert!(close(hours(0.9, 1.0), 0.4));
        assert_eq!(hours(1.0, 1.0), None);
        assert_eq!(super::until(0.5, 1.0, 40_000, 500), None, "hardly charging");
        assert_eq!(super::until(0.5, 1.0, 0, 20_000), None);
    }

    use super::*;

    #[test]
    fn a_charger_is_weak_only_after_ten_minutes_of_getting_emptier() {
        let mut weak = Weak::default();
        assert_eq!(weak.see(0.0, 50, true), None);
        assert_eq!(weak.see(300.0, 45, true), None, "too early to say");
        assert!(
            weak.see(900.0, 40, true)
                .is_some_and(|h| (h - 1.0).abs() < 0.01)
        );
        // One look without that, and it begins again.
        assert_eq!(weak.see(960.0, 40, false), None);
        assert_eq!(weak.see(1000.0, 39, true), None);
        // Slow enough to last the day is no reason to say anything.
        let mut slow = Weak::default();
        slow.see(0.0, 90, true);
        assert_eq!(slow.see(3600.0, 85, true), None);
    }

    fn entry(at: &str, full: u32, cycles: u32, time: &str, energy: i32) -> String {
        format!(
            "<HistoryEntry StartDate=\"x\" LocalStartDate=\"{at}T08:00:00\" DesignCapacity=\"40000\" \
             FullChargeCapacity=\"{full}\" CycleCount=\"{cycles}\" ActiveDcTime=\"{time}\" ActiveDcEnergy=\"{energy}\" />"
        )
    }

    #[test]
    fn the_past_is_told_by_month() {
        let text = [
            entry("2025-01-03", 30_000, 100, "PT2H0M0S", 20_000),
            entry("2025-01-10", 24_000, 101, "PT0S", 0),
            entry("2025-01-20", 30_400, 102, "PT1H0M0S", 10_000),
            // Nothing was known in that week.
            entry("2025-02-01", 0, 0, "PT0S", 0),
            // Sleep that was counted as use.
            entry("2025-03-01", 20_000, 130, "P2DT1H0M0S", 9_000),
        ]
        .concat();
        let past = read(&text).expect("there");
        assert_eq!(past.months.len(), 2);
        let first = &past.months[0];
        assert_eq!(
            (first.full, first.cycles, first.share()),
            (30_000, 102, 0.75)
        );
        assert_eq!(first.name(), "Jan 2025");
        // 30 Wh in 3 hours are 10 W.
        assert_eq!(past.hours, Some((2.0, 4.0)));
        assert_eq!(read("<Nothing />"), None);
    }

    #[test]
    fn parts_that_follow_each_other_are_one_use() {
        let drain = |from: &str, to: &str, start: u32, end: u32| {
            format!(
                "<Drain StartTimestamp=\"x\" LocalStartTimestamp=\"2026-12-23T{from}\" LocalEndTimestamp=\"2026-12-23T{to}\" \
                 StartChargeCapacity=\"{start}\" StartFullChargeCapacity=\"20000\" EndChargeCapacity=\"{end}\" />"
            )
        };
        let text = [
            drain("01:00:00", "01:30:00", 20_000, 15_000),
            drain("01:30:10", "02:00:00", 15_000, 10_000),
            drain("09:00:00", "09:01:00", 20_000, 19_990),
            drain("10:00:00", "10:30:00", 20_000, 16_000),
        ]
        .concat();
        let list = uses(&text);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].start, list[0].end, list[0].watts), (1.0, 0.8, 8.0));
        assert!((list[1].minutes - 59.8).abs() < 0.1 && list[1].end == 0.5);
        assert_eq!(minutes("P2DT3H14M30S"), Some(2.0 * 1440.0 + 194.5));
    }
}
