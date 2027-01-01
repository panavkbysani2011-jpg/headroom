//! Checks for sound, for microphone and camera, and for printing. Only rules, so every fault can be tested without it.

use crate::{
    checkup::Level,
    diagnose::{Action, Answer, Place, Step, Sure},
};
use Level::{Danger, Good, Unknown, Warning};

/// Below this nobody hears anything.
const QUIET: f64 = 0.04;
/// Samples a second. Bluetooth has only this left for sound while its microphone is in use.
const TELEPHONE: u32 = 16_000;
/// Minutes after which a document should have been printed.
const STUCK: u64 = 5;

/// A speaker, a headset or a microphone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    /// 0 to 1.
    pub volume: Option<f64>,
    pub muted: bool,
    /// Samples a second.
    pub rate: Option<u32>,
    /// The sound goes to a screen over its cable.
    pub screen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Sound {
    /// Outer `None`: Windows gave no answer. Inner `None`: there is no speaker.
    pub device: Option<Option<Device>>,
    /// Other places where sound could come out.
    pub others: Vec<String>,
    /// App, how loud it was, and whether it was muted.
    pub apps: Option<Vec<(String, f64, bool)>>,
    /// Apps that use the microphone now.
    pub talks: Vec<String>,
}

/// One way for Windows to say no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    Yes,
    /// Switched off for everybody on this laptop.
    NotHere,
    /// Switched off for this account.
    NotYou,
    /// Only normal programs may not, apps from the Store may.
    NotPrograms,
}

