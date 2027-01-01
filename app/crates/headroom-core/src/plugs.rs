//! Checks for Bluetooth, for what is plugged in and for screens. Only rules, so every fault can be tested without the thing.

use crate::{
    checkup::Level,
    diagnose::{Action, Answer, Place},
    parts::{Found, NO_ANSWER, names},
};
use Level::{Danger, Good, Unknown, Warning};

/// Percent. Below it many headsets drop out before they say so.
const LOW: u8 = 15;
/// Part of a stick that is still free, below which it counts as full.
const FULL: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radio {
    On,
    Off,
    /// Taken away by flight mode, a key or the firmware.
    Blocked,
    Missing,
}

/// Something that was paired with this laptop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paired {
    pub name: String,
    pub connected: bool,
    /// Percent, if the thing tells it.
    pub battery: Option<u8>,
    /// The number of its trouble, 0 for none.
    pub trouble: u32,
}

/// `None` where Windows gave no answer.
#[derive(Clone, Debug, Default)]
pub struct Wireless {
    pub radio: Option<Radio>,
    /// The part of Windows that looks after it runs.
    pub service: Option<bool>,
    pub paired: Option<Vec<Paired>>,
}

/// A stick, a card or a drive in a USB port.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stick {
    pub name: String,
    pub letter: Option<char>,
    /// Windows can read what is on it.
    pub readable: bool,
    pub locked: bool,
    /// Switched off by Windows or by a person.
    pub offline: bool,
    /// It is written in the old way that takes no file above 4 GB.
    pub small_files: bool,
    /// Free and whole size.
    pub space: Option<(u64, u64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Plugged {
    /// What hangs on a cable or in a port, with the number of its trouble, 0 for none. Not what is built in.
    pub things: Option<Vec<(String, u32)>>,
    pub sticks: Option<Vec<Stick>>,
}

/// A screen that hangs on the laptop or is part of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub name: String,
    pub built_in: bool,
    /// Windows sends a picture to it.
    pub on: bool,
    /// Dots across and down, now and the way it was made for.
    pub size: Option<(u32, u32)>,
    pub best: Option<(u32, u32)>,
    /// Pictures a second, now and the most at this size.
    pub speed: Option<(u32, u32)>,
}

pub fn screens(all: Option<&[Display]>) -> Answer {
    let mut found = Found::new();
    let open = || Action::Open(Place::Display);
    let mut second = false;
    match all {
        None => found.step("Second screen", Unknown, "Not checked", NO_ANSWER),
        Some(all) => {
            let others: Vec<&Display> = all.iter().filter(|d| !d.built_in).collect();
            // A computer without a screen of its own has a second one only when there are two.
            let own = others.len() < all.len();
            second = others.len() + usize::from(own) > 1;
            if !second {
                found.step(
                    "Second screen",
                    Warning,
                    "Not seen",
                    "Windows sees no other screen at the moment",
                );
                found.because(
                    "Windows does not see a second screen",
                    "Check that the screen has power and that its own menu is set to the right input. Then try another cable. With a USB-C adapter try another port, because not every USB-C port can send a picture.",
                    open(),
                );
            }
            for one in { others.iter() }.filter(|d| !d.on).take(3) {
                let text = format!("{} is connected, but gets no picture", one.name);
                found.step("Second screen", Danger, "Dark", &text);
                found.because(
                    &format!("Windows sees {}, but sends nothing to it", one.name),
                    "Press Windows and P together and choose Extend, or Duplicate to see the same on both.",
                    open(),
                );
            }
            for one in all.iter().filter(|d| d.on).take(4) {
                picture(&mut found, one);
            }
            if all.iter().any(|d| d.built_in && !d.on) && others.iter().any(|d| d.on) {
                found.step(
                    "Own screen",
                    Good,
                    "Resting",
                    "The picture only goes to the other screen",
                );
            }
        }
    }
    let fine = if second {
        (
            "Windows sends a picture to every screen",
            "If one stays black, it is after the laptop: the input chosen in the menu of the screen, the cable or the adapter.",
        )
    } else {
        (
            "The screens could not be asked",
            "Look into the display settings.",
        )
    };
    found.answer(fine, "Settings, System, Display", Place::Display)
}

