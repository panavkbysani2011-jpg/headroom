//! "What was going on then?" Shows the memory of the last 30 days and answers questions about a time.

use crate::{
    app::Controller,
    keeper::{self, past_of},
    kit::{News, model},
    ui::{
        Charts, HardRow, LineRow, Main, OneApp, Page as Which, Past, PastMark, PastMinute,
        PastSpot, Watchdog,
    },
};
use headroom_core::{
    diagnose::plain,
    growth::path,
    past::{Cell, DAYS, HOUR, MINUTE, Minute, Stretch, hardest, joined, named, tell, who},
    reply::{Bar, Does, Reply},
    size_text,
    story::{Event, What},
    today,
};
use slint::{ComponentHandle, ModelRc};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const DAY: u64 = 86_400;
const SQUARES: u64 = DAYS * 24;
/// Rows of the hardest times.
const HARD: usize = 5;
/// Average memory below this is drawn as the lightest square, and a processor above this as the strongest. An average
/// hour never fills a processor, and memory is never empty, so the whole scale would show one colour.
const MEMORY_FROM: f64 = 0.4;
const PROCESSOR_TO: f64 = 0.6;

/// Parts of a day in its picture, five minutes each. As many as the pointer can tell apart.
const PARTS: usize = 288;
const PART: u64 = DAY / PARTS as u64;
/// An event this close to the pointer is named, in seconds.
const NEAR: u64 = 8 * MINUTE;
/// Today goes on, so its picture is read again after this long.
const FRESH: Duration = Duration::from_secs(60);

/// Everything about the 30 days that is needed for the picture. Hours are on the clock on the wall.
/// What is over does not change any more, so it is read from the drive once and only added to after that.
#[derive(Clone, Debug, Default)]
pub struct Whole {
    cells: BTreeMap<u64, Cell>,
    hard: Vec<Stretch>,
    /// The same without the hour that still goes on, and where that hour begins on the world clock.
    done: BTreeMap<u64, Cell>,
    pieces: Vec<Stretch>,
    until: u64,
    ahead: i64,
}

#[derive(Default)]
pub struct Page {
    whole: Whole,
    measure: i32,
    /// The start of the open hour on the clock on the wall, and what is known about it.
    hour: Option<u64>,
    minutes: Vec<Minute>,
    /// The minute that is open, from the start of the hour, and the one to open as soon as its hour is there.
    minute: Option<u64>,
    next_minute: Option<u64>,
    day: Day,
}

/// The open day: its start on the clock on the wall, all its minutes, and its two lines.
#[derive(Default)]
struct Day {
    start: Option<u64>,
    minutes: Vec<Minute>,
    memory: Vec<Option<f64>>,
    processor: Vec<Option<f64>>,
    read: Option<Instant>,
    tick: i32,
}

#[cfg(test)]
impl Whole {
    /// Shows the same picture.
    pub fn same(&self, other: &Whole) -> bool {
        let counts = |w: &Whole| -> Vec<(u64, u32, u32, u32)> {
            { w.cells.iter() }
                .map(|(hour, c)| (*hour, c.known, c.busy, c.tight))
                .collect()
        };
        counts(self) == counts(other) && self.hard == other.hard
    }
}

impl Day {
    /// Puts the minutes together to parts of the picture. `ahead` as below.
    fn draw(&mut self, start: u64, minutes: Vec<Minute>, ahead: i64) {
        let mut sums = vec![(0.0, 0.0, 0.0); PARTS];
        for minute in &minutes {
            let gone = wall(minute.at, ahead).checked_sub(start);
            if let Some(sum) = gone.and_then(|g| sums.get_mut((g / PART) as usize)) {
                *sum = (sum.0 + 1.0, sum.1 + minute.memory, sum.2 + minute.processor);
            }
        }
        let known = |sum: &(f64, f64, f64)| sum.0 > 0.0;
        self.memory = sums.iter().map(|s| known(s).then(|| s.1 / s.0)).collect();
        self.processor = sums.iter().map(|s| known(s).then(|| s.2 / s.0)).collect();
        self.start = Some(start);
        self.minutes = minutes;
        self.read = Some(Instant::now());
        self.tick += 1;
    }

    /// Nothing has to be read to open an hour of this day.
    fn has(&self, start: u64, here: u64) -> bool {
        self.start == Some(start)
            && (start + DAY <= here || self.read.is_some_and(|t| t.elapsed() < FRESH))
    }
}

