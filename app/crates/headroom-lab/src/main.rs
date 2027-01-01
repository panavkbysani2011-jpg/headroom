//! The lab: `headroom-lab run <hours> <file.csv> [seed]`. It loads the laptop in many ways, measures how much an app
//! in front suffers, tries every lever on the apps behind it, measures again, and writes everything down.
//! It only ever touches programs that it started itself.

mod behind;
mod gpu;
mod helpers;
mod load;
mod night;
mod people;
mod train;
mod victim;

use headroom_core::{
    changes::{Laptop, Speed},
    smooth::Signs,
};
use headroom_win::{Sensors, Strain, Windows};
use load::Dice;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

const NO_WINDOW: u32 = 0x0800_0000;
const NAMES: [&str; 4] = ["zzlaba", "zzlabb", "zzlabc", "zzlabd"];
/// Real programs that work hard and change nothing.
const REAL: [(&str, &str); 6] = [
    ("zztar", r"real -czf NUL C:\Windows\System32"),
    ("zzzip", r"real -cJf NUL C:\Windows\WinSxS"),
    (
        "zzhash",
        "real -e for(;;)require('crypto').createHash('sha256').update(Buffer.alloc(1e7)).digest()",
    ),
    ("zznode", "real -e x=1;for(;;){x=(x*1.0001+1)%1e9}"),
    (
        "zzpack",
        "real -e z=require('zlib');b=require('crypto').randomBytes(1e6);f=()=>z.brotliCompress(b,f);for(i=0;i<8;i++)f()",
    ),
    (
        "zzlook",
        r"real -e s=require('fs');w=p=>{for(n_of_s.readdirSync(p)){try{s.readFileSync(p+n);}catch(e){}}};for(;;)w('C:/Windows/System32/')",
    ),
];
/// What can be done to an app in the background. All but the last can be taken back.
const LEVERS: [&str; 6] = ["calm", "priority", "efficiency", "drive", "memory", "trim"];

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

struct Victim {
    child: Child,
    ask: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl Victim {
    fn start(own: &Path, big: &Path) -> io::Result<Self> {
        let mut child = Command::new(own)
            .arg("victim")
            .arg(big)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(NO_WINDOW)
            .spawn()?;
        let none = || io::Error::other("no pipe");
        let ask = child.stdin.take().ok_or_else(none)?;
        let answers = BufReader::new(child.stdout.take().ok_or_else(none)?);
        Ok(Victim {
            child,
            ask,
            answers,
        })
    }

    fn ask(&mut self, what: &str) -> io::Result<Vec<f64>> {
        writeln!(self.ask, "{what}")?;
        let mut line = String::new();
        self.answers.read_line(&mut line)?;
        Ok(line
            .trim()
            .split(',')
            .map(|w| w.parse().unwrap_or(f64::NAN))
            .collect())
    }
}

/// A program that loads the laptop. Ended when dropped.
struct Hog {
    name: String,
    spec: String,
    child: Child,
}

impl Drop for Hog {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone, Copy, Default)]
struct Use {
    processor: f64,
    traffic: f64,
    memory: f64,
}

struct Lab {
    folder: PathBuf,
    big: PathBuf,
    dice: Dice,
    strain: Strain,
    sensors: Sensors,
    victim: Victim,
    all: u32,
}

impl Lab {
    fn hog(&self, name: &str, spec: &str) -> io::Result<Hog> {
        let program = self.folder.join(format!("{name}.exe"));
        let mut command = Command::new(&program);
        match spec.strip_prefix("real ") {
            // Real programs, copied under a name of ours, so that nothing of the person's is touched.
            Some(words) => command.args(words.split(' ').map(|w| w.replace("_of_", " of "))),
            None => command.arg("hog").arg(spec).arg(&self.big),
        };
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .current_dir(&self.folder)
            .creation_flags(NO_WINDOW)
            .spawn()?;
        Ok(Hog {
            name: name.into(),
            spec: spec.into(),
            child,
        })
    }

