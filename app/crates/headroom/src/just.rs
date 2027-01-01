//! "What just happened?" on the page Watchdog: the last half hour in plain words, and who can be heard now.

use crate::{
    app::Controller,
    keeper,
    kit::{News, model},
    ui::{JustRow, Main, SoundRow, Watchdog},
};
use headroom_core::{
    diagnose::{plain, plain_list},
    just::{About, Line},
    story::{Event, What},
};
use headroom_win::Heard;
use slint::ComponentHandle;

const LONG: u64 = 1800;
/// More at once would be a list and no answer.
const FEW: usize = 8;

/// What the keeper hands over: when it happened in seconds since 1970, and the programs that push in front.
#[derive(Clone, Debug, Default)]
pub struct Last {
    pub lines: Vec<(u64, Line)>,
    pub pushy: Vec<(String, u32)>,
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "Just now".into(),
        60..120 => "1 minute ago".into(),
        s => format!("{} minutes ago", s / 60),
    }
}

fn area(about: About) -> &'static str {
    match about {
        About::Front => "Window",
        About::Charger => "Power",
        About::Network => "Network",
        About::Sound => "Sound",
        About::Drive => "Drive",
        About::Screen => "Screen",
    }
}

/// Both lists as one, the newest first.
fn rows(last: &Last, events: &[Event], now: u64, all: bool) -> (Vec<JustRow>, usize) {
    let mut list: Vec<(u64, &str, String)> = last
        .lines
        .iter()
        .map(|(at, l)| (*at, area(l.about), l.text.clone()))
        .collect();
    for e in events {
        let text = match (e.what, e.cause) {
            (What::Stutter, Some(cause)) => {
                format!("Things reacted slowly. The reason was {}.", cause.words())
            }
            (What::Stutter, None) => "Things reacted slowly.".into(),
            (What::Eased, _) if !e.apps.is_empty() => {
                format!("Headroom slowed {} down.", plain_list(&e.apps))
            }
            _ => continue,
        };
        list.push((e.at, "Speed", text));
    }
    list.retain(|(at, ..)| now.saturating_sub(*at) <= LONG);
    list.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let many = list.len();
    let most = if all { many } else { FEW };
    let rows = list.into_iter().take(most).map(|(at, area, text)| JustRow {
        when: ago(now.saturating_sub(at)).into(),
        area: area.into(),
        text: text.into(),
    });
    (rows.collect(), many)
}

fn sound_rows(list: &[Heard]) -> Vec<SoundRow> {
    list.iter()
        .map(|h| SoundRow {
            name: plain(&h.app).into(),
            key: h.app.as_str().into(),
            level: h.level as f32,
            muted: h.muted,
            text: match (h.muted, h.level) {
                (true, _) => "Muted",
                (_, l) if l > 0.001 => "Can be heard now",
                _ => "Open for sound, but silent",
            }
            .into(),
        })
        .collect()
}

impl Controller {
    pub fn connect_just(&self, window: &Main) {
        let page = window.global::<Watchdog>();
        let this = self.clone();
        page.on_listen(move || {
            if let Some(window) = this.window().upgrade() {
                window
                    .global::<Watchdog>()
                    .set_sound_note("Listening for a moment".into());
                this.apart(|tell| tell(News::Heard(headroom_win::heard())));
            }
        });
        let this = self.clone();
        page.on_mute(move |app, off| {
            let app = app.to_string();
            this.apart(move |tell| {
                headroom_win::mute(&app, off);
                tell(News::Heard(headroom_win::heard()));
            });
        });
        let this = self.clone();
        page.on_more_just(move |all| {
            if let Some(window) = this.window().upgrade() {
                window.global::<Watchdog>().set_just_all(all);
                this.show_just(&window);
            }
        });
    }

    pub fn show_heard(&self, window: &Main, list: Option<Vec<Heard>>) {
        let page = window.global::<Watchdog>();
        let note = match &list {
            None => "Windows did not say who plays sound.",
            Some(all) if all.is_empty() => {
                "No app is open for sound. What you hear comes from the laptop itself, such as its fan, or from another device."
            }
            Some(_) => {
                "Headroom looks at how loud each app is, never at what it plays. A browser counts as one app, also when only one of its tabs plays."
            }
        };
        page.set_sound_note(note.into());
        page.set_sounds(model(sound_rows(&list.unwrap_or_default())));
    }

    pub fn show_just(&self, window: &Main) {
        let page = window.global::<Watchdog>();
        let state = self.state().borrow();
        let (rows, many) = rows(
            &state.last,
            &state.watchdog.memory.events,
            keeper::now(),
            page.get_just_all(),
        );
        page.set_just(model(rows));
        page.set_just_more(many > FEW);
        let pushy: Vec<String> = state
            .last
            .pushy
            .iter()
            .take(3)
            .map(|(app, n)| format!("{} {n} times", plain(app)))
            .collect();
        page.set_pushy(if pushy.is_empty() {
            "".into()
        } else {
            format!(
                "Came to the front by itself since Headroom started: {}.",
                pushy.join(", ")
            )
            .into()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::smooth::Cause;

    #[test]
    fn both_lists_become_one() {
        let now = 1_800_000_000;
        let line = |text: &str| Line {
            at: 0.0,
            about: About::Sound,
            text: text.into(),
        };
        let last = Last {
            lines: vec![(now - 200, line("b")), (now - 5000, line("old"))],
            pushy: vec![],
        };
        let event = |at, what| Event {
            at,
            what,
            cause: Some(Cause::Drive),
            apps: String::new(),
            times: None,
            expected: None,
            text: String::new(),
        };
        let events = [event(now - 30, What::Stutter), event(now - 10, What::Eased)];
        let (list, many) = rows(&last, &events, now, false);
        assert_eq!(many, 2);
        assert_eq!(list[0].when, "Just now");
        assert_eq!(list[0].area, "Speed");
        assert_eq!(
            (list[1].when.as_str(), list[1].text.as_str()),
            ("3 minutes ago", "b")
        );
    }
}
