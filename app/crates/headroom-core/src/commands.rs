//! Commands people look up on the web. Fixed here, never downloaded or typed, and shown with a word about whether
//! this laptop needs them now.

use crate::store::may_run;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    Internet,
    Windows,
    Devices,
    Power,
}

impl Topic {
    pub const ALL: [Topic; 4] = [
        Topic::Internet,
        Topic::Windows,
        Topic::Devices,
        Topic::Power,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Topic::Internet => "Internet",
            Topic::Windows => "Windows and the drive",
            Topic::Devices => "Sound, printer, Bluetooth, taskbar",
            Topic::Power => "Battery and sleep",
        }
    }
}

/// What a command can do to the laptop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Label {
    Look,
    Safe,
    Changes,
    Careful,
}

impl Label {
    pub fn word(self) -> &'static str {
        match self {
            Label::Look => "Only looks",
            Label::Safe => "Safe",
            Label::Changes => "Changes something",
            Label::Careful => "Be careful",
        }
    }
}

/// How Headroom finds out if a command fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    /// Only reads, so there is nothing to need.
    Look,
    /// Headroom cannot find out.
    Unknown,
    Names,
    Address,
    Proxy,
    Taskbar,
    Printer,
    Sound,
    Bluetooth,
    Devices,
    Sleep,
}

