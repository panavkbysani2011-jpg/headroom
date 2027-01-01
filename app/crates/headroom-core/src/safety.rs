//! How well this laptop is protected. Only looked at: Headroom never switches a guard of Windows on or off. Each line
//! says what it means, and opens the page of Windows where the person decides.

use crate::{checkup::Level, deep::Detail, diagnose::Place};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    On,
    /// Windows writes it now, or it waits for its key to be saved.
    Halfway,
    Off,
    /// This laptop or this Windows does not offer it.
    NotOffered,
}

/// What Windows says. `None` means it did not say, and then nothing is claimed.
#[derive(Clone, Debug, Default)]
pub struct Guarding {
    /// Antivirus programs that are switched on.
    pub guards: Option<Vec<String>>,
    /// For the guard of Windows: watches all the time, days since its list was renewed, days since a quick scan, and
    /// whether other programs are kept from switching it off.
    pub watches: Option<bool>,
    pub list_age: Option<u32>,
    pub scan_age: Option<u32>,
    pub kept_on: Option<bool>,
    /// At home, in public, at work.
    pub walls: [Option<bool>; 3],
    /// Windows asks before a program changes the laptop.
    pub asks: Option<bool>,
    pub clean_start: Option<bool>,
    pub core: Option<bool>,
    /// Other computers may see and use this screen.
    pub remote: Option<bool>,
    /// Signs in by itself, without a password.
    pub signs_in: Option<bool>,
    pub guest: Option<bool>,
    /// The way of sharing files from the 1980s that has known holes.
    pub old_sharing: Option<bool>,
    pub lock: Option<Lock>,
    /// Folders that others in the network can open.
    pub shared: Option<usize>,
    /// Websites that a file of Windows sends somewhere else.
    pub redirected: Option<usize>,
    /// Build number of Windows, such as 26100.
    pub build: Option<u32>,
    pub paused: Option<bool>,
    pub restart: Option<bool>,
    /// Programs that let somebody else use this laptop, and that run now.
    pub helpers: Option<Vec<String>>,
    /// Programs that run from the folder for downloads or for temporary files, without a proven maker.
    pub odd: Option<Vec<String>>,
    /// Programs that run and whose maker is not proven, and how many were looked at.
    pub unproven: Option<(Vec<String>, usize)>,
}

const HELPERS: [(&str, &str); 10] = [
    ("anydesk", "AnyDesk"),
    ("teamviewer", "TeamViewer"),
    ("teamviewer_service", "TeamViewer"),
    ("rustdesk", "RustDesk"),
    ("supremo", "Supremo"),
    ("ultraviewer_desktop", "UltraViewer"),
    ("aeroadmin", "AeroAdmin"),
    ("quickassist", "Quick Assist"),
    ("winvnc", "VNC"),
    ("remoting_host", "Chrome Remote Desktop"),
];

/// Which of these running programs can show this screen to somebody else.
pub fn helpers(running: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for name in running {
        let name = crate::plain_name(name);
        if let Some((_, plain)) = HELPERS.iter().find(|(file, _)| *file == name)
            && !list.iter().any(|l| l == plain)
        {
            list.push((*plain).into());
        }
    }
    list
}

/// Counts the lines of the hosts file that send a name to a real address. Lines that block a name are harmless.
pub fn redirects(hosts: &str) -> usize {
    hosts
        .lines()
        .filter(|line| {
            let line = line.split('#').next().unwrap_or("");
            let mut words = line.split_whitespace();
            let Some(address) = words.next() else {
                return false;
            };
            let own = address.starts_with("127.") || ["0.0.0.0", "::1", "::"].contains(&address);
            !own && words.next().is_some()
        })
        .count()
}

fn names(all: &[String]) -> String {
    match all {
        [a, b, c, rest @ ..] if !rest.is_empty() => {
            format!("{a}, {b}, {c} and {} more", rest.len())
        }
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => all.concat(),
    }
}