fn picture(found: &mut Found, one: &Display) {
    let name = if one.built_in {
        "Own screen"
    } else {
        "Second screen"
    };
    let who = if one.built_in {
        "This laptop's screen"
    } else {
        one.name.as_str()
    };
    // A screen that stands upright has the two numbers the other way round.
    let dots = |s: (u32, u32)| u64::from(s.0) * u64::from(s.1);
    if let (Some(now), Some(best)) = (one.size, one.best)
        && dots(now) * 100 < dots(best) * 95
    {
        let text = format!(
            "{who} shows {} by {} dots and was made for {} by {}",
            now.0, now.1, best.0, best.1
        );
        found.step(name, Warning, "Not sharp", &text);
        found.because(
            &format!("{who} is not as sharp as it can be"),
            "Choose the size marked as recommended in the display settings. When both screens show the same, the weaker one decides, and Extend is sharper.",
            Action::Open(Place::Display),
        );
        return;
    }
    if let Some((now, most)) = one.speed.filter(|s| s.0 > 1 && s.1 >= s.0 + 10) {
        let text = format!("{who} shows {now} pictures a second and can show {most}");
        found.step(name, Warning, "Slower than it can", &text);
        found.because(
            &format!("{who} can move more smoothly"),
            &format!("In the display settings open Advanced display and choose {most} Hz. It needs a little more battery."),
            Action::Open(Place::Display),
        );
        return;
    }
    let text = match (one.size, one.speed) {
        (Some(size), Some((now, _))) if now > 1 => {
            format!(
                "{who}, {} by {} dots, {now} pictures a second",
                size.0, size.1
            )
        }
        (Some(size), _) => format!("{who}, {} by {} dots", size.0, size.1),
        _ => who.to_string(),
    };
    found.step(name, Good, "Has a picture", &text);
}

pub fn wireless(wireless: &Wireless) -> Answer {
    let mut found = Found::new();
    let open = || Action::Open(Place::Bluetooth);
    match wireless.radio {
        None => found.step("Bluetooth", Unknown, "Not checked", NO_ANSWER),
        Some(Radio::On) => found.step("Bluetooth", Good, "On", "The laptop sends and listens"),
        Some(Radio::Off) => {
            found.step("Bluetooth", Danger, "Off", "It is switched off in Windows");
            found.because(
                "Bluetooth is switched off",
                "Turn it on in the settings. Things that were paired before come back by themselves.",
                open(),
            );
        }
        Some(Radio::Blocked) => {
            found.step(
                "Bluetooth",
                Danger,
                "Blocked",
                "Flight mode, a key or the firmware holds it off",
            );
            found.because(
                "Something holds Bluetooth off",
                "Turn flight mode off first. If it is off already, look for a key with a plane on it.",
                Action::Open(Place::Flight),
            );
        }
        Some(Radio::Missing) => {
            found.step(
                "Bluetooth",
                Danger,
                "None",
                "Windows sees no Bluetooth part",
            );
            found.because(
                "Windows sees no Bluetooth in this laptop",
                "Shut the laptop down completely, wait a minute and start it. If it was there before and stays away, its driver is the next thing to look at in Windows Update.",
                Action::Open(Place::Update),
            );
        }
    }
    if wireless.service == Some(false) {
        found.step(
            "Windows part",
            Danger,
            "Stopped",
            "The part of Windows for Bluetooth does not run",
        );
        found.because(
            "The Windows part for Bluetooth has stopped",
            "Look for \"Restart Bluetooth\" in the tools below on this page.",
            Action::Nothing,
        );
    }
    let mut connected = false;
    match &wireless.paired {
        None => found.step("Paired", Unknown, "Not checked", NO_ANSWER),
        Some(all) if all.is_empty() => {
            found.step(
                "Paired",
                Warning,
                "Nothing",
                "This laptop knows no Bluetooth device yet",
            );
            found.because(
                "Nothing is paired with this laptop",
                "Hold the pairing button of the device until its light blinks. Then choose Add device in the settings.",
                open(),
            );
        }
        Some(all) => {
            let broken: Vec<String> = { all.iter() }
                .filter(|p| p.trouble != 0)
                .map(|p| p.name.clone())
                .collect();
            if !broken.is_empty() {
                let text = format!("{} is paired, but Windows cannot use it", names(&broken));
                found.step("Paired", Danger, "Has a fault", &text);
                found.because(
                    &format!("{} has to be paired again", names(&broken)),
                    "Remove it in the settings, hold its pairing button until the light blinks, and add it again.",
                    open(),
                );
            }
            let (on, away): (Vec<&Paired>, Vec<&Paired>) =
                { all.iter().filter(|p| p.trouble == 0) }.partition(|p| p.connected);
            let called =
                |list: &[&Paired]| list.iter().map(|p| p.name.clone()).collect::<Vec<String>>();
            connected = !on.is_empty();
            if connected {
                found.step("Connected", Good, "Yes", &names(&called(&on)));
            }
            if !away.is_empty() {
                let text = format!(
                    "{} is paired, but not here right now",
                    names(&called(&away))
                );
                let level = if connected { Good } else { Warning };
                found.step("Not connected", level, "Paired only", &text);
                if !connected {
                    found.because(
                        &format!("{} does not answer", names(&called(&away))),
                        "Charge it, turn it on and hold it close. If it also knows a phone, turn Bluetooth off there for a moment, because many headsets stay with the last device. Then press Connect in the settings.",
                        open(),
                    );
                }
            }
            for one in on {
                if let Some(left) = one.battery.filter(|b| *b < LOW) {
                    let text = format!("{} has {left}% left", one.name);
                    found.step("Its battery", Warning, "Almost empty", &text);
                    found.because(
                        &format!("{} is almost empty", one.name),
                        "Charge it. With so little left many devices drop out.",
                        Action::Nothing,
                    );
                }
            }
        }
    }
    let fine = if connected {
        (
            "Bluetooth works and something is connected",
            "If it makes no sound, press \"Sound\" on this page. It tells where the sound goes.",
        )
    } else {
        (
            "Not everything could be asked",
            "Open the Bluetooth settings and look whether the device is in the list.",
        )
    };
    found.answer(fine, "Settings, Bluetooth and devices", Place::Bluetooth)
}