pub type Step = (&'static str, &'static [&'static str]);

#[derive(Debug)]
pub struct Command {
    pub name: &'static str,
    /// When it helps, in the person's words.
    pub when: &'static str,
    pub what: &'static str,
    pub undo: &'static str,
    pub time: &'static str,
    pub topic: Topic,
    pub label: Label,
    pub admin: bool,
    pub need: Need,
    /// Programs in Windows' own system folder, one after the other.
    pub steps: &'static [Step],
}

impl Command {
    /// What a person would type.
    pub fn text(&self) -> String {
        let one = |(program, words): &Step| {
            let mut line = program.trim_end_matches(".exe").to_string();
            for word in *words {
                line.push(' ');
                if word.contains(' ') {
                    line += &format!("\"{word}\"");
                } else {
                    line += word;
                }
            }
            line
        };
        self.steps.iter().map(one).collect::<Vec<_>>().join(" & ")
    }
}

const NOTHING: &str = "Nothing to undo.";

pub const COMMANDS: [Command; 27] = [
    Command {
        name: "Forget old website addresses",
        when: "One website does not open, or opens the wrong page, while others work.",
        what: "Windows remembers where websites are. This empties that list, and it fills itself again. People call it flushing DNS.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Internet,
        label: Label::Safe,
        admin: true,
        need: Need::Names,
        steps: &[("ipconfig.exe", &["/flushdns"])],
    },
    Command {
        name: "Ask the router for a new address",
        when: "Wi-Fi is connected but nothing loads.",
        what: "Gives back this laptop's address in your network and asks for a new one. The internet stops for some seconds.",
        undo: "Nothing to undo. The router gives an address again by itself.",
        time: "10 seconds",
        topic: Topic::Internet,
        label: Label::Changes,
        admin: true,
        need: Need::Address,
        steps: &[
            ("ipconfig.exe", &["/release"]),
            ("ipconfig.exe", &["/renew"]),
        ],
    },
    Command {
        name: "Show my network details",
        when: "Someone asks for your address, router or DNS.",
        what: "Lists every network connection of this laptop. It shows addresses, so look before you share it.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Internet,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("ipconfig.exe", &["/all"])],
    },
    Command {
        name: "Test the way to the internet",
        when: "Calls stutter or games lag.",
        what: "Sends ten tiny messages to a public server of Cloudflare and shows how long each answer took and how many were lost.",
        undo: NOTHING,
        time: "10 seconds",
        topic: Topic::Internet,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("ping.exe", &["-n", "10", "1.1.1.1"])],
    },
    Command {
        name: "See where the way gets slow",
        when: "The internet is slow and you want to show your provider where.",
        what: "Lists the stations between this laptop and a public server, with the time to each.",
        undo: NOTHING,
        time: "up to 1 minute",
        topic: Topic::Internet,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("tracert.exe", &["-d", "-h", "15", "-w", "800", "1.1.1.1"])],
    },
    Command {
        name: "Show my Wi-Fi signal",
        when: "Wi-Fi is slow in one room.",
        what: "Shows signal, speed and band of the Wi-Fi in use. Windows may ask for location to be on.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Internet,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("netsh.exe", &["wlan", "show", "interfaces"])],
    },
    Command {
        name: "Remove a stuck proxy",
        when: "Browsers say that a proxy server does not answer.",
        what: "Tells Windows' own services to go to the internet directly. Do not do this on a school or work laptop that needs a proxy.",
        undo: "Your school or work has to set its proxy again.",
        time: "1 second",
        topic: Topic::Internet,
        label: Label::Careful,
        admin: true,
        need: Need::Proxy,
        steps: &[("netsh.exe", &["winhttp", "reset", "proxy"])],
    },
    Command {
        name: "Repair Windows' network parts",
        when: "Nothing else helped, and other devices are online.",
        what: "Puts the parts that apps use to go online back to how they came with Windows. Some VPN programs must be installed again. Restart afterwards.",
        undo: "Cannot be undone. Install the VPN program again if it stops.",
        time: "5 seconds and a restart",
        topic: Topic::Internet,
        label: Label::Careful,
        admin: true,
        need: Need::Unknown,
        steps: &[("netsh.exe", &["winsock", "reset"])],
    },
    Command {
        name: "Set the clock",
        when: "Websites say that your clock is wrong or that they are not secure.",
        what: "Asks Windows' time server for the right time.",
        undo: NOTHING,
        time: "5 seconds",
        topic: Topic::Internet,
        label: Label::Safe,
        admin: true,
        need: Need::Unknown,
        steps: &[
            ("net.exe", &["start", "w32time"]),
            ("w32tm.exe", &["/resync"]),
        ],
    },
    Command {
        name: "Check Windows for damage",
        when: "Windows acts strangely or updates fail.",
        what: "Looks whether Windows has noted damage to its own files. Changes nothing.",
        undo: NOTHING,
        time: "10 seconds",
        topic: Topic::Windows,
        label: Label::Look,
        admin: true,
        need: Need::Look,
        steps: &[("dism.exe", &["/Online", "/Cleanup-Image", "/CheckHealth"])],
    },
    Command {
        name: "Repair Windows' own files",
        when: "The check for damage found something, or parts of Windows crash.",
        what: "Downloads good copies from Windows Update, then compares every Windows file and replaces broken ones. Your files are not touched. Keep the charger in.",
        undo: "Not needed. Only broken Windows files are replaced.",
        time: "15 to 40 minutes",
        topic: Topic::Windows,
        label: Label::Changes,
        admin: true,
        need: Need::Unknown,
        steps: &[
            ("dism.exe", &["/Online", "/Cleanup-Image", "/RestoreHealth"]),
            ("sfc.exe", &["/scannow"]),
        ],
    },
    Command {
        name: "Check the drive for errors",
        when: "Files do not open or the laptop was switched off by force.",
        what: "Looks through drive C: while you go on working. It only looks, and tells you if a repair is needed.",
        undo: NOTHING,
        time: "1 to 10 minutes",
        topic: Topic::Windows,
        label: Label::Look,
        admin: true,
        need: Need::Look,
        steps: &[("chkdsk.exe", &["C:", "/scan"])],
    },
    Command {
        name: "Make a restore point",
        when: "Before you try something you are not sure about.",
        what: "Saves how Windows is set up now, so you can go back. Your files are not part of it. Windows makes at most one a day this way.",
        undo: NOTHING,
        time: "1 minute",
        topic: Topic::Windows,
        label: Label::Safe,
        admin: true,
        need: Need::Unknown,
        steps: &[(
            r"WindowsPowerShell\v1.0\powershell.exe",
            &[
                "-NoProfile",
                "-Command",
                "Checkpoint-Computer -Description Headroom",
            ],
        )],
    },
    Command {
        name: "How big is the store of old updates",
        when: "Windows itself takes a lot of space.",
        what: "Shows how much space old updates use, and whether Windows recommends a clean-up.",
        undo: NOTHING,
        time: "1 to 3 minutes",
        topic: Topic::Windows,
        label: Label::Look,
        admin: true,
        need: Need::Look,
        steps: &[(
            "dism.exe",
            &["/Online", "/Cleanup-Image", "/AnalyzeComponentStore"],
        )],
    },
    Command {
        name: "List facts about this Windows",
        when: "A repair shop or support asks.",
        what: "Shows version, updates, memory and more. It includes your computer's name, so look before you share it.",
        undo: NOTHING,
        time: "10 seconds",
        topic: Topic::Windows,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("systeminfo.exe", &[])],
    },
    Command {
        name: "List frozen apps",
        when: "Something does not answer and you want to know what.",
        what: "Shows every app that Windows calls not responding.",
        undo: NOTHING,
        time: "2 seconds",
        topic: Topic::Windows,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("tasklist.exe", &["/fi", "status eq not responding"])],
    },
    Command {
        name: "Restart the taskbar",
        when: "The taskbar, the Start menu or the desktop is stuck.",
        what: "Closes and opens the part of Windows that draws them. Open folder windows close too. Your apps stay open.",
        undo: "Nothing to undo. Open your folders again.",
        time: "5 seconds",
        topic: Topic::Devices,
        label: Label::Changes,
        admin: false,
        need: Need::Taskbar,
        steps: &[
            ("taskkill.exe", &["/f", "/im", "explorer.exe"]),
            (r"..\explorer.exe", &[]),
        ],
    },
    Command {
        name: "Draw icons again",
        when: "Icons on the desktop are white or wrong.",
        what: "Tells Windows to load its small pictures again.",
        undo: NOTHING,
        time: "2 seconds",
        topic: Topic::Devices,
        label: Label::Safe,
        admin: false,
        need: Need::Unknown,
        steps: &[("ie4uinit.exe", &["-show"])],
    },
    Command {
        name: "Restart the sound",
        when: "There is no sound although the volume is up.",
        what: "Stops and starts the Windows part that plays sound. Apps may need to play again.",
        undo: NOTHING,
        time: "5 seconds",
        topic: Topic::Devices,
        label: Label::Changes,
        admin: true,
        need: Need::Sound,
        steps: &[
            ("net.exe", &["stop", "audiosrv"]),
            ("net.exe", &["start", "audiosrv"]),
        ],
    },
    Command {
        name: "Restart the printer queue",
        when: "Pages wait and nothing prints.",
        what: "Stops and starts the Windows part that sends pages to the printer.",
        undo: NOTHING,
        time: "5 seconds",
        topic: Topic::Devices,
        label: Label::Changes,
        admin: true,
        need: Need::Printer,
        steps: &[
            ("net.exe", &["stop", "spooler"]),
            ("net.exe", &["start", "spooler"]),
        ],
    },
    Command {
        name: "Restart Bluetooth",
        when: "Headphones or a mouse do not connect any more.",
        what: "Stops and starts the Windows part for Bluetooth. A Bluetooth mouse stops for some seconds.",
        undo: NOTHING,
        time: "5 seconds",
        topic: Topic::Devices,
        label: Label::Changes,
        admin: true,
        need: Need::Bluetooth,
        steps: &[
            ("net.exe", &["stop", "bthserv"]),
            ("net.exe", &["start", "bthserv"]),
        ],
    },
    Command {
        name: "List devices with a problem",
        when: "A camera, sound card or USB device does not work.",
        what: "Shows every device that Windows could not start, with the reason.",
        undo: NOTHING,
        time: "2 seconds",
        topic: Topic::Devices,
        label: Label::Look,
        admin: false,
        need: Need::Devices,
        steps: &[("pnputil.exe", &["/enum-devices", "/problem"])],
    },
    Command {
        name: "Look for new devices",
        when: "Something is plugged in and Windows did not notice.",
        what: "Tells Windows to look at everything that is connected.",
        undo: NOTHING,
        time: "10 seconds",
        topic: Topic::Devices,
        label: Label::Safe,
        admin: true,
        need: Need::Unknown,
        steps: &[("pnputil.exe", &["/scan-devices"])],
    },
    Command {
        name: "What keeps the laptop awake",
        when: "It does not go to sleep by itself.",
        what: "Names the app or driver that asks Windows to stay awake.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Power,
        label: Label::Look,
        admin: true,
        need: Need::Look,
        steps: &[("powercfg.exe", &["/requests"])],
    },
    Command {
        name: "What woke the laptop",
        when: "It was awake although you closed it.",
        what: "Shows the last thing that woke it, as far as Windows knows.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Power,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("powercfg.exe", &["/lastwake"])],
    },
    Command {
        name: "Which devices may wake it",
        when: "A mouse or the network wakes the laptop.",
        what: "Lists the devices that are allowed to.",
        undo: NOTHING,
        time: "1 second",
        topic: Topic::Power,
        label: Label::Look,
        admin: false,
        need: Need::Look,
        steps: &[("powercfg.exe", &["/devicequery", "wake_armed"])],
    },
    Command {
        name: "Switch off the hibernate file",
        when: "The drive is nearly full.",
        what: "Frees several GB. The laptop can then only sleep, not hibernate, and it starts a little slower. If the battery runs empty while it sleeps, open work is lost.",
        undo: "Run: powercfg /h on",
        time: "2 seconds",
        topic: Topic::Power,
        label: Label::Careful,
        admin: true,
        need: Need::Sleep,
        steps: &[("powercfg.exe", &["/h", "off"])],
    },
];

