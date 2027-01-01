//! Trouble in the connection before it is felt: a weak Wi-Fi signal, one that comes and goes, and data that has to be
//! sent again. All of it is what Windows counts anyway. Nothing is asked over the network.

use crate::watch::{Found, Kind};
use std::collections::VecDeque;

/// One look at the connection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Air {
    /// Strength of the Wi-Fi signal in dBm, None without Wi-Fi or while it is not joined.
    pub strength: Option<f64>,
    /// There is a part for Wi-Fi in this laptop.
    pub radio: bool,
    /// Parts of messages sent, and sent again because no answer came, since Windows started.
    pub sent: u64,
    pub again: u64,
}

/// The time in which everything is compared, in seconds.
const PAST: f64 = 30.0 * 60.0;
/// The same thing is not said again for this long.
const AGAIN: f64 = 6.0 * 60.0 * 60.0;
/// Below this most laptops fall back to the slowest speeds.
pub const WEAK: f64 = -75.0;
/// So many messages before a share says something.
const ENOUGH: u64 = 2_000;
const BAD: f64 = 0.05;

#[derive(Clone, Debug, Default)]
pub struct Watch {
    past: VecDeque<(f64, Air)>,
    said: Vec<(Kind, f64)>,
}

/// What the strength means, in one word.
pub fn word(strength: f64) -> &'static str {
    match strength {
        s if s >= -60.0 => "Strong",
        s if s >= -70.0 => "Good",
        s if s >= WEAK => "Getting weak",
        _ => "Weak",
    }
}

impl Watch {
    /// Called about once a minute.
    pub fn see(&mut self, now: f64, air: Air) -> Vec<Found> {
        // After sleep or a restart of Windows the counts have nothing to do with each other.
        if self.past.back().is_some_and(|(then, old)| {
            now - then > 300.0 || air.sent < old.sent || air.again < old.again
        }) {
            self.past.clear();
        }
        self.past.push_back((now, air));
        while self.past.front().is_some_and(|(then, _)| now - then > PAST) {
            self.past.pop_front();
        }
        let mut all = Vec::new();
        if self.drops() >= 3 && self.may(Kind::Drops, now) {
            all.push(Found {
                kind: Kind::Drops,
                app: String::new(),
                text: format!("Wi-Fi was gone {} times in half an hour.", self.drops()),
                advice: "Move closer to the router first. If it stays like this next to the router, restart the router, then look for a newer Wi-Fi driver on the page of the maker of this laptop.".into(),
            });
        }
        // Five looks in a row, so that walking through a room is not enough.
        let last: Vec<f64> = self
            .past
            .iter()
            .rev()
            .take(5)
            .filter_map(|(_, a)| a.strength)
            .collect();
        let weak = last.len() == 5 && last.iter().all(|s| *s < WEAK);
        if weak && self.may(Kind::Weak, now) {
            all.push(Found {
                kind: Kind::Weak,
                app: String::new(),
                text: "Wi-Fi has been weak for five minutes. Calls and videos stop first.".into(),
                advice: "Move closer to the router, or take things out of the way. Walls, metal and microwave ovens weaken it most.".into(),
            });
        }
        if let Some(share) = self.again()
            && share >= BAD
            && self.may(Kind::Again, now)
        {
            all.push(Found {
                kind: Kind::Again,
                app: String::new(),
                text: format!(
                    "{:.0}% of what the laptop sends has to be sent again. Pages then load in jumps although the connection looks fine.",
                    share * 100.0
                ),
                advice: if weak {
                    "The weak Wi-Fi is the likely reason.".into()
                } else {
                    "Restart the router. If a cable is in use, try another one. If it stays, the provider can test the line.".into()
                },
            });
        }
        all
    }

    fn may(&mut self, kind: Kind, now: f64) -> bool {
        if self.said.iter().any(|(k, t)| *k == kind && now - t < AGAIN) {
            return false;
        }
        self.said.retain(|(k, _)| *k != kind);
        self.said.push((kind, now));
        true
    }

    /// How often the Wi-Fi was joined and then not any more.
    pub fn drops(&self) -> usize {
        let all: Vec<bool> = self
            .past
            .iter()
            .filter(|(_, a)| a.radio)
            .map(|(_, a)| a.strength.is_some())
            .collect();
        all.windows(2).filter(|w| w[0] && !w[1]).count()
    }

    /// The share that was sent again in the time that is known. None if too little was sent.
    pub fn again(&self) -> Option<f64> {
        let (first, last) = (self.past.front()?.1, self.past.back()?.1);
        let sent = last.sent.saturating_sub(first.sent);
        let again = last.again.saturating_sub(first.again);
        (sent >= ENOUGH).then(|| again as f64 / (sent + again) as f64)
    }

    /// The strength now, and by how much it changed in the last ten minutes.
    pub fn strength(&self) -> Option<(f64, f64)> {
        let (now, last) = self.past.back()?;
        let strength = last.strength?;
        let before = self
            .past
            .iter()
            .find(|(then, a)| now - then <= 600.0 && a.strength.is_some())?;
        Some((strength, strength - before.1.strength?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air(strength: Option<f64>, sent: u64, again: u64) -> Air {
        Air {
            strength,
            radio: true,
            sent,
            again,
        }
    }

    #[test]
    fn weak_wifi_is_named_once() {
        let mut watch = Watch::default();
        let mut found = Vec::new();
        for minute in 0..60 {
            let strength = if minute == 3 { -60.0 } else { -80.0 };
            found.extend(watch.see(f64::from(minute) * 60.0, air(Some(strength), 0, 0)));
        }
        let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [Kind::Weak]);
        assert_eq!(watch.strength(), Some((-80.0, 0.0)));
    }

    #[test]
    fn wifi_that_comes_and_goes_is_named() {
        let mut watch = Watch::default();
        let mut kinds = Vec::new();
        for minute in 0..12 {
            let there = minute % 3 != 2;
            let look = air(there.then_some(-55.0), 0, 0);
            kinds.extend(
                watch
                    .see(f64::from(minute) * 60.0, look)
                    .iter()
                    .map(|f| f.kind),
            );
        }
        assert_eq!(kinds, [Kind::Drops]);
        // A laptop on a cable never had Wi-Fi to lose.
        let mut watch = Watch::default();
        for minute in 0..12 {
            assert!(
                watch
                    .see(f64::from(minute) * 60.0, air(None, 0, 0))
                    .is_empty()
            );
        }
    }

    #[test]
    fn data_sent_again_needs_enough_to_count() {
        let mut watch = Watch::default();
        assert!(watch.see(0.0, air(None, 1_000, 10)).is_empty());
        assert!(
            watch.see(60.0, air(None, 1_100, 60)).is_empty(),
            "too little"
        );
        assert_eq!(watch.again(), None);
        let found = watch.see(120.0, air(None, 9_000, 1_000));
        assert_eq!(found[0].kind, Kind::Again);
        assert!(found[0].text.starts_with("11%"), "{}", found[0].text);
        // Windows was started again, so it counts from the beginning.
        watch.see(180.0, air(None, 5, 0));
        assert_eq!(watch.again(), None);
    }
}
