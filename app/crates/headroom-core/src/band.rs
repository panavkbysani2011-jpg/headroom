//! Today as one picture, from midnight to midnight: how full the memory was, and where it stuttered or Headroom helped.

use crate::{
    past::{HOUR, MINUTE, Minute},
    story::{Event, What},
};

/// A quarter of an hour each.
pub const STEPS: usize = 96;
const STEP: u64 = HOUR / 4;
const DAY: u64 = 24 * HOUR;
/// Fewer known parts are no picture yet.
const LEAST: usize = 4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The fullest minute. None if the laptop was off.
    pub memory: Option<f64>,
    pub stutters: usize,
    pub helped: usize,
}

/// `midnight` is the last one, in seconds since 1970. Empty while too little is known.
pub fn band(minutes: &[Minute], events: &[Event], midnight: u64) -> Vec<Step> {
    let mut steps = vec![Step::default(); STEPS];
    let place = |at: u64| {
        let gone = at.checked_sub(midnight).filter(|gone| *gone < DAY)?;
        usize::try_from(gone / STEP).ok()
    };
    for minute in minutes {
        if let Some(step) = place(minute.at).and_then(|i| steps.get_mut(i)) {
            step.memory = Some(step.memory.unwrap_or(0.0).max(minute.memory));
        }
    }
    for event in events {
        if let Some(step) = place(event.at).and_then(|i| steps.get_mut(i)) {
            step.stutters += usize::from(event.what == What::Stutter);
            step.helped += usize::from(event.helped());
        }
    }
    if steps.iter().filter(|s| s.memory.is_some()).count() < LEAST {
        return Vec::new();
    }
    steps
}

/// "14:15", for the beginning of a part.
pub fn clock(step: usize) -> String {
    let at = step as u64 * STEP;
    format!("{:02}:{:02}", at / HOUR, at % HOUR / MINUTE)
}

impl Step {
    pub fn text(&self) -> String {
        let Some(memory) = self.memory else {
            return "Off or asleep".into();
        };
        let mut text = format!("Memory {:.0}% full", memory * 100.0);
        let times = |n| match n {
            1 => "once".to_string(),
            2 => "twice".to_string(),
            n => format!("{n} times"),
        };
        if self.stutters > 0 {
            text += &format!(", stuttered {}", times(self.stutters));
        }
        if self.helped > 0 {
            text += &format!(", helped {}", times(self.helped));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_becomes_a_band() {
        let midnight = 1_800_000_000 / DAY * DAY;
        let minute = |gone: u64, memory| Minute {
            at: midnight + gone,
            memory,
            ..Minute::default()
        };
        let mut minutes: Vec<Minute> = (0..60).map(|m| minute(9 * HOUR + m * 60, 0.5)).collect();
        minutes[20].memory = 0.95;
        minutes.push(minute(DAY + 60, 1.0));
        let event = |gone, what| Event {
            at: midnight + gone,
            what,
            cause: None,
            apps: String::new(),
            times: None,
            expected: None,
            text: String::new(),
        };
        let events = [
            event(9 * HOUR + 1000, What::Stutter),
            event(9 * HOUR + 1100, What::Acted),
            event(9 * HOUR + 1200, What::Acted),
            event(9 * HOUR + 1200, What::Undone),
        ];
        let steps = band(&minutes, &events, midnight);
        assert_eq!(steps.len(), STEPS);
        assert_eq!(steps.iter().filter(|s| s.memory.is_some()).count(), 4);
        assert_eq!(clock(37), "09:15");
        assert_eq!(
            steps[37].text(),
            "Memory 95% full, stuttered once, helped twice"
        );
        assert_eq!(steps[36].text(), "Memory 50% full");
        assert_eq!(steps[0].text(), "Off or asleep");
        assert!(
            band(&minutes[..20], &events, midnight).is_empty(),
            "too early for a picture"
        );
    }
}
