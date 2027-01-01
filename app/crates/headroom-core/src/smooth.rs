//! Notices when the laptop starts to stutter, and what holds it up. Only looks at numbers; it changes nothing.

/// What one look saw. `None` means Windows did not say, which never counts as trouble.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Signs {
    /// Share of the processor that is busy.
    pub busy: Option<f64>,
    /// Pieces of work that wait for a processor, for each processor.
    pub queue: Option<f64>,
    /// Pages a second that had to be fetched back from the drive.
    pub fetched: Option<f64>,
    /// Share of memory that is free.
    pub free: Option<f64>,
    /// Bytes of memory in this laptop. A tenth of 32 GB is plenty, a tenth of 4 GB is not.
    pub size: Option<u64>,
    /// Share of the time that the busiest drive was busy, and how many requests waited there. Not how long one
    /// takes: a quick drive with 32 waiting still answers in 1.5 ms, but that is fifteen times as long as usual.
    pub drive: Option<(f64, f64)>,
    /// That drive is the one Windows is on.
    pub main_drive: bool,
    /// Share of its full speed that the processor may use. Heat and power limits lower it.
    pub limit: Option<f64>,
    /// The longest the app in front took to answer, in milliseconds.
    pub answer: Option<f64>,
    /// The longest time between two pictures on the screen, in milliseconds.
    pub gap: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    Memory,
    Drive,
    Heat,
    Processor,
}

impl Cause {
    pub const ALL: [Cause; 4] = [Cause::Memory, Cause::Drive, Cause::Heat, Cause::Processor];

    /// How it is called in the file on the drive.
    pub fn word(self) -> &'static str {
        match self {
            Cause::Memory => "memory",
            Cause::Drive => "drive",
            Cause::Heat => "heat",
            Cause::Processor => "processor",
        }
    }

    /// Fits after "Held up by ".
    pub fn words(self) -> &'static str {
        match self {
            Cause::Memory => "full memory",
            Cause::Drive => "a busy drive",
            Cause::Heat => "heat",
            Cause::Processor => "a busy processor",
        }
    }
}

/// A person feels a pause of about a tenth of a second. A little more than that avoids false alarms.
const SLOW_ANSWER: f64 = 250.0;
const LONG_GAP: f64 = 120.0;
/// Longer than this is sleep or a locked screen, not a stutter. While the display is off nothing is measured.
const NOT_REAL: f64 = 5_000.0;
/// Seconds that trouble must last before it counts without a hitch.
const LASTING: f64 = 3.0;
/// Seconds of quick looks after trouble began.
const HURRY: f64 = 10.0;
/// A jammed processor counts after this many seconds already.
const JAMMED: f64 = 1.0;
/// The same for an overload that froze a window on this laptop before.
const KNOWN: f64 = 1.0;
/// Seconds without this trouble before it is over.
const OVER: f64 = 45.0;
/// Hitches closer together than this are one.
const ONE: f64 = 5.0;
const DAY: f64 = 86_400.0;

impl Signs {
    /// Something a person could see or feel just now.
    pub fn hitch(&self) -> bool {
        let long = |value: Option<f64>, limit| value.is_some_and(|v| v >= limit && v < NOT_REAL);
        long(self.answer, SLOW_ANSWER) || long(self.gap, LONG_GAP)
    }

    /// Everything is busy, and as much work again stands in line. Whatever the person opens now takes two to three times
    /// as long, so there is no time for a test first.
    pub fn jammed(&self) -> bool {
        self.busy.is_some_and(|b| b >= 0.95) && self.queue.is_some_and(|q| q >= 1.0)
    }

    /// Somebody says it is slow right now, and no limit is reached. What comes closest?
    pub fn closest(&self) -> Option<Cause> {
        self.trouble(true).or_else(|| {
            let least = |value: Option<f64>, limit| value.is_some_and(|v| v >= limit);
            if self.free.is_some_and(|f| f <= 0.15) && least(self.fetched, 20.0) {
                Some(Cause::Memory)
            } else if self.drive.is_some_and(|(b, w)| b >= 0.5 && w >= 0.5) {
                Some(Cause::Drive)
            } else {
                least(self.busy, 0.5).then_some(Cause::Processor)
            }
        })
    }

