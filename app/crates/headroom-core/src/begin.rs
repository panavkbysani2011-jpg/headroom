//! The list for a new or a messy laptop: what matters, what is fine already, and what is worth a look. It only looks.
//! Every step says why it matters and leads to the place where the person decides.

use crate::{checkup::BatteryWear, diagnose::Place, size_text};

const GIB: u64 = 1 << 30;

/// What is known. `None` means it was not read yet, or Windows did not say, and then the step says so.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// Antivirus programs that are on.
    pub guards: Option<Vec<String>>,
    /// Windows waits for a restart to finish something.
    pub restart: Option<bool>,
    /// Seconds since the last real restart.
    pub uptime: Option<u64>,
    /// Devices that Windows cannot use.
    pub broken: Option<usize>,
    /// Startup apps that are on, and those whose program is gone.
    pub startup: Option<(usize, usize)>,
    /// Installed apps, and those not opened for 90 days.
    pub apps: Option<(usize, usize)>,
    /// Apps with a newer version. None until the person asked for it.
    pub updates: Option<usize>,
    /// Free and total bytes of the Windows drive.
    pub free: Option<(u64, u64)>,
    /// Windows settings on the page in Headroom that are on, and all of them.
    pub options: Option<(usize, usize)>,
    pub wear: Option<BatteryWear>,
    /// Desktop, documents and pictures are kept in a second place.
    pub copied: Option<bool>,
    pub helps: bool,
}

/// Where the button leads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Windows(Place),
    Startup,
    Programs,
    Space,
    /// Old temporary files.
    Clean,
    Options,
    Battery,
    Cooling,
    Autopilot,
    /// Windows that stopped answering, and what was overloaded.
    Frozen,
    Backup,
    Devices,
    Hands,
    Memory,
    Processor,
    Storage,
    Network,
    Apps,
    Crashes,
    Laptop,
    /// The check of the whole laptop.
    Whole,
    /// The day it got worse, and what came then.
    Since,
    /// What Headroom changed.
    Changes,
    Settings,
    Fix,
    /// Nothing to open: the text says what to do.
    Nowhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Fine,
    Look,
    /// Nothing can tell, so the person says when it is done.
    Yours,
    Reading,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// Stays the same in every version, because the ticks are kept by it.
    pub id: &'static str,
    pub title: &'static str,
    pub state: State,
    pub now: String,
    pub why: &'static str,
    pub button: &'static str,
    pub way: Way,
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {more}")
    }
}

fn of(known: Option<bool>) -> State {
    match known {
        None => State::Reading,
        Some(true) => State::Fine,
        Some(false) => State::Look,
    }
}

