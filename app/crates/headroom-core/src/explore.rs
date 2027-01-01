//! Everything Windows can tell, as a list of things to open. Behind a line are more lines, until nothing is left.
//! Windows gives names such as `AvailableBytes` and codes such as 26. Here they become words. Nothing is made up:
//! what this file has no words for is shown with the explanation that Windows itself has for it.

use crate::{size_text, small_size_text};
use std::{collections::HashMap, sync::LazyLock};

/// One value as Windows gave it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nothing,
    Text(String),
    Number(f64),
    Yes(bool),
    List(Vec<Value>),
    /// A thing inside the thing, with values of its own.
    Inside(Vec<(String, Value)>),
}

impl Value {
    fn is_empty(&self) -> bool {
        match self {
            Value::Nothing => true,
            Value::Text(text) => text.trim().is_empty(),
            Value::List(list) => list.iter().all(Value::is_empty),
            Value::Inside(list) => list.iter().all(|(_, v)| v.is_empty()),
            Value::Number(_) | Value::Yes(_) => false,
        }
    }

    /// Without any words of ours, as it goes into the next question.
    pub fn raw(&self) -> String {
        match self {
            Value::Nothing => String::new(),
            Value::Text(text) => text.trim().into(),
            Value::Number(number) => format!("{number}"),
            Value::Yes(yes) => if *yes { "True" } else { "False" }.into(),
            Value::List(list) => join(list.iter().map(Value::raw)),
            Value::Inside(list) => join(
                list.iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(name, v)| format!("{name}: {}", v.raw())),
            ),
        }
    }
}

fn join(parts: impl Iterator<Item = String>) -> String {
    let parts: Vec<String> = parts.filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

pub type Row = Vec<(String, Value)>;

/// What Windows itself says about one of its values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meaning {
    pub text: String,
    pub units: String,
    /// Codes and the words for them.
    pub words: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meanings {
    /// The class in Windows. Some names mean something else in each.
    pub class: String,
    pub all: HashMap<String, Meaning>,
}

impl Meanings {
    /// The plain word for a value: one for this class alone, or one for all.
    fn word(&self, key: &str) -> Option<&'static Word> {
        let own = format!("{}.{key}", self.class);
        WORDS.get(own.as_str()).or_else(|| WORDS.get(key))
    }
}

/// What is needed from this laptop to put values into words.
pub struct Around<'a> {
    /// The name of a running program.
    pub program: &'a dyn Fn(u32) -> Option<String>,
    /// Seconds since 1970 as a day and a time of this laptop.
    pub time: &'a dyn Fn(i64) -> String,
}

/// One line of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    /// The name in Windows.
    pub key: String,
    pub name: String,
    pub value: String,
    pub raw: String,
    pub meaning: String,
    /// What Windows says about it, in full.
    pub theirs: String,
    /// The place among those with a plain name. Those come first.
    pub place: Option<usize>,
}

struct Word {
    place: usize,
    kind: &'static str,
    name: &'static str,
    meaning: &'static str,
}

static WORDS: LazyLock<HashMap<&'static str, Word>> = LazyLock::new(|| {
    let lines = include_str!("explore-words.txt").lines();
    let lines = lines.filter(|l| !l.starts_with('#') && !l.is_empty());
    let words = lines.enumerate().filter_map(|(place, line)| {
        let mut parts = line.splitn(4, '|');
        let key = parts.next()?;
        let word = Word {
            place,
            kind: parts.next()?,
            name: parts.next()?,
            meaning: parts.next()?,
        };
        Some((key, word))
    });
    words.collect()
});

/// 1234567 as "1,234,567", and at most two places behind the point.
fn number(n: f64) -> String {
    let text = if n.fract() == 0.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.2}")
    };
    let (sign, text) = text.strip_prefix('-').map_or(("", &*text), |t| ("-", t));
    let (whole, rest) = text
        .split_once('.')
        .map_or((text, None), |(w, r)| (w, Some(r)));
    let mut out = String::from(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(rest) = rest {
        out.push('.');
        out.push_str(rest);
    }
    out
}

fn seconds(s: f64) -> String {
    if s < 10.0 && s.fract() != 0.0 {
        return format!("{s:.1} s");
    }
    let s = s as u64;
    let (days, hours, minutes) = (s / 86_400, s / 3_600 % 24, s / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{s} s"),
        (0, 0, _) => format!("{minutes} min {} s", s % 60),
        (0, ..) => format!("{hours} h {minutes} min"),
        (1, ..) => format!("1 day {hours} h"),
        _ => format!("{} days {hours} h", number(days as f64)),
    }
}

