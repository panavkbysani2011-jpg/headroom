//! What the person asked for: one app that everything else waits for.
//! It only names apps. Whether each may be touched is still decided by the guard rules.

use crate::auto::Load;

/// Seconds an app must have been out of sight first, so switching back and forth changes nothing.
const AWAY: f64 = 20.0;
/// Work that is worth moving out of the way of one app: share of the processor, bytes a second.
const WORK: (f64, f64) = (0.01, 5e5);
/// More apps at once would hardly bring anything and would take longer to put back.
const MOST: usize = 8;

/// The apps that work while this one should have everything, the busiest first.
pub fn for_one(first: &str, loads: &[Load]) -> Vec<String> {
    let mut busy: Vec<&Load> = loads
        .iter()
        .filter(|l| l.app != first && l.away >= AWAY)
        .filter(|l| l.processor >= WORK.0 || l.traffic >= WORK.1)
        .collect();
    busy.sort_by(|a, b| b.processor.total_cmp(&a.processor));
    busy.iter().take(MOST).map(|l| l.app.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_apps_that_work_wait_for_the_one() {
        let load = |app: &str, processor, traffic, away| Load {
            app: app.into(),
            processor,
            traffic,
            away,
            ..Default::default()
        };
        let loads = [
            load("game", 0.6, 0.0, 0.0),
            load("copy", 0.0, 9e6, 300.0),
            load("sync", 0.2, 0.0, 300.0),
            load("notes", 0.001, 0.0, 300.0),
            load("chat", 0.3, 0.0, 2.0),
        ];
        assert_eq!(for_one("game", &loads), ["sync", "copy"]);
    }
}
