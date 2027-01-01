//! Shows what the help adds up to: the Results part, the cards on the Battery page, the switches in Settings and the
//! person's own rules. The numbers are put together in the engine.

use crate::{
    app::Controller,
    keeper::{self, Memory},
    kit::model,
    ui::{DayBar, DaysRow, Growth, GrowthDay, GrowthRow, Main, Options, RaceRow, Wearing},
};
use headroom_core::{
    growth::{self, Curve, Gain, SHOWN, path, seconds_text},
    smooth::Cause,
    story::{Event, What},
    today,
};
use slint::{ComponentHandle, ModelRc, SharedString};

const DAY: u64 = 86_400;
/// Hours of a day that fill the bars of what wears the battery out, unless a day had more. Both rows have one scale.
const WHOLE: f64 = 8.0;

/// What is on the page, so that nothing is drawn again that has not changed.
#[derive(Default)]
pub struct Page {
    curves: Vec<Curve>,
    /// Days as in the record, such as 2026-01-31, the oldest first.
    names: Vec<String>,
}

fn share(value: Option<f64>) -> f32 {
    value.map_or(-1.0, |v| v as f32)
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// What each switch under "What it may do" gave in the last 30 days, in the order of Settings. Empty where nothing was
/// counted, because no number is better than one that is made up.
fn gave(events: &[Event], curves: &[Curve]) -> Vec<String> {
    let helped = |cause: Cause| {
        let these = events
            .iter()
            .filter(|e| e.helped() && e.cause == Some(cause));
        match these.count() {
            0 => String::new(),
            n => format!("Helped {} in the last 30 days.", times(n)),
        }
    };
    let total = |name: &str| {
        let curve = curves
            .iter()
            .find(|c| c.name == name && !c.total.is_empty());
        curve.map(|c| c.total.as_str())
    };
    let paused = { events.iter() }
        .filter(|e| e.what == What::Acted && e.text.contains("goes on when you"))
        .count();
    let or = |text: Option<String>| text.unwrap_or_default();
    vec![
        helped(Cause::Processor),
        helped(Cause::Memory),
        helped(Cause::Drive),
        helped(Cause::Heat),
        or((paused > 0).then(|| format!("Used {} in the last 30 days.", times(paused)))),
        or(total("Waiting spared").map(|t| format!("Spared {t} of waiting in the last 30 days."))),
        or(total("Battery gained").map(|t| format!("Gained {t} in the last 30 days."))),
        String::new(),
    ]
}

/// How long a full battery lasts with these watts. `full` in milliwatt hours.
fn race(watts: Option<(f64, f64)>, full: Option<u64>) -> (Vec<RaceRow>, String) {
    let Some((with, without)) = watts.filter(|w| w.0 > 0.0 && w.1 > 0.0) else {
        return (
            Vec::new(),
            "Without the charger, apps in the background work in the economical way. Every fourth ten minutes they do not, so that both can be compared. The result shows up here after about an hour and a half on battery.".into(),
        );
    };
    let full = full.filter(|f| *f > 0).map(|f| f as f64 / 1000.0);
    let most = with.max(without);
    let row = |name: &str, watts: f64, ours: bool| RaceRow {
        name: name.into(),
        value: match full {
            Some(full) => seconds_text(full / watts * 3600.0),
            None => format!("{watts:.1} W"),
        }
        .into(),
        // Without the size of the battery the bars are watts, and then shorter is better.
        share: match full {
            Some(_) => (with.min(without) / watts) as f32,
            None => (watts / most) as f32,
        },
        ours,
    };
    let text = if without > with * 1.01 {
        let what = if full.is_some() {
            "How long a full battery lasts"
        } else {
            "Power the laptop takes"
        };
        format!(
            "{what}, from {with:.1} watts with saving and {without:.1} without. Both were measured on this laptop."
        )
    } else {
        format!(
            "Measured here: {with:.1} watts with saving, {without:.1} without. So it brings nothing you would notice on this laptop."
        )
    };
    let rows = vec![
        row("With Headroom", with, true),
        row("Without", without, false),
    ];
    (rows, text)
}

/// Days on which a rule was used, 0 to 1, and the sentence about it.
pub fn used(memory: &Memory, names: &[String], key: &str) -> (Vec<f32>, String) {
    let on = |day: &String| {
        let found = { memory.rules.iter() }.find(|n| n.a == key && n.b == *day);
        found.map_or(0.0, |n| n.value)
    };
    let days: Vec<f64> = names.iter().map(on).collect();
    let most = days.iter().fold(0.0_f64, |a, b| a.max(*b));
    if most <= 0.0 {
        return (Vec::new(), "Not used yet.".into());
    }
    let all = days.iter().sum::<f64>() as usize;
    let last = days.iter().rev().position(|d| *d > 0.0).unwrap_or(0);
    let last = ago(last).to_lowercase();
    (
        days.iter().map(|d| (d / most) as f32).collect(),
        format!("Used {} in 30 days, last {last}.", times(all)),
    )
}

/// The last 30 days as they are written in the record, the oldest first.
pub fn day_names() -> Vec<String> {
    let now = keeper::now();
    let ahead = today::ahead(now, &headroom_win::local_time());
    let back = (0..SHOWN as u64).rev();
    back.map(|n| today::date(now - n * DAY, ahead)).collect()
}

impl Controller {
    pub fn connect_growth(&self, window: &Main) {
        let this = self.clone();
        window
            .global::<Growth>()
            .on_path(move |index, kind, width, height, _| {
                let state = this.state().borrow();
                let Some(curve) = state.growth.curves.get(index.max(0) as usize) else {
                    return SharedString::new();
                };
                let points = if kind == 2 { &curve.plain } else { &curve.days };
                path(points, f64::from(width), f64::from(height), kind == 1).into()
            });
    }

    pub fn show_growth(&self, window: &Main) {
        let names = day_names();
        let (curves, same) = {
            let state = self.state().borrow();
            let memory = &state.watchdog.memory;
            let curves = growth::curves(&names, &memory.days, memory.watts);
            let same = curves == state.growth.curves && names == state.growth.names;
            (curves, same)
        };
        let options = window.global::<Options>();
        let given = gave(&self.state().borrow().watchdog.memory.events, &curves);
        let given: Vec<SharedString> = given.into_iter().map(Into::into).collect();
        if !given
            .iter()
            .cloned()
            .eq(slint::Model::iter(&options.get_gave()))
        {
            options.set_gave(model(given));
        }
        self.show_wearing(window, &names);
        if same {
            return;
        }
        let last = SHOWN - 1;
        let rows = curves.iter().map(|curve| {
            let compares = !curve.plain.is_empty();
            let days =
                { curve.days.iter().zip(&curve.words).enumerate() }.map(|(i, (day, words))| {
                    GrowthDay {
                        share: share(*day),
                        plain: share(curve.plain.get(i).copied().flatten()),
                        when: ago(last - i).into(),
                        words: words.as_str().into(),
                    }
                });
            GrowthRow {
                name: curve.name.into(),
                total: curve.total.as_str().into(),
                says: curve.says.as_str().into(),
                top: curve.top.as_str().into(),
                sums: curve.sums,
                compares,
                days: model(days.collect()),
            }
        });
        let ui = window.global::<Growth>();
        let rows: Vec<GrowthRow> = rows.collect();
        {
            let page = &mut self.state().borrow_mut().growth;
            (page.curves, page.names) = (curves, names);
        }
        ui.set_items(model(rows));
        ui.set_tick(ui.get_tick() + 1);
    }

    /// The two cards on the Battery page.
    fn show_wearing(&self, window: &Main, names: &[String]) {
        let ui = window.global::<Wearing>();
        let state = self.state().borrow();
        let memory = &state.watchdog.memory;
        let (rows, text) = race(memory.watts, state.wear.as_ref().map(|w| w.full));
        ui.set_race_text(text.into());
        ui.set_race(model(rows));
        let known = { memory.days.iter() }.any(|d| d.gains.get(Gain::Plugged).is_some());
        if !known {
            ui.set_days(ModelRc::default());
            return;
        }
        let wear = growth::wear(names, &memory.days);
        let top = { wear.full.iter().chain(&wear.hot).flatten() }.fold(WHOLE, |a, b| a.max(*b));
        let row = |name: &str, meaning: &str, values: &[Option<f64>]| {
            let bars = values.iter().enumerate().map(|(i, v)| DayBar {
                share: v.map_or(0.0, |v| (v / top) as f32),
                text: format!(
                    "{}: {}",
                    names.get(i).map_or("", String::as_str),
                    v.map_or("not known".into(), |v| seconds_text(v * 3600.0))
                )
                .into(),
            });
            DaysRow {
                name: name.into(),
                value: { values.iter().rev().flatten().next() }
                    .map_or("Not known".into(), |v| seconds_text(v * 3600.0))
                    .into(),
                meaning: meaning.into(),
                bars: model(bars.collect()),
                unit: "days".into(),
            }
        };
        ui.set_days(model(vec![
            row(
                "Full on the charger",
                "Time each day at 95% or more.",
                &wear.full,
            ),
            row("Hot", "Time each day at 80 °C or more inside.", &wear.hot),
        ]));
        ui.set_text(wear.says.as_str().into());
        ui.set_rests_full(wear.rests_full);
    }
}

fn ago(days: usize) -> String {
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_battery_lasts_as_long_as_was_measured() {
        let (rows, text) = race(Some((6.0, 7.5)), Some(30_000));
        assert_eq!(rows[0].value, "5 h 0 min");
        assert_eq!(rows[1].value, "4 h 0 min");
        assert!(rows[0].share > rows[1].share && text.starts_with("How long"));
        let (rows, _) = race(Some((6.0, 7.5)), None);
        assert!(rows[0].value == "6.0 W" && rows[0].share < rows[1].share);
        assert!(
            race(Some((7.5, 7.5)), None)
                .1
                .contains("nothing you would notice")
        );
        assert!(race(None, Some(30_000)).0.is_empty());
    }

    #[test]
    fn a_rule_tells_how_often_it_was_used() {
        let names: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let number = |day: &str, value| headroom_core::numbers::Number {
            kind: "rule-used".into(),
            a: "mine".into(),
            b: day.into(),
            value,
            at: 0,
        };
        let memory = Memory {
            rules: vec![number("a", 1.0), number("b", 2.0)],
            ..Memory::default()
        };
        let (days, text) = used(&memory, &names, "mine");
        assert_eq!(days, [0.5, 1.0, 0.0]);
        assert_eq!(text, "Used 3 times in 30 days, last yesterday.");
        assert_eq!(used(&memory, &names, "other").1, "Not used yet.");
    }
}