/// Seconds since 1970 from "20261224184500.000000+330", the way Windows writes a moment.
pub fn moment(text: &str) -> Option<i64> {
    let (digits, rest) = text.split_once('.')?;
    if digits.len() != 14 || !digits.bytes().all(|b| b.is_ascii_digit()) || rest.len() < 10 {
        return None;
    }
    let part = |from: usize, to: usize| digits.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (part(0, 4)?, part(4, 6)?, part(6, 8)?);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let off: i64 = rest.get(6..)?.parse().ok()?;
    // Days since 1970, with the year beginning in March so the leap day is the last one.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some(days * 86_400 + part(8, 10)? * 3_600 + part(10, 12)? * 60 + part(12, 14)? - off * 60)
}

/// "Win32_PerfFormattedData_Counters_FileSystemDiskActivity" as "File system disk activity".
pub fn plain_class(class: &str) -> String {
    let name = class
        .strip_prefix("Win32_PerfFormattedData_")
        .and_then(|rest| rest.split_once('_'))
        .map(|(_, name)| name)
        .or(class.strip_prefix("Win32_"))
        .or(class.strip_prefix("MSFT_"))
        .or(class.strip_prefix("CIM_"))
        .unwrap_or(class);
    split(name)
}

/// "ConfiguredClockSpeed" as "Configured clock speed", "DNSServerOrder" as "DNS server order".
fn split(key: &str) -> String {
    let key = key.replace('_', " ");
    let (key, end) = key
        .strip_suffix("Persec")
        .or(key.strip_suffix("PerSec"))
        .map_or((&*key, ""), |k| (k, ", a second"));
    let letters: Vec<char> = key.chars().collect();
    let mut words: Vec<String> = vec![String::new()];
    for (i, c) in letters.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| letters[b]);
        let starts = c.is_uppercase()
            && (before.is_some_and(|b| b.is_lowercase() || b.is_ascii_digit())
                || before.is_some_and(char::is_uppercase)
                    && letters.get(i + 1).is_some_and(|n| n.is_lowercase()));
        if *c == ' ' || starts {
            words.push(String::new());
        }
        if *c != ' '
            && let Some(word) = words.last_mut()
        {
            word.push(*c);
        }
    }
    words.retain(|w| !w.is_empty());
    let short = |w: &String| w.len() > 1 && w.chars().all(|c| !c.is_lowercase());
    let words: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == 0 || short(w) {
                w.clone()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    words.join(" ") + end
}

/// The kind that fits what Windows calls the unit.
fn kind_of(units: &str) -> &'static str {
    match units.to_lowercase().replace(['-', ' '], "").as_str() {
        "bytes" => "bytes",
        "kilobytes" | "kb" => "kb",
        "megabytes" | "mb" => "mb",
        "megahertz" | "mhz" => "mhz",
        "millivolts" => "mv",
        "milliwatts" => "mw",
        "milliwatthours" => "mwh",
        "milliseconds" => "ms",
        "seconds" => "s",
        "minutes" => "minutes",
        "percent" => "pct",
        "bitspersecond" => "bits",
        "100nanoseconds" => "ticks",
        _ => "",
    }
}

/// "pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D" as "chrome (1234), 3D".
fn graphics_name(text: &str, around: &Around) -> Option<String> {
    let rest = text.strip_prefix("pid_")?;
    let pid: u32 = rest.split('_').next()?.parse().ok()?;
    let work = rest.split_once("engtype_").map_or("", |(_, w)| w);
    let name = program(pid, around);
    Some(match work {
        "" => name,
        "3D" => format!("{name}, drawing"),
        work => format!("{name}, {}", split(work)),
    })
}

fn program(pid: u32, around: &Around) -> String {
    match (pid, (around.program)(pid)) {
        (0, _) => "Nobody any more".into(),
        (_, Some(name)) => format!("{} ({pid})", crate::plain_name(&name)),
        _ => format!("Ended ({pid})"),
    }
}

