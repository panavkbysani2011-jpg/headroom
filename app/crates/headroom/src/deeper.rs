//! The page where everything can be opened, step by step, and the data used by each app. What Windows gives is put into
//! words by `headroom_core::explore`; here it is asked for on a thread of its own and shown.

use crate::{
    app::Controller,
    kit::{News, model},
    ui::{
        DayBar, DaysRow, Deeper, FactRow, LookKind, LookRow, Main, Page as Which, Shape, TopicWay,
    },
};
use headroom_core::{
    battery::Past,
    explore::{Around, Fact, From, GROUPS, Item, Line, Meanings, Row, Value, facts, item, items},
    small_size_text,
};
use headroom_win::{
    DataUsed,
    explore::{
        Closed, ask, ask_until, classes, folder, listening, local_text, log, meanings, modules,
        program_names, programs, rows_of, store_apps, wifi,
    },
};
use slint::{ComponentHandle, Model};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Numbers that change are read again this often, and never more than an eighth of the time is spent on it.
const AGAIN: Duration = Duration::from_secs(3);
/// How many numbers of the past a line keeps.
const PAST: usize = 60;
/// Fewer lines need no search.
const SEARCH_FROM: usize = 9;
const START: &str = "System details";
/// Short answers are asked for one after another, with a pause of three times what the last one took.
const PAUSE: u32 = 3;
/// Those that change are asked for again after this.
const NEWER: Duration = Duration::from_secs(20);

/// The short answers beside the lines, while somebody looks at them.
#[derive(Default)]
pub struct Answers {
    known: HashMap<&'static str, String>,
    /// Which group is being asked about, and how to stop it. Empty means all of them.
    asked: Option<(String, Arc<AtomicBool>)>,
}

/// What a thread has read.
#[derive(Debug)]
pub struct Told {
    pub stop: Arc<AtomicBool>,
    /// None if the rows are there already and only the end is new.
    pub rows: Option<Result<Vec<Row>, Closed>>,
    pub words: Option<Meanings>,
    pub programs: HashMap<u32, String>,
    /// Folders that only an administrator may open.
    pub refused: usize,
    pub done: bool,
}

/// One step down.
pub struct Level {
    item: &'static Item,
    with: Row,
    name: String,
    rows: Vec<Row>,
    words: Meanings,
    programs: HashMap<u32, String>,
    /// The line that was opened, with its name in the list.
    picked: Option<(String, Row)>,
    closed: Option<Closed>,
    refused: usize,
    done: bool,
    gone: bool,
    search: String,
    /// The fact that is opened.
    open: Option<String>,
    past: HashMap<String, Vec<f64>>,
}

enum Target {
    Nothing,
    Way(&'static Item, Row),
    Line(usize),
    Fact(String),
}

#[derive(Default)]
pub struct Page {
    levels: Vec<Level>,
    pub stop: Arc<AtomicBool>,
    /// What each line on the page opens.
    targets: Vec<Target>,
    /// The search on the first page.
    search: String,
    data: Option<DataUsed>,
    pub answers: Answers,
}

fn word<'a>(row: &'a Row, key: &str) -> Option<&'a Value> {
    row.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Only so much of a long name that the steps fit beside each other.
fn cut(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.into();
    }
    let short: String = name.chars().take(most.saturating_sub(3)).collect();
    format!("{}...", short.trim_end())
}

fn why_closed(why: Closed) -> String {
    match why {
        Closed::Admin => {
            "Windows shows this only to an administrator, and Headroom runs without those rights."
                .into()
        }
        Closed::Missing => "This laptop does not have it, or Windows does not tell.".into(),
        Closed::Failed(code) => format!("Windows did not answer. Its code is {:08x}.", code as u32),
    }
}

impl Level {
    fn new(item: &'static Item, with: Row, name: String) -> Self {
        Level {
            item,
            with,
            name,
            rows: Vec::new(),
            words: Meanings::default(),
            programs: HashMap::new(),
            picked: None,
            closed: None,
            refused: 0,
            done: false,
            gone: false,
            search: String::new(),
            open: None,
            past: HashMap::new(),
        }
    }

    fn is_folder(&self) -> bool {
        self.item.id == "folder"
    }

    /// The one thing whose facts are shown. A list with one line is no list.
    fn single(&self) -> Option<&Row> {
        match (&self.picked, &self.rows[..]) {
            (Some((_, row)), _) => Some(row),
            (None, [row]) if self.done && !self.is_folder() => Some(row),
            _ => None,
        }
    }

    fn with_around<T>(&self, act: impl FnOnce(&Around) -> T) -> T {
        act(&Around {
            program: &|pid| self.programs.get(&pid).cloned(),
            time: &local_text,
        })
    }

    fn lines(&self) -> Vec<(usize, Line)> {
        self.with_around(|around| self.item.lines(&self.rows, &self.words, around))
    }

    fn facts(&self) -> Vec<Fact> {
        let row = self.single();
        row.map(|r| self.with_around(|around| facts(r, &self.words, around)))
            .unwrap_or_default()
    }

