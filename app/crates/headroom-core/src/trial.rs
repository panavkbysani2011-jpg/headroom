//! The blind test: does a person notice Calm when nobody tells them which run had it?

/// What a tester can answer, and what can be true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    First,
    Second,
    Same,
}

impl Pick {
    pub const ALL: [Pick; 3] = [Pick::First, Pick::Second, Pick::Same];

    pub fn word(self) -> &'static str {
        match self {
            Pick::First => "First",
            Pick::Second => "Second",
            Pick::Same => "No difference",
        }
    }
}

/// Whether Calm was on in the first and in the second run.
pub type Round = (bool, bool);

pub const ROUNDS: usize = 6;

/// Four real rounds and two where both runs are secretly the same, in an order nobody knows.
/// `random` gives any number.
pub fn rounds(mut random: impl FnMut() -> u64) -> [Round; ROUNDS] {
    let same = |r: u64| (r & 1 == 1, r & 1 == 1);
    let mut all = [
        (true, false),
        (true, false),
        (false, true),
        (false, true),
        same(random()),
        same(random()),
    ];
    for i in (1..all.len()).rev() {
        all.swap(i, (random() % (i as u64 + 1)) as usize);
    }
    all
}

/// The run that had Calm alone.
pub fn truth(round: Round) -> Pick {
    match round {
        (true, false) => Pick::First,
        (false, true) => Pick::Second,
        _ => Pick::Same,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done {
    pub round: Round,
    pub pick: Pick,
    /// Seconds the work took in the first and second run.
    pub seconds: (f64, f64),
}

impl Done {
    pub fn right(&self) -> bool {
        self.pick == truth(self.round)
    }

    pub fn truth_text(&self) -> &'static str {
        match self.round {
            (true, false) => "Headroom helped in the first run",
            (false, true) => "Headroom helped in the second run",
            (true, true) => "Both runs were the same, with help",
            (false, false) => "Both runs were the same, without help",
        }
    }
}

/// How often someone who only guesses gets at least this many right. Each guess is one of three.
pub fn by_luck(right: usize, of: usize) -> f64 {
    let ways = |k: usize| (0..k).fold(1.0, |all, i| all * (of - i) as f64 / (i + 1) as f64);
    (right..=of)
        .map(|k| ways(k) * (1.0f64 / 3.0).powi(k as i32) * (2.0f64 / 3.0).powi((of - k) as i32))
        .sum()
}

/// Average seconds with and without Calm.
pub fn averages(all: &[Done]) -> Option<(f64, f64)> {
    let runs = || {
        all.iter()
            .flat_map(|d| [(d.round.0, d.seconds.0), (d.round.1, d.seconds.1)])
    };
    let average = |calm| {
        let times: Vec<f64> = runs().filter(|r| r.0 == calm).map(|r| r.1).collect();
        (!times.is_empty()).then(|| times.iter().sum::<f64>() / times.len() as f64)
    };
    Some((average(true)?, average(false)?))
}

/// Title and explanation.
pub fn result(all: &[Done]) -> (String, String) {
    let (right, of) = (all.iter().filter(|d| d.right()).count(), all.len());
    let luck = by_luck(right, of);
    let title = format!("{right} of {of} right");
    let chance = match luck * 100.0 {
        p if p < 1.0 => "less than 1 time in 100".to_string(),
        p => format!("about {p:.0} times in 100"),
    };
    let meaning = if luck < 0.05 {
        "So this was probably more than luck: the difference could be felt."
    } else {
        "So this can easily be luck. It does not show that the difference could be felt."
    };
    let measured = averages(all).map_or_else(String::new, |(calm, usual)| {
        format!(" Measured: the work took {calm:.1} s with help and {usual:.1} s without.")
    });
    (
        title,
        format!("Someone who only guesses does this well {chance}. {meaning}{measured}"),
    )
}

/// First line of the saved table.
pub const HEADER: &str =
    "test,round,calm_in_first,calm_in_second,answer,right,first_seconds,second_seconds\r\n";

/// Lines for a spreadsheet. `test` is the moment it ended, in seconds since 1970. No names.
pub fn table(test: u64, all: &[Done]) -> String {
    let yes = |b| if b { "yes" } else { "no" };
    let lines = all.iter().zip(1..).map(|(d, n)| {
        format!(
            "{test},{n},{},{},{},{},{:.2},{:.2}\r\n",
            yes(d.round.0),
            yes(d.round.1),
            d.pick.word(),
            yes(d.right()),
            d.seconds.0,
            d.seconds.1
        )
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(round: Round, pick: Pick) -> Done {
        let time = |calm| if calm { 3.0 } else { 6.0 };
        Done {
            round,
            pick,
            seconds: (time(round.0), time(round.1)),
        }
    }

    #[test]
    fn every_order_is_fair() {
        let mut seed = 1u64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed >> 5
        };
        let mut first = [0; 3];
        for _ in 0..3000 {
            let all = rounds(&mut random);
            let count = |p| all.iter().filter(|r| truth(**r) == p).count();
            assert_eq!(Pick::ALL.map(count), [2, 2, 2]);
            let place = Pick::ALL.iter().position(|p| *p == truth(all[0]));
            first[place.expect("one of three")] += 1;
        }
        assert!(first.iter().all(|n| (900..1100).contains(n)), "{first:?}");
    }

    #[test]
    fn luck_is_worked_out_right() {
        assert!((by_luck(0, 6) - 1.0).abs() < 1e-9);
        assert!((by_luck(6, 6) - 1.0 / 729.0).abs() < 1e-9);
        assert!((by_luck(5, 6) - 13.0 / 729.0).abs() < 1e-9);
    }

    #[test]
    fn a_weak_result_is_not_praised() {
        let good = [
            done((true, false), Pick::First),
            done((false, true), Pick::Second),
            done((true, true), Pick::Same),
            done((false, false), Pick::Same),
            done((true, false), Pick::First),
            done((false, true), Pick::First),
        ];
        let (title, text) = result(&good);
        assert_eq!(title, "5 of 6 right");
        assert!(text.contains("probably more than luck"), "{text}");
        assert!(text.contains("3.0 s with help and 6.0 s without"), "{text}");
        let (title, text) = result(&good.map(|d| done(d.round, Pick::Same)));
        assert_eq!(title, "2 of 6 right");
        assert!(text.contains("easily be luck"), "{text}");
        assert_eq!(table(5, &good).lines().count(), 6);
        assert!(table(5, &good).starts_with("5,1,yes,no,First,yes,3.00,6.00\r\n"));
    }
}
