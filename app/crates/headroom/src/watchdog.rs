//! Fills the Watchdog page: the loop, the strip, what the model expects, the record and what is usual.

use crate::{
    app::Controller,
    keeper::{self, Memory, Order, Smooth, Stage, WhatIf},
    ui::{
        AheadRow, CauseRow, DayBar, DaysRow, EventRow, ExpectRow, FactRow, FoundRow, Growth,
        KnownRow, Live, Main, Options, Shape, SlotRow, Status, StopRow, UsualRow, Watchdog,
        WhatIfRow, WhoRow,
    },
};
use headroom_core::{
    self as core,
    auto::Learned,
    deep,
    diagnose::{plain, plain_list},
    fit::Fit,
    foresee::View,
    freeze::Freezes,
    model::HELP,
    moment::{Moment, Point},
    numbers::{self, Day, Opening},
    omens::Omen,
    risk::{LIMIT, UNEASY},
    size_text,
    smooth::Cause,
    story::{Event, Reading, What},
    watch::{Habit, Kind},
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::fs;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// Lines of the record on the page. The table that can be saved has all of them.
const MOST: usize = 40;
/// Lines of it on the first part of the page.
const NEWEST: usize = 5;
const MOST_KNOWN: usize = 12;
const MOST_HABITS: usize = 5;
const MOST_OPENINGS: usize = 6;

#[derive(Default)]
pub struct Page {
    pub memory: Memory,
    /// Whether an app does nothing any more and the person has to decide.
    pub stuck: bool,
    span: i32,
    filter: i32,
    /// The stop that is open, by its time.
    moment: Option<u64>,
}

impl Page {
    /// Whether this was found and nobody has read it yet.
    pub fn has(&self, kind: Kind) -> bool {
        self.memory.found.iter().any(|f| f.kind == kind)
    }
}

fn list<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<T>>()))
}

/// The same list with only what is different in it changed. A new list would be built and painted again as a whole with
/// every reading, also when nothing in it is new.
fn keep<T: Clone + PartialEq + 'static>(
    old: ModelRc<T>,
    rows: impl IntoIterator<Item = T>,
) -> ModelRc<T> {
    let rows: Vec<T> = rows.into_iter().collect();
    if old.row_count() != rows.len() {
        return list(rows);
    }
    for (i, row) in rows.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&row) {
            old.set_row_data(i, row);
        }
    }
    old
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "8 of 10"
fn tens(chance: f64) -> String {
    format!("{} of 10", (chance * 10.0).round().clamp(0.0, 10.0))
}

fn milliseconds(value: f64) -> String {
    match value {
        v if v < 1.0 => format!("{v:.2} ms"),
        v if v < 10.0 => format!("{v:.1} ms"),
        v => format!("{v:.0} ms"),
    }
}

/// For a sentence that goes on after a colon.
fn lower(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

fn cause_name(cause: Option<Cause>) -> &'static str {
    match cause {
        Some(Cause::Memory) => "Full memory",
        Some(Cause::Drive) => "A busy drive",
        Some(Cause::Heat) => "Heat or a power limit",
        Some(Cause::Processor) => "A busy processor",
        None => "The app itself, or a driver",
    }
}

fn stops(smooth: &Smooth) -> [StopRow; 5] {
    let stage = &smooth.stage;
    let now = match stage {
        Stage::Watching => 0,
        Stage::Trouble(_) => 1,
        Stage::Choosing { .. } => 2,
        Stage::Trying { .. } => 3,
        Stage::Keeping { .. } => 4,
    };
    let (cause, apps, times) = match stage {
        Stage::Watching => (None, String::new(), None),
        Stage::Trouble(cause) => (Some(*cause), String::new(), None),
        Stage::Choosing { cause, apps } => (Some(*cause), apps.join(", "), None),
        Stage::Trying {
            cause,
            apps,
            before,
        } => (Some(*cause), apps.join(", "), Some((*before, None))),
        Stage::Keeping { cause, apps, times } => (
            Some(*cause),
            apps.join(", "),
            times.map(|(before, after)| (before, Some(after))),
        ),
    };
    let texts = [
        if now == 0 {
            "Memory, processor, drive, heat, screen".to_string()
        } else {
            "Something was noticed".into()
        },
        cause.map_or("Nothing is wrong".into(), |c| {
            cause_name(Some(c)).to_string()
        }),
        if apps.is_empty() {
            "The fewest apps that help".into()
        } else {
            plain_list(&apps)
        },
        match times {
            None => "Time a small task twice".into(),
            Some((before, None)) => format!("{} before", milliseconds(before)),
            Some((before, Some(after))) => {
                format!("{} to {}", milliseconds(before), milliseconds(after))
            }
        },
        if now == 4 {
            "Kept until the trouble is over".into()
        } else {
            "Or take it back".to_string()
        },
    ];
    let names = [
        "Watch",
        "Find the cause",
        "Choose",
        "Measure",
        "Keep or undo",
    ];
    let mut at = 0;
    names.map(|name| {
        let state = match at {
            i if i < now => 2,
            i if i == now => 1,
            _ => 0,
        };
        let row = StopRow {
            name: name.into(),
            value: texts[at as usize].as_str().into(),
            state,
        };
        at += 1;
        row
    })
}

/// Seconds that the local clock is ahead of the world clock. In the west it is behind, and then this is a week less, so
/// that the hour and the day of the week are right everywhere.
fn ahead(now: u64) -> u64 {
    headroom_core::today::ahead(now, &headroom_win::local_time()).rem_euclid(7 * DAY as i64) as u64
}

fn clock(at: u64) -> String {
    format!("{:02}:{:02}", at % DAY / HOUR, at % HOUR / 60)
}

/// How many stutters and how many times help, in equal parts of the time shown.
fn counts(events: &[Event], start: u64, width: u64, parts: usize) -> Vec<(usize, usize)> {
    let mut all = vec![(0, 0); parts];
    for event in events.iter().filter(|e| e.at >= start) {
        if let Some(slot) = all.get_mut(((event.at - start) / width) as usize) {
            match event.what {
                What::Stutter => slot.0 += 1,
                What::Eased | What::Acted => slot.1 += 1,
                What::Undone | What::Left | What::Found => {}
            }
        }
    }
    all
}

struct Strip {
    slots: Vec<SlotRow>,
    hours: Vec<SharedString>,
    text: String,
}