/// A setting of a power plan, by its own long name.
fn plan(text: &str) -> String {
    let name = [
        ("381b4222", "Balanced"),
        ("8c5e7fda", "Fast"),
        ("a1841308", "Saving power"),
    ];
    let name = name.iter().find(|(id, _)| text.contains(id));
    let name = name.map_or("Another plan", |(_, n)| n);
    match () {
        () if text.contains(r"\AC\") => format!("{name}, with the charger"),
        () if text.contains(r"\DC\") => format!("{name}, on battery"),
        () => String::new(),
    }
}

/// "12/20/2026" as "20 Dec 2026", because many people read it the other way round.
fn month_first(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = text.split('/');
    let (month, day, year) = (parts.next()?, parts.next()?, parts.next()?);
    let month = MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?;
    Some(format!("{day} {month} {year}"))
}

/// Codes are written as "3", "0x8000" or "16..255".
fn in_code(code: &str, value: &str) -> bool {
    let read = |t: &str| {
        t.strip_prefix("0x")
            .map_or_else(|| t.parse().ok(), |h| i64::from_str_radix(h, 16).ok())
    };
    if code == value {
        return true;
    }
    let Ok(n) = value.parse::<i64>() else {
        return false;
    };
    match code.split_once("..") {
        Some((from, to)) if !(from.is_empty() && to.is_empty()) => {
            read(from).is_none_or(|f| f <= n) && read(to).is_none_or(|t| n <= t)
        }
        _ => read(code) == Some(n),
    }
}

fn say(value: &Value, kind: &str, meaning: Option<&Meaning>, around: &Around) -> String {
    if let Value::List(list) = value {
        // Names inside a screen are written as a list of letters.
        let letters: Option<String> = list
            .iter()
            .map(|v| match v {
                Value::Number(n) if (0.0..127.0).contains(n) => Some(*n as u8 as char),
                _ => None,
            })
            .collect();
        if kind == "letters"
            && let Some(letters) = letters
        {
            return letters.trim_matches('\0').trim().into();
        }
        return join(list.iter().map(|v| say(v, kind, meaning, around)));
    }
    if let Value::Inside(list) = value {
        let parts = list.iter().filter(|(_, v)| !v.is_empty());
        return join(
            parts.map(|(name, v)| format!("{}: {}", split(name), say(v, "", None, around))),
        );
    }
    let raw = value.raw();
    if let Some(codes) = kind.strip_prefix("codes ") {
        let mut codes = codes.split(';').filter_map(|c| c.split_once('='));
        return codes
            .find(|(c, _)| *c == raw)
            .map_or(raw.clone(), |(_, w)| w.into());
    }
    if kind == "guard"
        && let Ok(state) = raw.parse::<u32>()
    {
        let on = if state & 0x1000 == 0 { "Off" } else { "On" };
        let old = if state & 0x10 == 0 {
            ""
        } else {
            ", its lists are old"
        };
        return format!("{on}{old}");
    }
    if kind == "plan" {
        return plan(&raw);
    }
    if let Some(meaning) = meaning
        && let Some((_, word)) = meaning.words.iter().find(|(code, _)| in_code(code, &raw))
        // Some lists of Windows only have numbers for numbers.
        && !word.trim().is_empty()
        && word.parse::<f64>().is_err()
    {
        // "NVMe" is a name, "SynSent" are two words.
        let word = word.trim();
        return if word.len() > 6 {
            split(word)
        } else {
            word.into()
        };
    }
    if let Value::Yes(yes) = value {
        return if *yes { "Yes" } else { "No" }.into();
    }
    if let Some(at) = moment(&raw) {
        return (around.time)(at);
    }
    // Windows counts from 1601, so that year stands for no date at all.
    if raw.starts_with("16010101") {
        return "Never".into();
    }
    if kind == "day"
        && let (Some(year), Some(month), Some(day)) = (raw.get(..4), raw.get(4..6), raw.get(6..))
        && raw.len() == 8
    {
        let day = day.trim_start_matches('0');
        return month_first(&format!("{month}/{day}/{year}")).unwrap_or(raw);
    }
    if kind == "month first" {
        return month_first(&raw).unwrap_or(raw);
    }
    if let Some(name) = graphics_name(&raw, around) {
        return name;
    }
    // Large numbers often come as text.
    let n = match value {
        // A port or a year is not an amount.
        Value::Number(n) if kind.is_empty() && n.fract() == 0.0 => return raw,
        Value::Number(n) => *n,
        _ if kind.is_empty() => return raw,
        _ => match raw.parse() {
            Ok(n) => n,
            Err(_) => return raw,
        },
    };
    // The largest number that fits stands for "not set".
    if [65_535.0, 4_294_967_295.0].contains(&n) && kind != "bytes" || n >= 9e18 {
        return "Not known".into();
    }
    let small = |n: f64| match n {
        n if n < 1024.0 || n < 10_000.0 && n % 1024.0 != 0.0 => format!("{} bytes", number(n)),
        n if n >= 100.0 * 1_099_511_627_776.0 => {
            format!("{} TB", number((n / 1_099_511_627_776.0).round()))
        }
        n => small_size_text(n as u64),
    };
    match kind {
        "bytes" => small(n),
        "kb" => small(n * 1024.0),
        "mb" => size_text((n * 1_048_576.0) as u64),
        "persec" => format!("{}/s", small(n)),
        "bits" if n >= 1e9 => format!("{:.1} Gbit/s", n / 1e9),
        "bits" => format!("{:.0} Mbit/s", n / 1e6),
        "mhz" if n >= 1000.0 => format!("{:.2} GHz", n / 1000.0),
        "mhz" => format!("{n:.0} MHz"),
        "mv" => format!("{:.2} V", n / 1000.0),
        "mw" => format!("{:.1} W", n / 1000.0),
        "mwh" => format!("{:.1} Wh", n / 1000.0),
        "ms" => format!("{} ms", number(n)),
        "s" => seconds(n),
        "minutes" => seconds(n * 60.0),
        "ticks" => seconds(n / 1e7),
        "pct" => format!("{}%", number(n)),
        "cm" => format!("{n:.0} cm"),
        "kelvin" if n > 1000.0 => format!("{:.0} °C", n / 10.0 - 273.15),
        "kelvin" => format!("{:.0} °C", n - 273.15),
        "pid" => program(n as u32, around),
        _ => number(n),
    }
}

/// The first two sentences, without the start that only repeats the name.
fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for part in text.split_inclusive(". ").take(2) {
        out.push_str(part);
    }
    let mut out = out.trim().trim_end_matches(':').to_string();
    if out.chars().count() > 260 {
        out = out
            .chars()
            .take(257)
            .collect::<String>()
            .trim_end()
            .to_string()
            + "...";
    }
    out
}

/// None for what is empty, or only a copy of something else.
pub fn fact(key: &str, value: &Value, meanings: &Meanings, around: &Around) -> Option<Fact> {
    let (word, meaning) = (meanings.word(key), meanings.all.get(key));
    if value.is_empty() || word.is_some_and(|w| w.kind == "hide") {
        return None;
    }
    let kind = match word {
        Some(word) if !word.kind.is_empty() => word.kind,
        Some(_) => meaning.map_or("", |m| kind_of(&m.units)),
        None => match meaning.map_or("", |m| kind_of(&m.units)) {
            "" if key.starts_with("Percent") => "pct",
            "" if key.ends_with("BytesPersec") => "persec",
            "" if key.ends_with("Bytes") => "bytes",
            "" if key.ends_with("Persec") => "num",
            kind => kind,
        },
    };
    let text = say(value, kind, meaning, around);
    if text.is_empty() {
        return None;
    }
    let theirs = meaning.map_or("", |m| m.text.trim());
    Some(Fact {
        key: key.into(),
        name: word.map_or_else(|| split(key), |w| w.name.into()),
        value: text,
        raw: value.raw(),
        meaning: word.map_or_else(|| short(theirs), |w| w.meaning.into()),
        theirs: theirs.into(),
        place: word.map(|w| w.place),
    })
}

/// Every fact of a row: first those with a plain name, in the order of the list of words, then the rest by name.
pub fn facts(row: &Row, meanings: &Meanings, around: &Around) -> Vec<Fact> {
    let all = row.iter();
    let mut list: Vec<Fact> = all
        .filter_map(|(key, value)| fact(key, value, meanings, around))
        .collect();
    list.sort_by_key(|f| (f.place.unwrap_or(usize::MAX), f.name.clone()));
    // A title that only says the name again.
    let mut seen: Vec<String> = Vec::new();
    list.retain(|f| {
        let name = matches!(
            &*f.key,
            "Name"
                | "Caption"
                | "Description"
                | "DisplayName"
                | "FriendlyName"
                | "Model"
                | "ElementName"
                | "DeviceID"
        );
        let again = name && seen.contains(&f.value);
        if name {
            seen.push(f.value.clone());
        }
        !again
    });
    list
}

/// Fills "{Name}" from the row. `put` turns a value into text.
fn fill(text: &str, row: &Row, put: impl Fn(&str, &Value) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((key, after)) = after.split_once('}') else {
            break;
        };
        // "{InstanceID:end}" is what stands behind the last stroke.
        let (key, end) = key.strip_suffix(":end").map_or((key, false), |k| (k, true));
        if let Some((key, value)) = row.iter().find(|(k, _)| k == key) {
            let text = put(key, value);
            out.push_str(match text.rsplit_once('\\') {
                Some((_, last)) if end => last,
                _ => &text,
            });
        }
        rest = after;
    }
    out + rest
}

