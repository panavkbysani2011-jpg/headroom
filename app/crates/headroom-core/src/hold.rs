//! Keeps memory free for as long as Headroom runs, not only for the half minute after a click.
//!
//! Measured on a real laptop: what comes free is taken back within a minute, mostly by browsers nobody uses. Clearing every
//! ten seconds gave no more than once a minute and cost twice the work, and a ceiling for each app made it worse. So it
//! clears once in a while, looks how much of it lasted, and finds its own pace from that. An app that takes its memory
//! back at once really uses it and is left alone for a while.

use std::collections::HashMap;

/// Seconds between two times: at the beginning, at least and at most.
const FIRST: f64 = 90.0;
const SHORTEST: f64 = 60.0;
const LONGEST: f64 = 1200.0;
/// Seconds after which what came free is counted. Before that it still changes a lot.
const SETTLED: f64 = 8.0;
/// Trouble this soon after a clearing may come from it.
const BLAMED: f64 = 20.0;
/// Less than this is not worth the work.
const LITTLE: u64 = 80 << 20;
/// What one app has to take back to count, and how long it is left alone the first time.
const TOOK: u64 = 16 << 20;
const SPARED: f64 = 300.0;

#[derive(Debug)]
struct Round {
    at: f64,
    before: u64,
    after: Option<u64>,
    /// What each app held just before and just after.
    apps: HashMap<String, (u64, u64)>,
    hurt: bool,
}

#[derive(Debug)]
pub struct Hold {
    wait: f64,
    next: f64,
    round: Option<Round>,
    /// The person pressed "Free memory", so more is kept free from then on.
    asked: bool,
    /// Until when an app is left alone, and for how long that was.
    spared: HashMap<String, (f64, f64)>,
}

impl Default for Hold {
    fn default() -> Hold {
        Hold {
            wait: FIRST,
            next: 0.0,
            round: None,
            asked: false,
            spared: HashMap::new(),
        }
    }
}

/// How much should stay free. A large laptop does not need a fifth of its memory empty.
pub fn wanted(total: u64, asked: bool) -> u64 {
    if asked {
        (total * 35 / 100).min(4 << 30)
    } else {
        (total * 22 / 100).min(3 << 30)
    }
}

impl Hold {
    pub fn ask(&mut self, now: f64) {
        self.asked = true;
        self.wait = FIRST;
        // The click has just cleared everything.
        self.next = now + SHORTEST;
        self.round = None;
    }

    /// The names whose memory has to be read to judge the last time, once its wait is over.
    pub fn to_judge(&self, now: f64) -> Option<Vec<String>> {
        let round = self.round.as_ref().filter(|_| now >= self.next)?;
        Some(round.apps.keys().cloned().collect())
    }

    /// The wait is over: how much is left of it decides how soon it is worth it again.
    pub fn judge(&mut self, now: f64, free: u64, holds: &HashMap<String, u64>) {
        let Some(round) = self.round.take() else {
            return;
        };
        for (app, (before, after)) in &round.apps {
            let gave = before.saturating_sub(*after);
            let back = holds.get(app).unwrap_or(after).saturating_sub(*after);
            if gave >= TOOK && back * 10 >= gave * 7 {
                let last = self.spared.get(app).map_or(SPARED / 2.0, |(_, time)| *time);
                let time = (last * 2.0).min(3600.0);
                self.spared.insert(app.clone(), (now + time, time));
            } else if gave >= TOOK {
                self.spared.remove(app);
            }
        }
        let gained = round.after.unwrap_or(round.before);
        let gained = gained.saturating_sub(round.before);
        let lasts = free.saturating_sub(round.before) as f64 / gained.max(1) as f64;
        let factor = if round.hurt || gained < LITTLE {
            3.0
        } else if lasts < 0.15 {
            1.6
        } else if lasts > 0.4 {
            0.7
        } else {
            1.0
        };
        self.wait = (self.wait * factor).clamp(SHORTEST, LONGEST);
        self.next = round.at + self.wait;
    }

    pub fn due(&self, now: f64, free: u64, total: u64) -> bool {
        self.round.is_none() && now >= self.next && free < wanted(total, self.asked)
    }

    /// Apps that took theirs back at once the last time.
    pub fn spared(&self, now: f64) -> Vec<String> {
        let still = self.spared.iter().filter(|(_, (until, _))| *until > now);
        still.map(|(app, _)| app.clone()).collect()
    }

    pub fn begun(&mut self, now: f64, free: u64) {
        self.next = now + self.wait;
        self.round = Some(Round {
            at: now,
            before: free,
            after: None,
            apps: HashMap::new(),
            hurt: false,
        });
    }

    /// What each app held just before and just after.
    pub fn gave(&mut self, apps: HashMap<String, (u64, u64)>) {
        if let Some(round) = &mut self.round {
            round.apps = apps;
        }
    }

