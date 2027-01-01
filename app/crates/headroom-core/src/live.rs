//! What can only be seen while it happens: a window that stops answering, and a charger that comes and goes.

use std::collections::HashMap;

/// Windows says that a window does not answer after 5 seconds. So it began that long before.
const SAID_AFTER: f64 = 5.0;
/// After this long without any work there is no hope that it comes back.
const LOST: f64 = 60.0;
/// Less work than this is none: 2% of one processor, or 100 KB a second.
const NO_WORK: (f64, f64) = (0.02, 100e3);

/// A program with a window that does not answer now. The start time tells two programs with the same number apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Silent {
    pub app: String,
    pub pid: u32,
    pub started: u64,
}

/// What it does while it does not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It calculates, so it may come back.
    Works,
    /// It reads or writes, so it may come back.
    Reads,
    /// It does nothing. It waits for something that does not come.
    Stuck,
}

impl Why {
    pub fn words(self) -> &'static str {
        match self {
            Why::Works => "It was busy calculating",
            Why::Reads => "It was busy with files or the network",
            Why::Stuck => "It did nothing and waited for something",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// It has just stopped answering. Now is the moment to give it room.
    Help(Silent),
    /// It does nothing any more. Only the person may decide about it.
    Ask(Silent),
    /// It answers again, or it is gone. With the seconds that it was silent.
    Over(Silent, f64, Why, bool),
}

#[derive(Debug)]
struct One {
    since: f64,
    works: u32,
    reads: u32,
    looks: u32,
    /// Seconds without work, less what it did in between.
    still: f64,
    last: f64,
    asked: bool,
}

#[derive(Debug, Default)]
pub struct Silence {
    list: HashMap<Silent, One>,
}

impl Silence {
    /// Called with every look. `uses` gives processors and bytes a second of an app, `there` if the program still runs.
    pub fn see(
        &mut self,
        now: f64,
        silent: &[Silent],
        uses: impl Fn(&str) -> Option<(f64, f64)>,
        there: impl Fn(&Silent) -> bool,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        for one in silent {
            let new = !self.list.contains_key(one);
            let entry = self.list.entry(one.clone()).or_insert(One {
                since: now - SAID_AFTER,
                works: 0,
                reads: 0,
                looks: 0,
                still: 0.0,
                last: now,
                asked: false,
            });
            if new {
                steps.push(Step::Help(one.clone()));
            }
            // Not known is not the same as nothing.
            let Some((processor, traffic)) = uses(&one.app) else {
                continue;
            };
            entry.looks += 1;
            let (works, reads) = (processor >= NO_WORK.0, traffic >= NO_WORK.1);
            entry.works += u32::from(works);
            entry.reads += u32::from(reads && !works);
            let passed = (now - std::mem::replace(&mut entry.last, now)).clamp(0.0, 10.0);
            if works || reads {
                // A lost app still blinks now and then. Real work goes on for longer and takes all of it away.
                entry.still = (entry.still - passed * 10.0).max(0.0);
            } else {
                entry.still += passed;
                if entry.still >= LOST && !entry.asked {
                    entry.asked = true;
                    steps.push(Step::Ask(one.clone()));
                }
            }
        }
        let over: Vec<Silent> = self
            .list
            .keys()
            .filter(|one| !silent.contains(one))
            .cloned()
            .collect();
        for one in over {
            if let Some(entry) = self.list.remove(&one) {
                let why = if entry.works * 2 >= entry.looks.max(1) {
                    Why::Works
                } else if (entry.works + entry.reads) * 2 >= entry.looks.max(1) {
                    Why::Reads
                } else {
                    Why::Stuck
                };
                let gone = !there(&one);
                steps.push(Step::Over(one, now - entry.since, why, gone));
            }
        }
        steps
    }

    pub fn any(&self) -> bool {
        !self.list.is_empty()
    }
}

/// Counts how often something comes and goes, such as the charger.
#[derive(Debug, Default)]
pub struct Flips {
    last: Option<bool>,
    at: Vec<f64>,
    told: Option<f64>,
}

impl Flips {
    /// True when it went off and on again and again: 6 changes in 10 minutes. Nobody does that on purpose.
    pub fn see(&mut self, now: f64, there: Option<bool>) -> bool {
        let Some(there) = there else {
            return false;
        };
        if self.last.replace(there).is_some_and(|last| last != there) {
            self.at.push(now);
        }
        self.at.retain(|t| now - t < 600.0);
        let tell = self.at.len() >= 6 && self.told.is_none_or(|t| now - t > 86_400.0);
        if tell {
            self.told = Some(now);
        }
        tell
    }
}

/// Settings that harmful or pushy programs like to change without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// The program that opens web pages.
    Browser,
    /// Another computer that all pages go through.
    Proxy,
    /// The file of Windows that can send a site somewhere else.
    Hosts,
}

