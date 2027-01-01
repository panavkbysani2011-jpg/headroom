//! Common problems in everyday words, with the safest first steps. Fixed text: nothing here changes the laptop.

use crate::{commands::COMMANDS, diagnose::Place, store::may_run};

pub struct Topic {
    pub title: &'static str,
    /// Other words people use for it.
    pub words: &'static str,
    pub steps: &'static str,
    pub place: Option<Place>,
    /// Safety first: these come before any other help.
    pub urgent: bool,
}

const fn topic(
    title: &'static str,
    words: &'static str,
    steps: &'static str,
    place: Place,
) -> Topic {
    Topic {
        title,
        words,
        steps,
        place: Some(place),
        urgent: false,
    }
}

const fn urgent(title: &'static str, words: &'static str, steps: &'static str) -> Topic {
    Topic {
        title,
        words,
        steps,
        place: None,
        urgent: true,
    }
}

pub const TOPICS: [Topic; 22] = [
    urgent(
        "Swollen battery, burning smell, smoke or a spill",
        "hot bulge lifted touchpad trackpad fire water liquid wet danger",
        "Unplug the laptop and switch it off now. Do not press or open it. Keep it away from things that burn, and take it to a repair shop.",
    ),
    urgent(
        "The drive clicks, or files vanish",
        "clicking grinding noise lost missing files hard disk broken corrupt",
        "Copy your important files to another place now. Do not clean, repair or restart again and again first, because a failing drive can stop for good.",
    ),
    urgent(
        "A message or caller asks for money or remote access",
        "scam virus popup pop-up warning call support ransom locked bank password",
        "Do not pay, call or install anything. Never paste a command that a stranger or a web page gives you, not even to prove you are human. Close the browser. If someone already had access, disconnect from the internet and change your passwords from another device. Ask a person you trust.",
    ),
    topic(
        "The laptop is slow or stutters",
        "lag sluggish hang heavy game games video typing delay wait",
        "1. Press \"Why is it slow?\" above. It measures for a few seconds and names the cause. 2. Close what you do not need. 3. Turn on automatic help on the Home page, so it is found by itself next time.",
        Place::Apps,
    ),
    topic(
        "The internet is slow or does not work",
        "wifi network website page load connect connection router browser online download",
        "1. Press \"Is it my internet?\" above. It tells whether the laptop, the router or the website is the problem. 2. Turn Wi-Fi off and on. 3. Turn the router off for half a minute.",
        Place::Network,
    ),
    topic(
        "The screen is black or frozen, but the laptop is on",
        "blank dark stuck hang nothing shows display picture gone keys",
        "1. Press the Windows key, Ctrl, Shift and B together. The screen blinks once and Windows starts the graphics part again. 2. Press Ctrl, Alt and Delete. If a blue page appears, choose Task Manager and close the app that is stuck. 3. Only if nothing reacts for some minutes, hold the power button for ten seconds. Work that was not saved is lost then.",
        Place::Display,
    ),
    topic(
        "No sound",
        "speaker headphones audio mute quiet volume hear",
        "1. Press the volume key and check that sound is not muted. 2. In the sound settings, choose the right speaker or headset. 3. Unplug the headset and plug it in again.",
        Place::Sound,
    ),
    topic(
        "The microphone does not work",
        "mic voice call meeting nobody hears me",
        "1. Look for a mute switch on the headset. 2. Allow apps to use the microphone. 3. Choose the right microphone in the app you use for calls.",
        Place::Microphone,
    ),
    topic(
        "The camera does not work",
        "webcam black picture video call meeting",
        "1. Look for a slider or a key that covers the camera. 2. Close other apps that may be using it. 3. Allow apps to use the camera.",
        Place::Camera,
    ),
    topic(
        "Bluetooth does not connect",
        "headset earbuds mouse keyboard pair wireless",
        "1. Charge the device and turn it off and on. 2. Turn Bluetooth off and on. 3. Remove the device and pair it again.",
        Place::Bluetooth,
    ),
    topic(
        "A USB stick or device is not found",
        "usb stick pen drive flash card reader external hard disk cable port plug not recognised detected",
        "1. Take it out, wait ten seconds and use another port, without a hub. 2. Try another cable, because some cables only charge. 3. If Windows asks to format it, say no as long as you need the files.",
        Place::Storage,
    ),
    topic(
        "My files are only on this laptop",
        "backup back up copy lose lost files cloud onedrive drive breaks stolen safe save twice",
        "1. Copy what you cannot replace to a USB drive. 2. Turn on Windows Backup for Desktop, Documents and Pictures. 3. Try to open a file from the copy once.",
        Place::Backup,
    ),
    topic(
        "The printer does not print",
        "print paper scanner offline queue",
        "1. Turn the printer off and on. 2. Check that it is on the same Wi-Fi. 3. Open the printer in the settings and cancel jobs that are stuck.",
        Place::Printers,
    ),
    topic(
        "A second screen stays black",
        "monitor external display projector hdmi tv black screen",
        "1. Press Windows and P, then choose Extend or Duplicate. 2. Check the cable and the input chosen on the screen. 3. Look for it in the display settings.",
        Place::Display,
    ),
    topic(
        "The battery empties fast",
        "drain power charge short life dies unplugged",
        "1. Lower the brightness. 2. See which apps use the most battery. 3. Turn on battery saver. The Battery page here shows how worn the battery is.",
        Place::Battery,
    ),
    topic(
        "Hot and loud",
        "fan noise heat temperature warm burning lap",
        "1. Press \"Why is it slow?\" above to see which app works hard. 2. Use a hard, flat surface. 3. Keep the air vents free of dust.",
        Place::Power,
    ),
    topic(
        "Starting takes very long",
        "boot startup slow start turn on login sign in",
        "1. Turn off apps you do not need at the start. 2. Choose Restart once, so updates can finish. 3. If it began after installing something, remove that.",
        Place::Startup,
    ),
    topic(
        "The drive is full",
        "storage space disk full no room red delete memory full",
        "1. Empty the Recycle Bin. 2. Look at the largest groups in the storage settings. 3. Remove apps and games you do not use. Never delete files you do not know.",
        Place::Storage,
    ),
    topic(
        "Windows Update is stuck",
        "update fails error restart percent installing",
        "1. Leave it on and plugged in for an hour. 2. Choose Restart, then try again. 3. Free some space, because updates need room.",
        Place::Update,
    ),
    topic(
        "An app will not open or keeps closing",
        "crash crashes error program game does not start",
        "1. If its window is there but empty, black or stuck: choose it under Apps, then Start it again. 2. Restart the laptop. 3. Update the app. 4. In the list of installed apps, choose the app, then Repair if it is offered. Reset would delete the app's data.",
        Place::Apps,
    ),
    topic(
        "Too many pop-ups",
        "notifications ads advert browser strange annoying",
        "1. See which app or website sends them and turn it off. 2. Remove browser add-ons you did not choose. 3. Run a scan if the browser acts strangely.",
        Place::Notifications,
    ),
    topic(
        "I think I have a virus",
        "malware infected hacked strange defender antivirus scan",
        "1. Open Windows Security and run a quick scan. 2. Do not install a \"cleaner\" from an advert. 3. Change important passwords from another device.",
        Place::Security,
    ),
];

