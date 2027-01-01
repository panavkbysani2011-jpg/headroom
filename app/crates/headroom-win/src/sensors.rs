//! Live readings. Everything here works without admin rights and without a driver.

use crate::{
    pdh::{Counter, Query},
    system::wide,
};
use headroom_core::{CpuTimes, checkup::Battery, checkup::BatteryWear};
use std::{
    collections::HashMap, os::windows::process::CommandExt, process::Command, time::Instant,
};
use windows_sys::{
    Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessorPerformanceInformation,
    },
    Win32::{
        NetworkManagement::{
            IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2},
            Ndis::IfOperStatusUp,
        },
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
        System::{
            Power::{
                CallNtPowerInformation, GetSystemPowerStatus, SYSTEM_BATTERY_STATE,
                SYSTEM_POWER_STATUS, SystemBatteryState,
            },
            ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
            Registry::HKEY_LOCAL_MACHINE,
            SystemInformation::GetTickCount64,
            Threading::CREATE_NO_WINDOW,
            WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
        },
    },
};

const DRIVE_FIXED: u32 = 3;

#[derive(Clone, Debug, Default)]
pub struct Volume {
    pub name: String,
    pub free: u64,
    pub total: u64,
}

/// One look at the whole laptop. None means Windows gave no answer.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Share of time each logical processor was busy.
    pub cores: Vec<f64>,
    /// Share of its normal speed the processor runs at. Above 1 while boosting.
    pub clock: Option<f64>,
    pub graphics: Option<f64>,
    /// Firmware temperature sensor in °C.
    pub heat: Option<f64>,
    /// Share of time the busiest drive had work.
    pub disk: Option<f64>,
    pub disk_read: Option<f64>,
    pub disk_write: Option<f64>,
    pub download: Option<f64>,
    pub upload: Option<f64>,
    pub connected: Option<bool>,
    pub adapter: Option<String>,
    pub battery: Option<Battery>,
    pub volumes: Vec<Volume>,
    /// Memory promised to apps, and the most Windows can promise.
    pub promised: Option<(u64, u64)>,
    /// Memory holding files that Windows can drop at once.
    pub cached: Option<u64>,
    /// Memory that Windows' core and the drivers hold. Closing apps does not give it back.
    pub drivers: Option<u64>,
    pub uptime: u64,
    /// Only while a page that shows it is open.
    pub depth: Option<crate::Depth>,
}

struct Counters {
    query: Query,
    heat: Option<Counter>,
    clock: Option<Counter>,
    idle: Option<Counter>,
    read: Option<Counter>,
    write: Option<Counter>,
    graphics: Option<Counter>,
}

impl Counters {
    fn open(graphics: bool) -> Option<Self> {
        let query = Query::open()?;
        let add = |wanted: bool, path: &str| wanted.then(|| query.add(path)).flatten();
        let this = Counters {
            heat: add(!graphics, r"\Thermal Zone Information(*)\Temperature"),
            clock: add(
                !graphics,
                r"\Processor Information(_Total)\% Processor Performance",
            ),
            idle: add(!graphics, r"\PhysicalDisk(*)\% Idle Time"),
            read: add(!graphics, r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            write: add(!graphics, r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            graphics: add(graphics, r"\GPU Engine(*)\Utilization Percentage"),
            query,
        };
        this.query.collect();
        Some(this)
    }
}

/// The busiest kind of graphics work, which is what Task Manager shows as graphics use.
fn graphics_share(engines: &[(String, f64)]) -> Option<f64> {
    let mut kinds: HashMap<(&str, &str), f64> = HashMap::new();
    for (name, value) in engines {
        // pid_1234_luid_0x0_0xD1F5_phys_0_eng_0_engtype_3D
        let Some((_, rest)) = name.split_once("luid_") else {
            continue;
        };
        let (chip, kind) = rest.split_once("_eng_").unwrap_or((rest, ""));
        *kinds.entry((chip, kind)).or_default() += value;
    }
    kinds
        .into_values()
        .reduce(f64::max)
        .map(|v| (v / 100.0).clamp(0.0, 1.0))
}

struct Traffic {
    received: u64,
    sent: u64,
    up: bool,
    name: Option<String>,
}

fn traffic() -> Option<Traffic> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: writes one pointer, freed below.
    if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
        return None;
    }
    let mut sum = Traffic {
        received: 0,
        sent: 0,
        up: false,
        name: None,
    };
    // SAFETY: Windows wrote NumEntries rows after the header.
    let rows = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*table).Table).cast(),
            (*table).NumEntries as usize,
        )
    };
    for row in rows {
        let row: &windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2 = row;
        // Bit 0 is a real adapter, bit 1 a filter layer that would count the same bytes again.
        let flags = row.InterfaceAndOperStatusFlags._bitfield;
        if flags & 0b11 != 0b01 {
            continue;
        }
        sum.received += row.InOctets;
        sum.sent += row.OutOctets;
        if row.OperStatus == IfOperStatusUp {
            sum.up = true;
            let end = row.Description.iter().position(|c| *c == 0);
            let text = &row.Description[..end.unwrap_or(row.Description.len())];
            sum.name = Some(String::from_utf16_lossy(text));
        }
    }
    // SAFETY: allocated by GetIfTable2, freed once, not used afterwards.
    unsafe { FreeMibTable(table.cast()) };
    Some(sum)
}

