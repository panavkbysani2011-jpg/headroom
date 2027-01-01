//! Joins the history of readings to the charts on screen.

use crate::ui::{Charts, Marked, Series, Spot, Stats, Tick, Who};
use headroom_core::history::{self, History, Part, View};
use slint::{ComponentHandle, Global};
use std::{cell::RefCell, rc::Rc};

pub type Shared = Rc<RefCell<History>>;

fn known(series: Series) -> history::Series {
    history::Series::ALL[series as usize]
}

fn view(span: f32, ago: f32) -> View {
    View::new(span.into(), ago.into())
}

fn seen<'a, W>(charts: &Charts<'a>) -> View
where
    W: ComponentHandle,
    Charts<'a>: Global<'a, W>,
{
    view(charts.get_span(), charts.get_ago())
}

/// The value at the top of a graph with these two lines.
fn top(h: &History, series: Series, beside: Series, view: View) -> f64 {
    let now = h.latest_time();
    h.top(known(series), now, view)
        .max(h.top(known(beside), now, view))
}

/// A long name would make the card cover the graph it explains.
pub fn fitting(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.into();
    }
    let start: String = name.chars().take(most - 1).collect();
    format!("{}…", start.trim_end())
}

fn said(
    series: history::Series,
    about: &str,
    who: &[(String, f64)],
    rose: Option<(String, f64)>,
) -> Who {
    let amount = |value: f64| match series {
        history::Series::Memory => headroom_core::size_text(value as u64),
        _ => format!("{:.0}%", value * 100.0),
    };
    let mut names: Vec<String> = who
        .iter()
        .map(|(name, _)| fitting(&headroom_core::diagnose::plain(name), 22))
        .collect();
    let mut amounts: Vec<String> = who.iter().map(|(_, value)| amount(*value)).collect();
    if let Some((name, more)) = rose {
        let name = fitting(&headroom_core::diagnose::plain(&name), 16);
        names.push(format!("Grew: {name}"));
        amounts.push(format!("+{}", amount(more)));
    }
    Who {
        about: about.into(),
        names: names.join("\n").into(),
        amounts: amounts.join("\n").into(),
    }
}

fn show<'a, W>(charts: &Charts<'a>, view: View)
where
    W: ComponentHandle,
    Charts<'a>: Global<'a, W>,
{
    charts.set_span(view.span as f32);
    charts.set_ago(view.ago as f32);
}

/// A new reading came in. Paused charts keep showing the same moment, so they move back with time.
pub fn advance<'a, W>(window: &'a W, seconds: f64)
where
    W: ComponentHandle,
    Charts<'a>: Global<'a, W>,
{
    let charts = window.global::<Charts>();
    if !charts.get_live() {
        let now = seen::<W>(&charts);
        show::<W>(&charts, View::new(now.span, now.ago + seconds));
    }
    // Small numbers, so that they stay exact on screen.
    if (0.0..60.0).contains(&seconds) {
        charts.set_clock(charts.get_clock() + seconds as f32);
    }
    charts.set_tick(charts.get_tick().wrapping_add(1));
}

