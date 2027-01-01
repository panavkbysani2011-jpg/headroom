//! The last hour of readings, and the part of it that the charts show.

use crate::App;
use std::{
    collections::{HashMap, VecDeque},
    fmt::Write,
    sync::Arc,
};

pub const KEEP_SECONDS: f64 = 3600.0;
pub const SHORTEST_SPAN: f64 = 20.0;
/// Readings of the single cores that are kept.
const CORES: usize = 120;
/// A pause longer than this many usual steps (sleep, hidden window) is drawn as a gap.
const GAP_STEPS: f64 = 3.5;
/// With the window hidden it reads only every ten seconds or so. Those readings are joined too, as long as none is
/// missing between them. As single dots they looked like dirt on the screen.
const REST: f64 = 20.0;
/// Over this many seconds without a reading a dashed line is drawn. After a longer time the laptop was off or asleep.
const BRIDGE: f64 = 150.0;
/// How long a dash and the space after it are.
const DASH: f64 = 5.0;
/// A line has at most this many points. More would only be noise on the way across a screen.
const DOTS: f64 = 120.0;

/// One point of a line: when, the average of its short stretch of time, and the highest reading in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dot {
    time: f64,
    value: f64,
    high: f64,
}

/// What of a graph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Line,
    /// From the line down to the bottom.
    Area,
    /// The same up to the highest readings. Empty while every reading is a point of the line anyway.
    Peaks,
    /// Short dashes over a short time without readings, so the line does not look cut off.
    Bridge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Series {
    Memory,
    Processor,
    Disk,
    Download,
    Upload,
    Graphics,
    Battery,
    Heat,
    /// Megahertz.
    Speed,
    /// Watts of the processor chip.
    Power,
}

impl Series {
    pub const ALL: [Series; 10] = [
        Series::Memory,
        Series::Processor,
        Series::Disk,
        Series::Download,
        Series::Upload,
        Series::Graphics,
        Series::Battery,
        Series::Heat,
        Series::Speed,
        Series::Power,
    ];

    /// Shares run from 0 to 1. The rest have their own units.
    fn is_share(self) -> bool {
        !matches!(
            self,
            Series::Download | Series::Upload | Series::Heat | Series::Speed | Series::Power
        )
    }

    pub fn text(self, value: f64) -> String {
        match self {
            Series::Download | Series::Upload => speed_text(value),
            Series::Heat => format!("{value:.0} °C"),
            Series::Speed => format!("{:.1} GHz", value / 1000.0),
            Series::Power => format!("{value:.1} W"),
            _ => format!("{:.0}%", value * 100.0),
        }
    }
}

pub fn speed_text(bytes_per_second: f64) -> String {
    let kib = bytes_per_second / 1024.0;
    if kib < 0.5 {
        "0 KB/s".into()
    } else if kib < 999.5 {
        format!("{kib:.0} KB/s")
    } else {
        format!("{:.1} MB/s", kib / 1024.0)
    }
}

pub fn time_text(seconds: f64) -> String {
    let seconds = seconds.round().max(0.0) as u64;
    match seconds {
        0..=1 => "now".into(),
        2..=119 => format!("{seconds} seconds ago"),
        _ if seconds.is_multiple_of(60) => format!("{} min ago", seconds / 60),
        _ => format!("{} min {} s ago", seconds / 60, seconds % 60),
    }
}

/// How long something lasted.
pub fn length_text(seconds: f64) -> String {
    let seconds = seconds.round().max(1.0) as u64;
    match seconds {
        1 => "1 second".into(),
        2..=119 => format!("{seconds} seconds"),
        _ if seconds.is_multiple_of(60) => format!("{} minutes", seconds / 60),
        _ => format!("{} min {} s", seconds / 60, seconds % 60),
    }
}

/// How much time the charts show, and how long ago the right edge is. Shared by every chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub span: f64,
    pub ago: f64,
}

impl Default for View {
    fn default() -> Self {
        View {
            span: 120.0,
            ago: 0.0,
        }
    }
}

impl View {
    pub fn new(span: f64, ago: f64) -> Self {
        let span = if span.is_finite() { span } else { 120.0 };
        let span = span.clamp(SHORTEST_SPAN, KEEP_SECONDS);
        let ago = if ago.is_finite() { ago } else { 0.0 };
        View {
            span,
            ago: ago.clamp(0.0, KEEP_SECONDS - span),
        }
    }

    /// Zooms so that the moment under the pointer stays under it. `at` is 0 (left) to 1 (right).
    pub fn zoom(self, factor: f64, at: f64) -> Self {
        let right = 1.0 - at.clamp(0.0, 1.0);
        let moment = self.ago + right * self.span;
        let span = View::new(self.span * factor, 0.0).span;
        View::new(span, moment - right * span)
    }