#[derive(Clone, Debug, Default)]
pub struct Talk {
    pub microphone: Option<Option<Device>>,
    pub other_microphones: Vec<String>,
    /// Name and the number of its trouble, 0 for none.
    pub cameras: Option<Vec<(String, u32)>>,
    pub hear: Option<Allowed>,
    pub see: Option<Allowed>,
    /// Apps that were refused, for the microphone and for the camera.
    pub refused: (Vec<String>, Vec<String>),
    /// Apps that use them now.
    pub using: (Vec<String>, Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    Ready,
    Offline,
    Paused,
    NoPaper,
    Jam,
    Door,
    NoInk,
    Needs,
    Fault,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Printer {
    pub name: String,
    pub main: bool,
    /// Writes a file instead of paper.
    pub file: bool,
    pub state: Paper,
    /// Documents that wait, minutes since the first came, and whether that one has a fault.
    pub waiting: (u32, u64, bool),
}

/// Outer `None`: could not be asked. `queue` is false if the part of Windows that prints does not run.
#[derive(Clone, Debug, Default)]
pub struct Printing {
    pub queue: Option<bool>,
    pub printers: Option<Vec<Printer>>,
}

pub(crate) struct Found {
    steps: Vec<Step>,
    /// What is wrong, the worst first, then in the order in which it was checked.
    wrong: Vec<(Level, String, String, Action)>,
}

impl Found {
    pub(crate) fn new() -> Self {
        Found {
            steps: Vec::new(),
            wrong: Vec::new(),
        }
    }

    pub(crate) fn step(
        &mut self,
        name: &'static str,
        level: Level,
        word: &'static str,
        detail: &str,
    ) {
        self.steps.push(Step {
            name,
            level,
            word,
            detail: detail.into(),
        });
    }

    /// Something that explains the trouble. The step was added before.
    pub(crate) fn because(&mut self, title: &str, advice: &str, action: Action) {
        let level = self.steps.last().map_or(Warning, |s| s.level);
        self.wrong
            .push((level, title.into(), advice.into(), action));
    }

    pub(crate) fn answer(mut self, fine: (&str, &str), see: &'static str, place: Place) -> Answer {
        // Stable, so what was checked first stays in front.
        self.wrong.sort_by_key(|w| w.0 != Danger);
        let blind = self.steps.iter().any(|s| s.level == Unknown);
        let (level, title, advice, action) = self.wrong.into_iter().next().unwrap_or_else(|| {
            (
                if blind { Unknown } else { Good },
                fine.0.into(),
                fine.1.into(),
                Action::Open(place),
            )
        });
        Answer {
            title,
            sure: match level {
                Danger => Sure::Sure,
                Warning => Sure::Likely,
                _ => Sure::NotSure,
            },
            level,
            advice,
            see,
            action,
            steps: self.steps,
        }
    }
}

fn named(apps: &[String]) -> Vec<String> {
    apps.iter().map(|app| crate::diagnose::plain(app)).collect()
}

pub(crate) fn names(list: &[String]) -> String {
    match list {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, rest @ ..] => format!("{one} and {} more", rest.len()),
    }
}

pub(crate) const NO_ANSWER: &str = "Windows gave no answer";

pub fn no_sound(sound: &Sound) -> Answer {
    let mut found = Found::new();
    match &sound.device {
        None => {
            found.step("Speaker", Unknown, "Not checked", NO_ANSWER);
        }
        Some(None) => {
            found.step(
                "Speaker",
                Danger,
                "None",
                "Windows sees no speaker and no headset",
            );
            found.because(
                "There is no speaker for the sound",
                "Plug the headset in again or turn it on. If the speakers of the laptop itself are missing, restart it. After that the sound driver is the next thing to look at.",
                Action::Open(Place::Sound),
            );
        }
        Some(Some(device)) => {
            if device.screen {
                found.step(
                    "Speaker",
                    Warning,
                    "A screen",
                    &format!(
                        "The sound goes to {}. Many screens have no speaker",
                        device.name
                    ),
                );
                found.because(
                    "The sound goes to the screen",
                    "Choose the speakers of the laptop or the headset as output.",
                    Action::Open(Place::Sound),
                );
            } else {
                let more = match sound.others.as_slice() {
                    [] => String::new(),
                    others => format!(". Also there: {}", names(others)),
                };
                found.step("Speaker", Good, "There", &format!("{}{more}", device.name));
            }
            match device.volume {
                _ if device.muted => {
                    found.step(
                        "Volume",
                        Danger,
                        "Off",
                        "The sound of the whole laptop is muted",
                    );
                    found.because(
                        "The sound is switched off",
                        "One click turns it on again. It may be loud, so take a headset off first.",
                        Action::SoundOn,
                    );
                }
                None => found.step("Volume", Unknown, "Not checked", NO_ANSWER),
                Some(v) if v < QUIET => {
                    found.step(
                        "Volume",
                        Danger,
                        "Almost at zero",
                        &format!("{:.0}%", v * 100.0),
                    );
                    found.because(
                        "The volume is almost at zero",
                        "One click sets it to 30%.",
                        Action::SoundOn,
                    );
                }
                Some(v) => found.step("Volume", Good, "On", &format!("{:.0}%", v * 100.0)),
            }
            if let Some(rate) = device.rate {
                if rate <= TELEPHONE {
                    found.step(
                        "Quality",
                        Warning,
                        "Like a telephone",
                        "Bluetooth cannot do good sound and a microphone at the same time",
                    );
                    let who = match sound.talks.as_slice() {
                        [] => "the app for calls".to_string(),
                        apps => names(apps),
                    };
                    found.because(
                        "The headset sounds bad because its microphone is in use",
                        &format!("Choose the microphone of the laptop in {who}. Then the headset has room for good sound again."),
                        Action::Open(Place::Sound),
                    );
                } else {
                    found.step(
                        "Quality",
                        Good,
                        "Full",
                        &format!("{:.1} kHz", f64::from(rate) / 1000.0),
                    );
                }
            }
        }
    }
    let mut plays = false;
    match &sound.apps {
        None => found.step("Apps", Unknown, "Not checked", NO_ANSWER),
        Some(apps) => {
            let muted: Vec<&String> = apps.iter().filter(|a| a.2).map(|a| &a.0).collect();
            let loud: Vec<String> = { apps.iter() }
                .filter(|a| !a.2 && a.1 > 0.001)
                .map(|a| a.0.clone())
                .collect();
            plays = !loud.is_empty();
            if let Some(app) = muted.first() {
                found.step(
                    "Apps",
                    Warning,
                    "One is muted",
                    &format!(
                        "{} is switched off in the volume mixer of Windows",
                        crate::diagnose::plain(app)
                    ),
                );
                found.because(
                    &format!("{} is muted", crate::diagnose::plain(app)),
                    "Only this app is silent. One click turns its sound on again.",
                    Action::AppSound((*app).clone()),
                );
            } else if plays {
                let who = names(&named(&loud));
                found.step(
                    "Apps",
                    Good,
                    "Playing",
                    &format!("{who} sends sound right now"),
                );
            } else {
                found.step("Apps", Good, "Silent", "No app sends any sound right now");
            }
        }
    }
    let fine = if plays {
        (
            "Windows sends the sound out",
            "If you still hear nothing, it is after the laptop: the cable, the headset, or the volume knob on the speaker.",
        )
    } else {
        (
            "Everything is on, but nothing plays",
            "Start a song or a video and check again while it plays. If the app itself has a volume, look there too.",
        )
    };
    found.answer(fine, "Settings, System, Sound", Place::Sound)
}

pub fn talk(talk: &Talk) -> Answer {
    let mut found = Found::new();
    match &talk.microphone {
        None => found.step("Microphone", Unknown, "Not checked", NO_ANSWER),
        Some(None) => {
            found.step("Microphone", Danger, "None", "Windows sees no microphone");
            found.because(
                "There is no microphone",
                "Plug the headset in again or turn it on.",
                Action::Open(Place::Microphone),
            );
        }
        Some(Some(device)) => {
            let volume = device.volume.unwrap_or(1.0);
            if device.muted {
                found.step("Microphone", Danger, "Muted", &device.name);
                found.because(
                    "The microphone is muted",
                    "One click turns it on again. Some laptops and headsets also have a key or a switch for it.",
                    Action::MicrophoneOn,
                );
            } else if volume < QUIET {
                found.step("Microphone", Danger, "Almost at zero", &device.name);
                found.because(
                    "The microphone is turned down",
                    "One click sets it to 80%.",
                    Action::MicrophoneOn,
                );
            } else {
                let more = match talk.other_microphones.as_slice() {
                    [] => String::new(),
                    others => format!(
                        ". Also there: {}. An app can use another one than Windows does",
                        names(others)
                    ),
                };
                let text = format!("{} at {:.0}%{more}", device.name, volume * 100.0);
                found.step("Microphone", Good, "On", &text);
            }
        }
    }
    rights(
        &mut found,
        "May be heard",
        "microphone",
        talk.hear,
        Place::Microphone,
    );
    match &talk.cameras {
        None => found.step("Camera", Unknown, "Not checked", NO_ANSWER),
        Some(all) if all.is_empty() => {
            found.step(
                "Camera",
                Warning,
                "None",
                "Windows sees no camera. A key or a switch can take it away completely",
            );
            found.because(
                "There is no camera",
                "Look for a key with a camera on it, or a small switch at the side. Without such a key, look into the settings.",
                Action::Open(Place::Camera),
            );
        }
        Some(all) => match all.iter().find(|c| c.1 != 0) {
            Some((name, 22)) => {
                found.step(
                    "Camera",
                    Danger,
                    "Switched off",
                    &format!("{name} is disabled"),
                );
                found.because(
                    "The camera is switched off",
                    "Turn it on in the camera settings of Windows.",
                    Action::Open(Place::Camera),
                );
            }
            Some((name, code)) => {
                let text = format!("{name} has trouble, number {code} of Windows");
                found.step("Camera", Danger, "Does not work", &text);
                found.because(
                    "The camera has a fault",
                    "Restart the laptop first. If that does not help, its driver has to be installed again.",
                    Action::Open(Place::Camera),
                );
            }
            None => {
                let all: Vec<String> = all.iter().map(|c| c.0.clone()).collect();
                found.step("Camera", Good, "There", &names(&all));
            }
        },
    }
    rights(&mut found, "May be seen", "camera", talk.see, Place::Camera);
    let (hear, see) = &talk.refused;
    if !hear.is_empty() || !see.is_empty() {
        let all: Vec<String> = hear.iter().chain(see).cloned().collect();
        found.step(
            "Refused",
            Warning,
            "Some apps",
            &format!("{} may not use one of them", names(&all)),
        );
        found.because(
            "Some apps are not allowed to",
            &format!(
                "If {} is the app you need, allow it in the settings.",
                names(&all)
            ),
            Action::Open(if hear.is_empty() {
                Place::Camera
            } else {
                Place::Microphone
            }),
        );
    }
    let (heard, seen) = &talk.using;
    if seen.is_empty() {
        let who = names(&named(heard));
        let text = if heard.is_empty() {
            "No app uses them right now".to_string()
        } else {
            format!("{who} uses the microphone")
        };
        found.step("In use", Good, "Camera is free", &text);
    } else {
        found.step(
            "In use",
            Warning,
            "Camera is taken",
            &format!(
                "{} uses it. Most cameras serve one app at a time",
                names(&named(seen))
            ),
        );
        found.because(
            "Another app has the camera",
            &format!(
                "Close {} if a different app needs the camera.",
                names(&named(seen))
            ),
            Action::Nothing,
        );
    }
    found.answer(
        (
            "Windows has both ready",
            "If the call app still hears or sees nothing, choose the right device in its own settings.",
        ),
        "Settings, Privacy and security",
        Place::Microphone,
    )
}

fn rights(
    found: &mut Found,
    name: &'static str,
    what: &str,
    allowed: Option<Allowed>,
    place: Place,
) {
    let detail = match allowed {
        None => return found.step(name, Unknown, "Not checked", NO_ANSWER),
        Some(Allowed::Yes) => return found.step(name, Good, "Allowed", "Apps may use it"),
        Some(Allowed::NotHere) => "Switched off for the whole laptop",
        Some(Allowed::NotYou) => "Switched off for this account",
        Some(Allowed::NotPrograms) => "Only apps from the Store may use it",
    };
    found.step(name, Danger, "Off", detail);
    found.because(
        &format!("Windows does not let apps use the {what}"),
        "Turn it on in the settings. It is a switch for privacy, so Headroom does not press it for you.",
        Action::Open(place),
    );
}

pub fn printing(printing: &Printing) -> Answer {
    let mut found = Found::new();
    match printing.queue {
        None => found.step("Printer queue", Unknown, "Not checked", NO_ANSWER),
        Some(true) => found.step("Printer queue", Good, "Runs", "Windows takes documents"),
        Some(false) => {
            found.step(
                "Printer queue",
                Danger,
                "Stopped",
                "The part of Windows that prints does not run",
            );
            found.because(
                "The printer queue has stopped",
                "Look for \"Restart the printer queue\" in the tools below on this page.",
                Action::Nothing,
            );
        }
    }
    match &printing.printers {
        None => found.step("Printers", Unknown, "Not checked", NO_ANSWER),
        Some(all) if all.iter().all(|p| p.file) => {
            found.step(
                "Printers",
                Danger,
                "None",
                "Only those that write files, such as PDF, are set up",
            );
            found.because(
                "No real printer is set up here",
                "Turn the printer on, bring it into the same Wi-Fi, and add it in the settings.",
                Action::Open(Place::Printers),
            );
        }
        Some(all) => {
            if let Some(file) = all.iter().find(|p| p.main && p.file) {
                let text = format!("{} writes a file", file.name);
                found.step("Main printer", Warning, "No paper", &text);
                found.because(
                    "Documents go into a file and not to the printer",
                    "Choose the real printer when you print, or make it the main one in the settings.",
                    Action::Open(Place::Printers),
                );
            }
            // The one that people print on is judged first.
            let mut real: Vec<&Printer> = all.iter().filter(|p| !p.file).collect();
            real.sort_by_key(|p| !p.main);
            for one in real.into_iter().take(3) {
                printer(&mut found, one);
            }
        }
    }
    found.answer(
        (
            "Windows and the printer look fine",
            "Print a page now. If nothing comes, turn the printer off and on once.",
        ),
        "Settings, Bluetooth and devices, Printers",
        Place::Printers,
    )
}

fn printer(found: &mut Found, one: &Printer) {
    let open = Action::Open(Place::Printers);
    let (level, word, title, advice) = match one.state {
        Paper::Ready => (Good, "Ready", "", ""),
        Paper::Offline => (
            Danger,
            "Not reached",
            "The laptop does not reach the printer",
            "Turn the printer off and on, and check that both are in the same Wi-Fi. Look too that \"Use printer offline\" is not chosen.",
        ),
        Paper::Paused => (
            Danger,
            "Paused",
            "The printer is paused",
            "Open its queue in the settings and let it go on.",
        ),
        Paper::NoPaper => (
            Danger,
            "No paper",
            "The printer has no paper",
            "Put paper in. The document prints by itself then.",
        ),
        Paper::Jam => (
            Danger,
            "Paper stuck",
            "Paper is stuck in the printer",
            "Turn the printer off, take the paper out in the direction it moves, and turn it on.",
        ),
        Paper::Door => (
            Danger,
            "Open",
            "A door of the printer is open",
            "Close it firmly.",
        ),
        Paper::NoInk => (
            Danger,
            "No ink",
            "The printer has no ink or toner left",
            "Put a new cartridge in.",
        ),
        Paper::Needs => (
            Warning,
            "Needs you",
            "The printer waits for somebody",
            "Look at its own display. It asks for something there.",
        ),
        Paper::Fault => (
            Danger,
            "Fault",
            "The printer reports a fault",
            "Turn it off, wait half a minute, and turn it on.",
        ),
    };
    let (count, minutes, fault) = one.waiting;
    let queue = match count {
        0 => "nothing waits".to_string(),
        1 => "1 document waits".to_string(),
        n => format!("{n} documents wait"),
    };
    found.step("Printer", level, word, &format!("{}, {queue}", one.name));
    if !title.is_empty() {
        found.because(title, advice, open.clone());
    }
    if count > 0 && (fault || (minutes >= STUCK && one.state == Paper::Ready)) {
        let text = format!("The first one came {minutes} minutes ago");
        found.step("Queue", Danger, "Stuck", &text);
        found.because(
            "A document is stuck and holds up the others",
            "Cancel the first document in the queue and print it again. If it does not go away, use \"Restart the printer queue\" in the tools on this page.",
            open,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaker() -> Device {
        Device {
            name: "Speakers".into(),
            volume: Some(0.5),
            rate: Some(48_000),
            ..Device::default()
        }
    }

    fn good_sound() -> Sound {
        Sound {
            device: Some(Some(speaker())),
            apps: Some(vec![("music".into(), 0.3, false)]),
            ..Sound::default()
        }
    }

    #[test]
    fn every_reason_for_silence_is_named() {
        let fine = no_sound(&good_sound());
        assert_eq!((fine.level, fine.steps.len()), (Good, 4));
        let with = |change: fn(&mut Sound, &mut Device)| {
            let (mut sound, mut device) = (good_sound(), speaker());
            change(&mut sound, &mut device);
            sound.device = Some(Some(device));
            no_sound(&sound)
        };
        assert_eq!(with(|_, d| d.muted = true).action, Action::SoundOn);
        assert_eq!(with(|_, d| d.volume = Some(0.01)).action, Action::SoundOn);
        let app = with(|s, _| s.apps = Some(vec![("music".into(), 0.0, true)]));
        assert_eq!(app.action, Action::AppSound("music".into()));
        // The whole laptop is muted: that comes first, whatever else is wrong.
        let both = with(|s, d| {
            d.muted = true;
            d.screen = true;
            s.apps = Some(vec![("music".into(), 0.0, true)]);
        });
        assert_eq!(both.action, Action::SoundOn);
        assert!(with(|_, d| d.screen = true).title.contains("screen"));
        let call = with(|s, d| {
            d.rate = Some(16_000);
            s.talks = vec!["meeting".into()];
        });
        assert!(call.advice.contains("meeting"), "{}", call.advice);
        let none = no_sound(&Sound {
            device: Some(None),
            ..Sound::default()
        });
        assert_eq!(none.level, Danger);
        assert_eq!(no_sound(&Sound::default()).level, Unknown);
        assert!(
            with(|s, _| s.apps = Some(Vec::new()))
                .title
                .contains("nothing plays")
        );
    }

    fn good_talk() -> Talk {
        Talk {
            microphone: Some(Some(speaker())),
            cameras: Some(vec![("Camera".into(), 0)]),
            hear: Some(Allowed::Yes),
            see: Some(Allowed::Yes),
            ..Talk::default()
        }
    }

    #[test]
    fn microphone_and_camera_are_judged_apart() {
        assert_eq!(talk(&good_talk()).level, Good);
        let mut t = good_talk();
        t.see = Some(Allowed::NotPrograms);
        assert_eq!(talk(&t).action, Action::Open(Place::Camera));
        t.hear = Some(Allowed::NotYou);
        assert_eq!(talk(&t).action, Action::Open(Place::Microphone));
        let mut t = good_talk();
        t.cameras = Some(vec![("Camera".into(), 22)]);
        assert!(talk(&t).title.contains("switched off"));
        t.cameras = Some(Vec::new());
        assert_eq!(talk(&t).level, Warning, "not every laptop has one");
        let mut t = good_talk();
        t.using.1 = vec!["meeting".into()];
        assert!(talk(&t).advice.contains("Meeting"));
        let mut t = good_talk();
        t.microphone = Some(Some(Device {
            muted: true,
            ..speaker()
        }));
        assert_eq!(talk(&t).action, Action::MicrophoneOn);
        assert_eq!(talk(&Talk::default()).level, Unknown);
    }

    #[test]
    fn a_printer_says_what_it_needs() {
        let one = |state, waiting| Printer {
            name: "Office".into(),
            main: true,
            file: false,
            state,
            waiting,
        };
        let ask = |printers| {
            printing(&Printing {
                queue: Some(true),
                printers: Some(printers),
            })
        };
        assert_eq!(ask(vec![one(Paper::Ready, (0, 0, false))]).level, Good);
        for state in [
            Paper::Offline,
            Paper::Paused,
            Paper::NoPaper,
            Paper::Jam,
            Paper::Door,
            Paper::NoInk,
            Paper::Needs,
            Paper::Fault,
        ] {
            let answer = ask(vec![one(state, (1, 60, false))]);
            assert!(
                !answer.advice.is_empty() && answer.level != Good,
                "{state:?}"
            );
            assert!(
                !answer.title.contains("stuck and holds"),
                "{state:?} is the reason"
            );
        }
        assert!(
            ask(vec![one(Paper::Ready, (2, 9, false))])
                .title
                .contains("stuck")
        );
        assert_eq!(ask(vec![one(Paper::Ready, (2, 1, false))]).level, Good);
        let mut pdf = one(Paper::Ready, (0, 0, false));
        pdf.file = true;
        assert!(ask(vec![pdf.clone()]).title.contains("No real printer"));
        let mut real = one(Paper::Ready, (0, 0, false));
        real.main = false;
        assert!(ask(vec![pdf, real]).title.contains("into a file"));
        let off = printing(&Printing {
            queue: Some(false),
            printers: None,
        });
        assert!(off.title.contains("queue"));
    }
}