    /// What came free, told once.
    pub fn settled(&mut self, now: f64, free: u64) -> Option<u64> {
        let round = self.round.as_mut()?;
        if round.after.is_some() || now - round.at < SETTLED {
            return None;
        }
        round.after = Some(free);
        Some(free.saturating_sub(round.before))
    }

    /// The laptop stuttered. If that came right after a clearing, the next one waits much longer.
    pub fn felt(&mut self, now: f64) {
        if let Some(round) = self.round.as_mut().filter(|r| now - r.at < BLAMED) {
            round.hurt = true;
        }
    }
}

/// Browsers by their file names. They hold the most, take it back the soonest, and nothing is lost while they sleep.
pub const BROWSERS: [&str; 8] = [
    "arc", "brave", "chrome", "firefox", "msedge", "opera", "vivaldi", "zen",
];

/// Seconds without a look after which a browser may sleep.
pub const SLEEPY: f64 = 600.0;

/// A browser that nobody looks at, that loads nothing and does nothing. A download or a page that works keeps it awake.
pub fn may_sleep(app: &str, away: f64, processor: f64, traffic: f64) -> bool {
    BROWSERS.contains(&app) && away >= SLEEPY && processor < 0.03 && traffic < 100e3
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;

    fn after_one(before: u64, after: u64, later: u64, hurt: bool) -> f64 {
        let mut hold = Hold::default();
        hold.begun(0.0, before);
        if hurt {
            hold.felt(5.0);
        }
        assert_eq!(hold.settled(3.0, after), None, "too early to count");
        assert_eq!(hold.settled(9.0, after), Some(after.saturating_sub(before)));
        assert_eq!(hold.settled(10.0, after), None, "told once");
        assert_eq!(hold.to_judge(50.0), None);
        assert!(hold.to_judge(90.0).is_some());
        hold.judge(90.0, later, &HashMap::new());
        hold.wait
    }

    #[test]
    fn it_finds_its_own_pace() {
        assert!(after_one(GB, GB + 700 * MB, GB + 400 * MB, false) < FIRST);
        assert!(after_one(GB, GB + 700 * MB, GB + 20 * MB, false) > FIRST);
        assert!(after_one(GB, GB + 10 * MB, GB + 10 * MB, false) > 2.0 * FIRST);
        assert!(after_one(GB, GB + 700 * MB, GB + 600 * MB, true) > 2.0 * FIRST);
        assert_eq!(after_one(GB, GB - 5 * MB, GB, false), 3.0 * FIRST);
    }

    #[test]
    fn it_goes_on_until_the_end_and_never_hurries() {
        let mut hold = Hold::default();
        let (mut times, mut last) = (0, -SHORTEST);
        for second in 0..36_000 {
            let now = f64::from(second);
            // Half of it lasts, so it is worth it each time.
            let free = if now - last < 30.0 {
                2 * GB
            } else {
                GB + 500 * MB
            };
            if hold.to_judge(now).is_some() {
                hold.judge(now, free, &HashMap::new());
            }
            hold.settled(now, free);
            if hold.due(now, GB, 8 * GB) {
                assert!(now - last >= SHORTEST);
                hold.begun(now, GB);
                (times, last) = (times + 1, now);
            }
        }
        assert!(times > 500, "{times}");
    }

    #[test]
    fn it_rests_while_enough_is_free() {
        let mut hold = Hold::default();
        assert!(hold.due(0.0, GB, 8 * GB));
        assert!(!hold.due(0.0, 2 * GB, 8 * GB));
        assert!(!hold.due(0.0, 4 * GB, 32 * GB));
        hold.ask(0.0);
        assert!(!hold.due(30.0, 2 * GB, 8 * GB), "just cleared by the click");
        assert!(hold.due(70.0, 2 * GB, 8 * GB), "more is kept after a click");
    }

    #[test]
    fn what_takes_it_back_at_once_is_left_alone_longer_each_time() {
        let mut hold = Hold::default();
        let mut round = |now: f64, later: u64| {
            hold.begun(now, GB);
            hold.gave(HashMap::from([("chat".into(), (300 * MB, 50 * MB))]));
            hold.settled(now + 9.0, 2 * GB);
            hold.judge(
                now + 90.0,
                2 * GB,
                &HashMap::from([("chat".into(), later * MB)]),
            );
            (
                hold.spared(now + 91.0).len(),
                hold.spared(now + 90.0 + 400.0).len(),
            )
        };
        assert_eq!(round(0.0, 290), (1, 0));
        assert_eq!(round(1000.0, 290), (1, 1));
        assert_eq!(round(3000.0, 60), (0, 0));
    }

    #[test]
    fn only_a_quiet_browser_sleeps() {
        assert!(may_sleep("chrome", 700.0, 0.01, 0.0));
        assert!(!may_sleep("chrome", 500.0, 0.0, 0.0));
        assert!(!may_sleep("chrome", 700.0, 0.0, 2e6), "it downloads");
        assert!(!may_sleep("chrome", 700.0, 0.2, 0.0), "it works");
        assert!(!may_sleep("whatsapp", 9000.0, 0.0, 0.0));
    }
}
