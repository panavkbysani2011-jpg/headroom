//! Games. Whoever plays never takes the hands off the keys, so help that waits for a pause comes too late or not at all.
//! Room is made when the game opens, while it loads anyway, and after that only when memory is really short.

use crate::{hold, letter::app_word};

/// Seconds a game must be in front first. A short look at another window is no new game.
const OPENED: f64 = 4.0;
/// Seconds between two times in the same game. Each one costs the apps behind it a little work.
const AGAIN: f64 = 900.0;
/// While playing, memory counts as short below this many times what Windows itself finds tight.
const SHORT: f64 = 1.6;

pub fn is_game(app: &str) -> bool {
    app_word(app) == "minecraft" || guarded(app)
}

/// Games that watch what other programs do to them. Headroom never touches them, not even when they are in the background:
/// slowing down or stopping one could look like cheating.
pub fn guarded(app: &str) -> bool {
    matches!(
        app_word(app),
        "roblox"
            | "valorant"
            | "league-of-legends"
            | "fortnite"
            | "gta"
            | "counter-strike"
            | "genshin-impact"
    )
}

/// When to make room for the game in front.
#[derive(Debug, Default)]
pub struct Room {
    /// The game in front and since when.
    front: Option<(String, f64)>,
    /// The game that got room last, and when.
    made: Option<(String, f64)>,
}

impl Room {
    /// `game` is the game in front, `free` and `total` are bytes of memory, `tight` is where Windows gets into trouble.
    pub fn due(&mut self, now: f64, game: Option<&str>, free: u64, total: u64, tight: f64) -> bool {
        let Some(game) = game else {
            self.front = None;
            return false;
        };
        let since = match &self.front {
            Some((app, since)) if app == game => *since,
            _ => now,
        };
        self.front = Some((game.into(), since));
        if now - since < OPENED {
            return false;
        }
        match &self.made {
            Some((app, at)) if app == game => now - at >= AGAIN && (free as f64) < tight * SHORT,
            _ => free < hold::wanted(total, false),
        }
    }

    pub fn done(&mut self, now: f64) {
        self.made = self.front.as_ref().map(|(app, _)| (app.clone(), now));
    }
}

/// A game that is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub app: String,
    pub seconds: f64,
    pub stutters: u32,
}

/// Counts how long a known game is played and how often it stutters. That is how a real laptop shows whether Headroom helps.
#[derive(Debug, Default)]
pub struct Session {
    now: Option<(Played, f64, f64)>,
}

/// Seconds without the game in front after which it counts as over, and what is too short to say anything.
const OVER: f64 = 120.0;
const LEAST: f64 = 60.0;

impl Session {
    pub fn stutter(&mut self) {
        if let Some((played, ..)) = &mut self.now {
            played.stutters += 1;
        }
    }

    /// `game` is the known game in front. Gives the one that has just ended.
    pub fn look(&mut self, now: f64, game: Option<&str>) -> Option<Played> {
        let same = |p: &Played| game == Some(p.app.as_str());
        if let Some((_, _, last)) = self.now.as_mut().filter(|(p, ..)| same(p)) {
            *last = now;
            return None;
        }
        let ended = self
            .now
            .take_if(|(_, _, last)| game.is_some() || now - *last >= OVER);
        if let Some(app) = game {
            let played = Played {
                app: app.into(),
                seconds: 0.0,
                stutters: 0,
            };
            self.now = Some((played, now, now));
        }
        let (mut played, began, last) = ended?;
        played.seconds = last - began;
        (played.seconds >= LEAST).then_some(played)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const TOTAL: u64 = 8 * GB;
    const TIGHT: f64 = 560e6;

    #[test]
    fn known_games_are_told_from_other_apps() {
        assert!(is_game("robloxplayerbeta") && guarded("robloxplayerbeta"));
        assert!(is_game("minecraft") && !guarded("minecraft"));
        for app in ["opera", "steam", "discord", "javaw", ""] {
            assert!(!is_game(app) && !guarded(app), "{app}");
        }
    }

    #[test]
    fn a_game_gets_room_when_it_opens_and_not_all_the_time() {
        let mut room = Room::default();
        let mut times = Vec::new();
        for second in 0..1_000 {
            let now = f64::from(second);
            if room.due(now, Some("game"), GB, TOTAL, TIGHT) {
                room.done(now);
                times.push(now);
            }
        }
        // One GB is little when it opens, but not short while it runs.
        assert_eq!(times, [OPENED]);
        assert!(room.due(1_000.0, Some("game"), GB / 2, TOTAL, TIGHT));
    }

    #[test]
    fn a_short_look_elsewhere_is_no_new_game() {
        let mut room = Room::default();
        assert!(!room.due(0.0, Some("game"), GB, TOTAL, TIGHT));
        assert!(room.due(5.0, Some("game"), GB, TOTAL, TIGHT));
        room.done(5.0);
        assert!(!room.due(20.0, None, GB, TOTAL, TIGHT));
        assert!(!room.due(30.0, Some("game"), GB / 4, TOTAL, TIGHT));
        assert!(!room.due(40.0, Some("game"), GB / 4, TOTAL, TIGHT));
        assert!(!room.due(50.0, Some("other"), GB, TOTAL, TIGHT));
        assert!(
            room.due(55.0, Some("other"), GB, TOTAL, TIGHT),
            "another game"
        );
    }

    #[test]
    fn a_game_is_counted_once_when_it_is_over() {
        let mut session = Session::default();
        session.stutter();
        assert_eq!(session.look(0.0, Some("game")), None);
        session.stutter();
        // A short look at a chat is part of it.
        assert_eq!(session.look(300.0, Some("game")), None);
        assert_eq!(session.look(360.0, None), None);
        session.stutter();
        assert_eq!(session.look(400.0, Some("game")), None);
        assert_eq!(session.look(500.0, None), None);
        let played = session.look(520.0, None).expect("it is over");
        assert_eq!((played.seconds, played.stutters), (400.0, 2));
        assert_eq!(session.look(900.0, None), None, "told once");
        // Too short to say anything.
        assert_eq!(session.look(1000.0, Some("game")), None);
        assert_eq!(session.look(1200.0, None), None);
    }

    #[test]
    fn nothing_happens_while_enough_is_free() {
        let mut room = Room::default();
        for second in 0..2_000 {
            assert!(!room.due(f64::from(second), Some("game"), 3 * GB, TOTAL, TIGHT));
        }
    }
}