    /// What is under pressure, the worst first. `felt` lowers the limits, because then something is wrong for sure.
    pub fn trouble(&self, felt: bool) -> Option<Cause> {
        let over = |value: Option<f64>, usual: f64, low: f64| {
            value.is_some_and(|v| v >= if felt { low } else { usual })
        };
        // Above 12 GB the limit stays at the same number of gigabytes, not at the same share.
        let large = self.size.map_or(1.0, |s| (12e9 / s as f64).min(1.0));
        let little = self
            .free
            .is_some_and(|f| f <= large * if felt { 0.15 } else { 0.10 });
        if little && over(self.fetched, 500.0, 100.0) {
            return Some(Cause::Memory);
        }
        let waits = self.drive.is_some_and(|(busy, waiting)| {
            if felt {
                busy >= 0.6 && waiting >= 1.0
            } else {
                // One request at a time is a drive that keeps up.
                busy >= 0.9 && waiting >= 2.0
            }
        });
        if waits {
            return Some(Cause::Drive);
        }
        let working = over(self.busy, 0.85, 0.6);
        if working && self.limit.is_some_and(|l| l <= 0.7) {
            return Some(Cause::Heat);
        }
        (working && over(self.queue, 0.5, 0.2)).then_some(Cause::Processor)
    }
}

/// One stutter that was felt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitch {
    pub at: f64,
    /// `None` if the laptop had room. Then it was the app itself, and nothing outside it can help.
    pub cause: Option<Cause>,
}

/// Remembers what was seen. Times are seconds since Headroom started.
#[derive(Debug, Default)]
pub struct Lookout {
    /// For each trouble: when it began, and when it was last there.
    seen: Vec<(Cause, f64, f64)>,
    hitches: Vec<Hitch>,
    /// What froze something here before. It is eased as soon as it begins.
    pub wary: Vec<Cause>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Verdict {
    /// Something should be done about this now.
    pub act: Option<Cause>,
    /// It was felt, so there is no time to wait.
    pub felt: bool,
}

impl Lookout {
    pub fn see(&mut self, now: f64, signs: &Signs) -> Verdict {
        let felt = signs.hitch();
        let trouble = signs.trouble(felt).or_else(|| {
            let early = signs.trouble(true);
            early.filter(|cause| self.wary.contains(cause))
        });
        self.seen.retain(|(_, _, last)| now - last < OVER);
        let mut act = None;
        if let Some(cause) = trouble {
            // A pause in the trouble starts the waiting again, but it is still the same trouble.
            match self.seen.iter_mut().find(|(c, _, _)| *c == cause) {
                Some((_, since, last)) => {
                    if now - *last > LASTING * 2.0 {
                        *since = now;
                    }
                    *last = now;
                    let enough = if cause == Cause::Processor && signs.jammed() {
                        JAMMED
                    } else if self.wary.contains(&cause) {
                        KNOWN
                    } else {
                        LASTING
                    };
                    if felt || now - *since >= enough {
                        act = Some(cause);
                    }
                }
                None => {
                    self.seen.push((cause, now, now));
                    act = felt.then_some(cause);
                }
            }
        }
        if felt {
            self.hitches.retain(|h| now - h.at < DAY);
            match self.hitches.last_mut() {
                Some(last) if now - last.at < ONE => last.cause = last.cause.or(trouble),
                _ => self.hitches.push(Hitch {
                    at: now,
                    cause: trouble,
                }),
            }
        }
        Verdict { act, felt }
    }

    /// True while this trouble is there, and for a while after.
    pub fn still(&self, cause: Cause) -> bool {
        self.seen.iter().any(|(c, _, _)| *c == cause)
    }

