//! Where things are heading. A straight line through the last seconds says when memory, the drive, the processor or
//! the heat reach the point where people feel it. It only tells what is coming; others decide what to do.

use crate::{
    moment::Point,
    numbers::Number,
    smooth::{Cause, Signs},
};
use std::collections::VecDeque;

/// Seconds that are kept for the picture.
const SHOWN: f64 = 60.0;
/// Seconds of the past that count. Longer reacts too late, shorter takes every bump for a trend.
const PAST: f64 = 12.0;
/// Most laptops slow themselves down a little above this.
const HOT: f64 = 94.0;
/// Share of the processor at which work starts to wait.
const BUSY: f64 = 0.9;
/// Bytes a second. Apps that open ask for as much, but only for a moment.
const FAST: f64 = 30e6;
/// Fewer looks make no line.
const LEAST: usize = 4;

/// Takes one number out of a look.
type Value<'a> = &'a dyn Fn(&Look) -> Option<f64>;

/// What one look adds to the signs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub signs: Signs,
    /// Bytes that apps can have at once.
    pub room: Option<u64>,
    /// Bytes promised to all apps. While Windows quietly moves old memory out, the room looks steady, but this grows on.
    pub promised: Option<u64>,
    pub heat: Option<f64>,
}

/// Something that will be felt soon if nothing changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coming {
    pub cause: Cause,
    /// Seconds until then. 0 means that it is there.
    pub within: f64,
}

/// One of the four for the page. Everything is a share, 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub cause: Cause,
    /// Seconds (0 is now, the past is negative) and the value.
    pub past: Vec<(f64, f64)>,
    pub limit: f64,
    /// Where the line is now, and how much it changes in a second. None if it goes up and down.
    pub trend: Option<(f64, f64)>,
    pub within: Option<f64>,
}

/// How often warnings were followed by lag, with and without early help. Every fifth time nothing is done, because
/// otherwise nobody would ever know whether helping early is worth it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Proof {
    /// Warnings with help, and how many of them were felt all the same.
    pub helped: (f64, f64),
    pub left: (f64, f64),
}

impl Proof {
    /// For the file on the drive.
    pub fn numbers(&self, clock: u64) -> Vec<Number> {
        [
            ("helped", self.helped.0),
            ("helped felt", self.helped.1),
            ("left", self.left.0),
            ("left felt", self.left.1),
        ]
        .map(|(a, value)| Number {
            kind: "ahead".into(),
            a: a.into(),
            b: String::new(),
            value,
            at: clock,
        })
        .into()
    }

    pub fn from_numbers(all: &[Number]) -> Self {
        let value = |name: &str| {
            let found = all.iter().find(|n| n.a == name);
            found.map_or(0.0, |n| {
                if n.value.is_finite() {
                    n.value.max(0.0)
                } else {
                    0.0
                }
            })
        };
        Proof {
            helped: (value("helped"), value("helped felt")),
            left: (value("left"), value("left felt")),
        }
    }

    /// Whether the next warning is one of those where nothing is done.
    pub fn leave_next(&self) -> bool {
        // Starts with help, and never leaves more than a fifth alone.
        self.left.0 < ((self.helped.0 + self.left.0 + 1.0) / 5.0).floor()
    }

    pub fn add(&mut self, helped: bool, felt: bool) {
        let one = if helped {
            &mut self.helped
        } else {
            &mut self.left
        };
        one.0 += 1.0;
        one.1 += f64::from(u8::from(felt));
    }

    /// Enough of both to say something, and helping early is clearly not better.
    pub fn useless(&self) -> bool {
        let share = |(n, felt): (f64, f64)| (felt + 0.5) / (n + 1.0);
        self.left.0 >= 8.0 && self.helped.0 >= 20.0 && share(self.helped) > share(self.left) * 1.2
    }

