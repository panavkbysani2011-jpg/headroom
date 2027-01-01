//! `headroom-lab night <hours> <file.csv> [seed] [arms]`: writes down every second of the night, what the laptop shows
//! and what an app in front feels. In between it tells stories: loads that grow, burst, repeat, announce themselves or
//! stop just before the limit. With `arms` each story is told several times, with another kind of help each time, in an
//! order drawn by lot. It only ever touches programs that it started itself.

use crate::{Hog, Lab, NAMES, helpers::Arm, helpers::Helpers, load::Dice, wait};
use headroom_core::{busy, plain_name, smooth::Signs};
use headroom_win::{DepthReader, Snapshot, cpu_times};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// What the app in front feels in one second: late pictures, a thought, a read, own memory that it did not touch for
/// half a minute, and starting a small program. All in milliseconds.
pub const FELT: usize = 6;
pub const HEAD: &str = "at,story,kind,second,arm,act,dt,busy,queue,fetched,free,drive_busy,drive_queue,limit,answer,gap,heat,promised,room_mb,free_mb,programs,new,herald,top_cpu,top_traffic,top_grow_mb,top_size_mb,all_grow_mb,f_frame,f_late,f_think,f_read,f_touch,f_open,cost";

/// The readings below the surface, in a file of their own. `at` and `story` are the same as in the first file.
pub const DEEP: &str = "at,story,second,arm,took_ms,core_most,core_least,clock,graphics,disk_read,disk_write,cached_mb,drivers_mb,kernel_mb,page_file,graphics_mb,megahertz,limit,heat_limit,watts,work_apps,work_windows,work_drivers,read_ms,write_ms,waiting,empty_mb,changed_mb,ready_low_mb,ready_mb";
/// What each story was made of, so that it can be told again later.
pub const STORIES: &str = "at,story,kind,seconds,free_mb,order,what";

/// No story: only what happens anyway, such as a build.
const REAL_LIFE: &str = "as-it-is";

/// One thing that happens in a story.
#[derive(Clone, Debug)]
pub enum Event {
    Start(usize, String),
    End(usize),
}

#[derive(Clone, Debug)]
pub struct Story {
    pub kind: &'static str,
    pub seconds: u32,
    /// Second and what happens then.
    pub events: Vec<(u32, Event)>,
}

fn heavy(dice: &mut Dice, all: usize) -> String {
    match dice.below(5) {
        0 => format!("cpu:{}:100", all * dice.pick(&[1, 2, 3])),
        1 => format!("read:{}:{}:0", dice.pick(&[16, 32]), dice.pick(&[64, 512])),
        2 => format!("files:{}", dice.pick(&[2, 4])),
        3 => format!("cpu:{all}:100,read:16:256:0"),
        _ => format!("write:{},read:8:64:0", dice.pick(&[8, 20])),
    }
}

