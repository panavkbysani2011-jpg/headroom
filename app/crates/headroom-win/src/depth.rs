//! The readings below the surface: what memory is made of, what holds the processor back, how long a drive takes.
//! Read only while a page that shows them is open. No administrator and no driver.

use crate::pdh::{Counter, Query};
use windows_sys::{
    Wdk::System::SystemInformation::NtQuerySystemInformation,
    Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
};

/// Exact sizes in bytes. Windows does not promise that this question stays, so every use has a fallback.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lists {
    pub empty: u64,
    /// Must be written to the drive before it can be used for something else.
    pub changed: u64,
    /// Files and app parts kept ready, from the least to the most important.
    pub ready: [u64; 8],
    pub damaged: u64,
}

/// `None` means that Windows did not say, never that it is 0.
#[derive(Clone, Debug, Default)]
pub struct Depth {
    pub lists: Option<Lists>,
    /// What the core of Windows and the drivers really hold in memory.
    pub kernel: Option<u64>,
    /// Pages a second that had to be fetched from the drive.
    pub fetched: Option<f64>,
    /// Share of the page file in use, and the most since the restart.
    pub page_file: Option<(f64, f64)>,
    /// The most memory that was ever promised since the restart.
    pub promised_most: Option<u64>,
    pub graphics_memory: Option<u64>,
    pub megahertz: Option<f64>,
    /// 1 means not held back. The firmware lowers the first, the cooling rules of Windows the second.
    pub limit: Option<f64>,
    pub heat_limit: Option<f64>,
    pub watts: Option<f64>,
    /// Speed of each logical core in MHz, and whether Windows lets it rest.
    pub cores: Vec<(f64, bool)>,
    pub chips: Vec<crate::Chip>,
    /// Shares of the processor's time: apps, Windows, and drivers.
    pub work: Option<[f64; 3]>,
    /// Seconds for one read and one write on the slowest drive, and how many wait there.
    pub drive: Option<[f64; 3]>,
}

struct Paths {
    kernel: [Option<Counter>; 4],
    fetched: Option<Counter>,
    page_file: [Option<Counter>; 2],
    graphics_memory: [Option<Counter>; 2],
    megahertz: Option<Counter>,
    limit: Option<Counter>,
    heat_limit: Option<Counter>,
    watts: Option<Counter>,
    cores: [Option<Counter>; 2],
    work: [Option<Counter>; 4],
    drive: [Option<Counter>; 3],
}

pub struct DepthReader {
    query: Query,
    paths: Paths,
}

impl DepthReader {
    pub fn new() -> Option<Self> {
        let query = Query::open()?;
        let paths = Paths {
            kernel: [
                r"\Memory\Pool Paged Resident Bytes",
                r"\Memory\Pool Nonpaged Bytes",
                r"\Memory\System Driver Resident Bytes",
                r"\Memory\System Code Resident Bytes",
            ]
            .map(|p| query.add(p)),
            fetched: query.add(r"\Memory\Pages Input/sec"),
            page_file: [
                r"\Paging File(_Total)\% Usage",
                r"\Paging File(_Total)\% Usage Peak",
            ]
            .map(|p| query.add(p)),
            graphics_memory: [
                r"\GPU Adapter Memory(*)\Shared Usage",
                r"\GPU Adapter Memory(*)\Dedicated Usage",
            ]
            .map(|p| query.add(p)),
            megahertz: query.add(r"\Processor Information(_Total)\Actual Frequency"),
            limit: query.add(r"\Processor Information(_Total)\% Performance Limit"),
            heat_limit: query.add(r"\Thermal Zone Information(*)\% Passive Limit"),
            watts: query.add(POWER),
            cores: [
                r"\Processor Information(*)\Actual Frequency",
                r"\Processor Information(*)\Parking Status",
            ]
            .map(|p| query.add(p)),
            work: [
                r"\Processor Information(_Total)\% User Time",
                r"\Processor Information(_Total)\% Privileged Time",
                r"\Processor Information(_Total)\% DPC Time",
                r"\Processor Information(_Total)\% Interrupt Time",
            ]
            .map(|p| query.add(p)),
            drive: [
                r"\PhysicalDisk(*)\Avg. Disk sec/Read",
                r"\PhysicalDisk(*)\Avg. Disk sec/Write",
                r"\PhysicalDisk(*)\Current Disk Queue Length",
            ]
            .map(|p| query.add(p)),
        };
        // Most values are the change between two looks.
        query.collect();
        Some(DepthReader { query, paths })
    }