    pub fn text(&self) -> String {
        if self.helped.0 + self.left.0 < 1.0 {
            return "No warning yet.".into();
        }
        let part = |(n, felt): (f64, f64)| {
            let word = if n == 1.0 { "warning" } else { "warnings" };
            format!("{felt:.0} of {n:.0} {word} became a stutter")
        };
        if self.left.0 < 1.0 {
            format!("With early help {}.", part(self.helped))
        } else {
            format!(
                "With early help {}. Without it {}.",
                part(self.helped),
                part(self.left)
            )
        }
    }
}

impl Coming {
    /// The reason for acting now, as a whole sentence.
    pub fn text(&self) -> String {
        if self.within <= 0.0 {
            return match self.cause {
                Cause::Memory => "Memory was nearly full.",
                Cause::Drive => "The drive had just begun to fall behind.",
                Cause::Heat => "Heat had just begun to slow the laptop down.",
                Cause::Processor => "The processor had just become overloaded.",
            }
            .into();
        }
        let time = match self.within {
            s if s < 8.0 => "in a few seconds".to_string(),
            s => format!("in about {:.0} seconds", (s / 5.0).round() * 5.0),
        };
        match self.cause {
            Cause::Memory => format!("Memory was going to be nearly full {time}."),
            Cause::Drive => format!("The drive was going to fall behind {time}."),
            Cause::Heat => format!("Heat was going to slow the laptop down {time}."),
            Cause::Processor => format!("The processor was going to be overloaded {time}."),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Foresight {
    past: VecDeque<(f64, Look)>,
}

/// Change a second, the value of the line now, and how well a line fits, 0 to 1.
fn line(points: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    if points.len() < LEAST {
        return None;
    }
    let n = points.len() as f64;
    let x = points.iter().map(|p| p.0).sum::<f64>() / n;
    let y = points.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for (t, v) in points {
        a += (t - x) * (v - y);
        b += (t - x).powi(2);
        c += (v - y).powi(2);
    }
    if b <= 0.0 {
        return None;
    }
    let slope = a / b;
    let fit = if c > 0.0 { a * a / (b * c) } else { 0.0 };
    let last = points.last()?.0;
    Some((slope, y + slope * (last - x), fit))
}

impl Foresight {
    /// Nobody looked for a while, for example during sleep.
    pub fn restart(&mut self) {
        self.past.clear();
    }

    pub fn see(&mut self, now: f64, look: Look) {
        // After a break the old line says nothing.
        if self.past.back().is_some_and(|(then, _)| now - then > PAST) {
            self.past.clear();
        }
        self.past.push_back((now, look));
        while self
            .past
            .front()
            .is_some_and(|(then, _)| now - then > SHOWN)
        {
            self.past.pop_front();
        }
    }

    fn points(&self, value: impl Fn(&Look) -> Option<f64>) -> Vec<(f64, f64)> {
        let now = self.past.back().map_or(0.0, |p| p.0);
        let all = self.past.iter().filter(|(t, _)| now - t <= PAST);
        all.filter_map(|(t, look)| Some((*t, value(look)?)))
            .collect()
    }

    /// The last minute as it is kept when something stands still.
    pub fn points_before(&self) -> Vec<Point> {
        let Some((now, _)) = self.past.back() else {
            return Vec::new();
        };
        let point = |(t, look): &(f64, Look)| Point {
            before: now - t,
            processor: look.signs.busy,
            memory: look.signs.free.map(|f| 1.0 - f),
            drive: look.signs.drive.map(|d| d.0),
        };
        self.past.iter().map(point).collect()
    }

    /// Seconds until the value gets to `limit`, rising or falling. None if it does not go there.
    fn until(&self, value: impl Fn(&Look) -> Option<f64>, limit: f64, fits: f64) -> Option<f64> {
        let points = self.points(value);
        let (slope, now, fit) = line(&points)?;
        let way = limit - now;
        if fit < fits || way * slope <= 0.0 {
            return None;
        }
        Some(way / slope)
    }

    /// The memory below which Windows starts to take from apps that are in use. A share of small laptops, a fixed
    /// amount on large ones.
    pub fn tight(size: u64) -> f64 {
        (size as f64 * 0.07).clamp(250e6, 900e6)
    }

    /// For the picture: what each of the four was in the last minute, its limit, and where the line leads.
    pub fn views(&self) -> Vec<View> {
        let Some((now, last)) = self.past.back() else {
            return Vec::new();
        };
        let size = last.signs.size.unwrap_or(1).max(1) as f64;
        let coming = self.coming();
        let used = |room: u64| 1.0 - (room as f64 / size).min(1.0);
        let values: [Value; 4] = [
            &|l| l.room.map(used),
            // Four waiting requests fill the picture.
            &|l| l.signs.drive.map(|d| (d.1 / 4.0).min(1.0)),
            // From 40 to 100 degrees.
            &|l| l.heat.map(|h| ((h - 40.0) / 60.0).clamp(0.0, 1.0)),
            &|l| l.signs.busy,
        ];
        let limits = [
            1.0 - Self::tight(size as u64) / size,
            0.5,
            (HOT - 40.0) / 60.0,
            BUSY,
        ];
        Cause::ALL
            .into_iter()
            .zip(values)
            .zip(limits)
            .map(|((cause, value), limit)| {
                let past = self
                    .past
                    .iter()
                    .filter_map(|(t, look)| Some((t - now, value(look)?)));
                let trend = line(&self.points(value)).filter(|l| l.2 >= 0.5);
                View {
                    cause,
                    past: past.collect(),
                    limit,
                    trend: trend.map(|(slope, level, _)| (level, slope)),
                    within: coming.iter().find(|c| c.cause == cause).map(|c| c.within),
                }
            })
            .collect()
    }

    /// What is coming, the nearest first.
    pub fn coming(&self) -> Vec<Coming> {
        let Some((_, last)) = self.past.back() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        let mut put = |cause, within: f64| all.push(Coming { cause, within });
        let signs = &last.signs;
        if let (Some(room), Some(size)) = (last.room, signs.size) {
            let limit = Self::tight(size);
            if (room as f64) <= limit {
                put(Cause::Memory, 0.0);
            } else {
                let shrinks = self.until(|l| l.room.map(|r| r as f64), limit, 0.7);
                // What is asked for now, against what is there now.
                let asked = line(&self.points(|l: &Look| l.promised.map(|p| p as f64)))
                    .filter(|(slope, _, fit)| *slope >= FAST && *fit >= 0.8)
                    .map(|(slope, ..)| (room as f64 - limit) / slope);
                let within = shrinks.into_iter().chain(asked).reduce(f64::min);
                if let Some(within) = within.filter(|w| *w <= 30.0) {
                    put(Cause::Memory, within);
                }
            }
        }
        if let Some((busy, waiting)) = signs.drive {
            if busy >= 0.9 && waiting >= 2.0 {
                put(Cause::Drive, 0.0);
            } else if busy >= 0.6
                && let Some(within) = self.until(|l| l.signs.drive.map(|d| d.1), 2.0, 0.6)
                && within <= 10.0
            {
                put(Cause::Drive, within);
            }
        }
        if let (Some(busy), Some(queue)) = (signs.busy, signs.queue) {
            if busy >= 0.85 && queue >= 0.5 {
                put(Cause::Processor, 0.0);
            } else if busy >= 0.5
                && let Some(within) = self.until(|l| l.signs.busy, BUSY, 0.6)
                && within <= 8.0
            {
                put(Cause::Processor, within);
            }
        }
        if let Some(limit) = signs.limit {
            let busy = signs.busy.unwrap_or(0.0);
            if limit <= 0.7 && busy >= 0.6 {
                put(Cause::Heat, 0.0);
            } else if busy >= 0.5
                && let Some(within) = self.until(|l| l.heat, HOT, 0.7)
                && within <= 30.0
            {
                put(Cause::Heat, within);
            }
        }
        all.sort_by(|a, b| a.within.total_cmp(&b.within));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(room: f64) -> Look {
        Look {
            signs: Signs {
                size: Some(8_000_000_000),
                ..Signs::default()
            },
            room: Some(room as u64),
            ..Look::default()
        }
    }

    #[test]
    fn memory_that_runs_out_is_seen_before() {
        let mut eyes = Foresight::default();
        for i in 0..6 {
            eyes.see(f64::from(i), look(2.5e9 - 1e8 * f64::from(i)));
        }
        let [coming] = eyes.coming()[..] else {
            panic!("one thing");
        };
        assert_eq!(coming.cause, Cause::Memory);
        // 2.0 GB are left, 0.56 GB is tight, and it falls by 0.1 GB a second.
        assert!((coming.within - 14.4).abs() < 0.1, "{coming:?}");
    }

    #[test]
    fn memory_that_windows_hides_is_seen_too() {
        let mut eyes = Foresight::default();
        for i in 0..12 {
            let mut now = look(0.8e9 + if i % 3 == 0 { 4e7 } else { 0.0 });
            now.promised = Some(9_000_000_000 + 60_000_000 * i);
            eyes.see(i as f64, now);
        }
        let coming = eyes.coming();
        assert_eq!(coming.first().map(|c| c.cause), Some(Cause::Memory));
        assert!((coming[0].within - 4.0).abs() < 0.2, "{coming:?}");
        // An app that opened and then needs no more is no trend.
        for i in 12..30 {
            let mut now = look(0.8e9);
            now.promised = Some(9_700_000_000);
            eyes.see(i as f64, now);
        }
        assert!(eyes.coming().is_empty());
    }

    #[test]
    fn what_goes_up_and_down_is_no_trend() {
        let mut eyes = Foresight::default();
        for i in 0..10 {
            let off = if i % 2 == 0 { 3e8 } else { 0.0 };
            eyes.see(f64::from(i), look(2.5e9 - off));
        }
        assert!(eyes.coming().is_empty());
        // Memory that comes back is good news.
        let mut eyes = Foresight::default();
        for i in 0..6 {
            eyes.see(f64::from(i), look(1.5e9 + 1e8 * f64::from(i)));
        }
        assert!(eyes.coming().is_empty());
    }

    #[test]
    fn the_picture_shows_the_past_and_where_it_leads() {
        let mut eyes = Foresight::default();
        for i in 0..40 {
            eyes.see(f64::from(i) * 2.0, look(4e9 - 4e7 * f64::from(i)));
        }
        let views = eyes.views();
        assert_eq!(views.len(), 4);
        let memory = &views[0];
        assert_eq!(memory.past.len(), 31, "one minute");
        assert_eq!(memory.past.last().map(|p| p.0), Some(0.0));
        let (level, slope) = memory.trend.expect("a line");
        assert!((level - (1.0 - 2.44 / 8.0)).abs() < 0.01 && slope > 0.0);
        assert!(memory.limit > level);
        assert!(views[1].past.is_empty(), "Windows did not say");
    }

    #[test]
    fn every_fifth_warning_is_left_alone() {
        let mut proof = Proof::default();
        for _ in 0..50 {
            let leave = proof.leave_next();
            proof.add(!leave, leave);
        }
        assert_eq!((proof.helped, proof.left), ((40.0, 0.0), (10.0, 10.0)));
        assert!(!proof.useless());
        assert_eq!(
            proof.text(),
            "With early help 0 of 40 warnings became a stutter. Without it 10 of 10 warnings became a stutter."
        );
        let bad = Proof {
            helped: (40.0, 30.0),
            left: (10.0, 3.0),
        };
        assert!(bad.useless());
    }

    #[test]
    fn a_break_starts_from_the_beginning() {
        let mut eyes = Foresight::default();
        for i in 0..5 {
            eyes.see(f64::from(i), look(2.5e9 - 1e8 * f64::from(i)));
        }
        eyes.see(500.0, look(2.0e9));
        assert!(eyes.coming().is_empty(), "one look makes no line");
        eyes.see(501.0, look(0.3e9));
        assert_eq!(eyes.coming()[0].within, 0.0, "but it is short already");
    }
}