    /// Moves by a share of the width. Positive goes back in time.
    pub fn pan(self, share: f64) -> Self {
        View::new(self.span, self.ago + share * self.span)
    }
}

/// The apps that used the most at one moment. Names are shared, so an hour of them stays small.
#[derive(Clone, Debug, Default)]
struct Who {
    time: f64,
    /// Share of the processor, then bytes of memory.
    busy: Vec<(Arc<str>, f64)>,
    large: Vec<(Arc<str>, f64)>,
}

/// A peak is compared with this many seconds before.
const EARLIER: f64 = 30.0;
/// Apps that are kept for each moment.
pub const WHO: usize = 3;

#[derive(Default)]
pub struct History {
    times: VecDeque<f64>,
    values: [VecDeque<Option<f64>>; Series::ALL.len()],
    who: VecDeque<Who>,
    names: HashMap<String, Arc<str>>,
    /// How busy each core was, at the same moments as `who`.
    cores: VecDeque<Vec<f32>>,
    step: f64,
    /// What Headroom did, and when.
    marks: VecDeque<(f64, String)>,
}

impl History {
    /// `values` in the order of `Series::ALL`. None is a missing reading and stays a gap.
    pub fn push(&mut self, time: f64, step: f64, values: [Option<f64>; Series::ALL.len()]) {
        self.step = step;
        if self.times.back().is_some_and(|last| time <= *last) {
            return;
        }
        self.times.push_back(time);
        for (list, value) in self.values.iter_mut().zip(values) {
            list.push_back(value.filter(|v| v.is_finite()));
        }
        while self.times.front().is_some_and(|t| time - t > KEEP_SECONDS) {
            self.times.pop_front();
            for list in &mut self.values {
                list.pop_front();
            }
        }
    }

    /// Remembers which apps used the most at the latest reading, so a peak can be explained later.
    pub fn push_who(&mut self, apps: &[App], cores: &[f64]) {
        let time = self.latest_time();
        if self.who.back().is_some_and(|w| w.time >= time) {
            return;
        }
        let names = &mut self.names;
        let mut most = |value: fn(&App) -> f64, least: f64| {
            let mut all: Vec<&App> = apps.iter().filter(|a| value(a) >= least).collect();
            all.sort_by(|a, b| value(b).total_cmp(&value(a)));
            let mut list = Vec::with_capacity(WHO);
            for app in all.into_iter().take(WHO) {
                let name = { names.entry(app.name.clone()) }
                    .or_insert_with(|| app.name.as_str().into())
                    .clone();
                list.push((name, value(app)));
            }
            list
        };
        let busy = most(|a| a.cpu, 0.005);
        let large = most(|a| a.memory as f64, 1.0);
        self.who.push_back(Who { time, busy, large });
        self.cores
            .push_back(cores.iter().map(|c| *c as f32).collect());
        while self
            .who
            .front()
            .is_some_and(|w| time - w.time > KEEP_SECONDS)
        {
            self.who.pop_front();
        }
        while self.cores.len() > CORES {
            self.cores.pop_front();
        }
    }

    /// The apps that used the most at the moment the pointer is on, with what they used on average then. Empty for
    /// readings that no app can be named for.
    pub fn who(&self, series: Series, now: f64, view: View, at: f64) -> Vec<(String, f64)> {
        let wide = self.stretch(view);
        let middle = now - view.ago - (1.0 - at.clamp(0.0, 1.0)) * view.span;
        let half = (wide / 2.0).max(self.step.max(0.5));
        let mut sums: HashMap<&str, f64> = HashMap::new();
        let mut moments = 0u32;
        for who in self.who.iter().filter(|w| (w.time - middle).abs() <= half) {
            let list = match series {
                Series::Processor | Series::Heat | Series::Speed | Series::Power => &who.busy,
                Series::Memory => &who.large,
                _ => return Vec::new(),
            };
            moments += 1;
            for (name, value) in list {
                *sums.entry(name).or_default() += value;
            }
        }
        let mut all: Vec<(String, f64)> = { sums.into_iter() }
            .map(|(name, sum)| (name.to_string(), sum / f64::from(moments.max(1))))
            .collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all.truncate(WHO);
        all
    }

    /// Headroom did something at this moment that the graph should show.
    pub fn mark(&mut self, time: f64, words: &str) {
        self.marks.retain(|(at, _)| time - at <= KEEP_SECONDS);
        // What happens within a few seconds is one event.
        match self.marks.back_mut() {
            Some(last) if time - last.0 < 5.0 => last.1 = words.into(),
            _ => self.marks.push_back((time, words.into())),
        }
    }

