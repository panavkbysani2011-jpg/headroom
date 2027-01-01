//! Fills the page about crashes and other troubles.

use crate::{
    app::Controller,
    keeper::{ago, now},
    kit::{deep_rows, model},
    ui::{CaseRow, Crashes, Main, MomentRow, Status, TroubleDay},
};
use headroom_core::{
    cases::{self, Case, DAYS, Sure},
    deep::Detail,
    records::{self, Record, Trouble},
};
use slint::ComponentHandle;

/// Lines of the list before somebody asks for all.
const FIRST: usize = 12;
/// Lines in the card of one day.
const LINES: usize = 5;
const DAY: u64 = 86_400;

#[derive(Default)]
pub struct Page {
    /// The newest first.
    all: Vec<Record>,
    known: bool,
    cases: Vec<Case>,
    lines: Vec<Detail>,
    whole: bool,
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn of_app(what: Trouble) -> bool {
    matches!(what, Trouble::Crash | Trouble::Freeze)
}

fn counts(case: &Case, now: u64) -> String {
    let mut parts = Vec::new();
    if case.crashes > 0 {
        parts.push(match case.crashes {
            1 => "crashed once".into(),
            n => format!("crashed {n} times"),
        });
    }
    if case.freezes > 0 {
        parts.push(match case.freezes {
            1 => "stopped answering once".into(),
            n => format!("stopped answering {n} times"),
        });
    }
    format!("{}, last {}", parts.join(", "), ago(case.last, now))
}

fn case_row(case: &Case, now: u64) -> CaseRow {
    let most = f32::from(case.days.iter().copied().max().unwrap_or(1).max(1));
    CaseRow {
        app: headroom_core::diagnose::plain(&case.app).into(),
        count: counts(case, now).into(),
        sure: case.sure.word().into(),
        status: if case.sure == Sure::Unknown {
            Status::Unknown
        } else {
            Status::Warning
        },
        answer: case.answer.as_str().into(),
        step: case.step.as_str().into(),
        signs: model(case.signs.iter().map(Into::into).collect()),
        technical: case.technical.as_str().into(),
        button: case.place.map_or("", crate::doctor::place_button).into(),
        days: model(case.days.iter().map(|n| f32::from(*n) / most).collect()),
    }
}

/// One column for each day, today last.
fn days(all: &[Record], now: u64) -> Vec<TroubleDay> {
    let mut list = [(0_u32, 0_u32); DAYS];
    let mut what: Vec<Vec<(String, u32)>> = vec![Vec::new(); DAYS];
    for record in all {
        let ago = (now.saturating_sub(record.at) / DAY) as usize;
        if let Some(day) = DAYS.checked_sub(ago + 1).and_then(|i| list.get_mut(i)) {
            if let (Some(text), Some(lines)) =
                (records::moment(record), what.get_mut(DAYS - ago - 1))
            {
                match lines.iter_mut().find(|(t, _)| *t == text) {
                    Some((_, times)) => *times += 1,
                    None => lines.push((text, 1)),
                }
            }
            if of_app(record.what) {
                day.0 += 1;
            } else {
                day.1 += 1;
            }
        }
    }
    let most = list.iter().map(|d| d.0 + d.1).max().unwrap_or(1).max(1) as f32;
    let when = |i: usize| match DAYS - 1 - i {
        0 => "The past 24 hours".to_string(),
        1 => "1 day ago".into(),
        n => format!("{n} days ago"),
    };
    list.iter()
        .zip(what)
        .enumerate()
        .map(|(i, ((apps, laptop), mut lines))| {
            lines.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
            let more = lines.len().saturating_sub(LINES);
            lines.truncate(LINES);
            let mut names: Vec<String> = { lines.iter() }
                .map(|(text, _)| crate::charts::fitting(text, 46))
                .collect();
            let mut amounts: Vec<String> = { lines.iter() }
                .map(|(_, times)| format!("{times}×"))
                .collect();
            if more > 0 {
                names.push(count(more, "other kind"));
                amounts.push(String::new());
            }
            TroubleDay {
                when: when(i).into(),
                names: names.join("\n").into(),
                amounts: amounts.join("\n").into(),
                apps: *apps as f32 / most,
                laptop: *laptop as f32 / most,
                text: format!("{apps} in apps, {laptop} in the laptop").into(),
            }
        })
        .collect()
}

/// The sentence at the top.
fn headline(cases: &[Case], lines: &[Detail]) -> (String, String) {
    let again = cases.iter().filter(|c| c.crashes + c.freezes > 1).count();
    let title = match (cases.len(), lines.len()) {
        (0, 0) => "Nothing went wrong in 30 days".into(),
        (0, n) => format!("{} with the laptop itself", count(n, "kind of trouble")),
        (n, 0) => format!("{} had trouble", count(n, "app")),
        (n, m) => format!(
            "{} had trouble, and {} with the laptop itself",
            count(n, "app"),
            count(m, "kind")
        ),
    };
    let detail = match again {
        0 if cases.is_empty() => String::new(),
        0 => "No app did it twice, so there is nothing to worry about yet.".into(),
        1 => "One app did it more than once. That one is worth a look.".into(),
        n => format!("{n} apps did it more than once. Those are worth a look."),
    };
    (title, detail)
}

/// Facts only, for somebody who helps. No names of people, folders or networks.
fn report(page: &Page, now: u64) -> String {
    let mut text = String::from("What went wrong on this laptop in 30 days, by Headroom\r\n\r\n");
    for case in &page.cases {
        text += &format!(
            "{}: {}. {}: {} {}\r\n",
            case.app,
            counts(case, now),
            case.sure.word(),
            case.answer,
            case.technical
        );
        for sign in &case.signs {
            text += &format!("- {sign}\r\n");
        }
    }
    for line in &page.lines {
        text += &format!("{}: {}\r\n", line.name, line.value);
    }
    text
}

impl Page {
    /// Nothing until the record of Windows was read once.
    pub fn cases(&self) -> Option<&[cases::Case]> {
        self.known.then_some(&self.cases[..])
    }