/// What Headroom saw on this laptop. None means that it could not find out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub connected: Option<bool>,
    pub names_work: Option<bool>,
    pub page_works: Option<bool>,
    pub proxy: Option<bool>,
    pub taskbar_stuck: Option<bool>,
    /// True if the part of Windows runs.
    pub sound: Option<bool>,
    pub printer: Option<bool>,
    pub bluetooth: Option<bool>,
    pub pages_waiting: Option<usize>,
    pub broken_devices: Option<usize>,
    pub hibernate_file: Option<u64>,
    /// Free and total bytes of the Windows drive.
    pub space: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Needed,
    NotNow,
    /// Headroom cannot tell, or it only looks.
    Open,
}

/// Whether a command fits this laptop now, and why.
pub fn fit(need: Need, facts: &Facts) -> (Fit, String) {
    let part = |runs: Option<bool>, name: &str| match runs {
        Some(false) => (
            Fit::Needed,
            format!("The {name} part of Windows has stopped."),
        ),
        Some(true) => (
            Fit::NotNow,
            format!(
                "The {name} part of Windows is running. It can still be stuck, so try this if nothing else helped."
            ),
        ),
        None => (Fit::Open, String::new()),
    };
    let not = |text: &str| (Fit::NotNow, text.to_string());
    let yes = |text: &str| (Fit::Needed, text.to_string());
    match need {
        Need::Look | Need::Unknown => (Fit::Open, String::new()),
        Need::Names => match (facts.connected, facts.names_work) {
            (Some(false), _) => not("You are not connected to a network, so this cannot help."),
            (_, Some(false)) => yes("This laptop could not look up a website's address."),
            (_, Some(true)) => not("Looking up addresses works now."),
            _ => (Fit::Open, String::new()),
        },
        Need::Address => match (facts.connected, facts.names_work, facts.page_works) {
            (Some(false), ..) => not("You are not connected to a network. Connect first."),
            (_, Some(false), Some(false) | None) => yes("You are connected, but nothing answered."),
            (_, _, Some(true)) => not("Your internet works now."),
            _ => (Fit::Open, String::new()),
        },
        Need::Proxy => match (facts.proxy, facts.page_works) {
            (Some(true), Some(false)) => yes("A proxy is set, and the internet does not work."),
            (Some(true), _) => not("A proxy is set, and the internet works. Leave it."),
            (Some(false), _) => not("No proxy is set."),
            _ => (Fit::Open, String::new()),
        },
        Need::Taskbar => match facts.taskbar_stuck {
            Some(true) => yes("The taskbar does not answer."),
            Some(false) => not("The taskbar answers."),
            None => (Fit::Open, String::new()),
        },
        Need::Sound => part(facts.sound, "sound"),
        Need::Bluetooth => part(facts.bluetooth, "Bluetooth"),
        Need::Printer => match (facts.printer, facts.pages_waiting) {
            (Some(true), Some(count @ 1..)) => (
                Fit::Needed,
                format!(
                    "{count} {} waiting to print.",
                    if count == 1 {
                        "document is"
                    } else {
                        "documents are"
                    }
                ),
            ),
            (Some(true), Some(0)) => not("Nothing is waiting to print."),
            (runs, _) => part(runs, "printing"),
        },
        Need::Devices => match facts.broken_devices {
            Some(0) => not("Windows reports no device with a problem."),
            Some(1) => yes("Windows reports 1 device with a problem."),
            Some(count) => (
                Fit::Needed,
                format!("Windows reports {count} devices with a problem."),
            ),
            None => (Fit::Open, String::new()),
        },
        Need::Sleep => match (facts.hibernate_file, facts.space) {
            (None | Some(0), _) => not("There is no hibernate file."),
            (Some(size), Some((free, total))) if free.saturating_mul(10) < total => (
                Fit::Needed,
                format!(
                    "The drive is nearly full, and this file uses {}.",
                    crate::size_text(size)
                ),
            ),
            (Some(size), _) => (
                Fit::NotNow,
                format!(
                    "The file uses {}, and you have enough space.",
                    crate::size_text(size)
                ),
            ),
        },
    }
}