/// The steps in the order in which they are worth doing: what protects first, then what is felt, then the rest.
/// `ticked` are those the person has marked as done.
pub fn steps(known: &Known, ticked: &[String]) -> Vec<Step> {
    let mut list = Vec::new();
    let mut add = |id, title, state, now: String, why, button, way| {
        let done = ticked.iter().any(|t| t == id);
        list.push(Step {
            id,
            title,
            // A tick is the person's word. It counts for everything but what is still being read.
            state: if done && state != State::Reading {
                State::Fine
            } else {
                state
            },
            now,
            why,
            button,
            way,
        });
    };
    let reading = || "Reading".to_string();

    add(
        "protection",
        "Virus protection",
        of(known.guards.as_ref().map(|g| g.len() == 1)),
        match known.guards.as_deref() {
            None => reading(),
            Some([]) => "None is on".into(),
            Some([one]) => format!("{one} is on"),
            Some(all) => format!("{} are on, one is enough", all.len()),
        },
        "One program should guard this laptop. The one that comes with Windows is enough for most people.",
        "Open Windows Security",
        Way::Windows(Place::Security),
    );
    add(
        "updates",
        "Windows updates",
        match known.restart {
            None => State::Reading,
            Some(true) => State::Look,
            Some(false) => State::Yours,
        },
        match known.restart {
            None => reading(),
            Some(true) => "A restart is waiting to finish one".into(),
            Some(false) => "Look once whether some wait".into(),
        },
        "Updates close holes that others use, and often bring better drivers.",
        "Open Windows Update",
        Way::Windows(Place::Update),
    );
    add(
        "devices",
        "Parts and drivers",
        of(known.broken.map(|n| n == 0)),
        match known.broken {
            None => reading(),
            Some(0) => "Windows can use every part".into(),
            Some(n) => format!("{} not working", many(n, "part is", "parts are")),
        },
        "A part without its driver does nothing, or drains the battery.",
        "See the parts",
        Way::Devices,
    );
    add(
        "backup",
        "A second copy of your files",
        known.copied.map_or(State::Yours, |all| of(Some(all))),
        match known.copied {
            None => "Only you know whether there is one",
            Some(true) => "Your folders are kept in a second place",
            Some(false) => "Desktop, documents or pictures are only here",
        }
        .into(),
        "Drives fail without a warning. A copy on another drive or in the cloud is the only real protection.",
        "Open Windows Backup",
        Way::Backup,
    );
    add(
        "startup",
        "Apps that start with Windows",
        of(known.startup.map(|(on, gone)| on <= 6 && gone == 0)),
        match known.startup {
            None => reading(),
            Some((on, 0)) => many(on, "app starts by itself", "apps start by themselves"),
            Some((on, gone)) => format!(
                "{}, {}",
                many(on, "app starts", "apps start"),
                many(
                    gone,
                    "of a program that is gone",
                    "of programs that are gone"
                )
            ),
        },
        "Each one makes the start longer and takes memory all day.",
        "Choose which",
        Way::Startup,
    );
    add(
        "apps",
        "Apps you do not use",
        of(known.apps.map(|(_, old)| old == 0)),
        match known.apps {
            None => reading(),
            Some((all, 0)) => format!("{all} installed, none long unused"),
            Some((all, old)) => format!("{old} of {all} not opened for 90 days"),
        },
        "They take space, start helpers and need updates. New laptops often bring some you never asked for.",
        "Go through them",
        Way::Programs,
    );
    add(
        "newer",
        "Updates for your apps",
        match known.updates {
            Some(0) => State::Fine,
            Some(_) => State::Look,
            None => State::Yours,
        },
        match known.updates {
            Some(0) => "All are up to date".into(),
            Some(n) => format!("{} waiting", many(n, "is", "are")),
            None => "Not searched yet, because that asks the internet".into(),
        },
        "Old versions crash more often and have known holes.",
        "Search for updates",
        Way::Programs,
    );
    add(
        "space",
        "Free space",
        of(known
            .free
            .map(|(free, total)| free >= 20 * GIB && free * 10 >= total)),
        known
            .free
            .map_or_else(reading, |(free, _)| format!("{} free", size_text(free))),
        "Windows needs room for updates and for the times when memory is full.",
        "See what is large",
        Way::Space,
    );
    add(
        "settings",
        "Quieter Windows",
        match known.options {
            None => State::Reading,
            Some((0, _)) => State::Yours,
            Some(_) => State::Fine,
        },
        match known.options {
            None => reading(),
            Some((on, all)) => format!("{on} of {all} switched on"),
        },
        "Ads in the Start menu, suggestions, searches that go to the web: switch off what you do not want. Each goes back with one click.",
        "Look through them",
        Way::Options,
    );
    if let Some(share) = known.wear.as_ref().and_then(BatteryWear::share) {
        add(
            "battery",
            "Battery",
            of(Some(share >= 0.7)),
            format!("Still holds {:.0}% of what it did when new", share * 100.0),
            "Below about 70% a new battery gives back hours. A laptop that is always plugged in ages slower when it stops charging at 80%.",
            "See the battery",
            Way::Battery,
        );
    }
    add(
        "hands",
        "Screen, keys and touchpad",
        State::Yours,
        "Two minutes with your eyes and hands".into(),
        "A dead dot or a key that sticks is easiest to return in the first days. No program can see it.",
        "Test by hand",
        Way::Hands,
    );
    add(
        "cooling",
        "Cooling",
        State::Yours,
        "One minute, with the laptop on a table".into(),
        "Dust makes a laptop slow long before anyone thinks of dust. The check loads it for a minute and watches its speed.",
        "Check the cooling",
        Way::Cooling,
    );
    add(
        "autopilot",
        "Automatic help",
        of(Some(known.helps)),
        if known.helps { "On" } else { "Off" }.into(),
        "Slows busy apps in the background down when things get tight, by itself.",
        "Open Automatic help",
        Way::Autopilot,
    );
    if known.uptime.is_some_and(|s| s >= 8 * 86_400) {
        let days = known.uptime.unwrap_or(0) / 86_400;
        add(
            "restart",
            "A real restart",
            State::Look,
            format!("{days} days ago"),
            "Drivers and apps leave things behind. Shut down often does not count, only Restart does. Save your work, then: Start, Power, Restart.",
            "",
            Way::Nowhere,
        );
    }
    list
}