/// One line for each guard, in the order in which they matter.
pub fn inspect(g: &Guarding) -> Vec<Detail> {
    use Level::{Danger, Good, Unknown, Warning};
    let mut all: Vec<Detail> = Vec::new();
    let mut add = |name, level, value: String, text: &str, place: Option<Place>| {
        all.push(Detail {
            name,
            value,
            text: text.into(),
            level,
            place: place.filter(|_| level != Good),
        });
    };
    let days = |n: u32| match n {
        0 => "Today".to_string(),
        1 => "Yesterday".into(),
        n => format!("{n} days ago"),
    };
    let security = Some(Place::Security);

    if let Some(guards) = &g.guards {
        let (level, value, text) = match guards.as_slice() {
            [] => (
                Danger,
                "None is on".into(),
                "Nothing stops a harmful program now. Switch on the one that comes with Windows.",
            ),
            [one] => (
                Good,
                one.clone(),
                "One is right. It checks files as they are opened.",
            ),
            many => (
                Warning,
                names(many),
                "Two guards check every file twice and get in each other's way. Keep one.",
            ),
        };
        add("Virus protection", level, value, text, security);
    }
    if let Some(on) = g.watches {
        let level = if on { Good } else { Danger };
        let text = if on {
            "Files are checked at the moment they are opened."
        } else {
            "The guard is there, but it does not watch. A harmful file would only be found by a scan."
        };
        add(
            "Watching all the time",
            level,
            if on { "On" } else { "Off" }.into(),
            text,
            security,
        );
    }
    if let Some(age) = g.list_age {
        let level = if age <= 7 { Good } else { Warning };
        let text = if age <= 7 {
            "New viruses appear every day, so the list has to be new."
        } else {
            "The guard does not know the newest viruses. Open Windows Security, Virus protection, and get the updates."
        };
        add("List of known viruses", level, days(age), text, security);
    }
    if let Some(age) = g.scan_age.filter(|a| *a < 10_000) {
        let level = if age <= 30 { Good } else { Warning };
        let text = if age <= 30 {
            "Windows looks through the usual hiding places."
        } else {
            "A quick scan takes a few minutes and can run while you work."
        };
        add("Last quick scan", level, days(age), text, security);
    }
    if let Some(on) = g.kept_on {
        let level = if on { Good } else { Warning };
        let text = if on {
            "Other programs cannot switch the guard off."
        } else {
            "A harmful program could switch the guard off first. Turn on Tamper Protection in the settings of virus protection."
        };
        add(
            "Guard is locked",
            level,
            if on { "Yes" } else { "No" }.into(),
            text,
            security,
        );
    }
    let public = g.walls[1] == Some(false);
    let good = g.walls.iter().all(|on| *on == Some(true));
    // "On" needs an answer for every kind of network, and one "off" is enough for the rest.
    if good || g.walls.contains(&Some(false)) {
        let (level, value, text) = if good {
            (
                Good,
                "On",
                "Others in the same network cannot reach into this laptop.",
            )
        } else if public {
            (
                Danger,
                "Off in public networks",
                "In a cafe, a school or a hotel, others can try to reach this laptop. Another security program may do this job, otherwise switch it on.",
            )
        } else {
            (
                Warning,
                "Partly off",
                "It is off for some networks. Another security program may do this job, otherwise switch it on.",
            )
        };
        add("Firewall", level, value.into(), text, security);
    }
    if let Some(on) = g.asks {
        let text = if on {
            "The question \"Do you want to allow this app\" comes before a program changes the laptop."
        } else {
            "Any program can change everything without a question. Press the Windows key, type UAC, and move the slider back to the usual place."
        };
        add(
            "Windows asks first",
            if on { Good } else { Danger },
            if on { "Yes" } else { "Never" }.into(),
            text,
            None,
        );
    }
    if let Some(build) = g.build {
        let good = build >= 22_000;
        add(
            "Windows gets security updates",
            if good { Good } else { Danger },
            if good { "Windows 11" } else { "Windows 10" }.into(),
            if good {
                "Microsoft still closes holes in it."
            } else {
                "Microsoft stopped the usual security updates for Windows 10 in October 2025. Look in Windows Update whether this laptop can take Windows 11, or sign up for the longer updates."
            },
            Some(Place::Update),
        );
    }
    if let Some(paused) = g.paused {
        let waits = g.restart == Some(true);
        let (level, value, text) = if paused {
            (
                Warning,
                "Paused",
                "Holes that are known stay open as long as updates are paused.",
            )
        } else if waits {
            (
                Warning,
                "A restart is waiting",
                "An update is only finished after a restart. Save your work, then: Start, Power, Restart.",
            )
        } else {
            (Good, "Running", "They come by themselves.")
        };
        add(
            "Windows updates",
            level,
            value.into(),
            text,
            Some(Place::Update),
        );
    }
    if let Some(lock) = g.lock {
        let (level, value, text) = match lock {
            Lock::On => (
                Good,
                "Locked",
                "A thief cannot read your files. Keep the recovery key in your Microsoft account or on paper.",
            ),
            Lock::Halfway => (
                Warning,
                "Not finished",
                "Windows has started to lock the drive, or waits until its key is saved. Open Settings, Privacy and security, Device encryption.",
            ),
            Lock::Off => (
                Warning,
                "Not locked",
                "Whoever takes the laptop can read the files with another computer. Turn on Device encryption, and save the recovery key first: without it, even you cannot get in.",
            ),
            Lock::NotOffered => (
                Unknown,
                "Not offered here",
                "This Windows does not lock the drive of this laptop. If it is stolen, the files can be read. Keep what is private in a folder that asks for its own password, such as the Personal Vault of OneDrive.",
            ),
        };
        add(
            "Drive locked against thieves",
            level,
            value.into(),
            text,
            None,
        );
    }
    if let Some(on) = g.signs_in {
        let text = if on {
            "Whoever opens the lid is in. Press the Windows key, type netplwiz, and tick that users must enter a password."
        } else {
            "Windows asks who you are."
        };
        add(
            "Signs in by itself",
            if on { Warning } else { Good },
            if on { "Yes" } else { "No" }.into(),
            text,
            None,
        );
    }
    if let Some(on) = g.clean_start {
        let text = if on {
            "Nothing can slip in before Windows starts."
        } else {
            "A harmful program could start before Windows. It is switched on in the firmware of the laptop. Ask somebody who knows it, and save the recovery key of the drive first."
        };
        add(
            "Secure Boot",
            if on { Good } else { Warning },
            if on { "On" } else { "Off" }.into(),
            text,
            None,
        );
    }
    if let Some(on) = g.core {
        let text = if on {
            "Harmful drivers cannot get into the core of Windows. It costs a little speed and is worth it."
        } else {
            "It keeps harmful drivers out. On older laptops it can cost some speed. It is under Device security, Core isolation."
        };
        add(
            "Core of Windows protected",
            if on { Good } else { Unknown },
            if on { "On" } else { "Off" }.into(),
            text,
            security,
        );
    }
    if let Some(on) = g.remote {
        let text = if on {
            "Someone who knows your password can use this laptop from another one. Switch it off in Settings, System, Remote Desktop, unless you use it."
        } else {
            "Nobody can sign in from another computer."
        };
        add(
            "Remote Desktop",
            if on { Warning } else { Good },
            if on { "On" } else { "Off" }.into(),
            text,
            None,
        );
    }
    if let Some(helpers) = &g.helpers {
        add(
            "Programs that share this screen",
            if helpers.is_empty() { Good } else { Warning },
            if helpers.is_empty() {
                "None runs".into()
            } else {
                names(helpers)
            },
            if helpers.is_empty() {
                "No known program for remote help is open."
            } else {
                "It runs now. That is fine if you use it yourself. If a caller or a website asked you to install it, disconnect from the internet and remove it."
            },
            Some(Place::Apps),
        );
    }
    if let Some(odd) = &g.odd {
        let text = if odd.is_empty() {
            "Nothing runs from Downloads or from the folder for temporary files without a proven maker."
        } else {
            "It runs from Downloads or from the folder for temporary files, and nothing proves who made it. Installers do that for a few minutes. If you do not know it, run a scan."
        };
        add(
            "Programs in odd places",
            if odd.is_empty() { Good } else { Warning },
            if odd.is_empty() {
                "None".into()
            } else {
                names(odd)
            },
            text,
            security,
        );
    }
    if let Some((unproven, all)) = &g.unproven {
        add(
            "Programs with a proven maker",
            if unproven.is_empty() { Good } else { Unknown },
            if unproven.is_empty() {
                format!("All {all} looked at")
            } else {
                format!("Not proven: {}", names(unproven))
            },
            if unproven.is_empty() {
                "Each file is signed by its maker and was not changed since."
            } else {
                "Many good free programs are not signed, because it costs money. Look only whether you know them."
            },
            None,
        );
    }
    if let Some(on) = g.guest {
        let text = if on {
            "Anyone can use this laptop without a password. Turn the guest account off unless you want that."
        } else {
            "Nobody gets in without an account."
        };
        add(
            "Guest account",
            if on { Warning } else { Good },
            if on { "On" } else { "Off" }.into(),
            text,
            None,
        );
    }
    if let Some(on) = g.old_sharing {
        let text = if on {
            "An old way of sharing files with known holes. Press the Windows key, type Windows features, and clear the box for SMB 1.0, unless an old printer or drive needs it."
        } else {
            "The old, unsafe way of sharing files is not there."
        };
        add(
            "Old file sharing",
            if on { Warning } else { Good },
            if on { "On" } else { "Off" }.into(),
            text,
            None,
        );
    }
    if let Some(n) = g.shared {
        add(
            "Folders open to others",
            if n == 0 { Good } else { Warning },
            if n == 0 { "None".into() } else { n.to_string() },
            if n == 0 {
                "Nobody in the network can open a folder of yours."
            } else {
                "Others in the same network may open them. To see them, press the Windows key, type fsmgmt.msc, and open Shares."
            },
            None,
        );
    }
    if let Some(n) = g.redirected {
        add(
            "Websites sent elsewhere",
            if n == 0 { Good } else { Warning },
            if n == 0 { "None".into() } else { n.to_string() },
            if n == 0 {
                "Website names lead where they should."
            } else {
                "A file of Windows sends some names to another address. Schools and developers do that on purpose. A harmful program does it too, so ask if you do not know why."
            },
            None,
        );
    }
    all
}