    /// Waits while the person is here, a build runs, the laptop is hot, or memory is short. Says how long it waited.
    fn safe(&mut self) -> Duration {
        let begun = Instant::now();
        let mut said = "";
        loop {
            let running = headroom_win::running().unwrap_or_default();
            let builds = ["rustc", "cargo", "headroom", "rust-lld"];
            let busy = running
                .iter()
                .any(|p| builds.contains(&headroom_core::plain_name(p).as_str()));
            let snapshot = self.sensors.read(false);
            let heat = snapshot.heat.unwrap_or(0.0);
            let commit = snapshot
                .promised
                .map_or(u64::MAX, |(now, most)| most.saturating_sub(now));
            let why = if self.folder.join("stop").exists() {
                println!("told to stop");
                std::process::exit(0);
            } else if headroom_win::idle_seconds() < 120 {
                // Nothing of ours stays on the screen of somebody who works.
                let _ = self.victim.child.kill();
                "somebody uses the laptop"
            } else if busy || self.folder.join("pause").exists() {
                "a build or a test runs"
            } else if heat >= if said == "hot" { 78.0 } else { 93.0 } {
                "hot"
            } else if headroom_win::plugged_in() == Some(false) {
                "no charger"
            } else if commit < 2 << 30 {
                "memory is short"
            } else {
                if !said.is_empty() {
                    println!("goes on");
                    wait(2_000);
                }
                return begun.elapsed();
            };
            if why != said {
                println!("waits: {why}");
                said = why;
            }
            wait(3_000);
        }
    }

    /// The app in front is started again if it was closed.
    fn front_again(&mut self) -> io::Result<()> {
        let ended = self.victim.child.try_wait();
        if ended.is_ok_and(|e| e.is_some()) {
            self.victim = Victim::start(&self.folder.join("zzfront.exe"), &self.big)?;
        }
        Ok(())
    }

    fn uses(&self, hogs: &[Hog], seconds: f64) -> Vec<Use> {
        let look = || {
            (
                headroom_win::processes().unwrap_or_default(),
                headroom_win::traffic(),
            )
        };
        let begun = Instant::now();
        let (before, old) = look();
        std::thread::sleep(Duration::from_secs_f64(seconds));
        let (after, new) = look();
        let ticks = begun.elapsed().as_nanos() as u64 / 100;
        let time = begun.elapsed().as_secs_f64();
        let apps = headroom_core::apps(&before, &after, ticks, self.all);
        hogs.iter()
            .map(|hog| {
                let app = apps
                    .iter()
                    .find(|a| headroom_core::plain_name(&a.name) == hog.name);
                let bytes = |of: &BTreeMap<String, u64>| *of.get(&hog.name).unwrap_or(&0) as f64;
                Use {
                    processor: app.map_or(0.0, |a| a.cpu),
                    traffic: (bytes(&new) - bytes(&old)).max(0.0) / time,
                    memory: app.map_or(0.0, |a| a.memory as f64),
                }
            })
            .collect()
    }

    fn signs(&mut self) -> Signs {
        let first = headroom_win::cpu_times();
        self.strain.read(None);
        wait(1_200);
        let busy = first
            .zip(headroom_win::cpu_times())
            .and_then(|(a, b)| headroom_core::busy(a, b));
        self.strain.read(busy)
    }

    /// One made-up app.
    fn spec(&mut self, cores: usize) -> String {
        let d = &mut self.dice;
        let n = [1, 1, 2, cores / 2, cores, cores * 2, cores * 3];
        let mut parts = Vec::new();
        match d.below(12) {
            0..=3 => parts.push(format!(
                "cpu:{}:{}",
                d.pick(&n).max(1),
                d.pick(&[15, 40, 70, 100, 100])
            )),
            4..=5 => parts.push(format!(
                "read:{}:{}:{}",
                d.pick(&[1, 2, 4, 8, 16, 32]),
                d.pick(&[4, 16, 64, 256, 1024]),
                d.pick(&[0, 0, 0, 2, 20])
            )),
            6 => parts.push(format!("write:{}", d.pick(&[1, 3, 8]))),
            7 => parts.push(format!("files:{}", d.pick(&[1, 2, 4]))),
            8 => parts.push(format!("spawn:{}", d.pick(&[2, 8, 20]))),
            9 => parts.push(format!("mem:{}:{}", d.pick(&[100, 300]), d.pick(&[0, 100]))),
            _ => {
                parts.push(format!("cpu:{}:{}", d.pick(&n).max(1), d.pick(&[40, 100])));
                parts.push(format!(
                    "read:{}:{}:0",
                    d.pick(&[1, 4, 16]),
                    d.pick(&[4, 64, 512])
                ));
            }
        }
        parts.join(",")
    }
}