fn strip(events: &[Event], now: u64, days: bool, ahead: u64) -> Strip {
    let (width, parts) = if days { (DAY, 30) } else { (HOUR / 2, 48) };
    // Whole parts, so that a column stays one hour or one day while time goes on.
    let end = ((now + ahead) / width + 1) * width - ahead;
    let start = end.saturating_sub(width * parts as u64);
    let all = counts(events, start, width, parts);
    let most = all
        .iter()
        .map(|(a, b)| (*a).max(*b))
        .max()
        .unwrap_or(0)
        .max(3) as f32;
    let slots = all.iter().enumerate().map(|(i, (stutters, helps))| {
        let begin = start + i as u64 * width;
        let when = if days {
            match parts - 1 - i {
                0 => "Today".into(),
                1 => "Yesterday".into(),
                n => format!("{n} days ago"),
            }
        } else {
            format!(
                "{} to {}",
                clock(begin + ahead),
                clock(begin + width + ahead)
            )
        };
        SlotRow {
            stutters: *stutters as f32 / most,
            helps: *helps as f32 / most,
            text: format!("{when}: {}, helped {helps}", count(*stutters, "stutter")).into(),
        }
    });
    let hours = if days {
        ["30 days ago", "20", "10", "Today"]
            .map(SharedString::from)
            .to_vec()
    } else {
        (0..=4)
            .map(|i| clock(start + ahead + i * 12 * HOUR / 2).into())
            .collect()
    };
    let sum = all.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    Strip {
        slots: slots.collect(),
        hours,
        text: format!(
            "{}, helped {}",
            count(sum.0, "stutter"),
            count(sum.1, "time")
        ),
    }
}

/// The last seven days, next to the seven before.
fn week(events: &[Event], now: u64) -> Vec<FactRow> {
    let between = |from: u64, to: u64| {
        let (from, to) = (now.saturating_sub(from * DAY), now.saturating_sub(to * DAY));
        events.iter().filter(move |e| e.at > from && e.at <= to)
    };
    let many = |what: What| {
        let these = |from, to| between(from, to).filter(|e| e.what == what).count();
        (these(7, 0), these(14, 7))
    };
    let known = events.iter().any(|e| e.at <= now.saturating_sub(7 * DAY));
    let (felt, felt_before) = many(What::Stutter);
    let (helped, taken) = (
        many(What::Eased).0 + many(What::Acted).0,
        many(What::Undone).0,
    );
    let tries = many(What::Eased).0 + taken;
    // How many times as fast, for each try that was measured and helped.
    let mut times: Vec<f64> = between(7, 0)
        .filter(|e| e.what == What::Eased)
        .filter_map(|e| e.times)
        .filter(|(before, after)| *before > 0.0 && *after > 0.0)
        .map(|(before, after)| before / after)
        .collect();
    times.sort_by(f64::total_cmp);
    let fact = |name: &str, value: String, meaning: String| FactRow {
        name: name.into(),
        value: value.into(),
        meaning: meaning.into(),
    };
    vec![
        fact(
            "Stutters this week",
            felt.to_string(),
            if known {
                format!("{felt_before} in the week before.")
            } else {
                "There is no week before to compare yet.".into()
            },
        ),
        fact(
            "Times it helped",
            helped.to_string(),
            "Only counted when the change was measured, or when it made room.".into(),
        ),
        fact(
            "Tries that worked",
            if tries == 0 {
                "None yet".into()
            } else {
                format!("{} of {tries}", tries - taken)
            },
            "The others were taken back at once.".into(),
        ),
        fact(
            "Usual gain",
            times
                .get(times.len() / 2)
                .map_or("Not known".into(), |t| format!("{t:.1} times")),
            "How much faster the small test ran after a change that helped.".into(),
        ),
    ]
}

pub fn title(event: &Event) -> String {
    match event.what {
        What::Stutter if event.apps.is_empty() => "A stutter".into(),
        What::Stutter => format!("A stutter in {}", plain_list(&event.apps)),
        What::Eased => format!("Helped by slowing down {}", plain_list(&event.apps)),
        What::Acted if event.cause.is_none() => "Repaired something".into(),
        What::Acted if event.apps.is_empty() => "Made room in everything at rest".into(),
        What::Acted => format!("Made room: {}", plain_list(&event.apps)),
        What::Undone => format!("Taken back: {}", plain_list(&event.apps)),
        What::Left => format!("Left alone: {}", plain_list(&event.apps)),
        What::Found if event.apps.is_empty() => "A slow trouble".into(),
        What::Found => format!("A slow trouble in {}", plain_list(&event.apps)),
    }
}

/// Stutters of the same app, one after another, are one line. The causes are counted above the record.
pub fn together(events: Vec<&Event>) -> Vec<(&Event, usize)> {
    let mut all: Vec<(&Event, usize)> = Vec::new();
    for event in events {
        match all.last_mut() {
            Some((last, many))
                if event.what == What::Stutter
                    && last.what == What::Stutter
                    && last.apps == event.apps =>
            {
                *many += 1;
            }
            _ => all.push((event, 1)),
        }
    }
    all
}

pub fn line(event: &Event, many: usize, now: u64) -> EventRow {
    let (shape, status) = match event.what {
        What::Stutter => (Shape::Pause, Status::Warning),
        What::Eased | What::Acted => (Shape::Shield, Status::Good),
        What::Undone | What::Left => (Shape::Fold, Status::Unknown),
        What::Found => (Shape::Watchdog, Status::Warning),
    };
    let most = event.times.map_or(1.0, |(a, b)| a.max(b).max(0.001));
    let (before, after) = event.times.unwrap_or((0.0, 0.0));
    let shown = |value: f64| event.times.map_or(String::new(), |_| milliseconds(value));
    // A line about leaving an app alone already says what was expected.
    let told = event.expected.filter(|_| event.what != What::Left);
    let expected = told.map_or(String::new(), |(times, chance)| {
        format!(
            "The model expected {times:.1} times as fast, and is right in {} such cases.",
            tens(chance)
        )
    });
    EventRow {
        when: keeper::ago(event.at, now).into(),
        title: match (many, event.apps.as_str()) {
            (1, _) => title(event),
            (n, "") => format!("{n} stutters"),
            (n, app) => format!("{n} stutters in {}", plain_list(app)),
        }
        .into(),
        text: if many > 1 {
            format!("The newest: {}", event.text)
        } else {
            event.text.clone()
        }
        .into(),
        shape,
        status,
        before: (before / most) as f32,
        after: (after / most) as f32,
        before_text: shown(before).into(),
        after_text: shown(after).into(),
        expected: expected.into(),
        moment: 0,
        open: false,
    }
}