/// How many are fine, for the line at the top.
pub fn fine(steps: &[Step]) -> usize {
    steps.iter().filter(|s| s.state == State::Fine).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Known {
        Known {
            guards: Some(vec!["Microsoft Defender".into()]),
            restart: Some(false),
            uptime: Some(3600),
            broken: Some(0),
            startup: Some((4, 0)),
            apps: Some((60, 0)),
            updates: Some(0),
            free: Some((80 * GIB, 200 * GIB)),
            options: Some((3, 24)),
            wear: Some(BatteryWear {
                design: 100,
                full: 90,
                cycles: None,
            }),
            copied: None,
            helps: true,
        }
    }

    fn state(list: &[Step], id: &str) -> Option<State> {
        list.iter().find(|s| s.id == id).map(|s| s.state)
    }

    #[test]
    fn nothing_is_claimed_before_it_is_read() {
        let list = steps(&Known::default(), &["startup".into()]);
        for id in [
            "protection",
            "updates",
            "devices",
            "startup",
            "apps",
            "space",
        ] {
            assert_eq!(state(&list, id), Some(State::Reading), "{id}");
        }
        assert_eq!(state(&list, "battery"), None, "no battery, no step");
        assert_eq!(state(&list, "newer"), Some(State::Yours));
    }

    #[test]
    fn a_good_laptop_leaves_only_what_nobody_can_measure() {
        let list = steps(&good(), &[]);
        let open: Vec<&str> = { list.iter() }
            .filter(|s| s.state != State::Fine)
            .map(|s| s.id)
            .collect();
        assert_eq!(open, ["updates", "backup", "hands", "cooling"]);
        let ticked = open.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let list = steps(&good(), &ticked);
        assert_eq!(fine(&list), list.len());
    }

    #[test]
    fn a_messy_laptop_is_told_what_to_look_at() {
        let known = Known {
            guards: Some(vec!["One".into(), "Two".into()]),
            restart: Some(true),
            uptime: Some(20 * 86_400),
            broken: Some(2),
            startup: Some((14, 1)),
            apps: Some((90, 12)),
            free: Some((5 * GIB, 200 * GIB)),
            helps: false,
            ..good()
        };
        let list = steps(&known, &[]);
        for id in [
            "protection",
            "updates",
            "devices",
            "startup",
            "apps",
            "space",
            "restart",
        ] {
            assert_eq!(state(&list, id), Some(State::Look), "{id}");
        }
        let startup = list.iter().find(|s| s.id == "startup").expect("step");
        assert_eq!(startup.now, "14 apps start, 1 of a program that is gone");
    }

    #[test]
    fn every_step_has_its_own_name() {
        let list = steps(&good(), &[]);
        let mut ids: Vec<&str> = list.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), list.len());
    }
}