#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// A question to Windows: the place, the class, and what is behind WHERE.
    Ask(&'static str, &'static str, &'static str),
    /// Read by this app itself.
    Own(&'static str, &'static str),
}

/// Something that can be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub from: From,
    name: &'static str,
    value: &'static str,
    /// Largest first, with a bar.
    pub ranked: bool,
    /// The first line is the newest and says it all.
    newest: bool,
    /// Takes seconds, so it is only asked when somebody opens it.
    pub slow: bool,
    links: Vec<(&'static str, &'static str)>,
}

/// The parts of the laptop, in the order of the page, with the names people use.
pub const GROUPS: [(&str, &str); 8] = [
    ("memory", "Memory"),
    ("processor", "Processor and graphics"),
    ("storage", "Storage"),
    ("battery", "Battery and power"),
    ("network", "Network"),
    ("apps", "Apps and processes"),
    ("laptop", "Laptop and Windows"),
    ("rest", "The rest"),
];

static ITEMS: LazyLock<Vec<Item>> = LazyLock::new(|| {
    let mut group = "";
    let mut list = Vec::new();
    for line in include_str!("explore.txt").lines() {
        if let Some(name) = line.strip_prefix("== ") {
            group = name;
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let [id, title, detail, from, name, value, links] = parts[..] else {
            continue;
        };
        if id.starts_with('#') {
            continue;
        }
        list.push(Item {
            id,
            group,
            title: title.trim_start_matches('~'),
            slow: title.starts_with('~'),
            detail,
            from: source(from),
            name,
            value: value.trim_start_matches(['*', '^']),
            newest: value.starts_with('^'),
            ranked: value.starts_with('*'),
            links: links.split(';').filter_map(|l| l.split_once('?')).collect(),
        });
    }
    list
});

fn source(from: &'static str) -> From {
    if let Some(own) = from.strip_prefix("own:") {
        let (name, with) = own.split_once('?').unwrap_or((own, ""));
        return From::Own(name, with);
    }
    let (place, rest) = from.split_once(' ').unwrap_or(("c", from));
    let place = match place {
        "n" => r"ROOT\StandardCimv2",
        "s" => r"ROOT\Microsoft\Windows\Storage",
        "w" => r"ROOT\wmi",
        "d" => r"ROOT\Microsoft\Windows\Defender",
        "t" => r"ROOT\Microsoft\Windows\TaskScheduler",
        "g" => r"ROOT\Microsoft\Windows\DeviceGuard",
        "e" => r"ROOT\cimv2\power",
        "p" => r"ROOT\SecurityCenter2",
        _ => r"ROOT\cimv2",
    };
    let (class, only) = rest.split_once(" WHERE ").unwrap_or((rest, ""));
    From::Ask(place, class, only)
}

pub fn items() -> &'static [Item] {
    &ITEMS
}

