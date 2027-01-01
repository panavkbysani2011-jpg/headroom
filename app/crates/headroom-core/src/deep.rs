//! Things deep in a laptop that quietly slow it down: settings, parts and other programs. Only looked at, never changed.

use crate::{checkup::Level, diagnose::Place, size_text};

/// What Windows says. `None` means it did not say, and then nothing is claimed.
#[derive(Clone, Debug, Default)]
pub struct Inside {
    /// Memory that Windows can use, and what is built in.
    pub memory: u64,
    pub fitted: Option<u64>,
    /// Memory and page file together.
    pub promised: Option<u64>,
    /// The most of its speed that the power plan lets the processor use now, in percent.
    pub speed_limit: Option<u32>,
    /// How many things the processor does at once for Windows, and how many it could.
    pub threads: Option<(u32, u32)>,
    /// Size, speed it is made for, and speed it runs at, for each part of the memory.
    pub sticks: Vec<(u64, Option<u32>, Option<u32>)>,
    /// True if Windows is on a hard disk with moving parts.
    pub slow_drive: Option<bool>,
    /// Free and total bytes of the Windows drive.
    pub free: Option<(u64, u64)>,
    /// Antivirus programs that are switched on.
    pub guards: Option<Vec<String>>,
    /// Other programs that change memory or priorities by themselves.
    pub others: Vec<String>,
    /// Windows' own helpers that somebody switched off.
    pub search_off: Option<bool>,
    pub preload_off: Option<bool>,
    /// Seconds since the last real restart, and whether Shut down only half ends Windows.
    pub uptime: u64,
    pub fast_start: Option<bool>,
    pub graphics: Vec<String>,
    /// Plugged in, and the battery still gets emptier.
    pub draining: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub name: &'static str,
    pub value: String,
    pub text: String,
    pub level: Level,
    pub place: Option<Place>,
}

const GIB: u64 = 1 << 30;
const DAY: u64 = 86_400;

/// Programs that clean memory or change priorities by themselves, by file name.
const OTHERS: [(&str, &str); 11] = [
    ("memreduct", "Mem Reduct"),
    ("processlasso", "Process Lasso"),
    ("processgovernor", "Process Lasso"),
    (
        "intelligent standby list cleaner iso",
        "Intelligent Standby List Cleaner",
    ),
    ("islc", "Intelligent Standby List Cleaner"),
    ("wisememoryoptimizer", "Wise Memory Optimizer"),
    ("wisememoryoptimzer", "Wise Memory Optimizer"),
    ("cleanmem", "CleanMem"),
    ("razercortex", "Razer Cortex"),
    ("mspcmanager", "Microsoft PC Manager"),
    ("asc", "Advanced SystemCare"),
];

/// Which of these running programs do the same kind of thing as Headroom.
pub fn others(running: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for name in running {
        let name = crate::plain_name(name);
        if let Some((_, plain)) = OTHERS.iter().find(|(file, _)| *file == name)
            && !list.iter().any(|l| l == plain)
        {
            list.push((*plain).into());
        }
    }
    list
}

/// What a part of Windows is doing when it is busy, in plain words.
pub fn windows_job(app: &str) -> Option<&'static str> {
    Some(match app {
        "msmpeng" | "mpdefendercoreservice" | "nissrv" => "Windows Security is checking files",
        "tiworker" | "trustedinstaller" | "wuauclt" | "mousocoreworker" | "usoclient"
        | "musnotification" => "Windows is getting or installing updates",
        "searchindexer" | "searchprotocolhost" | "searchfilterhost" => {
            "Windows is updating its search list"
        }
        "compattelrunner" | "devicecensus" => "Windows is checking what fits the next update",
        "mscorsvw" | "ngen" => "Windows is preparing programs so that they start faster",
        "defrag" | "dfrgui" => "Windows is looking after the drive",
        "wmiprvse" => "Another program is asking Windows many questions",
        "memory compression" | "memcompression" => "Windows is squeezing memory because it is full",
        "backgroundtaskhost" | "taskhostw" => "Windows is doing planned background work",
        "cleanmgr" => "Windows is cleaning up",
        "werfault" | "wermgr" => "Windows is writing a report about an app that crashed",
        _ => return None,
    })
}

fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The troubles first, then what was looked at and is fine.
pub fn inspect(inside: &Inside) -> Vec<Detail> {
    let mut all = Vec::new();
    let mut add = |name, good: bool, value: String, text: &str, place| {
        all.push(Detail {
            name,
            value,
            text: text.into(),
            level: if good { Level::Good } else { Level::Warning },
            place,
        });
    };
    if let Some(slow) = inside.slow_drive {
        add(
            "Windows drive",
            !slow,
            if slow { "Hard disk" } else { "SSD" }.into(),
            if slow {
                "This is the largest brake there is. Moving Windows to an SSD helps more than any setting or program. A repair shop can do it."
            } else {
                "The fast kind."
            },
            None,
        );
    }
    if let Some(limit) = inside.speed_limit {
        add(
            "Processor speed limit",
            limit >= 100,
            format!("{limit}%"),
            if limit >= 100 {
                "The power plan lets it use its full speed."
            } else {
                "The power plan holds the processor back all the time, so everything is slower. In the Control Panel open Power Options, Change plan settings, Advanced, Processor power management, and set the maximum to 100%."
            },
            (limit < 100).then_some(Place::Power),
        );
    }
    if let Some((works, built)) = inside.threads.filter(|(_, built)| *built > 0) {
        add(
            "Processor parts in use",
            works >= built,
            format!("{works} of {built}"),
            if works >= built {
                "Windows uses all of it."
            } else {
                "Windows does not use the whole processor. Somebody may have set a limit: press the Windows key, type msconfig, open Boot, Advanced options, and clear the box for the number of processors."
            },
            None,
        );
    }
    if let Some(fitted) = inside.fitted.filter(|f| *f >= inside.memory) {
        let kept = fitted - inside.memory;
        // Graphics parts take some for themselves. More than a quarter is not usual.
        let good = kept < GIB || kept * 4 < fitted;
        add(
            "Usable memory",
            good,
            format!("{} of {}", size_text(inside.memory), size_text(fitted)),
            if good {
                "The rest belongs to the graphics part and to the board. That is normal."
            } else {
                "A large part is kept away from Windows. It may be reserved for graphics in the start-up software, or limited: press the Windows key, type msconfig, open Boot, Advanced options, and clear the box for maximum memory."
            },
            None,
        );
    }
    let speeds: Vec<(u32, u32)> = inside
        .sticks
        .iter()
        .filter_map(|(_, made, runs)| made.zip(*runs))
        .filter(|(made, runs)| *made > 0 && *runs > 0)
        .collect();
    if let Some((made, runs)) = speeds
        .iter()
        .max_by_key(|(made, runs)| made.saturating_sub(*runs))
    {
        let good = *runs * 10 >= *made * 9;
        add(
            "Memory speed",
            good,
            format!("{runs} of {made} MT/s"),
            if good {
                "It runs at the speed it was made for."
            } else {
                "It runs slower than it was made for. Often the processor allows no more, so ask a repair shop before you change anything."
            },
            None,
        );
    }
    if let Some(both) = inside.promised {
        let extra = both.saturating_sub(inside.memory);
        let good = extra >= GIB;
        add(
            "Page file",
            good,
            if good {
                size_text(extra)
            } else {
                "Almost none".into()
            },
            if good {
                "Room on the drive for when memory is full. It keeps apps from crashing."
            } else {
                "Without it apps close or crash when memory is full. Press the Windows key, type View advanced system settings, open Performance Settings, Advanced, Change, and tick the box that lets Windows manage it."
            },
            None,
        );
    }
    if let Some((free, total)) = inside.free.filter(|(_, total)| *total > 0) {
        let good = free * 10 >= total && free >= 10 * GIB;
        add(
            "Room on the Windows drive",
            good,
            format!("{} free", size_text(free)),
            if good {
                "Enough for updates and for the page file."
            } else {
                "A nearly full drive is slower, and updates fail. The Storage page shows what takes the space."
            },
            (!good).then_some(Place::Storage),
        );
    }
    if let Some(guards) = &inside.guards {
        let good = guards.len() < 2;
        add(
            "Antivirus programs",
            good && !guards.is_empty(),
            match guards.len() {
                0 => "None is on".into(),
                n => format!("{n}: {}", list(guards)),
            },
            match guards.len() {
                0 => {
                    "Windows reports no active protection. Open Windows Security and switch it on."
                }
                1 => "One is right. Two would check every file twice.",
                _ => {
                    "They check every file twice and get in each other's way. Keep one and uninstall the other. The one in Windows is enough for most people."
                }
            },
            (guards.len() != 1).then_some(Place::Security),
        );
    }
    if !inside.others.is_empty() {
        add(
            "Other programs that tune",
            false,
            list(&inside.others),
            "Two programs that change the same things work against each other, and nobody can tell which one helped. Decide for one. It may be the other one.",
            None,
        );
    }
    let slow = inside.slow_drive == Some(true);
    if let Some(off) = inside.preload_off.filter(|_| slow) {
        add(
            "Loading apps ahead",
            !off,
            if off { "Switched off" } else { "On" }.into(),
            if off {
                "Somebody switched off SysMain. On a hard disk that makes apps start slower. Press the Windows key, type services, open SysMain, choose Automatic and Start."
            } else {
                "Windows loads what you often use before you ask."
            },
            None,
        );
    }
    if inside.search_off == Some(true) {
        add(
            "Windows search",
            false,
            "Switched off".into(),
            "Somebody switched off its list, so each search has to read the drive. Press the Windows key, type services, open Windows Search, choose Automatic and Start.",
            None,
        );
    }
    let days = inside.uptime / DAY;
    let good = days < 8;
    add(
        "Last real restart",
        good,
        match days {
            0 => "Today or yesterday".into(),
            1 => "1 day ago".into(),
            n => format!("{n} days ago"),
        },
        match (good, inside.fast_start) {
            (true, _) => "A restart now and then clears what apps and drivers left behind.",
            (false, Some(true)) => {
                "On this laptop Shut down keeps part of Windows for a faster start, so it does not count. Choose Restart instead, about once a week."
            }
            (false, _) => {
                "Drivers and apps leave things behind over time. Choose Restart about once a week."
            }
        },
        None,
    );
    let basic = inside.graphics.iter().any(|g| {
        let g = g.to_lowercase();
        g.contains("basic display") || g.contains("basic render")
    });
    if !inside.graphics.is_empty() {
        add(
            "Graphics driver",
            !basic,
            if basic {
                "Only the emergency one"
            } else {
                "The right one is in use"
            }
            .into(),
            if basic {
                "Windows draws everything with the processor. Open Windows Update, Advanced options, Optional updates, and install the driver for graphics."
            } else {
                "The graphics part draws, not the processor."
            },
            basic.then_some(Place::Update),
        );
    }
    if inside.draining == Some(true) {
        add(
            "Charger",
            false,
            "Too weak right now".into(),
            "It is plugged in, but the battery still gets emptier. Windows then slows the laptop down. Use the charger that came with it.",
            None,
        );
    }
    all.sort_by_key(|d| d.level == Level::Good);
    all
}

