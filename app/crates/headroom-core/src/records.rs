//! What Windows wrote down about trouble, in plain words. Two things at the same time are never called cause and effect
//! here. One table says which records count; the question to Windows and the reading both come from it.

use crate::{cases, checkup::Level, deep::Detail, diagnose::Place, plain_name};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Trouble {
    /// The laptop's own firmware held the processor back. `value` is for how many seconds.
    Firmware,
    /// The drive says itself that it is failing.
    Failing,
    /// The drive answered wrongly or too late. `name` is the drive.
    Drive,
    /// Windows waited for the drive much longer than normal.
    Slow,
    /// The list of files on a drive is damaged.
    Files,
    /// Windows signed the person in with an empty profile for one time.
    Profile,
    /// Windows ended without shutting down. `value` is the number of the blue screen, or 0. `part` is "button" or
    /// "sleep" if Windows says so.
    Sudden,
    /// Somebody or something asked for a restart. `name` is the program.
    Planned,
    /// The driver that Windows suspects after a blue screen, in `name`.
    Suspect,
    /// It switched itself off because it was too hot.
    Hot,
    /// A part reported a mistake. `value` is 1 if it could not be put right.
    Part,
    /// The memory test of Windows found damage.
    BadMemory,
    /// Almost no memory was left. `name` is the app that held the most.
    Memory,
    /// Windows suspects that an app does not give back what it takes.
    Leak,
    /// The graphics driver stopped and started again.
    Graphics,
    /// The taskbar and the folders ended and came back.
    Shell,
    Crash,
    Freeze,
    /// A program in the background ended by itself.
    Service,
    /// An app held up shutting down. `value` is milliseconds.
    SlowEnd,
    /// An update did not go in.
    Update,
    /// The Wi-Fi refused or could not be reached. `code` is the reason of Windows.
    Wifi,
    /// The Wi-Fi went away. Counts only if it came back soon, see `settle`.
    Dropped,
    /// The Wi-Fi is there again. Only to judge `Dropped`.
    Joined,
    /// The laptop went to sleep. Only to judge `Dropped`.
    Asleep,
    /// Windows asked for the address of a site and got no answer.
    Names,
    /// Another device in the network has the same address.
    Address,
    /// No connection was left to give away. An app opens too many.
    Ports,
    /// The Bluetooth part failed.
    Bluetooth,
    /// An app could not start. `part` is the file that is missing.
    WontStart,
    /// An app could not be installed or removed.
    Install,
    /// The virus protection of Windows found something and dealt with it.
    Threat,
    /// The virus protection found something and could not remove it.
    ThreatLeft,
    /// Windows deleted its restore points.
    Copies,
    /// A document was not printed.
    Print,
}

impl Trouble {
    pub const ALL: [Trouble; 35] = [
        Trouble::Firmware,
        Trouble::Failing,
        Trouble::Drive,
        Trouble::Slow,
        Trouble::Files,
        Trouble::Profile,
        Trouble::Sudden,
        Trouble::Planned,
        Trouble::Suspect,
        Trouble::Hot,
        Trouble::Part,
        Trouble::BadMemory,
        Trouble::Memory,
        Trouble::Leak,
        Trouble::Graphics,
        Trouble::Shell,
        Trouble::Crash,
        Trouble::Freeze,
        Trouble::Service,
        Trouble::SlowEnd,
        Trouble::Update,
        Trouble::Wifi,
        Trouble::Dropped,
        Trouble::Joined,
        Trouble::Asleep,
        Trouble::Names,
        Trouble::Address,
        Trouble::Ports,
        Trouble::Bluetooth,
        Trouble::WontStart,
        Trouble::Install,
        Trouble::Threat,
        Trouble::ThreatLeft,
        Trouble::Copies,
        Trouble::Print,
    ];

    /// How it is kept in the file. Never changed later.
    pub fn word(self) -> &'static str {
        match self {
            Trouble::Firmware => "firmware",
            Trouble::Failing => "failing",
            Trouble::Drive => "drive",
            Trouble::Slow => "slow",
            Trouble::Files => "files",
            Trouble::Profile => "profile",
            Trouble::Sudden => "sudden",
            Trouble::Planned => "planned",
            Trouble::Suspect => "suspect",
            Trouble::Hot => "hot",
            Trouble::Part => "part",
            Trouble::BadMemory => "badmemory",
            Trouble::Memory => "memory",
            Trouble::Leak => "leak",
            Trouble::Graphics => "graphics",
            Trouble::Shell => "shell",
            Trouble::Crash => "crash",
            Trouble::Freeze => "freeze",
            Trouble::Service => "service",
            Trouble::SlowEnd => "slowend",
            Trouble::Update => "update",
            Trouble::Wifi => "wifi",
            Trouble::Dropped => "dropped",
            Trouble::Joined => "joined",
            Trouble::Asleep => "asleep",
            Trouble::Names => "names",
            Trouble::Address => "address",
            Trouble::Ports => "ports",
            Trouble::Bluetooth => "bluetooth",
            Trouble::WontStart => "wontstart",
            Trouble::Install => "install",
            Trouble::Threat => "threat",
            Trouble::ThreatLeft => "threatleft",
            Trouble::Copies => "copies",
            Trouble::Print => "print",
        }
    }

    /// Files can be lost, so this cannot wait until somebody looks.
    pub fn is_danger(self) -> bool {
        matches!(self, Trouble::Failing | Trouble::Files)
    }
}

/// Whose file it was in which an app broke.
#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Whose {
    #[default]
    Unknown,
    App,
    Windows,
    Driver,
    /// Another program, by the name of its folder.
    Other(String),
}

impl Whose {
    /// How it is kept in the file. A name is never one of the words, because it has a mark in front.
    pub fn word(&self) -> String {
        match self {
            Whose::Unknown => String::new(),
            Whose::App => "app".into(),
            Whose::Windows => "windows".into(),
            Whose::Driver => "driver".into(),
            Whose::Other(name) => format!(":{name}"),
        }
    }