/// Which tools help with a problem, those that only look first. They stand inside it.
pub fn tools(title: &str) -> Vec<usize> {
    let has = |word: &str| title.contains(word);
    let names: &[&str] = if has("drive clicks") {
        &["Check the drive for errors"]
    } else if has("slow or stutters") {
        &["List frozen apps", "Check Windows for damage"]
    } else if has("internet is slow") {
        &[
            "Show my network details",
            "Test the way to the internet",
            "See where the way gets slow",
            "Show my Wi-Fi signal",
            "Forget old website addresses",
            "Ask the router for a new address",
            "Remove a stuck proxy",
            "Set the clock",
            "Repair Windows' network parts",
        ]
    } else if has("black or frozen") {
        &[
            "List frozen apps",
            "Restart the taskbar",
            "Draw icons again",
        ]
    } else if has("No sound") || has("microphone") {
        &["List devices with a problem", "Restart the sound"]
    } else if has("camera") || has("second screen") || has("USB stick") {
        &["List devices with a problem", "Look for new devices"]
    } else if has("Bluetooth") {
        &[
            "List devices with a problem",
            "Look for new devices",
            "Restart Bluetooth",
        ]
    } else if has("printer") {
        &["Restart the printer queue"]
    } else if has("battery empties") || has("Hot and loud") {
        &[
            "What keeps the laptop awake",
            "What woke the laptop",
            "Which devices may wake it",
        ]
    } else if has("drive is full") {
        &[
            "How big is the store of old updates",
            "Switch off the hibernate file",
        ]
    } else if has("Update is stuck") {
        &[
            "List facts about this Windows",
            "Check Windows for damage",
            "Make a restore point",
            "Repair Windows' own files",
        ]
    } else if has("will not open") {
        &["Check Windows for damage", "Repair Windows' own files"]
    } else {
        &[]
    };
    let number = |name: &&str| COMMANDS.iter().position(|c| c.name == *name && may_run(c));
    names.iter().filter_map(number).collect()
}

