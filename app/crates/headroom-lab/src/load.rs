//! Programs that load the laptop in a chosen way. They end when the lab ends, because their input closes then.

use std::{
    fs,
    hint::black_box,
    io::{Read, Seek, SeekFrom, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NO_BUFFERING: u32 = 0x2000_0000;
const DELETE_ON_CLOSE: u32 = 0x0400_0000;
const WRITE_AND_DELETE: u32 = 0x4001_0000;
const NO_WINDOW: u32 = 0x0800_0000;
const MIB: usize = 1 << 20;

/// Small steps of a number, the same for the same seed.
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

pub fn think(turns: u32) -> f64 {
    let mut x = 1.000_1_f64;
    for _ in 0..turns {
        x = black_box(x * 1.000_000_1 + 0.1).sqrt();
    }
    x
}

/// Memory with contents that are half easy to squeeze, like that of real apps.
pub fn fill(block: &mut [u64], dice: &mut Dice) {
    for (i, value) in block.iter_mut().enumerate() {
        *value = if i / 256 % 2 == 0 {
            dice.next()
        } else {
            (i % 7) as u64
        };
    }
}

/// Reads random places past everything Windows remembers.
pub fn random_reads(file: &Path, kib: usize, seed: u64, mut each: impl FnMut(Duration) -> bool) {
    let Ok(mut file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(NO_BUFFERING)
        .open(file)
    else {
        return;
    };
    let size = kib * 1024;
    let blocks = file.metadata().map_or(0, |m| m.len()) / size as u64;
    let mut space = vec![0u8; size + 4096];
    let start = space.as_ptr().align_offset(4096);
    let mut dice = Dice(seed);
    if blocks < 2 {
        return;
    }
    loop {
        let at = dice.below(blocks as usize) as u64 * size as u64;
        let begun = Instant::now();
        let good = file.seek(SeekFrom::Start(at)).is_ok()
            && file.read_exact(&mut space[start..start + size]).is_ok();
        if !good || !each(begun.elapsed()) {
            return;
        }
    }
}

fn spin(duty: u64) {
    loop {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_millis(duty) {
            black_box(think(2_000));
        }
        if duty < 100 {
            std::thread::sleep(Duration::from_millis(100 - duty));
        }
    }
}

/// Holds memory. A share of it is touched all the time, the rest is cold.
fn hold(mib: usize, hot: usize) {
    let mut dice = Dice(mib as u64 + 5);
    let mut all: Vec<Vec<u64>> = Vec::new();
    for _ in 0..mib / 16 {
        let mut block = vec![0u64; 16 * MIB / 8];
        fill(&mut block, &mut dice);
        all.push(block);
    }
    let hot = all.len() * hot / 100;
    loop {
        for block in &mut all[..hot] {
            for value in block.iter_mut().step_by(512) {
                *value = value.wrapping_add(1);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if hot == 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Grows by so much every second up to an end, the way a leak or a very large document does. Stops when Windows has
/// little left to promise, because then other programs would fail.
fn leak(mib_a_second: usize, end: usize, hot: usize) {
    let mut sensors = headroom_win::Sensors::new();
    let mut dice = Dice(end as u64 + 11);
    let mut all: Vec<Vec<u64>> = Vec::new();
    // Four steps a second, so that it is a line and not a staircase.
    let step = (mib_a_second * MIB / 4 / 8).max(512);
    loop {
        let begun = Instant::now();
        let left = sensors
            .read(false)
            .promised
            .map_or(u64::MAX, |(now, most)| most.saturating_sub(now));
        for _ in 0..4 {
            if all.len() * step * 8 < end * MIB && left > 1_600 << 20 {
                let mut block = vec![0u64; step];
                fill(&mut block, &mut dice);
                all.push(block);
            }
            std::thread::sleep(Duration::from_millis(180));
        }
        let hot = all.len() * hot / 100;
        for value in all[..hot]
            .iter_mut()
            .flat_map(|b| b.iter_mut().step_by(512))
        {
            *value = value.wrapping_add(1);
        }
        std::thread::sleep(Duration::from_secs(1).saturating_sub(begun.elapsed()));
    }
}

/// Looks through many small files, the way a search index or a virus scanner does. Reads only.
fn walk() {
    loop {
        let mut open = vec![
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Windows\WinSxS"),
        ];
        while let Some(folder) = open.pop() {
            let Ok(list) = fs::read_dir(folder) else {
                continue;
            };
            for entry in list.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    open.push(entry.path());
                } else if kind.is_file()
                    && let Ok(mut file) = fs::File::open(entry.path())
                {
                    let _ = file.read(&mut [0u8; 4096]);
                }
            }
        }
    }
}

/// Writes at a limited speed into the same 64 MB again and again, so the drive hardly wears.
fn write(folder: &Path, mib_a_second: usize) {
    let path = folder.join(format!("write-{}.bin", std::process::id()));
    // This program is always stopped from outside, so Windows removes the file when its last handle is gone.
    let file = fs::OpenOptions::new()
        .access_mode(WRITE_AND_DELETE)
        .create(true)
        .write(true)
        .truncate(true)
        .custom_flags(DELETE_ON_CLOSE)
        .open(&path);
    let Ok(mut file) = file else {
        return;
    };
    let mut block = vec![0u64; MIB / 8];
    fill(&mut block, &mut Dice(9));
    // SAFETY: plain numbers seen as bytes, same memory and length.
    let bytes = unsafe { std::slice::from_raw_parts(block.as_ptr().cast::<u8>(), MIB) };
    let mut count = 0usize;
    loop {
        count += 1;
        if count.is_multiple_of(64) {
            let _ = file.seek(SeekFrom::Start(0));
        }
        let _ = file.write_all(bytes);
        let _ = file.sync_data();
        std::thread::sleep(Duration::from_millis(1000 / mib_a_second.max(1) as u64));
    }
}

/// `cpu:threads:duty`, `read:threads:kib:pause`, `write:mib`, `mem:mib:hot`, `leak:mib a second:end:hot`,
/// `spawn:a second`, `files:threads`
pub fn run(spec: &str, big: &Path) {
    for (n, part) in spec.split(',').enumerate() {
        let words: Vec<&str> = part.split(':').collect();
        let number = |i: usize| {
            words
                .get(i)
                .and_then(|w| w.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let (a, b, c) = (number(1), number(2), number(3));
        let big = big.to_path_buf();
        match words[0] {
            "cpu" => (0..a).for_each(|_| {
                std::thread::spawn(move || spin(b as u64));
            }),
            "read" => (0..a).for_each(|i| {
                let big = big.clone();
                std::thread::spawn(move || {
                    random_reads(&big, b, (n * 100 + i) as u64, |_| {
                        if c > 0 {
                            std::thread::sleep(Duration::from_millis(c as u64));
                        }
                        true
                    });
                });
            }),
            "write" => {
                std::thread::spawn(move || write(big.parent().unwrap_or(&big), a));
            }
            "mem" => {
                std::thread::spawn(move || hold(a, b));
            }
            "leak" => {
                std::thread::spawn(move || leak(a, b, c));
            }
            "spawn" => {
                std::thread::spawn(move || {
                    loop {
                        let _ = open("nothing");
                        std::thread::sleep(Duration::from_millis(1000 / a.max(1) as u64));
                    }
                });
            }
            "files" => (0..a).for_each(|_| {
                std::thread::spawn(walk);
            }),
            "gpu" => {
                std::thread::spawn(move || crate::gpu::hog(a as u32, b as u64));
            }
            _ => {}
        }
    }
    // Closed when the lab ends, however it ends.
    let _ = std::io::stdin().read(&mut [0u8; 1]);
    std::process::exit(0);
}

/// Starts a program and waits for it. "nothing" ends at once, "task" does the small task that the app uses to see
/// if help worked. What opening something feels like.
pub fn open(what: &str) -> Option<Duration> {
    let begun = Instant::now();
    Command::new(std::env::current_exe().ok()?)
        .arg(what)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .creation_flags(NO_WINDOW)
        .status()
        .ok()?;
    Some(begun.elapsed())
}