/// Would more memory or another drive help here? Only said from what was measured on this laptop.
/// `usual` is the middle and the high end of memory in use, `drive` the same for one small read in milliseconds.
pub fn upgrade(
    memory: u64,
    usual: Option<(f64, f64)>,
    drive: Option<(f64, f64)>,
    slow_drive: Option<bool>,
) -> Option<(&'static str, String)> {
    let share = |v: f64| format!("{:.0}%", v * 100.0);
    if slow_drive == Some(true) || drive.is_some_and(|(middle, _)| middle >= 4.0) {
        return Some((
            "An SSD would help most",
            match drive {
                Some((middle, _)) => format!(
                    "One small read takes {middle:.1} ms here. An SSD needs about 0.1 ms, and that shows in everything you open."
                ),
                None => "Windows is on a hard disk. An SSD shows in everything you open.".into(),
            },
        ));
    }
    let (middle, high) = usual?;
    let size = size_text(memory);
    Some(if high >= 0.88 {
        (
            "More memory would help most",
            format!(
                "Memory is usually {} full and often reaches {}, with {size}. Settings can only delay that.",
                share(middle),
                share(high)
            ),
        )
    } else {
        (
            "Buying more memory would change little",
            format!(
                "Memory is usually {} full and seldom above {}. The {size} in this laptop fit what you do.",
                share(middle),
                share(high)
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Inside {
        Inside {
            memory: 8 * GIB - GIB / 4,
            fitted: Some(8 * GIB),
            promised: Some(18 * GIB),
            speed_limit: Some(100),
            threads: Some((8, 8)),
            sticks: vec![(4 * GIB, Some(2666), Some(2666)); 2],
            slow_drive: Some(false),
            free: Some((80 * GIB, 238 * GIB)),
            guards: Some(vec!["Windows Defender".into()]),
            search_off: Some(false),
            preload_off: Some(true),
            uptime: 2 * DAY,
            fast_start: Some(true),
            graphics: vec!["Sample graphics".into()],
            draining: Some(false),
            others: Vec::new(),
        }
    }

    fn troubles(inside: &Inside) -> Vec<&'static str> {
        let all = inspect(inside);
        let bad = all.iter().filter(|d| d.level != Level::Good);
        bad.map(|d| d.name).collect()
    }

    #[test]
    fn a_healthy_laptop_has_no_trouble() {
        assert_eq!(troubles(&healthy()), Vec::<&str>::new());
        assert!(inspect(&healthy()).len() >= 9, "it says what it looked at");
    }

    #[test]
    fn each_trouble_is_found_alone() {
        let with = |change: fn(&mut Inside)| {
            let mut inside = healthy();
            change(&mut inside);
            troubles(&inside).join(", ")
        };
        assert_eq!(with(|i| i.speed_limit = Some(70)), "Processor speed limit");
        assert_eq!(with(|i| i.threads = Some((4, 8))), "Processor parts in use");
        assert_eq!(with(|i| i.memory = 4 * GIB), "Usable memory");
        assert_eq!(with(|i| i.sticks[0].2 = Some(1600)), "Memory speed");
        assert_eq!(with(|i| i.promised = Some(8 * GIB)), "Page file");
        assert_eq!(
            with(|i| i.free = Some((5 * GIB, 238 * GIB))),
            "Room on the Windows drive"
        );
        assert_eq!(
            with(|i| i.guards = Some(vec!["A".into(), "B".into()])),
            "Antivirus programs"
        );
        assert_eq!(with(|i| i.guards = Some(vec![])), "Antivirus programs");
        assert_eq!(
            with(|i| i.others = vec!["Mem Reduct".into()]),
            "Other programs that tune"
        );
        assert_eq!(with(|i| i.search_off = Some(true)), "Windows search");
        assert_eq!(with(|i| i.uptime = 30 * DAY), "Last real restart");
        assert_eq!(with(|i| i.draining = Some(true)), "Charger");
        assert_eq!(
            with(|i| i.graphics = vec!["Microsoft Basic Display Adapter".into()]),
            "Graphics driver"
        );
        // Loading ahead only matters on a hard disk.
        assert_eq!(
            with(|i| i.slow_drive = Some(true)),
            "Windows drive, Loading apps ahead"
        );
    }

    #[test]
    fn what_is_not_known_is_not_claimed() {
        let all = inspect(&Inside::default());
        assert_eq!(
            all.len(),
            1,
            "only the time since the restart is known: {all:?}"
        );
    }

    #[test]
    fn other_tuning_programs_are_named_once() {
        let running = [
            "MemReduct.exe",
            "ProcessLasso.exe",
            "ProcessGovernor.exe",
            "a",
        ];
        assert_eq!(
            others(&running.map(String::from)),
            ["Mem Reduct", "Process Lasso"]
        );
        assert_eq!(
            windows_job("msmpeng"),
            Some("Windows Security is checking files")
        );
        assert_eq!(windows_job("sample"), None);
    }

    #[test]
    fn upgrades_are_only_advised_from_measurements() {
        assert_eq!(upgrade(8 * GIB, None, None, Some(false)), None);
        let says = |usual, drive, slow| upgrade(8 * GIB, usual, drive, slow).map(|u| u.0);
        assert_eq!(
            says(Some((0.8, 0.93)), None, Some(false)),
            Some("More memory would help most")
        );
        assert_eq!(
            says(Some((0.5, 0.7)), Some((0.1, 0.3)), Some(false)),
            Some("Buying more memory would change little")
        );
        assert_eq!(says(None, None, Some(true)), Some("An SSD would help most"));
        assert_eq!(
            says(Some((0.8, 0.93)), Some((9.0, 20.0)), None),
            Some("An SSD would help most")
        );
    }
}