/// Topics that match every word typed. If none does, those that fit the sentence best.
pub fn find(search: &str) -> Vec<&'static Topic> {
    let lower = search.to_lowercase();
    let exact: Vec<&Topic> = TOPICS
        .iter()
        .filter(|t| {
            let text = format!("{} {}", t.title, t.words).to_lowercase();
            let words = text.split(|c: char| !c.is_alphanumeric());
            lower
                .split_whitespace()
                .all(|part| words.clone().any(|word| word.starts_with(part)))
        })
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let texts = TOPICS.each_ref().map(|t| (t.title, t.words));
    crate::words::rank(search, &texts)
        .into_iter()
        .map(|i| &TOPICS[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_words_find_the_topic() {
        for (search, title) in [
            ("mic", "The microphone does not work"),
            (
                "black screen",
                "The screen is black or frozen, but the laptop is on",
            ),
            ("disk full", "The drive is full"),
            ("fan", "Hot and loud"),
            (
                "burning smell",
                "Swollen battery, burning smell, smoke or a spill",
            ),
        ] {
            assert_eq!(find(search)[0].title, title, "{search}");
        }
        assert_eq!(find("").len(), TOPICS.len());
        assert!(find("zzz").is_empty());
    }

    /// These sentences were made up for the test. They are not from users.
    #[test]
    fn whole_sentences_find_the_topic_too() {
        let cases = [
            (
                "my laptop is so laggy when i play games",
                "The laptop is slow",
            ),
            ("why does everything stutter", "The laptop is slow"),
            ("typing is really slow", "The laptop is slow"),
            ("wifi doesn't work", "The internet"),
            ("websites take forever to load", "The internet"),
            ("the internet keeps dropping", "The internet"),
            ("i can't hear anything from my speakers", "No sound"),
            ("nobody can hear me in a meeting", "The microphone"),
            ("my webcam shows nothing", "The camera"),
            ("earbuds won't pair", "Bluetooth"),
            ("my pen drive does not show up", "A USB stick"),
            ("my prnter is offline", "The printer"),
            ("the projector shows nothing", "A second screen"),
            ("battery dies after an hour", "The battery"),
            ("the fan is so loud", "Hot and loud"),
            ("it is overheating", "Hot and loud"),
            ("booting takes ages", "Starting takes"),
            ("i have no storage left", "The drive is full"),
            ("the update is stuck at 30 percent", "Windows Update"),
            ("a game crashes all the time", "An app will not open"),
            ("annoying ads everywhere", "Too many pop-ups"),
            ("i think i got hacked", "I think I have a virus"),
            ("my screen froze", "The screen is black"),
            ("i spilled water on it", "Swollen battery"),
            (
                "someone called and wants my password",
                "A message or caller",
            ),
            ("the hard disk makes a clicking sound", "The drive clicks"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(said, title)| {
                let found = find(said);
                let good = found.first().is_some_and(|t| t.title.starts_with(title));
                (!good).then(|| {
                    let got: Vec<&str> = found.iter().map(|t| t.title).collect();
                    format!("{said}: {got:?}")
                })
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_tool_stands_in_a_problem() {
        let inside: Vec<usize> = TOPICS.iter().flat_map(|t| tools(t.title)).collect();
        for (i, command) in COMMANDS.iter().enumerate() {
            assert!(inside.contains(&i), "{} helps with nothing", command.name);
        }
        assert!(tools("The internet is slow or does not work").len() == 9);
        assert!(tools("I think I have a virus").is_empty());
    }

    #[test]
    fn urgent_topics_come_first_and_never_send_anyone_to_a_settings_page() {
        let first = TOPICS.iter().position(|t| !t.urgent).expect("some");
        assert!(TOPICS[first..].iter().all(|t| !t.urgent));
        assert!(TOPICS[..first].iter().all(|t| t.place.is_none()));
    }
}
