//! The small window for the moment in which nothing else opens any more. It names one app and offers to make it wait or
//! to close it. Here is only the thinking: whom to name, in what order, and in which words.

use crate::{aware::Seen, blame::of_windows, diagnose::plain, guard, size_text};
use std::collections::HashMap;

/// Less free than this share of the memory, and memory is the trouble.
const FULL: f64 = 0.15;
/// Busier than this, and the processor is.
const BUSY: f64 = 0.8;
/// Smaller ones are not worth a click.
const LEAST_MEMORY: u64 = 150 << 20;
const LEAST_WORK: f64 = 0.05;
/// Nobody presses "Another app" more often.
const MOST: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct One {
    /// In small letters and without ".exe".
    pub app: String,
    pub memory: u64,
    /// With what was squeezed or put on the drive. When memory is full, the app that filled it often holds little of it.
    pub wants: u64,
    /// Share of the whole processor, 0 to 1.
    pub work: f64,
}

/// The state of the laptop at the moment the keys were pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub size: u64,
    pub free: u64,
    /// `None` until it was measured for a moment.
    pub busy: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Memory,
    Processor,
    Nothing,
}

impl State {
    pub fn trouble(&self) -> Trouble {
        if self.size > 0 && (self.free as f64) < self.size as f64 * FULL {
            Trouble::Memory
        } else if self.busy.is_some_and(|b| b > BUSY) {
            Trouble::Processor
        } else {
            Trouble::Nothing
        }
    }

    /// "Memory is 96% full, 310 MB are free. The processor is 40% busy."
    pub fn text(&self) -> String {
        let full = 1.0 - self.free as f64 / self.size.max(1) as f64;
        let mut text = format!(
            "Memory is {:.0}% full, {} are free.",
            full * 100.0,
            size_text(self.free)
        );
        if let Some(busy) = self.busy {
            text += &format!(" The processor is {:.0}% busy.", busy * 100.0);
        }
        text
    }
}

/// All parts of an app together. A browser that works inside of an app counts for that app. `before` is the processor
/// time of each program at an earlier look, `ticks` what the whole processor could have done since then.
pub fn together(seen: &[Seen], before: &HashMap<u32, u64>, ticks: u64) -> Vec<One> {
    let by: HashMap<u32, &Seen> = seen.iter().map(|p| (p.pid, p)).collect();
    let mut all: HashMap<String, One> = HashMap::new();
    for part in seen {
        let app = crate::aware::host(&by, part).unwrap_or_else(|| part.app.clone());
        let one = all.entry(app.clone()).or_insert_with(|| One {
            app,
            ..One::default()
        });
        one.memory += part.memory;
        one.wants += part.promised.max(part.memory);
        if let Some(then) = before.get(&part.pid).filter(|_| ticks > 0) {
            one.work += part.cpu_time.saturating_sub(*then) as f64 / ticks as f64;
        }
    }
    let mut all: Vec<One> = all.into_values().collect();
    for one in &mut all {
        one.work = one.work.min(1.0);
    }
    all
}

/// Whom to name, the largest first. Parts of Windows are left out: nobody can close them. So are helpers for people who
/// cannot see or type otherwise.
pub fn in_order(all: Vec<One>, trouble: Trouble) -> Vec<One> {
    let by_work = trouble == Trouble::Processor;
    let full = trouble == Trouble::Memory;
    let size = |one: &One| if full { one.wants } else { one.memory };
    let mut all: Vec<One> = { all.into_iter() }
        .filter(|one| !of_windows(&one.app) && !guard::helps(&one.app))
        .filter(|one| {
            if by_work {
                one.work >= LEAST_WORK
            } else {
                size(one) >= LEAST_MEMORY
            }
        })
        .collect();
    // The name decides between equals, so the order never jumps.
    all.sort_by(|a, b| {
        let most = if by_work {
            b.work.total_cmp(&a.work)
        } else {
            size(b).cmp(&size(a))
        };
        most.then_with(|| a.app.cmp(&b.app))
    });
    all.truncate(MOST);
    all
}

/// What is wrong with the app that the person looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dead {
    /// It has not answered Windows for five seconds.
    Silent,
    /// It answers, but there is nothing in its window.
    Empty,
}

impl Dead {
    pub fn headline(self, app: &str) -> String {
        match self {
            Dead::Silent => format!("{} does not answer", plain(app)),
            Dead::Empty => format!("{} shows an empty window", plain(app)),
        }
    }
}

/// Shares of one colour from which a window counts as empty. A white page with one line of text is below it.
const ALIKE: f64 = 0.998;

/// Whether these points of a window, read line by line, are all but one colour. Small differences do not count,
/// because a window can have a soft shade. Too few points say nothing.
pub fn one_colour(points: &[u32]) -> bool {
    if points.len() < 1000 {
        return false;
    }
    // Four bits of each colour are enough to tell apart what a person can.
    let rough = |p: &u32| p & 0x00F0_F0F0;
    let mut all: HashMap<u32, usize> = HashMap::new();
    for point in points {
        *all.entry(rough(point)).or_default() += 1;
    }
    let most = all.values().max().copied().unwrap_or(0);
    most as f64 >= points.len() as f64 * ALIKE
}

/// The large line of the window.
pub fn headline(one: Option<&One>, trouble: Trouble) -> String {
    let Some(one) = one else {
        return match trouble {
            Trouble::Nothing => "Nothing fills this laptop right now".into(),
            _ => "No single app is the reason".into(),
        };
    };
    let name = plain(&one.app);
    match trouble {
        Trouble::Memory => format!("{name} wants {} of your memory", size_text(one.wants)),
        Trouble::Processor => format!("{name} uses {:.0}% of the processor", one.work * 100.0),
        Trouble::Nothing => format!("The largest app is {name} with {}", size_text(one.memory)),
    }
}

