//! The last minutes in plain words: which program took the front, where the sound went, when the charger came off.
//! Names of programs only, no titles of windows. Kept in memory, never written down.

use crate::diagnose::plain;
use std::collections::{BTreeMap, VecDeque};

/// Older things are forgotten.
const KEEP: f64 = 1800.0;
const MOST: usize = 60;
/// Two sounds or connections that go back and forth are one thing.
const SAME: f64 = 20.0;

/// How a program came to the front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Came {
    /// The person clicked, tapped or pressed a key that changes windows.
    Chosen,
    /// The window before it is gone, so the next one took its place.
    Next,
    /// Nobody did anything that would open a window.
    ByItself,
    /// The same, but the laptop was in use at that moment, so somebody was disturbed.
    WhileUsed,
}

/// What can be asked in a moment. `None` is not known, and then nothing is said about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub charger: Option<bool>,
    pub online: Option<bool>,
    /// The name of the speaker or headset that plays.
    pub speaker: Option<String>,
    /// Letters of the drives.
    pub drives: Option<Vec<char>>,
    /// Number of screens, width and height of the main one.
    pub screens: Option<(u32, u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Front,
    Charger,
    Network,
    Sound,
    Drive,
    Screen,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds since Headroom started.
    pub at: f64,
    pub about: About,
    pub text: String,
}

#[derive(Default)]
pub struct Just {
    lines: VecDeque<Line>,
    state: State,
    front: Option<String>,
    /// How often each program took the front by itself, since Headroom started.
    took: BTreeMap<String, u32>,
}

impl Just {
    fn say(&mut self, at: f64, about: About, text: String) {
        while self.lines.len() >= MOST || self.lines.front().is_some_and(|l| at - l.at > KEEP) {
            self.lines.pop_front();
        }
        self.lines.push_back(Line { at, about, text });
    }

    /// `name` is how the program is called on the screen, `part` if it belongs to Windows itself.
    pub fn front(&mut self, at: f64, name: &str, part: bool, came: Came) {
        let before = self.front.replace(name.into());
        let Some(before) = before.filter(|b| b != name) else {
            return;
        };
        if !matches!(came, Came::ByItself | Came::WhileUsed) {
            return;
        }
        *self.took.entry(name.into()).or_default() += 1;
        let who = if part {
            format!("{}, a part of Windows,", plain(name))
        } else {
            plain(name)
        };
        let before = plain(&before);
        let text = match came {
            Came::WhileUsed => {
                format!(
                    "{who} came in front of {before} while you were using it. No click was seen."
                )
            }
            _ => format!("{who} came in front of {before} by itself."),
        };
        self.say(at, About::Front, text);
    }

    pub fn look(&mut self, at: f64, new: State) {
        let old = self.state.clone();
        let both = |a: Option<bool>, b: Option<bool>| a.zip(b).filter(|(a, b)| a != b);
        if let Some((_, on)) = both(old.charger, new.charger) {
            let text = if on {
                "The charger was plugged in."
            } else {
                "The charger came off."
            };
            self.say(at, About::Charger, text.into());
        }
        if let Some((_, on)) = both(old.online, new.online) {
            let text = if on {
                "The network is back."
            } else {
                "The network was lost."
            };
            self.say(at, About::Network, text.into());
        }
        if let Some((from, to)) = old.speaker.as_ref().zip(new.speaker.as_ref())
            && from != to
        {
            self.sound(at, from, to);
        }
        if let Some((from, to)) = old.drives.as_ref().zip(new.drives.as_ref()) {
            for drive in to.iter().filter(|d| !from.contains(d)) {
                self.say(at, About::Drive, format!("Drive {drive}: appeared."));
            }
            for drive in from.iter().filter(|d| !to.contains(d)) {
                self.say(at, About::Drive, format!("Drive {drive}: is gone."));
            }
        }
        if let Some((from, to)) = old.screens.zip(new.screens)
            && from != to
        {
            let text = if to.0 > from.0 {
                "A screen was added.".to_string()
            } else if to.0 < from.0 {
                "A screen went away.".to_string()
            } else {
                format!(
                    "The screen changed from {} by {} to {} by {}.",
                    from.1, from.2, to.1, to.2
                )
            };
            self.say(at, About::Screen, text);
        }
        // What is not known this time keeps its last answer, so nothing is missed.
        self.state = State {
            charger: new.charger.or(old.charger),
            online: new.online.or(old.online),
            speaker: new.speaker.or(old.speaker),
            drives: new.drives.or(old.drives),
            screens: new.screens.or(old.screens),
        };
    }