/// `room` is what is free now, in MiB.
pub fn story(dice: &mut Dice, all: usize, room: usize) -> Story {
    let mut events = Vec::new();
    let mut put = |at: u32, event: Event| events.push((at, event));
    let (kind, seconds) = match dice.below(20) {
        // Memory grows in a line. Some stop before it hurts.
        0..=4 => {
            let rate = dice.pick(&[15, 30, 60, 120, 250]);
            let stops = dice.below(3) == 0;
            let end = if stops {
                room * dice.pick(&[40, 60]) / 100
            } else {
                room + dice.pick(&[0, 200, 500, 900])
            };
            let end = end.clamp(200, 5_000);
            put(
                8,
                Event::Start(
                    0,
                    format!("leak:{rate}:{end}:{}", dice.pick(&[0, 0, 30, 100])),
                ),
            );
            let time = (end / rate) as u32;
            if dice.below(2) == 0 {
                // Something else needs the drive or the processor at the same time.
                let other = dice.pick(&["cpu:2:60", "read:2:16:5", "files:1"]);
                put(8 + time / 3, Event::Start(1, other.into()));
            }
            (
                if stops { "grow-stops" } else { "grow" },
                (time + 45).min(170),
            )
        }
        // More and more work for the processor.
        5..=7 => {
            let stops = dice.below(3) == 0;
            let every = dice.pick(&[3, 5, 8]);
            let steps = if stops { 2 } else { 4 };
            for i in 0..steps {
                let threads = if stops { 1 } else { (all / 2).max(1) + i };
                put(
                    6 + i as u32 * every,
                    Event::Start(i, format!("cpu:{threads}:{}", dice.pick(&[70, 100]))),
                );
            }
            (
                if stops { "climb-stops" } else { "climb" },
                6 + steps as u32 * every + 35,
            )
        }
        // The drive gets more and more to do.
        8..=10 => {
            let stops = dice.below(3) == 0;
            let every = dice.pick(&[3, 5, 8]);
            let steps = if stops { 2 } else { 4 };
            for i in 0..steps {
                let threads = if stops { 1 } else { 4 << i.min(3) };
                let size = dice.pick(&[16, 64, 256]);
                put(
                    6 + i as u32 * every,
                    Event::Start(
                        i,
                        format!("read:{threads}:{size}:{}", if stops { 20 } else { 0 }),
                    ),
                );
            }
            (
                if stops { "queue-stops" } else { "queue" },
                6 + steps as u32 * every + 35,
            )
        }
        // Out of nothing.
        11..=12 => {
            let at = 10 + dice.below(15) as u32;
            put(at, Event::Start(0, heavy(dice, all)));
            put(at + 25, Event::End(0));
            ("sudden", at + 40)
        }
        // The same again and again.
        13..=14 => {
            let (every, long) = (dice.pick(&[18, 25]), dice.pick(&[5, 8]));
            let what = heavy(dice, all);
            for i in 0..5 {
                put(8 + i * every, Event::Start(0, what.clone()));
                put(8 + i * every + long, Event::End(0));
            }
            ("beat", 8 + 5 * every)
        }
        // A small program always comes some seconds before a heavy one.
        15..=16 => {
            let at = 8 + dice.below(12) as u32;
            put(at, Event::Start(3, "herald".into()));
            let after = at + 5 + dice.below(6) as u32;
            put(after, Event::Start(0, heavy(dice, all)));
            ("herald", after + 35)
        }
        // Real programs, one after the other.
        17..=18 => {
            for i in 0..dice.pick(&[1, 2, 3]) {
                put(6 + i as u32 * 7, Event::Start(i, "real".into()));
            }
            ("real", 65)
        }
        _ => ("quiet", 40),
    };
    events.sort_by_key(|(at, _)| *at);
    Story {
        kind,
        seconds,
        events,
    }
}

pub fn number(value: Option<f64>) -> String {
    value.map_or(String::new(), |v| format!("{v:.4}"))
}

/// What one second looked like, before it is written down.
#[derive(Clone, Debug, Default)]
pub struct Second {
    pub signs: Signs,
    pub heat: Option<f64>,
    /// Share of the memory that Windows can promise.
    pub promised: Option<f64>,
    pub room_mb: f64,
    pub promised_mb: f64,
    pub free_mb: f64,
    pub programs: usize,
    pub new: usize,
    pub herald: bool,
    pub top_cpu: f64,
    pub top_traffic: f64,
    pub top_grow_mb: f64,
    pub top_size_mb: f64,
    pub all_grow_mb: f64,
}

/// Memory, work, and bytes to and from the drive, of one program at one time.
type Look = HashMap<(u32, u64), (String, u64, u64, u64)>;

/// Reads everything once a second.
pub struct Eyes {
    before: Option<(Instant, Look)>,
    times: Option<headroom_core::CpuTimes>,
    snapshot: Snapshot,
    /// The last program each app that grows was seen with, for the helpers.
    pub grows: Vec<(String, f64, f64)>,
}

impl Eyes {
    pub fn new() -> Self {
        Eyes {
            before: None,
            times: None,
            snapshot: Snapshot::default(),
            grows: Vec::new(),
        }
    }

