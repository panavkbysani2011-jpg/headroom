//! Knows what the person needs right now, without knowing any app or any situation by name. It looks only at how apps
//! behave and at when the person did something: never at titles, texts, keys or files.
//! The rule: work that somebody waits for is never slowed down. In doubt it counts as waited for.

use crate::numbers::{Number, faded};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// One program as it was seen in one look. Times are in ten-millionths of a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub pid: u32,
    pub parent: u32,
    pub started: u64,
    /// The plain name.
    pub app: String,
    pub cpu_time: u64,
    /// Read and written since it started.
    pub bytes: u64,
    pub written: u64,
    pub memory: u64,
    /// What Windows has promised to it, whether that is in memory now, squeezed or on the drive.
    pub promised: u64,
    /// Files, windows and other things that it holds open.
    pub handles: u32,
}

/// Where an app came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// In Windows' own counting.
    pub started: u64,
    /// The app that started it. `None` if that one has ended.
    pub by: Option<String>,
    /// Soon after the desktop came up, so it was nobody's click.
    pub at_sign_in: bool,
}

/// Seconds after the desktop appeared in which apps start by themselves.
const RUSH: u64 = 180;

pub fn origin(seen: &[Seen], app: &str) -> Option<Origin> {
    let first = seen
        .iter()
        .filter(|p| p.app == app)
        .min_by_key(|p| p.started)?;
    // Numbers are given out again, so the parent has to be older.
    let by = seen
        .iter()
        .find(|p| p.pid == first.parent && p.pid != first.pid && p.started <= first.started);
    let desktop = { seen.iter().filter(|p| p.app == "explorer") }
        .map(|p| p.started)
        .min();
    Some(Origin {
        started: first.started,
        by: by.map(|p| p.app.clone()),
        at_sign_in: desktop.is_some_and(|d| {
            first.started >= d && first.started - d < RUSH * 10_000_000 && app != "explorer"
        }),
    })
}

/// Who opened it, in words.
pub fn origin_text(origin: &Origin) -> String {
    match origin.by.as_deref() {
        _ if origin.at_sign_in => "It started by itself when you signed in.".into(),
        Some("explorer") => "Opened from the desktop, Start, the taskbar or a folder.".into(),
        Some("svchost" | "services" | "taskhostw") => {
            "Windows started it, as a service or a planned task.".into()
        }
        Some("sihost" | "runtimebroker" | "dllhost") => {
            "Windows started it for another app.".into()
        }
        Some("wininit" | "winlogon" | "smss" | "csrss" | "system") => {
            "Windows started it while starting itself.".into()
        }
        Some(other) => format!("{} started it.", crate::diagnose::plain(other)),
        None => "What started it has ended since.".into(),
    }
}

/// Programs that only work inside others. Most often it is the browser that an app shows its pages with.
const INSIDE: [&str; 3] = [
    "msedgewebview2",
    "qtwebengineprocess",
    "cefsharp.browsersubprocess",
];

/// The app that a helper inside of it works for. None if nobody can say, or if it is no such helper.
pub(crate) fn host(by: &HashMap<u32, &Seen>, part: &Seen) -> Option<String> {
    if !INSIDE.contains(&part.app.as_str()) {
        return None;
    }
    // A helper starts helpers of its own, so the owner can stand some steps above.
    let mut one = part;
    for _ in 0..8 {
        let above = { by.get(&one.parent).copied() }
            .filter(|p| p.pid != one.pid && p.started <= one.started)?;
        if !INSIDE.contains(&above.app.as_str()) {
            // These start it for somebody else, and do not say for whom.
            return (!matches!(
                above.app.as_str(),
                "explorer" | "svchost" | "services" | "sihost" | "runtimebroker" | "dllhost"
            ))
            .then(|| above.app.clone());
        }
        one = above;
    }
    None
}

/// What the helpers inside of each app hold together, and how many there are: the owner, the helper, bytes, parts.
fn carried(seen: &[Seen]) -> BTreeMap<(String, String), (u64, usize)> {
    let by: HashMap<u32, &Seen> = seen.iter().map(|p| (p.pid, p)).collect();
    let mut all = BTreeMap::new();
    for part in seen.iter().filter(|p| INSIDE.contains(&p.app.as_str())) {
        if let Some(owner) = host(&by, part) {
            let sum = all.entry((owner, part.app.clone())).or_insert((0, 0));
            sum.0 += part.memory;
            sum.1 += 1;
        }
    }
    all
}

