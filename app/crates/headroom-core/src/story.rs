//! What the watchdog remembers: every event, and what is usual on this laptop.

use crate::smooth::Cause;

/// What happened. Kept as words, so the file on the drive stays readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A person could feel it.
    Stutter,
    /// Help was given and measured to work.
    Eased,
    /// Something was done whose effect cannot be timed, such as making room in memory.
    Acted,
    /// Help was given, made no difference, and was taken back.
    Undone,
    /// The model expected nothing from it, so nothing was touched.
    Left,
    /// Something slow was found. The person has to decide.
    Found,
}

impl What {
    pub const ALL: [What; 6] = [
        What::Stutter,
        What::Eased,
        What::Acted,
        What::Undone,
        What::Left,
        What::Found,
    ];

    pub fn word(self) -> &'static str {
        match self {
            What::Stutter => "stutter",
            What::Eased => "eased",
            What::Acted => "acted",
            What::Undone => "undone",
            What::Left => "left",
            What::Found => "found",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Seconds since 1970.
    pub at: u64,
    pub what: What,
    /// `None` when the laptop had room, or when it is not about pressure.
    pub cause: Option<Cause>,
    /// Names of apps, with commas.
    pub apps: String,
    /// Milliseconds of the same small task before and after.
    pub times: Option<(f64, f64)>,
    /// How many times faster the model expected it to get, and how sure it was, 0 to 1.
    pub expected: Option<(f64, f64)>,
    pub text: String,
}

/// Written half a minute after a step that came in time. It is about that step and not one of its own.
pub const IN_TIME: &str =
    "It acted before anything was felt, and nothing was felt in the half minute after.";

impl Event {
    /// Headroom did something that stayed.
    pub fn helped(&self) -> bool {
        matches!(self.what, What::Acted | What::Eased) && self.text != IN_TIME
    }
}

/// What Headroom did since then, in one sentence. Empty when that was nothing. Counts only what stands in the record.
pub fn day_line(events: &[Event], since: u64) -> String {
    let (mut eased, mut room, mut early, mut other) = (0, 0, 0, 0);
    for event in events.iter().filter(|e| e.at >= since && e.helped()) {
        match (event.what, event.cause) {
            (What::Eased, _) => eased += 1,
            (_, Some(Cause::Memory)) => room += 1,
            (_, Some(_)) => other += 1,
            (_, None) if event.text.starts_with("Opened ") => early += 1,
            // Closing again what was opened early is nothing to be proud of.
            (_, None) => {}
        }
    }
    let times = |n: usize| match n {
        1 => "once".to_string(),
        2 => "twice".to_string(),
        n => format!("{n} times"),
    };
    let mut parts = Vec::new();
    if eased > 0 {
        parts.push(format!("measurably made it quicker {}", times(eased)));
    }
    if room > 0 {
        parts.push(format!("made room in memory {}", times(room)));
    }
    if other > 0 {
        parts.push(format!("let busy apps wait {}", times(other)));
    }
    if early > 0 {
        let apps = if early == 1 { "app" } else { "apps" };
        parts.push(format!("opened {early} {apps} before you did"));
    }
    match parts.pop() {
        None => String::new(),
        Some(last) if parts.is_empty() => format!("Today Headroom {last}."),
        Some(last) => format!("Today Headroom {} and {last}.", parts.join(", ")),
    }
}

/// Kinds of readings for which the usual range is learned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reading {
    /// Share of memory in use.
    Memory,
    /// Share of the processor in use.
    Processor,
    /// Time of a small task while nothing is wrong, in milliseconds.
    Task,
    /// Time of a small read from the drive while nothing is wrong, in milliseconds.
    Drive,
}

impl Reading {
    pub const ALL: [Reading; 4] = [
        Reading::Memory,
        Reading::Processor,
        Reading::Task,
        Reading::Drive,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Reading::Memory => "memory",
            Reading::Processor => "processor",
            Reading::Task => "task",
            Reading::Drive => "drive",
        }
    }

    /// Fewer readings than this say nothing about what is usual. The times are taken only now and then.
    fn enough(self) -> f64 {
        match self {
            Reading::Memory | Reading::Processor => 120.0,
            Reading::Task | Reading::Drive => 8.0,
        }
    }

    /// Shares get steps of the same size, times get steps that grow.
    fn step(self, value: f64) -> usize {
        let place = match self {
            Reading::Memory | Reading::Processor => value * STEPS as f64,
            Reading::Task => (value.max(1.0)).log2() * 4.0,
            Reading::Drive => ((value / 0.02).max(1.0)).log2() * 3.0,
        };
        (place.max(0.0) as usize).min(STEPS - 1)
    }

    fn middle(self, step: usize) -> f64 {
        let place = step as f64 + 0.5;
        match self {
            Reading::Memory | Reading::Processor => place / STEPS as f64,
            Reading::Task => (place / 4.0).exp2(),
            Reading::Drive => 0.02 * (place / 3.0).exp2(),
        }
    }
}

