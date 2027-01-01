//! The kinds of help that compete in the night. Each sees the same seconds and may only touch the loads of the lab.

use crate::{Hog, night::Second};
use headroom_core::{
    changes::{Laptop, Speed},
    foresee::{Foresight, Look},
    smooth::{Cause, Lookout},
};
use headroom_win::{Room, Windows};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Nobody helps.
    Nothing,
    /// The way Headroom does it today: when trouble lasts for three seconds or is felt.
    Rules,
    /// Help begins when the line of the last seconds leads there.
    Early,
    /// As above, and an app that grows gets a fence.
    Fence,
    /// As above, and the app in front goes first.
    Front,
    /// The rules of today, and what the app in front holds may not be pushed out.
    Shield,
}

impl Arm {
    pub fn word(self) -> &'static str {
        match self {
            Arm::Nothing => "nothing",
            Arm::Rules => "rules",
            Arm::Early => "early",
            Arm::Fence => "fence",
            Arm::Front => "front",
            Arm::Shield => "shield",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        use Arm::*;
        [Nothing, Rules, Early, Fence, Front, Shield]
            .into_iter()
            .find(|a| a.word() == word)
    }
}

/// Seconds without the danger before everything goes back.
const OVER: f64 = 20.0;

pub struct Helpers {
    arm: Arm,
    begun: Instant,
    lookout: Lookout,
    foresight: Foresight,
    slowed: Vec<(u32, u64, Speed)>,
    fenced: Vec<(u32, u64, Room)>,
    trimmed: Vec<u32>,
    shielded: Vec<(u32, u64, Room)>,
    last: f64,
}

impl Helpers {
    pub fn new() -> Self {
        Helpers {
            arm: Arm::Nothing,
            begun: Instant::now(),
            lookout: Lookout::default(),
            foresight: Foresight::default(),
            slowed: Vec::new(),
            fenced: Vec::new(),
            trimmed: Vec::new(),
            shielded: Vec::new(),
            last: 0.0,
        }
    }

    pub fn begin(&mut self, arm: Arm) {
        self.end();
        *self = Helpers::new();
        self.arm = arm;
    }

    /// Puts everything back.
    pub fn end(&mut self) {
        for (pid, started, speed) in self.slowed.drain(..) {
            let _ = Windows.set_speed(pid, started, speed);
        }
        for (pid, started, room) in self.fenced.drain(..).chain(self.shielded.drain(..)) {
            headroom_win::unfence(pid, started, room);
        }
        self.trimmed.clear();
    }

    fn slow(&mut self, hog: &Hog) {
        for part in headroom_win::parts(&hog.name).unwrap_or_default() {
            if self
                .slowed
                .iter()
                .any(|(p, s, _)| (*p, *s) == (part.pid, part.started))
            {
                continue;
            }
            if let Ok(Some(now)) = Windows.speed(part.pid, part.started)
                && let Ok(Some(())) = Windows.set_speed(part.pid, part.started, now.calmer())
            {
                self.slowed.push((part.pid, part.started, now));
            }
        }
    }

    fn trim(&mut self, hog: &Hog) {
        for part in headroom_win::parts(&hog.name).unwrap_or_default() {
            if !self.trimmed.contains(&part.pid) && headroom_win::trim(part.pid, part.started) {
                self.trimmed.push(part.pid);
            }
        }
    }

    /// Around what it holds now, so nobody has to move at once.
    fn fence(&mut self, hog: &Hog, holds_mb: f64) {
        for part in headroom_win::parts(&hog.name).unwrap_or_default() {
            if self.fenced.iter().any(|(p, ..)| *p == part.pid) {
                continue;
            }
            let most = (holds_mb.max(100.0) * 1_048_576.0) as u64;
            if let Some(room) = headroom_win::fence(part.pid, part.started, most) {
                self.fenced.push((part.pid, part.started, room));
            }
        }
    }

    /// Gives what it does at this moment, in one word for each kind.
    pub fn see(&mut self, second: &Second, grows: &[(String, f64, f64)], hogs: &[&Hog]) -> String {
        let now = self.begun.elapsed().as_secs_f64();
        let act = match self.arm {
            Arm::Nothing => return String::new(),
            Arm::Rules => self.lookout.see(now, &second.signs).act,
            Arm::Shield => {
                // Before it is short, because what was pushed out already has to come back first.
                if second.signs.free.is_some_and(|f| f < 0.25) {
                    self.shield(second.signs.size.unwrap_or(4 << 30) / 8);
                }
                self.lookout.see(now, &second.signs).act
            }
            Arm::Early | Arm::Fence | Arm::Front => {
                self.foresight.see(
                    now,
                    Look {
                        signs: second.signs,
                        room: Some((second.free_mb * 1_048_576.0) as u64),
                        promised: Some((second.promised_mb * 1_048_576.0) as u64),
                        heat: second.heat,
                    },
                );
                self.foresight.coming().first().map(|c| c.cause)
            }
        };
        if let Some(cause) = act {
            self.last = now;
            for hog in hogs {
                // The herald does nothing that holds anybody up.
                if hog.name == "zzherald" {
                    continue;
                }
                self.slow(hog);
                if cause == Cause::Memory {
                    let grown = grows.iter().find(|g| g.0 == hog.name);
                    match grown {
                        // Taking memory from an app that is using it only makes it ask again.
                        Some((_, _, holds)) if self.arm == Arm::Fence => self.fence(hog, *holds),
                        Some(_) if !matches!(self.arm, Arm::Rules | Arm::Shield) => {}
                        _ => self.trim(hog),
                    }
                }
            }
            if self.arm == Arm::Front {
                self.first();
            }
        } else if now - self.last > OVER && !(self.slowed.is_empty() && self.fenced.is_empty()) {
            self.end();
        }
        let mut words = Vec::new();
        if act.is_some() {
            words.push("acts");
        }
        if !self.slowed.is_empty() {
            words.push("slow");
        }
        if !self.fenced.is_empty() {
            words.push("fence");
        }
        if !self.trimmed.is_empty() {
            words.push("trim");
        }
        if !self.shielded.is_empty() {
            words.push("shield");
        }
        words.join("+")
    }

    /// Reserves what the app in front holds now, at most an eighth of the memory of this laptop.
    fn shield(&mut self, most: u64) {
        if !self.shielded.is_empty() {
            return;
        }
        for one in headroom_win::everything().unwrap_or_default() {
            if headroom_core::plain_name(&one.app) == "zzfront"
                && let Some(room) = headroom_win::shield(one.pid, one.started, one.memory.min(most))
            {
                self.shielded.push((one.pid, one.started, room));
            }
        }
    }

    /// The app in front gets the first turn.
    fn first(&mut self) {
        const ABOVE: u32 = 0x8000;
        for part in headroom_win::parts("zzfront").unwrap_or_default() {
            if self.slowed.iter().any(|(p, ..)| *p == part.pid) {
                continue;
            }
            if let Ok(Some(now)) = Windows.speed(part.pid, part.started) {
                let new = Speed {
                    priority: ABOVE,
                    ..now
                };
                if let Ok(Some(())) = Windows.set_speed(part.pid, part.started, new) {
                    self.slowed.push((part.pid, part.started, now));
                }
            }
        }
    }
}

impl Drop for Helpers {
    fn drop(&mut self) {
        self.end();
    }
}
