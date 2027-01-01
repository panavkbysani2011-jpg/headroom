//! The part of the Apps page that tells what each app did today and in the last seven days.

use crate::{
    app::Controller,
    kit::model,
    ui::{Did as Page, DidRow, Live, Main},
};
use headroom_core::{
    deep::windows_job,
    diagnose::plain,
    numbers::{Day, More, more_memory},
    size_text,
    today::{Did, time_text},
};
use slint::ComponentHandle;

/// More lines than this say nothing any more.
const MOST: usize = 40;

fn row(did: &Did, most: f64) -> DidRow {
    DidRow {
        app: did.app.as_str().into(),
        name: plain(&did.app).into(),
        note: windows_job(&did.app).unwrap_or_default().into(),
        work: time_text(did.work).into(),
        front: if did.front < 1.0 {
            "Never".into()
        } else {
            time_text(did.front).into()
        },
        traffic: size_text(did.traffic as u64).into(),
        share: (did.work / most.max(f64::MIN_POSITIVE)) as f32,
    }
}

/// The first line: who worked most, and how much of it nobody watched.
fn note(all: &[Did], cores: usize) -> String {
    let Some(first) = all.first().filter(|d| d.work > 0.0) else {
        return "Nothing is known yet. The first numbers come after a minute.".into();
    };
    let sum: f64 = all.iter().map(|d| d.work).sum();
    let unseen: f64 = all.iter().filter(|d| d.front < 1.0).map(|d| d.work).sum();
    format!(
        "{} worked most, {:.0}% of all work. Apps that were never in front did {:.0}%. The time is that of one of the {cores} processors, and only while Headroom ran.",
        plain(&first.app),
        first.work / sum * 100.0,
        unseen / sum * 100.0
    )
}

/// The answer to "Would more memory help?", or nothing before three days are known.
pub fn more_text(days: &[Day]) -> String {
    let share = |s: f64| match s * 100.0 {
        p if p < 1.0 => "less than 1%".to_string(),
        p => format!("{p:.0}%"),
    };
    match more_memory(days) {
        More::NotKnown => String::new(),
        More::No(s) => format!(
            "Would more memory help? Not here. Memory was short in {} of the time.",
            share(s)
        ),
        More::Sometimes(s) => format!(
            "Would more memory help? Now and then. Memory was short in {} of the time. Closing one large app does the same.",
            share(s)
        ),
        More::Yes(s) => format!(
            "Would more memory help? Yes, you would feel it. Memory was short in {} of the time.",
            share(s)
        ),
    }
}

impl Controller {
    pub fn connect_did(&self, window: &Main) {
        let this = self.clone();
        window.global::<Page>().on_choose(move |when| {
            if let Some(window) = this.window().upgrade() {
                window.global::<Page>().set_when(when);
                this.show_did(&window);
            }
        });
    }

    pub fn show_did(&self, window: &Main) {
        let page = window.global::<Page>();
        let at = match page.get_when() {
            1 => 0,
            2 => 1,
            _ => return,
        };
        let state = self.state();
        let state = state.borrow();
        let all = &state.did[at];
        let most = all.first().map_or(0.0, |d| d.work);
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let rows = all.iter().take(MOST).map(|d| row(d, most)).collect();
        let text = note(all, cores);
        drop(state);
        page.set_note(text.into());
        page.set_rows(model(rows));
    }

    pub fn show_more_memory(&self, window: &Main, days: &[Day]) {
        window
            .global::<Live>()
            .set_more_memory(more_text(days).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn did(app: &str, work: f64, front: f64) -> Did {
        Did {
            app: app.into(),
            work,
            traffic: 3e9,
            front,
        }
    }

    #[test]
    fn it_says_who_worked_and_what_nobody_watched() {
        let all = [did("msmpeng", 300.0, 0.0), did("sample", 100.0, 60.0)];
        let text = note(&all, 8);
        assert!(
            text.starts_with("Windows antivirus worked most, 75%"),
            "{text}"
        );
        assert!(text.contains("never in front did 75%"), "{text}");
        assert!(note(&[], 8).starts_with("Nothing"));
        let line = row(&all[0], 300.0);
        assert_eq!(
            (line.work.as_str(), line.front.as_str()),
            ("5 min", "Never")
        );
        assert!(!line.note.is_empty(), "a part of Windows is explained");
    }

    #[test]
    fn more_memory_is_only_advised_when_it_would_be_felt() {
        let days = |short: f64| {
            vec![
                Day {
                    short: Some(short),
                    ..Day::default()
                };
                4
            ]
        };
        assert_eq!(more_text(&days(0.0)[..2]), "");
        assert!(more_text(&days(0.0)).contains("Not here"));
        assert!(more_text(&days(0.05)).contains("Now and then"));
        assert!(more_text(&days(0.3)).contains("Yes"));
    }
}