    /// Takes what was read. A picked line looks for itself in the new list.
    fn take(&mut self, told: Told) {
        if let Some(words) = told.words {
            self.words = words;
        }
        if !told.programs.is_empty() {
            self.programs = told.programs;
        }
        (self.refused, self.done) = (told.refused, told.done);
        self.closed = None;
        let rows = match told.rows {
            Some(Ok(rows)) => rows,
            Some(Err(why)) => {
                self.closed = Some(why);
                return;
            }
            None => return,
        };
        if let Some((name, _)) = &self.picked {
            let new = self.with_around(|around| {
                let mut rows = rows.iter();
                rows.find(|r| self.item.line(r, &self.words, around).name == *name)
                    .cloned()
            });
            self.gone = new.is_none();
            if let (Some(new), Some((_, row))) = (new, &mut self.picked) {
                *row = new;
            }
        } else {
            self.rows = rows;
        }
        if self.item.is_live()
            && let Some(row) = self.single().cloned()
        {
            for (key, value) in row {
                if let Ok(number) = value.raw().parse::<f64>() {
                    let past = self.past.entry(key).or_default();
                    past.push(number);
                    if past.len() > PAST {
                        past.remove(0);
                    }
                }
            }
        }
    }
}

/// A line through the numbers, on a field of 100 by 100. Empty while there is nothing to see.
fn spark(past: &[f64]) -> String {
    let (low, high) = past
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), n| (l.min(*n), h.max(*n)));
    if past.len() < 3 || high <= low {
        return String::new();
    }
    let step = 100.0 / (past.len() - 1) as f64;
    let mut out = String::new();
    for (i, n) in past.iter().enumerate() {
        let (x, y) = (i as f64 * step, 95.0 - 90.0 * (n - low) / (high - low));
        out.push_str(&format!(
            "{} {x:.1} {y:.1} ",
            if i == 0 { 'M' } else { 'L' }
        ));
    }
    out
}

/// The picture of a topic. Most have that of their part of the laptop.
fn shape(id: &str, group: &str) -> Shape {
    match id {
        "memory-apps" | "processor-apps" | "graphics-apps" | "drive-apps" | "programs"
        | "store-apps" | "log-apps" | "features" => Shape::Apps,
        "page-file" | "page-now" | "drives" | "volumes" | "profiles" => Shape::Storage,
        "cache" | "cores" | "mainboard" | "onboard" | "core-drivers" => Shape::Processor,
        "graphics" | "graphics-memory" | "graphics-work" | "screen" | "screen-id"
        | "brightness" => Shape::Screen,
        "drive-health" | "walls" | "rules" | "protection" | "guards" | "guard" => Shape::Shield,
        "drive-now" | "battery-now" | "traffic-now" | "tcp-now" | "system-now" | "stability" => {
            Shape::Crashes
        }
        "watts" => Shape::Battery,
        "heat" => Shape::Bell,
        "score" | "battery-time" | "battery-cycles" | "history" | "clock" | "logs"
        | "log-system" | "updates" | "tasks" => Shape::History,
        "power-settings" => Shape::Settings,
        "bluetooth" | "bluetooth-now" => Shape::Bluetooth,
        "sound" => Shape::Sound,
        "heard" => Shape::Microphone,
        "printers" => Shape::Printer,
        "usb" | "usb-parts" => Shape::Usb,
        "variables" | "keyboard" | "product" => Shape::Letters,
        "services" | "objects" | "all-processes" | "classes" => Shape::More,
        "starts" => Shape::Play,
        "drivers" | "devices" => Shape::Tools,
        "people" | "groups" | "signed-in" | "finger" | "camera" | "listening" | "listening-udp"
        | "looked-up" => Shape::Watchdog,
        _ => match group {
            "memory" => Shape::Memory,
            "processor" => Shape::Processor,
            "storage" => Shape::Storage,
            "battery" => Shape::Battery,
            "network" => Shape::Network,
            "apps" => Shape::Apps,
            _ => Shape::Laptop,
        },
    }
}

fn blank(kind: LookKind) -> LookRow {
    LookRow {
        kind,
        ..LookRow::default()
    }
}

fn way(item: &Item, answer: Option<&String>) -> LookRow {
    LookRow {
        value: answer.map(|a| a.as_str().into()).unwrap_or_default(),
        name: item.title.into(),
        detail: item.detail.into(),
        shape: shape(item.id, item.group),
        ..blank(LookKind::Way)
    }
}

fn heading(name: &str) -> LookRow {
    LookRow {
        name: name.into(),
        ..blank(LookKind::Heading)
    }
}

/// The first page: everything that can be opened, by part of the laptop.
fn start(words: &str, known: &HashMap<&'static str, String>) -> (Vec<LookRow>, Vec<Target>) {
    let (mut rows, mut targets) = (Vec::new(), Vec::new());
    for (group, name) in GROUPS {
        let fits = |i: &&Item| i.group == group && i.fits(words);
        for (at, item) in items().iter().filter(fits).enumerate() {
            if at == 0 {
                rows.push(heading(name));
                targets.push(Target::Nothing);
            }
            rows.push(way(item, known.get(item.id)));
            targets.push(Target::Way(item, Row::new()));
        }
    }
    (rows, targets)
}

