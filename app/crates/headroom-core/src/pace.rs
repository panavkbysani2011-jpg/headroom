//! Why the processor runs at the speed it runs. One word and one sentence that hold for this moment.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pace {
    /// Share of the processor that is busy.
    pub busy: Option<f64>,
    /// Share of its normal speed.
    pub clock: Option<f64>,
    /// Below 1 the firmware of the laptop, or the cooling rules of Windows, hold it back.
    pub limit: Option<f64>,
    pub heat_limit: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    Resting,
    Normal,
    Full,
    Heat,
    Firmware,
    /// It has much to do and still runs slowly, and Windows does not say why.
    Slow,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::Resting => "Mostly free",
            Why::Normal => "Working",
            Why::Full => "Full speed",
            Why::Heat | Why::Firmware => "Held back",
            Why::Slow => "Slower than normal",
        }
    }

    pub fn sentence(self) -> &'static str {
        match self {
            Why::Resting => "It has little to do right now. That is good.",
            Why::Normal => "It has work to do, and nothing holds it back.",
            Why::Full => "It runs faster than its normal speed because there is much to do.",
            Why::Heat => {
                "It is too hot, so Windows slows it down. Lift the laptop off soft things and let the air out."
            }
            Why::Firmware => {
                "The laptop itself slows it down, because of heat, the charger or a weak battery. Use the charger that came with it."
            }
            Why::Slow => {
                "It has much to do but runs below its normal speed. A small charger, the power mode or heat can be the reason."
            }
        }
    }
}

pub fn why(pace: &Pace) -> Option<Why> {
    let busy = pace.busy?;
    // One percent below full is only rounding.
    let held = |limit: Option<f64>| limit.is_some_and(|l| l < 0.97);
    Some(if held(pace.heat_limit) {
        Why::Heat
    } else if held(pace.limit) {
        Why::Firmware
    } else if busy < 0.3 {
        Why::Resting
    } else {
        match pace.clock {
            Some(clock) if clock > 1.05 => Why::Full,
            Some(clock) if clock < 0.8 && busy > 0.7 => Why::Slow,
            _ => Why::Normal,
        }
    })
}

/// One core that is full while the others rest: one app that cannot share its work.
pub fn one_full(cores: &[f64]) -> bool {
    let full = cores.iter().filter(|c| **c >= 0.95).count();
    let average = cores.iter().sum::<f64>() / cores.len().max(1) as f64;
    cores.len() >= 4 && full == 1 && average < 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_fits_the_readings() {
        let pace = |busy, clock, limit, heat| {
            why(&Pace {
                busy: Some(busy),
                clock: Some(clock),
                limit: Some(limit),
                heat_limit: Some(heat),
            })
        };
        assert_eq!(pace(0.1, 0.4, 1.0, 1.0), Some(Why::Resting));
        assert_eq!(pace(0.9, 2.1, 1.0, 1.0), Some(Why::Full));
        assert_eq!(pace(0.9, 1.0, 1.0, 1.0), Some(Why::Normal));
        assert_eq!(pace(0.9, 0.5, 1.0, 1.0), Some(Why::Slow));
        assert_eq!(pace(0.1, 0.4, 0.6, 1.0), Some(Why::Firmware));
        assert_eq!(pace(0.9, 0.4, 0.6, 0.5), Some(Why::Heat));
        assert_eq!(why(&Pace::default()), None);
    }

    #[test]
    fn one_full_core_is_noticed() {
        assert!(one_full(&[0.99, 0.1, 0.2, 0.1]));
        assert!(!one_full(&[0.99, 0.97, 0.2, 0.1]));
        assert!(!one_full(&[0.5, 0.1, 0.2, 0.1]));
    }
}