    pub fn look(&mut self, lab: &mut Lab) -> Second {
        let times = cpu_times();
        let share = self.times.zip(times).and_then(|(a, b)| busy(a, b));
        self.times = times;
        let signs = lab.strain.read(share);
        let snapshot = lab.sensors.read(false);
        let look: Look = headroom_win::everything()
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let name = plain_name(&p.app);
                ((p.pid, p.started), (name, p.memory, p.cpu_time, p.bytes))
            })
            .collect();
        let now = Instant::now();
        let mut second = Second {
            signs,
            heat: snapshot.heat,
            promised: snapshot.promised.map(|(a, b)| a as f64 / b.max(1) as f64),
            promised_mb: snapshot
                .promised
                .map_or(0.0, |(a, _)| a as f64 / 1_048_576.0),
            room_mb: snapshot
                .promised
                .map_or(0.0, |(a, b)| b.saturating_sub(a) as f64 / 1_048_576.0),
            free_mb: headroom_win::free_memory().unwrap_or(0) as f64 / 1_048_576.0,
            programs: look.len(),
            ..Second::default()
        };
        if let Some((then, old)) = &self.before {
            let time = (now - *then).as_secs_f64().max(0.05);
            let mut apps: HashMap<&str, (f64, f64, f64, f64)> = HashMap::new();
            for (key, (name, memory, work, bytes)) in &look {
                let was = old.get(key);
                if was.is_none() {
                    second.new += 1;
                    second.herald |= name == "zzherald";
                }
                // The test app and the lab are not what holds others up.
                if name == "zzfront" || name.starts_with("headroom") {
                    continue;
                }
                let (m, w, b) = was.map_or((0, *work, *bytes), |(_, m, w, b)| (*m, *w, *b));
                let one = apps.entry(name).or_default();
                one.0 += work.saturating_sub(w) as f64 / 1e7 / time / f64::from(lab.all);
                one.1 += bytes.saturating_sub(b) as f64 / time;
                one.2 += (*memory as f64 - m as f64) / 1_048_576.0 / time;
                one.3 += *memory as f64 / 1_048_576.0;
            }
            for (cpu, traffic, grow, size) in apps.values() {
                second.top_cpu = second.top_cpu.max(*cpu);
                second.top_traffic = second.top_traffic.max(*traffic);
                second.all_grow_mb += grow;
                if *grow > second.top_grow_mb {
                    (second.top_grow_mb, second.top_size_mb) = (*grow, *size);
                }
            }
            self.grows = apps
                .into_iter()
                .filter(|(_, a)| a.2 > 1.0)
                .map(|(name, a)| (name.to_string(), a.2, a.3))
                .collect();
        }
        self.before = Some((now, look));
        self.snapshot = snapshot;
        second
    }
}

fn start(lab: &mut Lab, slot: usize, spec: &str) -> io::Result<Hog> {
    if spec == "herald" {
        return lab.hog("zzherald", "cpu:1:5");
    }
    if spec == "real" {
        let (name, spec) = crate::REAL[lab.dice.below(crate::REAL.len())];
        return lab.hog(name, spec);
    }
    lab.hog(NAMES[slot], spec)
}

/// The rest of a story is skipped when somebody comes back or a build starts.
fn disturbed(lab: &Lab) -> bool {
    headroom_win::idle_seconds() < 5
        || lab.folder.join("pause").exists()
        || lab.folder.join("stop").exists()
}

fn since_1970() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// One line for `DEEP`. What Windows did not say stays empty.
fn deep_line(
    at: f64,
    story: u64,
    second: u32,
    arm: Arm,
    s: &Snapshot,
    reader: &DepthReader,
) -> String {
    let begun = Instant::now();
    let d = reader.read();
    let took = begun.elapsed().as_secs_f64() * 1e3;
    let mb = |bytes: u64| bytes as f64 / 1_048_576.0;
    let lists = d.lists;
    let ready = lists.map(|l| l.ready);
    let values = [
        Some(took),
        s.cores.iter().copied().reduce(f64::max),
        s.cores.iter().copied().reduce(f64::min),
        s.clock,
        s.graphics,
        s.disk_read,
        s.disk_write,
        s.cached.map(mb),
        s.drivers.map(mb),
        d.kernel.map(mb),
        d.page_file.map(|p| p.0),
        d.graphics_memory.map(mb),
        d.megahertz,
        d.limit,
        d.heat_limit,
        d.watts,
        d.work.map(|w| w[0]),
        d.work.map(|w| w[1]),
        d.work.map(|w| w[2]),
        d.drive.map(|v| v[0] * 1e3),
        d.drive.map(|v| v[1] * 1e3),
        d.drive.map(|v| v[2]),
        lists.map(|l| mb(l.empty)),
        lists.map(|l| mb(l.changed)),
        // The least important half is what Windows gives away first.
        ready.map(|r| mb(r[..4].iter().sum())),
        ready.map(|r| mb(r.iter().sum())),
    ];
    let values: Vec<String> = values.into_iter().map(short).collect();
    format!(
        "{at:.1},{story},{second},{},{}",
        arm.word(),
        values.join(",")
    )
}

