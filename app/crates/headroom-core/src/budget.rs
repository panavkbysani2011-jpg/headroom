//! Headroom must never be the reason a laptop is slow. Its own work in the background is measured, and when it is too
//! much, it looks less often.

/// Share of the whole processor that it may use in the background, on average over a minute.
pub const LIMIT: f64 = 0.005;
/// It never looks less often than this many times the usual time.
const SLOWEST: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pace: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Budget { pace: 1 }
    }
}

impl Budget {
    /// How many times longer than usual it waits between two looks.
    pub fn pace(&self) -> u32 {
        self.pace
    }

    /// Takes what it used in the last minute. True if it now looks less often than before.
    pub fn judge(&mut self, share: f64) -> bool {
        let old = self.pace;
        if share > LIMIT {
            self.pace = (self.pace * 2).min(SLOWEST);
        } else if share < LIMIT / 3.0 {
            // Twice the work must still fit, otherwise it would go up and down for ever.
            self.pace = (self.pace / 2).max(1);
        }
        self.pace > old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_steps_back_when_it_costs_too_much_and_returns_when_there_is_room() {
        let mut budget = Budget::default();
        assert!(!budget.judge(0.001));
        assert_eq!(budget.pace(), 1);
        assert!(budget.judge(0.02) && budget.judge(0.02) && budget.judge(0.02));
        assert!(!budget.judge(0.02), "there is a slowest pace");
        assert_eq!(budget.pace(), 8);
        budget.judge(0.004);
        assert_eq!(
            budget.pace(),
            8,
            "just under the limit is no reason to speed up"
        );
        (0..5).for_each(|_| _ = budget.judge(0.0005));
        assert_eq!(budget.pace(), 1);
    }
}
