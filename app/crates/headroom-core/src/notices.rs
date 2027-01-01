//! When Headroom may send a message through Windows. Seldom, so that a message is worth reading.

use serde::{Deserialize, Serialize};

const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;
const MONTH: u64 = 30 * DAY;
const GIB: u64 = 1 << 30;
/// Messages in one, seven and thirty days, all kinds together.
const MOST: [(u64, usize); 3] = [(DAY, 1), (WEEK, 2), (MONTH, 4)];

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Notice {
    /// A drive says it is failing.
    Drive,
    Space,
    /// Windows has promised nearly all the memory it can give, so apps can close and lose work.
    #[serde(alias = "memory")]
    Promised,
    /// Plugged in, and the battery will still be empty soon.
    Charger,
    /// Near the charge at which this battery stopped before.
    Ending,
    /// Something new starts with Windows.
    Startup,
    /// An app does not answer and does nothing any more.
    Stuck,
    /// The browser, the proxy or the hosts file was changed.
    Changed,
    /// There is a newer Headroom.
    Newer,
}

/// A message that was sent, in seconds since 1970.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Told {
    pub what: Notice,
    pub at: u64,
}

impl Notice {
    pub const ALL: [Notice; 9] = [
        Notice::Promised,
        Notice::Ending,
        Notice::Stuck,
        Notice::Drive,
        Notice::Changed,
        Notice::Charger,
        Notice::Space,
        Notice::Startup,
        Notice::Newer,
    ];

    /// When it comes, for the switch in Settings.
    pub fn when(self) -> &'static str {
        match self {
            Notice::Drive => "When a drive itself reports that it is failing.",
            Notice::Space => "When less is free than you choose below.",
            Notice::Promised => {
                "When so much memory is given away that apps could close by themselves."
            }
            Notice::Charger => "When the charger gives less than the laptop uses.",
            Notice::Ending => "Near the charge at which the battery went off suddenly before.",
            Notice::Stuck => "When an app has done nothing for a minute and its window is frozen.",
            Notice::Changed => {
                "When the browser, the proxy or the list of blocked addresses was changed."
            }
            Notice::Startup => {
                "When something new starts with Windows, or something that was off is on again."
            }
            Notice::Newer => {
                "Once for each new version, also when there were two messages this week. Headroom looks for one a few times a day."
            }
        }
    }

    /// Title and text.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Notice::Drive => (
                "A drive may be failing",
                "Copy the files you cannot lose to another place today. Open Headroom to see which drive.",
            ),
            Notice::Space => (
                "Almost no space left",
                "Windows needs free space for updates and memory. Open Headroom to see how full the drive is.",
            ),
            Notice::Promised => (
                "Save your work now",
                "Memory is almost given away. When nothing is left, apps close by themselves. Headroom shows the largest.",
            ),
            Notice::Charger => (
                "Plugged in, but still emptying",
                "The charger gives less than the laptop uses. Try the original charger, or another socket.",
            ),
            Notice::Ending => (
                "Save your work, the battery may stop",
                "It went off suddenly at about this charge before. Plug in the charger now.",
            ),
            Notice::Stuck => (
                "An app does not answer any more",
                "It has done almost nothing for a minute. Open Headroom to end it or to keep waiting.",
            ),
            Notice::Changed => (
                "An internet setting was changed",
                "Open Automatic help in Headroom to see which one. If it was you, there is nothing to do.",
            ),
            Notice::Startup => (
                "One more app starts with Windows",
                "Open Startup apps in Headroom to see which one, and switch it off if you do not need it.",
            ),
            Notice::Newer => (
                "A new version of Headroom is ready",
                "Click here, then press Get it. Your settings stay.",
            ),
        }
    }
}

/// The most important thing to say, if there is one. Space is free and total bytes.
pub fn needed(
    failing: bool,
    space: Option<(u64, u64)>,
    promised: bool,
    charger: bool,
    // The person's own limit in GB, or 0.
    limit: u64,
    new_startup: bool,
) -> Vec<Notice> {
    let mut list = Vec::new();
    if promised {
        list.push(Notice::Promised);
    }
    if failing {
        list.push(Notice::Drive);
    }
    if charger {
        list.push(Notice::Charger);
    }
    if space
        .is_some_and(|(free, total)| free < limit.max(10) * GIB || free.saturating_mul(20) < total)
    {
        list.push(Notice::Space);
    }
    if new_startup {
        list.push(Notice::Startup);
    }
    list
}

