//! Home learns what this person comes for: the pages that are opened most, newer days counting more, and until something is
//! known what they said they use the laptop for. Only counts of pages, and only on this laptop.

use serde::{Deserialize, Serialize};

/// How often a page was opened, fading by half every two weeks, and the day of the last time, counted from 1970.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visit {
    pub page: String,
    pub often: f64,
    pub day: u64,
}

/// What the first start asks, in the order of its cards.
pub const USES: [&str; 5] = ["school", "games", "pictures", "code", "browsing"];
/// Pages that have a live number of their own on Home.
const GLANCES: [&str; 5] = ["processor", "storage", "battery", "network", "apps"];
/// Pages that Home can offer a way to, with everything that is not reached from there anyway.
const WAYS: [&str; 12] = [
    "startup", "crashes", "history", "watchdog", "whole", "clean", "space", "programs", "options",
    "memory", "laptop", "develop",
];
/// Opened as often as this, a page is something the person comes for.
const COMES_FOR: f64 = 2.5;
/// So many visits, and what was said at the start does not matter any more.
const KNOWN: f64 = 6.0;

fn weight(visit: &Visit, today: u64) -> f64 {
    visit.often * 0.5_f64.powf(today.saturating_sub(visit.day) as f64 / 14.0)
}

pub fn came(visits: &mut Vec<Visit>, page: &str, today: u64) {
    if !GLANCES.contains(&page) && !WAYS.contains(&page) {
        return;
    }
    let at = { visits.iter() }.position(|v| v.page == page);
    let at = at.unwrap_or_else(|| {
        visits.push(Visit {
            page: page.into(),
            ..Visit::default()
        });
        visits.len() - 1
    });
    visits[at] = Visit {
        page: page.into(),
        often: weight(&visits[at], today) + 1.0,
        day: today,
    };
}

fn often(visits: &[Visit], page: &str, today: u64) -> f64 {
    { visits.iter() }
        .find(|v| v.page == page)
        .map_or(0.0, |v| weight(v, today))
}

/// The three numbers for Home, the most wanted first, and whether that was learned and not only guessed.
pub fn glances(
    visits: &[Visit],
    uses: &[bool; 5],
    battery: bool,
    today: u64,
) -> (Vec<&'static str>, bool) {
    // School, games, pictures and film, code, browsing.
    let told = |page: &str| -> f64 {
        let fits: &[usize] = match page {
            "processor" => &[1, 2, 3],
            "storage" => &[0, 2],
            "battery" => &[0, 4],
            "network" => &[1, 4],
            _ => &[3],
        };
        fits.iter().filter(|i| uses[**i]).count() as f64
    };
    let seen: f64 = GLANCES.iter().map(|p| often(visits, p, today)).sum();
    let known = (seen / KNOWN).min(1.0);
    let mut all: Vec<(&str, f64)> = { GLANCES.iter().enumerate() }
        .filter(|(_, page)| battery || **page != "battery")
        // The usual order decides where nothing else does.
        .map(|(i, page)| {
            let guess = told(page) * 2.0 - i as f64 * 0.01;
            (*page, often(visits, page, today) + guess * (1.0 - known))
        })
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let three = all.into_iter().take(3).map(|(page, _)| page).collect();
    (three, known >= 1.0)
}

/// Up to four other pages that the person comes for.
pub fn ways(visits: &[Visit], today: u64) -> Vec<&'static str> {
    let mut all: Vec<(&str, f64)> = { WAYS.iter() }
        .map(|page| (*page, often(visits, page, today)))
        .filter(|(_, often)| *often >= COMES_FOR)
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().take(4).map(|(page, _)| page).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_known_is_the_usual_home() {
        let (three, learned) = glances(&[], &[false; 5], true, 100);
        assert_eq!(
            (three, learned),
            (vec!["processor", "storage", "battery"], false)
        );
        let (three, _) = glances(&[], &[false; 5], false, 100);
        assert_eq!(three, ["processor", "storage", "network"], "no battery");
    }

    #[test]
    fn what_was_said_comes_first_and_what_is_done_counts_more() {
        let mut uses = [false; 5];
        uses[1] = true;
        let (three, _) = glances(&[], &uses, true, 100);
        assert_eq!(&three[..2], ["processor", "network"], "games");
        let mut visits = Vec::new();
        for _ in 0..7 {
            came(&mut visits, "storage", 100);
        }
        let (three, learned) = glances(&visits, &uses, true, 100);
        assert!(three[0] == "storage" && learned);
        let (_, learned) = glances(&visits, &uses, true, 160);
        assert!(!learned, "two months later that is long ago");
    }

    #[test]
    fn only_pages_that_are_really_wanted_get_a_way() {
        let mut visits = Vec::new();
        came(&mut visits, "crashes", 100);
        came(&mut visits, "home", 100);
        assert!(ways(&visits, 100).is_empty() && visits.len() == 1);
        for _ in 0..4 {
            came(&mut visits, "startup", 101);
        }
        assert_eq!(ways(&visits, 101), ["startup"]);
        assert!(ways(&visits, 140).is_empty(), "not any more");
    }
}
