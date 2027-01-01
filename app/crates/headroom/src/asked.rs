//! Orders from outside, such as `headroom --slow`. They are passed to the Headroom that runs already, in a small file.
//! Only these few words are understood, and all of them can be undone.

use crate::settings;
use std::{
    fs,
    io::{self, Read},
    path::PathBuf,
};

pub const SIGNAL: &str = r"Local\Headroom.asked";
/// Shift was held while Headroom was opened a second time.
pub const CAREFUL: &str = "careful";
const MOST: usize = 10;
const LARGEST: u64 = 4096;

fn file() -> Option<PathBuf> {
    Some(settings::folder()?.join("asked.txt"))
}

/// What the words after the program name ask for, or `None` if they are no order.
pub fn order(words: &[String]) -> Option<String> {
    let app = || words.get(1).filter(|a| fits(a));
    match words.first()?.as_str() {
        "--slow" => Some("slownow".into()),
        "--undo-all" => Some("undo".into()),
        "--calm" => Some(format!("calm:{}", app()?)),
        "--first" => Some(format!("first:{}", app()?)),
        "--tell" => Some(format!("tell:{}", app()?)),
        "--first-end" => Some("first:".into()),
        _ => None,
    }
}

/// A plain program name, never a path.
fn fits(app: &str) -> bool {
    (1..=80).contains(&app.chars().count())
        && !app
            .chars()
            .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
}

pub fn send(order: &str) -> io::Result<()> {
    use io::Write;
    let path = file().ok_or_else(|| io::Error::other("no folder"))?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{order}")
}

/// The orders that wait, and removes them. Lines that no `order` could have written are left out.
pub fn take() -> Vec<String> {
    let Some(path) = file() else {
        return Vec::new();
    };
    // Renamed first, so an order that comes now is not lost.
    let taken = path.with_extension("old");
    if fs::rename(&path, &taken).is_err() {
        return Vec::new();
    }
    let mut text = String::new();
    // Another program could have written anything in there.
    let read = fs::File::open(&taken)
        .and_then(|file| io::Read::take(file, LARGEST).read_to_string(&mut text));
    // What stays behind is replaced the next time.
    let _ = fs::remove_file(&taken);
    if read.is_err() {
        return Vec::new();
    }
    text.lines()
        .filter(|line| match line.split_once(':') {
            None => ["slownow", "undo", CAREFUL].contains(line),
            Some(("calm" | "tell" | "wait" | "go", app)) => fits(app),
            Some(("first", app)) => app.is_empty() || fits(app),
            Some(_) => false,
        })
        .take(MOST)
        .map(String::from)
        .collect()
}

/// What came of an order of the emergency window, which is another program. See emergency.rs.
fn answer_file() -> Option<PathBuf> {
    Some(settings::folder()?.join("answer.txt"))
}

pub fn answer(text: &str) {
    if let Some(path) = answer_file() {
        // Without it the window only says that there is no answer.
        let _ = fs::write(path, text);
    }
}

pub fn answered() -> Option<String> {
    let text = fs::read_to_string(answer_file()?).ok()?;
    let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
    (!text.is_empty()).then_some(text)
}

pub fn forget_answer() {
    if let Some(path) = answer_file() {
        // Not there is the usual case.
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_orders_get_through() {
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(order(&words(&["--slow"])).as_deref(), Some("slownow"));
        assert_eq!(
            order(&words(&["--calm", "Sync App.exe"])).as_deref(),
            Some("calm:Sync App.exe")
        );
        for bad in [
            &["--calm"][..],
            &["--calm", "C:\\Windows\\x.exe"],
            &["--first", "a\nundo"],
            &["--delete", "x"],
            &[],
        ] {
            assert_eq!(order(&words(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn orders_are_taken_once() {
        let folder = settings::folder().expect("folder");
        fs::create_dir_all(&folder).expect("made");
        for line in [
            "first:game",
            "tell:build",
            "tell:",
            "wait:game",
            "wait:C:\\game",
            "format:c",
            "settings",
            "first:",
            "undo",
            CAREFUL,
        ] {
            send(line).expect("written");
        }
        assert_eq!(
            take(),
            [
                "first:game",
                "tell:build",
                "wait:game",
                "first:",
                "undo",
                CAREFUL
            ]
        );
        assert!(take().is_empty());
    }
}