fn core_times(count: usize) -> Vec<CpuTimes> {
    let mut list = vec![SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); count];
    let size = std::mem::size_of_val(list.as_slice()) as u32;
    let mut written = 0;
    // SAFETY: the buffer and its size match. More than 64 processors are cut to the first group.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            list.as_mut_ptr().cast(),
            size,
            &mut written,
        )
    };
    if status < 0 {
        return Vec::new();
    }
    list.truncate(written as usize / size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>());
    list.iter()
        .map(|core| CpuTimes {
            idle: core.IdleTime as u64,
            total: (core.KernelTime + core.UserTime) as u64,
        })
        .collect()
}

/// Milliwatts into the battery, negative while it drains.
fn battery_rate() -> Option<i32> {
    let mut state = SYSTEM_BATTERY_STATE::default();
    // SAFETY: no input; the output buffer and its size match.
    let status = unsafe {
        CallNtPowerInformation(
            SystemBatteryState,
            std::ptr::null(),
            0,
            (&raw mut state).cast(),
            size_of::<SYSTEM_BATTERY_STATE>() as u32,
        )
    };
    // The most negative number means the battery does not say.
    (status == 0 && state.Rate as i32 != i32::MIN).then_some(state.Rate as i32)
}

/// The processor's normal speed in MHz.
pub fn processor_speed() -> Option<u32> {
    crate::system::registry_number(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "~MHz",
    )
}

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes one structure that we own.
    let ok = unsafe { GetSystemPowerStatus(&mut status) };
    // Flag 128 means no battery, 255 means not known.
    if ok == 0 || status.BatteryFlag & 128 != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: status.BatteryLifePercent,
        plugged: status.ACLineStatus == 1,
        seconds_left: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime),
        rate: battery_rate(),
    })
}

/// The built-in drives with a letter.
pub fn volumes() -> Vec<Volume> {
    // SAFETY: takes nothing; answers a bit per drive letter.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .filter_map(|i| {
            let name = format!("{}:", char::from(b'A' + i));
            let root = wide(&format!("{name}\\"));
            let (mut free, mut total) = (0, 0);
            // Only built-in drives: asking a sleeping network or empty card drive can hang.
            // SAFETY: null terminated path; both numbers outlive the call.
            let ok = unsafe {
                GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED
                    && GetDiskFreeSpaceExW(
                        root.as_ptr(),
                        &mut free,
                        &mut total,
                        std::ptr::null_mut(),
                    ) != 0
            };
            (ok && total > 0).then_some(Volume { name, free, total })
        })
        .collect()
}

/// Keeps the earlier readings that speeds and shares are worked out from. Use on one thread.
pub struct Sensors {
    counters: Option<Counters>,
    /// Hundreds of counters, so opened only while the Processor page is on show.
    graphics: Option<Counters>,
    cores: Vec<CpuTimes>,
    traffic: Option<(Instant, Traffic)>,
}

impl Sensors {
    #[allow(clippy::new_without_default)] // Opening counters is work, not a default value.
    pub fn new() -> Self {
        Sensors {
            counters: Counters::open(false),
            graphics: None,
            cores: core_times(crate::processors() as usize),
            traffic: traffic().map(|t| (Instant::now(), t)),
        }
    }

    /// Graphics is read only with `full`.
    pub fn read(&mut self, full: bool) -> Snapshot {
        let mut snapshot = Snapshot {
            battery: battery(),
            volumes: volumes(),
            // SAFETY: takes nothing.
            uptime: unsafe { GetTickCount64() } / 1000,
            ..Default::default()
        };

        let cores = core_times(crate::processors() as usize);
        snapshot.cores = self
            .cores
            .iter()
            .zip(&cores)
            .filter_map(|(old, new)| headroom_core::busy(*old, *new))
            .collect();
        self.cores = cores;

        if let Some(now) = traffic() {
            snapshot.connected = Some(now.up);
            snapshot.adapter = now.name.clone();
            let time = Instant::now();
            if let Some((then, old)) = &self.traffic {
                let seconds = (time - *then).as_secs_f64();
                if seconds > 0.1 {
                    // An adapter that was removed makes the sum smaller; that is not traffic.
                    let speed = |a: u64, b: u64| a.checked_sub(b).map(|n| n as f64 / seconds);
                    snapshot.download = speed(now.received, old.received);
                    snapshot.upload = speed(now.sent, old.sent);
                }
            }
            self.traffic = Some((time, now));
        }

        if let Some(counters) = &self.counters {
            counters.query.collect();
            snapshot.heat = counters
                .query
                .many(counters.heat)
                .into_iter()
                .map(|(_, kelvin)| kelvin - 273.15)
                .filter(|c| (1.0..130.0).contains(c))
                .reduce(f64::max);
            snapshot.clock = counters.query.one(counters.clock).map(|v| v / 100.0);
            snapshot.disk = counters
                .query
                .many(counters.idle)
                .into_iter()
                .filter(|(name, _)| name != "_Total")
                .map(|(_, idle)| 1.0 - (idle / 100.0).clamp(0.0, 1.0))
                .reduce(f64::max);
            snapshot.disk_read = counters.query.one(counters.read);
            snapshot.disk_write = counters.query.one(counters.write);
        }

        if !full {
            self.graphics = None;
        } else if let Some(counters) = &self.graphics {
            counters.query.collect();
            snapshot.graphics = graphics_share(&counters.query.many(counters.graphics));
        } else {
            // Shares need two looks, so the first value comes with the next reading.
            self.graphics = Counters::open(true);
        }

        let mut info = PERFORMANCE_INFORMATION::default();
        let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
        // SAFETY: the size matches the structure.
        if unsafe { GetPerformanceInfo(&mut info, size) } != 0 {
            let bytes = |pages: usize| (pages * info.PageSize) as u64;
            snapshot.promised = Some((bytes(info.CommitTotal), bytes(info.CommitLimit)));
            snapshot.cached = Some(bytes(info.SystemCache));
            snapshot.drivers = Some(bytes(info.KernelTotal));
        }
        snapshot
    }
}

