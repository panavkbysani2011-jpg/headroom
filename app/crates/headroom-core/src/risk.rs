//! Asked every second: will this laptop lag in the next ten seconds? A small trained model answers. It was taught with
//! 68,175 measured seconds, most of them from sessions of invented people, and what it
//! says is corrected by what happens on this laptop.
//! It only gives a number and what worries it most. Others decide what to do.

use crate::{
    model::Forest,
    numbers::Number,
    smooth::{Cause, Signs},
};
use std::{collections::VecDeque, sync::OnceLock};

/// Seconds that the answer looks ahead.
pub const AHEAD: f64 = 10.0;
/// From here on something is done before it is felt. With planned trouble this was right in 50 of 100 cases and saw one in
/// three lags, on days with full memory in 64 of 100 and saw 84%, on all other days in 42 of 100 and saw 44%. There it
/// warns in 1 of 28 seconds. All of it on days and stories that the model had not seen.
pub const LIMIT: f64 = 0.3;
/// From here on it is worth telling.
pub const UNEASY: f64 = 0.15;
const SEEN: usize = 10;
/// Now, the change and the average of each, when memory is full, what the last half minute was like, and the openings.
const INPUTS: usize = SEEN * 3 + 1 + 8 + 2;
/// Where the last half minute begins among them.
const HALF: usize = SEEN * 3 + 1;
/// Seconds for the average and the change, and for the line that says when memory is full.
const SHORT: f64 = 5.0;
const LONG: f64 = 12.0;
/// The last half minute, and how far back an opening or a lag still counts.
const LATELY: f64 = 30.0;
const AGES: f64 = 60.0;
/// Milliseconds from which a person feels it: an answer, and the time between two pictures.
const FELT: (f64, f64) = (250.0, 120.0);
/// Seconds kept for the picture.
const SHOWN: f64 = 120.0;
/// How fast it learns from this laptop, and how far that may lead it away from what it was taught.
const RATE: f64 = 0.02;
const FAR: f64 = 1.5;
/// How fast it learns how far the taught model can be believed here at all, and how far that may go. On days that were
/// new to the model, this second number took the seconds with a warning from 41% to 12%, and
/// the right ones among them from 8% to 18%. On days like those it was taught with, it changed next to nothing.
const TRUST_RATE: f64 = RATE / 10.0;
const TRUST: (f64, f64) = (-0.8, 1.0);
/// The kind of the number that is kept.
const KIND: &str = "risk";
/// Grows with each new teaching. What was learned about the mistakes of an older model does not fit the new one.
const SCHOOL: f64 = 3.0;

/// Which inputs belong together: what is seen, and its places in the last half minute.
const GROUPS: [(Cause, &[usize], &[usize]); 3] = [
    (Cause::Memory, &[2, 3, 7], &[4, 5, 6]),
    (Cause::Drive, &[4, 5], &[3]),
    (Cause::Processor, &[0, 1, 6], &[2]),
];

struct Taught {
    forest: Forest,
    sure: (f64, f64),
    calm: [f32; INPUTS],
}

impl Taught {
    fn parse(text: &str) -> Option<Self> {
        // Some tools change the ends of lines on Windows. The numbers are the same then.
        let text = text.replace('\r', "");
        let parts: Vec<&str> = text.split("--\n").collect();
        let [sure, calm, forest] = parts[..] else {
            return None;
        };
        let (a, b) = sure.trim().split_once(' ')?;
        let calm: Vec<f32> = { calm.split_whitespace().map(str::parse) }
            .collect::<Result<_, _>>()
            .ok()?;
        Some(Taught {
            forest: Forest::read(forest)?,
            sure: (a.parse().ok()?, b.parse().ok()?),
            calm: calm.try_into().ok()?,
        })
    }

    /// As logarithm of the odds, so that the correction of this laptop can be added.
    fn odds(&self, inputs: &[f32; INPUTS]) -> f64 {
        self.sure.0 + self.sure.1 * f64::from(self.forest.answer(inputs))
    }
}