/// The page of one thing: what is behind it, then every fact.
fn one(level: &Level, row: &Row) -> (Vec<LookRow>, Vec<Target>) {
    let (mut rows, mut targets) = (Vec::new(), Vec::new());
    let mut put = |row, target| {
        rows.push(row);
        targets.push(target);
    };
    let deeper = level.item.deeper(row);
    if !deeper.is_empty() {
        put(heading("Go deeper"), Target::Nothing);
        for (item, with) in deeper {
            put(way(item, None), Target::Way(item, with));
        }
    }
    let list = level.facts();
    let known = list.iter().any(|f| f.place.is_some());
    let mut rest = false;
    for (i, fact) in list.into_iter().enumerate() {
        if i == 0 && fact.place.is_some() {
            put(heading("What it is"), Target::Nothing);
        }
        if fact.place.is_none() && !rest {
            rest = true;
            let name = if known {
                "Everything else Windows says"
            } else {
                "What Windows says"
            };
            put(heading(name), Target::Nothing);
        }
        let open = level.open.as_ref() == Some(&fact.key);
        let more = if open {
            let class = match level.item.from {
                From::Ask(_, class, _) => class,
                From::Own(..) => &level.words.class,
            };
            let place = if class.is_empty() {
                format!("It stands there as: {}", fact.raw)
            } else {
                format!(
                    "In Windows it is called {class}.{} and stands there as: {}",
                    fact.key, fact.raw
                )
            };
            let theirs = if fact.theirs.is_empty() || fact.theirs == fact.meaning {
                String::new()
            } else {
                format!("Windows explains it like this: {}\n", fact.theirs)
            };
            theirs + &place
        } else {
            String::new()
        };
        let past = level.past.get(&fact.key).filter(|_| open);
        put(
            LookRow {
                name: fact.name.into(),
                value: fact.value.into(),
                detail: fact.meaning.into(),
                more: more.into(),
                spark: past.map(|p| spark(p)).unwrap_or_default().into(),
                ..blank(LookKind::Fact)
            },
            Target::Fact(fact.key),
        );
    }
    (rows, targets)
}

/// The lines of a list that fit the search.
fn list(level: &Level) -> (Vec<LookRow>, Vec<Target>) {
    let words = level.search.to_lowercase();
    let lines = level.lines().into_iter().filter(|(_, line)| {
        let all = format!("{} {}", line.name, line.value).to_lowercase();
        words.split_whitespace().all(|w| all.contains(w))
    });
    lines
        .map(|(at, line)| {
            let row = LookRow {
                name: line.name.into(),
                value: line.value.into(),
                share: line.share as f32,
                ..blank(LookKind::Line)
            };
            (row, Target::Line(at))
        })
        .unzip()
}