/// What the number means that Windows gives a device with trouble, and what helps.
fn trouble(name: &str, code: u32) -> (&'static str, String, &'static str, Action) {
    match code {
        22 => (
            "Switched off",
            format!("{name} is switched off in Windows"),
            "Somebody or a program turned it off in the Device Manager. It has to be turned on there.",
            Action::Nothing,
        ),
        14 => (
            "Needs a restart",
            format!("{name} works after a restart"),
            "Save your work and restart the laptop.",
            Action::Nothing,
        ),
        1 | 28 => (
            "No driver",
            format!("Windows has no driver for {name}"),
            "Look in Windows Update under Advanced options, Optional updates. If nothing is there, only the website of the maker has it.",
            Action::Open(Place::Update),
        ),
        10 | 43 => (
            "Does not answer",
            format!("{name} is seen, but does not answer"),
            "Take it out, wait ten seconds and use another port, without a hub in between. Then try another cable. If it fails on another computer too, the device itself is broken.",
            Action::Nothing,
        ),
        _ => (
            "Has a fault",
            format!("{name} has trouble"),
            "Take it out, restart the laptop and plug it in again.",
            Action::Nothing,
        ),
    }
}

pub fn plugged(plugged: &Plugged) -> Answer {
    let mut found = Found::new();
    let seen = plugged.things.as_ref().map(Vec::len);
    let sticks = plugged.sticks.as_deref().unwrap_or_default();
    match &plugged.things {
        None => found.step("USB ports", Unknown, "Not checked", NO_ANSWER),
        Some(all) if all.is_empty() && sticks.is_empty() => {
            found.step(
                "USB ports",
                Warning,
                "Empty",
                "Windows sees nothing that is plugged in",
            );
            found.because(
                "Windows does not see your device at all",
                "Try another port and leave out a hub. Then try another cable, because some cables only charge. If a different device works in the same port, the port is fine and the device is not.",
                Action::Nothing,
            );
        }
        Some(all) => {
            let fine: Vec<String> = { all.iter() }
                .filter(|t| t.1 == 0)
                .map(|t| t.0.clone())
                .collect();
            if !fine.is_empty() {
                found.step("USB ports", Good, "In use", &names(&fine));
            }
            for (name, code) in all.iter().filter(|t| t.1 != 0).take(3) {
                let (word, title, advice, action) = trouble(name, *code);
                let text = format!("{name}, number {code} of Windows");
                found.step("Device", Danger, word, &text);
                found.because(&title, advice, action);
            }
        }
    }
    if plugged.sticks.is_none() {
        found.step("Sticks and cards", Unknown, "Not checked", NO_ANSWER);
    }
    for one in sticks.iter().take(3) {
        stick(&mut found, one);
    }
    let fine = if seen == Some(0) || !sticks.is_empty() {
        (
            "Windows reads what is plugged in",
            "Your files are in File Explorer under This PC.",
        )
    } else {
        (
            "What is plugged in works",
            "If yours is not among them, Windows does not see it. Try another port and another cable, because some cables only charge.",
        )
    };
    found.answer(fine, "File Explorer, This PC", Place::Storage)
}

