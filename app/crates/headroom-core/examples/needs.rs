//! Replays real switches between apps and looks how well `Next::needs` knew to which app somebody came back.
//! Run: cargo run --release --example needs <app-switches.csv>. Names are read but never printed.

use headroom_core::next::{HARDLY, Next, PASSING};
use std::collections::BTreeMap;

fn main() {
    let file = std::env::args().nth(1).expect("the file with the switches");
    let text = std::fs::read_to_string(file).expect("can be read");
    let rows: Vec<(u64, &str)> = { text.lines().skip(1) }
        .filter_map(|l| l.split_once(','))
        .filter_map(|(at, app)| Some((at.parse().ok()?, app)))
        .filter(|(_, app)| !PASSING.contains(app))
        .collect();
    let (first, end) = (rows[0].0, rows[rows.len() - 1].0);
    for (from, to) in [(0.0, 0.1), (0.1, 0.3), (0.3, 1.0)] {
        let at = |share: f64| first + ((end - first) as f64 * share) as u64;
        let (mut next, mut i, mut now) = (Next::default(), 0, first);
        let mut left: BTreeMap<&str, u64> = BTreeMap::new();
        // Of each rule: apps it would have taken memory from, and those that were needed within ten minutes.
        let (mut rested, mut hardly) = ((0, 0), (0, 0));
        let mut said: Vec<(f64, bool)> = Vec::new();
        while now < at(to) && now + 600 < end {
            while i < rows.len() && rows[i].0 <= now {
                let (when, app) = rows[i];
                next.front(app, when, (when / 3600 % 24) as u8);
                if i > 0 {
                    left.insert(rows[i - 1].1, when);
                }
                i += 1;
            }
            let there =
                i > 0 && i < rows.len() && now - rows[i - 1].0 < 600 && rows[i].0 - now < 600;
            if there && now >= at(from) {
                let needs = next.needs(now);
                for (app, since) in left.iter().filter(|(app, _)| **app != rows[i - 1].1) {
                    let away = now - since;
                    if !(60..43_200).contains(&away) {
                        continue;
                    }
                    let back = { rows[i..].iter() }
                        .take_while(|(when, _)| *when <= now + 600)
                        .any(|(_, name)| name == app);
                    let need = needs.get(*app).copied().unwrap_or(0.0);
                    said.push((need, back));
                    for (rule, holds) in [(&mut rested, away >= 300), (&mut hardly, need < HARDLY)]
                    {
                        if holds {
                            rule.0 += 1;
                            rule.1 += u32::from(back);
                        }
                    }
                }
            }
            now += 120;
        }
        let pairs = |want: bool| said.iter().filter(move |s| s.1 == want).map(|s| s.0);
        let wins: f64 = { pairs(true) }
            .map(|yes| {
                pairs(false)
                    .map(|no| {
                        if yes > no {
                            1.0
                        } else if yes == no {
                            0.5
                        } else {
                            0.0
                        }
                    })
                    .sum::<f64>()
            })
            .sum();
        let order = wins / (pairs(true).count() * pairs(false).count()).max(1) as f64;
        let share = |(all, wrong): (u32, u32)| 100.0 * f64::from(wrong) / f64::from(all.max(1));
        println!(
            "{from:.1} to {to:.1}: {} cases, order {order:.3}; rested 5 minutes: {:.1}% of {} needed soon; hardly needed: {:.1}% of {}; weights {:.2?}",
            said.len(),
            share(rested),
            rested.0,
            share(hardly),
            hardly.0,
            next.weights()
        );
    }
}