/// What came of asking an app to close, by what was free before and after.
pub fn closed_text(app: &str, before: u64, after: u64) -> String {
    let more = after.saturating_sub(before);
    let name = plain(app);
    if more < 50 << 20 {
        format!("{name} is closed.")
    } else {
        format!(
            "{name} is closed. {} more memory is free now.",
            size_text(more)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn one(app: &str, memory: u64, work: f64) -> One {
        One {
            app: app.into(),
            memory,
            wants: memory,
            work,
        }
    }

    fn state(free: u64, busy: Option<f64>) -> State {
        State {
            size: 8 * GB,
            free,
            busy,
        }
    }

    #[test]
    fn full_memory_counts_before_a_busy_processor() {
        assert_eq!(state(GB / 2, Some(1.0)).trouble(), Trouble::Memory);
        assert_eq!(state(3 * GB, Some(0.95)).trouble(), Trouble::Processor);
        assert_eq!(state(3 * GB, Some(0.3)).trouble(), Trouble::Nothing);
        assert_eq!(state(3 * GB, None).trouble(), Trouble::Nothing);
        assert_eq!(
            State::default().trouble(),
            Trouble::Nothing,
            "Windows gave no answer"
        );
        let text = state(GB / 2, Some(0.4)).text();
        assert_eq!(
            text,
            "Memory is 94% full, 512 MB are free. The processor is 40% busy."
        );
    }

    #[test]
    fn the_right_one_is_named_and_windows_never() {
        let all = vec![
            one("memory compression", 3 * GB, 0.0),
            one("explorer", GB, 0.9),
            one("nvda", GB, 0.5),
            one("browser", 2 * GB, 0.1),
            one("game", GB, 0.7),
            one("small", 20 << 20, 0.0),
        ];
        let names = |trouble| -> Vec<String> {
            let list = in_order(all.clone(), trouble);
            list.into_iter().map(|o| o.app).collect()
        };
        assert_eq!(names(Trouble::Memory), ["browser", "game"]);
        assert_eq!(names(Trouble::Processor), ["game", "browser"]);
        let first = in_order(all.clone(), Trouble::Memory);
        assert_eq!(
            headline(first.first(), Trouble::Memory),
            "Browser wants 2.0 GB of your memory"
        );
        assert_eq!(
            headline(Some(&one("game", GB, 0.7)), Trouble::Processor),
            "Game uses 70% of the processor"
        );
        assert!(headline(None, Trouble::Memory).starts_with("No single app"));
    }

    #[test]
    fn an_app_that_was_squeezed_is_still_named() {
        // Seen on a real laptop: a compiler wanted 5 GB, and 50 MB of it were left in memory.
        let part = |pid, app: &str, memory, promised| Seen {
            pid,
            app: app.into(),
            memory,
            promised,
            ..Seen::default()
        };
        let seen = [
            part(1, "compiler", 50 << 20, 5 * GB),
            part(2, "browser", 400 << 20, GB),
            part(3, "browser", 300 << 20, GB),
        ];
        let first = |trouble| {
            let list = in_order(together(&seen, &HashMap::new(), 0), trouble);
            headline(list.first(), trouble)
        };
        assert_eq!(
            first(Trouble::Memory),
            "Compiler wants 5.0 GB of your memory"
        );
        let calm = first(Trouble::Nothing);
        assert!(calm.starts_with("The largest app is Browser"), "{calm}");
    }

    #[test]
    fn a_browser_inside_an_app_counts_for_the_app() {
        let part = |pid, parent, app: &str, memory, cpu_time| Seen {
            pid,
            parent,
            started: u64::from(pid),
            app: app.into(),
            memory,
            cpu_time,
            ..Seen::default()
        };
        let seen = [
            part(5, 1, "chat", GB / 8, 100),
            part(6, 5, "msedgewebview2", GB / 2, 600),
            part(7, 6, "msedgewebview2", GB / 2, 0),
            part(8, 1, "notes", GB / 4, 50),
        ];
        let before = HashMap::from([(5, 0), (6, 100), (8, 50)]);
        let all = together(&seen, &before, 1000);
        assert_eq!(all.len(), 2);
        let chat = all.iter().find(|o| o.app == "chat").expect("named");
        assert_eq!(chat.memory, GB + GB / 8);
        assert!((chat.work - 0.6).abs() < 1e-9, "{}", chat.work);
    }

    #[test]
    fn an_empty_window_is_told_from_a_page_with_a_little_text() {
        let mut page = vec![0x00FF_FFFF; 40_000];
        assert!(one_colour(&page));
        // The pointer, or a line at the edge.
        page[..40].fill(0);
        assert!(one_colour(&page));
        page[..200].fill(0);
        assert!(!one_colour(&page), "that is text");
        assert!(!one_colour(&page[..500]), "too small to say");
        assert!(
            one_colour(&vec![0x001E_1E1E; 40_000]),
            "dark is no exception"
        );
        assert_eq!(Dead::Silent.headline("chat"), "Chat does not answer");
    }

    #[test]
    fn it_only_says_what_really_came_free() {
        assert_eq!(closed_text("notes", GB, GB), "Notes is closed.");
        assert_eq!(
            closed_text("notes", GB, 3 * GB),
            "Notes is closed. 2.0 GB more memory is free now."
        );
    }
}