pub const STEPS: usize = 40;

/// Older readings slowly count less, because habits change. About two weeks of use.
const MOST: f64 = 20_000.0;

/// How often each height was seen. Small and always the same size, however long it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Usual {
    pub counts: [f64; STEPS],
}

impl Default for Usual {
    fn default() -> Self {
        Usual {
            counts: [0.0; STEPS],
        }
    }
}

impl Usual {
    pub fn add(&mut self, reading: Reading, value: f64) {
        if !value.is_finite() {
            return;
        }
        self.counts[reading.step(value)] += 1.0;
        if self.seen() > MOST {
            self.counts.iter_mut().for_each(|c| *c /= 2.0);
        }
    }

    pub fn seen(&self) -> f64 {
        self.counts.iter().sum()
    }

    /// The value that this share of readings stays under. `None` until enough was seen.
    pub fn under(&self, reading: Reading, share: f64) -> Option<f64> {
        let all = self.seen();
        if all < reading.enough() {
            return None;
        }
        let mut sum = 0.0;
        let step = self.counts.iter().position(|c| {
            sum += c;
            sum >= all * share
        });
        Some(reading.middle(step.unwrap_or(STEPS - 1)))
    }

    /// Higher than nearly always.
    pub fn unusual(&self, reading: Reading, value: f64) -> bool {
        self.under(reading, 0.98).is_some_and(|most| value > most)
            && reading.step(value) > 0
            && value.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_is_told_in_one_sentence() {
        let event = |at, what, cause, text: &str| Event {
            at,
            what,
            cause,
            apps: String::new(),
            times: None,
            expected: None,
            text: text.into(),
        };
        let memory = Some(Cause::Memory);
        let all = [
            event(5, What::Eased, Some(Cause::Processor), "yesterday"),
            event(10, What::Eased, Some(Cause::Processor), "a"),
            event(11, What::Acted, memory, "b"),
            event(12, What::Acted, memory, "c"),
            event(13, What::Acted, memory, IN_TIME),
            event(14, What::Acted, None, "Opened Mail before you need it."),
            event(15, What::Acted, None, "Closed Mail again."),
            event(16, What::Undone, memory, "d"),
        ];
        assert_eq!(
            day_line(&all, 10),
            "Today Headroom measurably made it quicker once, made room in memory twice and opened 1 app before you did."
        );
        assert_eq!(
            day_line(&all[2..4], 10),
            "Today Headroom made room in memory twice."
        );
        assert_eq!(day_line(&all, 15), "", "a quiet day needs no line");
    }

    #[test]
    fn usual_is_learned_and_only_said_when_enough_was_seen() {
        let mut usual = Usual::default();
        for i in 0..100 {
            usual.add(Reading::Memory, 0.5 + f64::from(i % 10) / 100.0);
        }
        assert_eq!(usual.under(Reading::Memory, 0.5), None, "too early");
        for i in 0..900 {
            usual.add(Reading::Memory, 0.5 + f64::from(i % 10) / 100.0);
        }
        let middle = usual.under(Reading::Memory, 0.5).expect("enough");
        assert!((0.5..0.6).contains(&middle), "{middle}");
        assert!(usual.unusual(Reading::Memory, 0.9));
        assert!(!usual.unusual(Reading::Memory, 0.55));
        usual.add(Reading::Memory, f64::NAN);
        assert_eq!(usual.seen(), 1000.0);
    }

    #[test]
    fn times_keep_their_size() {
        for (reading, value) in [
            (Reading::Task, 140.0),
            (Reading::Drive, 0.1),
            (Reading::Drive, 14.0),
        ] {
            let mut usual = Usual::default();
            (0..200).for_each(|_| usual.add(reading, value));
            let typical = usual.under(reading, 0.5).expect("enough");
            assert!(
                (0.8..1.25).contains(&(typical / value)),
                "{typical} for {value}"
            );
        }
        let mut usual = Usual::default();
        (0..50_000).for_each(|_| usual.add(Reading::Task, 9.0));
        assert!(usual.seen() <= MOST);
    }
}