/// For the page of one app: what the parts inside of it hold as well, or whom it works for.
pub fn carried_text(seen: &[Seen], app: &str) -> Option<String> {
    let all = carried(seen);
    if INSIDE.contains(&app) {
        let mut hosts: Vec<(&str, u64)> = { all.iter() }
            .filter(|((_, helper), _)| helper == app)
            .map(|((owner, _), (held, _))| (owner.as_str(), *held))
            .collect();
        hosts.sort_by_key(|h| std::cmp::Reverse(h.1));
        let names: Vec<String> = { hosts.iter() }
            .map(|(owner, held)| {
                let name = crate::diagnose::plain(owner);
                format!("{name} ({})", crate::size_text(*held))
            })
            .collect();
        return (!names.is_empty()).then(|| {
            format!(
                "It works inside of other apps: {}. Close those, and it closes too.",
                names.join(", ")
            )
        });
    }
    let (held, parts) = { all.iter() }
        .filter(|((owner, _), _)| owner == app)
        .fold((0, 0), |sum, (_, one)| (sum.0 + one.0, sum.1 + one.1));
    let own: u64 = { seen.iter() }
        .filter(|p| p.app == app)
        .map(|p| p.memory)
        .sum();
    (parts > 0).then(|| {
        format!(
            "The browser inside of it holds {} more, which Windows lists under another name. Together it is {}.",
            crate::size_text(held),
            crate::size_text(held + own)
        )
    })
}

/// For the page of one app: what Headroom thinks it is needed for. `owners` are the apps it works for, `need` is how
/// likely it is opened again within ten minutes.
pub fn needed_text(owners: &[String], need: Option<f64>) -> Option<String> {
    let names: Vec<String> = owners.iter().map(|o| crate::diagnose::plain(o)).collect();
    if let [all @ .., last] = &names[..] {
        let all = if all.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", all.join(", "))
        };
        return Some(format!(
            "It works for {all}. While you use that, Headroom leaves it alone."
        ));
    }
    let percent = (need? * 100.0).round();
    Some(if need? < crate::next::HARDLY {
        format!(
            "You will hardly open it within ten minutes ({percent}% likely). When memory runs short, it gives some first."
        )
    } else {
        format!(
            "You may well open it again within ten minutes ({percent}% likely), so it keeps its memory."
        )
    })
}

/// What an app uses now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Use {
    /// In processors: 1.0 is one of them, all the time.
    pub processor: f64,
    /// Bytes a second.
    pub traffic: f64,
    pub memory: u64,
    /// Bytes a second that its memory grew in the last seconds. Below 0 if it gives back.
    pub grows: f64,
}

/// Work that began and will end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Job {
    began: f64,
    /// Processors, and bytes a second, on average.
    size: (f64, f64),
    looks: u32,
    /// Looks in a row in which it hardly worked.
    quiet: u32,
    /// Points for being asked for that are known at the start.
    start: f64,
    /// Neither it nor what started it ever had a window then.
    hidden: bool,
    /// How often the person went back to it for a moment.
    peeks: u32,
}

/// A job as the rest of the program sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub app: String,
    pub seconds: f64,
    /// The chance that the person waits for it.
    pub asked: f64,
}

/// Slowing down a job that somebody waits for counts as five times as bad as leaving a hog alone.
const WAITED_FOR: f64 = 1.0 / 6.0;
/// While the person feels stutter, help is worth more, so doubt alone does not protect a job any more.
const SURELY: f64 = 0.4;
/// An app that the person has just started gets this many seconds to open.
const OPENS: f64 = 20.0;
/// Two looks further apart than this say nothing about now.
const GAP: f64 = 20.0;
/// Work this soon after somebody touched the app, or the app that started it, was probably asked for.
const SOON: f64 = 10.0;
/// A visit shorter than this is only a look at how far it is.
const PEEK: f64 = 15.0;
/// An app that is opened this soon after its work ended was waited for.
const FETCHED: f64 = 60.0;
/// The chance for an app nobody knows, and how many cases that is worth.
const UNKNOWN: (f64, f64) = (0.3, 2.0);
/// Smaller work than this is not worth a thought: a quarter of one processor, or this many bytes a second.
const SMALL: (f64, f64) = (0.25, 5e6);
/// Starts everything the person opens, so being started by it says nothing about belonging together.
const SHELL: [&str; 4] = ["explorer", "svchost", "services", "sihost"];

/// A program without a window is needed for so long after somebody used the app that it works for.
const SERVES: f64 = 600.0;
/// Work that goes on like this by itself was left running on purpose: it began at most this long after the last touch,
/// and never paused for longer.
const PAUSES: f64 = 180.0;
/// After this long it counts as forgotten.
const LEFT_ALONE: f64 = 7200.0;

/// Start, processor time, bytes and memory of a program at the last look.
type Before = (u64, u64, u64, u64);
/// A number that fades, and when it was last changed.
type Count = (f64, u64);