/// Seconds that the clock on the wall is ahead of the world clock.
fn ahead() -> i64 {
    today::ahead(keeper::now(), &headroom_win::local_time())
}

fn wall(at: u64, ahead: i64) -> u64 {
    at.saturating_add_signed(ahead)
}

/// Reads all 30 days at once, to compare it with reading only what is new.
#[cfg(test)]
pub fn whole(now: u64, ahead: i64, read: impl FnOnce(&mut dyn FnMut(Vec<Minute>))) -> Whole {
    more(Whole::default(), now, ahead, |_, each| read(each))
}

/// Adds what is new since the last time. `read` gets the moment from which on it is needed.
pub fn more(
    old: Whole,
    now: u64,
    ahead: i64,
    read: impl FnOnce(u64, &mut dyn FnMut(Vec<Minute>)),
) -> Whole {
    let oldest = now.saturating_sub(DAYS * DAY);
    // After a change of the clock every hour has another name.
    let mut whole = if old.ahead == ahead {
        old
    } else {
        Whole::default()
    };
    whole.ahead = ahead;
    let from = whole.until.max(oldest);
    let until = (now / HOUR * HOUR).max(from);
    let mut open: BTreeMap<u64, Cell> = BTreeMap::new();
    let mut fresh = Vec::new();
    read(from, &mut |mut minutes| {
        minutes.retain(|m| m.at >= from);
        let part = minutes.partition_point(|m| m.at < until);
        for (list, cells, hard) in [
            (&minutes[..part], &mut whole.done, &mut whole.pieces),
            (&minutes[part..], &mut open, &mut fresh),
        ] {
            for minute in list {
                let hour = wall(minute.at, ahead) / HOUR * HOUR;
                cells.entry(hour).or_default().add(minute);
            }
            hard.extend(hardest(list, usize::MAX));
        }
    });
    whole.until = until;
    let first = wall(oldest, ahead) / HOUR * HOUR;
    whole.done.retain(|hour, _| *hour >= first);
    whole.pieces.retain(|one| one.to > oldest);
    whole.cells = whole.done.clone();
    for (hour, cell) in open {
        whole.cells.entry(hour).or_default().join(&cell);
    }
    fresh.extend(whole.pieces.iter().cloned());
    whole.hard = joined(fresh, HARD);
    whole
}

/// The first hour of the picture. Its last day is today.
fn first(now: u64, ahead: i64) -> u64 {
    (wall(now, ahead) / DAY).saturating_sub(DAYS - 1) * DAY
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn lasted(stretch: &Stretch) -> String {
    let minutes = (stretch.to - stretch.from) / MINUTE;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} minutes"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn stutters(events: &[Event], from: u64, to: u64) -> usize {
    { events.iter() }
        .filter(|e| e.what == What::Stutter && (from..to).contains(&e.at))
        .count()
}

/// The apps of these minutes as lines with bars.
fn lines(minutes: &[Minute], by_memory: bool) -> Vec<LineRow> {
    let apps = who(minutes, by_memory);
    let size = |p: &headroom_core::past::Part| {
        if by_memory {
            p.memory as f64
        } else {
            p.processor
        }
    };
    let most = apps.first().map_or(1.0, size).max(1e-9);
    { apps.iter() }
        .map(|part| LineRow {
            name: plain(&part.app).into(),
            key: part.app.as_str().into(),
            size: if by_memory {
                size_text(part.memory)
            } else {
                percent(part.processor)
            }
            .into(),
            bar: (size(part) / most) as f32,
            open: 1,
            ..Default::default()
        })
        .collect()
}

/// The three that used the most, for the card beside the pointer.
fn lines_of_three(minutes: &[Minute], by_memory: bool) -> Vec<LineRow> {
    let mut rows = lines(minutes, by_memory);
    rows.truncate(3);
    rows
}

