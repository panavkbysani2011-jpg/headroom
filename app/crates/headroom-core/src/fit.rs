//! How Headroom fits itself to a small, usual or large laptop. A small one needs help sooner and has less to give for a
//! helper, a large one is mostly left in peace.

const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Seconds between two slow looks for leaks, handles and graphics.
    pub slow_look: f64,
    /// An app in the background is asked for memory when it holds this much and was not used for this many seconds.
    pub resting: (u64, f64),
}

impl Fit {
    pub const USUAL: Fit = Fit {
        slow_look: 60.0,
        resting: (150 << 20, 300.0),
    };

    /// `size` is the memory that Windows can use. Not knowing it means the usual.
    pub fn of(size: Option<u64>) -> Fit {
        match size {
            // Sold as 4 GB.
            Some(size) if size < 5 * GIB => Fit {
                slow_look: 180.0,
                resting: (80 << 20, 120.0),
            },
            // Sold as 16 GB and more.
            Some(size) if size > 12 * GIB => Fit {
                slow_look: 60.0,
                resting: (400 << 20, 900.0),
            },
            _ => Fit::USUAL,
        }
    }

    /// For the page of the watchdog.
    pub fn text(&self) -> String {
        let (memory, time) = self.resting;
        format!(
            "Every {} it looks for slow troubles. When memory runs out, it asks apps that hold more than {} MB and were not used for {} minutes.",
            if self.slow_look > 90.0 {
                "3 minutes"
            } else {
                "minute"
            },
            memory >> 20,
            time / 60.0
        )
    }
}

impl Default for Fit {
    fn default() -> Self {
        Fit::USUAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_laptops_are_helped_sooner_and_large_ones_later() {
        // What Windows can use of 4, 8, 16 and 32 GB.
        let all = [3.8, 7.7, 15.7, 31.7].map(|g: f64| Fit::of(Some((g * GIB as f64) as u64)));
        assert!(all[0].resting.0 < all[1].resting.0 && all[1].resting.0 < all[2].resting.0);
        assert!(
            all[0].slow_look > all[1].slow_look,
            "a look costs more there"
        );
        assert_eq!((all[1], all[2]), (Fit::USUAL, all[3]));
        assert_eq!(Fit::of(None), Fit::USUAL);
        assert!(all[0].text().contains("80 MB") && all[0].text().contains("2 minutes"));
    }
}