/// So many things Headroom did are on Home.
const DID: usize = 3;

/// The picture of the minute before, and who did most.
fn moment_rows(moment: &Moment) -> (Vec<AheadRow>, Vec<WhoRow>) {
    type Value = fn(&Point) -> Option<f64>;
    let lines: [(&str, Value, f64); 3] = [
        ("Processor", |p| p.processor, 0.9),
        ("Memory", |p| p.memory, 0.9),
        ("Drive", |p| p.drive, 0.9),
    ];
    let lines = lines.into_iter().filter_map(|(name, value, limit)| {
        let past: Vec<f32> = moment
            .points
            .iter()
            .filter_map(|p| Some(value(p)? as f32))
            .collect();
        let (first, last) = (*past.first()?, *past.last()?);
        let most = past.iter().fold(0.0, |a: f32, b| a.max(*b));
        let outlook = match f64::from(last - first) {
            d if d > 0.15 => "Rose until it happened",
            d if d < -0.15 => "Fell before it happened",
            _ if f64::from(most) >= limit => "At its limit",
            _ => "Not the reason",
        };
        Some(AheadRow {
            name: name.into(),
            value: format!("{:.0}%", last * 100.0).into(),
            outlook: outlook.into(),
            coming: f64::from(most) >= limit,
            past: list(past),
            next: list([]),
            limit: limit as f32,
        })
    });
    let apps = moment.apps.iter().map(|a| WhoRow {
        name: plain(&a.app).into(),
        processor: format!("{:.0}%", a.processor * 100.0).into(),
        traffic: headroom_core::history::speed_text(a.traffic).into(),
        memory: headroom_core::size_text(a.memory).into(),
        share: a.processor.clamp(0.0, 1.0) as f32,
    });
    (lines.collect(), apps.collect())
}

fn fits(filter: i32, what: What) -> bool {
    match filter {
        1 => what == What::Stutter,
        2 => matches!(what, What::Eased | What::Acted | What::Undone | What::Left),
        3 => what == What::Found,
        _ => true,
    }
}

fn causes(events: &[Event]) -> Vec<CauseRow> {
    let felt: Vec<&Event> = events.iter().filter(|e| e.what == What::Stutter).collect();
    let mut all: Vec<(Option<Cause>, usize)> = Cause::ALL
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|cause| (cause, felt.iter().filter(|e| e.cause == cause).count()))
        .filter(|(_, n)| *n > 0)
        .collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let row = |(cause, n): (Option<Cause>, usize)| CauseRow {
        name: cause_name(cause).into(),
        count: n.to_string().into(),
        share: n as f32 / felt.len().max(1) as f32,
    };
    all.into_iter().map(row).collect()
}

/// Days that the page about freezes shows.
const FROZEN_DAYS: u64 = 14;
const FROZEN_SHOWN: usize = 12;

/// The last days, the oldest first, as they are called in the list.
fn frozen_days(now: u64) -> Vec<String> {
    { (0..FROZEN_DAYS).rev() }
        .map(|back| keeper::day_of(now - back * DAY))
        .collect()
}

fn frozen_title(times: usize) -> String {
    match times {
        0 => "Nothing stopped answering in the last 14 days".into(),
        1 => "One freeze in the last 14 days".into(),
        n => format!("{n} freezes in the last 14 days"),
    }
}

fn frozen_strip(freezes: &Freezes, days: &[String]) -> DaysRow {
    let counts = freezes.days(days);
    let most = counts.iter().max().copied().unwrap_or_default().max(1);
    let last: usize = counts.iter().rev().take(7).sum();
    let before: usize = counts.iter().rev().skip(7).sum();
    let bars = counts.iter().zip(days).map(|(n, day)| DayBar {
        share: *n as f32 / most as f32,
        text: format!("{day}: {n}").into(),
    });
    DaysRow {
        name: "Last 7 days".into(),
        value: last.to_string().into(),
        // None can also mean that Headroom was not there yet, so that is not said.
        meaning: match before {
            0 => "Fewer is better.".into(),
            n => format!("In the 7 days before: {n}. Fewer is better.").into(),
        },
        bars: list(bars),
        unit: "days".into(),
    }
}

fn frozen_causes(freezes: &Freezes, days: &[String]) -> Vec<CauseRow> {
    let all = freezes.reasons(days);
    let sum: usize = all.iter().map(|(_, n)| n).sum();
    let name = |cause| match cause {
        Some(Cause::Memory) => "Memory was full",
        Some(Cause::Drive) => "The drive was overloaded",
        Some(Cause::Heat) => "The processor was too hot",
        Some(Cause::Processor) => "The processor was overloaded",
        None => "No overload, the app itself",
    };
    let row = |(cause, n): (Option<Cause>, usize)| CauseRow {
        name: name(cause).into(),
        count: n.to_string().into(),
        share: n as f32 / sum.max(1) as f32,
    };
    all.into_iter().map(row).collect()
}

/// What Headroom does so that it does not happen again. Every line is something that is really switched on by it.
fn frozen_does(freezes: &Freezes, now: u64) -> Vec<KnownRow> {
    let mut rows = Vec::new();
    for cause in freezes.wary(now) {
        let (name, detail) = match cause {
            Cause::Memory => (
                "Keeps more memory free",
                "Full memory froze apps here more than once. So room is made while you pause, before it runs out.",
            ),
            Cause::Drive => (
                "Steps in earlier at the drive",
                "A busy drive froze apps here more than once. So apps in the background wait after one second instead of three.",
            ),
            Cause::Heat => (
                "Steps in earlier at heat",
                "Heat froze apps here more than once. So apps in the background slow down after one second instead of three.",
            ),
            Cause::Processor => (
                "Steps in earlier at the processor",
                "Too much work at once froze apps here more than once. So apps in the background wait after one second instead of three.",
            ),
        };
        let who = freezes
            .culprit(cause, now)
            .map_or(String::new(), |(app, _)| {
                format!(" {} used the most each time.", plain(&app))
            });
        rows.push(KnownRow {
            name: name.into(),
            detail: format!("{detail}{who}").into(),
        });
    }
    let alone: Vec<String> = freezes.alone(now).iter().map(|app| plain(app)).collect();
    if !alone.is_empty() {
        rows.push(KnownRow {
            name: format!("Leaves alone: {}", alone.join(", ")).into(),
            detail: "It stopped answering while Headroom had put it behind other apps. That does not happen to it again for about two weeks.".into(),
        });
    }
    rows.push(KnownRow {
        name: "Apps with a window keep their turn".into(),
        detail: "When Headroom holds one back, it only makes it work economically, so its window still answers at once. One that you can see is never stopped. When an app falls silent it gets its full speed back at once, and the overload is eased.".into(),
    });
    rows
}

