//! The live checkup: each reading turned into plain words. Pure rules, so every one is tested.

use crate::{Memory, size_text};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Good,
    Warning,
    Danger,
    /// The reading is missing. Never shown as good.
    Unknown,
}

/// Which page explains a check further.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    Memory,
    Processor,
    Storage,
    Battery,
    Network,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub topic: Topic,
    pub level: Level,
    pub name: &'static str,
    pub word: &'static str,
    /// The measured numbers.
    pub proof: String,
    /// What it means and what the person can do.
    pub advice: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub plugged: bool,
    pub seconds_left: Option<u32>,
    /// Milliwatts. Negative while the battery is draining.
    pub rate: Option<i32>,
}

/// From Windows' own battery report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryWear {
    pub design: u64,
    pub full: u64,
    pub cycles: Option<u32>,
}

impl BatteryWear {
    pub fn share(&self) -> Option<f64> {
        (self.design > 0 && self.full > 0).then(|| self.full as f64 / self.design as f64)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriveHealth {
    Healthy,
    Warning,
    Failing,
    Unknown,
}

/// What the rules look at. Averages are over 30 seconds, so a short burst is not called a problem.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub memory: Option<Memory>,
    pub processor_average: Option<f64>,
    pub disk_average: Option<f64>,
    pub heat_average: Option<f64>,
    /// Name, free bytes and total bytes of the Windows drive.
    pub system_drive: Option<(String, u64, u64)>,
    pub drive_health: Option<Vec<DriveHealth>>,
    pub battery: Option<Battery>,
    pub wear: Option<BatteryWear>,
    pub connected: Option<bool>,
    pub uptime_seconds: u64,
}

const GIB: u64 = 1 << 30;

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

pub fn checkup(facts: &Facts) -> Vec<Check> {
    use Level::{Danger, Good, Unknown, Warning};
    let mut list = Vec::new();
    let mut add = |topic, name, level, word, proof: String, advice| {
        list.push(Check {
            topic,
            level,
            name,
            word,
            proof,
            advice,
        });
    };
    let waiting = || "Collecting 30 seconds of readings".to_string();

    match &facts.memory {
        None => add(
            Topic::Memory,
            "Memory",
            Unknown,
            "Not known",
            "Windows gave no reading".into(),
            "Headroom keeps trying.",
        ),
        Some(m) => {
            let proof = format!("{} of {} in use", size_text(m.used), size_text(m.total));
            let (level, word, advice) = if m.share() >= 0.90 {
                (
                    Danger,
                    "Nearly full",
                    "Open apps now have to share too little space, which makes everything slow. Close the largest app you do not need.",
                )
            } else if m.share() >= 0.80 {
                (
                    Warning,
                    "Getting full",
                    "There is still room, but one more large app could slow the laptop down.",
                )
            } else {
                (
                    Good,
                    "Enough room",
                    "Memory in use is normal. Empty memory does not make a laptop faster.",
                )
            };
            add(Topic::Memory, "Memory", level, word, proof, advice);
        }
    }
    match facts.processor_average {
        None => add(
            Topic::Processor,
            "Processor",
            Unknown,
            "Checking",
            waiting(),
            "A single second says little, so an average is used.",
        ),
        Some(share) if share >= 0.85 => add(
            Topic::Processor,
            "Processor",
            Warning,
            "Very busy",
            format!("{} on average for 30 seconds", percent(share)),
            "Something is working hard. The Processor page shows which app.",
        ),
        Some(share) => add(
            Topic::Processor,
            "Processor",
            Good,
            "Has time to spare",
            format!("{} on average for 30 seconds", percent(share)),
            "The processor is keeping up.",
        ),
    }
    if let Some(heat) = facts.heat_average {
        let proof = format!("{heat:.0} °C on average for 30 seconds");
        if heat >= 95.0 {
            add(
                Topic::Processor,
                "Heat",
                Danger,
                "Too hot",
                proof,
                "The laptop slows itself down to protect itself. Put it on a hard, flat surface and check that the air vents are clear.",
            );
        } else if heat >= 85.0 {
            add(
                Topic::Processor,
                "Heat",
                Warning,
                "Hot",
                proof,
                "Normal during heavy work. If it stays hot while idle, the air vents may need cleaning.",
            );
        } else {
            add(
                Topic::Processor,
                "Heat",
                Good,
                "Normal",
                proof,
                "Measured by the laptop's own sensor, not inside the processor.",
            );
        }
    }
    match &facts.system_drive {
        None => add(
            Topic::Storage,
            "Free space",
            Unknown,
            "Not known",
            "Windows gave no reading".into(),
            "Headroom keeps trying.",
        ),
        Some((name, free, total)) => {
            let share = *free as f64 / (*total).max(1) as f64;
            let proof = format!(
                "{name} has {} free of {}",
                size_text(*free),
                size_text(*total)
            );
            let (level, word, advice) = if *free < 10 * GIB || share < 0.05 {
                (
                    Danger,
                    "Almost full",
                    "Windows needs free space for updates and spare memory. Move or remove large files you do not need.",
                )
            } else if *free < 25 * GIB || share < 0.12 {
                (
                    Warning,
                    "Filling up",
                    "Plan to free some space before a large update arrives.",
                )
            } else {
                (
                    Good,
                    "Enough space",
                    "Freeing more space would not make the laptop faster.",
                )
            };
            add(Topic::Storage, "Free space", level, word, proof, advice);
        }
    }
    match facts.disk_average {
        None => add(
            Topic::Storage,
            "Drive speed",
            Unknown,
            "Checking",
            waiting(),
            "A single second says little, so an average is used.",
        ),
        Some(share) if share >= 0.85 => add(
            Topic::Storage,
            "Drive speed",
            Warning,
            "Very busy",
            format!("Busy {} of the last 30 seconds", percent(share)),
            "Apps have to wait for the drive. This often happens after starting up or during an update, and then stops.",
        ),
        Some(share) => add(
            Topic::Storage,
            "Drive speed",
            Good,
            "Keeping up",
            format!("Busy {} of the last 30 seconds", percent(share)),
            "Apps are not waiting for the drive.",
        ),
    }
    if let Some(drives) = &facts.drive_health {
        let count = drives.len();
        let drives_text = |n: usize| {
            if n == 1 {
                "1 drive".to_string()
            } else {
                format!("{n} drives")
            }
        };
        if drives.contains(&DriveHealth::Failing) {
            add(
                Topic::Storage,
                "Drive health",
                Danger,
                "Failing",
                "Windows reports a drive as unhealthy".into(),
                "Copy your important files to another place today.",
            );
        } else if drives.contains(&DriveHealth::Warning) {
            add(
                Topic::Storage,
                "Drive health",
                Warning,
                "Needs attention",
                "Windows gives a warning for a drive".into(),
                "Make sure you have a copy of your important files.",
            );
        } else if count == 0 || drives.contains(&DriveHealth::Unknown) {
            add(
                Topic::Storage,
                "Drive health",
                Unknown,
                "Not known",
                "Windows did not say for every drive".into(),
                "Some drives do not report their health.",
            );
        } else {
            add(
                Topic::Storage,
                "Drive health",
                Good,
                "Healthy",
                format!("{} checked by Windows", drives_text(count)),
                "No drive reports a problem. Backups are still a good idea.",
            );
        }
    }
    if let Some(battery) = &facts.battery {
        let proof = format!(
            "{}%, {}",
            battery.percent,
            if battery.plugged {
                "plugged in"
            } else {
                "on battery"
            }
        );
        if !battery.plugged && battery.percent <= 10 {
            add(
                Topic::Battery,
                "Battery charge",
                Danger,
                "Very low",
                proof,
                "Plug in soon and save your work.",
            );
        } else if !battery.plugged && battery.percent <= 20 {
            add(
                Topic::Battery,
                "Battery charge",
                Warning,
                "Low",
                proof,
                "Plug in when you can.",
            );
        } else {
            add(
                Topic::Battery,
                "Battery charge",
                Good,
                "Fine",
                proof,
                "Nothing to do.",
            );
        }
        if let Some(share) = facts.wear.as_ref().and_then(BatteryWear::share) {
            let proof = format!("Holds {} of what it held when new", percent(share));
            if share < 0.5 {
                add(
                    Topic::Battery,
                    "Battery wear",
                    Warning,
                    "Very worn",
                    proof,
                    "Expect short battery life. A new battery would help more than any setting.",
                );
            } else if share < 0.7 {
                add(
                    Topic::Battery,
                    "Battery wear",
                    Warning,
                    "Worn",
                    proof,
                    "Normal for an older laptop. It lasts less time than it used to.",
                );
            } else {
                add(
                    Topic::Battery,
                    "Battery wear",
                    Good,
                    "Good",
                    proof,
                    "Batteries slowly lose capacity. This one is doing well.",
                );
            }
        }
    }
    match facts.connected {
        None => {}
        Some(true) => add(
            Topic::Network,
            "Network",
            Good,
            "Connected",
            "A network adapter is connected".into(),
            "This shows the link to your router. It does not prove that the internet works.",
        ),
        Some(false) => add(
            Topic::Network,
            "Network",
            Warning,
            "Not connected",
            "No network adapter is connected".into(),
            "Check that Wi-Fi is on and that flight mode is off.",
        ),
    }
    let days = facts.uptime_seconds / 86_400;
    let proof = match days {
        0 => "Started less than a day ago".to_string(),
        1 => "Running for 1 day".to_string(),
        n => format!("Running for {n} days"),
    };
    if days >= 14 {
        add(
            Topic::Memory,
            "Last restart",
            Warning,
            "A while ago",
            proof,
            "Some updates only finish after a restart. Choose Restart, because Shut down does not fully restart Windows.",
        );
    } else {
        add(
            Topic::Memory,
            "Last restart",
            Good,
            "Recent",
            proof,
            "Nothing to do.",
        );
    }
    list
}

/// Worst first, but otherwise in the usual order.
pub fn problems(checks: &[Check]) -> Vec<&Check> {
    let mut list: Vec<&Check> = checks
        .iter()
        .filter(|c| matches!(c.level, Level::Warning | Level::Danger))
        .collect();
    list.sort_by_key(|c| c.level != Level::Danger);
    list
}

/// The problem worth a headline. Battery wear is not one: it stays for years and no setting changes it.
pub fn headline(checks: &[Check]) -> Option<&Check> {
    problems(checks)
        .into_iter()
        .find(|c| c.name != "Battery wear")
}

/// The one sentence on Home.
pub fn verdict(checks: &[Check]) -> String {
    let Some(worst) = headline(checks) else {
        return if checks.iter().any(|c| c.level == Level::Unknown) {
            "Looking good so far.".into()
        } else {
            "Your laptop is coping well.".into()
        };
    };
    match (worst.name, worst.level) {
        ("Memory", Level::Danger) => "Memory is nearly full.",
        ("Memory", _) => "Memory is getting full.",
        ("Processor", _) => "The processor is very busy.",
        ("Heat", Level::Danger) => "Your laptop is too hot.",
        ("Heat", _) => "Your laptop is running hot.",
        ("Free space", Level::Danger) => "Your drive is almost full.",
        ("Free space", _) => "Your drive is filling up.",
        ("Drive speed", _) => "Apps are waiting for the drive.",
        ("Drive health", Level::Danger) => "A drive is failing.",
        ("Drive health", _) => "A drive needs attention.",
        ("Battery charge", _) => "The battery is low.",
        ("Network", _) => "You are not connected to a network.",
        _ => "A restart would help.",
    }
    .into()
}

/// Plain text for a message to someone who helps. No names of people, files or networks.
pub fn report(checks: &[Check]) -> String {
    let mut text = String::from("Headroom checkup\r\n");
    for check in checks {
        let mark = match check.level {
            Level::Good => "[ok]",
            Level::Warning => "[look]",
            Level::Danger => "[act]",
            Level::Unknown => "[?]",
        };
        text += &format!(
            "{mark} {}: {}. {}.\r\n",
            check.name, check.word, check.proof
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Facts {
        Facts {
            memory: Some(Memory {
                used: 4 * GIB,
                total: 8 * GIB,
            }),
            processor_average: Some(0.1),
            disk_average: Some(0.05),
            heat_average: Some(60.0),
            system_drive: Some(("C:".into(), 100 * GIB, 238 * GIB)),
            drive_health: Some(vec![DriveHealth::Healthy; 2]),
            battery: Some(Battery {
                percent: 80,
                ..Default::default()
            }),
            wear: Some(BatteryWear {
                design: 100,
                full: 90,
                cycles: Some(10),
            }),
            connected: Some(true),
            uptime_seconds: 3600,
        }
    }

    fn worst(change: impl Fn(&mut Facts)) -> (&'static str, Level) {
        let mut facts = healthy();
        change(&mut facts);
        let checks = checkup(&facts);
        let found = problems(&checks);
        assert_eq!(found.len(), 1, "exactly one problem: {found:?}");
        (found[0].name, found[0].level)
    }

    #[test]
    fn a_healthy_laptop_has_no_problems() {
        let checks = checkup(&healthy());
        assert!(checks.iter().all(|c| c.level == Level::Good), "{checks:?}");
        assert_eq!(verdict(&checks), "Your laptop is coping well.");
    }

    #[test]
    fn each_fault_is_named() {
        let memory = |used| {
            Some(Memory {
                used: used * GIB / 10,
                total: 8 * GIB,
            })
        };
        assert_eq!(worst(|f| f.memory = memory(75)), ("Memory", Level::Danger));
        assert_eq!(worst(|f| f.memory = memory(68)), ("Memory", Level::Warning));
        assert_eq!(
            worst(|f| f.processor_average = Some(0.95)),
            ("Processor", Level::Warning)
        );
        assert_eq!(
            worst(|f| f.heat_average = Some(97.0)),
            ("Heat", Level::Danger)
        );
        assert_eq!(
            worst(|f| f.disk_average = Some(1.0)),
            ("Drive speed", Level::Warning)
        );
        assert_eq!(
            worst(|f| f.system_drive = Some(("C:".into(), 4 * GIB, 238 * GIB))),
            ("Free space", Level::Danger)
        );
        assert_eq!(
            worst(|f| f.drive_health = Some(vec![DriveHealth::Healthy, DriveHealth::Failing])),
            ("Drive health", Level::Danger)
        );
        assert_eq!(
            worst(|f| f.wear = Some(BatteryWear {
                design: 100,
                full: 60,
                cycles: None
            })),
            ("Battery wear", Level::Warning)
        );
        assert_eq!(
            worst(|f| f.battery = Some(Battery {
                percent: 8,
                ..Default::default()
            })),
            ("Battery charge", Level::Danger)
        );
        assert_eq!(
            worst(|f| f.connected = Some(false)),
            ("Network", Level::Warning)
        );
        assert_eq!(
            worst(|f| f.uptime_seconds = 20 * 86_400),
            ("Last restart", Level::Warning)
        );
    }

    #[test]
    fn missing_readings_are_never_called_good() {
        let checks = checkup(&Facts::default());
        for name in ["Memory", "Processor", "Free space", "Drive speed"] {
            let check = checks.iter().find(|c| c.name == name).expect(name);
            assert_eq!(check.level, Level::Unknown, "{name}");
        }
        assert_eq!(verdict(&checks), "Looking good so far.");
    }

    #[test]
    fn a_worn_battery_is_listed_but_is_not_the_headline() {
        let mut facts = healthy();
        facts.wear = Some(BatteryWear {
            design: 100,
            full: 60,
            cycles: None,
        });
        let checks = checkup(&facts);
        assert_eq!(problems(&checks).len(), 1);
        assert_eq!(verdict(&checks), "Your laptop is coping well.");
    }

    #[test]
    fn danger_comes_before_warnings() {
        let mut facts = healthy();
        facts.memory = Some(Memory {
            used: 68 * GIB / 10,
            total: 8 * GIB,
        });
        facts.drive_health = Some(vec![DriveHealth::Failing]);
        assert_eq!(verdict(&checkup(&facts)), "A drive is failing.");
        assert!(report(&checkup(&facts)).contains("[act] Drive health"));
    }
}