fn pull(lever: &str, hogs: &[&Hog]) -> Vec<(u32, u64, Speed)> {
    let mut old = Vec::new();
    for hog in hogs {
        for part in headroom_win::parts(&hog.name).unwrap_or_default() {
            let Ok(Some(now)) = Windows.speed(part.pid, part.started) else {
                continue;
            };
            let calm = Speed::CALM;
            let new = match lever {
                "calm" => now.calmer(),
                "priority" => Speed {
                    priority: calm.priority,
                    ..now
                },
                "efficiency" => Speed {
                    throttle: calm.throttle,
                    ..now
                },
                "drive" => Speed {
                    drive: calm.drive,
                    ..now
                },
                "memory" => Speed {
                    memory: calm.memory,
                    ..now
                },
                "trim" => {
                    headroom_win::trim(part.pid, part.started);
                    continue;
                }
                _ => continue,
            };
            old.push((part.pid, part.started, now));
            let _ = Windows.set_speed(part.pid, part.started, new);
        }
    }
    old
}

fn text(value: Option<f64>) -> String {
    value.map_or(String::new(), |v| format!("{v:.4}"))
}

/// How many numbers the program in front gives, before the one that says whether it was in front.
const MEASURES: usize = 9;
const HEAD: &str = "at,scene,kind,cores,busy,queue,fetched,free,drive_busy,drive_queue,limit,answer,gap,heat,apps,target,processor,traffic,memory,rest_processor,rest_traffic,lever,b_frame,b_frame95,b_late,b_think,b_think95,b_read,b_read95,b_open,b_task,front,a_frame,a_frame95,a_late,a_think,a_think95,a_read,a_read95,a_open,a_task,cost_processor,cost_traffic,spec";