/// The apps that take longest to open, the slowest first.
fn openings(all: &[(String, Opening)]) -> Vec<CauseRow> {
    let most = all.first().map_or(1.0, |(_, o)| o.usual.max(0.1));
    let row = |(app, opening): &(String, Opening)| CauseRow {
        name: plain(app).into(),
        count: format!("{:.1} s", opening.usual).into(),
        share: (opening.usual / most) as f32,
    };
    all.iter().take(MOST_OPENINGS).map(row).collect()
}

/// Bars of the last minute and of the next half minute.
const PAST_BARS: usize = 24;
const NEXT_BARS: usize = 12;

/// One of the four that are watched every few seconds: where it was, and where it leads.
/// What the trained model says about the next ten seconds, drawn like the lines below it.
fn chance_row(smooth: &Smooth) -> AheadRow {
    let bar = 60.0 / PAST_BARS as f64;
    let past = (0..PAST_BARS).map(|i| {
        let time = -60.0 + bar * (i + 1) as f64;
        let known = smooth.risks.iter().rev().find(|(t, _)| *t <= time);
        known.map_or(0.0, |(_, chance)| *chance as f32)
    });
    let now = smooth.risk.chance;
    let next = (0..NEXT_BARS).map(|i| {
        // It says nothing about later than that.
        let inside = bar * i as f64 <= headroom_core::risk::AHEAD;
        if inside { now as f32 } else { 0.0 }
    });
    AheadRow {
        name: "Chance of lag".into(),
        value: format!("{:.0}%", now * 100.0).into(),
        outlook: chance_text(smooth).into(),
        coming: now >= LIMIT,
        past: list(past),
        next: list(next),
        limit: LIMIT as f32,
    }
}

pub fn chance_text(smooth: &Smooth) -> String {
    let why = smooth.risk.because.map(|(cause, _)| cause.words());
    let now = match why {
        Some(why) if smooth.risk.chance >= LIMIT => {
            format!("Lag may come, mostly because of {why}. Headroom acts now.")
        }
        Some(why) if smooth.risk.chance >= UNEASY => {
            format!("A little more likely than usual, because of {why}.")
        }
        _ => return "Nothing points to it.".into(),
    };
    now + &record_text(smooth.warned)
}

/// How far its warnings can be trusted here. Nothing before there are enough of them.
fn record_text((right, all): (f64, f64)) -> String {
    if all < 10.0 {
        return String::new();
    }
    format!(" It was right in {right:.0} of {all:.0} warnings here.")
}

/// At which hours it stutters, in one sentence.
pub fn hours_text(events: &[Event], now: u64) -> String {
    core::hours::hours(events, now, ahead(now)).text()
}

/// What Headroom expects, for Home and for the page Automatic help.
pub fn show_mind(live: &Live, smooth: &Smooth) {
    live.set_lag_chance(format!("{:.0}%", smooth.risk.chance * 100.0).into());
    live.set_lag_likely(smooth.risk.chance >= LIMIT);
    live.set_lag_text(chance_text(smooth).into());
    let ready = smooth.ready.iter().map(|app| ExpectRow {
        name: plain(app).into(),
        key: app.as_str().into(),
        why: "Opened before you need it. It waits in the taskbar.".into(),
        chance: "Ready".into(),
        ready: true,
    });
    let expected = smooth.expects.iter().map(|(app, chance, why)| ExpectRow {
        name: plain(app).into(),
        key: app.as_str().into(),
        why: why.as_str().into(),
        chance: format!("{:.0}%", chance * 100.0).into(),
        ready: false,
    });
    let rows: Vec<ExpectRow> = ready.chain(expected).collect();
    let (used, not) = smooth.guessed;
    let mut note = if rows.is_empty() {
        "Nothing right now. Headroom has to see you open an app on two or three days. After that it opens it before you do.".to_string()
    } else {
        "Learned from when and after what you open your apps.".into()
    };
    if used + not >= 0.5 {
        note += &format!(
            " Of the apps it opened early, you used {used:.0} of {:.0}.",
            used + not
        );
    }
    if smooth.spared >= 1.0 {
        note += &format!(
            " That spared you about {:.0} seconds of waiting.",
            smooth.spared
        );
    }
    live.set_expects(keep(live.get_expects(), rows));
    live.set_expects_note(note.into());
    let paused = smooth.paused.iter().map(|app| app.as_str().into());
    live.set_paused(keep(live.get_paused(), paused));
}

fn ahead_row(view: &View) -> AheadRow {
    let bar = 60.0 / PAST_BARS as f64;
    let now = view.past.last().map_or(0.0, |p| p.1);
    // The value that was known at that time. Before the first look there is nothing to draw.
    let at = |time: f64| {
        let known = view.past.iter().rev().find(|(t, _)| *t <= time);
        known.map_or(0.0, |(_, v)| *v as f32)
    };
    let past = (0..PAST_BARS).map(|i| at(-60.0 + bar * (i + 1) as f64));
    let next = (0..NEXT_BARS).map(|i| {
        let time = bar * (i + 1) as f64;
        let value = view
            .trend
            .map_or(now, |(level, slope)| level + slope * time);
        value.clamp(0.0, 1.0) as f32
    });
    let (name, value) = match view.cause {
        Cause::Memory => ("Memory", format!("{:.0}% in use", now * 100.0)),
        Cause::Drive => ("Drive", format!("{:.1} waiting", now * 4.0)),
        Cause::Heat => ("Heat", format!("{:.0} \u{b0}C", 40.0 + now * 60.0)),
        Cause::Processor => ("Processor", format!("{:.0}% in use", now * 100.0)),
    };
    let slope = view.trend.map_or(0.0, |t| t.1 * 30.0);
    let outlook = match view.within {
        Some(s) if s <= 0.0 => "There now".to_string(),
        Some(s) if s < 8.0 => "There in a few seconds".into(),
        Some(s) => format!("There in about {:.0} seconds", (s / 5.0).round() * 5.0),
        None if slope > 0.05 => "Rising, still enough room".into(),
        None if slope < -0.05 => "Falling".into(),
        None => "Steady".into(),
    };
    AheadRow {
        name: name.into(),
        value: value.into(),
        outlook: outlook.into(),
        coming: view.within.is_some(),
        past: list(past),
        next: list(next),
        limit: view.limit as f32,
    }
}