#[derive(Debug, Default)]
pub struct Aware {
    /// The last look: when, and per program its start, processor time and bytes.
    last: Option<(f64, HashMap<u32, Before>)>,
    pub uses: BTreeMap<String, Use>,
    /// How fast the memory of each app grows, evened out.
    growth: BTreeMap<String, f64>,
    /// What an app usually uses when it has nothing special to do.
    slow: BTreeMap<String, (f64, f64)>,
    /// Apps that worked much in the last look, and since when.
    rising: BTreeMap<String, f64>,
    jobs: BTreeMap<String, Job>,
    /// When the person last did something while this app was in front.
    touched: HashMap<String, f64>,
    front: Option<(String, f64)>,
    /// Apps that were in front at some time, so they have a window.
    windows: HashSet<String>,
    /// Programs that talk to each other over a connection inside the laptop, by their numbers.
    pub links: Vec<(u32, u32)>,
    /// Programs without a window, and the apps with one that they work for.
    serves: BTreeMap<String, BTreeSet<String>>,
    /// Since when the programs behind an app work, and when they last did.
    at_work: BTreeMap<String, (f64, f64)>,
    /// Apps that open right now, or began to work just after a click. Too young to be judged as a job.
    opening: Vec<String>,
    /// Work that ended, until it is known whether somebody fetches the result.
    ended: Vec<(String, f64)>,
    /// How many jobs of an app were waited for, and how many there were. Both fade.
    lessons: BTreeMap<String, (Count, Count)>,
}

fn chance(points: f64) -> f64 {
    1.0 / (1.0 + (-points).exp())
}

impl Aware {
    /// Apps known from earlier days to have a window.
    pub fn know_windows(&mut self, apps: impl Iterator<Item = String>) {
        self.windows.extend(apps);
    }

    /// An app came to the front. `clock` is in seconds since 1970, for what is remembered.
    pub fn front(&mut self, app: &str, now: f64, clock: u64) {
        if let Some((last, since)) = self.front.replace((app.into(), now)) {
            if last == app {
                self.front = Some((last, since));
                return;
            }
            if now - since < PEEK
                && let Some(job) = self.jobs.get_mut(&last).filter(|j| j.began < since)
            {
                job.peeks += 1;
            }
        }
        // Going to an app is something the person did.
        self.touched.insert(app.into(), now);
        self.windows.insert(app.into());
        if let Some(at) = self.ended.iter().position(|(name, _)| name == app) {
            let (name, ended) = self.ended.remove(at);
            self.learn(&name, now - ended <= FETCHED, clock);
        }
    }

    fn learn(&mut self, app: &str, waited: bool, clock: u64) {
        let (yes, all) = self.lessons.entry(app.into()).or_default();
        *yes = (faded(*yes, clock) + f64::from(u8::from(waited)), clock);
        *all = (faded(*all, clock) + 1.0, clock);
    }

    /// `idle` is seconds since the person last did anything. `early`: right after signing in, when apps start by
    /// themselves.
    pub fn look(&mut self, now: f64, clock: u64, seen: &[Seen], idle: f64, early: bool) {
        if let Some((front, since)) = &self.front {
            let input = now - idle;
            if input >= *since {
                self.touched.insert(front.clone(), input);
            }
        }
        let late: Vec<String> = {
            let over = |(_, ended): &(String, f64)| now - ended > FETCHED;
            let late = self.ended.iter().filter(|e| over(e));
            late.map(|(app, _)| app.clone()).collect()
        };
        self.ended.retain(|(_, ended)| now - ended <= FETCHED);
        for app in late {
            self.learn(&app, false, clock);
        }
        let by_pid: HashMap<u32, &Seen> = seen.iter().map(|s| (s.pid, s)).collect();
        self.tie(seen);
        let new = seen
            .iter()
            .map(|s| (s.pid, (s.started, s.cpu_time, s.bytes, s.memory)))
            .collect();
        let old = self.last.replace((now, new));
        self.uses.clear();
        let Some((then, old)) = old.filter(|(then, _)| now - then <= GAP && now > *then) else {
            // Nothing is known about the time in between.
            self.rising.clear();
            self.jobs.clear();
            self.growth.clear();
            return;
        };
        let seconds = now - then;
        for s in seen {
            let one = self.uses.entry(s.app.clone()).or_default();
            // A program that is new did all of its work since the last look.
            let (cpu, bytes, memory) = match old.get(&s.pid) {
                Some((started, cpu, bytes, memory)) if *started == s.started => {
                    (*cpu, *bytes, *memory)
                }
                _ => (0, 0, 0),
            };
            one.processor += s.cpu_time.saturating_sub(cpu) as f64 / 1e7 / seconds;
            one.traffic += s.bytes.saturating_sub(bytes) as f64 / seconds;
            one.memory += s.memory;
            one.grows += (s.memory as f64 - memory as f64) / seconds;
        }
        // One jump says little, so the last three seconds count.
        let part = (seconds / 3.0).min(1.0);
        self.growth.retain(|app, _| self.uses.contains_key(app));
        for (app, one) in &mut self.uses {
            let old = self.growth.entry(app.clone()).or_insert(one.grows);
            *old += part * (one.grows - *old);
            one.grows = *old;
        }
        self.see_work(now);
        self.opening = self.just_asked((now, then, clock), seen, &by_pid);
        self.follow_jobs((now, then, clock), idle, early, seen, &by_pid);
    }