/// The question itself, on a thread of its own. Numbers that change are asked for again until somebody stops it.
fn read(item: &'static Item, with: &Row, stop: &Arc<AtomicBool>, tell: impl Fn(Told)) {
    let told = |rows, words, refused, done| Told {
        stop: stop.clone(),
        rows,
        words,
        programs: program_names(),
        refused,
        done,
    };
    let given = |key: &str| word(with, key).map(Value::raw).unwrap_or_default();
    match item.from {
        From::Own("folder", _) => {
            let end = folder(&given("Path"), stop, |rows| {
                tell(told(Some(Ok(rows.to_vec())), None, 0, false));
            });
            match end {
                Ok(refused) => tell(told(None, None, refused, true)),
                Err(why) => tell(told(Some(Err(why)), None, 0, true)),
            }
        }
        From::Own("modules", _) => {
            let pid = given("ProcessId").parse().unwrap_or_default();
            tell(told(Some(modules(pid)), None, 0, true));
        }
        From::Own("log", with) => {
            let name = with.strip_prefix("Name=").unwrap_or(with);
            tell(told(Some(log(name)), None, 0, true));
        }
        From::Own("programs", _) => tell(told(Some(programs()), None, 0, true)),
        From::Own("listening", _) => tell(told(Some(listening()), None, 0, true)),
        From::Own("store", _) => tell(told(Some(store_apps()), None, 0, true)),
        From::Own("classes", _) => tell(told(Some(classes()), None, 0, true)),
        From::Own("rows", _) => {
            let (place, class) = (given("Place"), given("Class"));
            let words = meanings(&place, &class);
            let rows = rows_of(&place, &class, stop);
            tell(told(Some(rows), Some(words), 0, true));
        }
        From::Own("wifi", _) | From::Ask(..) => {
            let question = item.question(with);
            let mut words = match item.from {
                From::Ask(place, class, _) => Some(meanings(place, class)),
                From::Own(..) => None,
            };
            loop {
                let began = Instant::now();
                let rows = match item.from {
                    From::Ask(place, ..) => ask_until(place, &question, stop),
                    From::Own(..) => wifi(),
                };
                let good = rows.is_ok();
                tell(told(Some(rows), words.take(), 0, true));
                if !item.is_live() || !good {
                    return;
                }
                let end = Instant::now() + AGAIN.max(began.elapsed() * 8);
                while Instant::now() < end {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        From::Own(..) => tell(told(Some(Err(Closed::Missing)), None, 0, true)),
    }
}

/// Reads one list once and puts the answer together. Takes up to some seconds, so never on the thread of the window.
pub fn read_once(item: &'static Item) -> headroom_core::reply::Reply {
    use headroom_core::terms;
    let stop = Arc::new(AtomicBool::new(false));
    let kept: std::cell::RefCell<Option<headroom_core::reply::Reply>> =
        std::cell::RefCell::default();
    let words = std::cell::RefCell::new(Meanings::default());
    read(item, &Row::new(), &stop, |told| {
        // Without this a list that changes would be asked for again and again.
        stop.store(true, Ordering::Relaxed);
        if let Some(new) = told.words {
            words.replace(new);
        }
        let around = Around {
            program: &|pid| told.programs.get(&pid).cloned(),
            time: &local_text,
        };
        kept.replace(match told.rows {
            Some(Ok(rows)) => Some(terms::read(item, &rows, &words.borrow(), &around)),
            Some(Err(why)) => Some(terms::closed(item, why_closed(why))),
            None => return,
        });
    });
    kept.into_inner()
        .unwrap_or_else(|| terms::closed(item, "Windows did not answer in time.".into()))
}

/// Asks for the short answers of a group, slowly, until somebody stops it.
fn answer_all(group: &str, known: &[&str], stop: &AtomicBool, tell: impl Fn(&'static str, String)) {
    let wait = |time: Duration| {
        let end = Instant::now() + time;
        while Instant::now() < end && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
        stop.load(Ordering::Relaxed)
    };
    let list: Vec<&'static Item> = items()
        .iter()
        .filter(|i| group.is_empty() || i.group == group)
        .collect();
    let mut first = true;
    // The page itself comes first.
    if wait(Duration::from_millis(300)) {
        return;
    }
    loop {
        let names = program_names();
        for item in &list {
            let (Some(question), From::Ask(place, class, _)) = (item.quick(), &item.from) else {
                continue;
            };
            if !item.is_live() && (!first || known.contains(&item.id)) {
                continue;
            }
            let began = Instant::now();
            // What cannot be told stays empty here. Opened, the page says why.
            if let Ok(rows) = ask(place, &question) {
                let around = Around {
                    program: &|pid| names.get(&pid).cloned(),
                    time: &local_text,
                };
                tell(
                    item.id,
                    item.answer(&rows, &meanings(place, class), &around),
                );
            }
            if wait(began.elapsed() * PAUSE) {
                return;
            }
        }
        first = false;
        if wait(NEWER) {
            return;
        }
    }
}

const SPANS: [(u32, &str); 3] = [
    (1, "in the last 24 hours"),
    (7, "in the last 7 days"),
    (30, "in the last 30 days"),
];

/// "3 h 5 min" from hours.
fn hours(h: f64) -> String {
    let minutes = (h * 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "2026-12-23T01:27:13" as "23 Dec, 01:27".
fn at(text: &str) -> String {
    let month = headroom_core::battery::Month {
        year: 0,
        month: text
            .get(5..7)
            .and_then(|m| m.parse().ok())
            .unwrap_or_default(),
        full: 0,
        design: 0,
        cycles: 0,
    };
    let name = month.name();
    let name = name.split(' ').next().unwrap_or_default();
    let day = text.get(8..10).unwrap_or_default().trim_start_matches('0');
    format!("{day} {name}, {}", text.get(11..16).unwrap_or_default())
}

/// How the battery has changed since Windows began to write it down.
pub fn show_battery(window: &Main, past: &Past) {
    let ui = window.global::<Deeper>();
    let (Some(first), Some(last)) = (past.months.first(), past.months.last()) else {
        return;
    };
    let percent = |share: f64| format!("{:.0}%", share * 100.0);
    let bars = past.months.iter().map(|m| DayBar {
        share: m.share().min(1.0) as f32,
        text: format!(
            "{}: held {:.1} Wh, {} of new.{}",
            m.name(),
            m.full as f64 / 1000.0,
            percent(m.share()),
            if m.cycles > 0 {
                format!(" {} charge cycles.", m.cycles)
            } else {
                String::new()
            }
        )
        .into(),
    });
    ui.set_battery_months(DaysRow {
        name: "What it holds".into(),
        value: format!("{} to {}", percent(first.share()), percent(last.share())).into(),
        meaning: format!(
            "Of what it held when new, from {} to {}. Windows estimates it, so it wavers.",
            first.name(),
            last.name()
        )
        .into(),
        bars: model(bars.collect()),
        unit: "months".into(),
    });
    let mut list = Vec::new();
    let mut put = |name: &str, value: String, meaning: String| {
        list.push(FactRow {
            name: name.into(),
            value: value.into(),
            meaning: meaning.into(),
        });
    };
    if let Some((now, new)) = past.hours {
        put(
            "A full battery lasts",
            hours(now),
            "The way you used it in the last months.".into(),
        );
        put(
            "When it was new",
            hours(new),
            "The same use, with everything it once held.".into(),
        );
    }
    if last.cycles > first.cycles {
        let months = past.months.len().max(1) as f64;
        put(
            "Charge cycles",
            format!(
                "{:.1} a month",
                f64::from(last.cycles - first.cycles) / months
            ),
            "Many batteries are made for 300 to 500 in all.".into(),
        );
    }
    ui.set_battery_facts(model(list));
    let uses = past.uses.iter().take(8).map(|u| LookRow {
        name: format!("{}, for {}", at(&u.from), hours(u.minutes / 60.0)).into(),
        value: format!("{} to {}", percent(u.start), percent(u.end)).into(),
        share: (u.start - u.end) as f32,
        detail: format!("It used {:.1} W on average.", u.watts).into(),
        ..blank(LookKind::Line)
    });
    ui.set_battery_uses(model(uses.collect()));
}

impl Controller {
    /// The past of a battery hardly changes, so it is asked for once.
    pub fn ask_battery(&self, window: &Main) {
        if window
            .global::<Deeper>()
            .get_battery_months()
            .bars
            .row_count()
            > 0
        {
            return;
        }
        self.apart(|tell| {
            if let Some(past) = headroom_win::battery_past() {
                tell(News::Battery(Box::new(past)));
            }
        });
    }

    /// Starts reading what the last step needs, and stops what was read before.
    fn read_deeper(&self) {
        let (item, with, stop) = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.deeper;
            page.stop.store(true, Ordering::Relaxed);
            page.stop = Arc::new(AtomicBool::new(false));
            let Some(level) = page.levels.last_mut() else {
                return;
            };
            // What came with the line that was opened does not change any more.
            if level.picked.is_some() && !level.item.is_live() {
                return;
            }
            (level.item, level.with.clone(), page.stop.clone())
        };
        self.apart(move |tell| {
            read(item, &with, &stop, |told| tell(News::Told(Box::new(told))));
        });
    }

    /// Keeps the short answers coming for the page that is seen, and only for that one.
    pub fn mind_answers(&self, page: Option<Which>) {
        let group = match page {
            Some(Which::Memory) => Some("memory"),
            Some(Which::Processor) => Some("processor"),
            Some(Which::Storage) => Some("storage"),
            Some(Which::Battery) => Some("battery"),
            Some(Which::Network) => Some("network"),
            Some(Which::Laptop) => Some("laptop"),
            Some(Which::Deeper) => Some(""),
            _ => None,
        };
        let (known, stop) = {
            let mut state = self.state().borrow_mut();
            let deeper = &mut state.deeper;
            let group = group.filter(|g| !g.is_empty() || deeper.levels.is_empty());
            let answers = &mut deeper.answers;
            if answers.asked.as_ref().map(|(g, _)| g.as_str()) == group {
                return;
            }
            if let Some((_, stop)) = answers.asked.take() {
                stop.store(true, Ordering::Relaxed);
            }
            let Some(group) = group else {
                return;
            };
            let stop = Arc::new(AtomicBool::new(false));
            answers.asked = Some((group.into(), stop.clone()));
            let known: Vec<&'static str> = answers.known.keys().copied().collect();
            (known, (group.to_string(), stop))
        };
        let (group, stop) = stop;
        self.apart(move |tell| {
            answer_all(&group, &known, &stop, |id, text| {
                tell(News::Answer(id, text));
            });
        });
    }

    pub fn answered(&self, window: &Main, id: &'static str, text: String) {
        let top = {
            let mut state = self.state().borrow_mut();
            state.deeper.answers.known.insert(id, text);
            state.deeper.levels.is_empty()
        };
        let ui = window.global::<Deeper>();
        ui.set_answered(ui.get_answered() + 1);
        if top && window.get_page() == Which::Deeper {
            self.show_deeper(window);
        }
    }

    /// Nothing is read while nobody looks.
    pub fn mind_deeper(&self, seen: bool) {
        let (stopped, live) = {
            let state = self.state().borrow();
            let page = &state.deeper;
            let live = page
                .levels
                .last()
                .is_some_and(|l| l.item.is_live() || !l.done);
            (page.stop.load(Ordering::Relaxed), live)
        };
        if !seen {
            self.state()
                .borrow()
                .deeper
                .stop
                .store(true, Ordering::Relaxed);
        } else if stopped && live {
            self.read_deeper();
        }
    }

    pub fn told_deeper(&self, window: &Main, told: Told) {
        if told.stop.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut state = self.state().borrow_mut();
            let Some(level) = state.deeper.levels.last_mut() else {
                return;
            };
            level.take(told);
            // What was opened needs no other question for its short answer.
            let answer = (level.done && level.closed.is_none() && level.with.is_empty())
                .then(|| level.with_around(|a| level.item.answer(&level.rows, &level.words, a)))
                .filter(|_| level.picked.is_none());
            let id = level.item.id;
            if let Some(answer) = answer {
                state.deeper.answers.known.insert(id, answer);
            }
        }
        self.show_deeper(window);
    }

    fn open_deeper(&self, window: &Main, item: &'static Item, with: Row, name: String) {
        self.state()
            .borrow_mut()
            .deeper
            .levels
            .push(Level::new(item, with, name));
        self.read_deeper();
        self.show_deeper(window);
    }

    /// Opens a topic from any page, with nothing above it but the start.
    pub fn go_deeper(&self, window: &Main, id: &str, with: Row) {
        let Some(item) = item(id) else {
            return;
        };
        self.state().borrow_mut().deeper.levels.clear();
        window.set_page(Which::Deeper);
        self.open_deeper(window, item, with, item.title.into());
    }

    fn pick(&self, window: &Main, index: usize) {
        enum Next {
            Open(&'static Item, Row, String),
            Look(Box<Level>),
            Stay,
        }
        let next = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.deeper;
            match (page.targets.get(index), page.levels.last_mut()) {
                (Some(Target::Way(item, with)), _) => {
                    Next::Open(item, with.clone(), item.title.into())
                }
                (Some(Target::Line(at)), Some(level)) => {
                    let Some(row) = level.rows.get(*at).cloned() else {
                        return;
                    };
                    let line = level.with_around(|a| level.item.line(&row, &level.words, a));
                    match word(&row, "Folder") {
                        // A folder opens at once. Its own facts say little.
                        Some(place) if level.is_folder() => {
                            let with = vec![("Path".to_string(), place.clone())];
                            Next::Open(level.item, with, line.name)
                        }
                        // A list of lists.
                        _ if level.item.id == "classes" => {
                            let Some((item, with)) = level.item.deeper(&row).into_iter().next()
                            else {
                                return;
                            };
                            Next::Open(item, with, line.name)
                        }
                        _ => Next::Look(Box::new(Level {
                            words: level.words.clone(),
                            programs: level.programs.clone(),
                            picked: Some((line.name.clone(), row)),
                            done: true,
                            ..Level::new(level.item, level.with.clone(), line.name)
                        })),
                    }
                }
                (Some(Target::Fact(key)), Some(level)) => {
                    let same = level.open.as_ref() == Some(key);
                    level.open = (!same).then(|| key.clone());
                    Next::Stay
                }
                _ => return,
            }
        };
        match next {
            Next::Open(item, with, name) => return self.open_deeper(window, item, with, name),
            Next::Look(level) => {
                self.state().borrow_mut().deeper.levels.push(*level);
                self.read_deeper();
            }
            Next::Stay => {}
        }
        self.show_deeper(window);
    }

    pub fn show_deeper(&self, window: &Main) {
        let ui = window.global::<Deeper>();
        let mut state = self.state().borrow_mut();
        let advanced = state.settings.advanced;
        let page = &mut state.deeper;
        let most = if page.levels.len() > 3 { 16 } else { 30 };
        let mut steps = vec![START.to_string()];
        steps.extend(page.levels.iter().map(|l| cut(&l.name, most)));
        // Deep in a folder only the last steps fit. The first one stays, and a step in the middle can still be reached.
        ui.set_steps(model(steps.iter().map(|s| s.into()).collect()));
        let (rows, targets) = match page.levels.last() {
            None => {
                ui.set_title(START.into());
                ui.set_detail("All that Windows knows about this laptop, in plain words. Open a line, then a line in it, until nothing is left. Headroom only looks and sends nothing.".into());
                ui.set_note("".into());
                ui.set_search(page.search.as_str().into());
                ui.set_searchable(true);
                ui.set_long(false);
                ui.set_ranked(false);
                ui.set_has_place(false);
                ui.set_command("".into());
                start(&page.search, &page.answers.known)
            }
            Some(level) => {
                let single = level.single().cloned();
                let place = level.item.is_live();
                ui.set_title(
                    level
                        .picked
                        .as_ref()
                        .map_or(&level.name, |(n, _)| n)
                        .as_str()
                        .into(),
                );
                ui.set_detail(
                    if level.picked.is_some() {
                        ""
                    } else {
                        level.item.detail
                    }
                    .into(),
                );
                let (rows, targets) = match &single {
                    Some(row) => one(level, row),
                    None => list(level),
                };
                let mut note = match (level.closed, level.done) {
                    (Some(why), _) => why_closed(why),
                    (None, false) if level.rows.is_empty() => {
                        "Asking Windows. Some answers take a few seconds.".into()
                    }
                    (None, false) => "Still measuring. The sizes grow until it is done.".into(),
                    _ if level.gone => "It has ended. These are its last numbers.".into(),
                    _ if single.is_some() && place => {
                        "Read again every few seconds. Press a number to see how it changes.".into()
                    }
                    _ if single.is_some() => {
                        "Press a line to see what Windows says about it.".into()
                    }
                    _ if level.rows.is_empty() => "Nothing there right now.".into(),
                    _ if rows.is_empty() => "Nothing in this list fits the search.".into(),
                    _ => {
                        let all = level.rows.len();
                        let shown = if rows.len() == all {
                            String::new()
                        } else {
                            format!("{} of ", rows.len())
                        };
                        format!("{shown}{all} {}.", if all == 1 { "line" } else { "lines" })
                    }
                };
                if level.refused > 0 {
                    note.push_str(&format!(" {} folders in it may only be opened by an administrator, so they are not counted.", level.refused));
                }
                ui.set_note(note.into());
                ui.set_search(level.search.as_str().into());
                ui.set_searchable(single.is_none() && level.rows.len() >= SEARCH_FROM);
                ui.set_long(single.is_none());
                ui.set_ranked(level.item.ranked);
                ui.set_has_place(single.is_some_and(|r| word(&r, "Path").is_some()));
                ui.set_command(
                    if advanced {
                        level.item.command(&level.with)
                    } else {
                        String::new()
                    }
                    .into(),
                );
                (rows, targets)
            }
        };
        page.targets = targets;
        // The same lines in the same places keep the scroll position.
        let shown = ui.get_rows();
        if shown.row_count() == rows.len() {
            for (i, row) in rows.into_iter().enumerate() {
                if shown.row_data(i).as_ref() != Some(&row) {
                    shown.set_row_data(i, row);
                }
            }
        } else {
            ui.set_rows(model(rows));
        }
    }

    /// Asks Windows how much data was used. The first page load asks, and every change of the days.
    pub fn ask_data(&self, window: &Main) {
        let ui = window.global::<Deeper>();
        let (days, _) = SPANS[(ui.get_data_span().max(0) as usize).min(2)];
        if self.state().borrow().deeper.data.is_none() {
            ui.set_data_note("Asking Windows. This takes a few seconds.".into());
        }
        self.apart(move |tell| tell(News::Data(days, headroom_win::data_used(days))));
    }

    pub fn show_data(&self, window: &Main, days: u32, used: Option<DataUsed>) {
        let ui = window.global::<Deeper>();
        let (now, words) = SPANS[(ui.get_data_span().max(0) as usize).min(2)];
        // An answer to an older question.
        if days != now {
            return;
        }
        let Some(used) = used else {
            ui.set_data_note("Windows does not tell on this laptop.".into());
            return;
        };
        let sum: u64 = used.days.iter().map(|(d, u)| d + u).sum();
        ui.set_data_note(
            format!("{} {words}, in every network this laptop was in. Windows counts it. Headroom sees amounts only.", small_size_text(sum)).into(),
        );
        let most = used.apps.first().map_or(1, |(_, d, u)| (d + u).max(1));
        let rows = used.apps.iter().take(15).map(|(name, down, up)| LookRow {
            name: name.into(),
            value: small_size_text(down + up).into(),
            share: ((down + up) as f64 / most as f64) as f32,
            detail: format!(
                "{name}: {} received, {} sent.",
                small_size_text(*down),
                small_size_text(*up)
            )
            .into(),
            ..blank(LookKind::Line)
        });
        ui.set_data_apps(model(rows.collect()));
        let top = used
            .days
            .iter()
            .map(|(d, u)| d + u)
            .max()
            .unwrap_or(1)
            .max(1);
        let count = used.days.len();
        let bars = used.days.iter().enumerate().map(|(i, (down, up))| {
            let when = match count - 1 - i {
                0 => "The last 24 hours".to_string(),
                1 => "The day before".to_string(),
                n => format!("{n} days ago"),
            };
            DayBar {
                share: ((down + up) as f64 / top as f64) as f32,
                text: format!(
                    "{when}: {} received, {} sent.",
                    small_size_text(*down),
                    small_size_text(*up)
                )
                .into(),
            }
        });
        ui.set_data_days(DaysRow {
            name: "Each day".into(),
            value: format!("{} a day", small_size_text(sum / count.max(1) as u64)).into(),
            meaning: "On average. Point at a day.".into(),
            bars: model(bars.collect()),
            unit: "days".into(),
        });
        self.state().borrow_mut().deeper.data = Some(used);
    }

    fn deeper_text(&self) -> String {
        let state = self.state().borrow();
        let Some(level) = state.deeper.levels.last() else {
            return String::new();
        };
        let mut out = format!("{}\r\n", level.name);
        if level.single().is_some() {
            for fact in level.facts() {
                out.push_str(&format!("{}: {}\r\n", fact.name, fact.value));
            }
        } else {
            for (_, line) in level.lines() {
                out.push_str(&format!("{}\t{}\r\n", line.name, line.value));
            }
        }
        out
    }

    pub fn connect_deeper(&self, window: &Main) {
        let ui = window.global::<Deeper>();
        ui.on_topics(|group| {
            let list = items().iter().filter(|i| i.group == group.as_str());
            let rows = list.map(|i| TopicWay {
                id: i.id.into(),
                title: i.title.into(),
                detail: i.detail.into(),
                shape: shape(i.id, i.group),
            });
            model(rows.collect())
        });
        let this = self.clone();
        ui.on_answer(move |id, _| {
            let state = this.state().borrow();
            let known = state.deeper.answers.known.get(id.as_str());
            known.map(|a| a.as_str().into()).unwrap_or_default()
        });
        let on = |act: fn(&Controller, &Main)| {
            let (this, weak) = (self.clone(), window.as_weak());
            move || {
                if let Some(window) = weak.upgrade() {
                    act(&this, &window);
                }
            }
        };
        let with = |act: fn(&Controller, &Main, usize)| {
            let (this, weak) = (self.clone(), window.as_weak());
            move |index: i32| {
                if let Some((window, index)) = weak.upgrade().zip(usize::try_from(index).ok()) {
                    act(&this, &window, index);
                }
            }
        };
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_open(move |id| {
            if let Some(window) = weak.upgrade() {
                this.go_deeper(&window, &id, Row::new());
            }
        });
        ui.on_pick(with(|this, window, index| this.pick(window, index)));
        ui.on_step(with(|this, window, index| {
            this.state().borrow_mut().deeper.levels.truncate(index);
            this.read_deeper();
            this.show_deeper(window);
        }));
        ui.on_again(on(|this, window| {
            this.read_deeper();
            this.show_deeper(window);
        }));
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_edited(move |words| {
            {
                let mut state = this.state().borrow_mut();
                let page = &mut state.deeper;
                match page.levels.last_mut() {
                    Some(level) => level.search = words.into(),
                    None => page.search = words.into(),
                }
            }
            if let Some(window) = weak.upgrade() {
                this.show_deeper(&window);
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_copied(move |text| {
            if let Some(window) = weak.upgrade() {
                this.toast(&window, &text, "");
            }
        });
        ui.on_show_place(on(|this, window| {
            let place = {
                let state = this.state().borrow();
                let level = state.deeper.levels.last();
                level
                    .and_then(Level::single)
                    .and_then(|r| word(r, "Path"))
                    .map(Value::raw)
            };
            let shown = place.is_some_and(|p| headroom_win::show_in_folder(Path::new(&p)).is_ok());
            if !shown {
                this.toast(window, "Windows could not open the folder.", "");
            }
        }));
        let this = self.clone();
        ui.on_as_text(move || this.deeper_text().into());
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_choose_span(move |index| {
            if let Some(window) = weak.upgrade() {
                window.global::<Deeper>().set_data_span(index);
                this.ask_data(&window);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_through_the_numbers_starts_at_the_left_and_ends_at_the_right() {
        assert_eq!(spark(&[1.0, 2.0]), "", "two numbers are no story");
        assert_eq!(spark(&[2.0; 9]), "", "nothing changed");
        assert_eq!(
            spark(&[0.0, 5.0, 10.0]),
            "M 0.0 95.0 L 50.0 50.0 L 100.0 5.0 "
        );
    }

    #[test]
    fn times_are_short_and_clear() {
        assert_eq!(
            (hours(1.44), hours(0.4), hours(2.0)),
            ("1 h 26 min".into(), "24 min".into(), "2 h".into())
        );
        assert_eq!(at("2026-12-03T01:27:13"), "3 Dec, 01:27");
    }

    #[test]
    fn everything_is_on_the_first_page_and_can_be_searched() {
        let known = HashMap::from([("modules", "2 x 4.0 GB".to_string())]);
        let (rows, targets) = start("", &known);
        assert_eq!(rows[1].value, "2 x 4.0 GB");
        assert_eq!(rows.len(), targets.len());
        let open = items().iter().filter(|i| i.group != "behind").count();
        assert_eq!(rows.len(), open + GROUPS.len());
        let (rows, _) = start("temperature", &known);
        assert!(rows.len() < 8, "{}", rows.len());
        assert!(start("nothing like this", &known).0.is_empty());
        assert_eq!(cut("a rather long name", 10), "a rathe...");
    }

    #[test]
    fn a_picked_line_finds_itself_again_and_says_when_it_is_gone() {
        let item = item("memory-apps").expect("there");
        let row = |pid: f64, size: f64| -> Row {
            vec![
                ("IDProcess".into(), Value::Number(pid)),
                ("WorkingSetPrivate".into(), Value::Number(size)),
            ]
        };
        let told = |rows| Told {
            stop: Arc::default(),
            rows: Some(Ok(rows)),
            words: None,
            programs: HashMap::from([(7, "sample.exe".into()), (8, "other.exe".into())]),
            refused: 0,
            done: true,
        };
        let mut level = Level::new(item, Row::new(), item.title.into());
        level.take(told(vec![row(8.0, 1e6), row(7.0, 4e6)]));
        assert_eq!(level.lines()[0].1.name, "sample (7)");
        assert!(level.single().is_none());
        level.picked = Some(("sample (7)".into(), row(7.0, 4e6)));
        level.take(told(vec![row(7.0, 8e6), row(8.0, 1e6)]));
        assert!(!level.gone);
        assert_eq!(level.past["WorkingSetPrivate"], [8e6]);
        level.take(told(vec![row(8.0, 1e6)]));
        assert!(level.gone);
        assert_eq!(
            word(level.single().expect("kept"), "WorkingSetPrivate"),
            Some(&Value::Number(8e6))
        );
    }
}