/// One a day, two a week and four a month, and the same thing at most once in a month.
pub fn allowed(told: &[Told], what: Notice, now: u64) -> bool {
    // A time far in the future means the clock was wrong then. It must not silence us for years.
    let recent = |span| {
        told.iter()
            .filter(move |t| t.at <= now + DAY && now.saturating_sub(t.at) < span)
    };
    let same = |span| recent(span).filter(|t| t.what == what).count();
    // News about Headroom itself takes no place away from what is wrong with the laptop.
    let others = |span| recent(span).filter(|t| t.what != Notice::Newer).count();
    match what {
        // Somebody sits in front of it, or loses work within minutes, so these do not stand in line behind the others.
        Notice::Stuck | Notice::Promised | Notice::Ending => same(DAY) == 0,
        // Whether this very version was named before is asked by whoever sends it.
        Notice::Newer => same(DAY) == 0,
        // The next day again and then each week, but not for ever. It also comes when the others are used up.
        Notice::Drive => same(DAY) == 0 && (same(WEEK) == 0 || same(MONTH) == 1) && same(MONTH) < 4,
        _ => same(MONTH) == 0 && MOST.iter().all(|(span, most)| others(*span) < *most),
    }
}

/// Drops what no longer counts, so the list never grows.
pub fn remember(told: &mut Vec<Told>, what: Notice, now: u64) {
    told.retain(|t| t.at <= now + DAY && now.saturating_sub(t.at) < MONTH);
    told.push(Told { what, at: now });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looked at every hour for so many days, with this wrong all the time.
    fn weeks(days: u64, wrong: &[Notice]) -> Vec<(Notice, u64)> {
        let (mut told, mut sent) = (Vec::new(), Vec::new());
        for hour in 0..24 * days {
            let now = 1_000_000 + hour * 3600;
            if let Some(what) = wrong.iter().find(|w| allowed(&told, **w, now)) {
                remember(&mut told, *what, now);
                sent.push((*what, hour / 24));
            }
        }
        sent
    }

    #[test]
    fn one_a_day_two_a_week_four_a_month() {
        let all = [
            Notice::Space,
            Notice::Charger,
            Notice::Startup,
            Notice::Changed,
        ];
        let sent = weeks(29, &all);
        assert_eq!(sent.len(), 4);
        for (i, (what, day)) in sent.iter().enumerate() {
            assert!(sent[i + 1..].iter().all(|(w, d)| w != what && d > day));
            assert!(
                sent.iter()
                    .filter(|(_, d)| (*day..day + 7).contains(d))
                    .count()
                    <= 2
            );
        }
    }

    #[test]
    fn a_failing_drive_is_said_four_times_and_no_more() {
        let sent = weeks(29, &[Notice::Drive, Notice::Startup]);
        let drive: Vec<u64> = sent
            .iter()
            .filter(|(w, _)| *w == Notice::Drive)
            .map(|(_, d)| *d)
            .collect();
        assert_eq!(drive, [0, 1, 8, 15]);
    }

    #[test]
    fn work_that_can_be_lost_does_not_wait_behind_other_messages() {
        let mut told = Vec::new();
        remember(&mut told, Notice::Space, 1_000_000);
        assert!(allowed(&told, Notice::Promised, 1_000_060));
        remember(&mut told, Notice::Promised, 1_000_060);
        assert!(!allowed(&told, Notice::Promised, 1_003_000));
    }

    #[test]
    fn a_new_version_and_a_problem_do_not_stand_in_each_others_way() {
        let mut told = Vec::new();
        remember(&mut told, Notice::Newer, 1_000_000);
        assert!(allowed(&told, Notice::Space, 1_000_060));
        assert!(!allowed(&told, Notice::Newer, 1_003_000), "one a day");
        remember(&mut told, Notice::Space, 1_000_060);
        assert!(allowed(&told, Notice::Newer, 1_000_000 + DAY));
        assert!(!allowed(&told, Notice::Charger, 1_003_000));
    }

    #[test]
    fn a_healthy_laptop_gets_no_message() {
        let healthy = Some((40 * GIB, 238 * GIB));
        assert!(needed(false, healthy, false, false, 0, false).is_empty());
        assert_eq!(
            needed(false, healthy, false, false, 50, true),
            [Notice::Space, Notice::Startup]
        );
        assert!(
            needed(false, None, false, false, 50, false).is_empty(),
            "not known is not a problem"
        );
    }

    #[test]
    fn a_wrong_clock_does_not_silence_it_for_ever() {
        let told = [Told {
            what: Notice::Space,
            at: u64::MAX / 2,
        }];
        assert!(allowed(&told, Notice::Space, 1_000_000));
    }
}
