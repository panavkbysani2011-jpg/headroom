//! At which hours of the week a laptop gets slow. Counted from the record, never guessed.

use crate::story::{Event, What};

const HOUR: u64 = 3600;
const DAY: u64 = 86_400;
/// Four whole weeks, so that every hour of the week had the same number of chances.
pub const WEEKS: u64 = 4;
/// With fewer stutters a pattern would only be chance.
const FEW: usize = 8;
pub const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[derive(Debug, PartialEq)]
pub struct Hours {
    /// Seven days from Monday, 24 hours each.
    pub counts: Vec<usize>,
    pub most: usize,
    pub all: usize,
}

/// `ahead`: seconds that the clock on the wall is ahead of the world clock.
pub fn hours(events: &[Event], now: u64, ahead: u64) -> Hours {
    let mut counts = vec![0; 7 * 24];
    let from = now.saturating_sub(WEEKS * 7 * DAY);
    for event in events {
        if event.what == What::Stutter && event.at > from && event.at <= now {
            let at = event.at + ahead;
            // The first of January 1970 was a Thursday.
            let day = (at / DAY + 3) % 7;
            counts[(day * 24 + at % DAY / HOUR) as usize] += 1;
        }
    }
    Hours {
        most: counts.iter().copied().max().unwrap_or(0),
        all: counts.iter().sum(),
        counts,
    }
}

impl Hours {
    /// One sentence that says what the picture shows.
    pub fn text(&self) -> String {
        if self.all == 0 {
            return "No stutter was noticed in the last four weeks.".into();
        }
        if self.all < FEW {
            return format!(
                "{} in the last four weeks. That is too few to see a pattern.",
                if self.all == 1 {
                    "1 stutter".into()
                } else {
                    format!("{} stutters", self.all)
                }
            );
        }
        let equal = self.counts.iter().filter(|c| **c == self.most).count();
        if equal > 1 || self.most < 3 {
            return format!(
                "{} stutters in the last four weeks. No hour of the week stands out.",
                self.all
            );
        }
        let at = self
            .counts
            .iter()
            .position(|c| *c == self.most)
            .unwrap_or(0);
        format!(
            "{} stutters in the last four weeks, the most on {} from {}:00 to {}:00.",
            self.all,
            DAYS[at / 24],
            at % 24,
            at % 24 + 1
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stutter(at: u64) -> Event {
        Event {
            at,
            what: What::Stutter,
            cause: None,
            apps: String::new(),
            times: None,
            expected: None,
            text: String::new(),
        }
    }

    #[test]
    fn it_finds_the_hour_of_the_week() {
        // 5 January 1970 was a Monday.
        let monday = 4 * DAY;
        let now = monday + 7 * DAY;
        let one = hours(&[stutter(monday + 15 * HOUR + 5)], now, 0);
        assert_eq!((one.counts[15], one.most, one.all), (1, 1, 1));
        // With the clock 5 and a half hours ahead it is already evening there, and late on Sunday it is Monday.
        let ahead = 5 * HOUR + 1800;
        assert_eq!(
            hours(&[stutter(monday + 15 * HOUR)], now, ahead).counts[20],
            1
        );
        assert_eq!(hours(&[stutter(monday - HOUR)], now, ahead).counts[4], 1);
    }

    #[test]
    fn old_ones_and_other_lines_do_not_count() {
        let now = 100 * DAY;
        let mut help = stutter(now - 5);
        help.what = What::Eased;
        let all = [
            help,
            stutter(now - 29 * DAY),
            stutter(now + 5),
            stutter(now - 5),
        ];
        assert_eq!(hours(&all, now, 0).all, 1);
    }

    #[test]
    fn few_stutters_are_no_pattern() {
        let now = 100 * DAY;
        assert!(hours(&[], now, 0).text().starts_with("No stutter"));
        assert!(
            hours(&[stutter(now - 5)], now, 0)
                .text()
                .contains("too few")
        );
        let many: Vec<Event> = (0..9).map(|i| stutter(now - 60 * i - 1)).collect();
        assert!(hours(&many, now, 0).text().contains("the most on"));
        let spread: Vec<Event> = (0..9).map(|i| stutter(now - 5 * HOUR * i - 1)).collect();
        let text = hours(&spread, now, 0).text();
        assert!(text.contains("No hour of the week stands out"), "{text}");
    }
}