    /// Slowing these down would make Headroom the reason why an app opens slowly.
    fn just_asked(
        &self,
        (now, then, clock): (f64, f64, u64),
        seen: &[Seen],
        by_pid: &HashMap<u32, &Seen>,
    ) -> Vec<String> {
        let mut first: BTreeMap<&str, &Seen> = BTreeMap::new();
        for s in seen {
            let old = first.entry(&s.app).or_insert(s);
            if s.started < old.started {
                *old = s;
            }
        }
        let works = |app: &str| self.uses.get(app).is_some_and(|u| u.processor > SMALL.0);
        let asked = |app: &str, s: &Seen| {
            // Windows counts in ten-millionths of a second since 1601.
            let age = clock as f64 + 11_644_473_600.0 - s.started as f64 / 1e7;
            let above = parents(s, by_pid);
            let since = if age < OPENS {
                now - age
            } else {
                *self.rising.get(app).unwrap_or(&then)
            };
            let family = std::iter::once(app).chain(above.iter().copied());
            let clicked = { family.filter_map(|name| self.touched.get(name)) }
                .any(|at| *at <= now && since - at <= SOON);
            let by_shell = above.first().is_some_and(|by| SHELL.contains(by));
            clicked || (age < OPENS && by_shell)
        };
        { first.into_iter() }
            .filter(|(app, s)| works(app) && !self.jobs.contains_key(*app) && asked(app, s))
            .map(|(app, _)| app.to_owned())
            .collect()
    }

    /// Nothing on the laptop works, so there is nothing to look at.
    pub fn rest(&mut self, now: f64) {
        self.last = None;
        self.opening.clear();
        self.uses.clear();
        self.rising.clear();
        let ended = std::mem::take(&mut self.jobs);
        self.ended.extend(ended.into_keys().map(|app| (app, now)));
    }

    fn follow_jobs(
        &mut self,
        (now, then, clock): (f64, f64, u64),
        idle: f64,
        early: bool,
        seen: &[Seen],
        by_pid: &HashMap<u32, &Seen>,
    ) {
        let uses = std::mem::take(&mut self.uses);
        for (app, one) in &uses {
            let fast = (one.processor, one.traffic);
            if let Some(job) = self.jobs.get_mut(app) {
                let weak = fast.0 < (job.size.0 / 4.0).max(SMALL.0 / 3.0)
                    && fast.1 < (job.size.1 / 4.0).max(SMALL.1 / 3.0);
                job.quiet = if weak { job.quiet + 1 } else { 0 };
                if !weak {
                    job.looks += 1;
                    let part = 1.0 / f64::from(job.looks.min(30));
                    job.size.0 += part * (fast.0 - job.size.0);
                    job.size.1 += part * (fast.1 - job.size.1);
                }
                continue;
            }
            let slow = self.slow.entry(app.clone()).or_default();
            let much = fast.0 > SMALL.0.max(4.0 * slow.0) || fast.1 > SMALL.1.max(4.0 * slow.1);
            if !much {
                self.rising.remove(app);
                // About ten minutes until it has got used to something.
                let part = ((now - then) / 600.0).min(1.0);
                slow.0 += part * (fast.0 - slow.0);
                slow.1 += part * (fast.1 - slow.1);
                continue;
            }
            // It began somewhere between the two looks before.
            let began = *self.rising.entry(app.clone()).or_insert(then);
            if now - began >= 5.0 {
                self.rising.remove(app);
                let (start, hidden) = self.points(app, (now, began), idle, early, seen, by_pid);
                let job = Job {
                    began,
                    size: fast,
                    looks: 1,
                    quiet: 0,
                    start,
                    hidden,
                    peeks: 0,
                };
                self.jobs.insert(app.clone(), job);
            }
        }
        let over: Vec<String> = self
            .jobs
            .iter()
            .filter(|(app, job)| job.quiet >= 2 || !uses.contains_key(*app))
            .map(|(app, _)| app.clone())
            .collect();
        for app in over {
            self.jobs.remove(&app);
            let there = self.front.as_ref().is_some_and(|(front, _)| *front == app);
            if there {
                // The person sits in front of it already.
                self.learn(&app, true, clock);
            } else {
                self.ended.push((app, now));
            }
        }
        self.slow.retain(|app, _| uses.contains_key(app));
        self.uses = uses;
    }

