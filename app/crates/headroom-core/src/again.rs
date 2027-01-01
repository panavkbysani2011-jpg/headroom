//! "Put my things back": keeps which apps and folders are open, and offers them again after a restart.

use crate::numbers::Number;

pub const KIND: &str = "here-";
/// More would open a storm of windows.
const MOST: usize = 12;
/// Older than this the person has moved on.
const OLD: u64 = 4 * 86_400;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thing {
    /// Its name, and the place of its file or its address in the Store.
    App(String, String),
    Folder(String),
}

impl Thing {
    fn place(&self) -> &str {
        match self {
            Thing::App(_, place) | Thing::Folder(place) => place,
        }
    }
}

pub fn numbers(things: &[Thing], now: u64) -> Vec<Number> {
    things
        .iter()
        .map(|t| {
            let (kind, name) = match t {
                Thing::App(name, _) => ("app", name.as_str()),
                Thing::Folder(_) => ("folder", ""),
            };
            Number {
                kind: format!("{KIND}{kind}"),
                a: t.place().into(),
                b: name.into(),
                value: 1.0,
                at: now,
            }
        })
        .collect()
}

/// What was open before this start and is not open now. Empty if that is too long ago.
pub fn offer(kept: &[Number], open: &[Thing], now: u64) -> Vec<Thing> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut all: Vec<Thing> = kept
        .iter()
        .filter(|n| n.at <= now && now - n.at < OLD)
        .filter_map(|n| match n.kind.strip_prefix(KIND)? {
            "app" => Some(Thing::App(n.b.clone(), n.a.clone())),
            "folder" => Some(Thing::Folder(n.a.clone())),
            _ => None,
        })
        .filter(|t| !open.iter().any(|o| same(o.place(), t.place())))
        .collect();
    all.sort();
    all.truncate(MOST);
    all
}

/// "Editor, Browser and 2 folders"
pub fn words(things: &[Thing]) -> String {
    let apps: Vec<&str> = things
        .iter()
        .filter_map(|t| match t {
            Thing::App(name, _) => Some(name.as_str()),
            Thing::Folder(_) => None,
        })
        .collect();
    let folders = things.len() - apps.len();
    let mut parts: Vec<String> = apps
        .iter()
        .take(4)
        .map(|a| crate::diagnose::plain(a))
        .collect();
    if apps.len() > 4 {
        parts.push(format!("{} more apps", apps.len() - 4));
    }
    match folders {
        0 => {}
        1 => parts.push("1 folder".into()),
        n => parts.push(format!("{n} folders")),
    }
    let last = parts.pop().unwrap_or_default();
    if parts.is_empty() {
        last
    } else {
        format!("{} and {last}", parts.join(", "))
    }
}

/// Decides what is written down. When the laptop shuts down, the apps close one after the other. So a list that got much
/// shorter has to stay like that for a while before it is believed.
#[derive(Debug, Default)]
pub struct Keep {
    written: Option<Vec<Thing>>,
    seen: Option<(Vec<Thing>, u32)>,
}

impl Keep {
    /// Called about once a minute. Gives the list when it has to be written down.
    pub fn look(&mut self, mut open: Vec<Thing>) -> Option<Vec<Thing>> {
        open.sort();
        open.dedup();
        if self.written.as_ref() == Some(&open) {
            self.seen = None;
            return None;
        }
        let looks = match &self.seen {
            Some((before, looks)) if *before == open => looks + 1,
            _ => 1,
        };
        let before = self.written.as_ref().map_or(0, Vec::len);
        let needed = if open.len() * 2 < before || open.is_empty() {
            5
        } else {
            2
        };
        if looks < needed {
            self.seen = Some((open, looks));
            return None;
        }
        self.seen = None;
        self.written = Some(open.clone());
        Some(open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Thing {
        Thing::App(name.into(), format!("C:\\Apps\\{name}.exe"))
    }

    #[test]
    fn only_what_is_gone_is_offered() {
        let things = [
            app("editor"),
            app("browser"),
            Thing::Folder("C:\\Work".into()),
        ];
        let kept = numbers(&things, 1000);
        let open = [Thing::App("Browser".into(), "c:\\apps\\BROWSER.exe".into())];
        let all = offer(&kept, &open, 2000);
        assert_eq!(all, [app("editor"), Thing::Folder("C:\\Work".into())]);
        assert_eq!(words(&all), "Editor and 1 folder");
        assert!(offer(&kept, &open, 1000 + OLD).is_empty(), "too long ago");
        assert!(offer(&kept, &open, 10).is_empty(), "the clock was wrong");
    }

    #[test]
    fn a_shutdown_does_not_empty_the_list() {
        let mut keep = Keep::default();
        let all = vec![app("a"), app("b"), app("c"), app("d")];
        assert!(
            keep.look(all.clone()).is_none(),
            "a window may only pass by"
        );
        assert_eq!(keep.look(all.clone()), Some(all.clone()));
        assert!(keep.look(all.clone()).is_none(), "nothing new");
        // Two looks while everything closes.
        assert!(keep.look(vec![app("a")]).is_none());
        assert!(keep.look(vec![app("a")]).is_none());
        for _ in 0..2 {
            assert!(keep.look(vec![app("a")]).is_none());
        }
        assert_eq!(
            keep.look(vec![app("a")]),
            Some(vec![app("a")]),
            "it stayed so"
        );
    }

    #[test]
    fn many_things_are_said_in_few_words() {
        let many: Vec<Thing> = ["a", "b", "c", "d", "e", "f"].map(app).into();
        assert_eq!(words(&many), "A, B, C, D and 2 more apps");
        assert_eq!(
            words(&[Thing::Folder("x".into()), Thing::Folder("y".into())]),
            "2 folders"
        );
        assert_eq!(words(&[]), "");
    }
}