fn stick(found: &mut Found, one: &Stick) {
    const NAME: &str = "Stick or card";
    let place = one
        .letter
        .map_or_else(|| one.name.clone(), |l| format!("{} as {l}:", one.name));
    if one.offline {
        found.step(NAME, Danger, "Switched off", &place);
        found.because(
            &format!("{} is switched off in Windows", one.name),
            "Right-click the Start button, choose Disk Management, right-click the drive there and choose Online. Your files stay.",
            Action::Nothing,
        );
        return;
    }
    if one.letter.is_none() {
        found.step(NAME, Danger, "Has no letter", &place);
        found.because(
            &format!("{} is there, but has no letter", one.name),
            "That is why File Explorer does not show it. Right-click the Start button, choose Disk Management and give it a letter. Do not format it if there are files on it that you need.",
            Action::Nothing,
        );
        return;
    }
    if !one.readable {
        found.step(NAME, Danger, "Cannot be read", &place);
        found.because(
            &format!("Windows cannot read {}", one.name),
            "If Windows asks to format it, say no: that would empty it. Try another port and another computer first. If the files matter, stop using it and ask somebody who saves data.",
            Action::Nothing,
        );
        return;
    }
    let full = one
        .space
        .is_some_and(|(free, all)| (free as f64) < all as f64 * FULL);
    if one.locked {
        found.step(NAME, Warning, "Can only be read", &place);
        found.because(
            &format!("Nothing can be saved on {}", one.name),
            "Many cards and some sticks have a tiny switch at the side. Take it out and move the switch.",
            Action::Nothing,
        );
    } else if full {
        found.step(NAME, Warning, "Full", &place);
        found.because(
            &format!("{} is full", one.name),
            "Copy something to the laptop first, check that it opens, and only then delete it there.",
            Action::Nothing,
        );
    } else if one.small_files {
        let text = format!("{place}. A single file above 4 GB does not fit, whatever is free");
        found.step(NAME, Good, "Works", &text);
    } else {
        found.step(NAME, Good, "Works", &place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earbuds() -> Paired {
        Paired {
            name: "Sample earbuds".into(),
            connected: true,
            ..Paired::default()
        }
    }

    fn air(radio: Radio, paired: Vec<Paired>) -> Answer {
        wireless(&Wireless {
            radio: Some(radio),
            service: Some(true),
            paired: Some(paired),
        })
    }

    #[test]
    fn a_radio_that_is_off_comes_before_a_headset_that_is_away() {
        let away = Paired {
            connected: false,
            ..earbuds()
        };
        let answer = air(Radio::Off, vec![away.clone()]);
        assert_eq!(answer.title, "Bluetooth is switched off");
        assert_eq!(answer.action, Action::Open(Place::Bluetooth));
        let answer = air(Radio::Blocked, vec![away.clone()]);
        assert_eq!(answer.action, Action::Open(Place::Flight));
        let answer = air(Radio::On, vec![away]);
        assert_eq!(answer.title, "Sample earbuds does not answer");
    }

    #[test]
    fn one_headset_at_home_is_no_fault_while_another_is_in_use() {
        let away = Paired {
            name: "Sample mouse".into(),
            ..Paired::default()
        };
        let answer = air(Radio::On, vec![earbuds(), away]);
        assert_eq!(answer.level, Good, "{answer:?}");
        let empty = Paired {
            battery: Some(5),
            ..earbuds()
        };
        assert_eq!(
            air(Radio::On, vec![empty]).title,
            "Sample earbuds is almost empty"
        );
        let broken = Paired {
            trouble: 10,
            ..earbuds()
        };
        assert_eq!(
            air(Radio::On, vec![broken]).title,
            "Sample earbuds has to be paired again"
        );
        assert_eq!(
            air(Radio::On, Vec::new()).title,
            "Nothing is paired with this laptop"
        );
    }

    #[test]
    fn without_answers_nothing_is_claimed() {
        assert_eq!(wireless(&Wireless::default()).level, Unknown);
        assert_eq!(plugged(&Plugged::default()).level, Unknown);
    }

    #[test]
    fn a_dark_screen_and_a_missing_one_are_different_faults() {
        let own = Display {
            name: "Sample laptop".into(),
            built_in: true,
            on: true,
            size: Some((1920, 1080)),
            best: Some((1920, 1080)),
            speed: Some((60, 60)),
        };
        let other = Display {
            name: "Sample monitor".into(),
            built_in: false,
            size: Some((1080, 1920)),
            speed: Some((144, 144)),
            ..own.clone()
        };
        let ask = |all: &[Display]| screens(Some(all));
        assert_eq!(
            ask(std::slice::from_ref(&own)).title,
            "Windows does not see a second screen"
        );
        assert_eq!(ask(&[own.clone(), other.clone()]).level, Good, "upright");
        let dark = Display {
            on: false,
            ..other.clone()
        };
        assert!(ask(&[own.clone(), dark]).title.contains("sends nothing"));
        let slow = Display {
            speed: Some((60, 144)),
            ..other.clone()
        };
        let answer = ask(&[own.clone(), slow]);
        assert_eq!(answer.title, "Sample monitor can move more smoothly");
        assert!(answer.advice.contains("144 Hz"));
        let coarse = Display {
            size: Some((1280, 720)),
            ..other
        };
        assert!(ask(&[own, coarse]).title.contains("not as sharp"));
        assert_eq!(screens(None).level, Unknown);
    }

    fn port(things: &[(&str, u32)], sticks: Vec<Stick>) -> Answer {
        plugged(&Plugged {
            things: Some(things.iter().map(|t| (t.0.into(), t.1)).collect()),
            sticks: Some(sticks),
        })
    }

    #[test]
    fn a_device_that_fails_is_named_with_what_helps() {
        let answer = port(&[("Sample mouse", 0), ("Sample scanner", 28)], Vec::new());
        assert_eq!(answer.title, "Windows has no driver for Sample scanner");
        assert_eq!(answer.action, Action::Open(Place::Update));
        assert_eq!(port(&[("Sample mouse", 0)], Vec::new()).level, Good);
        assert_eq!(
            port(&[], Vec::new()).title,
            "Windows does not see your device at all"
        );
    }

    #[test]
    fn nobody_is_told_to_format_a_stick() {
        let good = Stick {
            name: "Sample stick".into(),
            letter: Some('E'),
            readable: true,
            space: Some((5 << 30, 8 << 30)),
            ..Stick::default()
        };
        assert_eq!(port(&[], vec![good.clone()]).level, Good);
        let cases = [
            (
                Stick {
                    readable: false,
                    ..good.clone()
                },
                "Windows cannot read",
            ),
            (
                Stick {
                    letter: None,
                    ..good.clone()
                },
                "has no letter",
            ),
            (
                Stick {
                    locked: true,
                    ..good.clone()
                },
                "Nothing can be saved",
            ),
            (
                Stick {
                    offline: true,
                    ..good.clone()
                },
                "is switched off",
            ),
            (
                Stick {
                    space: Some((0, 8 << 30)),
                    ..good.clone()
                },
                "is full",
            ),
        ];
        for (stick, title) in cases {
            let answer = port(&[], vec![stick]);
            assert!(answer.title.contains(title), "{}", answer.title);
            let advice = answer.advice.to_lowercase();
            assert!(
                !advice.contains("format")
                    || advice.contains("say no")
                    || advice.contains("do not format")
            );
        }
        let old = Stick {
            small_files: true,
            ..good
        };
        assert!(
            port(&[], vec![old])
                .steps
                .iter()
                .any(|s| s.detail.contains("4 GB"))
        );
    }
}