/// What was changed between two looks, in words, with one step. A first look compares with nothing.
pub fn changed(
    before: &[(Mark, String)],
    now: &[(Mark, String)],
) -> Vec<(Mark, String, &'static str)> {
    let mut list = Vec::new();
    for (mark, new) in now {
        let Some((_, old)) = before.iter().find(|(m, _)| m == mark) else {
            continue;
        };
        if old == new {
            continue;
        }
        list.push(match mark {
            // A browser that is just being updated can be missing for a moment.
            Mark::Browser if old.is_empty() || new.is_empty() => continue,
            Mark::Browser => (
                *mark,
                format!("Web pages open in {new} now. Before it was {old}."),
                "If that was not you, open Default apps in the settings of Windows and choose your browser again.",
            ),
            // Switched off again: nothing to worry about.
            Mark::Proxy if new.is_empty() => continue,
            Mark::Proxy => (
                *mark,
                "Pages go through another computer now, a so-called proxy.".into(),
                "Schools, offices and some VPN apps do that. If you do not know why, open Proxy in the settings of Windows, switch it off, and run a scan with Windows Security.",
            ),
            Mark::Hosts => (
                *mark,
                "The file that tells Windows where sites are was changed.".into(),
                "Ad blockers and programming tools do that. If you use neither, run a scan with Windows Security.",
            ),
        });
    }
    list
}

/// What a laptop lost while it was asleep on its battery, if that is far more than usual. Sleep usually takes less than
/// one of a hundred in an hour. Charge is in hundredths.
pub fn night(before: u8, after: u8, hours: f64) -> Option<String> {
    let lost = f64::from(before.saturating_sub(after));
    (hours >= 2.0 && lost >= 10.0 && lost / hours >= 2.0).then(|| {
        format!("It lost {lost:.0}% of its charge in {hours:.0} hours of sleep, from {before}% to {after}%.")
    })
}

/// Seconds that the whole laptop stood still, from how long a wait should have taken and how long it did. The thread
/// that waits comes before all others, so only a laptop that stands still can make it late. More than a minute is
/// something else, such as a pause of the whole system.
pub fn stood_still(planned: f64, awake: f64, clock: f64) -> Option<f64> {
    let late = awake - planned;
    let slept = (clock - awake).abs() > 1.0;
    (!slept && (2.0..=60.0).contains(&late)).then_some(late)
}

