//! Pure logic. Nothing here may touch Windows.

pub mod account;
pub mod again;
pub mod air;
pub mod ask;
pub mod asked;
pub mod auto;
pub mod aware;
pub mod band;
pub mod battery;
pub mod before;
pub mod begin;
pub mod blame;
pub mod boxes;
pub mod budget;
pub mod cases;
pub mod changed;
pub mod changes;
pub mod checkup;
pub mod class;
pub mod clean;
pub mod colour;
pub mod commands;
pub mod copies;
pub mod deep;
pub mod develop;
pub mod diagnose;
pub mod done;
pub mod emergency;
pub mod energy;
pub mod explore;
pub mod extras;
pub mod find;
pub mod fit;
pub mod foresee;
pub mod freeze;
pub mod grown;
pub mod growth;
pub mod guard;
pub mod hidden;
pub mod history;
pub mod hold;
pub mod hours;
pub mod installer;
pub mod internet;
pub mod just;
pub mod kind;
pub mod leave;
pub mod letter;
pub mod live;
pub mod mine;
pub mod missing;
pub mod model;
pub mod moment;
pub mod named;
pub mod next;
pub mod notices;
pub mod numbers;
pub mod omens;
pub mod online;
pub mod options;
pub mod order;
pub mod pace;
pub mod parts;
pub mod past;
pub mod pile;
pub mod play;
pub mod plugs;
pub mod programs;
pub mod promise;
pub mod readings;
pub mod receipt;
pub mod records;
pub mod reply;
pub mod report;
pub mod results;
pub mod risk;
pub mod routine;
pub mod safety;
pub mod saving;
pub mod services;
pub mod signin;
pub mod small;
pub mod smooth;
pub mod startup;
pub mod store;
pub mod story;
pub mod suggest;
pub mod terms;
pub mod today;
pub mod topics;
pub mod trial;
pub mod watch;
pub mod whole;
pub mod words;

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

impl Memory {
    pub fn share(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.used as f64 / self.total as f64
    }
}

/// One process at one moment. `cpu_time` is total processor time since it started, in 100 ns ticks.
#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub memory: u64,
    pub cpu_time: u64,
}

/// All processes that share a name, which is what people think of as one app.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    pub processes: usize,
    pub memory: u64,
    /// Share of all processors since the earlier reading, 0 to 1.
    pub cpu: f64,
}

pub fn duration_text(seconds: u64) -> String {
    match (
        seconds / 86_400,
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
    ) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (1, h, _) => format!("1 day {h} h"),
        (d, h, _) => format!("{d} days {h} h"),
    }
}

/// "Chrome.exe" and "chrome" are the same app.
pub fn plain_name(file: &str) -> String {
    let name = file.to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_string()
}

/// Groups processes by name, largest memory first. `elapsed` is in the same ticks as `cpu_time`.
pub fn apps(earlier: &[Process], now: &[Process], elapsed: u64, processors: u32) -> Vec<App> {
    let before: HashMap<(u32, &str), u64> = earlier
        .iter()
        .map(|p| ((p.pid, p.name.as_str()), p.cpu_time))
        .collect();
    let capacity = elapsed as f64 * f64::from(processors.max(1));
    let mut grouped: HashMap<String, App> = HashMap::new();
    for process in now {
        let app = grouped
            .entry(process.name.to_lowercase())
            .or_insert_with(|| App {
                name: process.name.trim_end_matches(".exe").to_string(),
                processes: 0,
                memory: 0,
                cpu: 0.0,
            });
        app.processes += 1;
        app.memory += process.memory;
        // A process with no earlier reading counts as no work, not as its whole life at once.
        let used = before
            .get(&(process.pid, process.name.as_str()))
            .map_or(0, |old| process.cpu_time.saturating_sub(*old));
        if capacity > 0.0 {
            app.cpu += used as f64 / capacity;
        }
    }
    let mut list: Vec<App> = grouped.into_values().collect();
    list.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    list
}

/// Processor ticks since the laptop started, summed over all processors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Share of all processors in use between two readings, or None if no time passed.
pub fn busy(earlier: CpuTimes, now: CpuTimes) -> Option<f64> {
    let total = now.total.checked_sub(earlier.total).filter(|t| *t > 0)?;
    let idle = now.idle.saturating_sub(earlier.idle).min(total);
    Some((total - idle) as f64 / total as f64)
}

/// Case-insensitive search by the name of the file or the one that is shown. Blank text finds everything.
pub fn matching<'a>(apps: &'a [App], text: &str) -> Vec<&'a App> {
    let text = text.trim().to_lowercase();
    apps.iter()
        .filter(|a| {
            a.name.to_lowercase().contains(&text)
                || diagnose::plain(&a.name).to_lowercase().contains(&text)
        })
        .collect()
}

/// For single files, which are often small.
/// 1234567 as 1,234,567.
pub fn count_text(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

pub fn small_size_text(bytes: u64) -> String {
    if bytes < 1 << 20 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        size_text(bytes)
    }
}

pub fn size_text(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let mib = bytes as f64 / MIB;
    if mib < 999.5 {
        format!("{mib:.0} MB")
    } else if mib < 100.0 * 1024.0 {
        format!("{:.1} GB", mib / 1024.0)
    } else {
        format!("{:.0} GB", mib / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, name: &str, memory: u64, cpu_time: u64) -> Process {
        Process {
            pid,
            name: name.into(),
            memory,
            cpu_time,
        }
    }

    #[test]
    fn processes_with_one_name_are_one_app() {
        let earlier = [process(1, "web.exe", 10, 100), process(2, "web.exe", 10, 0)];
        let now = [
            process(1, "web.exe", 30, 150),
            process(2, "Web.exe", 20, 0),
            process(3, "new.exe", 40, 9_999),
        ];
        let list = apps(&earlier, &now, 100, 2);
        assert_eq!((list[0].name.as_str(), list[0].memory), ("web", 50));
        assert_eq!(list[0].processes, 2);
        assert!((list[0].cpu - 0.25).abs() < 1e-9);
        // Just started: no earlier reading, so no processor share yet.
        assert_eq!(list[1].cpu, 0.0);
    }

    #[test]
    fn processor_share_ignores_time_going_backwards() {
        let at = |idle, total| CpuTimes { idle, total };
        assert_eq!(busy(at(50, 100), at(125, 200)), Some(0.25));
        assert_eq!(busy(at(50, 100), at(50, 100)), None);
        assert_eq!(busy(at(50, 100), at(0, 10)), None);
    }

    #[test]
    fn search_ignores_case_and_spaces() {
        let list = apps(
            &[],
            &[process(1, "Chrome.exe", 2, 0), process(2, "word.exe", 1, 0)],
            0,
            1,
        );
        assert_eq!(matching(&list, " CHR ").len(), 1);
        assert_eq!(matching(&list, "  ").len(), 2);
        assert!(matching(&list, "zzz").is_empty());
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(size_text(5 << 20), "5 MB");
        let texts = [0, 999, 1000, 1_234_567].map(count_text);
        assert_eq!(texts, ["0", "999", "1,000", "1,234,567"]);
        assert_eq!(size_text(1000 << 20), "1.0 GB");
        assert_eq!(size_text(238 << 30), "238 GB");
    }

    #[test]
    fn empty_memory_reading_does_not_divide_by_zero() {
        assert_eq!(Memory { used: 0, total: 0 }.share(), 0.0);
    }
}