impl Controller {
    pub fn connect_past(&self, window: &Main) {
        let page = window.global::<Past>();
        let this = self.clone();
        page.on_start(move || {
            let known = this.state().borrow().past.whole.clone();
            this.apart(move |tell| {
                let (now, ahead) = (keeper::now(), ahead());
                tell(News::Past(Box::new(more(
                    known,
                    now,
                    ahead,
                    |from, each| {
                        past_of(from, u64::MAX, each);
                    },
                ))));
            });
        });
        let on = |act: fn(&Self, &Main, i32)| {
            let this = self.clone();
            move |value: i32| {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window, value);
                }
            }
        };
        page.on_choose_measure(on(|this, window, measure| {
            this.state().borrow_mut().past.measure = measure;
            this.show_past(window);
        }));
        page.on_choose(on(|this, _, index| {
            let from = first(keeper::now(), ahead()) + index.max(0) as u64 * HOUR;
            this.open_past(from);
        }));
        let this = self.clone();
        page.on_day_path(move |kind, width, height, _| {
            let state = this.state().borrow();
            let day = &state.past.day;
            let points = if kind == 2 {
                &day.processor
            } else {
                &day.memory
            };
            path(points, f64::from(width), f64::from(height), kind == 1).into()
        });
        let this = self.clone();
        page.on_spot(move |at, _| this.spot(at));
        let this = self.clone();
        page.on_choose_moment(move |at| {
            let Some(day) = this.state().borrow().past.day.start else {
                return;
            };
            let gone = (f64::from(at.clamp(0.0, 0.9999)) * DAY as f64) as u64;
            if day + gone > wall(keeper::now(), ahead()) {
                return;
            }
            this.state().borrow_mut().past.next_minute = Some(gone % HOUR / MINUTE);
            this.open_past(day + gone / HOUR * HOUR);
        });
        page.on_turn_day(on(|this, _, by| {
            let (now, ahead) = (keeper::now(), ahead());
            let Some(hour) = this.state().borrow().past.hour else {
                return;
            };
            let there = hour.saturating_add_signed(i64::from(by) * DAY as i64);
            let newest = wall(now, ahead) / HOUR * HOUR;
            this.open_past(there.clamp(first(now, ahead), newest));
        }));
        page.on_choose_minute(on(|this, window, minute| {
            this.state().borrow_mut().past.minute = u64::try_from(minute).ok();
            this.show_past(window);
        }));
        page.on_choose_hard(on(|this, window, index| {
            let ahead = ahead();
            let hour = {
                let page = &mut this.state().borrow_mut().past;
                let Some(one) = page.whole.hard.get(index.max(0) as usize) else {
                    return;
                };
                page.measure = i32::from(!one.memory);
                wall(one.from, ahead) / HOUR * HOUR
            };
            this.show_past(window);
            this.open_past(hour);
        }));
        let this = self.clone();
        page.on_open_app(move |name| {
            if let Some(window) = this.window().upgrade() {
                window.global::<OneApp>().invoke_look(name);
            }
        });
        let this = self.clone();
        window.global::<Charts>().on_look_back(move |memory| {
            if let Some(window) = this.window().upgrade() {
                this.state().borrow_mut().past.measure = i32::from(!memory);
                window.global::<Watchdog>().set_part(1);
                window.set_page(Which::Watchdog);
                this.show_past(&window);
            }
        });
        let this = self.clone();
        page.on_value(move |index, measure| this.square(index, measure).into());
        page.on_when(|index| {
            let (now, ahead) = (keeper::now(), ahead());
            let from = first(now, ahead) + index.max(0) as u64 * HOUR;
            named(from, from + HOUR, wall(now, ahead)).into()
        });
    }

    /// Opens one hour, which starts then on the clock on the wall. Its whole day is read with it, so that going through
    /// that day needs nothing from the drive any more.
    fn open_past(&self, hour: u64) {
        let day = hour / DAY * DAY;
        let known = {
            let state = self.state().borrow();
            let open = &state.past.day;
            open.has(day, wall(keeper::now(), ahead()))
        };
        if known && let Some(window) = self.window().upgrade() {
            return self.show_hour(&window, hour);
        }
        self.apart(move |tell| {
            let from = day.saturating_add_signed(-ahead());
            let mut minutes = Vec::new();
            past_of(from, from + DAY, |m| minutes.extend(m));
            tell(News::PastHour(hour, minutes));
        });
    }

    /// The learned things are deleted, so nothing of them stays on the page.
    pub fn forget_past(&self) {
        let page = &mut self.state().borrow_mut().past;
        *page = Page {
            measure: page.measure,
            ..Page::default()
        };
    }

    /// The page, open at this time.
    pub fn go_past(&self, window: &Main, at: u64) {
        window.global::<Watchdog>().set_part(1);
        window.set_page(Which::Watchdog);
        self.open_past(wall(at, ahead()) / HOUR * HOUR);
    }

    pub fn past_read(&self, window: &Main, whole: Whole) {
        let open = {
            let page = &mut self.state().borrow_mut().past;
            page.whole = whole;
            // The newest hour is there at once, so that nobody has to guess that squares can be clicked.
            (page.hour.is_none()).then(|| page.whole.cells.keys().next_back().copied())
        };
        window.global::<Past>().set_ready(true);
        self.show_past(window);
        if let Some(Some(hour)) = open {
            self.open_past(hour);
        }
    }

    pub fn past_hour(&self, window: &Main, hour: u64, minutes: Vec<Minute>) {
        let ahead = ahead();
        let mut state = self.state().borrow_mut();
        state.past.day.draw(hour / DAY * DAY, minutes, ahead);
        drop(state);
        self.show_hour(window, hour);
    }

    /// An hour of the day that is read already.
    fn show_hour(&self, window: &Main, hour: u64) {
        let from = hour.saturating_add_signed(-ahead());
        {
            let page = &mut self.state().borrow_mut().past;
            (page.hour, page.minute) = (Some(hour), page.next_minute.take());
            let inside = |m: &&Minute| (from..from + HOUR).contains(&m.at);
            page.minutes = page.day.minutes.iter().filter(inside).cloned().collect();
        }
        self.show_past(window);
    }

    /// What was going on at this part of the open day, 0 at midnight and 1 at the next one.
    fn spot(&self, at: f32) -> PastSpot {
        let state = self.state().borrow();
        let page = &state.past;
        let Some(start) = page.day.start else {
            return PastSpot::default();
        };
        let part = ((f64::from(at) * PARTS as f64) as usize).min(PARTS - 1);
        let ahead = ahead();
        let from = start + part as u64 * PART;
        let when = format!("{}:{:02}", from % DAY / HOUR, from % HOUR / MINUTE);
        let inside = |m: &&Minute| (from..from + PART).contains(&wall(m.at, ahead));
        let minutes: Vec<Minute> = page.day.minutes.iter().filter(inside).cloned().collect();
        let middle = from + PART / 2;
        let near = { state.watchdog.memory.events.iter() }
            .filter(|e| e.what == What::Stutter || e.helped())
            .map(|e| (wall(e.at, ahead).abs_diff(middle), e))
            .filter(|(gap, _)| *gap <= NEAR)
            .min_by_key(|(gap, _)| *gap);
        let note = near.map_or(String::new(), |(_, e)| {
            let at = wall(e.at, ahead);
            format!(
                "{}:{:02} {}",
                at % DAY / HOUR,
                at % HOUR / MINUTE,
                crate::watchdog::title(e)
            )
        });
        let lines = (page.day.memory.get(part).copied().flatten())
            .zip(page.day.processor.get(part).copied().flatten());
        let Some((memory, processor)) = lines else {
            return PastSpot {
                when: when.into(),
                note: note.into(),
                ..PastSpot::default()
            };
        };
        let rows = lines_of_three(&minutes, page.measure != 1);
        let all = |word: fn(&LineRow) -> &str| {
            rows.iter().map(word).collect::<Vec<_>>().join("\n").into()
        };
        PastSpot {
            known: true,
            memory: format!("Memory {} full", percent(memory)).into(),
            processor: format!("Processor {} busy", percent(processor)).into(),
            when: when.into(),
            names: all(|r| &r.name),
            amounts: all(|r| &r.size),
            note: note.into(),
        }
    }

    /// The picture of the open day: its name, what stood out, and its marks.
    fn show_day(&self, window: &Main) {
        let ui = window.global::<Past>();
        let state = self.state().borrow();
        let (day, ahead) = (&state.past.day, ahead());
        let Some(start) = day.start else { return };
        let here = wall(keeper::now(), ahead);
        let events = { state.watchdog.memory.events.iter() }
            .filter(|e| (start..start + DAY).contains(&wall(e.at, ahead)))
            .filter(|e| e.what == What::Stutter || e.helped());
        let marks: Vec<PastMark> = events
            .map(|e| PastMark {
                at: ((wall(e.at, ahead) - start) as f64 / DAY as f64) as f32,
                help: e.what != What::Stutter,
                text: crate::watchdog::title(e).into(),
            })
            .collect();
        let helped = marks.iter().filter(|m| m.help).count();
        let felt = marks.len() - helped;
        let times = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        let went = match (felt, helped) {
            (0, 0) => String::from("No stutter was noticed"),
            (0, _) => format!("No stutter, and Headroom helped {}", times(helped, "time")),
            (_, 0) => format!("{} noticed", times(felt, "stutter")),
            _ => format!(
                "{}, and Headroom helped {}",
                times(felt, "stutter"),
                times(helped, "time")
            ),
        };
        let fullest = { day.memory.iter().enumerate() }
            .filter_map(|(i, v)| Some((i, (*v)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let text = fullest.map_or("Nothing was recorded on this day.".into(), |(i, most)| {
            let at = i as u64 * PART;
            format!(
                "{went}. Memory was fullest at {}:{:02}, {}.",
                at / HOUR,
                at % HOUR / MINUTE,
                percent(most)
            )
        });
        ui.set_day_title(named(start, start + DAY, here).into());
        ui.set_day_text(text.into());
        ui.set_marks(model(marks));
        ui.set_has_before(start > first(keeper::now(), ahead));
        ui.set_has_after(start + DAY <= here);
        ui.set_day_tick(day.tick);
    }

    /// The words for one square.
    fn square(&self, index: i32, measure: i32) -> String {
        let state = self.state().borrow();
        let (now, ahead) = (keeper::now(), ahead());
        let hour = first(now, ahead) + index.max(0) as u64 * HOUR;
        if hour > wall(now, ahead) {
            return "Not yet".into();
        }
        if measure == 2 {
            let from = hour.saturating_add_signed(-ahead);
            return match stutters(&state.watchdog.memory.events, from, from + HOUR) {
                0 => "No stutter noticed".into(),
                1 => "1 stutter".into(),
                n => format!("{n} stutters"),
            };
        }
        let Some(cell) = state.past.whole.cells.get(&hour) else {
            return "Not recorded".into();
        };
        if measure == 0 {
            format!("Memory {} full", percent(cell.memory()))
        } else {
            format!("Processor {} busy", percent(cell.processor()))
        }
    }

    pub fn show_past(&self, window: &Main) {
        let ui = window.global::<Past>();
        let state = self.state().borrow();
        let (page, events) = (&state.past, &state.watchdog.memory.events);
        let (now, ahead) = (keeper::now(), ahead());
        let (here, start) = (wall(now, ahead), first(now, ahead));
        let by_memory = page.measure == 0;

        let mut counts: BTreeMap<u64, usize> = BTreeMap::new();
        for event in events.iter().filter(|e| e.what == What::Stutter) {
            *counts
                .entry(wall(event.at, ahead) / HOUR * HOUR)
                .or_default() += 1;
        }
        let most = counts
            .range(start..)
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(0)
            .max(1);
        let square = |hour: u64| -> f64 {
            let cell = page.whole.cells.get(&hour);
            match page.measure {
                0 => cell.map_or(-1.0, |c| {
                    (c.memory() - MEMORY_FROM).max(0.0) / (1.0 - MEMORY_FROM)
                }),
                1 => cell.map_or(-1.0, |c| (c.processor() / PROCESSOR_TO).min(1.0)),
                _ => match counts.get(&hour) {
                    Some(n) => (*n as f64 / most as f64).max(0.1),
                    None if cell.is_some() => 0.0,
                    None => -1.0,
                },
            }
        };
        let squares = (0..SQUARES).map(|i| square(start + i * HOUR) as f32);
        ui.set_hours(model(squares.collect()));
        ui.set_measure(page.measure);
        ui.set_low(
            match page.measure {
                0 => "40% or less",
                1 => "0%",
                _ => "None",
            }
            .into(),
        );
        ui.set_high(
            match page.measure {
                0 => "100%".into(),
                1 => "60% or more".into(),
                _ => format!("{most} in an hour"),
            }
            .into(),
        );
        let names = (0..DAYS).map(|day| {
            if !(DAYS - 1 - day).is_multiple_of(7) {
                return String::new();
            }
            match DAYS - 1 - day {
                0 => "Today".into(),
                n => format!("{n} days ago"),
            }
        });
        ui.set_days(model(names.map(Into::into).collect()));
        let known: u32 = page.whole.cells.values().map(|c| c.known).sum();
        ui.set_note(
            if known < 24 * 60 {
                "The picture fills up by itself while Headroom runs. Hours before this version came are empty."
            } else {
                ""
            }
            .into(),
        );
        let hard = page.whole.hard.iter().map(|one| HardRow {
            title: format!(
                "{} for {}",
                if one.memory {
                    "Memory was nearly full"
                } else {
                    "The processor was full"
                },
                lasted(one)
            )
            .into(),
            detail: format!(
                "{}. {} {}.",
                named(wall(one.from, ahead), wall(one.to, ahead), here),
                plain(&one.held.app),
                if one.memory {
                    format!("held the most, {}", size_text(one.held.memory))
                } else {
                    format!("worked the most, {}", percent(one.held.processor))
                }
            )
            .into(),
            memory: one.memory,
        });
        ui.set_hardest(model(hard.collect()));

        let Some(hour) = page.hour else {
            return ui.set_chosen(-1);
        };
        ui.set_chosen(match hour.checked_sub(start) {
            Some(gone) if gone / HOUR < SQUARES => (gone / HOUR) as i32,
            _ => -1,
        });
        ui.set_title(named(hour, hour + HOUR, here).into());
        self.show_day(window);
        let from = hour.saturating_add_signed(-ahead);
        let count = stutters(events, from, from + HOUR);
        ui.set_text(
            if hour > here {
                "This hour is still to come.".into()
            } else {
                tell(&page.minutes, count)
            }
            .into(),
        );
        let minutes = (0..60).map(|i| {
            let at = from + i * MINUTE;
            let when = format!("{}:{i:02}", hour % DAY / HOUR);
            let Some(minute) = page.minutes.iter().find(|m| m.at == at) else {
                return PastMinute {
                    share: -1.0,
                    value: "Not recorded".into(),
                    when: when.into(),
                    ..Default::default()
                };
            };
            let share = if by_memory {
                minute.memory
            } else {
                minute.processor
            };
            let rows = lines(std::slice::from_ref(minute), by_memory);
            let all = |word: fn(&LineRow) -> &str| {
                rows.iter().map(word).collect::<Vec<_>>().join("\n").into()
            };
            PastMinute {
                share: share as f32,
                value: format!(
                    "{} {}",
                    percent(share),
                    if by_memory { "full" } else { "busy" }
                )
                .into(),
                when: when.into(),
                names: all(|r| &r.name),
                amounts: all(|r| &r.size),
            }
        });
        let empty = page.minutes.is_empty();
        ui.set_minutes(if empty {
            ModelRc::default()
        } else {
            model(minutes.collect())
        });
        ui.set_minute(page.minute.map_or(-1, |m| m as i32));
        let one = page.minute.map(|m| from + m * MINUTE);
        let shown: Vec<Minute> = { page.minutes.iter() }
            .filter(|m| one.is_none_or(|at| m.at == at))
            .cloned()
            .collect();
        let time = page.minute.map_or("in this hour".into(), |m| {
            format!("at {}:{m:02}", hour % DAY / HOUR)
        });
        ui.set_apps_title(
            if by_memory {
                format!("Held the most memory {time}")
            } else {
                format!("Worked the most {time}")
            }
            .into(),
        );
        ui.set_apps(model(lines(&shown, by_memory)));
    }

    /// Someone asked about a time. Reads it and answers in the box.
    pub fn ask_past(&self, from: u64, to: u64) {
        self.apart(move |tell| {
            let ahead = ahead();
            let world = |at: u64| at.saturating_add_signed(-ahead);
            let mut minutes = Vec::new();
            past_of(world(from), world(to), |m| minutes.extend(m));
            tell(News::PastAsked(from, to, minutes));
        });
    }

    /// The answer about that time. `from` and `to` are on the clock on the wall.
    pub fn past_reply(&self, from: u64, to: u64, minutes: &[Minute], asked: &str) -> Reply {
        let ahead = ahead();
        let (now, start) = (keeper::now(), from.saturating_add_signed(-ahead));
        let count = {
            let state = self.state().borrow();
            let end = to.saturating_add_signed(-ahead);
            stutters(&state.watchdog.memory.events, start, end)
        };
        let hard = hardest(minutes, 1).pop();
        let by_memory = asked.to_lowercase().contains("memory")
            || hard.as_ref().is_some_and(|h| h.memory) && !asked.contains("processor");
        let mut text = tell(minutes, count);
        if let Some(one) = hard.as_ref().filter(|_| to - from > HOUR) {
            text += &format!(
                " The hardest part: {} was full for {}, {}.",
                if one.memory {
                    "memory"
                } else {
                    "the processor"
                },
                lasted(one),
                named(wall(one.from, ahead), wall(one.to, ahead), wall(now, ahead)).to_lowercase()
            );
        }
        let bars = lines(minutes, by_memory).into_iter().map(|line| Bar {
            name: line.name.into(),
            value: line.size.into(),
            share: f64::from(line.bar),
        });
        Reply {
            title: named(from, to, wall(now, ahead)),
            text,
            bars: bars.collect(),
            button: "Look at that time",
            does: Some(Does::Past(hard.map_or(start, |h| h.from))),
            next: vec!["What uses the memory?", "What happened yesterday?"],
            ..Reply::default()
        }
    }
}