    /// Trouble that is here and began this short a time ago. After that a hurry brings nothing new.
    pub fn new_trouble(&self, now: f64) -> bool {
        { self.seen.iter() }.any(|(_, since, last)| now - last < 6.0 && now - since < HURRY)
    }

    /// What is under pressure at this moment.
    pub fn present(&self, now: f64) -> Option<Cause> {
        let lately = self.seen.iter().filter(|(_, _, last)| now - last < 6.0);
        lately
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(cause, _, _)| *cause)
    }

    /// What was noticed before this start, from the record. Those times are below zero.
    pub fn remember(&mut self, mut past: Vec<Hitch>) {
        past.sort_by(|a, b| a.at.total_cmp(&b.at));
        past.append(&mut self.hitches);
        self.hitches = past;
    }

    /// The last day, oldest first.
    pub fn hitches(&self, now: f64) -> impl DoubleEndedIterator<Item = &Hitch> {
        self.hitches.iter().filter(move |h| now - h.at < DAY)
    }

    /// Nobody looked for a while, for example during sleep.
    pub fn restart(&mut self) {
        self.seen.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked_directly_it_looks_closer() {
        assert_eq!(quiet().closest(), None);
        let busy = Signs {
            busy: Some(0.55),
            ..quiet()
        };
        assert_eq!(
            (busy.trouble(true), busy.closest()),
            (None, Some(Cause::Processor))
        );
        let drive = Signs {
            drive: Some((0.7, 0.8)),
            ..quiet()
        };
        assert_eq!(drive.closest(), Some(Cause::Drive));
    }

    fn quiet() -> Signs {
        Signs {
            busy: Some(0.2),
            queue: Some(0.0),
            fetched: Some(3.0),
            free: Some(0.4),
            size: Some(8 << 30),
            drive: Some((0.05, 0.2)),
            main_drive: true,
            limit: Some(1.0),
            answer: Some(0.3),
            gap: Some(16.7),
        }
    }

    #[test]
    fn a_quiet_laptop_and_an_unknown_one_are_left_alone() {
        let mut lookout = Lookout::default();
        for second in 0..100 {
            let now = f64::from(second);
            for signs in [quiet(), Signs::default()] {
                assert_eq!(lookout.see(now, &signs), Verdict::default());
            }
        }
        assert_eq!(lookout.hitches(100.0).count(), 0);
    }

    #[test]
    fn little_memory_means_something_else_on_a_large_laptop() {
        let signs = |gigabytes: u64, free| Signs {
            free: Some(free),
            size: Some(gigabytes << 30),
            fetched: Some(2_000.0),
            ..quiet()
        };
        for (gigabytes, free, trouble) in [
            (4, 0.09, true),
            (8, 0.09, true),
            (16, 0.09, false),
            (16, 0.06, true),
            (32, 0.09, false),
            (32, 0.03, true),
        ] {
            let found = signs(gigabytes, free).trouble(false);
            assert_eq!(
                found == Some(Cause::Memory),
                trouble,
                "{gigabytes} GB, {free}"
            );
        }
    }

    #[test]
    fn what_froze_something_before_is_eased_as_it_begins() {
        // Not yet enough for the usual rules.
        let begins = Signs {
            free: Some(0.13),
            fetched: Some(150.0),
            ..quiet()
        };
        let mut lookout = Lookout::default();
        for second in 0..20 {
            assert_eq!(lookout.see(f64::from(second), &begins).act, None);
        }
        lookout.wary = vec![Cause::Memory];
        assert_eq!(lookout.see(30.0, &begins).act, None);
        assert_eq!(lookout.see(31.0, &begins).act, Some(Cause::Memory));
        assert_eq!(lookout.see(60.0, &quiet()).act, None);
    }

    #[test]
    fn trouble_must_last_unless_it_is_felt() {
        let busy = Signs {
            busy: Some(1.0),
            queue: Some(2.0),
            ..quiet()
        };
        let mut lookout = Lookout::default();
        assert_eq!(lookout.see(0.0, &busy).act, None);
        assert_eq!(lookout.see(0.5, &busy).act, None);
        let acts = lookout.see(1.0, &busy).act;
        assert_eq!(acts, Some(Cause::Processor), "jammed, so it is quick");
        let full = Signs {
            queue: Some(0.7),
            ..busy
        };
        let mut lookout = Lookout::default();
        assert_eq!(lookout.see(0.0, &full).act, None);
        assert_eq!(lookout.see(2.0, &full).act, None);
        assert_eq!(lookout.see(4.0, &full).act, Some(Cause::Processor));
        // A short burst every half minute never counts.
        let mut lookout = Lookout::default();
        for i in 0..10 {
            assert_eq!(lookout.see(f64::from(i) * 30.0, &busy).act, None);
        }
        let felt = Signs {
            answer: Some(700.0),
            ..busy
        };
        let mut lookout = Lookout::default();
        let first = lookout.see(0.0, &felt);
        assert_eq!((first.act, first.felt), (Some(Cause::Processor), true));
    }

    #[test]
    fn each_cause_is_told_apart() {
        let cases = [
            (
                Signs {
                    fetched: Some(2_000.0),
                    free: Some(0.05),
                    ..quiet()
                },
                Cause::Memory,
            ),
            (
                Signs {
                    drive: Some((1.0, 80.0)),
                    ..quiet()
                },
                Cause::Drive,
            ),
            (
                Signs {
                    busy: Some(0.95),
                    limit: Some(0.5),
                    ..quiet()
                },
                Cause::Heat,
            ),
            (
                Signs {
                    busy: Some(0.95),
                    queue: Some(1.0),
                    ..quiet()
                },
                Cause::Processor,
            ),
        ];
        for (signs, cause) in cases {
            assert_eq!(signs.trouble(false), Some(cause));
            assert!(!signs.hitch());
        }
        // Much memory in use, but nothing is fetched back: that is what memory is for.
        let full = Signs {
            free: Some(0.03),
            ..quiet()
        };
        assert_eq!(full.trouble(true), None);
        // Copying a large file to a quick drive.
        let copying = Signs {
            drive: Some((1.0, 0.4)),
            ..quiet()
        };
        assert_eq!(copying.trouble(true), None);
    }

    #[test]
    fn a_hitch_without_pressure_is_the_app_itself() {
        let mut lookout = Lookout::default();
        let slow = Signs {
            answer: Some(900.0),
            ..quiet()
        };
        for second in [10.0, 12.0, 14.0, 60.0] {
            assert_eq!(lookout.see(second, &slow).act, None);
        }
        let all: Vec<_> = lookout.hitches(61.0).copied().collect();
        assert_eq!(all.len(), 2, "close ones are one: {all:?}");
        assert!(all.iter().all(|h| h.cause.is_none()));
        let asleep = Signs {
            gap: Some(3_600_000.0),
            ..quiet()
        };
        assert!(!asleep.hitch());
        assert_eq!(lookout.hitches(100.0 + DAY).count(), 0);
        let before = |at| Hitch {
            at,
            cause: Some(Cause::Memory),
        };
        lookout.remember(vec![before(-50.0), before(-DAY), before(-3_000.0)]);
        let all: Vec<f64> = lookout.hitches(61.0).map(|h| h.at).collect();
        assert_eq!(
            all,
            [-3_000.0, -50.0, 10.0, 60.0],
            "a new start forgets nothing"
        );
    }

    #[test]
    fn trouble_is_over_only_after_a_while() {
        let mut lookout = Lookout::default();
        let busy = Signs {
            drive: Some((1.0, 80.0)),
            ..quiet()
        };
        lookout.see(0.0, &busy);
        assert!(lookout.new_trouble(1.0));
        lookout.see(5.0, &busy);
        lookout.see(10.0, &busy);
        assert!(!lookout.new_trouble(11.0), "still there, but not new");
        lookout.see(30.0, &quiet());
        assert!(lookout.still(Cause::Drive) && !lookout.still(Cause::Memory));
        lookout.see(56.0, &quiet());
        assert!(!lookout.still(Cause::Drive));
    }
}