pub fn item(id: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.id == id)
}

/// One line of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub name: String,
    pub value: String,
    /// Of the largest one, 0 to 1. Only in a ranked list.
    pub share: f64,
}

impl Item {
    /// True if every word is in it somewhere.
    pub fn fits(&self, words: &str) -> bool {
        let class = match self.from {
            From::Ask(_, class, _) => class,
            From::Own(name, _) => name,
        };
        let all = format!("{} {} {} {class}", self.group, self.title, self.detail).to_lowercase();
        words
            .to_lowercase()
            .split_whitespace()
            .all(|w| all.contains(w))
    }

    /// Changes from second to second, so it is worth reading again.
    pub fn is_live(&self) -> bool {
        match self.from {
            From::Ask(_, class, _) => class.contains("Perf") || class == "BatteryStatus",
            From::Own(name, _) => name == "wifi",
        }
    }

    /// The question in Windows' own language. `with` are the values from the row that was opened.
    pub fn question(&self, with: &Row) -> String {
        match self.from {
            From::Ask(_, class, "") => format!("SELECT * FROM {class}"),
            From::Ask(_, class, only) => {
                let only = fill(only, with, |_, v| {
                    // A quote inside a name must not end the question early.
                    v.raw().replace('\\', r"\\").replace('\'', r"\'")
                });
                format!("SELECT * FROM {class} WHERE {only}")
            }
            From::Own(..) => String::new(),
        }
    }