    pub fn from_word(word: &str) -> Self {
        match word {
            "app" => Whose::App,
            "windows" => Whose::Windows,
            "driver" => Whose::Driver,
            _ => word
                .strip_prefix(':')
                .map_or(Whose::Unknown, |name| Whose::Other(name.into())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Seconds since 1970.
    pub at: u64,
    pub what: Trouble,
    pub name: String,
    /// For a crash the place in the file.
    pub value: u64,
    /// The file in which an app broke, without its folder.
    pub part: String,
    pub whose: Whose,
    /// The code of a crash or of an update.
    pub code: u32,
}

impl Record {
    pub fn new(what: Trouble) -> Self {
        Record {
            at: 0,
            what,
            name: String::new(),
            value: 0,
            part: String::new(),
            whose: Whose::Unknown,
            code: 0,
        }
    }
}

/// The records that count. What is not in here stays unseen: most warnings of Windows mean nothing.
const KNOWN: [(&str, &str, &[u32]); 23] = [
    (
        "System",
        "Microsoft-Windows-Kernel-Power",
        &[41, 42, 86, 88, 506],
    ),
    ("System", "disk", &[7, 11, 51, 52, 153, 154]),
    ("System", "Ntfs", &[55]),
    ("System", "Microsoft-Windows-Ntfs", &[55]),
    ("System", "stornvme", &[129]),
    ("System", "storahci", &[129]),
    ("System", "iaStorAC", &[129]),
    ("System", "iaStorAVC", &[129]),
    ("System", "iaStorVD", &[129]),
    ("System", "Display", &[4097, 4101]),
    ("System", "Microsoft-Windows-Kernel-Processor-Power", &[37]),
    (
        "System",
        "Microsoft-Windows-Resource-Exhaustion-Detector",
        &[2004],
    ),
    (
        "System",
        "Microsoft-Windows-WHEA-Logger",
        &[1, 17, 18, 19, 20, 46, 47],
    ),
    ("System", "User32", &[1074]),
    (
        "System",
        "Microsoft-Windows-WER-SystemErrorReporting",
        &[1019],
    ),
    (
        "System",
        "Microsoft-Windows-MemoryDiagnostics-Results",
        &[1102, 1202],
    ),
    ("System", "winsrvext", &[100, 101]),
    (
        "System",
        "Service Control Manager",
        &[7000, 7009, 7023, 7024, 7031, 7034],
    ),
    ("System", "Microsoft-Windows-WindowsUpdateClient", &[20]),
    ("Application", "Application Error", &[1000]),
    ("Application", "Application Hang", &[1002]),
    ("Application", "Windows Error Reporting", &[1001]),
    (
        "Application",
        "Microsoft-Windows-User Profiles Service",
        &[1511, 1515],
    ),
];
/// The same, for sources with more than one name or place.
const MORE: [(&str, &str, &[u32]); 13] = [
    (
        "Microsoft-Windows-WLAN-AutoConfig/Operational",
        "Microsoft-Windows-WLAN-AutoConfig",
        &[8001, 8002, 8003],
    ),
    ("System", "Microsoft-Windows-DNS-Client", &[1014]),
    ("System", "Tcpip", &[4199, 4227, 4231, 4266]),
    ("System", "BTHUSB", &[17]),
    ("System", "Application Popup", &[26]),
    ("Application", "MsiInstaller", &[11708, 11725]),
    (
        "Microsoft-Windows-Windows Defender/Operational",
        "Microsoft-Windows-Windows Defender",
        &[1116, 1118, 1119],
    ),
    ("System", "volsnap", &[25, 36]),
    (
        "Microsoft-Windows-PrintService/Admin",
        "Microsoft-Windows-PrintService",
        &[372],
    ),
    ("System", "Microsoft-Windows-Dhcp-Client", &[1005]),
    ("Application", "ESENT", &[508, 510, 533]),
    ("Application", "Microsoft-Windows-Winlogon", &[1002]),
    ("Application", "Winlogon", &[1002]),
];

/// One question for everything, in the language of Windows. `seconds`: how far back, or None for no limit.
pub fn question(seconds: Option<u64>) -> String {
    let time = seconds.map_or_else(String::new, |s| {
        format!(
            "TimeCreated[timediff(@SystemTime) &lt;= {}] and ",
            s.saturating_mul(1000)
        )
    });
    let mut text = String::from("<QueryList><Query Id='0'>");
    for (log, source, ids) in KNOWN.iter().chain(&MORE) {
        let ids: Vec<String> = ids.iter().map(|id| format!("EventID={id}")).collect();
        text += &format!(
            "<Select Path='{log}'>*[System[{time}Provider[@Name='{source}'] and ({})]]</Select>",
            ids.join(" or ")
        );
    }
    text + "</Query></QueryList>"
}

/// Seconds since 1970 of "2026-12-23T10:35:04.0169570Z".
pub(crate) fn seconds(text: &str) -> Option<u64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    // Days since 1970, counting years from March so that the leap day comes last.
    let year = if month < 3 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + of_year - 719_468;
    let time = number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?;
    u64::try_from(days * 86_400 + time).ok()
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}

/// The value with this name, or the one at this place if the names are missing, as in older records.
fn data(xml: &str, name: &str, place: usize) -> Option<String> {
    let named = between(xml, &format!("<Data Name='{name}'>"), "</Data>");
    let found = named.or_else(|| between(xml.split("<Data>").nth(place + 1)?, "", "</Data>"))?;
    Some(unescape(found))
}

/// Text from inside XML as it was before.
pub fn unescape(text: &str) -> String {
    let plain = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&apos;", "'"),
        ("&quot;", "\""),
    ];
    let text = plain
        .iter()
        .fold(text.to_string(), |text, (from, to)| text.replace(from, to));
    text.replace("&amp;", "&")
}

/// "C:\\Program Files\\Maker\\app.exe" gives "Maker", and the same for the other places where programs live.
pub fn home(path: &str) -> Option<&str> {
    const PLACES: [&str; 8] = [
        r"\program files\windowsapps\",
        r"\program files\common files\",
        r"\program files (x86)\common files\",
        r"\program files\",
        r"\program files (x86)\",
        r"\appdata\local\programs\",
        r"\appdata\local\",
        r"\appdata\roaming\",
    ];
    let small = path.to_ascii_lowercase();
    let start = PLACES
        .iter()
        .find_map(|place| Some(small.find(place)? + place.len()))?;
    let folder = path.get(start..)?.split_once('\\')?.0;
    // Installers unpack their parts there, so it says nothing about who made them.
    if folder.eq_ignore_ascii_case("temp") {
        return None;
    }
    // Store apps carry their version behind the name.
    Some(folder.split('_').next().unwrap_or(folder))
}

/// Whose file it was, by the folder that it lies in.
fn whose(app: &str, part: &str) -> Whose {
    let small = part.to_ascii_lowercase();
    let folder = |path: &str| path.rsplit_once('\\').map(|(f, _)| f.to_ascii_lowercase());
    if small.contains(r"\driverstore\") || small.ends_with(".sys") {
        Whose::Driver
    } else if small.get(1..).is_some_and(|p| p.starts_with(r":\windows\")) {
        Whose::Windows
    } else if folder(part).is_some() && folder(part) == folder(app) {
        Whose::App
    } else {
        match (home(app), home(part)) {
            (Some(app), Some(part)) if app.eq_ignore_ascii_case(part) => Whose::App,
            (_, Some(part)) => Whose::Other(part.into()),
            _ => Whose::Unknown,
        }
    }
}

fn file(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// "9N0DX20HK701-Microsoft.WindowsTerminal" is a Store app, and its number says nothing.
fn update(title: &str) -> String {
    let title = match title.split_once('-') {
        // The maker stands before the point.
        Some((number, name)) if number.len() == 12 && !number.contains(' ') => {
            name.split_once('.').map_or(name, |(_, name)| name)
        }
        _ => title,
    };
    title.chars().take(60).collect()
}

/// One record as Windows gives it out.
pub fn read(xml: &str) -> Option<Record> {
    let source = between(xml, "<Provider Name='", "'")?;
    // The number can carry qualifiers: <EventID Qualifiers='32772'>153</EventID>
    let id: u32 = between(xml, "<EventID", "</EventID>")?
        .rsplit('>')
        .next()?
        .parse()
        .ok()?;
    let at = seconds(between(xml, "SystemTime='", "'")?)?;
    let named = |name: &str| data(xml, name, usize::MAX - 1).unwrap_or_default();
    let value = |name: &str| named(name).parse::<u64>().unwrap_or(0);
    let number = |text: &str| u64::from_str_radix(text.trim_start_matches("0x"), 16).unwrap_or(0);
    let make = |what, name: String, value| {
        Some(Record {
            at,
            name,
            value,
            ..Record::new(what)
        })
    };
    match (source, id) {
        // One line for each of the things the processor does at once. One is enough.
        ("Microsoft-Windows-Kernel-Processor-Power", 37) if value("Number") == 0 => make(
            Trouble::Firmware,
            String::new(),
            value("CapDurationInSeconds"),
        ),
        ("disk" | "stornvme" | "storahci" | "iaStorAC" | "iaStorAVC" | "iaStorVD", _) => {
            // \Device\Harddisk1\DR1
            let device = data(xml, "", 0).unwrap_or_default();
            let drive: String = device
                .split("Harddisk")
                .nth(1)
                .unwrap_or_default()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let what = if matches!(id, 52 | 154) {
                Trouble::Failing
            } else {
                Trouble::Drive
            };
            make(what, drive, 0)
        }
        ("Ntfs" | "Microsoft-Windows-Ntfs", _) => make(
            Trouble::Files,
            data(xml, "DriveName", 0).unwrap_or_default(),
            0,
        ),
        ("ESENT", _) => make(Trouble::Slow, String::new(), 0),
        ("Microsoft-Windows-User Profiles Service", _) => make(Trouble::Profile, String::new(), 0),
        ("Microsoft-Windows-Kernel-Power", 41) => {
            let part = if value("PowerButtonTimestamp") != 0
                || named("LongPowerButtonPressDetected") == "true"
            {
                "button"
            } else if value("SleepInProgress") != 0 || named("ConnectedStandbyInProgress") == "true"
            {
                "sleep"
            } else {
                ""
            };
            Some(Record {
                part: part.into(),
                ..make(Trouble::Sudden, String::new(), value("BugcheckCode"))?
            })
        }
        ("Microsoft-Windows-Kernel-Power", 42 | 506) => make(Trouble::Asleep, String::new(), 0),
        ("Microsoft-Windows-Kernel-Power", _) => make(Trouble::Hot, String::new(), 0),
        ("Microsoft-Windows-WLAN-AutoConfig", 8001) => make(Trouble::Joined, String::new(), 0),
        ("Microsoft-Windows-WLAN-AutoConfig", 8002) => Some(Record {
            code: value("ReasonCode") as u32,
            ..make(Trouble::Wifi, String::new(), 0)?
        }),
        // Every other reason is a wish of the person, such as another network.
        ("Microsoft-Windows-WLAN-AutoConfig", _) if value("ReasonCode") == 0 => {
            make(Trouble::Dropped, String::new(), 0)
        }
        ("Microsoft-Windows-DNS-Client", _) => make(Trouble::Names, String::new(), 0),
        ("Tcpip", 4199) | ("Microsoft-Windows-Dhcp-Client", 1005) => {
            make(Trouble::Address, String::new(), 0)
        }
        ("Tcpip", _) => make(Trouble::Ports, String::new(), 0),
        ("BTHUSB", _) => make(Trouble::Bluetooth, String::new(), 0),
        ("Application Popup", _) => {
            // "game.exe - System Error", and a text that names the missing file.
            let caption = data(xml, "Caption", 0)?;
            let (app, _) = caption.split_once(".exe - ")?;
            let text = data(xml, "Message", 1).unwrap_or_default();
            let part = text
                .split([' ', '"', '\'', '\\'])
                .map(|word| word.trim_end_matches(['.', ',']).to_lowercase())
                .find(|word| word.ends_with(".dll"));
            Some(Record {
                part: part.unwrap_or_default(),
                ..make(Trouble::WontStart, plain_name(file(app)), 0)?
            })
        }
        ("MsiInstaller", _) => {
            let text = data(xml, "", 0)?;
            let name = text
                .split_once(": ")
                .map_or(text.as_str(), |(_, rest)| rest);
            let name = name.split_once(" -- ").map_or(name, |(name, _)| name);
            make(Trouble::Install, name.trim().into(), 0)
        }
        ("Microsoft-Windows-Windows Defender", _) => make(
            if id == 1116 {
                Trouble::Threat
            } else {
                Trouble::ThreatLeft
            },
            named("Threat Name"),
            0,
        ),
        ("volsnap", _) => make(Trouble::Copies, String::new(), 0),
        ("Microsoft-Windows-PrintService", _) => make(Trouble::Print, String::new(), 0),
        ("User32", 1074) => {
            let program = data(xml, "param1", 0)?;
            let program = file(program.split(" (").next()?);
            make(Trouble::Planned, plain_name(program), 0)
        }
        ("Microsoft-Windows-WER-SystemErrorReporting", _) => {
            let driver = named("SuspectedDriver");
            let driver = if driver.is_empty() {
                data(xml, "param1", 0)?
            } else {
                driver
            };
            make(Trouble::Suspect, file(&driver).into(), 0)
        }
        ("Microsoft-Windows-WHEA-Logger", _) => make(
            Trouble::Part,
            String::new(),
            u64::from(matches!(id, 1 | 18 | 20 | 46)),
        ),
        ("Microsoft-Windows-MemoryDiagnostics-Results", _) => {
            make(Trouble::BadMemory, String::new(), 0)
        }
        ("Microsoft-Windows-Resource-Exhaustion-Detector", _) => make(
            Trouble::Memory,
            between(xml, "<Name>", "</Name>")
                .map(plain_name)
                .unwrap_or_default(),
            0,
        ),
        ("Display", _) => make(Trouble::Graphics, String::new(), 0),
        ("Microsoft-Windows-Winlogon" | "Winlogon", 1002) => make(Trouble::Shell, String::new(), 0),
        ("winsrvext", _) => {
            let program = data(xml, "ProcessImageFileNameWin32", 0)?;
            make(
                Trouble::SlowEnd,
                plain_name(file(&program)),
                data(xml, "ShutdownDuration", 1)?.parse().unwrap_or(0),
            )
        }
        ("Service Control Manager", _) => make(Trouble::Service, data(xml, "param1", 0)?, 0),
        ("Microsoft-Windows-WindowsUpdateClient", _) => Some(Record {
            code: number(&data(xml, "errorCode", 0)?) as u32,
            ..make(Trouble::Update, update(&data(xml, "updateTitle", 1)?), 0)?
        }),
        ("Application Error", 1000) => {
            let (app, part) = (named("AppPath"), named("ModulePath"));
            let place = data(xml, "FaultingOffset", 7).unwrap_or_default();
            Some(Record {
                part: data(xml, "ModuleName", 3)
                    .unwrap_or_default()
                    .to_lowercase(),
                whose: whose(&app, &part),
                code: number(&data(xml, "ExceptionCode", 6).unwrap_or_default()) as u32,
                ..make(
                    Trouble::Crash,
                    plain_name(&data(xml, "AppName", 0)?),
                    // Only used to compare, and the file that keeps it counts to 2^63.
                    number(&place) >> 1,
                )?
            })
        }
        ("Application Hang", 1002) => {
            make(Trouble::Freeze, plain_name(&data(xml, "AppName", 0)?), 0)
        }
        ("Windows Error Reporting", 1001) => {
            let first = data(xml, "P1", 5).unwrap_or_default();
            let kind = data(xml, "EventName", 2)?;
            match kind.as_str() {
                "GDIObjectLeak" => make(Trouble::Leak, plain_name(&first), 1),
                k if k.starts_with("RADAR_PRE_LEAK") => make(Trouble::Leak, plain_name(&first), 0),
                "LiveKernelEvent" => match number(&first) {
                    0x117 | 0x141 | 0x142 | 0x187 | 0x193 | 0x1a1 | 0x1a8 | 0x1b0 | 0x1b8
                    | 0x21c8 => make(Trouble::Graphics, String::new(), 0),
                    0x124 => make(Trouble::Part, String::new(), 0),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// Takes out what is only there to judge other records, and every lost Wi-Fi that was none: it counts if it came back
/// by itself within two minutes, and the laptop neither slept nor shut down around that time.
pub fn settle(all: &[Record]) -> Vec<Record> {
    let near = |at: u64, kinds: &[Trouble]| {
        all.iter()
            .any(|r| kinds.contains(&r.what) && r.at.abs_diff(at) <= 120)
    };
    let real = |record: &&Record| match record.what {
        Trouble::Joined | Trouble::Asleep => false,
        Trouble::Dropped => {
            let back = |r: &Record| {
                r.what == Trouble::Joined && r.at >= record.at && r.at - record.at <= 120
            };
            let ended = [Trouble::Asleep, Trouble::Planned, Trouble::Sudden];
            all.iter().any(back) && !near(record.at, &ended)
        }
        _ => true,
    };
    all.iter().filter(real).cloned().collect()
}

/// What the reason means that Windows gives when the Wi-Fi does not connect.
fn no_wifi(code: u32) -> &'static str {
    match code {
        294_912..=294_999 => "the password may be wrong",
        163_851 | 229_396 => "the network was not in reach",
        229_376..=229_400 => "the router broke it off",
        _ => "for a reason Windows does not explain",
    }
}

/// Why the laptop ended suddenly, in the words of a sentence that begins with a number: "2 with the power button".
fn ending(record: &Record, all: &[Record]) -> Option<&'static str> {
    let near = |what: Trouble, span: u64| {
        all.iter()
            .any(|r| r.what == what && r.at.abs_diff(record.at) <= span)
    };
    if record.value > 0 {
        Some("with a blue screen")
    } else if near(Trouble::Planned, 600) {
        // Asked for, only not finished in time.
        None
    } else if near(Trouble::Hot, 600) {
        Some("too hot")
    } else if record.part == "button" {
        Some("with the power button")
    } else if record.part == "sleep" {
        Some("while it slept or woke up")
    } else {
        Some("without power")
    }
}

fn times(count: usize) -> String {
    match count {
        1 => "Once".into(),
        n => format!("{n} times"),
    }
}

fn last(at: u64, now: u64) -> String {
    match now.saturating_sub(at) / 86_400 {
        0 => "last in the past 24 hours".into(),
        1 => "last 1 day ago".into(),
        days => format!("last {days} days ago"),
    }
}

/// "zoom 3 times, chrome once", the most first, at most four.
fn each(list: &[&Record]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for record in list {
        *counts.entry(record.name.as_str()).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let more = counts.len().saturating_sub(4);
    let mut words: Vec<String> = counts
        .iter()
        .take(4)
        .map(|(name, count)| format!("{name} {}", times(*count).to_lowercase()))
        .collect();
    if more > 0 {
        words.push(format!("{more} more"));
    }
    words.join(", ")
}

/// The lines of the summary that are about single apps.
pub const APP_LINES: [&str; 2] = ["Apps that stopped answering", "Apps that crashed"];

/// One record as a short sentence for a list. None if it says nothing to a person.
pub fn moment(record: &Record) -> Option<String> {
    use Trouble::{Crash, Freeze, Leak, Memory, SlowEnd, WontStart};
    let name = &match record.what {
        Crash | Freeze | Leak | SlowEnd | WontStart | Memory if !record.name.is_empty() => {
            crate::diagnose::plain(&record.name)
        }
        _ => record.name.clone(),
    };
    Some(match record.what {
        Trouble::Crash => format!("{name} crashed"),
        Trouble::Freeze => format!("{name} stopped answering"),
        Trouble::Leak => format!("{name} kept taking more and gave nothing back"),
        Trouble::Service => format!("{name} ended by itself in the background"),
        Trouble::SlowEnd => format!(
            "{name} held up shutting down for {} seconds",
            record.value / 1000
        ),
        Trouble::Update => format!("An update did not go in: {name}"),
        Trouble::Planned => format!("A restart or shutdown was asked for by {name}"),
        Trouble::Sudden => match (cases::stop(record.value), record.value) {
            (Some((_, words)), _) => format!("Blue screen: {words}"),
            (None, 0) => "The laptop ended without shutting down".into(),
            (None, number) => format!("Blue screen with the number {number:x}"),
        },
        Trouble::Memory if !name.is_empty() => {
            format!("Memory ran out, {name} held the most")
        }
        Trouble::Memory => "Memory ran out".into(),
        Trouble::Failing => "A drive said that it is failing".into(),
        Trouble::Drive => "A drive answered wrongly or too late".into(),
        Trouble::Slow => "Windows waited many seconds for the drive".into(),
        Trouble::Files => "The list of files on a drive was damaged".into(),
        Trouble::Profile => "Windows opened an empty profile".into(),
        Trouble::Hot => "It switched itself off because it was too hot".into(),
        Trouble::Part => "A part of the laptop reported a mistake".into(),
        Trouble::BadMemory => "The memory test found damage".into(),
        Trouble::Graphics => "The graphics driver restarted".into(),
        Trouble::Shell => "The taskbar and folders restarted".into(),
        Trouble::Firmware => "The laptop held its processor back".into(),
        Trouble::Wifi => format!("The Wi-Fi did not connect: {}", no_wifi(record.code)),
        Trouble::Dropped => "The Wi-Fi was gone for a moment".into(),
        Trouble::Names => "A site could not be found, nobody answered".into(),
        Trouble::Address => "Another device used the same network address".into(),
        Trouble::Ports => "No free network connection was left".into(),
        Trouble::Bluetooth => "Bluetooth failed".into(),
        Trouble::WontStart if !record.part.is_empty() => {
            format!("{name} could not start: {} is missing", record.part)
        }
        Trouble::WontStart => format!("{name} could not start"),
        Trouble::Install => format!("{name} could not be installed or removed"),
        Trouble::Threat => format!("Windows found harmful software: {name}"),
        Trouble::ThreatLeft => format!("Windows could not remove harmful software: {name}"),
        Trouble::Copies => "Windows deleted its restore points".into(),
        Trouble::Print => "A document was not printed".into(),
        Trouble::Suspect | Trouble::Joined | Trouble::Asleep => return None,
    })
}

/// One line for each kind of trouble, what matters most first. Empty if Windows wrote nothing down.
pub fn summary(records: &[Record], now: u64) -> Vec<Detail> {
    let mut kinds: BTreeMap<Trouble, Vec<&Record>> = BTreeMap::new();
    for record in records {
        kinds.entry(record.what).or_default().push(record);
    }
    let mut lines: Vec<(u8, Detail)> = kinds
        .into_iter()
        .filter_map(|(what, list)| line(what, &list, records, now))
        .collect();
    lines.sort_by_key(|(order, _)| *order);
    lines.into_iter().map(|(_, line)| line).collect()
}

fn line(what: Trouble, list: &[&Record], all: &[Record], now: u64) -> Option<(u8, Detail)> {
    let newest = list.iter().map(|r| r.at).max().unwrap_or(now);
    let simple = format!("{}, {}", times(list.len()), last(newest, now));
    let (order, name, value, text, place) = match what {
        Trouble::Drive => {
            let mut which: Vec<&str> = list.iter().map(|r| r.name.as_str()).collect();
            which.sort_unstable();
            which.dedup();
            which.retain(|name| !name.is_empty());
            let drive = if which.is_empty() {
                String::new()
            } else {
                format!(", drive {}", which.join(" and "))
            };
            let few = list.len() < 5;
            (
                if few { 6 } else { 0 },
                "A drive answered wrongly",
                simple + &drive,
                if few {
                    "A few of these can be a loose cable or a drive that was pulled out. If the number grows, copy your files to another place and have the drive checked. Disk Management shows which drive has this number."
                } else {
                    "This many can mean that a drive is failing. Copy your important files to another place first, today. Then have it checked. Disk Management shows which drive has this number."
                },
                None,
            )
        }
        Trouble::Files => (
            1,
            "Damaged list of files",
            simple,
            "Windows found a mistake in how files are listed on a drive. Copy what matters, then run Check the drive for errors on the page Fix a problem.",
            None,
        ),
        Trouble::Hot => (
            2,
            "Switched itself off, too hot",
            simple,
            "The laptop saved itself. Clean the fan and its slots, and use it on something hard. If it happens again, have the cooling checked.",
            None,
        ),
        Trouble::Firmware => {
            let hours = list.iter().map(|r| r.value).sum::<u64>() as f64 / 3600.0;
            let long = if hours < 1.0 {
                "one hour".into()
            } else {
                format!(
                    "about {hours:.0} hour{}",
                    if hours < 1.5 { "" } else { "s" }
                )
            };
            (
                3,
                "Processor held back by the laptop",
                format!("up to {long} together, {}", last(newest, now)),
                "Not Windows and not an app: the laptop's own firmware made the processor slower. The usual reasons are heat, a weak or different charger, or an old BIOS. Clean the fan slots, use the original charger, and look for a BIOS update on the page of the maker.",
                Some(Place::Power),
            )
        }
        Trouble::Sudden => {
            let mut ways: BTreeMap<&str, usize> = BTreeMap::new();
            for way in list.iter().filter_map(|r| ending(r, all)) {
                *ways.entry(way).or_default() += 1;
            }
            let (way, _) = ways.iter().max_by_key(|(_, count)| **count)?;
            let blue = list.iter().filter(|r| r.value > 0).max_by_key(|r| r.at);
            let suspect = all.iter().rfind(|r| r.what == Trouble::Suspect);
            let text = match (*way, blue) {
                (_, Some(blue)) => {
                    let why = cases::stop(blue.value).map_or_else(
                        || "Windows stopped with a blue screen.".into(),
                        |(_, words)| format!("The last blue screen came because {words}."),
                    );
                    let who = suspect.map_or_else(String::new, |r| {
                        format!(" Windows suspects the driver {}.", r.name)
                    });
                    format!("{why}{who} One can be chance. If it happens again, install the updates, and note what was connected.")
                }
                ("too hot", _) => {
                    "It switched off to save itself from heat. Clean the fan and its slots.".into()
                }
                ("with the power button", _) => "Somebody held the power button, usually because everything stood still. What stood still before is worth finding: look at the other lines from the same days.".into(),
                ("while it slept or woke up", _) => "It ended while it slept or woke up. The usual reasons are an empty battery, or a driver that does not wake up. Install the updates of the maker.".into(),
                _ => "The power was gone before Windows could shut down: an empty or worn battery, a loose charger, or a crash of the whole laptop.".into(),
            };
            let ways: Vec<String> = ways.iter().map(|(way, n)| format!("{n} {way}")).collect();
            return Some((
                4,
                Detail {
                    name: "Sudden restart",
                    value: format!("{simple}: {}", ways.join(", ")),
                    text,
                    level: Level::Warning,
                    place: None,
                },
            ));
        }
        Trouble::Planned | Trouble::Suspect | Trouble::Joined | Trouble::Asleep => return None,
        Trouble::Failing => (
            0,
            "A drive says that it is failing",
            simple,
            "This is the strongest warning Windows has. Copy the files you cannot lose to another place today. Then have the drive changed.",
            None,
        ),
        Trouble::Profile => (
            0,
            "Signed in with an empty profile",
            simple,
            "Windows could not open your own profile and gave you an empty one for that time. Your files are most likely still there. Save nothing important now, restart the laptop, and ask for help if it happens again.",
            None,
        ),
        Trouble::BadMemory => (
            1,
            "Damaged memory found",
            simple,
            "The memory test of Windows found a mistake. This can cause any kind of crash and damage files. Save your files to another place and have the memory changed.",
            None,
        ),
        Trouble::Slow => (
            6,
            "Windows waited long for the drive",
            simple,
            "The drive took many seconds for something that takes a moment. Now and then this is a busy drive. Often, it can mean that the drive is wearing out.",
            Some(Place::Storage),
        ),
        Trouble::Leak => (
            7,
            "Apps that keep taking more",
            each(list),
            "Windows itself suspects that these apps do not give back what they take. The longer they are open, the slower things get. Close and reopen them now and then, and update them.",
            Some(Place::Apps),
        ),
        Trouble::Shell => (
            8,
            "The taskbar and folders restarted",
            simple,
            "The part of Windows that draws the taskbar and the folders ended and came back. Your files are fine. If it happens often, something that adds itself to folders is the usual reason.",
            None,
        ),
        Trouble::Service => (
            11,
            "Background programs that ended by themselves",
            each(list),
            "They belong to an app or to Windows and usually start again alone. If something no longer works and its name is here, update or repair it.",
            Some(Place::Apps),
        ),
        Trouble::SlowEnd => (
            12,
            "Apps that hold up shutting down",
            each(list),
            "Windows had to wait more than 5 seconds for them when it shut down. Close them before you shut down, or do without them if you do not need them.",
            Some(Place::Apps),
        ),
        Trouble::Update => {
            let open = list.iter().filter(|r| r.code == 0x8007_3d02).count();
            (
                13,
                "Updates that did not go in",
                each(list),
                if open * 2 > list.len() {
                    "Most of them failed because the app was open. Close it, then look for updates again."
                } else {
                    "Windows tries again by itself. If the same one keeps failing, restart the laptop and look for updates."
                },
                Some(Place::Update),
            )
        }
        Trouble::Part => (
            5,
            "A part reported a mistake",
            simple,
            if list.iter().any(|r| r.value == 1) {
                "The processor, the memory or a slot failed so badly that it could not go on. Show this line to a repair shop."
            } else {
                "The processor, the memory or a slot noticed a fault and put it right. A few mean nothing. If the laptop also crashes, show this line to a repair shop."
            },
            None,
        ),
        Trouble::Memory => {
            let who = list.iter().rev().find(|r| !r.name.is_empty());
            (
                7,
                "Memory ran out",
                who.map_or(simple.clone(), |r| {
                    format!("{simple}, {} held the most", r.name)
                }),
                "Windows was close to closing apps. Close that app when you do not need it, or see Memory for what holds the rest.",
                None,
            )
        }
        Trouble::Graphics => (
            8,
            "The graphics driver restarted",
            simple,
            "The screen may have gone black for a moment. An update of the graphics driver often mends it.",
            Some(Place::Update),
        ),
        Trouble::Freeze => (
            9,
            "Apps that stopped answering",
            each(list),
            "Windows closed them or you did. If it is always the same app, update it, or repair it in the list of installed apps.",
            Some(Place::Apps),
        ),
        Trouble::Crash => (
            10,
            "Apps that crashed",
            each(list),
            "They ended by themselves. If it is always the same app, update it, or repair it in the list of installed apps.",
            Some(Place::Apps),
        ),
        Trouble::ThreatLeft => (
            0,
            "Harmful software is still there",
            each(list),
            "The protection of Windows found it and could not remove it. Open Windows Security, look at Protection history and choose what it offers. Do not sign in to your bank or mail until it is gone.",
            Some(Place::Security),
        ),
        Trouble::Threat => (
            5,
            "Harmful software found",
            each(list),
            "The protection of Windows found it and dealt with it. Protection history in Windows Security shows which file it was. If the same name comes back, run a full scan.",
            Some(Place::Security),
        ),
        Trouble::Dropped => (
            9,
            "The Wi-Fi goes away and comes back",
            simple,
            if list.len() < 5 {
                "Now and then this happens to everybody. Sleep does not count here."
            } else {
                "This often, it is usually a weak signal, a full channel or an old driver. Try it close to the router. If it stays, restart the router and look for a Wi-Fi driver."
            },
            Some(Place::Network),
        ),
        Trouble::Wifi => {
            let mut why: BTreeMap<&str, usize> = BTreeMap::new();
            for record in list {
                *why.entry(no_wifi(record.code)).or_default() += 1;
            }
            let most = why.iter().max_by_key(|(_, n)| **n).map_or("", |(w, _)| *w);
            (
                12,
                "The Wi-Fi did not connect",
                format!("{simple}, mostly {most}"),
                match most {
                    "the password may be wrong" => {
                        "Right-click the network in the list, choose Forget, and type the password again."
                    }
                    "the network was not in reach" => {
                        "It was too far away or switched off. This is normal when you move around."
                    }
                    _ => {
                        "Restart the router if it goes on. Other devices that have no trouble there mean it is this laptop: look for a Wi-Fi driver."
                    }
                },
                Some(Place::Network),
            )
        }
        Trouble::Names => (
            12,
            "Sites that were not found",
            simple,
            "Nobody answered when Windows asked for the address of a site. Usually it is the router or the provider. When it happens, Headroom empties the list of remembered addresses, because an old one can be the reason.",
            Some(Place::Network),
        ),
        Trouble::Address => (
            9,
            "Two devices with one network address",
            simple,
            "Another device has the address of this laptop, so both lose their connection now and then. Switch the Wi-Fi off and on. If it comes back, restart the router.",
            Some(Place::Network),
        ),
        Trouble::Ports => (
            9,
            "Network connections ran out",
            simple,
            "An app opened so many connections that none was left. Close the app that uses the network most, then restart the laptop.",
            Some(Place::Network),
        ),
        Trouble::Bluetooth => (
            12,
            "Bluetooth failed",
            simple,
            "Switch Bluetooth off and on. If it stays, shut the laptop down completely, wait a minute and start it again.",
            Some(Place::Bluetooth),
        ),
        Trouble::WontStart => (
            9,
            "Apps that could not start",
            each(list),
            "A file that the app needs is missing. Install the app again from the page of its maker. Never take a single file from a page that offers such files.",
            Some(Place::Apps),
        ),
        Trouble::Install => (
            13,
            "Apps that could not be installed or removed",
            each(list),
            "Restart the laptop and try again. If it is still there and you do not want it, the page of its maker often has a tool to remove it.",
            Some(Place::Apps),
        ),
        Trouble::Copies => (
            13,
            "Restore points deleted",
            simple,
            "Windows keeps them to go back after a bad update, and deletes them when their room is full. Your files are fine. More free space helps.",
            Some(Place::Storage),
        ),
        Trouble::Print => (
            13,
            "Documents that were not printed",
            simple,
            "Look whether the printer is on and in the same network. Then delete the waiting documents and print again.",
            Some(Place::Printers),
        ),
    };
    Some((
        order,
        Detail {
            name,
            value,
            text: text.into(),
            level: Level::Warning,
            place,
        },
    ))
}

/// What the battery lost while the laptop slept. Said only when it is more than Windows laptops should need: 1% an hour,
/// over at least two hours.
pub fn sleep_loss(hours: f64, before: u8, after: u8) -> Option<String> {
    let lost = f64::from(before.saturating_sub(after));
    if hours < 2.0 || lost / hours < 1.0 {
        return None;
    }
    Some(format!(
        "The battery lost {lost:.0}% while the laptop slept for {hours:.0} hours. Something may keep it awake. Shut it down before a long break, or use What keeps the laptop awake on the page Fix a problem."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(source: &str, id: u32, time: &str, data: &str) -> String {
        format!(
            "<Event><System><Provider Name='{source}' Guid='{{0}}'/><EventID Qualifiers='32772'>{id}</EventID>\
             <TimeCreated SystemTime='{time}'/></System><EventData>{data}</EventData></Event>"
        )
    }

    #[test]
    fn times_are_read_with_leap_days() {
        assert_eq!(seconds("1970-01-01T00:00:00.0Z"), Some(0));
        assert_eq!(seconds("2024-02-29T12:00:01.5Z"), Some(1_709_208_001));
        assert_eq!(seconds("2026-12-23T10:35:04.0169570Z"), Some(1_798_022_104));
        assert_eq!(seconds("soon"), None);
    }

    #[test]
    fn records_of_windows_are_read_with_and_without_names() {
        let day = "2026-12-23T10:35:04.0Z";
        let speed = |n: u32| {
            event(
                "Microsoft-Windows-Kernel-Processor-Power",
                37,
                day,
                &format!(
                    "<Data Name='Number'>{n}</Data><Data Name='CapDurationInSeconds'>27127</Data>"
                ),
            )
        };
        let one = read(&speed(0)).expect("read");
        assert_eq!((one.what, one.value), (Trouble::Firmware, 27_127));
        assert_eq!(read(&speed(7)), None, "the same event for another part");
        let drive = event(
            "disk",
            153,
            day,
            r"<Data>\Device\Harddisk1\DR1</Data><Data>0x1</Data>",
        );
        let drive = read(&drive).expect("read");
        assert_eq!((drive.what, drive.name.as_str()), (Trouble::Drive, "1"));
        for data in [
            "<Data Name='AppName'>A&amp;B.exe</Data>",
            "<Data>A&amp;B.exe</Data>",
        ] {
            let app = read(&event("Application Error", 1000, day, data)).expect("read");
            assert_eq!((app.what, app.name.as_str()), (Trouble::Crash, "a&b"));
        }
        assert_eq!(read(&event("Somebody", 1000, day, "")), None);
        assert_eq!(read("not a record"), None);
    }

    #[test]
    fn a_lost_wifi_counts_only_if_nothing_slept_and_it_came_back() {
        let at = |what, at| Record {
            at,
            ..Record::new(what)
        };
        let settled = |list: &[Record]| {
            let kinds: Vec<Trouble> = settle(list).iter().map(|r| r.what).collect();
            kinds
        };
        let (dropped, joined) = (at(Trouble::Dropped, 1000), at(Trouble::Joined, 1030));
        assert_eq!(
            settled(&[dropped.clone(), joined.clone()]),
            [Trouble::Dropped]
        );
        assert!(
            settled(std::slice::from_ref(&dropped)).is_empty(),
            "switched off"
        );
        assert!(settled(&[dropped.clone(), at(Trouble::Joined, 5000)]).is_empty());
        let slept = at(Trouble::Asleep, 990);
        assert!(settled(&[slept, dropped, joined, at(Trouble::Joined, 4000)]).is_empty());
    }

    #[test]
    fn network_and_missing_files_are_read() {
        let day = "2026-12-23T10:35:04.0Z";
        let wifi = |id, code: u32| {
            read(&event(
                "Microsoft-Windows-WLAN-AutoConfig",
                id,
                day,
                &format!("<Data Name='SSID'>my house</Data><Data Name='ReasonCode'>{code}</Data>"),
            ))
        };
        let refused = wifi(8002, 294_932).expect("read");
        assert!(
            moment(&refused)
                .expect("a line")
                .ends_with("the password may be wrong")
        );
        assert!(
            !format!("{refused:?}").contains("house"),
            "names of networks are not kept"
        );
        assert!(
            wifi(8003, 0).is_some() && wifi(8003, 3).is_none(),
            "a wish of the person"
        );
        let popup = event(
            "Application Popup",
            26,
            day,
            "<Data Name='Caption'>Game.exe - System Error</Data><Data Name='Message'>The code execution cannot proceed because VCRUNTIME140_1.dll was not found.</Data>",
        );
        let popup = read(&popup).expect("read");
        assert_eq!(
            moment(&popup).as_deref(),
            Some("Game could not start: vcruntime140_1.dll is missing")
        );
        let other = event(
            "Application Popup",
            26,
            day,
            "<Data Name='Caption'>Windows - Memory low</Data>",
        );
        assert_eq!(read(&other), None);
        let failed = event(
            "MsiInstaller",
            11708,
            day,
            "<Data>Product: Photo Tool -- Installation failed.</Data>",
        );
        assert_eq!(read(&failed).expect("read").name, "Photo Tool");
    }

    #[test]
    fn every_kind_becomes_one_line_and_the_worst_comes_first() {
        let now = 100 * 86_400;
        let make = |what, name: &str, value, days: u64| Record {
            at: now - days * 86_400,
            name: name.into(),
            value,
            ..Record::new(what)
        };
        let mut all = vec![
            make(Trouble::Crash, "zoom", 0, 3),
            make(Trouble::Crash, "zoom", 0, 1),
            make(Trouble::Crash, "notes", 0, 9),
            make(Trouble::Firmware, "", 27_000, 1),
            make(Trouble::Firmware, "", 9_000, 5),
            make(Trouble::Sudden, "", 0, 20),
            make(Trouble::Drive, "1", 0, 2),
        ];
        let lines = summary(&all, now);
        let names: Vec<_> = lines.iter().map(|l| l.name).collect();
        assert_eq!(
            names,
            [
                "Processor held back by the laptop",
                "Sudden restart",
                "A drive answered wrongly",
                "Apps that crashed"
            ]
        );
        assert_eq!(
            lines[0].value,
            "up to about 10 hours together, last 1 day ago"
        );
        assert_eq!(lines[3].value, "zoom 2 times, notes once");
        // Many of them are another matter.
        all.extend((0..6).map(|_| make(Trouble::Drive, "1", 0, 1)));
        let first = &summary(&all, now)[0];
        assert_eq!(first.name, "A drive answered wrongly");
        assert!(first.text.contains("Copy your important files"));
        assert_eq!(summary(&[], now), []);
    }

    #[test]
    fn a_crash_says_where_and_in_whose_file() {
        let day = "2026-12-23T10:35:04.0Z";
        let crash = |app: &str, part: &str| {
            let text = format!(
                "<Data Name='AppName'>game.exe</Data><Data Name='ModuleName'>{}</Data>\
                 <Data Name='ExceptionCode'>c0000005</Data><Data Name='FaultingOffset'>0000000000000010</Data>\
                 <Data Name='AppPath'>{app}</Data><Data Name='ModulePath'>{part}</Data>",
                file(part)
            );
            read(&event("Application Error", 1000, day, &text)).expect("read")
        };
        let game = r"C:\Program Files\Games\bin\game.exe";
        let own = crash(game, r"C:\Program Files\Games\lib\Sound.dll");
        assert_eq!((own.code, own.value), (0xc000_0005, 8));
        assert_eq!((own.part.as_str(), own.whose), ("sound.dll", Whose::App));
        for (part, who) in [
            (r"C:\WINDOWS\System32\ntdll.dll", Whose::Windows),
            (
                r"C:\Windows\System32\DriverStore\FileRepository\nv\nvwgf2umx.dll",
                Whose::Driver,
            ),
            (
                r"C:\Program Files (x86)\Overlay Maker\hook.dll",
                Whose::Other("Overlay Maker".into()),
            ),
            (
                r"C:\Program Files\WindowsApps\Maker.Tool_1.2_x64__abc\a.dll",
                Whose::Other("Maker.Tool".into()),
            ),
            ("unknown", Whose::Unknown),
            (
                r"C:\Users\x\AppData\Local\Temp\ns1\System.dll",
                Whose::Unknown,
            ),
        ] {
            assert_eq!(crash(game, part).whose, who, "{part}");
        }
        assert_eq!(
            crash(r"D:\Stick\a.exe", r"D:\Stick\b.dll").whose,
            Whose::App
        );
    }

    #[test]
    fn the_newer_kinds_are_read() {
        let day = "2026-12-23T10:35:04.0Z";
        let one = |source, id, data: &str| read(&event(source, id, day, data));
        let kind = |source, id, data: &str| one(source, id, data).map(|r| (r.what, r.name));
        assert_eq!(
            kind("disk", 52, r"<Data>\Device\Harddisk0\DR0</Data>"),
            Some((Trouble::Failing, "0".into()))
        );
        let report = |name: &str, first: &str| {
            let text =
                format!("<Data Name='EventName'>{name}</Data><Data Name='P1'>{first}</Data>");
            kind("Windows Error Reporting", 1001, &text)
        };
        assert_eq!(
            report("GDIObjectLeak", "Some-App.exe"),
            Some((Trouble::Leak, "some-app".into()))
        );
        assert_eq!(
            report("LiveKernelEvent", "141"),
            Some((Trouble::Graphics, String::new()))
        );
        assert_eq!(
            report("APPCRASH", "Some-App.exe"),
            None,
            "it is in the other log too"
        );
        let update = one(
            "Microsoft-Windows-WindowsUpdateClient",
            20,
            "<Data Name='errorCode'>0x80073d02</Data><Data Name='updateTitle'>9N0DX20HK701-Microsoft.WindowsTerminal</Data>",
        );
        let update = update.expect("read");
        assert_eq!(
            (update.code, update.name.as_str()),
            (0x8007_3d02, "WindowsTerminal")
        );
        let slow = one(
            "winsrvext",
            100,
            r"<Data Name='ProcessImageFileNameWin32'>C:\X\Tray.exe</Data><Data Name='ShutdownDuration'>5094</Data>",
        );
        let slow = slow.expect("read");
        assert_eq!((slow.name.as_str(), slow.value), ("tray", 5094));
    }

    #[test]
    fn a_sudden_end_is_told_apart() {
        let day = "2026-12-23T10:35:04.0Z";
        let end = |data: &str| {
            read(&event("Microsoft-Windows-Kernel-Power", 41, day, data)).expect("read")
        };
        let button = end(
            "<Data Name='BugcheckCode'>0</Data><Data Name='PowerButtonTimestamp'>134423301027616488</Data>",
        );
        let blue =
            end("<Data Name='BugcheckCode'>159</Data><Data Name='PowerButtonTimestamp'>0</Data>");
        let now = button.at + 60;
        let suspect = Record {
            at: blue.at,
            name: "wifi.sys".into(),
            ..Record::new(Trouble::Suspect)
        };
        let line = &summary(std::slice::from_ref(&button), now)[0];
        assert!(
            line.value.ends_with("1 with the power button"),
            "{}",
            line.value
        );
        let lines = summary(&[button.clone(), blue, suspect], now);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].text.contains("wake up in time") && lines[0].text.contains("wifi.sys"));
        // An update that restarts the laptop is not trouble.
        let planned = Record {
            at: button.at - 100,
            ..Record::new(Trouble::Planned)
        };
        assert_eq!(summary(&[button, planned], now), []);
    }

    #[test]
    fn the_question_and_the_words_fit() {
        let text = question(Some(60));
        assert!(text.contains("&lt;= 60000") && text.contains("EventID=52"));
        assert_eq!(text.matches("<Select").count(), KNOWN.len() + MORE.len());
        assert!(!question(None).contains("timediff"));
        let words: std::collections::BTreeSet<_> = Trouble::ALL.iter().map(|t| t.word()).collect();
        assert_eq!(words.len(), Trouble::ALL.len());
    }

    #[test]
    fn a_normal_night_is_not_a_trouble() {
        assert_eq!(sleep_loss(9.0, 80, 76), None);
        assert_eq!(sleep_loss(1.0, 80, 60), None, "too short to say");
        assert_eq!(sleep_loss(9.0, 40, 90), None, "it was charged");
        assert!(sleep_loss(9.0, 80, 58).is_some_and(|t| t.contains("22%")));
    }
}