fn omen_row((app, omen): &(String, Omen)) -> KnownRow {
    KnownRow {
        name: format!("After {} opens", plain(app)).into(),
        detail: format!(
            "{} follows within a minute in {} cases. Headroom now makes room as soon as it opens.",
            cause_name(Some(omen.cause)),
            tens(omen.chance)
        )
        .into(),
    }
}

/// What comes in hours or days and not in seconds.
fn later(
    days: &[Day],
    battery: Option<(u8, bool, Option<u32>)>,
    (wifi, again): (Option<(f64, f64)>, Option<f64>),
) -> Vec<FactRow> {
    let fact = |name: &str, value: String, meaning: &str| FactRow {
        name: name.into(),
        value: value.into(),
        meaning: meaning.into(),
    };
    let mut rows = vec![match numbers::full_in(days) {
        Some(left) if left <= 365.0 => fact(
            "Free space",
            format!("Gone in {}", count(left.round() as usize, "day")),
            "If it goes on like in the last days. Storage shows what takes the space.",
        ),
        _ if days.len() < 5 => fact(
            "Free space",
            "Not known yet".into(),
            "It needs five days to see where it leads.",
        ),
        _ => fact(
            "Free space",
            "No end in sight".into(),
            "It does not get less, or so slowly that it lasts longer than a year.",
        ),
    }];
    match battery {
        Some((_, false, Some(minutes))) => rows.push(fact(
            "Battery",
            format!("Empty in {} h {:02} min", minutes / 60, minutes % 60),
            "Windows works this out from what the laptop uses now.",
        )),
        Some((percent, plugged, _)) => rows.push(fact(
            "Battery",
            format!("{percent}%"),
            if plugged {
                "Plugged in, so it does not run out."
            } else {
                "Windows has not worked out yet how long it lasts."
            },
        )),
        None => {}
    }
    if let Some((strength, change)) = wifi {
        rows.push(fact(
            "Wi-Fi",
            format!("{}, {strength:.0} dBm", headroom_core::air::word(strength)),
            match change {
                c if c <= -8.0 => "It gets weaker. Below -75 calls and videos start to stop.",
                c if c >= 8.0 => "It gets stronger.",
                _ => "The same as ten minutes ago. Closer to 0 is stronger.",
            },
        ));
    }
    if let Some(share) = again {
        rows.push(fact(
            "Data sent again",
            format!("{:.1}%", share * 100.0),
            if share >= 0.05 {
                "Too much is lost on the way. Pages load in jumps."
            } else {
                "In the last half hour. Below 5% nobody feels it."
            },
        ));
    }
    rows
}

fn guesses(record: Option<(f64, f64)>) -> String {
    record.map_or(String::new(), |(right, plain)| {
        let ten = |share: f64| (share * 10.0).round() as u32;
        format!(
            "It guesses which app you will open next and leaves the memory of those apps alone. It was right {} of 10 times. Always naming your most used apps would be right {} of 10 times.",
            ten(right),
            ten(plain)
        )
    })
}

/// Three numbers over the last days, each with its own scale and never in one picture.
fn days(all: &[Day]) -> Vec<DaysRow> {
    // One day has nothing to be compared with.
    if all.len() < 2 {
        return Vec::new();
    }
    let row = |name: &str, meaning: &str, values: Vec<Option<f64>>, show: fn(f64) -> String| {
        let most = values.iter().flatten().fold(0.0_f64, |a, b| a.max(*b));
        let last = values.iter().rev().flatten().next();
        let bars: Vec<DayBar> = values
            .iter()
            .zip(all)
            .map(|(value, day)| DayBar {
                share: value.map_or(0.0, |v| (v / most.max(f64::MIN_POSITIVE)) as f32),
                text: format!(
                    "{}: {}",
                    day.day,
                    value.map_or_else(|| "not known".into(), show)
                )
                .into(),
            })
            .collect();
        DaysRow {
            name: name.into(),
            value: last.map_or_else(|| "Not known".into(), |v| show(*v)).into(),
            meaning: meaning.into(),
            bars: list(bars),
            unit: "days".into(),
        }
    };
    vec![
        row(
            "Stutters",
            "Each day. Fewer is better.",
            all.iter().map(|d| Some(d.stutters)).collect(),
            |v| format!("{v:.0}"),
        ),
        row(
            "Memory in use",
            "The usual share of each day.",
            all.iter().map(|d| d.memory).collect(),
            |v| format!("{:.0}%", v * 100.0),
        ),
        row(
            "Free space",
            "At the end of each day.",
            all.iter().map(|d| d.free).collect(),
            |v| size_text(v as u64),
        ),
    ]
}

/// One app, compared with what it usually holds.
pub fn habit_row((app, habit): &(String, Habit)) -> UsualRow {
    let now = habit.now as f64;
    let (low, high) = habit.range();
    let place = |v: f64| (v / (high.max(now) * 1.2)) as f32;
    let odd = habit.known() && now > high;
    let mut row = UsualRow {
        name: plain(app).into(),
        usual: "Not known yet. It needs some hours of use.".into(),
        now: format!(
            "Now {}{}",
            size_text(habit.now),
            if odd { ", more than usual" } else { "" }
        )
        .into(),
        at: place(now),
        odd,
        ..Default::default()
    };
    if habit.known() {
        row.usual = format!(
            "Usual: {} to {}",
            size_text(low as u64),
            size_text(high as u64)
        )
        .into();
        (row.low, row.high) = (place(low), place(high));
    }
    row
}