pub fn connect<W>(window: &W, history: &Shared)
where
    W: ComponentHandle + 'static,
    for<'a> Charts<'a>: Global<'a, W>,
{
    let charts = window.global::<Charts>();
    let h = history.clone();
    charts.on_path(move |series, beside, width, height, part, _, span, ago| {
        let (h, view) = (h.borrow(), view(span, ago));
        let now = h.latest_time();
        let part = [Part::Line, Part::Area, Part::Peaks, Part::Bridge][part.clamp(0, 3) as usize];
        let size = (width.into(), height.into());
        h.path(
            known(series),
            now,
            view,
            size,
            top(&h, series, beside, view),
            part,
        )
        .into()
    });
    let h = history.clone();
    charts.on_snap(move |at, _, span, ago| h.borrow().snap(view(span, ago), at.into()) as f32);
    let h = history.clone();
    charts.on_spot(move |series, beside, at, _, span, ago| {
        let (h, view) = (h.borrow(), view(span, ago));
        let Some((x, ago, value)) = h.at(known(series), h.latest_time(), view, at.into()) else {
            let hole = h.hole(known(series), h.latest_time(), view, at.into());
            return Spot {
                x: at,
                value: "No reading".into(),
                event: hole
                    .map_or(String::new(), |long| {
                        let long_text = history::length_text(long);
                        if History::short(long) {
                            format!("The laptop was too busy to answer for {long_text}, or asleep.")
                        } else {
                            format!("For {long_text} the laptop was asleep or Headroom was closed.")
                        }
                    })
                    .into(),
                moment: history::time_text(view.ago + (1.0 - f64::from(at)) * view.span).into(),
                ..Spot::default()
            };
        };
        Spot {
            x: x as f32,
            share: (value / top(&h, series, beside, view)).clamp(0.0, 1.0) as f32,
            known: true,
            event: {
                let near = h
                    .marks(h.latest_time(), view)
                    .map(|(at, words)| ((at - x).abs(), words));
                near.min_by(|a, b| a.0.total_cmp(&b.0))
                    .filter(|(off, _)| *off < 0.015)
                    .map_or("", |(_, words)| words)
                    .into()
            },
            value: known(series).text(value).into(),
            moment: history::time_text(ago).into(),
        }
    });
    let h = history.clone();
    charts.on_who(move |series, at, _, span, ago| {
        let (h, view, series) = (h.borrow(), view(span, ago), known(series));
        let who = h.who(series, h.latest_time(), view, at.into());
        let rose = h.rose(series, h.latest_time(), view, at.into());
        let about = match series {
            history::Series::Memory => "Largest then",
            _ => "Busiest then",
        };
        said(series, about, &who, rose)
    });
    let h = history.clone();
    charts.on_most(move |series, _| {
        let h = h.borrow();
        let who = h.who(
            known(series),
            h.latest_time(),
            View::new(history::SHORTEST_SPAN, 0.0),
            1.0,
        );
        said(known(series), "Most right now", &who, None)
    });
    let h = history.clone();
    charts.on_core(move |index, _| {
        let share = |v: f64| format!("{:.0}%", v * 100.0);
        let core = usize::try_from(index).ok().and_then(|i| h.borrow().core(i));
        core.map_or(String::new(), |(_, average, high)| {
            format!("On average {}, at most {}", share(average), share(high))
        })
        .into()
    });
    charts.on_ticks(move |span, ago| {
        let ticks = history::ticks(view(span, ago)).into_iter();
        let ticks: Vec<Tick> = ticks
            .map(|(at, text)| Tick {
                at: at as f32,
                text: text.into(),
            })
            .collect();
        slint::ModelRc::from(ticks.as_slice())
    });
    let h = history.clone();
    charts.on_events(move |_, span, ago| {
        let h = h.borrow();
        let all: Vec<f32> = h
            .marks(h.latest_time(), view(span, ago))
            .map(|(at, _)| at as f32)
            .collect();
        slint::ModelRc::from(all.as_slice())
    });
    let h = history.clone();
    charts.on_stats(move |series, _, span, ago| {
        let (h, series) = (h.borrow(), known(series));
        h.stats(series, h.latest_time(), view(span, ago)).map_or(
            Stats::default(),
            |(low, average, high)| Stats {
                low: series.text(low).into(),
                average: series.text(average).into(),
                high: series.text(high).into(),
            },
        )
    });
    let h = history.clone();
    charts.on_measure(move |series, _, from, to, span, ago| {
        let (h, series) = (h.borrow(), known(series));
        let part = History::part(view(span, ago), from.into(), to.into());
        let said = h.stats(series, h.latest_time(), part);
        let text = |value: Option<f64>| value.map_or("–".into(), |value| series.text(value)).into();
        Marked {
            length: history::length_text(part.span).into(),
            low: text(said.map(|s| s.0)),
            average: text(said.map(|s| s.1)),
            high: text(said.map(|s| s.2)),
        }
    });
    let h = history.clone();
    charts.on_summary(move |series, _, span, ago| {
        let (h, series) = (h.borrow(), known(series));
        match h.range(series, h.latest_time(), view(span, ago)) {
            Some((low, high)) => {
                let (low, high) = (series.text(low), series.text(high));
                if low == high {
                    format!("{low} all the time").into()
                } else {
                    format!("From {low} to {high}").into()
                }
            }
            None => "Collecting readings".into(),
        }
    });
    let h = history.clone();
    charts.on_scale(move |series, beside, share, _, span, ago| {
        let (h, view) = (h.borrow(), view(span, ago));
        let top = top(&h, series, beside, view);
        known(series).text(top * f64::from(share)).into()
    });

    let change = |edit: fn(View, f32, f32) -> View| {
        let weak = window.as_weak();
        move |a: f32, b: f32| {
            if let Some(window) = weak.upgrade() {
                let charts = window.global::<Charts>();
                let new = edit(seen::<W>(&charts), a, b);
                show::<W>(&charts, new);
                // Looking at the past holds still; reaching the right edge again follows live.
                charts.set_live(new.ago < 0.5);
                if new.ago < 0.5 {
                    charts.set_ago(0.0);
                }
            }
        }
    };
    charts.on_zoom(change(|view, factor, at| {
        view.zoom(factor.into(), at.into())
    }));
    let pan = change(|view, share, _| view.pan(share.into()));
    charts.on_pan(move |share| pan(share, 0.0));
    let span = change(|view, span, _| View::new(span.into(), view.ago));
    charts.on_show_span(move |seconds| span(seconds, 0.0));
    let weak = window.as_weak();
    charts.on_set_live(move |live| {
        if let Some(window) = weak.upgrade() {
            let charts = window.global::<Charts>();
            charts.set_live(live);
            if live {
                charts.set_ago(0.0);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn long_names_are_cut_and_short_ones_are_not() {
        assert_eq!(fitting("sample notes", 22), "sample notes");
        let cut = fitting("A sample app with a very long name", 22);
        assert_eq!(cut, "A sample app with a v…");
        assert_eq!(
            fitting("ßäöüßäöüßäöüßäöüßäöüßäöüßäöü", 22).chars().count(),
            22
        );
    }
}