/// Three digits after the point are enough, and none for round numbers.
fn short(value: Option<f64>) -> String {
    let text = value.map_or(String::new(), |v| format!("{v:.3}"));
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        text
    }
}

/// What a story was made of, in one field.
fn recipe(story: &Story) -> String {
    let events = story.events.iter().map(|(at, event)| match event {
        Event::Start(slot, spec) => format!("{at} start {slot} {spec}"),
        Event::End(slot) => format!("{at} end {slot}"),
    });
    events.collect::<Vec<_>>().join("; ").replace('"', "'")
}

/// The two files beside the first one.
pub struct More {
    pub deep: fs::File,
    pub stories: fs::File,
}

struct Book {
    file: fs::File,
    more: Option<(More, DepthReader)>,
    number: u64,
}

impl Book {
    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        at: f64,
        kind: &str,
        second: u32,
        arm: Arm,
        act: &str,
        dt: f64,
        s: &Second,
        felt: &[f64],
        cost: f64,
    ) -> io::Result<()> {
        let drive = s.signs.drive.unwrap_or((f64::NAN, f64::NAN));
        let felt: Vec<String> = (0..FELT)
            .map(|i| felt.get(i).map_or(String::new(), |v| format!("{v:.2}")))
            .collect();
        let line = format!(
            "{at:.1},{},{kind},{second},{},{act},{dt:.2},{},{},{},{},{:.3},{:.3},{},{},{},{},{},{:.0},{:.0},{},{},{},{:.4},{:.0},{:.1},{:.0},{:.1},{},{cost:.4}",
            self.number,
            arm.word(),
            number(s.signs.busy),
            number(s.signs.queue),
            number(s.signs.fetched),
            number(s.signs.free),
            drive.0,
            drive.1,
            number(s.signs.limit),
            number(s.signs.answer),
            number(s.signs.gap),
            number(s.heat),
            number(s.promised),
            s.room_mb,
            s.free_mb,
            s.programs,
            s.new,
            u8::from(s.herald),
            s.top_cpu,
            s.top_traffic,
            s.top_grow_mb,
            s.top_size_mb,
            s.all_grow_mb,
            felt.join(","),
        );
        if line.split(',').count() != HEAD.split(',').count() {
            return Err(io::Error::other(format!(
                "does not fit the heading: {line}"
            )));
        }
        writeln!(self.file, "{line}")
    }
}

/// Tells one story to its end. True if nothing disturbed it.
fn tell(
    lab: &mut Lab,
    eyes: &mut Eyes,
    story: &Story,
    arm: Arm,
    helpers: &mut Helpers,
    book: &mut Book,
) -> io::Result<bool> {
    // What the telling before pushed out would count against this one.
    lab.victim.ask("warm")?;
    let mut hogs: Vec<Option<Hog>> = (0..NAMES.len()).map(|_| None).collect();
    helpers.begin(arm);
    let mut last = Instant::now();
    let begun = Instant::now();
    let mut done = 0;
    loop {
        let second = begun.elapsed().as_secs() as u32;
        if second >= story.seconds {
            break;
        }
        while let Some((at, event)) = story.events.get(done)
            && *at <= second
        {
            match event {
                Event::Start(slot, spec) => hogs[*slot] = Some(start(lab, *slot, spec)?),
                Event::End(slot) => hogs[*slot] = None,
            }
            done += 1;
        }
        let tick = Instant::now();
        let felt = lab.victim.ask("pulse")?;
        if felt.len() < FELT {
            return Ok(false);
        }
        let seen = eyes.look(lab);
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();
        let act = helpers.see(
            &seen,
            &eyes.grows,
            &hogs.iter().flatten().collect::<Vec<_>>(),
        );
        // Work that the loads got done tells what the help costs them.
        let cost = seen.top_cpu + seen.top_traffic / 1e9;
        let at = since_1970();
        book.write(at, story.kind, second, arm, &act, dt, &seen, &felt, cost)?;
        if let Some((more, reader)) = &mut book.more {
            let line = deep_line(at, book.number, second, arm, &eyes.snapshot, reader);
            writeln!(more.deep, "{line}")?;
        }
        if story.kind != REAL_LIFE && disturbed(lab) {
            helpers.end();
            return Ok(false);
        }
        std::thread::sleep(Duration::from_secs(1).saturating_sub(tick.elapsed()));
    }
    helpers.end();
    drop(hogs);
    Ok(true)
}