fn usual(memory: &Memory, now: [Option<f64>; 2]) -> Vec<UsualRow> {
    let row = |(reading, range): &(Reading, Option<(f64, f64)>)| {
        let (name, value) = match reading {
            Reading::Memory => ("Memory in use", now[0]),
            Reading::Processor => ("Processor in use", now[1]),
            Reading::Task => ("Opening a small program", None),
            Reading::Drive => ("A small read from the drive", None),
        };
        let share = matches!(reading, Reading::Memory | Reading::Processor);
        let show = |v: f64| {
            if share {
                format!("{:.0}%", v * 100.0)
            } else {
                milliseconds(v)
            }
        };
        let place = |v: f64, high: f64| if share { v } else { v / (high * 1.5) }.clamp(0.0, 1.0);
        let Some((middle, high)) = *range else {
            return UsualRow {
                name: name.into(),
                usual: "Not known yet. It needs more time.".into(),
                now: value
                    .map_or(String::new(), |v| format!("Now {}", show(v)))
                    .into(),
                at: value.map_or(-1.0, |v| place(v, 1.0) as f32),
                ..Default::default()
            };
        };
        let odd = value.is_some_and(|v| v > high * 1.05);
        UsualRow {
            name: name.into(),
            usual: format!("Usual: {} to {}", show(middle), show(high)).into(),
            now: value
                .map_or(String::new(), |v| {
                    format!(
                        "Now {}{}",
                        show(v),
                        if odd { ", more than usual" } else { "" }
                    )
                })
                .into(),
            low: place(middle, high) as f32,
            high: place(high, high) as f32,
            at: value.map_or(-1.0, |v| place(v, high) as f32),
            odd,
        }
    };
    memory.usual.iter().map(row).collect()
}

fn what_if(one: &WhatIf) -> WhatIfRow {
    let mut uses = vec![format!("{:.0}% busy", one.processor * 100.0)];
    if one.traffic >= 5e5 {
        uses.push(format!("{}/s drive", size_text(one.traffic as u64)));
    }
    uses.push(size_text(one.memory));
    let worth = one.chance >= 0.5 && one.kept.is_empty();
    let little = one.times < 1.05;
    let (lane, note) = match one.kept.as_str() {
        keeper::IN_USE => (0, "You are using it.".to_string()),
        keeper::WANTED => (0, "You seem to wait for its work.".into()),
        keeper::CALM => (1, "Until the laptop has room again.".into()),
        "" if little => (3, "Holding it back would not make anything faster.".into()),
        "" => (
            2,
            format!(
                "Other apps would react {:.1} times faster, probably right in {}.",
                one.times,
                tens(one.chance)
            ),
        ),
        reason => (3, format!("{}.", first_large(reason.trim_end_matches('.')))),
    };
    let note = match deep::windows_job(&one.app) {
        Some(job) if lane == 3 => format!("{}. {note}", job.trim_end_matches('.')),
        _ => note,
    };
    WhatIfRow {
        name: plain(&one.app).into(),
        uses: uses.join(", ").into(),
        times: if little {
            "No gain".into()
        } else {
            format!("{:.1} times", one.times).into()
        },
        // Four times as fast fills the bar.
        share: (one.times.max(1.0).ln() / 4f64.ln()).clamp(0.0, 1.0) as f32,
        chance: if little {
            SharedString::new()
        } else {
            format!("right in {}", tens(one.chance)).into()
        },
        note: note.into(),
        worth,
        lane,
        busy: one.processor.clamp(0.0, 1.0) as f32,
    }
}

/// In the order of the lanes, and in each the busiest first.
fn lanes(all: &[WhatIf]) -> Vec<WhatIfRow> {
    let mut rows: Vec<WhatIfRow> = all.iter().map(what_if).collect();
    rows.sort_by(|a, b| a.lane.cmp(&b.lane).then(b.busy.total_cmp(&a.busy)));
    rows
}

