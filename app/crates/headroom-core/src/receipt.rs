//! What all memory is used for, as a receipt: names, sizes, and together they are exactly all of it.

use crate::{App, Memory, plain_name};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    App,
    /// All other apps together, and how many.
    Others(usize),
    Windows,
    Squeezed,
    /// Used by several apps at once, or Windows does not say by whom.
    Shared,
    Ready,
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    /// Only for `App`.
    pub name: String,
    pub bytes: u64,
}

/// Parts of Windows that show up among the processes but are no apps.
const WINDOWS: [&str; 3] = ["system", "registry", "secure system"];
const SQUEEZED: &str = "memory compression";

/// What Windows said about the rest. `None` where it did not answer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rest {
    pub kernel: Option<u64>,
    pub empty: Option<u64>,
}

pub fn receipt(memory: &Memory, apps: &[App], rest: Rest, named: usize) -> Vec<Line> {
    let sum = |wanted: &dyn Fn(&str) -> bool| -> u64 {
        apps.iter()
            .filter(|a| wanted(&plain_name(&a.name)))
            .map(|a| a.memory)
            .sum()
    };
    let is_app = |app: &&App| {
        let name = plain_name(&app.name);
        name != SQUEEZED && !WINDOWS.contains(&name.as_str())
    };
    // The readings are taken a moment apart, so a part may never be larger than what is left.
    let mut left = memory.used.min(memory.total);
    let mut take = |bytes: u64| {
        let bytes = bytes.min(left);
        left -= bytes;
        bytes
    };
    let mut lines = Vec::new();
    let mut add = |kind, name: &str, bytes| {
        if bytes > 0 {
            lines.push(Line {
                kind,
                name: name.into(),
                bytes,
            });
        }
    };
    let own: Vec<&App> = apps.iter().filter(is_app).collect();
    for app in own.iter().take(named) {
        add(Kind::App, &app.name, take(app.memory));
    }
    let others = &own[named.min(own.len())..];
    add(
        Kind::Others(others.len()),
        "",
        take(others.iter().map(|a| a.memory).sum()),
    );
    add(
        Kind::Windows,
        "",
        take(rest.kernel.unwrap_or(0) + sum(&|n| WINDOWS.contains(&n))),
    );
    add(Kind::Squeezed, "", take(sum(&|n| n == SQUEEZED)));
    add(Kind::Shared, "", take(u64::MAX));
    let free = memory.total.saturating_sub(memory.used);
    let empty = rest.empty.unwrap_or(0).min(free);
    add(Kind::Ready, "", free - empty);
    add(Kind::Empty, "", empty);
    lines
}

/// With less than this left it gets tight. A fifth of 32 GB is plenty, a fifth of 8 GB is not.
pub fn tight(total: u64) -> u64 {
    (total / 5).min(2 << 30)
}

/// Is there enough room? Judged by what is left, and by whether apps already wait for the drive because of it.
/// `fetched` is pages a second read back from the drive. Opening a file does that too, so alone it says nothing.
pub fn room(memory: &Memory, fetched: Option<f64>) -> Room {
    let left = memory.total.saturating_sub(memory.used);
    // A tenth of 32 GB is plenty, a tenth of 4 GB is not.
    let short = left < (memory.total / 10).min(1 << 30);
    let tight = left < tight(memory.total);
    let waits = fetched.is_some_and(|f| f >= 1000.0);
    if short || (tight && waits) {
        Room::Short
    } else if tight {
        Room::Tight
    } else {
        Room::Enough
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room {
    Enough,
    Tight,
    Short,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn app(name: &str, memory: u64) -> App {
        App {
            name: name.into(),
            processes: 1,
            memory,
            cpu: 0.0,
        }
    }

    #[test]
    fn a_receipt_always_adds_up() {
        let memory = Memory {
            used: 5 * GB,
            total: 8 * GB,
        };
        let apps = [
            app("browser", 2 * GB),
            app("Memory Compression", GB / 2),
            app("notes", GB / 4),
            app("music", GB / 8),
            app("Registry", GB / 16),
        ];
        let rest = Rest {
            kernel: Some(GB / 2),
            empty: Some(GB),
        };
        let lines = receipt(&memory, &apps, rest, 1);
        let kinds: Vec<Kind> = lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::App,
                Kind::Others(2),
                Kind::Windows,
                Kind::Squeezed,
                Kind::Shared,
                Kind::Ready,
                Kind::Empty
            ]
        );
        assert_eq!(lines.iter().map(|l| l.bytes).sum::<u64>(), 8 * GB);
        // Readings that contradict each other must not break the sum.
        for (used, kernel, empty) in [(GB, 9 * GB, 9 * GB), (8 * GB, 0, GB), (0, GB, 0)] {
            let memory = Memory {
                used,
                total: 8 * GB,
            };
            let rest = Rest {
                kernel: Some(kernel),
                empty: Some(empty),
            };
            let sum: u64 = receipt(&memory, &apps, rest, 3)
                .iter()
                .map(|l| l.bytes)
                .sum();
            assert_eq!(sum, 8 * GB, "{used} {kernel} {empty}");
        }
    }

    #[test]
    fn room_is_judged_by_what_is_left_not_by_percent() {
        let of = |total: u64, left: u64| Memory {
            used: total - left,
            total,
        };
        assert_eq!(room(&of(8 * GB, 3 * GB), Some(9000.0)), Room::Enough);
        assert_eq!(room(&of(8 * GB, GB), None), Room::Tight);
        assert_eq!(room(&of(8 * GB, GB), Some(4000.0)), Room::Short);
        assert_eq!(room(&of(8 * GB, GB / 2), None), Room::Short);
        assert_eq!(room(&of(32 * GB, 3 * GB), None), Room::Enough, "91% full");
    }
}