pub fn run(
    lab: &mut Lab,
    hours: f64,
    file: fs::File,
    more: Option<More>,
    seed: u64,
    arms: &[Arm],
    quiet: bool,
) -> io::Result<()> {
    let mut book = Book {
        file,
        more: more.zip(DepthReader::new()),
        number: seed * 100_000,
    };
    let mut eyes = Eyes::new();
    let mut helpers = Helpers::new();
    let begun = Instant::now();
    let mut waited = Duration::ZERO;
    let mut told = 0;
    while (begun.elapsed() - waited).as_secs_f64() < hours * 3600.0 {
        if quiet {
            // Only looks. Real work, such as a build, is what it wants to see.
            if lab.folder.join("stop").exists() {
                break;
            }
            let empty = Story {
                kind: REAL_LIFE,
                seconds: 60,
                events: Vec::new(),
            };
            tell(
                lab,
                &mut eyes,
                &empty,
                Arm::Nothing,
                &mut helpers,
                &mut book,
            )?;
            continue;
        }
        waited += lab.safe();
        lab.front_again()?;
        book.number += 1;
        let room = headroom_win::free_memory().unwrap_or(0) >> 20;
        let story = story(&mut lab.dice, lab.all as usize, room as usize);
        let mut order = arms.to_vec();
        for i in (1..order.len()).rev() {
            order.swap(i, lab.dice.below(i + 1));
        }
        if let Some((more, _)) = &mut book.more {
            let words: Vec<_> = order.iter().map(|a| a.word()).collect();
            writeln!(
                more.stories,
                "{:.1},{},{},{},{room},{},\"{}\"",
                since_1970(),
                book.number,
                story.kind,
                story.seconds,
                words.join("+"),
                recipe(&story)
            )?;
        }
        for arm in order {
            // The same dice for each telling, so that the same real programs come.
            let dice = lab.dice.0;
            let good = tell(lab, &mut eyes, &story, arm, &mut helpers, &mut book);
            lab.dice.0 = dice;
            if !good.is_ok_and(|g| g) {
                println!("story {} was disturbed", book.number);
                wait(1_000);
                break;
            }
            told += 1;
            // Memory and heat settle before the next one.
            wait(6_000);
        }
        lab.dice.next();
        book.file.flush()?;
    }
    println!("done, {told} tellings");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deep_line_fits_its_heading() {
        let reader = DepthReader::new().expect("counters");
        let line = deep_line(1.0, 7, 3, Arm::Nothing, &Snapshot::default(), &reader);
        assert_eq!(line.split(',').count(), DEEP.split(',').count(), "{line}");
    }

    #[test]
    fn numbers_are_short_and_stay_right() {
        let texts = [Some(100.0), Some(0.25), Some(0.0), Some(1200.0), None].map(short);
        assert_eq!(texts, ["100", "0.25", "0", "1200", ""]);
    }

    #[test]
    fn a_story_can_be_read_again() {
        let story = Story {
            kind: "beat",
            seconds: 30,
            events: vec![
                (8, Event::Start(0, "cpu:8:100,read:16:256:0".into())),
                (13, Event::End(0)),
            ],
        };
        assert_eq!(
            recipe(&story),
            "8 start 0 cpu:8:100,read:16:256:0; 13 end 0"
        );
    }
}