    /// The same question, but only for what a line of the list shows. None if it is slow or needs something else first.
    pub fn quick(&self) -> Option<String> {
        let From::Ask(_, class, only) = self.from else {
            return None;
        };
        if self.slow || only.contains('{') {
            return None;
        }
        let mut keys: Vec<&str> = Vec::new();
        for part in self
            .name
            .split('{')
            .skip(1)
            .chain(self.value.split('{').skip(1))
        {
            let key = part.split(['}', ':']).next()?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let only = match only {
            "" => String::new(),
            only => format!(" WHERE {only}"),
        };
        Some(format!("SELECT {} FROM {class}{only}", keys.join(",")))
    }

    /// The whole list in a few words: the one value, the largest, or how many there are of each kind.
    pub fn answer(&self, rows: &[Row], meanings: &Meanings, around: &Around) -> String {
        let lines = self.lines(rows, meanings, around);
        let count = lines.len();
        let (_, first) = match &lines[..] {
            [] => return "None".into(),
            [(_, one)] if one.value.is_empty() => return one.name.clone(),
            [(_, one)] => return one.value.clone(),
            [first, ..] => first,
        };
        if self.newest {
            return first.value.clone();
        }
        if self.ranked {
            return format!("{}, {}", first.name, first.value);
        }
        let mut kinds: Vec<(&str, usize)> = Vec::new();
        for (_, line) in lines.iter().filter(|(_, l)| !l.value.is_empty()) {
            match kinds.iter_mut().find(|(value, _)| *value == line.value) {
                Some((_, many)) => *many += 1,
                None => kinds.push((&line.value, 1)),
            }
        }
        kinds.sort_by_key(|(_, many)| std::cmp::Reverse(*many));
        match &kinds[..] {
            [(value, _), ..] if value.len() > 24 => number(count as f64),
            [(value, many)]
                if *many == count
                    && value.len() <= 12
                    && value.starts_with(|c: char| c.is_ascii_digit()) =>
            {
                format!("{count} \u{d7} {value}")
            }
            [(value, many)] if *many == count => format!("{count}, all {value}"),
            [(one, a), (two, b), ..]
                if count >= 8
                    && kinds.len() <= 6
                    && one.starts_with(char::is_alphabetic)
                    && two.starts_with(char::is_alphabetic) =>
            {
                format!("{a} {one}, {b} {two}")
            }
            [_, ..] if count <= 3 => {
                let all = lines.iter().map(|(_, l)| l.value.clone());
                join(all)
            }
            _ => number(count as f64),
        }
    }

    pub fn line(&self, row: &Row, meanings: &Meanings, around: &Around) -> Line {
        let put = |key: &str, value: &Value| {
            fact(key, value, meanings, around).map_or_else(|| value.raw(), |f| f.value)
        };
        let name = fill(self.name, row, put);
        // Words around a value that is not there would say nothing.
        let known = !fill(self.value, row, |k, v| format!("\u{1}{}", put(k, v)))
            .split('\u{1}')
            .skip(1)
            .all(|part| part.is_empty() || part.starts_with(' '));
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        Line {
            name: if name.is_empty() {
                self.title.into()
            } else {
                name
            },
            value: if known || !self.value.contains('{') {
                fill(self.value, row, put).trim().into()
            } else {
                String::new()
            },
            share: 0.0,
        }
    }

    /// The number behind the value of a row, for sorting.
    fn size(&self, row: &Row) -> f64 {
        fill(self.value, row, |_, v| v.raw()).parse().unwrap_or(0.0)
    }

    /// All lines of a list, with the place of each in `rows`. Largest first if it is a ranking.
    pub fn lines(&self, rows: &[Row], meanings: &Meanings, around: &Around) -> Vec<(usize, Line)> {
        let mut list: Vec<(usize, Line)> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| (i, self.line(row, meanings, around)))
            .collect();
        if self.ranked {
            let sizes: Vec<f64> = rows.iter().map(|r| self.size(r)).collect();
            let most = sizes.iter().copied().fold(0.0, f64::max);
            for (i, line) in &mut list {
                line.share = if most > 0.0 { sizes[*i] / most } else { 0.0 };
            }
            list.sort_by(|(a, _), (b, _)| sizes[*b].total_cmp(&sizes[*a]));
        }
        list
    }

    /// What can be opened from a row, each with the values it needs.
    pub fn deeper(&self, row: &Row) -> Vec<(&'static Item, Row)> {
        let links = self.links.iter().filter_map(|(id, with)| {
            let with = with.split('&').filter_map(|w| w.split_once('='));
            let with: Row = with
                .map(|(key, from)| (key.into(), Value::Text(fill(from, row, |_, v| v.raw()))))
                .collect();
            // Without a value it would be a question about everything. Process 0 is no process.
            let good = with
                .iter()
                .all(|(key, v)| !v.is_empty() && !(key == "ProcessId" && v.raw() == "0"));
            if !good {
                return None;
            }
            Some((item(id)?, with))
        });
        links.collect()
    }