    /// Where those moments are, from left (0) to right (1).
    pub fn marks(&self, now: f64, view: View) -> impl Iterator<Item = (f64, &str)> {
        let left = now - view.ago - view.span;
        { self.marks.iter() }
            .map(move |(time, words)| ((time - left) / view.span, words.as_str()))
            .filter(|(at, _)| (0.0..=1.0).contains(at))
    }

    /// The app that took much more at this moment than half a minute earlier, and how much more.
    pub fn rose(&self, series: Series, now: f64, view: View, at: f64) -> Option<(String, f64)> {
        let then = self.who(series, now, view, at);
        let before = self.who(series, now, View::new(view.span, view.ago + EARLIER), at);
        // An app that was not among the largest had less than the smallest of them.
        let least = before.last()?.1;
        let worth = match series {
            Series::Memory => 100.0 * 1024.0 * 1024.0,
            _ => 0.1,
        };
        { then.into_iter() }
            .map(|(name, value)| {
                let was = before.iter().find(|b| b.0 == name).map_or(least, |b| b.1);
                (name, value - was)
            })
            .filter(|(_, more)| *more >= worth)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Now, on average and at most, for one core over the last readings.
    pub fn core(&self, index: usize) -> Option<(f64, f64, f64)> {
        let all: Vec<f64> = { self.cores.iter() }
            .filter_map(|c| c.get(index).map(|v| f64::from(*v)))
            .collect();
        let sum: f64 = all.iter().sum();
        let high = all.iter().copied().fold(0.0, f64::max);
        Some((*all.last()?, sum / all.len() as f64, high))
    }

    pub fn latest_time(&self) -> f64 {
        self.times.back().copied().unwrap_or_default()
    }

    pub fn latest(&self, series: Series) -> Option<f64> {
        self.values[series as usize].back().copied().flatten()
    }

    /// Every reading of the last hour as a table that any spreadsheet can open.
    pub fn table(&self) -> String {
        let mut text = String::from(
            "seconds ago,memory %,processor %,busiest drive %,download bytes per second,upload bytes per second,graphics %,battery %,temperature C,processor MHz,processor chip watts\r\n",
        );
        let now = self.latest_time();
        for (i, time) in self.times.iter().enumerate() {
            let _ = write!(text, "{:.0}", now - time);
            for series in Series::ALL {
                text.push(',');
                if let Some(value) = self.values[series as usize].get(i).copied().flatten() {
                    let shown = if series.is_share() {
                        value * 100.0
                    } else {
                        value
                    };
                    let _ = write!(text, "{shown:.1}");
                }
            }
            text.push_str("\r\n");
        }
        text
    }

    fn points(&self, series: Series) -> impl Iterator<Item = (f64, Option<f64>)> {
        let values = self.values[series as usize].iter().copied();
        self.times.iter().copied().zip(values)
    }

    fn seen(&self, series: Series, now: f64, view: View) -> impl Iterator<Item = (f64, f64)> {
        let right = now - view.ago;
        self.points(series)
            .filter(move |(t, _)| *t >= right - view.span - 0.01 && *t <= right + 0.01)
            .filter_map(|(t, v)| Some((t, v?)))
    }

    /// Lowest and highest value on show.
    pub fn range(&self, series: Series, now: f64, view: View) -> Option<(f64, f64)> {
        self.seen(series, now, view)
            .map(|(_, v)| (v, v))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Average over the last `seconds`, or None without enough readings to be fair.
    pub fn average(&self, series: Series, seconds: f64) -> Option<f64> {
        let now = self.latest_time();
        if self
            .times
            .front()
            .is_none_or(|first| now - first < seconds * 0.8)
        {
            return None;
        }
        let view = View {
            span: seconds,
            ago: 0.0,
        };
        let (sum, count) = self
            .seen(series, now, view)
            .fold((0.0, 0u32), |(sum, n), (_, v)| (sum + v, n + 1));
        (count > 0).then(|| sum / f64::from(count))
    }

    /// The value at the top of the chart. Shares always run to 100%, so a small wobble never looks big.
    pub fn top(&self, series: Series, now: f64, view: View) -> f64 {
        if series.is_share() {
            return 1.0;
        }
        let highest = self.range(series, now, view).map_or(0.0, |r| r.1);
        // Whole steps, and never so few that a small wobble looks big.
        let steps = match series {
            Series::Heat => Some((10.0, 100.0)),
            Series::Speed => Some((1000.0, 2000.0)),
            Series::Power => Some((5.0, 10.0)),
            _ => None,
        };
        if let Some((step, least)) = steps {
            return f64::max(least, (highest / step).ceil() * step);
        }
        // Halves, ones, twos and fives of KB or MB, so the label is a number people can read.
        let mut top = 100.0 * 1024.0;
        for factor in [2.0, 2.5, 2.048, 2.0, 2.5, 2.0].into_iter().cycle() {
            if top >= highest || top > 1e13 {
                break;
            }
            top *= factor;
        }
        top
    }

    /// How long the short stretch of time is that one point of a line stands for.
    fn stretch(&self, view: View) -> f64 {
        (view.span / DOTS).max(self.step.max(0.5))
    }

    /// The points of a line, in runs without a gap. A stretch begins at the same moment while time goes on, so a
    /// finished point moves but never changes its height.
    fn dots(&self, series: Series, now: f64, view: View) -> Vec<Vec<Dot>> {
        let step = self.step.max(0.5);
        let wide = self.stretch(view);
        let gap = (step * GAP_STEPS).max(wide * 1.5);
        let single = wide < step * 1.5;
        let right = now - view.ago;
        let left = right - view.span;
        let mut runs: Vec<Vec<Dot>> = Vec::new();
        // The stretch that is being added up: its number, how many, sum of times and values, highest.
        let mut open: Option<(f64, f64, f64, f64, f64)> = None;
        let mut last = f64::NEG_INFINITY;
        let mut missing = false;
        let close = |open: &mut Option<(f64, f64, f64, f64, f64)>, runs: &mut Vec<Vec<Dot>>| {
            if let (Some((_, n, times, values, high)), Some(run)) = (open.take(), runs.last_mut()) {
                run.push(Dot {
                    time: times / n,
                    value: values / n,
                    high,
                });
            }
        };
        for (time, value) in self.points(series) {
            // One point past each edge, so the line reaches the edges.
            if time < left - gap.max(REST) || time > right + gap {
                continue;
            }
            let Some(value) = value else {
                missing = true;
                continue;
            };
            let most = if missing { gap } else { gap.max(REST) };
            missing = false;
            if time - last > most {
                close(&mut open, &mut runs);
                runs.push(Vec::new());
            }
            last = time;
            let number = if single { time } else { (time / wide).floor() };
            if open.is_some_and(|o| o.0 != number) {
                close(&mut open, &mut runs);
            }
            let (n, times, values, high) =
                open.map_or((0.0, 0.0, 0.0, 0.0), |o| (o.1, o.2, o.3, o.4));
            open = Some((
                number,
                n + 1.0,
                times + time,
                values + value,
                f64::max(high, value),
            ));
        }
        close(&mut open, &mut runs);
        runs
    }

    /// A smooth line through the points as path commands, in a box of this size. It never swings past a reading.
    pub fn path(
        &self,
        series: Series,
        now: f64,
        view: View,
        (width, height): (f64, f64),
        top: f64,
        part: Part,
    ) -> String {
        if part == Part::Peaks && self.stretch(view) < self.step.max(0.5) * 1.5 {
            return String::new();
        }
        let left = now - view.ago - view.span;
        let mut path = String::new();
        if part == Part::Bridge {
            let place = |dot: &Dot| {
                (
                    (dot.time - left) / view.span * width,
                    height * (1.0 - (dot.value / top).clamp(0.0, 1.0)),
                )
            };
            for (a, b) in self.holes(series, now, view) {
                if b.time - a.time <= BRIDGE {
                    dashes(&mut path, place(&a), place(&b));
                }
            }
            return path;
        }
        for run in self.dots(series, now, view) {
            let points: Vec<(f64, f64)> = { run.iter() }
                .map(|dot| {
                    let value = if part == Part::Peaks {
                        dot.high
                    } else {
                        dot.value
                    };
                    (
                        (dot.time - left) / view.span * width,
                        height * (1.0 - (value / top).clamp(0.0, 1.0)),
                    )
                })
                .collect();
            let (Some(first), Some(last)) = (points.first(), points.last()) else {
                continue;
            };
            if part != Part::Line && points.len() < 2 {
                continue;
            }
            curve(&mut path, &points);
            if part != Part::Line {
                // Writing to a String cannot fail.
                let _ = write!(
                    path,
                    "L {:.1} {height:.1} L {:.1} {height:.1} Z ",
                    last.0, first.0
                );
            }
        }
        path
    }

    /// The last point before and the first one after each time without readings.
    fn holes(&self, series: Series, now: f64, view: View) -> Vec<(Dot, Dot)> {
        let runs = self.dots(series, now, view);
        runs.windows(2)
            .filter_map(|two| Some((*two[0].last()?, *two[1].first()?)))
            .collect()
    }

    /// How many seconds without readings there were at this place of the graph.
    pub fn hole(&self, series: Series, now: f64, view: View, at: f64) -> Option<f64> {
        let wanted = now - view.ago - view.span + at.clamp(0.0, 1.0) * view.span;
        self.holes(series, now, view)
            .iter()
            .find(|(a, b)| (a.time..=b.time).contains(&wanted))
            .map(|(a, b)| b.time - a.time)
    }

    /// Whether a time without readings is so short that the laptop was more likely too busy than asleep.
    pub fn short(hole: f64) -> bool {
        hole <= BRIDGE
    }

    /// The middle of the stretch under the pointer, so a pointer that moves inside one changes nothing.
    pub fn snap(&self, view: View, at: f64) -> f64 {
        let count = (view.span / self.stretch(view)).round().max(1.0);
        ((at.clamp(0.0, 1.0) * count).floor().min(count - 1.0) + 0.5) / count
    }

    /// The point of the line nearest to the pointer: where it is from left (0) to right (1), how long ago that was, and
    /// its value. None inside a gap.
    pub fn at(&self, series: Series, now: f64, view: View, at: f64) -> Option<(f64, f64, f64)> {
        let left = now - view.ago - view.span;
        let wanted = left + at.clamp(0.0, 1.0) * view.span;
        let far = (self.step.max(0.5) * GAP_STEPS / 2.0).max(self.stretch(view));
        // Anywhere along a line counts, also between two readings that are far apart.
        let along = |run: &Vec<Dot>| {
            let ends = run.first().zip(run.last());
            ends.is_some_and(|(a, b)| (a.time - far..=b.time + far).contains(&wanted))
        };
        let near = { self.dots(series, now, view).into_iter() }
            .filter(along)
            .flatten()
            .min_by(|a, b| (a.time - wanted).abs().total_cmp(&(b.time - wanted).abs()))?;
        let place = ((near.time - left) / view.span).clamp(0.0, 1.0);
        Some((place, (now - near.time).max(0.0), near.value))
    }

    /// The part of a graph between two places, which run from 0 (left) to 1 (right) and come in any order. It can be shorter
    /// than a whole graph may be.
    pub fn part(view: View, a: f64, b: f64) -> View {
        let (a, b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        View {
            span: (b - a).abs() * view.span,
            ago: view.ago + (1.0 - a.max(b)) * view.span,
        }
    }

    /// Lowest, average and highest reading on show.
    pub fn stats(&self, series: Series, now: f64, view: View) -> Option<(f64, f64, f64)> {
        let (low, high) = self.range(series, now, view)?;
        let (sum, count) = self
            .seen(series, now, view)
            .fold((0.0, 0u32), |(sum, n), (_, v)| (sum + v, n + 1));
        Some((low, sum / f64::from(count.max(1)), high))
    }
}

/// The moments that get a name under a graph, from the left: place (0 to 1) and words. Always round numbers.
pub fn ticks(view: View) -> Vec<(f64, String)> {
    let step = [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0]
        .into_iter()
        .find(|step| view.span / step <= 5.0)
        .unwrap_or(900.0);
    let first = (view.ago / step - 1e-6).ceil() as u32;
    let mut all: Vec<(f64, String)> = (first..)
        .map(|i| f64::from(i) * step)
        .take_while(|ago| *ago <= view.ago + view.span + 1e-6)
        .map(|ago| {
            let place = 1.0 - (ago - view.ago) / view.span;
            let seconds = ago.round() as u64;
            let words = match seconds {
                0 => "now".into(),
                _ if seconds >= 60 && seconds.is_multiple_of(60) => {
                    format!("{} min ago", seconds / 60)
                }
                1..=119 => format!("{seconds} s ago"),
                _ => format!("{}:{:02} min ago", seconds / 60, seconds % 60),
            };
            (place.clamp(0.0, 1.0), words)
        })
        .collect();
    all.reverse();
    all
}

/// A straight dashed line from one point to the other.
fn dashes(path: &mut String, from: (f64, f64), to: (f64, f64)) {
    let (wide, high) = (to.0 - from.0, to.1 - from.1);
    let long = wide.hypot(high);
    let mut at = DASH;
    while at < long {
        let end = (at + DASH).min(long);
        let place = |at: f64| (from.0 + wide * at / long, from.1 + high * at / long);
        let ((x, y), (a, b)) = (place(at), place(end));
        // Writing to a String cannot fail.
        let _ = write!(path, "M {x:.1} {y:.1} L {a:.1} {b:.1} ");
        at += 2.0 * DASH;
    }
}

/// A smooth curve through all points that stays between each two neighbours (Fritsch and Butland's slopes).
fn curve(path: &mut String, points: &[(f64, f64)]) {
    let Some(first) = points.first() else { return };
    // Writing to a String cannot fail.
    let _ = write!(path, "M {:.1} {:.1} ", first.0, first.1);
    if points.len() == 1 {
        let _ = write!(path, "L {:.1} {:.1} ", first.0 + 1.0, first.1);
        return;
    }
    let rise: Vec<f64> = { points.windows(2) }
        .map(|p| (p[1].1 - p[0].1) / (p[1].0 - p[0].0).max(1e-6))
        .collect();
    let slope = |i: usize| -> f64 {
        let before = i.checked_sub(1).and_then(|i| rise.get(i)).copied();
        match (before, rise.get(i).copied()) {
            (Some(a), Some(b)) if a * b > 0.0 => 2.0 * a * b / (a + b),
            (Some(_), Some(_)) | (None, None) => 0.0,
            (Some(only), None) | (None, Some(only)) => only,
        }
    };
    for (i, pair) in points.windows(2).enumerate() {
        let (from, to) = (pair[0], pair[1]);
        let third = (to.0 - from.0) / 3.0;
        let _ = write!(
            path,
            "C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} ",
            from.0 + third,
            from.1 + slope(i) * third,
            to.0 - third,
            to.1 - slope(i + 1) * third,
            to.0,
            to.1
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_part_is_measured_alone() {
        let view = View::new(120.0, 60.0);
        let part = History::part(view, 0.75, 0.5);
        assert_eq!((part.span, part.ago), (30.0, 90.0), "in any order");
        assert_eq!(History::part(view, -1.0, 2.0), view, "never outside");
        assert_eq!(length_text(part.span), "30 seconds");
        assert_eq!(length_text(0.2), "1 second");
        assert_eq!(length_text(130.0), "2 min 10 s");
    }

    #[test]
    fn a_peak_names_the_app_that_grew() {
        let app = |name: &str, memory: u64, cpu| App {
            name: name.into(),
            processes: 1,
            memory: memory << 20,
            cpu,
        };
        let mut history = History::default();
        for i in 0..60 {
            let late = i >= 40;
            history.push(f64::from(i) * 2.0, 2.0, [None; Series::ALL.len()]);
            let apps = [
                app("browser", 900, 0.05),
                app(
                    "editor",
                    if late { 700 } else { 300 },
                    if late { 0.6 } else { 0.02 },
                ),
            ];
            history.push_who(&apps, &[]);
        }
        let now = history.latest_time();
        let view = View::new(SHORTEST_SPAN, 0.0);
        let half = |ago| View::new(SHORTEST_SPAN, ago);
        let rose = |series, view| history.rose(series, now, view, 1.0);
        assert_eq!(
            rose(Series::Memory, view),
            None,
            "it has been like this for long"
        );
        let (name, more) = rose(Series::Memory, half(20.0)).expect("grew");
        assert_eq!((name.as_str(), more), ("editor", f64::from(400 << 20)));
        let (name, more) = rose(Series::Processor, half(20.0)).expect("grew");
        assert!(name == "editor" && (more - 0.58).abs() < 1e-9);
        assert_eq!(rose(Series::Disk, half(20.0)), None);
    }

    fn filled(count: usize, value: impl Fn(usize) -> Option<f64>) -> History {
        let mut history = History::default();
        for i in 0..count {
            let mut values = [None; 10];
            values[Series::Processor as usize] = value(i);
            values[Series::Download as usize] = value(i).map(|v| v * 1e6);
            history.push((i * 2) as f64, 2.0, values);
        }
        history
    }

    #[test]
    fn zoom_keeps_the_moment_under_the_pointer() {
        let view = View::new(600.0, 300.0);
        for at in [0.0, 0.3, 1.0] {
            let moment = |v: View| v.ago + (1.0 - at) * v.span;
            assert!((moment(view.zoom(0.5, at)) - moment(view)).abs() < 1e-6);
        }
    }

    #[test]
    fn views_never_leave_the_hour() {
        for factor in [0.0, 1e-9, 1.0, 1e9, f64::NAN] {
            for start in [
                View::default(),
                View::new(3600.0, 9e9),
                View::new(20.0, 3580.0),
            ] {
                for view in [start.zoom(factor, 0.7), start.pan(50.0), start.pan(-50.0)] {
                    assert!(view.span >= SHORTEST_SPAN && view.ago >= 0.0);
                    assert!(view.span + view.ago <= KEEP_SECONDS + 1e-6);
                }
            }
        }
    }

    /// The numbers of a path, two by two.
    fn places(path: &str) -> Vec<(f64, f64)> {
        let all: Vec<f64> = { path.split_whitespace() }
            .filter_map(|word| word.parse().ok())
            .collect();
        all.chunks(2).map(|p| (p[0], p[1])).collect()
    }

    #[test]
    fn a_short_spike_survives_an_hour_long_chart() {
        let history = filled(1800, |i| Some(if i == 700 { 1.0 } else { 0.1 }));
        let view = View::new(3600.0, 0.0);
        let draw = |part| history.path(Series::Processor, 3598.0, view, (800.0, 100.0), 1.0, part);
        let top = |path: &str| places(path).iter().fold(100.0, |a: f64, p| a.min(p.1));
        assert_eq!(top(&draw(Part::Peaks)), 0.0, "the spike reaches the top");
        assert!(top(&draw(Part::Line)) > 50.0, "the line is the average");
        assert!(
            draw(Part::Line).matches('C').count() <= 122,
            "and stays short"
        );
        let near = View::new(120.0, 0.0);
        let near = history.path(
            Series::Processor,
            3598.0,
            near,
            (800.0, 100.0),
            1.0,
            Part::Peaks,
        );
        assert_eq!(near, "", "every reading is in the line already");
    }

    #[test]
    fn a_line_never_swings_past_its_readings() {
        let history = filled(60, |i| Some([0.2, 0.9, 0.9, 0.3, 0.31, 0.0][i % 6]));
        let line = history.path(
            Series::Processor,
            118.0,
            View::new(120.0, 0.0),
            (600.0, 100.0),
            1.0,
            Part::Line,
        );
        let places = places(&line);
        assert_eq!(places.len(), 1 + 59 * 3);
        assert!(places.iter().all(|p| (10.0..=100.0).contains(&p.1)));
        // Between two readings of 90% the line is flat.
        assert_eq!(places[4..7].iter().map(|p| p.1).sum::<f64>(), 30.0);
    }

    #[test]
    fn finished_points_keep_their_height_while_time_goes_on() {
        let value = |i: usize| Some(((i * 7) % 10) as f64 / 10.0);
        let (early, late) = (filled(600, value), filled(604, value));
        let view = View::new(1200.0, 0.0);
        let before = early.dots(Series::Processor, 1198.0, view).concat();
        let after = late.dots(Series::Processor, 1206.0, view).concat();
        for dot in &before[2..before.len() - 1] {
            assert!(after.contains(dot), "{dot:?}");
        }
        assert_eq!(early.snap(view, 0.511), early.snap(view, 0.512));
    }

    #[test]
    fn missing_readings_are_gaps() {
        let history = filled(30, |i| (!(10..14).contains(&i)).then_some(0.5));
        let view = View::new(60.0, 0.0);
        let path = history.path(
            Series::Processor,
            58.0,
            view,
            (600.0, 100.0),
            1.0,
            Part::Line,
        );
        assert_eq!(path.matches('M').count(), 2);
        assert_eq!(history.at(Series::Processor, 58.0, view, 0.4), None);
        // The hole is bridged with dashes, and somebody who points at it is told how long it was.
        let size = (600.0, 100.0);
        let bridge = history.path(Series::Processor, 58.0, view, size, 1.0, Part::Bridge);
        assert!(bridge.matches('M').count() > 3, "{bridge}");
        assert_eq!(history.hole(Series::Processor, 58.0, view, 0.4), Some(10.0));
        assert_eq!(history.hole(Series::Processor, 58.0, view, 0.9), None);
        let whole = filled(30, |_| Some(0.5));
        let none = whole.path(Series::Processor, 58.0, view, size, 1.0, Part::Bridge);
        assert!(none.is_empty(), "{none}");
        let (place, ago, value) = history.at(Series::Processor, 58.0, view, 1.0).expect("now");
        assert_eq!((place, ago, value), (1.0, 0.0, 0.5));
        assert_eq!(
            history.stats(Series::Processor, 58.0, view),
            Some((0.5, 0.5, 0.5))
        );
    }

    #[test]
    fn readings_from_before_the_window_opened_are_a_line_and_not_dots() {
        let mut history = History::default();
        for i in 0..6 {
            history.push(f64::from(i) * 10.0, 10.0, [Some(0.2); 10]);
        }
        for i in 0..30 {
            history.push(51.0 + f64::from(i), 1.0, [Some(0.4); 10]);
        }
        let view = View::new(80.0, 0.0);
        assert_eq!(history.dots(Series::Processor, 80.0, view).len(), 1);
        let (_, ago, value) = history.at(Series::Processor, 80.0, view, 0.3).expect("one");
        assert_eq!((ago, value), (60.0, 0.2));
        // A laptop that slept is still a gap.
        history.push(500.0, 1.0, [Some(0.4); 10]);
        assert_eq!(
            history
                .dots(Series::Processor, 500.0, View::new(600.0, 0.0))
                .len(),
            2
        );
    }

    #[test]
    fn slow_readings_leave_no_holes() {
        let mut history = History::default();
        for i in 0..30 {
            history.push(f64::from(i) * 5.3, 5.0, [Some(0.4); 10]);
        }
        let view = View::new(120.0, 0.0);
        let runs = history.dots(Series::Processor, 29.0 * 5.3, view);
        assert_eq!(runs.len(), 1);
        for at in 0..=100 {
            let at = f64::from(at) / 100.0;
            assert!(
                history
                    .at(Series::Processor, 29.0 * 5.3, view, at)
                    .is_some()
            );
        }
    }

    #[test]
    fn moments_under_a_graph_are_round_and_in_order() {
        let words = |view| -> Vec<String> { ticks(view).into_iter().map(|t| t.1).collect() };
        assert_eq!(
            words(View::default()),
            ["2 min ago", "90 s ago", "1 min ago", "30 s ago", "now"]
        );
        assert_eq!(
            words(View::new(3600.0, 0.0)),
            [
                "60 min ago",
                "45 min ago",
                "30 min ago",
                "15 min ago",
                "now"
            ]
        );
        for span in [20.0, 33.0, 77.0, 120.0, 240.0, 600.0, 1000.0, 3600.0] {
            for ago in [0.0, 3.0, 61.0, 500.0] {
                let ticks = ticks(View::new(span, ago));
                assert!((2..=6).contains(&ticks.len()), "{span} {ago} {ticks:?}");
                assert!(ticks.is_sorted_by(|a, b| a.0 < b.0));
            }
        }
    }

    #[test]
    fn old_readings_are_dropped_and_time_only_moves_forward() {
        let mut history = filled(4000, |_| Some(0.5));
        assert!(history.times.len() <= 1802);
        let length = history.times.len();
        history.push(5.0, 2.0, [None; 10]);
        assert_eq!(history.times.len(), length);
    }

    #[test]
    fn averages_wait_for_enough_readings() {
        assert_eq!(
            filled(5, |_| Some(1.0)).average(Series::Processor, 30.0),
            None
        );
        assert_eq!(
            filled(30, |_| Some(0.5)).average(Series::Processor, 30.0),
            Some(0.5)
        );
    }

    #[test]
    fn speed_charts_choose_a_top_that_fits() {
        let history = filled(30, |_| Some(3.0));
        let top = history.top(Series::Download, 58.0, View::default());
        assert!((3e6..2e7).contains(&top), "{top}");
        assert_eq!(history.top(Series::Processor, 58.0, View::default()), 1.0);
    }

    #[test]
    fn the_table_leaves_missing_readings_empty() {
        let table = filled(2, |i| (i == 1).then_some(0.5)).table();
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "2,,,,,,,,,,");
        assert_eq!(lines[2], "0,,50.0,,500000.0,,,,,,");
        assert!(lines.iter().all(|l| l.matches(',').count() == 10));
    }

    #[test]
    fn text_reads_naturally() {
        assert_eq!(speed_text(0.0), "0 KB/s");
        assert_eq!(speed_text(2_621_440.0), "2.5 MB/s");
        assert_eq!(time_text(1.0), "now");
        assert_eq!(time_text(125.0), "2 min 5 s ago");
        assert_eq!(time_text(180.0), "3 min ago");
    }

    #[test]
    fn a_peak_can_be_explained_by_the_apps_of_that_moment() {
        let app = |name: &str, cpu, memory| App {
            name: name.into(),
            processes: 1,
            memory,
            cpu,
        };
        let mut history = History::default();
        for i in 0..100 {
            history.push(f64::from(i), 1.0, [Some(0.5); 10]);
            let peak = if (40..50).contains(&i) { 0.9 } else { 0.01 };
            history.push_who(
                &[
                    app("notes", 0.05, 900),
                    app("video", peak, 100),
                    app("quiet", 0.0, 10),
                ],
                &[0.2, peak],
            );
        }
        let view = View::new(100.0, 0.0);
        let then = history.who(Series::Processor, 99.0, view, 0.46);
        assert_eq!(then[0].0, "video");
        assert!(then[0].1 > 0.8);
        let now = history.who(Series::Processor, 99.0, view, 1.0);
        assert_eq!(now[0].0, "notes");
        assert!(
            now.iter().all(|(name, _)| name != "quiet"),
            "nothing used, nothing said"
        );
        assert_eq!(history.who(Series::Memory, 99.0, view, 0.46)[0].0, "notes");
        assert!(history.who(Series::Download, 99.0, view, 0.46).is_empty());
        let (now, average, high) = history.core(1).expect("core");
        assert!(now < 0.02 && high > 0.89 && average > now && average < high);
        assert_eq!(history.core(7), None);
    }

    #[test]
    fn speed_and_power_have_their_own_words_and_scale() {
        assert_eq!(Series::Speed.text(2849.0), "2.8 GHz");
        assert_eq!(Series::Power.text(13.24), "13.2 W");
        let mut history = History::default();
        let mut values = [None; 10];
        values[Series::Speed as usize] = Some(3120.0);
        values[Series::Power as usize] = Some(3.0);
        history.push(1.0, 1.0, values);
        let view = View::default();
        assert_eq!(history.top(Series::Speed, 1.0, view), 4000.0);
        assert_eq!(history.top(Series::Power, 1.0, view), 10.0);
    }
}