fn taught() -> Option<&'static Taught> {
    static TAUGHT: OnceLock<Option<Taught>> = OnceLock::new();
    TAUGHT
        .get_or_init(|| Taught::parse(include_str!("risk.txt")))
        .as_ref()
}

fn share(odds: f64) -> f64 {
    1.0 / (1.0 + (-odds).exp())
}

/// What the model says now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answer {
    /// 0 to 1.
    pub chance: f64,
    /// What worries it most, and how much of its worry that is, 0 to 1. None if nothing does.
    pub because: Option<(Cause, f64)>,
}

/// An answer that is not judged yet.
#[derive(Debug)]
struct Open {
    at: f64,
    /// What the model was taught to say, and what was said here.
    taught: f64,
    odds: f64,
    /// Something was done in the meantime, so what followed says nothing about the answer.
    spoiled: bool,
}

#[derive(Debug, Default)]
pub struct Risk {
    /// Seconds and what was seen, the newest last.
    past: VecDeque<(f64, [f64; SEEN])>,
    /// When the person opened an app in the last minute.
    opened: Vec<f64>,
    open: VecDeque<Open>,
    shown: VecDeque<(f64, f64)>,
    /// What this laptop taught it, added to every answer.
    pub shift: f64,
    /// How much more or less than taught the model is believed here. 0 is as taught.
    pub trust: f64,
    /// Answers from the limit on that were judged here, and how many of them were right.
    pub warned: (f64, f64),
    pub now: Answer,
}

fn slope(points: &[(f64, f64)]) -> f64 {
    let count = points.len() as f64;
    let middle = points.iter().map(|p| p.0).sum::<f64>() / count;
    let mean = points.iter().map(|p| p.1).sum::<f64>() / count;
    let spread: f64 = points.iter().map(|p| (p.0 - middle).powi(2)).sum();
    if spread <= 0.0 {
        return 0.0;
    }
    let rise: f64 = points.iter().map(|p| (p.0 - middle) * (p.1 - mean)).sum();
    rise / spread
}

/// What the last half minute was like: the worst of what is felt, how long the worst queues were, how far memory fell,
/// and how long ago something was felt.
fn half_minute(past: &VecDeque<(f64, [f64; SEEN])>, now: f64, last: &[f64; SEEN]) -> [f64; 8] {
    let some = || past.iter().filter(move |(t, _)| *t >= now - LATELY - 0.01);
    let most = |place: usize| some().map(|(_, v)| v[place]).fold(f64::MIN, f64::max);
    let least = some().map(|(_, v)| v[3]).fold(f64::MAX, f64::min);
    let fetched = some().map(|(_, v)| v[2]).sum::<f64>() / some().count().max(1) as f64;
    let felt = |v: &[f64; SEEN]| v[8] >= FELT.0.ln_1p() || v[9] >= FELT.1.ln_1p();
    let ago = some().rfind(|(_, v)| felt(v));
    let ago = ago.map_or(AGES, |(t, _)| now - t);
    [
        most(8),
        most(9),
        most(1),
        most(5),
        fetched,
        least,
        most(3) - last[3],
        ago.min(AGES),
    ]
}

/// Seconds since an app was opened, and how many were opened in half a minute.
fn openings(opened: &[f64], now: f64) -> [f64; 2] {
    let known = || opened.iter().filter(move |t| **t <= now);
    let since = known().map(|t| now - t).fold(AGES, f64::min);
    let many = known().filter(|t| **t >= now - LATELY).count();
    [since, many as f64]
}