    fn sound(&mut self, at: f64, from: &str, to: &str) {
        let back = format!("Sound moved from {to} to {from}.");
        let last = self
            .lines
            .iter()
            .rposition(|l| l.about == About::Sound && at - l.at < SAME && l.text == back);
        match last {
            // There and back again: the person would only be confused by two lines.
            Some(i) => {
                if let Some(line) = self.lines.get_mut(i) {
                    line.text = format!("Sound left {to} for a moment and came back.");
                }
            }
            None => self.say(
                at,
                About::Sound,
                format!("Sound moved from {from} to {to}."),
            ),
        }
    }

    /// The newest first.
    pub fn lines(&self, now: f64) -> Vec<Line> {
        let young = self.lines.iter().rev().filter(|l| now - l.at <= KEEP);
        young.cloned().collect()
    }

    /// Programs that took the front by themselves at least twice, the worst first.
    pub fn pushy(&self) -> Vec<(String, u32)> {
        let mut all: Vec<_> = self
            .took
            .iter()
            .filter(|(_, n)| **n >= 2)
            .map(|(name, n)| (name.clone(), *n))
            .collect();
        all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        all
    }
}

/// Decides how a program came to the front. `typed` is seconds since any input, `pressed` if a mouse button, a tap or a
/// key that changes windows was used since the last look, `gone` if the window before it has closed or was put away.
pub fn came(typed: f64, pressed: bool, gone: bool) -> Came {
    if gone {
        Came::Next
    } else if pressed {
        Came::Chosen
    } else if typed < 2.0 {
        Came::WhileUsed
    } else {
        Came::ByItself
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(just: &Just, now: f64) -> Vec<String> {
        just.lines(now).into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn only_what_nobody_asked_for_is_told() {
        let mut just = Just::default();
        just.front(1.0, "Editor", false, Came::ByItself);
        assert!(texts(&just, 1.0).is_empty(), "nothing was there before it");
        just.front(2.0, "Mail", false, Came::Chosen);
        just.front(3.0, "Editor", false, Came::Next);
        assert!(texts(&just, 3.0).is_empty());
        just.front(4.0, "Chat", false, Came::WhileUsed);
        just.front(5.0, "Editor", false, Came::Chosen);
        just.front(6.0, "Chat", false, Came::ByItself);
        just.front(7.0, "Search", true, Came::ByItself);
        assert_eq!(
            texts(&just, 8.0),
            [
                "Search, a part of Windows, came in front of Chat by itself.",
                "Chat came in front of Editor by itself.",
                "Chat came in front of Editor while you were using it. No click was seen.",
            ]
        );
        assert_eq!(just.pushy(), [("Chat".to_string(), 2)]);
        assert!(just.lines(8.0 + KEEP).is_empty(), "it is forgotten");
    }

    #[test]
    fn changes_are_told_and_the_first_look_is_silent() {
        let mut just = Just::default();
        let first = State {
            charger: Some(true),
            online: Some(true),
            speaker: Some("Speakers".into()),
            drives: Some(vec!['C']),
            screens: Some((1, 1920, 1080)),
        };
        just.look(1.0, first.clone());
        assert!(just.lines(1.0).is_empty());
        just.look(2.0, State::default());
        assert!(just.lines(2.0).is_empty(), "not known is not a change");
        let other = State {
            charger: Some(false),
            online: Some(false),
            speaker: Some("Headset".into()),
            drives: Some(vec!['C', 'E']),
            screens: Some((2, 1920, 1080)),
        };
        just.look(3.0, other);
        assert_eq!(
            texts(&just, 3.0),
            [
                "A screen was added.",
                "Drive E: appeared.",
                "Sound moved from Speakers to Headset.",
                "The network was lost.",
                "The charger came off.",
            ]
        );
        just.look(4.0, first);
        let now = texts(&just, 4.0);
        assert_eq!(now.len(), 9, "there and back again is one line for sound");
        assert!(now.contains(&"Sound left Speakers for a moment and came back.".to_string()));
    }

    #[test]
    fn a_click_or_a_closed_window_explains_it() {
        assert_eq!(came(0.1, true, false), Came::Chosen);
        assert_eq!(came(0.1, true, true), Came::Next);
        assert_eq!(came(0.1, false, false), Came::WhileUsed);
        assert_eq!(came(30.0, false, false), Came::ByItself);
    }

    #[test]
    fn it_stays_small() {
        let mut just = Just::default();
        for i in 0..500 {
            let name = if i % 2 == 0 { "A" } else { "B" };
            just.front(f64::from(i), name, false, Came::ByItself);
        }
        assert!(just.lines(500.0).len() <= MOST);
    }
}