    /// Everything that says at the start of a job whether somebody asked for it.
    fn points(
        &self,
        app: &str,
        (now, began): (f64, f64),
        idle: f64,
        early: bool,
        seen: &[Seen],
        by_pid: &HashMap<u32, &Seen>,
    ) -> (f64, bool) {
        let above = seen
            .iter()
            .filter(|s| s.app == app)
            .max_by_key(|s| s.cpu_time)
            .map_or_else(Vec::new, |s| parents(s, by_pid));
        let family = || std::iter::once(app).chain(above.iter().copied());
        let touched = family()
            .filter_map(|name| self.touched.get(name))
            .any(|at| *at <= now && began - at <= SOON);
        let mut points = 0.0;
        if touched {
            points += 2.5;
        }
        if now - idle < began - 60.0 {
            points -= 2.5;
        }
        if early {
            points -= 1.5;
        }
        let window = |name: &&str| !SHELL.contains(name) && self.windows.contains(*name);
        (points, family().filter(window).count() == 0)
    }

    fn asked(&self, app: &str, job: &Job, now: f64, clock: u64, idle: f64) -> f64 {
        let (yes, all) = self.lessons.get(app).copied().unwrap_or_default();
        let before = (faded(yes, clock) + UNKNOWN.0 * UNKNOWN.1) / (faded(all, clock) + UNKNOWN.1);
        let before = before.clamp(0.02, 0.98);
        let mut points = job.start + (before / (1.0 - before)).ln();
        if job.hidden && !self.windows.contains(app) {
            points -= 1.5;
        }
        if job.peeks >= 2 {
            points += 2.0;
        }
        let front = self.front.as_ref().is_some_and(|(front, _)| front == app);
        if front && (10.0..180.0).contains(&idle) {
            points += 1.5;
        }
        if now - job.began > 1800.0 && job.peeks == 0 && !front {
            points -= 1.0;
        }
        chance(points)
    }

    /// All work that is going on, the most wanted first.
    pub fn work(&self, now: f64, clock: u64, idle: f64) -> Vec<Work> {
        let mut all: Vec<Work> = self
            .jobs
            .iter()
            .map(|(app, job)| Work {
                app: app.clone(),
                seconds: now - job.began,
                asked: self.asked(app, job, now, clock, idle),
            })
            .collect();
        all.sort_by(|a, b| b.asked.total_cmp(&a.asked));
        all
    }

    /// Apps that must keep their speed: somebody waits for their work, or they work for the app in front.
    /// `felt`: the person feels stutter right now.
    pub fn wanted(&self, now: f64, clock: u64, idle: f64, felt: bool) -> Vec<String> {
        let least = if felt { SURELY } else { WAITED_FOR };
        let work = self.work(now, clock, idle).into_iter();
        let mut all: Vec<String> = work.filter(|w| w.asked >= least).map(|w| w.app).collect();
        all.extend(self.opening.iter().cloned());
        all.extend(self.kept(now));
        all.sort();
        all.dedup();
        all
    }