/// A laptop where every guard is as it should be.
fn good() -> Guarding {
    Guarding {
        guards: Some(vec!["Microsoft Defender Antivirus".into()]),
        watches: Some(true),
        list_age: Some(0),
        scan_age: Some(2),
        kept_on: Some(true),
        walls: [Some(true); 3],
        asks: Some(true),
        clean_start: Some(true),
        core: Some(true),
        remote: Some(false),
        signs_in: Some(false),
        guest: Some(false),
        old_sharing: Some(false),
        lock: Some(Lock::On),
        shared: Some(0),
        redirected: Some(0),
        build: Some(26_100),
        paused: Some(false),
        restart: Some(false),
        helpers: Some(vec![]),
        odd: Some(vec![]),
        unproven: Some((vec![], 40)),
    }
}

/// The names of all guards, for the time before the answers are there. No level, because nothing was read yet.
pub fn expected() -> Vec<Detail> {
    let mut all = inspect(&good());
    for detail in &mut all {
        detail.level = Level::Unknown;
        detail.value = "Not looked at yet".into();
        detail.text.clear();
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_expected_claims_nothing() {
        let all = expected();
        assert_eq!(all.len(), inspect(&good()).len());
        assert!(
            all.iter()
                .all(|d| d.level == Level::Unknown && d.text.is_empty())
        );
    }

    #[test]
    fn a_well_kept_laptop_has_nothing_to_do() {
        let all = inspect(&good());
        assert_eq!(all.len(), 21);
        for d in &all {
            assert_eq!(d.level, Level::Good, "{}", d.name);
            assert!(d.place.is_none() && !d.value.is_empty() && !d.text.is_empty());
        }
    }

    #[test]
    fn what_windows_does_not_say_is_not_claimed() {
        assert!(inspect(&Guarding::default()).is_empty());
    }

    #[test]
    fn each_open_door_is_found() {
        let level = |g: Guarding, name: &str| {
            inspect(&g)
                .into_iter()
                .find(|d| d.name == name)
                .map(|d| d.level)
        };
        let with = |change: fn(&mut Guarding)| {
            let mut g = good();
            change(&mut g);
            g
        };
        for (g, name, wanted) in [
            (
                with(|g| g.guards = Some(vec![])),
                "Virus protection",
                Level::Danger,
            ),
            (
                with(|g| g.walls[1] = Some(false)),
                "Firewall",
                Level::Danger,
            ),
            (
                with(|g| g.walls[2] = Some(false)),
                "Firewall",
                Level::Warning,
            ),
            (
                with(|g| g.asks = Some(false)),
                "Windows asks first",
                Level::Danger,
            ),
            (
                with(|g| g.build = Some(19_045)),
                "Windows gets security updates",
                Level::Danger,
            ),
            (
                with(|g| g.lock = Some(Lock::Off)),
                "Drive locked against thieves",
                Level::Warning,
            ),
            (
                with(|g| g.lock = Some(Lock::NotOffered)),
                "Drive locked against thieves",
                Level::Unknown,
            ),
            (
                with(|g| g.helpers = Some(vec!["AnyDesk".into()])),
                "Programs that share this screen",
                Level::Warning,
            ),
            (
                with(|g| g.remote = Some(true)),
                "Remote Desktop",
                Level::Warning,
            ),
            (
                with(|g| g.restart = Some(true)),
                "Windows updates",
                Level::Warning,
            ),
        ] {
            assert_eq!(level(g, name), Some(wanted), "{name}");
        }
    }

    #[test]
    fn blocking_a_name_is_not_sending_it_away() {
        let file = "# a note\n127.0.0.1 localhost\n0.0.0.0 ads.example\n::1 localhost\n";
        assert_eq!(redirects(file), 0);
        assert_eq!(redirects("10.0.0.5 bank.example # hm\n10.0.0.6\n"), 1);
    }

    #[test]
    fn remote_helpers_are_named_once() {
        let running = ["AnyDesk.exe", "anydesk.exe", "chrome.exe"].map(String::from);
        assert_eq!(helpers(&running), ["AnyDesk"]);
    }
}
