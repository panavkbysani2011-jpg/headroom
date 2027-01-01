//! What a person writes to the maker when something is wrong, and whether there is a newer Headroom. A report leaves the
//! laptop only when the person presses Send, and the page shows beforehand what goes with it.

use crate::letter::Laptop;
use serde_json::{Value, json};

/// What it is about, in the order of the page.
pub const KINDS: [&str; 3] = ["broken", "answer", "idea"];
/// Longer texts are cut here. The database refuses more.
pub const LONGEST: usize = 2000;

/// The text as it is sent: without what no keyboard writes, and not too long.
pub fn tidy(text: &str) -> String {
    let plain: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    plain
        .trim()
        .chars()
        .take(LONGEST)
        .collect::<String>()
        .trim_end()
        .into()
}

/// Something to read at all.
pub fn enough(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 4
}

/// The line for the database. `page` is where the person came from, `mistake` the last mistake of Headroom itself, and
/// `person` the random number of whoever shares numbers, so that deleting those deletes the report too.
pub fn line(
    kind: usize,
    text: &str,
    page: &str,
    laptop: &Laptop,
    mistake: Option<&str>,
    person: Option<&str>,
) -> Value {
    json!({
        "kind": KINDS.get(kind).unwrap_or(&KINDS[0]),
        "words": tidy(text),
        "page": page,
        "version": laptop.version,
        "windows": laptop.windows,
        "memory_gb": laptop.memory_gb,
        "threads": laptop.threads,
        "mistake": mistake.and_then(crate::letter::mistake_place),
        "person": person.filter(|p| !p.is_empty()),
    })
}

/// The same for the person to read, before it is sent.
pub fn goes_along(page: &str, laptop: &Laptop, mistake: Option<&str>) -> String {
    let mut text = format!(
        "Headroom {}, Windows build {}, {} GB of memory, {} processor threads, and the page you came from ({}).",
        laptop.version,
        laptop.windows,
        laptop.memory_gb,
        laptop.threads,
        page.replace('-', " ")
    );
    if let Some(place) = mistake.and_then(crate::letter::mistake_place) {
        text +=
            &format!(" Also the line in the program where Headroom last made a mistake ({place}).");
    }
    text
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut all = version.trim().split('.').map(|p| p.parse().ok());
    let three = [all.next()??, all.next()??, all.next()??];
    all.next().is_none().then_some(three)
}

/// The number of a newer Headroom and what is new in it, if the answer of the database names one.
pub fn newer(answer: &str, have: &str) -> Option<(String, String)> {
    let all: Value = serde_json::from_str(answer).ok()?;
    let line = all.get(0)?;
    let version = line.get("version")?.as_str()?;
    if parts(version)? <= parts(have)? {
        return None;
    }
    let words = line.get("words").and_then(Value::as_str).unwrap_or("");
    let words: String = tidy(words).replace('\n', " ").chars().take(200).collect();
    Some((version.trim().into(), words))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laptop() -> Laptop {
        Laptop {
            version: "0.2.0".into(),
            windows: 26100,
            memory_gb: 8,
            threads: 8,
            ..Laptop::default()
        }
    }

    #[test]
    fn a_report_is_short_and_says_what_goes_along() {
        assert_eq!(tidy("  one\r\ntwo\u{7}\u{0}  "), "one\ntwo");
        assert_eq!(tidy(&"a".repeat(5000)).len(), LONGEST);
        assert!(!enough("  ?! ok"));
        assert!(enough("it hangs"));
        let broke =
            "Headroom 0.2.0, today: panicked at crates\\headroom\\src\\app.rs:120:9:\nsecret words";
        let line = line(1, "wrong", "one-app", &laptop(), Some(broke), Some(""));
        assert_eq!(line["kind"], "answer");
        assert_eq!(line["mistake"], "app.rs:120");
        assert!(line["person"].is_null());
        assert!(
            !line.to_string().contains("secret"),
            "only the place of a mistake"
        );
        let said = goes_along("one-app", &laptop(), Some(broke));
        for part in ["0.2.0", "26100", "8 GB", "one app", "app.rs:120"] {
            assert!(said.contains(part), "{said}");
        }
        assert!(!goes_along("home", &laptop(), None).contains("mistake"));
    }

    #[test]
    fn only_a_higher_number_is_newer() {
        let answer = |v: &str| format!("[{{\"version\":\"{v}\",\"words\":\"Better\\nanswers\"}}]");
        assert_eq!(
            newer(&answer("0.2.1"), "0.2.0"),
            Some(("0.2.1".into(), "Better answers".into()))
        );
        assert!(
            newer(&answer("0.10.0"), "0.9.9").is_some(),
            "numbers, not letters"
        );
        for same in [
            answer("0.2.0"),
            answer("0.1.9"),
            answer("0.3"),
            answer("0.3.0.1"),
            "[]".into(),
            "no".into(),
        ] {
            assert!(newer(&same, "0.2.0").is_none(), "{same}");
        }
    }
}