pub fn first_large(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn known(learned: &Learned, now: u64) -> KnownRow {
    let off = learned.own.off;
    let lesson = match (learned.own.tries, off) {
        (t, _) if t < 1.0 => "",
        (_, o) if o > HELP / 2.0 => " It helps more here than the model expected.",
        (_, o) if o < -HELP / 2.0 => " It helps less here than the model expected.",
        _ => " That is about what the model expected.",
    };
    let rest = if learned.hopeless(now) {
        " Left alone for a week."
    } else {
        ""
    };
    KnownRow {
        name: plain(&learned.app).into(),
        detail: format!(
            "Slowing it down helped {}, and did not {}.{lesson}{rest}",
            count(learned.helped as usize, "time"),
            count(learned.failed as usize, "time"),
        )
        .into(),
    }
}

/// The whole record for a spreadsheet.
fn table(events: &[Event]) -> String {
    let clean = |text: &str| format!("\"{}\"", text.replace('"', "'"));
    let number = |v: Option<f64>| v.map_or(String::new(), |v| format!("{v:.3}"));
    let rows = events.iter().rev().map(|e| {
        format!(
            "{},{},{},{},{},{},{},{},{}\n",
            e.at,
            e.what.word(),
            e.cause.map_or("", Cause::word),
            clean(&e.apps),
            number(e.times.map(|t| t.0)),
            number(e.times.map(|t| t.1)),
            number(e.expected.map(|t| t.0)),
            number(e.expected.map(|t| t.1)),
            clean(&e.text)
        )
    });
    let head =
        "seconds since 1970,what,cause,apps,before ms,after ms,expected times faster,chance,text\n";
    head.to_string() + &rows.collect::<String>()
}

impl Controller {
    pub fn connect_watchdog(&self, window: &Main) {
        let page = window.global::<Watchdog>();
        let on = |act: fn(&Controller, &Main, i32)| {
            let this = self.clone();
            move |value: i32| {
                if let Some(window) = this.window.upgrade() {
                    act(&this, &window, value);
                }
            }
        };
        page.on_choose_span(on(|this, window, span| {
            this.state().borrow_mut().watchdog.span = span;
            this.show_memory(window);
        }));
        page.on_choose_filter(on(|this, window, filter| {
            this.state().borrow_mut().watchdog.filter = filter;
            this.show_memory(window);
        }));
        page.on_open_moment(on(|this, window, number| {
            {
                let view = &mut this.state().borrow_mut().watchdog;
                let at = usize::try_from(number - 1).ok();
                let at = at.and_then(|i| view.memory.moments.get(i)).map(|m| m.at);
                // The same button closes it again.
                view.moment = at.filter(|at| Some(*at) != view.moment);
            }
            this.show_memory(window);
        }));
        let this = self.clone();
        page.on_forget(move || this.order(Order::ForgetLearned));
        let this = self.clone();
        page.on_decide_stuck(move |end| this.order(Order::Stuck(end)));
        let this = self.clone();
        page.on_seen(move |text| this.order(Order::Seen(text.into())));
        let this = self.clone();
        page.on_turn_on(move || {
            if let Some(window) = this.window.upgrade() {
                window
                    .global::<crate::ui::Options>()
                    .invoke_choose_automatic(true);
            }
        });
        let save = on(|this, window, _| {
            let text = table(&this.state().borrow().watchdog.memory.events);
            this.with_file(
                window,
                |owner| {
                    headroom_win::ask_save(
                        owner,
                        "headroom-watchdog",
                        "Table for spreadsheets",
                        "csv",
                    )
                },
                move |path| fs::write(path, text).map(|()| "The record was saved".into()),
                |window, said| window.invoke_say(said.into()),
            );
        });
        page.on_save(move || save(0));
        self.show_memory(window);
    }

    /// The parts that change with every reading.
    pub fn show_loop(
        &self,
        window: &Main,
        smooth: &Smooth,
        now: [Option<f64>; 2],
        what: Option<&[WhatIf]>,
    ) {
        let page = window.global::<Watchdog>();
        page.set_stuck(smooth.stuck.as_deref().unwrap_or_default().into());
        let (on, paused) = self.help_state();
        page.set_on(on && !paused);
        let headline = match (&smooth.stage, on, paused) {
            (_, false, _) => "Automatic help is off".to_string(),
            (_, _, true) => "Resting".into(),
            (Stage::Watching, ..) if smooth.stuck.is_some() => "One app needs you".into(),
            (Stage::Watching, ..) => "All clear".into(),
            (Stage::Trouble(cause), ..) => match cause {
                Cause::Memory => "Memory is nearly full".into(),
                Cause::Drive => "The drive is behind".into(),
                Cause::Heat => "Heat slows the laptop down".into(),
                Cause::Processor => "The processor is overloaded".into(),
            },
            (Stage::Choosing { .. }, ..) => "Looking for the smallest change that helps".into(),
            (Stage::Trying { .. }, ..) => "Trying it and measuring".into(),
            (Stage::Keeping { apps, .. }, ..) => {
                format!("{} slowed down now", count(apps.len(), "app"))
            }
        };
        let detail = if !on {
            "It would find out why the laptop stutters and ease it by itself.".to_string()
        } else if smooth.hitches == 0 {
            "No stutter was noticed in the last 24 hours.".into()
        } else {
            format!(
                "{} in the last 24 hours. It stepped in {}.",
                count(smooth.hitches, "stutter"),
                count(smooth.eased, "time")
            )
        };
        page.set_headline(headline.into());
        page.set_detail(detail.into());
        page.set_stops(keep(page.get_stops(), stops(smooth)));
        let model = std::iter::once(chance_row(smooth));
        page.set_ahead(keep(
            page.get_ahead(),
            model.chain(smooth.ahead.iter().map(ahead_row)),
        ));
        page.set_ahead_note(smooth.proof.text().into());
        let omens = smooth.omens.iter().take(MOST_OPENINGS).map(omen_row);
        page.set_omens(keep(page.get_omens(), omens));
        let battery =
            headroom_win::battery().map(|b| (b.percent, b.plugged, b.seconds_left.map(|s| s / 60)));
        {
            let state = self.state().borrow();
            let memory = &state.watchdog.memory;
            page.set_later(keep(
                page.get_later(),
                later(&memory.days, battery, memory.air),
            ));
        }
        let usual = usual(&self.state().borrow().watchdog.memory, now);
        page.set_usual(keep(page.get_usual(), usual));
        page.set_habits(keep(
            page.get_habits(),
            self.state()
                .borrow()
                .watchdog
                .memory
                .habits
                .iter()
                .take(MOST_HABITS)
                .map(habit_row),
        ));
        // What the watchdog itself costs belongs next to what it brings.
        let own = headroom_win::own_name();
        let cost = own.and_then(|own| self.app_use(&own));
        page.set_cost(
            cost.map_or(String::new(), |(memory, share)| {
                format!(
                    "Headroom itself uses {} of memory and {:.1}% of the processor right now.",
                    size_text(memory),
                    share * 100.0
                )
            })
            .into(),
        );
        if let Some(size) = headroom_win::memory().map(|m| m.total) {
            let fit = Fit::of(Some(size));
            let size = size_text(size);
            page.set_fit(
                format!(
                    "Fitted to the {size} of this laptop: {}",
                    lower(&fit.text())
                )
                .into(),
            );
        }
        if let Some(all) = what {
            page.set_what_if(keep(page.get_what_if(), lanes(all)));
            page.set_what_if_note(
                if all.is_empty() {
                    "No app uses anything worth sharing right now."
                } else {
                    ""
                }
                .into(),
            );
        }
    }

    pub fn show_known(&self, window: &Main, learned: &[Learned]) {
        let page = window.global::<Watchdog>();
        let now = keeper::now();
        page.set_known(keep(
            page.get_known(),
            learned.iter().take(MOST_KNOWN).map(|l| known(l, now)),
        ));
        page.set_known_note(
            if learned.is_empty() {
                "Nothing yet. It starts with what it was taught before it came here, and corrects that with each try."
            } else {
                "It came with general knowledge. These corrections were measured here."
            }
            .into(),
        );
    }

    /// The record, when it has changed or another part of it was asked for.
    pub fn show_memory(&self, window: &Main) {
        let page = window.global::<Watchdog>();
        let state = self.state().borrow();
        let view = &state.watchdog;
        let now = keeper::now();
        let events = &view.memory.events;
        let strip = strip(events, now, view.span == 1, ahead(now));
        page.set_span(view.span);
        page.set_filter(view.filter);
        page.set_slots(keep(page.get_slots(), strip.slots));
        page.set_hours(keep(page.get_hours(), strip.hours));
        page.set_week(keep(page.get_week(), week(events, now)));
        window.global::<Options>().set_today(page.get_week());
        // Stutters have a graph of their own there.
        let facts: Vec<FactRow> = page.get_week().iter().skip(1).collect();
        let growth = window.global::<Growth>();
        growth.set_facts(keep(growth.get_facts(), facts));
        page.set_strip_text(strip.text.into());
        let hours = core::hours::hours(events, now, ahead(now));
        page.set_week_text(hours.text().into());
        page.set_causes(keep(page.get_causes(), causes(events)));
        let (freezes, days_shown) = (&view.memory.freezes, frozen_days(now));
        let times = freezes.days(&days_shown).iter().sum();
        page.set_frozen_title(frozen_title(times).into());
        page.set_frozen_days(keep(
            page.get_frozen_days(),
            [frozen_strip(freezes, &days_shown)],
        ));
        page.set_frozen_causes(keep(
            page.get_frozen_causes(),
            frozen_causes(freezes, &days_shown),
        ));
        page.set_frozen_does(keep(page.get_frozen_does(), frozen_does(freezes, now)));
        let silent = { events.iter() }.filter(|e| {
            e.what == What::Stutter
                && (e.text.contains(" did not answer for ") || e.text.starts_with("Nothing moved"))
        });
        page.set_frozen_last(keep(
            page.get_frozen_last(),
            silent.take(FROZEN_SHOWN).map(|e| line(e, 1, now)),
        ));
        page.set_openings(keep(page.get_openings(), openings(&view.memory.openings)));
        page.set_guesses(guesses(view.memory.guesses).into());
        page.set_days(keep(page.get_days(), days(&view.memory.days)));
        let fitting: Vec<&Event> = events
            .iter()
            .filter(|e| fits(view.filter, e.what))
            .collect();
        page.set_events_note(
            match fitting.len() {
                0 => String::new(),
                n => format!("{} in the last 30 days, newest first.", count(n, "line")),
            }
            .into(),
        );
        let newest = together(events.iter().collect()).into_iter().take(NEWEST);
        page.set_recent(keep(
            page.get_recent(),
            newest.map(|(e, many)| line(e, many, now)),
        ));
        let did = { events.iter() }.filter(|e| matches!(e.what, What::Eased | What::Acted));
        page.set_did(keep(page.get_did(), did.take(DID).map(|e| line(e, 1, now))));
        // Since midnight on the clock on the wall.
        let midnight = now - (now + ahead(now)) % DAY;
        page.set_today(headroom_core::story::day_line(events, midnight).into());
        let shown = together(fitting).into_iter().take(MOST);
        let kept = &view.memory.moments;
        page.set_events(keep(
            page.get_events(),
            shown.map(|(e, many)| {
                let mut row = line(e, many, now);
                // Written a moment after the line itself.
                if e.what == What::Stutter
                    && let Some(at) = kept.iter().position(|m| m.at.abs_diff(e.at) <= 1)
                {
                    row.moment = at as i32 + 1;
                    row.open = Some(kept[at].at) == view.moment;
                }
                row
            }),
        ));
        let open = kept.iter().find(|m| Some(m.at) == view.moment);
        let (lines, apps) = open.map(moment_rows).unwrap_or_default();
        page.set_moment_lines(keep(page.get_moment_lines(), lines));
        page.set_moment_apps(keep(page.get_moment_apps(), apps));
        page.set_found(keep(
            page.get_found(),
            view.memory.found.iter().rev().take(5).map(|f| FoundRow {
                title: f.kind.title().into(),
                text: f.text.as_str().into(),
                advice: f.advice.as_str().into(),
            }),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: u64, what: What) -> Event {
        Event {
            at,
            what,
            cause: Some(Cause::Processor),
            apps: "sample \"sync\"".into(),
            times: (what == What::Eased).then_some((220.0, 60.0)),
            expected: Some((3.6, 0.82)),
            text: "A, b".into(),
        }
    }

    #[test]
    fn it_says_how_often_its_warnings_were_right() {
        assert_eq!(record_text((3.0, 9.0)), "");
        assert_eq!(
            record_text((6.0, 58.0)),
            " It was right in 6 of 58 warnings here."
        );
    }

    #[test]
    fn the_strip_puts_events_into_the_right_part() {
        let now = 1_800_000_000;
        let events = [
            event(now, What::Eased),
            event(now - 60, What::Stutter),
            event(now - 5 * HOUR, What::Stutter),
            event(now - 40 * HOUR, What::Stutter),
        ];
        let day = strip(&events, now, false, 0);
        assert_eq!(day.slots.len(), 48);
        assert_eq!(day.text, "2 stutters, helped 1 time");
        assert!(day.slots[47].helps > 0.0, "now is at the right edge");
        assert!(
            day.slots[37].stutters > 0.0,
            "five hours are ten parts back"
        );
        let month = strip(&events, now, true, 0);
        assert_eq!(month.slots.len(), 30);
        assert_eq!(month.text, "3 stutters, helped 1 time");
        assert_eq!(month.slots[29].text, "Today: 2 stutters, helped 1");
    }

    #[test]
    fn the_week_counts_only_seven_days() {
        let now = 1_800_000_000;
        let events = [
            event(now - 60, What::Eased),
            event(now - DAY, What::Undone),
            event(now - 2 * DAY, What::Stutter),
            event(now - 9 * DAY, What::Stutter),
            event(now - 10 * DAY, What::Stutter),
        ];
        let values: Vec<String> = week(&events, now)
            .iter()
            .map(|f| f.value.to_string())
            .collect();
        assert_eq!(values, ["1", "1", "1 of 2", "3.7 times"]);
        assert_eq!(week(&events, now)[0].meaning, "2 in the week before.");
        assert_eq!(week(&[], now)[3].value, "Not known");
    }

    #[test]
    fn the_table_stays_a_table() {
        let text = table(&[event(20, What::Eased), event(10, What::Left)]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines[1].starts_with("10,left,processor,\"sample 'sync'\","),
            "oldest first: {}",
            lines[1]
        );
        assert!(lines[2].contains("220.000,60.000,3.600,0.820"));
    }

    #[test]
    fn a_list_in_which_nothing_is_new_stays_the_same_one() {
        let first = list([1, 2, 3]);
        assert!(keep(first.clone(), [1, 2, 3]) == first);
        let changed = keep(first.clone(), [1, 5, 3]);
        assert!(changed == first && changed.row_data(1) == Some(5));
        assert_eq!(keep(first, [7]).row_count(), 1);
    }

    #[test]
    fn words_fit_the_numbers() {
        assert_eq!(milliseconds(0.084), "0.08 ms");
        assert_eq!(milliseconds(223.4), "223 ms");
        assert_eq!(tens(0.82), "8 of 10");
        let row = what_if(&WhatIf {
            app: "sample sync".into(),
            processor: 0.4,
            traffic: 3e6,
            memory: 200 << 20,
            times: 2.4,
            chance: 0.9,
            kept: "it plays sound".into(),
        });
        assert_eq!((row.note.as_str(), row.worth), ("It plays sound.", false));
        assert_eq!(row.times, "2.4 times");
        assert!(ahead(keeper::now()) < DAY);
    }
}