/// What the number means that Windows gives a device that does not work: what is wrong, and one thing to try.
/// None for numbers that are no trouble, such as a device that was switched off or taken out.
pub fn device(number: u32) -> Option<(&'static str, &'static str)> {
    const DRIVER: &str = "In Device Manager, right-click it, choose Uninstall device without ticking the box about the driver, then restart. Windows finds it again.";
    Some(match number {
        0 | 21 | 22 | 24 | 29 | 42 | 45 | 46 | 47 | 51 | 54 => return None,
        1 | 28 => (
            "It has no driver, so it cannot work.",
            "Look under optional updates in Windows Update, or on the page of the laptop's maker.",
        ),
        10 | 43 => (
            "It did not start, or it reported a fault.",
            "If it is plugged in, take it out for a minute and try another socket. If it is built in, shut the laptop down, wait a minute and start it again.",
        ),
        14 => (
            "It works again after a restart.",
            "Restart the laptop when it suits you.",
        ),
        12 | 34 | 35 | 36 => (
            "It found no free place in the laptop's settings.",
            "Restart the laptop. If it stays, an update of the laptop's firmware can mend it.",
        ),
        52 => (
            "Windows does not trust its driver.",
            "Get the newest driver from the page of the maker. Do not switch the check off.",
        ),
        _ => ("Its driver could not be loaded.", DRIVER),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blink_does_not_save_a_lost_app_but_work_does() {
        let asked = |busy: fn(i32) -> bool| {
            let (mut silence, one) = (Silence::default(), one());
            (0..300).find(|t| {
                let uses = |_: &str| Some((if busy(*t) { 0.5 } else { 0.0 }, 0.0));
                let steps = silence.see(f64::from(*t), std::slice::from_ref(&one), uses, |_| true);
                steps.contains(&Step::Ask(one.clone()))
            })
        };
        assert_eq!(asked(|t| t == 40), Some(71));
        assert_eq!(
            asked(|t| t % 8 == 0),
            None,
            "it does something all the time"
        );
    }

    #[test]
    fn a_late_wait_is_a_stop_only_if_nothing_slept() {
        assert_eq!(stood_still(1.0, 1.1, 1.1), None);
        assert_eq!(stood_still(1.0, 6.0, 6.0), Some(5.0));
        assert_eq!(stood_still(1.0, 6.0, 900.0), None, "it slept");
        assert_eq!(stood_still(1.0, 200.0, 200.0), None);
    }

    #[test]
    fn only_a_bad_night_is_told() {
        assert!(night(80, 40, 8.0).is_some());
        assert!(night(80, 74, 8.0).is_none(), "usual");
        assert!(night(80, 65, 14.0).is_none(), "slowly");
        assert!(night(80, 60, 0.5).is_none() && night(20, 90, 9.0).is_none());
    }

    #[test]
    fn only_a_change_that_matters_is_told() {
        let at = |b: &str, p: &str, h: &str| {
            vec![
                (Mark::Browser, b.to_string()),
                (Mark::Proxy, p.to_string()),
                (Mark::Hosts, h.to_string()),
            ]
        };
        let first = at("a", "", "1");
        assert!(changed(&[], &first).is_empty(), "the first look");
        assert!(changed(&first, &first).is_empty());
        let all = changed(&first, &at("b", "x:80", "2"));
        assert_eq!(all.len(), 3);
        assert!(!all[1].1.contains("x:80"), "addresses are not written down");
        assert!(
            changed(&at("a", "x:80", "1"), &first).is_empty(),
            "off again"
        );
        assert!(
            changed(&first, &at("", "", "1")).is_empty(),
            "browser just updating"
        );
    }

    fn one() -> Silent {
        Silent {
            app: "notes".into(),
            pid: 7,
            started: 1,
        }
    }

    #[test]
    fn a_window_that_only_works_is_helped_but_nobody_is_asked() {
        let mut silence = Silence::default();
        let busy = |_: &str| Some((0.9, 0.0));
        let first = silence.see(10.0, &[one()], busy, |_| true);
        assert_eq!(first, [Step::Help(one())]);
        for second in 11..200 {
            let steps = silence.see(f64::from(second), &[one()], busy, |_| true);
            assert!(steps.is_empty(), "{steps:?}");
        }
        assert!(silence.any());
        let end = silence.see(200.0, &[], busy, |_| true);
        assert_eq!(end, [Step::Over(one(), 195.0, Why::Works, false)]);
        assert!(!silence.any());
    }

    #[test]
    fn one_that_does_nothing_is_asked_about_once() {
        let mut silence = Silence::default();
        let still = |_: &str| Some((0.0, 10.0));
        let asked: Vec<i32> = (0..300)
            .filter(|t| {
                silence
                    .see(f64::from(*t), &[one()], still, |_| true)
                    .contains(&Step::Ask(one()))
            })
            .collect();
        assert_eq!(asked, [60]);
        let end = silence.see(300.0, &[], still, |_| false);
        assert_eq!(end, [Step::Over(one(), 305.0, Why::Stuck, true)]);
        // What cannot be read is never taken for nothing.
        for second in 0..300 {
            let steps = silence.see(f64::from(second), &[one()], |_| None, |_| true);
            assert!(!steps.iter().any(|s| matches!(s, Step::Ask(_))));
        }
    }

    #[test]
    fn a_loose_charger_is_told_once_a_day() {
        let mut flips = Flips::default();
        let told: Vec<i32> = (0..100)
            .filter(|t| flips.see(f64::from(*t) * 5.0, Some(t % 2 == 0)))
            .collect();
        assert_eq!(told, [6]);
        let mut calm = Flips::default();
        assert!(!(0..100).any(|t| calm.see(f64::from(t) * 200.0, Some(t % 2 == 0))));
        assert!(!calm.see(1.0, None));
    }

    #[test]
    fn devices_that_were_switched_off_are_no_trouble() {
        assert!(device(22).is_none() && device(45).is_none() && device(0).is_none());
        for number in [1, 10, 14, 28, 31, 39, 43, 52] {
            let (what, step) = device(number).expect("known");
            assert!(what.ends_with('.') && step.ends_with('.'));
        }
    }
}
