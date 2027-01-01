//! An hour of Headroom's own thinking on an invented laptop with 220 programs, for finding slow places.
//! cargo run --release -p headroom-core --example busy
//! With a profiler: fast-anything scan --cwd app -- cargo run --release --quiet -p headroom-core --example busy

use headroom_core::{
    self as core, Process, ask,
    auto::Load,
    aware::{Aware, Seen},
    energy::{Energy, Now},
    history::{History, Series},
    past::{self, Minute, Part, Recorder},
    today::Ledger,
};

const PROGRAMS: u32 = 220;
/// Two seconds between two looks.
const LOOKS: u32 = 1800;

/// The same numbers every time, so two runs do the same work.
fn mixed(seed: u32) -> u32 {
    let x = seed.wrapping_mul(0x9E37_79B9);
    (x ^ (x >> 15)).wrapping_mul(0x85EB_CA6B) >> 8
}

fn seen(look: u32) -> Vec<Seen> {
    (0..PROGRAMS)
        .map(|n| {
            let speed = u64::from(mixed(n) % 90_000);
            Seen {
                pid: 100 + n * 4,
                parent: if n % 3 == 0 { 100 } else { 100 + (n / 3) * 4 },
                started: 1_000 + u64::from(n),
                app: format!("sample{}", n / 3),
                cpu_time: speed * u64::from(look),
                bytes: speed * 40 * u64::from(look),
                written: speed * 10 * u64::from(look),
                memory: u64::from(mixed(n + look / 60) % 400_000_000),
                promised: 0,
                handles: 200 + mixed(n) % 900,
            }
        })
        .collect()
}

fn main() {
    let clock = 1_800_000_000;
    let (mut aware, mut energy, mut ledger) =
        (Aware::default(), Energy::default(), Ledger::default());
    let (mut recorder, mut history) = (Recorder::default(), History::default());
    let mut before: Vec<Process> = Vec::new();
    let mut sum = 0;
    for look in 0..LOOKS {
        let now = f64::from(look) * 2.0;
        let all = seen(look);
        let front = format!("sample{}", look / 300 % 9);
        aware.front(&front, now, clock + u64::from(look) * 2);
        aware.look(now, clock + u64::from(look) * 2, &all, 1.0, false);
        let power = Now {
            chip: Some(9.0),
            drain: Some(14.0),
            ..Now::default()
        };
        energy.look(now, &all, power);
        ledger.look(now, &all, Some(&front));
        let list: Vec<Process> = { all.iter() }
            .map(|s| Process {
                pid: s.pid,
                name: format!("{}.exe", s.app),
                memory: s.memory,
                cpu_time: s.cpu_time,
            })
            .collect();
        let apps = core::apps(&before, &list, 20_000_000, 8);
        before = list;
        history.push(now, 2.0, [Some(0.4); Series::ALL.len()]);
        history.push_who(&apps, &[0.3; 8]);
        let loads: Vec<Load> = { apps.iter() }
            .map(|a| Load {
                app: a.name.clone(),
                processor: a.cpu,
                traffic: 1e5,
                memory: a.memory,
                grows: 0.0,
                away: 60.0,
                need: 0.0,
            })
            .collect();
        recorder.look(clock + u64::from(look) * 2, 0.7, &loads);
        sum += apps.len();
    }
    // "Look back" over 30 days.
    let hours = (0..720u64).map(|hour| {
        let minutes = (0..60u64).map(|minute| Minute {
            at: (clock / 3600 - 720 + hour) * 3600 + minute * 60,
            processor: f64::from(mixed((hour * 60 + minute) as u32) % 100) / 100.0,
            memory: 0.6,
            apps: (0..5)
                .map(|n| Part {
                    app: format!("sample{n}"),
                    processor: 0.05,
                    memory: 300_000_000,
                })
                .collect(),
        });
        minutes.collect::<Vec<_>>()
    });
    let text: Vec<(u64, String)> = { hours }.map(|h| (h[0].at, past::write(&h))).collect();
    let (mut cells, mut hard) = (Vec::new(), Vec::new());
    for (hour, text) in &text {
        let minutes = past::read(*hour, text);
        let mut cell = past::Cell::default();
        for minute in &minutes {
            cell.add(minute);
        }
        cells.push(cell);
        hard.extend(past::hardest(&minutes, usize::MAX));
    }
    let hard = past::joined(hard, 8);
    // Questions in plain words.
    let names: Vec<(String, String)> = (0..70)
        .map(|n| (format!("sample{n}"), format!("Sample {n}")))
        .collect();
    let learned = ask::Learned::default();
    let questions = [
        "why is it slow",
        "what uses my memory",
        "why was it slow yesterday at 4",
        "how do i make the text larger",
    ];
    for text in questions.iter().cycle().take(40) {
        sum += ask::understand(text, &names, None, &learned).len();
    }
    println!(
        "{sum} {} {} {}",
        text.iter().map(|(_, t)| t.len()).sum::<usize>(),
        cells.len(),
        hard.len()
    );
}