/// One situation with several tries, each between two looks at how it is without help.
fn scene(lab: &mut Lab, number: u64, out: &mut fs::File) -> io::Result<()> {
    let cores = lab
        .dice
        .pick(&[lab.all, lab.all, lab.all, 4, 4, 2])
        .min(lab.all);
    victim::pin(cores);
    lab.victim.ask(&format!("cores {cores}"))?;
    let real = lab.dice.below(3) == 0;
    let count = lab.dice.pick(&[0, 1, 1, 1, 2, 2, 3, 4]);
    let mut hogs = Vec::new();
    if real {
        for _ in 0..lab.dice.pick(&[1, 1, 2, 3]) {
            let (name, spec) = REAL[lab.dice.below(REAL.len())];
            if hogs.iter().all(|h: &Hog| h.name != name)
                && lab.folder.join(format!("{name}.exe")).exists()
            {
                hogs.push(lab.hog(name, spec)?);
            }
        }
    } else {
        for name in NAMES.iter().take(count) {
            let spec = lab.spec(cores as usize);
            hogs.push(lab.hog(name, &spec)?);
        }
    }
    // The lab itself needs all of the laptop to look.
    victim::pin(64);
    wait(1_500);
    let signs = lab.signs();
    let uses = lab.uses(&hogs, 1.0);
    let heat = lab.sensors.read(false).heat;
    let mut before = lab.victim.ask("measure")?;
    let sum = uses.iter().fold(Use::default(), |a, u| Use {
        processor: a.processor + u.processor,
        traffic: a.traffic + u.traffic,
        memory: a.memory + u.memory,
    });
    let tries = if hogs.is_empty() { 1 } else { 5 };
    for turn in 0..tries {
        // Everything at once, one app, or nothing at all, which shows how much is chance.
        let whole = hogs.len() > 1 && lab.dice.below(4) == 0;
        let which = lab.dice.below(hogs.len());
        let lever = match turn {
            _ if hogs.is_empty() => "nothing",
            0 => "calm",
            _ => lab.dice.pick(&[
                "calm", "calm", LEVERS[1], LEVERS[2], LEVERS[3], LEVERS[4], LEVERS[5], "nothing",
            ]),
        };
        let chosen: Vec<&Hog> = match () {
            () if hogs.is_empty() => vec![],
            () if whole => hogs.iter().collect(),
            () => vec![&hogs[which]],
        };
        let old = pull(lever, &chosen);
        wait(500);
        let after = lab.victim.ask("measure")?;
        let later = if chosen.is_empty() {
            vec![]
        } else {
            lab.uses(&hogs, 0.8)
        };
        for (pid, started, speed) in old {
            let _ = Windows.set_speed(pid, started, speed);
        }
        wait(400);
        let again = lab.victim.ask("measure")?;
        let own = match () {
            () if hogs.is_empty() => Use::default(),
            () if whole => sum,
            () => uses[which],
        };
        let then = match () {
            () if later.is_empty() => Use::default(),
            () if whole => later.iter().fold(Use::default(), |a, u| Use {
                processor: a.processor + u.processor,
                traffic: a.traffic + u.traffic,
                memory: 0.0,
            }),
            () => later[which],
        };
        let base: Vec<f64> = before
            .iter()
            .zip(&again)
            .map(|(a, b)| (a + b) / 2.0)
            .collect();
        let list = |v: &[f64]| {
            v.iter()
                .take(MEASURES)
                .map(|x| format!("{x:.4}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let drive = signs.drive.unwrap_or((f64::NAN, f64::NAN));
        let target = if whole {
            "all".to_string()
        } else {
            chosen.first().map_or(String::new(), |h| h.name.clone())
        };
        let line = format!(
            "{},{number},{},{cores},{},{},{},{},{:.4},{:.4},{},{},{},{},{},{target},{:.4},{:.0},{:.0},{:.4},{:.0},{lever},{},{},{},{:.4},{:.0},{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            if real { "real" } else { "made" },
            text(signs.busy),
            text(signs.queue),
            text(signs.fetched),
            text(signs.free),
            drive.0,
            drive.1,
            text(signs.limit),
            text(signs.answer),
            text(signs.gap),
            text(heat),
            hogs.len(),
            own.processor,
            own.traffic,
            own.memory,
            sum.processor - own.processor,
            sum.traffic - own.traffic,
            list(&base),
            base.get(MEASURES).copied().unwrap_or(0.0),
            list(&after),
            then.processor,
            then.traffic,
            hogs.iter()
                .map(|h| h.spec.replace(',', "+"))
                .collect::<Vec<_>>()
                .join(" | "),
        );
        if line.split(',').count() != HEAD.split(',').count() {
            return Err(io::Error::other(format!(
                "a row does not fit the heading: {line}"
            )));
        }
        writeln!(out, "{line}")?;
        before = again;
    }
    out.flush()
}

/// Memory is short, and the person opens something large. Does it help to take memory from an app that rests?
fn shortage(lab: &mut Lab, number: u64, out: &mut fs::File) -> io::Result<()> {
    let free = headroom_win::free_memory().unwrap_or(0) >> 20;
    // Leaves about 350 MB, so Windows has to find memory when the large thing opens.
    let size = free.saturating_sub(300).clamp(200, 3_500) as usize;
    let lever = lab.dice.pick(&["nothing", "trim", "memory", "trim early"]);
    let hog = lab.hog(NAMES[0], &format!("mem:{size}:0"))?;
    wait(3_500 + size as u64);
    let signs = lab.signs();
    if lever == "trim early" {
        pull("trim", &[&hog]);
        // Time in which Windows can write it away before anybody waits for it.
        wait(6_000);
    } else {
        pull(lever, &[&hog]);
        wait(300);
    }
    let after = headroom_win::free_memory().unwrap_or(0) >> 20;
    let took = lab.victim.ask("touch 1200")?;
    let frames = lab.victim.ask("measure")?;
    writeln!(
        out,
        "{number},{size},{free},{},{},{lever},{after},{:.4},{:.4},{:.4}",
        text(signs.free),
        text(signs.fetched),
        took.first().copied().unwrap_or(f64::NAN),
        frames.get(1).copied().unwrap_or(f64::NAN),
        frames.get(8).copied().unwrap_or(f64::NAN),
    )?;
    out.flush()
}

/// A gigabyte to read from, made once.
fn large_file(big: &Path) -> io::Result<()> {
    if fs::metadata(big).map_or(0, |m| m.len()) < 1 << 30 {
        let mut file = fs::File::create(big)?;
        let mut block = vec![0u64; (4 << 20) / 8];
        let mut dice = Dice(1);
        for _ in 0..256 {
            load::fill(&mut block, &mut dice);
            // SAFETY: plain numbers seen as bytes, same memory and length.
            file.write_all(unsafe {
                std::slice::from_raw_parts(block.as_ptr().cast::<u8>(), block.len() * 8)
            })?;
        }
        file.sync_all()?;
    }
    Ok(())
}

/// Everything a night needs: copies of programs under own names, a large file to read, a window in front.
fn prepare(seed: u64) -> io::Result<Lab> {
    let own = std::env::current_exe()?;
    let folder = own.parent().unwrap_or(Path::new(".")).join("lab");
    fs::create_dir_all(&folder)?;
    for name in ["stop", "pause"] {
        let _ = fs::remove_file(folder.join(name));
    }
    for name in NAMES.into_iter().chain(["zzfront", "zzherald"]) {
        fs::copy(&own, folder.join(format!("{name}.exe")))?;
    }
    for (from, name) in [
        (r"C:\Windows\System32\tar.exe", "zztar"),
        (r"C:\Windows\System32\tar.exe", "zzzip"),
        (r"C:\Program Files\nodejs\node.exe", "zzhash"),
        (r"C:\Program Files\nodejs\node.exe", "zznode"),
        (r"C:\Program Files\nodejs\node.exe", "zzpack"),
        (r"C:\Program Files\nodejs\node.exe", "zzlook"),
    ] {
        // Without one of them there are only fewer kinds.
        let _ = fs::copy(from, folder.join(format!("{name}.exe")));
    }
    let big = folder.join("big.bin");
    large_file(&big)?;
    victim::full_speed();
    headroom_win::first_in_line();
    let lab = Lab {
        victim: Victim::start(&folder.join("zzfront.exe"), &big)?,
        folder,
        big,
        dice: Dice(seed),
        strain: Strain::start().ok_or_else(|| io::Error::other("no counters"))?,
        sensors: Sensors::new(),
        all: headroom_win::processors(),
    };
    // Somebody touches the laptop in the middle of a scene: our window closes, so the scene fails and its programs end.
    std::thread::spawn(|| {
        loop {
            wait(500);
            if headroom_win::idle_seconds() < 2 {
                let _ = Command::new("taskkill")
                    .args(["/F", "/IM", "zzfront.exe"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(NO_WINDOW)
                    .status();
                wait(5_000);
            }
        }
    });
    Ok(lab)
}

/// Adds to a table, with the heading if it is new.
fn table(path: &Path, head: &str) -> io::Result<fs::File> {
    let new = !path.exists();
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if new {
        writeln!(file, "{head}")?;
    }
    Ok(file)
}

fn run(hours: f64, out: &Path, seed: u64) -> io::Result<()> {
    let mut lab = prepare(seed)?;
    let mut rows = table(out, HEAD)?;
    let mut short = table(
        &out.with_file_name("lab-memory.csv"),
        "scene,held_mb,free_before,free,fetched,lever,free_after_mb,open_large_s,frame95,small_task",
    )?;
    let begun = Instant::now();
    // Only time in which it measured counts.
    let mut waited = Duration::ZERO;
    let mut number = seed * 10_000;
    while (begun.elapsed() - waited).as_secs_f64() < hours * 3600.0 {
        number += 1;
        waited += lab.safe();
        lab.front_again()?;
        let done = if number.is_multiple_of(10) {
            shortage(&mut lab, number, &mut short)
        } else {
            scene(&mut lab, number, &mut rows)
        };
        if let Err(error) = done {
            println!("scene {number}: {error}");
        }
        wait(700);
    }
    let _ = lab.victim.child.kill();
    println!("done, {} scenes", number - seed * 10_000);
    Ok(())
}

/// A test that ended Headroom and its helper by force and deleted the record leaves apps at the lowest speed.
fn left(back: bool) {
    const USUAL: Speed = Speed {
        priority: 0x20,
        throttle: (0, 0),
        drive: 2,
        memory: 5,
    };
    let mut names = std::collections::BTreeMap::<String, (u32, u32)>::new();
    for one in headroom_win::everything().unwrap_or_default() {
        let Ok(Some(now)) = Windows.speed(one.pid, one.started) else {
            continue;
        };
        let count = names.entry(one.app).or_default();
        // Browsers lower the priority of their own hidden tabs, but never their turn at the drive.
        if now.priority == Speed::CALM.priority && now.drive <= 1 && now.memory <= 1 {
            count.0 += 1;
            if back && !matches!(Windows.set_speed(one.pid, one.started, USUAL), Ok(Some(()))) {
                println!("could not put {} back", one.pid);
            }
        }
        count.1 += 1;
    }
    for (app, (marked, all)) in names.iter().filter(|(_, (n, _))| *n > 0) {
        println!("{app}: {marked} of {all} parts");
    }
}

fn main() {
    let words: Vec<String> = std::env::args().collect();
    let word = |i: usize| words.get(i).map(String::as_str).unwrap_or_default();
    if words.len() == 1 && people::is_app() {
        return;
    }
    match word(1) {
        "nothing" => {}
        // Everything that still carries Headroom's mark although no Headroom runs. "left back" puts it back.
        "left" => left(word(2) == "back"),
        "task" => {
            std::hint::black_box(headroom_win::small_task());
        }
        "hog" => load::run(word(2), Path::new(word(3))),
        "victim" => victim::run(Path::new(word(2))),
        "people" | "mornings" => {
            let minutes = word(2).parse().unwrap_or(5.0);
            let seed = word(4).parse().unwrap_or(1);
            let beside = std::env::current_exe().map(|p| p.with_file_name("headroom.exe"));
            let headroom = match word(5) {
                "" => beside.unwrap_or_default(),
                path => path.into(),
            };
            if let Err(error) = people::run(
                minutes,
                Path::new(word(3)),
                seed,
                &headroom,
                word(1) == "mornings",
            ) {
                println!("{error}");
            }
        }
        "behindwindow" => behind::window(Path::new(word(2)), word(3).parse().unwrap_or(300)),
        // "behind rounds seconds what file"
        "behind" => {
            let (rounds, seconds) = (
                word(2).parse().unwrap_or(3),
                word(3).parse().unwrap_or(12.0),
            );
            if let Err(error) = behind::run(rounds, seconds, word(4), word(5)) {
                println!("{error}");
            }
        }
        "gputest" => gpu::test(),
        "gpuhog" => gpu::hog(word(2).parse().unwrap_or(20), 0),
        "tune" => train::tune(Path::new(word(2))),
        "train" => {
            let files: Vec<&Path> = words.iter().skip(3).map(Path::new).collect();
            if let Err(error) = train::train(&files, Path::new(word(2))) {
                println!("{error}");
            }
        }
        "run" => {
            let hours = word(2).parse().unwrap_or(0.05);
            if let Err(error) = run(hours, Path::new(word(3)), word(4).parse().unwrap_or(1)) {
                println!("{error}");
            }
        }
        // At a low priority the test app in front would measure itself.
        "night" | "watch"
            if !headroom_win::everything().is_some_and(|all| {
                let me = std::process::id();
                let own = all.iter().find(|s| s.pid == me);
                own.and_then(|s| Windows.speed(s.pid, s.started).ok()?)
                    .is_some_and(|s| s.priority == 0x20)
            }) =>
        {
            println!("This runs at a low priority, so nothing was measured.");
        }
        "night" | "watch" => {
            let hours = word(2).parse().unwrap_or(0.05);
            let seed = word(4).parse().unwrap_or(1);
            let arms: Vec<_> = word(5).split('+').filter_map(helpers::Arm::parse).collect();
            let arms = if arms.is_empty() {
                vec![helpers::Arm::Nothing]
            } else {
                arms
            };
            let done = prepare(seed).and_then(|mut lab| {
                let path = Path::new(word(3));
                let file = table(path, night::HEAD)?;
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let beside = |end: &str| path.with_file_name(format!("{name}-{end}.csv"));
                let more = night::More {
                    deep: table(&beside("deep"), night::DEEP)?,
                    stories: table(&beside("stories"), night::STORIES)?,
                };
                let only_look = word(1) == "watch";
                let done = night::run(&mut lab, hours, file, Some(more), seed, &arms, only_look);
                let _ = lab.victim.child.kill();
                done
            });
            if let Err(error) = done {
                println!("{error}");
            }
        }
        _ => println!("headroom-lab run <hours> <file.csv> [seed]"),
    }
}