fn inputs(past: &VecDeque<(f64, [f64; SEEN])>, opened: &[f64]) -> Option<[f32; INPUTS]> {
    let (now, last) = past.back()?;
    let line = |place: usize, seconds: f64| -> Vec<(f64, f64)> {
        let from = now - seconds - 0.01;
        let some = past.iter().filter(|(t, _)| *t >= from);
        some.map(|(t, v)| (*t, v[place])).collect()
    };
    let mut all = [0.0; INPUTS];
    for place in 0..SEEN {
        let short = line(place, SHORT);
        all[place] = last[place] as f32;
        all[SEEN + place] = slope(&short) as f32;
        let mean = short.iter().map(|p| p.1).sum::<f64>() / short.len() as f64;
        all[2 * SEEN + place] = mean as f32;
    }
    let fall = -slope(&line(3, LONG));
    all[3 * SEEN] = if fall > 1e-4 {
        ((last[3] - 0.07).max(0.0) / fall).min(60.0) as f32
    } else {
        60.0
    };
    let more = { half_minute(past, *now, last).into_iter() }.chain(openings(opened, *now));
    for (to, from) in all[HALF..].iter_mut().zip(more) {
        *to = from as f32;
    }
    Some(all)
}

impl Risk {
    pub fn from_numbers(all: &[Number]) -> Self {
        let find = |a: &str| all.iter().find(|n| n.a == a).map_or(0.0, |n| n.value);
        if find("school") != SCHOOL {
            return Risk::default();
        }
        Risk {
            shift: find("shift").clamp(-FAR, FAR),
            trust: find("trust").clamp(TRUST.0, TRUST.1),
            warned: (find("right"), find("warned")),
            ..Risk::default()
        }
    }

    pub fn numbers(&self, clock: u64) -> Vec<Number> {
        let one = |a: &str, value: f64| Number {
            kind: KIND.into(),
            a: a.into(),
            b: String::new(),
            value,
            at: clock,
        };
        vec![
            one("shift", self.shift),
            one("trust", self.trust),
            one("right", self.warned.0),
            one("warned", self.warned.1),
            one("school", SCHOOL),
        ]
    }

    /// What was taught, corrected by what this laptop showed.
    fn here(&self, taught: f64) -> f64 {
        taught * (1.0 + self.trust) + self.shift
    }

    /// After a pause the past says nothing about now. What was learned stays.
    pub fn restart(&mut self) {
        self.past.clear();
        self.opened.clear();
        self.open.clear();
        self.shown.clear();
        self.now = Answer::default();
    }

    /// The person opened an app, on the same clock as `see`.
    pub fn opened(&mut self, at: f64) {
        self.opened.retain(|t| at - t <= AGES);
        self.opened.push(at);
    }

    /// One look. `promised` is the share of what Windows can promise that is promised, `lag` whether a person feels
    /// something now, `helped` whether Headroom changes something at the moment.
    pub fn see(
        &mut self,
        now: f64,
        signs: &Signs,
        promised: Option<f64>,
        (lag, helped): (bool, bool),
    ) -> Answer {
        self.judge(now, lag, helped);
        let before = self.past.back().map_or([0.0; SEEN], |(_, v)| *v);
        let log = |value: Option<f64>| value.map(|v| v.max(0.0).ln_1p());
        // A tenth of 32 GB is plenty, a tenth of 4 GB is not. It was taught on 8 GB, so shares are made to fit that.
        let size = signs
            .size
            .map_or(1.0, |s| (s as f64 / 8.4e9).clamp(0.4, 1.5));
        let free = signs.free.map(|f| (f * size).min(1.0));
        let seen = [
            signs.busy,
            log(signs.queue),
            log(signs.fetched),
            free,
            signs.drive.map(|d| d.0),
            log(signs.drive.map(|d| d.1)),
            signs.limit,
            promised,
            log(signs.answer),
            log(signs.gap),
        ];
        let mut row = before;
        for (to, from) in row.iter_mut().zip(seen) {
            // What Windows did not say stays what it was, as when it was taught.
            *to = from.filter(|v| v.is_finite()).unwrap_or(*to);
        }
        self.past.push_back((now, row));
        while { self.past.front() }.is_some_and(|(t, _)| now - t > LATELY + 1.0) {
            self.past.pop_front();
        }
        self.now = Answer::default();
        if let Some((model, all)) = taught().zip(inputs(&self.past, &self.opened))
            && self.past.len() >= 3
        {
            let taught = model.odds(&all);
            let odds = self.here(taught);
            self.now = Answer {
                chance: share(odds),
                because: self.because(model, &all, odds),
            };
            self.open.push_back(Open {
                at: now,
                taught,
                odds,
                spoiled: helped,
            });
        }
        self.shown.push_back((now, self.now.chance));
        while { self.shown.front() }.is_some_and(|(t, _)| now - t > SHOWN) {
            self.shown.pop_front();
        }
        self.now
    }

