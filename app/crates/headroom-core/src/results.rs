//! What a person can send to the makers of Headroom: sums only. No names of apps, files, networks or people.

use crate::{
    smooth::Cause,
    story::{Event, What},
};

const DAY: u64 = 86_400;

fn middle(mut all: Vec<f64>) -> Option<f64> {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

/// `laptop` are lines about the laptop and the settings, already without anything private.
pub fn results(laptop: &[(&str, String)], events: &[Event], now: u64) -> String {
    let mut lines: Vec<String> = vec!["Headroom results".into()];
    lines.extend(
        laptop
            .iter()
            .map(|(name, value)| format!("{name}: {value}")),
    );
    let first = events.iter().map(|e| e.at).min().unwrap_or(now);
    let days = (now.saturating_sub(first) / DAY + 1).min(30);
    let many = |what: What| events.iter().filter(|e| e.what == what).count();
    lines.push(format!("Days in the record: {days}"));
    for (name, what) in [
        ("Stutters", What::Stutter),
        ("Helped and measured", What::Eased),
        ("Acted without measuring", What::Acted),
        ("Taken back because it did not help", What::Undone),
        ("Left alone", What::Left),
    ] {
        lines.push(format!("{name}: {}", many(what)));
    }
    for cause in [Cause::Processor, Cause::Memory, Cause::Drive, Cause::Heat] {
        let count = { events.iter() }
            .filter(|e| e.what == What::Stutter && e.cause == Some(cause))
            .count();
        lines.push(format!("Stutters from {}: {count}", cause.words()));
    }
    let faster: Vec<f64> = { events.iter() }
        .filter(|e| e.what == What::Eased)
        .filter_map(|e| e.times)
        .filter(|(_, after)| *after > 0.0)
        .map(|(before, after)| before / after)
        .collect();
    let tests = faster.len();
    lines.push(match middle(faster) {
        Some(times) => {
            format!("A small task was {times:.1} times as fast with help, middle of {tests} tests")
        }
        None => "A small task with and without help: not measured yet".into(),
    });
    lines.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_the_sums_and_no_names() {
        let event = |what, cause, times, at| Event {
            at,
            what,
            cause,
            apps: "secret diary".into(),
            times,
            expected: None,
            text: "secret diary was slow".into(),
        };
        let now = 40 * DAY;
        let events = [
            event(What::Stutter, Some(Cause::Memory), None, now - 2 * DAY),
            event(What::Stutter, None, None, now - DAY),
            event(
                What::Eased,
                Some(Cause::Processor),
                Some((300.0, 100.0)),
                now - 5,
            ),
        ];
        let text = results(&[("Memory", "8 GB".into())], &events, now);
        assert!(!text.contains("secret"), "{text}");
        for line in [
            "Memory: 8 GB",
            "Days in the record: 3",
            "Stutters: 2",
            "3.0 times as fast",
            "middle of 1 tests",
        ] {
            assert!(text.contains(line), "{line} in {text}");
        }
        assert!(results(&[], &[], now).contains("not measured yet"));
    }
}
