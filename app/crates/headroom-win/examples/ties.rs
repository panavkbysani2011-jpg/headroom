//! Looks for a minute who works for whom on this laptop, and what counts as needed. Changes nothing.

use headroom_core::aware::Aware;
use std::{collections::BTreeSet, time::Duration};

fn main() {
    let mut aware = Aware::default();
    let seconds: u32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let clock = || std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
    let (mut apps, mut cost) = (BTreeSet::new(), 0.0);
    for look in 0..seconds / 4 {
        let now = f64::from(look) * 4.0;
        let begun = std::time::Instant::now();
        let Some(seen) = headroom_win::everything() else {
            continue;
        };
        let shown: BTreeSet<u32> = { headroom_win::windowed().iter() }.map(|w| w.0).collect();
        let windowed = seen.iter().filter(|s| shown.contains(&s.pid));
        aware.know_windows(windowed.map(|s| s.app.clone()));
        if let Some(front) = headroom_win::front() {
            aware.front(&front, now, clock());
        }
        aware.links = headroom_win::talks();
        let idle = headroom_win::idle_seconds() as f64;
        aware.look(now, clock(), &seen, idle, false);
        cost += begun.elapsed().as_secs_f64() * 1000.0;
        apps = seen.into_iter().map(|s| s.app).collect();
        std::thread::sleep(Duration::from_secs(4));
    }
    for app in &apps {
        let owners: Vec<&String> = aware.works_for(app).collect();
        if !owners.is_empty() {
            println!("{app} works for {owners:?}");
        }
    }
    let now = f64::from(seconds / 4 - 1) * 4.0;
    println!("needed now: {:?}", aware.wanted(now, clock(), 0.0, true));
    println!(
        "{} links, {:.1} ms for each look",
        aware.links.len(),
        cost / f64::from(seconds / 4)
    );
}