    pub fn records(&self) -> &[Record] {
        &self.all
    }
}

impl Controller {
    pub fn show_troubles(&self, window: &Main, all: &[Record]) {
        let now = now();
        let all = &records::settle(all)[..];
        let since = now.saturating_sub(DAYS as u64 * DAY);
        let recent: Vec<Record> = all.iter().filter(|r| r.at >= since).cloned().collect();
        let mut lines = records::summary(&recent, now);
        // Apps have their own cards.
        lines.retain(|l| !records::APP_LINES.contains(&l.name));
        let page = Page {
            known: true,
            // Older ones still help to see a pattern.
            cases: cases::cases(all, now),
            lines,
            all: recent,
            whole: self.state().borrow().crashes.whole,
        };
        let ui = window.global::<Crashes>();
        let (title, detail) = headline(&page.cases, &page.lines);
        ui.set_headline(title.into());
        ui.set_detail(detail.into());
        ui.set_days(model(days(&page.all, now)));
        ui.set_cases(model(page.cases.iter().map(|c| case_row(c, now)).collect()));
        ui.set_lines(deep_rows(&page.lines));
        ui.set_report(report(&page, now).into());
        ui.set_known(true);
        self.state().borrow_mut().crashes = page;
        self.show_moments(window);
    }

    fn show_moments(&self, window: &Main) {
        let state = self.state().borrow();
        let page = &state.crashes;
        let now = now();
        let all: Vec<MomentRow> = page
            .all
            .iter()
            .filter_map(|r| {
                Some(MomentRow {
                    when: ago(r.at, now).into(),
                    title: records::moment(r)?.into(),
                    status: match r.what {
                        Trouble::Planned => Status::Unknown,
                        what if what.is_danger() => Status::Danger,
                        _ => Status::Warning,
                    },
                })
            })
            .collect();
        let more = all.len().saturating_sub(FIRST);
        let shown = if page.whole { all.len() } else { FIRST };
        let ui = window.global::<Crashes>();
        ui.set_moments(model(all.into_iter().take(shown).collect()));
        ui.set_more(
            match (more, page.whole) {
                (0, _) | (_, true) => String::new(),
                (n, false) => format!("Show {n} more"),
            }
            .into(),
        );
    }

    pub fn connect_crashes(&self, window: &Main) {
        let ui = window.global::<Crashes>();
        let open = |find: fn(&Page, usize) -> Option<headroom_core::diagnose::Place>| {
            let (this, weak) = (self.clone(), window.as_weak());
            move |index: i32| {
                let place = find(&this.state().borrow().crashes, index as usize);
                if let Some((window, place)) = weak.upgrade().zip(place) {
                    this.open_place(&window, place);
                }
            }
        };
        ui.on_open_case(open(|page, i| page.cases.get(i)?.place));
        ui.on_open_line(open(|page, i| page.lines.get(i)?.place));
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_show_all(move || {
            this.state().borrow_mut().crashes.whole = true;
            if let Some(window) = weak.upgrade() {
                this.show_moments(&window);
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_copied(move || {
            if let Some(window) = weak.upgrade() {
                this.toast(&window, "Copied.", "");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_words_fit_the_records() {
        let at = |days: u64, what| Record {
            at: now() - days * DAY - 60,
            name: "notes".into(),
            ..Record::new(what)
        };
        let all = [
            at(0, Trouble::Crash),
            at(0, Trouble::Update),
            at(2, Trouble::Crash),
        ];
        let list = days(&all, now());
        assert_eq!(list.len(), DAYS);
        let today = &list[DAYS - 1];
        assert_eq!((today.apps, today.laptop), (0.5, 0.5));
        assert_eq!(today.names.lines().next(), Some("Notes crashed"));
        assert_eq!(today.amounts.lines().count(), 2);
        let earlier = &list[DAYS - 3];
        assert_eq!(earlier.when, "2 days ago");
        assert_eq!(earlier.text, "1 in apps, 0 in the laptop");
        assert_eq!(
            (list[0].when.as_str(), list[0].names.as_str()),
            ("29 days ago", "")
        );
        let cases = cases::cases(&all, now());
        assert_eq!(
            counts(&cases[0], now()),
            "crashed 2 times, last 1 minute ago"
        );
        let (title, detail) = headline(&cases, &[]);
        assert_eq!(title, "1 app had trouble");
        assert!(detail.starts_with("One app did it more than once"));
        assert_eq!(headline(&[], &[]).0, "Nothing went wrong in 30 days");
    }
}