    /// Puts in what is usual on a quiet laptop, group by group. Where the worry falls most, there it comes from.
    fn because(&self, model: &Taught, all: &[f32; INPUTS], odds: f64) -> Option<(Cause, f64)> {
        let falls = GROUPS.map(|(cause, places, lately)| {
            let mut calm = *all;
            for place in places {
                for part in 0..3 {
                    calm[part * SEEN + place] = model.calm[part * SEEN + place];
                }
            }
            for place in lately {
                calm[HALF + place] = model.calm[HALF + place];
            }
            if cause == Cause::Memory {
                calm[3 * SEEN] = model.calm[3 * SEEN];
            }
            let less = self.here(model.odds(&calm));
            (cause, (share(odds) - share(less)).max(0.0))
        });
        let total: f64 = falls.iter().map(|f| f.1).sum();
        let most = falls.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        (most.1 > 0.01).then(|| (most.0, most.1 / total))
    }

    /// Answers whose ten seconds are over are compared with what happened.
    fn judge(&mut self, now: f64, lag: bool, helped: bool) {
        for open in &mut self.open {
            open.spoiled |= helped;
        }
        let mut done = Vec::new();
        self.open.retain(|open| {
            let over = lag || now - open.at >= AHEAD;
            if over && !open.spoiled {
                done.push((open.taught, open.odds, lag && now - open.at <= AHEAD));
            }
            !over
        });
        for (taught, odds, came) in done {
            let said = share(odds);
            let came = f64::from(u8::from(came));
            // One second says little, and seconds that follow each other say nearly the same.
            let wrong = came - said;
            self.shift = (self.shift + RATE * wrong).clamp(-FAR, FAR);
            let trust = self.trust + TRUST_RATE * wrong * taught.clamp(-5.0, 5.0);
            self.trust = trust.clamp(TRUST.0, TRUST.1);
            if said >= LIMIT {
                self.warned.0 += came;
                self.warned.1 += 1.0;
            }
        }
    }