    /// Finds out who works for whom. A program without a window works for the app that started it and for the app that
    /// talks to it, and so does everything behind it. No name has to be known for that.
    pub fn tie(&mut self, seen: &[Seen]) {
        let by_pid: HashMap<u32, &Seen> = seen.iter().map(|s| (s.pid, s)).collect();
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for s in seen {
            if by_pid
                .get(&s.parent)
                .is_some_and(|p| p.started <= s.started)
            {
                next.entry(s.parent).or_default().push(s.pid);
            }
        }
        for (a, b) in &self.links {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        let stands = |app: &str| SHELL.contains(&app) || self.windows.contains(app);
        let mut serves: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let owners = |s: &&Seen| !SHELL.contains(&s.app.as_str()) && self.windows.contains(&s.app);
        for owner in seen.iter().filter(owners) {
            let mut ways = vec![owner.pid];
            let mut known = HashSet::from([owner.pid]);
            while let Some(pid) = ways.pop() {
                for to in next.get(&pid).into_iter().flatten() {
                    // An app with a window of its own stands for itself.
                    let Some(part) = by_pid.get(to).filter(|p| !stands(&p.app)) else {
                        continue;
                    };
                    if known.insert(*to) {
                        ways.push(*to);
                        let of = serves.entry(part.app.clone()).or_default();
                        of.insert(owner.app.clone());
                    }
                }
            }
        }
        self.serves = serves;
    }

    /// The apps with a window that this one works for.
    pub fn works_for(&self, app: &str) -> impl Iterator<Item = &String> {
        self.serves.get(app).into_iter().flatten()
    }

    /// Every program without a window, with the apps that it works for.
    pub fn all_ties(&self) -> BTreeMap<String, Vec<String>> {
        let list = |of: &BTreeSet<String>| of.iter().cloned().collect();
        self.serves
            .iter()
            .map(|(app, of)| (app.clone(), list(of)))
            .collect()
    }

    fn see_work(&mut self, now: f64) {
        let busy = { self.serves.iter() }
            // The browser inside an app draws and ticks all the time.
            .filter(|(app, _)| !INSIDE.contains(&app.as_str()))
            .filter(|(app, _)| {
                { self.uses.get(*app) }.is_some_and(|u| u.processor > SMALL.0 / 3.0)
            });
        for owner in busy.flat_map(|(_, owners)| owners) {
            let (since, last) = self.at_work.entry(owner.clone()).or_insert((now, now));
            if now - *last > PAUSES {
                *since = now;
            }
            *last = now;
        }
        self.at_work.retain(|_, (_, last)| now - *last <= PAUSES);
    }

    /// The person left this app, and the programs behind it have worked on since then.
    fn works_on(&self, app: &str, now: f64) -> bool {
        let left = self.touched.get(app).copied();
        left.zip(self.at_work.get(app))
            .is_some_and(|(left, (since, last))| {
                since - left <= PAUSES && now - last <= PAUSES && now - left <= LEFT_ALONE
            })
    }

    /// Programs without a window whose app is used, and apps that were left working.
    fn kept(&self, now: f64) -> impl Iterator<Item = String> {
        let used = move |app: &String| {
            self.touched.get(app).is_some_and(|at| now - at <= SERVES) || self.works_on(app, now)
        };
        let behind = self
            .serves
            .iter()
            .filter(move |(_, owners)| owners.iter().any(used));
        let left = self
            .at_work
            .keys()
            .filter(move |app| self.works_on(app, now));
        behind.map(|(app, _)| app).chain(left).cloned()
    }

    /// What it learned about which work is waited for.
    pub fn numbers(&self) -> Vec<Number> {
        let number = |kind: &str, app: &String, (value, at): (f64, u64)| Number {
            kind: kind.into(),
            a: app.clone(),
            b: String::new(),
            value,
            at,
        };
        self.lessons
            .iter()
            .flat_map(|(app, (yes, all))| {
                [number("job-yes", app, *yes), number("job-all", app, *all)]
            })
            .collect()
    }

    pub fn read_numbers(&mut self, all: &[Number]) {
        for n in all {
            let lesson = self.lessons.entry(n.a.clone()).or_default();
            match n.kind.as_str() {
                "job-yes" => lesson.0 = (n.value, n.at),
                "job-all" => lesson.1 = (n.value, n.at),
                _ => {}
            }
        }
    }

    pub fn forget(&mut self) {
        self.lessons.clear();
    }
}

/// The apps that started this program, the nearest first. A parent is always older; a younger one only has the number
/// of a program that ended.
fn parents<'a>(of: &Seen, by_pid: &HashMap<u32, &'a Seen>) -> Vec<&'a str> {
    let mut above = Vec::new();
    let (mut parent, mut started) = (of.parent, of.started);
    for _ in 0..8 {
        let Some(next) = by_pid.get(&parent).filter(|p| p.started <= started) else {
            break;
        };
        if next.app != of.app {
            above.push(next.app.as_str());
        }
        (parent, started) = (next.parent, next.started);
    }
    above
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_inside_of_an_app_counts_for_that_app() {
        let one = |pid, parent, started, app: &str, megabytes: u64| Seen {
            pid,
            parent,
            started,
            app: app.into(),
            memory: megabytes << 20,
            ..Seen::default()
        };
        let web = "msedgewebview2";
        let all = [
            one(10, 4, 1, "explorer", 90),
            one(20, 10, 5, "chat", 60),
            one(21, 20, 6, web, 100),
            one(22, 21, 7, web, 400),
            one(23, 21, 7, web, 100),
            one(30, 10, 5, "mail", 70),
            one(31, 30, 6, web, 200),
            // Nobody knows for whom the desktop started this one.
            one(41, 10, 6, web, 50),
            // The number of its parent was given out again.
            one(51, 52, 6, web, 50),
            one(52, 10, 9, "notes", 20),
        ];
        let sums = carried(&all);
        assert_eq!(sums[&("chat".to_string(), web.to_string())], (600 << 20, 3));
        assert_eq!(sums.len(), 2);
        let chat = carried_text(&all, "chat").expect("a browser inside");
        assert!(chat.contains(&crate::size_text(600 << 20)), "{chat}");
        assert!(chat.contains(&crate::size_text(660 << 20)), "{chat}");
        assert_eq!(carried_text(&all, "notes"), None);
        let web = carried_text(&all, web).expect("two apps");
        let (first, second) = (web.find("Chat"), web.find("Mail"));
        assert!(first.is_some() && first < second, "{web}");
    }

    #[test]
    fn an_app_says_where_it_came_from() {
        let one = |pid, parent, started: u64, app: &str| Seen {
            pid,
            parent,
            started: started * 10_000_000,
            app: app.into(),
            ..Seen::default()
        };
        let all = [
            one(4, 0, 1, "system"),
            one(10, 4, 100, "explorer"),
            one(20, 10, 130, "sync"),
            one(31, 30, 9001, "editor"),
            one(30, 10, 9000, "editor"),
            one(32, 30, 9002, "helper"),
            // Its parent's number now belongs to something younger.
            one(40, 50, 9100, "game"),
            one(50, 10, 9200, "mail"),
        ];
        let text = |app: &str| origin_text(&origin(&all, app).expect("runs"));
        assert!(text("sync").contains("signed in"));
        assert_eq!(
            origin(&all, "editor").expect("runs").started,
            9000 * 10_000_000
        );
        assert!(text("editor").contains("Start"), "{}", text("editor"));
        assert_eq!(text("helper"), "Editor started it.");
        assert!(text("game").contains("has ended"));
        assert!(text("explorer").contains("starting itself"));
        assert_eq!(origin(&all, "nothing"), None);
    }

    #[test]
    fn the_page_says_why_an_app_is_left_alone() {
        let text = |owners: &[&str], need| {
            let owners: Vec<String> = owners.iter().map(|o| o.to_string()).collect();
            needed_text(&owners, need).unwrap_or_default()
        };
        assert!(text(&["editor"], Some(0.0)).starts_with("It works for Editor."));
        assert!(text(&["chat", "editor", "mail"], None).contains("Chat, Editor and Mail"));
        assert!(text(&[], Some(0.04)).contains("4%") && text(&[], Some(0.7)).contains("keeps"));
        assert_eq!(text(&[], None), "");
    }

    /// A made up laptop: apps with how many processors they use.
    struct World {
        aware: Aware,
        now: f64,
        programs: Vec<(Seen, f64)>,
        /// When the person last did something.
        input: f64,
    }

    impl World {
        fn new() -> Self {
            let mut world = World {
                aware: Aware::default(),
                now: 1000.0,
                programs: Vec::new(),
                input: 1000.0,
            };
            for (pid, parent, app) in [
                (1, 0, "explorer"),
                (2, 1, "editor"),
                (3, 1, "browser"),
                (4, 0, "indexer"),
            ] {
                world.start(pid, parent, app);
            }
            world.aware.front("editor", world.now, 0);
            world.pass(40.0, true);
            world
        }

        fn start(&mut self, pid: u32, parent: u32, app: &str) {
            let seen = Seen {
                pid,
                parent,
                started: ((self.now + 11_644_473_600.0) * 1e7) as u64,
                app: app.into(),
                cpu_time: 0,
                bytes: 0,
                written: 0,
                memory: 0,
                promised: 0,
                handles: 0,
            };
            self.programs.push((seen, 0.0));
        }

        fn load(&mut self, pid: u32, processors: f64) {
            for (_, load) in self.programs.iter_mut().filter(|(s, _)| s.pid == pid) {
                *load = processors;
            }
        }

        fn pass(&mut self, seconds: f64, typing: bool) {
            for _ in 0..(seconds / 4.0) as u32 {
                self.now += 4.0;
                if typing {
                    self.input = self.now;
                }
                for (seen, load) in &mut self.programs {
                    seen.cpu_time += (*load * 4e7) as u64;
                }
                let seen: Vec<Seen> = self.programs.iter().map(|(s, _)| s.clone()).collect();
                self.aware.look(
                    self.now,
                    self.now as u64,
                    &seen,
                    self.now - self.input,
                    false,
                );
            }
        }

        fn front(&mut self, app: &str) {
            self.input = self.now;
            self.aware.front(app, self.now, self.now as u64);
        }

        fn wanted(&self) -> Vec<String> {
            self.aware
                .wanted(self.now, self.now as u64, self.now - self.input, false)
        }
    }

    #[test]
    fn an_app_that_is_just_opening_is_never_held_back_but_a_hidden_helper_is() {
        let mut world = World::new();
        // Started from the desktop, and busy before it has a window.
        world.start(20, 1, "game");
        // Started by something in the background at the same time.
        world.start(21, 4, "copier");
        world.load(20, 3.0);
        world.load(21, 3.0);
        world.pass(4.0, true);
        assert_eq!(world.wanted(), ["game"]);
        world.pass(40.0, true);
        assert!(!world.wanted().contains(&"copier".to_string()));
        // An app that is open already begins to work right after a click.
        world.front("browser");
        world.load(3, 2.0);
        world.pass(4.0, true);
        assert!(world.wanted().contains(&"browser".to_string()));
    }

    #[test]
    fn work_that_began_with_a_click_is_waited_for_even_behind_other_windows() {
        let mut world = World::new();
        world.load(2, 3.0);
        world.pass(12.0, false);
        world.front("browser");
        world.pass(600.0, true);
        assert_eq!(world.wanted(), ["editor"]);
        world.load(2, 0.0);
        world.pass(12.0, true);
        assert!(world.wanted().is_empty(), "it has ended");
    }

    #[test]
    fn work_that_nobody_asked_for_may_step_back() {
        let mut world = World::new();
        world.pass(200.0, false);
        world.load(4, 2.0);
        world.pass(20.0, false);
        let work = world.aware.work(world.now, 0, 220.0);
        assert_eq!(work.len(), 1);
        assert!(work[0].asked < 0.05, "{}", work[0].asked);
        assert!(world.wanted().is_empty());
    }

    #[test]
    fn in_doubt_an_app_with_a_window_is_left_alone() {
        let mut world = World::new();
        world.front("browser");
        world.pass(40.0, true);
        world.front("editor");
        world.pass(40.0, true);
        world.load(3, 2.0);
        world.pass(12.0, true);
        assert_eq!(world.wanted(), ["browser"]);
        let now = (world.now, world.now as u64);
        let felt = world.aware.wanted(now.0, now.1, 0.0, true);
        assert!(
            felt.is_empty(),
            "stutter that is felt weighs more than doubt"
        );
    }

    #[test]
    fn what_the_app_in_front_started_works_for_it() {
        let mut world = World::new();
        world.start(9, 2, "compiler");
        world.start(10, 9, "linker");
        world.pass(8.0, true);
        assert_eq!(world.wanted(), ["compiler", "linker"]);
        world.front("browser");
        world.pass(300.0, true);
        assert_eq!(world.wanted(), ["compiler", "linker"], "a moment ago");
        world.pass(400.0, true);
        assert!(world.wanted().is_empty(), "nobody uses the editor any more");
    }

    #[test]
    fn a_program_that_an_app_talks_to_works_for_it_whoever_started_it() {
        let mut world = World::new();
        world.start(9, 1, "zz brain");
        world.start(10, 9, "zz hands");
        world.start(11, 1, "zz other");
        world.pass(8.0, true);
        assert!(world.wanted().is_empty(), "the desktop started them");
        world.aware.links = vec![(9, 2), (4, 1)];
        world.pass(8.0, true);
        assert_eq!(world.wanted(), ["zz brain", "zz hands"]);
        assert_eq!(
            world.aware.works_for("zz hands").collect::<Vec<_>>(),
            ["editor"]
        );
        // An app with a window stands for itself, even if the editor started it.
        world.start(12, 2, "browser");
        world.front("browser");
        world.pass(8.0, true);
        assert_eq!(world.aware.works_for("browser").count(), 0);
    }

    #[test]
    fn an_app_that_was_left_working_keeps_its_speed_until_it_is_done() {
        let mut world = World::new();
        world.start(9, 2, "agent");
        world.load(9, 0.5);
        world.pass(40.0, true);
        world.front("browser");
        // It works in bursts, with a minute of waiting in between, for forty minutes.
        for _ in 0..20 {
            world.load(9, 0.0);
            world.pass(60.0, true);
            world.load(9, 0.5);
            world.pass(60.0, true);
            let wanted = world.wanted();
            assert!(wanted.contains(&"editor".into()) && wanted.contains(&"agent".into()));
        }
        world.load(9, 0.0);
        world.pass(200.0, true);
        assert!(!world.wanted().contains(&"editor".to_string()), "done");
        // Something that begins long after the person has left was not asked for.
        world.load(9, 0.1);
        world.pass(40.0, true);
        assert!(!world.wanted().contains(&"editor".to_string()));
    }

    #[test]
    fn looking_back_at_it_says_that_it_is_waited_for() {
        let mut world = World::new();
        world.pass(200.0, false);
        world.aware.front("mail", world.now, 0);
        world.start(7, 1, "mail");
        world.load(3, 2.0);
        world.pass(12.0, false);
        let before = world.aware.work(world.now, 0, 0.0)[0].asked;
        for _ in 0..2 {
            world.front("browser");
            world.pass(4.0, true);
            world.front("mail");
            world.pass(20.0, true);
        }
        let after = world.aware.work(world.now, 0, 0.0)[0].asked;
        assert!(
            before < WAITED_FOR && after > WAITED_FOR,
            "{before} {after}"
        );
    }

    #[test]
    fn it_learns_from_what_the_person_does_afterwards() {
        let mut world = World::new();
        for _ in 0..8 {
            world.pass(100.0, false);
            world.load(4, 2.0);
            world.pass(20.0, false);
            world.load(4, 0.0);
            world.pass(12.0, false);
            // Straight back to it, every time.
            world.front("indexer");
            world.pass(8.0, true);
            world.front("editor");
            world.pass(8.0, true);
        }
        world.pass(100.0, false);
        world.load(4, 2.0);
        world.pass(20.0, false);
        assert_eq!(world.wanted(), ["indexer"]);
        let mut again = Aware::default();
        again.read_numbers(&world.aware.numbers());
        assert_eq!(again.lessons, world.aware.lessons);
    }

    #[test]
    fn a_long_pause_between_looks_starts_from_nothing() {
        let mut world = World::new();
        world.load(4, 2.0);
        world.now += 3600.0;
        world.pass(4.0, true);
        assert!(world.aware.uses.is_empty());
        world.pass(4.0, true);
        assert!((world.aware.uses["indexer"].processor - 2.0).abs() < 0.01);
    }
}