    pub fn read(&self) -> Depth {
        let (query, paths) = (&self.query, &self.paths);
        query.collect();
        let one = |counter: Option<Counter>| query.one(counter);
        let largest = |counter: Option<Counter>| {
            let all = query.many(counter).into_iter();
            all.filter(|(name, _)| name != "_Total")
                .map(|(_, v)| v)
                .reduce(f64::max)
        };
        let share = |value: f64| (value / 100.0).clamp(0.0, 1.0);
        let [user, kernel, dpc, interrupt] = paths.work.map(one);
        let work = user.zip(kernel).map(|(user, kernel)| {
            // Windows counts the work of drivers inside its own time.
            let drivers = dpc.unwrap_or(0.0) + interrupt.unwrap_or(0.0);
            [user, (kernel - drivers).max(0.0), drivers].map(share)
        });
        let [reading, writing, waiting] = paths.drive.map(largest);
        let kernel = paths.kernel.map(one);
        let graphics: Vec<f64> = paths
            .graphics_memory
            .iter()
            .filter_map(|c| largest(*c))
            .collect();
        Depth {
            lists: lists(),
            kernel: kernel
                .iter()
                .all(Option::is_some)
                .then(|| kernel.iter().flatten().sum::<f64>() as u64),
            fetched: one(paths.fetched),
            page_file: one(paths.page_file[0])
                .zip(one(paths.page_file[1]))
                .map(|(now, most)| (share(now), share(most))),
            promised_most: promised_most(),
            graphics_memory: (!graphics.is_empty()).then(|| graphics.iter().sum::<f64>() as u64),
            megahertz: one(paths.megahertz).filter(|v| *v > 0.0),
            // Laptops without such a limit say 0 as well.
            limit: one(paths.limit).filter(|v| *v > 0.0).map(share),
            heat_limit: query
                .many(paths.heat_limit)
                .into_iter()
                .map(|(_, v)| v)
                .filter(|v| *v > 0.0)
                .reduce(f64::min)
                .map(share),
            watts: in_watts(one(paths.watts)),
            cores: cores(query.many(paths.cores[0]), &query.many(paths.cores[1])),
            chips: crate::chips(),
            work,
            drive: reading
                .zip(writing)
                .zip(waiting)
                .map(|((r, w), q)| [r, w, q]),
        }
    }
}

/// The names are "0,3" for the fourth core of the first chip. Sums are left out.
fn cores(speeds: Vec<(String, f64)>, resting: &[(String, f64)]) -> Vec<(f64, bool)> {
    let place = |name: &str| -> Option<(u32, u32)> {
        let (chip, core) = name.split_once(',')?;
        Some((chip.trim().parse().ok()?, core.trim().parse().ok()?))
    };
    let mut all: Vec<_> = { speeds.into_iter() }
        .filter_map(|(name, speed)| {
            let rests = resting.iter().any(|(n, v)| *n == name && *v > 0.5);
            Some((place(&name)?, (speed, rests)))
        })
        .collect();
    all.sort_by_key(|(place, _)| *place);
    all.into_iter().map(|(_, core)| core).collect()
}

/// How much power the processor chip takes, on average between two looks. One counter only, so it can stay open.
pub struct Meter {
    query: Query,
    watts: Option<Counter>,
}

// SAFETY: a query belongs to nobody in particular. It is only used through this one owner.
unsafe impl Send for Meter {}

impl Meter {
    /// `None` if this laptop has no such meter.
    pub fn new() -> Option<Self> {
        let query = Query::open()?;
        let watts = query.add(POWER);
        watts?;
        query.collect();
        Some(Meter { query, watts })
    }

    pub fn watts(&self) -> Option<f64> {
        self.query.collect();
        in_watts(self.query.one(self.watts))
    }
}

const POWER: &str = r"\Energy Meter(RAPL_Package0_PKG)\Power";

/// The meter counts thousandths of a watt.
fn in_watts(value: Option<f64>) -> Option<f64> {
    value
        .map(|v| v / 1000.0)
        .filter(|v| (0.01..500.0).contains(v))
}

fn promised_most() -> Option<u64> {
    let mut info = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    // SAFETY: the size matches the structure.
    (unsafe { GetPerformanceInfo(&mut info, size) } != 0)
        .then(|| (info.CommitPeak * info.PageSize) as u64)
}

const MEMORY_LISTS: i32 = 80;
const PAGE: u64 = 4096;

fn lists() -> Option<Lists> {
    // Empty (two kinds), changed (two kinds), damaged, 8 kinds of ready, 8 kinds of reused, changed for the page file.
    let mut pages = [0usize; 22];
    let mut written = 0;
    // SAFETY: the size passed is the size of the buffer.
    let status = unsafe {
        NtQuerySystemInformation(
            MEMORY_LISTS,
            pages.as_mut_ptr().cast(),
            size_of_val(&pages) as u32,
            &mut written,
        )
    };
    // Another size would mean another order of the numbers.
    if status < 0 || written as usize != size_of_val(&pages) {
        return None;
    }
    let bytes = |i: usize| pages[i] as u64 * PAGE;
    Some(Lists {
        empty: bytes(0) + bytes(1),
        changed: bytes(2) + bytes(3),
        damaged: bytes(4),
        ready: std::array::from_fn(|i| bytes(5 + i)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_of_the_chip_gives_a_believable_number() {
        let begun = std::time::Instant::now();
        let Some(meter) = Meter::new() else {
            return;
        };
        let opened = begun.elapsed();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let watts = meter.watts();
        println!("chip: {watts:?} W, opened in {opened:?}");
        assert!(watts.is_none_or(|w| w > 0.1 && w < 200.0));
    }

    #[test]
    fn the_depth_of_this_laptop_is_plausible() {
        let reader = DepthReader::new().expect("counters");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let depth = reader.read();
        println!("{depth:#?}");
        let total = crate::memory().expect("memory").total;
        if let Some(lists) = depth.lists {
            let all = lists.empty + lists.changed + lists.ready.iter().sum::<u64>();
            assert!(all > 0 && all < total, "{lists:?}");
        }
        assert!(depth.kernel.is_none_or(|k| k > 0 && k < total));
        assert!(depth.promised_most.is_some_and(|p| p > 0));
        assert!(depth.work.is_none_or(|w| w.iter().sum::<f64>() <= 1.05));
        assert!(
            depth
                .megahertz
                .is_none_or(|m| (100.0..10_000.0).contains(&m))
        );
    }
}