    /// The last two minutes, seconds ago (0 is now, the past is negative) and the chance.
    pub fn picture(&self) -> Vec<(f64, f64)> {
        let now = self.shown.back().map_or(0.0, |(t, _)| *t);
        self.shown.iter().map(|(t, c)| (t - now, *c)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_line_ends_change_nothing() {
        let text = include_str!("risk.txt").replace('\r', "");
        assert!(Taught::parse(&text).is_some());
        assert!(Taught::parse(&text.replace('\n', "\r\n")).is_some());
    }

    #[test]
    fn the_app_gives_the_same_answers_as_the_teacher() {
        let model = taught().expect("reads");
        let mut asked = 0;
        for line in include_str!("risk-check.txt").lines() {
            let all: Vec<f64> = { line.split(' ').map(str::parse) }
                .collect::<Result<_, _>>()
                .expect("numbers");
            let (answer, all) = all.split_last().expect("some");
            let all: Vec<f32> = all.iter().map(|v| *v as f32).collect();
            let said = share(model.odds(&all.try_into().expect("all inputs")));
            assert!((said - answer).abs() < 1e-3, "{said} and not {answer}");
            asked += 1;
        }
        assert_eq!(asked, 40);
    }

    fn quiet() -> Signs {
        Signs {
            busy: Some(0.05),
            queue: Some(0.0),
            fetched: Some(5.0),
            free: Some(0.45),
            size: Some(8_400_000_000),
            drive: Some((0.01, 0.01)),
            main_drive: true,
            limit: Some(1.0),
            answer: Some(0.2),
            gap: Some(17.0),
        }
    }

    #[test]
    fn a_quiet_laptop_does_not_worry_it_and_a_full_one_does() {
        let mut risk = Risk::default();
        for second in 0..30 {
            risk.see(f64::from(second), &quiet(), Some(0.5), (false, false));
        }
        assert!(risk.now.chance < 0.15, "{:?}", risk.now);
        let calm = risk.now.chance;
        for second in 30..60 {
            let full = Signs {
                free: Some((0.45 - f64::from(second - 30) * 0.02).max(0.03)),
                fetched: Some(3000.0),
                drive: Some((0.6, 1.5)),
                ..quiet()
            };
            risk.see(f64::from(second), &full, Some(0.93), (false, false));
        }
        assert!(risk.now.chance > calm * 3.0, "{:?}", risk.now);
        assert_eq!(risk.now.because.map(|b| b.0), Some(Cause::Memory));
        assert_eq!(risk.picture().last(), Some(&(0.0, risk.now.chance)));
    }

    #[test]
    fn it_learns_from_this_laptop_but_never_forgets_its_school() {
        let run = |lag: bool, helped: bool| {
            let mut risk = Risk::default();
            for second in 0..20_000 {
                let felt = lag && second % 5 == 0;
                risk.see(f64::from(second), &quiet(), Some(0.5), (felt, helped));
            }
            risk
        };
        assert!(run(false, false).shift < 0.0, "nothing ever happens here");
        assert!(
            run(true, false).shift > 0.5,
            "it happens more than it thought"
        );
        assert!(run(true, false).shift <= FAR);
        let trust = run(true, false).trust;
        assert!(
            (TRUST.0..0.0).contains(&trust),
            "a model that calls this quiet is believed less: {trust}"
        );
        assert_eq!(
            run(true, true).shift,
            0.0,
            "help hides what would have been"
        );
        let one = run(true, false);
        let again = Risk::from_numbers(&one.numbers(7));
        assert_eq!((again.shift, again.warned), (one.shift, one.warned));
        assert_eq!(again.trust, one.trust);
        let mut old = one.numbers(7);
        old.retain(|n| n.a != "school");
        assert_eq!(
            Risk::from_numbers(&old).shift,
            0.0,
            "a new model starts anew"
        );
    }

    #[test]
    fn the_last_half_minute_and_the_openings_are_counted_as_when_it_was_taught() {
        let row = |free: f64, answer: f64| {
            let mut row = [0.0; SEEN];
            (row[3], row[8]) = (free, f64::ln_1p(answer));
            row
        };
        // The first one is too long ago.
        let past: VecDeque<_> = [
            (0.0, row(0.9, 900.0)),
            (20.0, row(0.5, 300.0)),
            (30.0, row(0.1, 10.0)),
            (40.0, row(0.2, 10.0)),
        ]
        .into();
        let half = half_minute(&past, 40.0, &past[3].1);
        assert!((half[0] - f64::ln_1p(300.0)).abs() < 1e-9);
        assert_eq!((half[5], half[7]), (0.1, 20.0));
        assert!((half[6] - 0.3).abs() < 1e-9, "memory fell by this much");
        assert_eq!(openings(&[], 40.0), [60.0, 0.0]);
        assert_eq!(openings(&[5.0, 15.0, 38.0, 41.0], 40.0), [2.0, 2.0]);
        assert_eq!(inputs(&past, &[38.0]).expect("some")[INPUTS - 2], 2.0);
    }

    #[test]
    fn without_an_answer_from_windows_it_stays_calm() {
        let mut risk = Risk::default();
        for second in 0..10 {
            risk.see(f64::from(second), &Signs::default(), None, (false, false));
        }
        assert!(risk.now.chance.is_finite());
    }
}