    /// A command for PowerShell that shows the same.
    pub fn command(&self, with: &Row) -> String {
        match self.from {
            From::Ask(place, ..) => format!(
                "Get-CimInstance -Namespace '{place}' -Query \"{}\"",
                self.question(with)
            ),
            From::Own(..) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn around() -> Around<'static> {
        Around {
            program: &|pid| (pid == 7).then(|| "Sample.exe".into()),
            time: &|at| format!("at {at}"),
        }
    }

    fn told(key: &str, value: Value) -> String {
        fact(key, &value, &Meanings::default(), &around())
            .map(|f| f.value)
            .unwrap_or_default()
    }

    #[test]
    fn days_are_written_so_that_everybody_reads_them_alike() {
        assert_eq!(told("productState", Value::Number(397_568.0)), "On");
        assert_eq!(
            told("productState", Value::Number(393_488.0)),
            "Off, its lists are old"
        );
        assert_eq!(
            told("InstallDate", Value::Text("20250502".into())),
            "2 May 2025"
        );
        assert_eq!(
            told("InstalledOn", Value::Text("12/20/2026".into())),
            "20 Dec 2026"
        );
    }

    #[test]
    fn a_list_is_told_in_a_few_words() {
        let say = |id: &str, rows: Vec<Row>| {
            item(id)
                .expect("there")
                .answer(&rows, &Meanings::default(), &around())
        };
        let part = |size: f64| -> Row { vec![("Capacity".into(), Value::Number(size))] };
        let gb = 1_073_741_824.0;
        assert_eq!(say("modules", vec![]), "None");
        assert_eq!(say("modules", vec![part(8.0 * gb)]), "8.0 GB");
        assert_eq!(say("modules", vec![part(4.0 * gb); 2]), "2 \u{d7} 4.0 GB");
        assert_eq!(
            say("modules", vec![part(4.0 * gb), part(8.0 * gb)]),
            "4.0 GB, 8.0 GB"
        );
        let state = |s: &str| -> Row { vec![("State".into(), Value::Text(s.into()))] };
        let mut all = vec![state("Running"); 6];
        assert_eq!(say("services", all.clone()), "6, all Running");
        all.extend(vec![state("Stopped"); 4]);
        assert_eq!(say("services", all), "6 Running, 4 Stopped");
        let app = |pid: f64, size: f64| -> Row {
            vec![
                ("IDProcess".into(), Value::Number(pid)),
                ("WorkingSetPrivate".into(), Value::Number(size * gb)),
            ]
        };
        assert_eq!(
            say("memory-apps", vec![app(3.0, 1.0), app(7.0, 2.0)]),
            "sample (7), 2.0 GB"
        );
        assert_eq!(
            say(
                "memory-now",
                vec![vec![("AvailableBytes".into(), Value::Nothing)]]
            ),
            "Memory"
        );
        assert_eq!(
            item("modules").expect("there").quick().as_deref(),
            Some("SELECT DeviceLocator,Manufacturer,PartNumber,Capacity FROM Win32_PhysicalMemory")
        );
        assert_eq!(item("process").expect("there").quick(), None);
        assert_eq!(item("updates").expect("there").quick(), None);
        assert_eq!(
            plain_class("Win32_PerfFormattedData_Counters_FileSystemDiskActivity"),
            "File system disk activity"
        );
        assert_eq!(plain_class("Win32_TimeZone"), "Time zone");
    }

    #[test]
    fn numbers_get_their_units() {
        assert_eq!(told("Capacity", Value::Number(4_294_967_296.0)), "4.0 GB");
        assert_eq!(told("Capacity", Value::Text("4294967296".into())), "4.0 GB");
        assert_eq!(told("CurrentUsage", Value::Number(2048.0)), "2.0 GB");
        assert_eq!(
            told("ConfiguredClockSpeed", Value::Number(2667.0)),
            "2.67 GHz"
        );
        assert_eq!(
            told("ReceiveLinkSpeed", Value::Number(433_300_000.0)),
            "433 Mbit/s"
        );
        assert_eq!(told("Temperature", Value::Number(301.0)), "28 °C");
        assert_eq!(told("KernelModeTime", Value::Number(1.5e7)), "1.5 s");
        assert_eq!(told("ElapsedTime", Value::Number(93_784.0)), "1 day 2 h");
        assert_eq!(told("ThreadCount", Value::Number(1_234_567.0)), "1,234,567");
        assert_eq!(told("OwningProcess", Value::Number(7.0)), "sample (7)");
        assert_eq!(told("OwningProcess", Value::Number(8.0)), "Ended (8)");
        assert_eq!(
            told(
                "Name",
                Value::Text("pid_7_luid_0x0_phys_0_eng_3_engtype_VideoDecode".into())
            ),
            "sample (7), Video decode"
        );
        assert_eq!(
            told("VirtualizationFirmwareEnabled", Value::Yes(true)),
            "Yes"
        );
        assert_eq!(told("PageFaultsPersec", Value::Nothing), "");
        assert_eq!(
            told("PoolPagedResidentBytes", Value::Number(2_097_152.0)),
            "2 MB"
        );
        assert_eq!(told("MtuSize", Value::Number(1500.0)), "1,500 bytes");
        assert_eq!(
            told("SpindleSpeed", Value::Number(4_294_967_295.0)),
            "Not known"
        );
        assert_eq!(
            told("InstalledOn", Value::Text("12/20/2026".into())),
            "20 Dec 2026"
        );
        assert_eq!(
            told("LastScan", Value::Text("16010101000000.000000+000".into())),
            "Never"
        );
        let place = r"Microsoft:PowerSettingDataIndex\{381b4222-f694}\DC\{0e796bdb}";
        assert_eq!(
            told("InstanceID", Value::Text(place.into())),
            "Balanced, on battery"
        );
    }

    #[test]
    fn a_moment_is_read_with_its_time_zone() {
        assert_eq!(moment("19700101000000.000000+000"), Some(0));
        assert_eq!(moment("19700102053000.000000+330"), Some(86_400));
        assert_eq!(moment("20240229120000.000000-060"), Some(1_709_211_600));
        assert_eq!(moment("20261224"), None);
        assert_eq!(moment("192.168.000.001"), None);
    }

    #[test]
    fn names_become_words() {
        assert_eq!(split("ConfiguredClockSpeed"), "Configured clock speed");
        assert_eq!(split("DNSServerOrder"), "DNS server order");
        assert_eq!(split("CacheFaultsPersec"), "Cache faults, a second");
        assert_eq!(split("NumaNode2Id"), "Numa node2 id");
    }

    #[test]
    fn windows_own_words_are_used_for_codes() {
        let meaning = Meaning {
            text: "The kind.  More about it. And a third sentence.".into(),
            words: vec![
                ("0".into(), "Unknown".into()),
                ("3".into(), "HDD".into()),
                ("0x8000..".into(), "VendorReserved".into()),
            ],
            ..Meaning::default()
        };
        let all = Meanings {
            all: HashMap::from([("SampleKind".to_string(), meaning)]),
            ..Meanings::default()
        };
        let told = |n| fact("SampleKind", &Value::Number(n), &all, &around()).expect("there");
        assert_eq!(told(3.0).value, "HDD");
        assert_eq!(told(40_000.0).value, "Vendor reserved");
        assert_eq!(told(4.0).value, "4");
        assert_eq!(told(3.0).meaning, "The kind. More about it.");
        assert_eq!(told(3.0).raw, "3");
        // The same name means something else for another thing.
        let task = Meanings {
            class: "MSFT_ScheduledTask".into(),
            ..Meanings::default()
        };
        let state = |all| fact("State", &Value::Number(3.0), all, &around()).map(|f| f.value);
        assert_eq!(state(&task).as_deref(), Some("Ready"));
        assert_eq!(state(&Meanings::default()).as_deref(), Some("3"));
    }

    #[test]
    fn every_line_of_the_list_can_be_opened() {
        let text = include_str!("explore.txt");
        let lines = text
            .lines()
            .filter(|l| !l.starts_with(['#', '=']) && !l.is_empty());
        assert_eq!(
            items().len(),
            lines.count(),
            "a line has too many or too few parts"
        );
        let mut seen = std::collections::HashSet::new();
        for i in items() {
            assert!(seen.insert(i.id), "{} is there twice", i.id);
            assert!(
                GROUPS.iter().any(|(g, _)| *g == i.group) || i.group == "behind",
                "{}",
                i.id
            );
            assert!(!i.title.contains('—') && !i.detail.contains('—'));
            for (id, with) in &i.links {
                assert!(
                    item(id).is_some(),
                    "{} leads to {id}, which is not there",
                    i.id
                );
                assert!(with.contains('='), "{}", i.id);
            }
        }
        // Everything behind a line can really be reached from one.
        for i in items()
            .iter()
            .filter(|i| i.group == "behind" && i.id != "processes-of")
        {
            assert!(
                items()
                    .iter()
                    .any(|o| o.links.iter().any(|(id, _)| *id == i.id)),
                "{} is never shown",
                i.id
            );
        }
        for (key, word) in WORDS.iter() {
            assert!(word.kind == "hide" || !word.name.is_empty(), "{key}");
        }
    }

    #[test]
    fn a_row_leads_deeper_with_its_own_values() {
        let row: Row = vec![
            ("Name".into(), Value::Text("Wi-Fi 'x'".into())),
            ("InterfaceIndex".into(), Value::Number(12.0)),
        ];
        let deeper = item("adapters").expect("there").deeper(&row);
        assert_eq!(deeper.len(), 7);
        let (counts, with) = &deeper[0];
        assert_eq!(
            counts.question(with),
            r"SELECT * FROM MSFT_NetAdapterStatisticsSettingData WHERE Name='Wi-Fi \'x\''"
        );
        let nobody: Row = vec![("OwningProcess".into(), Value::Number(0.0))];
        assert!(
            item("connections")
                .expect("there")
                .deeper(&nobody)
                .is_empty()
        );
    }

    #[test]
    fn a_ranking_starts_with_the_largest() {
        let row = |pid: f64, size: f64| {
            vec![
                ("IDProcess".into(), Value::Number(pid)),
                ("WorkingSetPrivate".into(), Value::Number(size)),
            ]
        };
        let list = item("memory-apps").expect("there").lines(
            &[row(8.0, 1e6), row(7.0, 4e6)],
            &Meanings::default(),
            &around(),
        );
        assert_eq!(list[0].0, 1);
        assert_eq!(
            (list[0].1.name.as_str(), list[0].1.share),
            ("sample (7)", 1.0)
        );
        assert_eq!(list[1].1.share, 0.25);
    }
}