/// The commands that match what was typed, by everyday words or by the command itself.
pub fn matching(text: &str) -> Vec<usize> {
    let words: Vec<String> = text
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    let fits = |c: &Command| {
        if !may_run(c) {
            return false;
        }
        let all = format!("{} {} {} {}", c.name, c.when, c.what, c.text()).to_lowercase();
        words.iter().all(|w| all.contains(w.as_str()))
    };
    let exact: Vec<usize> = (0..COMMANDS.len())
        .filter(|i| fits(&COMMANDS[*i]))
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let texts: Vec<(&str, &str)> = COMMANDS.iter().map(|c| (c.name, c.when)).collect();
    let mut near = crate::words::rank(text, &texts);
    near.retain(|i| may_run(&COMMANDS[*i]));
    near
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_command_can_destroy_or_download_and_run() {
        for command in &COMMANDS {
            let text = command.text().to_lowercase();
            for bad in [
                "format ",
                "diskpart",
                "bcdedit",
                "reg ",
                "iex",
                "invoke-",
                "http:",
                "https:",
                "/resetbase",
                "del ",
                "rmdir",
                "chkdsk c: /r",
                "chkdsk c: /f",
                "set-mppreference",
                "disable",
                "vssadmin",
                "%",
                "|",
                ">",
                "^",
            ] {
                assert!(!text.contains(bad), "{text} has {bad}");
            }
            for (program, _) in command.steps {
                assert!(program.ends_with(".exe"), "{program}");
            }
            assert!(
                !command.when.is_empty() && !command.what.is_empty() && !command.time.is_empty()
            );
        }
    }

    #[test]
    fn what_changes_the_laptop_says_so() {
        for c in &COMMANDS {
            let looks = c.need == Need::Look;
            assert!(!looks || c.label == Label::Look, "{}", c.name);
            if c.label == Label::Careful {
                assert!(c.admin && c.undo != NOTHING, "{}", c.name);
            }
        }
    }

    #[test]
    fn a_healthy_laptop_needs_nothing() {
        let facts = Facts {
            connected: Some(true),
            names_work: Some(true),
            page_works: Some(true),
            proxy: Some(false),
            taskbar_stuck: Some(false),
            sound: Some(true),
            printer: Some(true),
            bluetooth: Some(true),
            pages_waiting: Some(0),
            broken_devices: Some(0),
            hibernate_file: Some(3 << 30),
            space: Some((100 << 30, 238 << 30)),
        };
        assert!(
            COMMANDS
                .iter()
                .all(|c| fit(c.need, &facts).0 != Fit::Needed)
        );
        let full = Facts {
            space: Some((5 << 30, 238 << 30)),
            names_work: Some(false),
            page_works: None,
            ..facts
        };
        let needed: Vec<_> = COMMANDS
            .iter()
            .filter(|c| fit(c.need, &full).0 == Fit::Needed)
            .map(|c| c.name)
            .collect();
        assert_eq!(
            needed,
            [
                "Forget old website addresses",
                "Ask the router for a new address",
                "Switch off the hibernate file"
            ]
        );
    }

    #[test]
    fn not_known_is_never_called_needed() {
        for c in &COMMANDS {
            assert_ne!(fit(c.need, &Facts::default()).0, Fit::Needed, "{}", c.name);
        }
    }

    #[test]
    fn people_find_it_by_their_own_words() {
        let first = |text: &str| matching(text).first().map(|i| COMMANDS[*i].name);
        assert_eq!(first("flush dns"), Some("Forget old website addresses"));
        assert_eq!(first("no sound"), Some("Restart the sound"));
        assert_eq!(first("sfc"), Some("Repair Windows' own files"));
        assert!(
            matching("sound").len() < 5,
            "the printer is not a sound problem"
        );
        assert_eq!(matching("").len(), COMMANDS.len());
        assert!(matching("qqqq").is_empty());
    }
}