/// Asks Windows for its battery report and reads two capacities and the cycle count from it.
/// Takes a second or two, so call it away from the screen thread. The file is deleted afterwards.
pub fn battery_wear() -> Option<BatteryWear> {
    wear_from_report(&battery_report("wear")?)
}

/// What the battery held each month and how long it lasts. As slow as the one above.
pub fn battery_past() -> Option<headroom_core::battery::Past> {
    headroom_core::battery::read(&battery_report("past")?)
}

fn battery_report(what: &str) -> Option<String> {
    let file = std::env::temp_dir().join(format!(
        "headroom-battery-{what}-{}.xml",
        std::process::id()
    ));
    let tool = crate::system::windows_folder()?.join(r"System32\powercfg.exe");
    let done = Command::new(tool)
        .args(["/batteryreport", "/xml", "/output"])
        .arg(&file)
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let text = std::fs::read_to_string(&file).ok();
    // The report names the laptop, so it is not left behind.
    let _ = std::fs::remove_file(&file);
    done.ok()?;
    text
}

fn wear_from_report(text: &str) -> Option<BatteryWear> {
    let batteries = text
        .split_once("<Batteries>")?
        .1
        .split_once("</Batteries>")?
        .0;
    let number = |name: &str| -> Option<u64> {
        let (_, rest) = batteries.split_once(&format!("<{name}>"))?;
        rest.split_once('<')?.0.trim().parse().ok()
    };
    Some(BatteryWear {
        design: number("DesignCapacity")?,
        full: number("FullChargeCapacity")?,
        // Many batteries report 0 when they do not count.
        cycles: number("CycleCount").filter(|n| *n > 0).map(|n| n as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_snapshot_of_this_laptop_is_plausible() {
        let mut sensors = Sensors::new();
        sensors.read(true);
        std::thread::sleep(Duration::from_millis(1100));
        let s = sensors.read(true);
        println!("{s:#?}");
        assert_eq!(s.cores.len(), crate::processors() as usize);
        assert!(s.cores.iter().all(|c| (0.0..=1.0).contains(c)));
        assert!(!s.volumes.is_empty());
        assert!(s.volumes.iter().all(|v| v.free <= v.total));
        assert!(s.disk.is_none_or(|d| (0.0..=1.0).contains(&d)));
        assert!(s.graphics.is_none_or(|g| (0.0..=1.0).contains(&g)));
        assert!(
            s.promised
                .is_some_and(|(used, most)| used > 0 && used <= most)
        );
        assert!(s.uptime > 0);
        assert!(processor_speed().is_some_and(|mhz| (200..10_000).contains(&mhz)));
        println!("wear {:?}", battery_wear());
        println!("past {:#?}", crate::battery_past());
    }

    #[test]
    fn graphics_is_the_busiest_kind_not_the_sum() {
        let engines = [
            ("pid_1_luid_0xA_phys_0_eng_0_engtype_3D", 10.0),
            ("pid_2_luid_0xA_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_1_luid_0xA_phys_0_eng_1_engtype_Copy", 20.0),
        ]
        .map(|(n, v)| (n.to_string(), v));
        assert_eq!(graphics_share(&engines), Some(0.25));
        assert_eq!(graphics_share(&[]), None);
    }

    #[test]
    fn battery_report_is_read_from_the_battery_part_only() {
        let text = "<A><DesignCapacity>9</DesignCapacity></A><Batteries><Battery>\
            <DesignCapacity>37000</DesignCapacity><FullChargeCapacity>23338</FullChargeCapacity>\
            <CycleCount>547</CycleCount></Battery></Batteries>";
        let wear = wear_from_report(text).expect("reads");
        assert_eq!(
            (wear.design, wear.full, wear.cycles),
            (37000, 23338, Some(547))
        );
        assert_eq!(wear_from_report("nonsense"), None);
    }
}
