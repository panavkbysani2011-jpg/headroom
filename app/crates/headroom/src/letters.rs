//! The log for the maker, if the person said yes: collects it, keeps it over a restart and sends it once an hour on a
//! thread of its own. What a line may hold is decided in `headroom_core::letter`.

use crate::settings;
use headroom_core::{
    letter::{self, After, Laptop, Look, Post, Thing},
    report,
};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Starting comes first.
const FIRST: Duration = Duration::from_secs(120);
const EVERY: Duration = Duration::from_secs(3600);
const LOOKED: Duration = Duration::from_secs(60);
const KEPT: Duration = Duration::from_secs(600);
const MINIMAL: &str = "Prefer: return=minimal";

struct Open {
    post: Post,
    since: Instant,
    looked: Option<Instant>,
    kept: Instant,
    tried: Option<Instant>,
    /// Whether the battery was asked already.
    asked: bool,
}

/// None as long as nobody said yes. Then nothing is collected either.
static OPEN: Mutex<Option<Open>> = Mutex::new(None);
/// Share of the processor that Headroom used in the last minute without its window.
static OWN: Mutex<Option<f64>> = Mutex::new(None);

/// A newer Headroom, if there is one.
static NEWER: Mutex<Option<(String, String)>> = Mutex::new(None);

fn open() -> MutexGuard<'static, Option<Open>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn waiting() -> Option<PathBuf> {
    Some(settings::folder()?.join("log-waiting.json"))
}

/// The last letter in words, for whoever wants to read it.
pub fn last_letter() -> Option<PathBuf> {
    Some(settings::folder()?.join("log-sent.txt"))
}

fn now() -> u64 {
    crate::keeper::now()
}

/// A new random number for this laptop.
pub fn number() -> Option<String> {
    headroom_win::chance::<16>().ok().map(letter::number)
}

pub fn laptop() -> Laptop {
    Laptop {
        version: env!("CARGO_PKG_VERSION").into(),
        windows: headroom_win::windows_build().unwrap_or(0),
        memory_gb: headroom_win::memory()
            .map_or(0, |m| (m.total as f64 / 1_073_741_824.0).round() as u32),
        threads: headroom_win::processors(),
        chip: letter::chip_word(&std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()).into(),
        drive_gb: headroom_win::system_drive()
            .map(|(_, _, total)| (total as f64 / 1_073_741_824.0).round() as u32),
    }
}

/// Sends what the person wrote. Only after Send was pressed. Waits for the answer, so not on the thread of the window.
pub fn report(kind: usize, text: &str, page: &str, person: Option<&str>) -> bool {
    let mistake = settings::last_mistake();
    let line = report::line(kind, text, page, &laptop(), mistake.as_deref(), person);
    let answer =
        headroom_win::ask_online("POST", "/rest/v1/reports", None, MINIMAL, &line.to_string());
    matches!(answer, Ok((200..=299, _)))
}

/// The number of a newer Headroom and what is new in it, once somebody has looked.
pub fn newer() -> Option<(String, String)> {
    NEWER.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Asks which Headroom is the newest. True if there was an answer. Not on the thread of the window.
pub fn look_newer() -> bool {
    let way = "/rest/v1/newest?select=version,words&order=id.desc&limit=1";
    let Ok((200, answer)) = headroom_win::ask_online("GET", way, None, "", "") else {
        return false;
    };
    *NEWER.lock().unwrap_or_else(PoisonError::into_inner) =
        report::newer(&answer, env!("CARGO_PKG_VERSION"));
    true
}

/// When to look for a newer Headroom again without being asked.
static NEXT_LOOK: Mutex<Option<Instant>> = Mutex::new(None);
const LOOK_AGAIN: Duration = Duration::from_secs(6 * 3600);
const NO_ANSWER: Duration = Duration::from_secs(1800);

/// Soon after the start and then a few times a day. Costs nothing in between.
pub fn look_by_itself() {
    let mut next = NEXT_LOOK.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    // Starting comes first.
    if now < *next.get_or_insert(now + FIRST) || cfg!(test) || headroom_core::store::from_store() {
        return;
    }
    *next = Some(now + LOOK_AGAIN);
    std::thread::spawn(|| {
        if !look_newer() {
            *NEXT_LOOK.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(Instant::now() + NO_ANSWER);
        }
    });
}

#[cfg(test)]
pub fn pretend_newer(newer: Option<(&str, &str)>) {
    *NEWER.lock().unwrap_or_else(PoisonError::into_inner) =
        newer.map(|(number, words)| (number.into(), words.into()));
}

/// Begins with this number, or ends and forgets what was not sent yet.
pub fn choose(person: Option<&str>) {
    let mut open = open();
    let Some(person) = person.filter(|p| !p.is_empty()) else {
        *open = None;
        if let Some(path) = waiting() {
            // Missing already is what is wanted.
            let _ = fs::remove_file(path);
        }
        return;
    };
    let laptop = laptop();
    let kept = waiting().and_then(|path| fs::read_to_string(path).ok());
    let mut post = Post::new(person, laptop, &kept.unwrap_or_default());
    if let Some(text) = settings::last_mistake() {
        post.broke(now(), &text);
    }
    post.thing(&thing("opened"));
    *open = Some(Open {
        post,
        since: Instant::now(),
        looked: None,
        kept: Instant::now(),
        tried: None,
        asked: false,
    });
}

pub fn thing(what: &'static str) -> Thing {
    Thing {
        at: now(),
        what,
        ..Thing::default()
    }
}

/// What the laptop is used for, as the person chose it.
pub fn uses(uses: &[bool; 5]) {
    let chosen = headroom_core::mine::USES.iter().zip(uses);
    for (name, _) in chosen.filter(|(_, on)| **on) {
        note(&Thing {
            place: Some(format!("for-{name}")),
            ..thing("setting")
        });
    }
}

pub fn note(thing: &Thing) {
    if let Some(open) = open().as_mut() {
        open.post.thing(thing);
    }
}

pub fn own_share(share: f64) {
    *OWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(share);
}

/// True once a minute, when a look is wanted. Costs nothing otherwise.
pub fn wants_look() -> bool {
    let open = open();
    open.as_ref()
        .is_some_and(|o| o.looked.is_none_or(|t| t.elapsed() >= LOOKED))
}

pub fn look(look: Look) {
    let own_share = OWN.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(open) = open().as_mut() {
        open.looked = Some(Instant::now());
        open.post.look(&Look {
            at: now(),
            own_mb: headroom_win::own_memory().unwrap_or(0) >> 20,
            own_share,
            drive_free: headroom_win::system_drive()
                .map(|(_, free, total)| free as f64 / total.max(1) as f64),
            uptime_hours: Some(headroom_win::uptime_hours()),
            ..look
        });
    }
}

fn ask_the_battery() {
    let share = headroom_win::battery_wear().and_then(|w| w.share());
    if let Some((share, open)) = share.zip(open().as_mut()) {
        open.post.battery_health(share);
    }
}

/// Keeps what waits, and sends it when it is time.
pub fn tick() {
    let mut open = open();
    let Some(open) = open.as_mut() else { return };
    if open.kept.elapsed() >= KEPT {
        open.kept = Instant::now();
        write(&open.post);
        // Minutes after the start, because Windows works for a second or two to answer.
        if !std::mem::replace(&mut open.asked, true) && !cfg!(test) {
            std::thread::spawn(ask_the_battery);
        }
    }
    let due = open
        .tried
        .map_or(open.since.elapsed() >= FIRST, |t| t.elapsed() >= EVERY);
    if due && open.post.waits() > 0 && !cfg!(test) {
        open.tried = Some(Instant::now());
        std::thread::spawn(send);
    }
}

fn write(post: &Post) {
    if let Some((path, text)) = waiting().zip(post.text()) {
        // Without the file an hour of counting is lost and nothing else.
        let _ = fs::write(path, text);
    }
}

/// The last thing before Headroom ends.
pub fn keep() {
    if let Some(open) = open().as_ref() {
        write(&open.post);
    }
}

fn send() {
    // The internet is used now anyway, and nothing about the laptop is part of this question.
    look_newer();
    let mut arrived = Vec::new();
    for (table, name) in ["hours", "events"].into_iter().enumerate() {
        let mut most = letter::LETTER;
        loop {
            // Not held while the internet answers, because the readings must not wait for it.
            let lines = open()
                .as_ref()
                .map_or(Vec::new(), |o| o.post.letter(table, most));
            if lines.is_empty() {
                break;
            }
            let body = letter::body(&lines);
            let way = format!("/rest/v1/{name}");
            let answer = headroom_win::ask_online("POST", &way, None, MINIMAL, &body);
            let next = answer.map_or(After::Later, |(number, text)| {
                letter::after(number, &text, lines.len())
            });
            match next {
                After::Later => break,
                After::Fewer => {
                    most = (lines.len() / 4).max(1);
                    continue;
                }
                After::Next | After::Drop => {}
            }
            if let Some(open) = open().as_mut() {
                open.post.done(table, &lines);
            }
            if next == After::Next {
                most = (most * 4).min(letter::LETTER);
                arrived.extend(lines);
            }
        }
    }
    if arrived.is_empty() {
        return;
    }
    if let Some(open) = open().as_ref() {
        write(&open.post);
    }
    let text = format!(
        "This is everything Headroom sent on {}. It is the whole letter, nothing is left out.\r\nThe times are those of London. \"person\" is a random number and not made from anything of this laptop.\r\n\r\n{}",
        headroom_win::local_time(),
        letter::plain(&arrived)
    );
    if let Some(path) = last_letter() {
        // It has arrived all the same.
        let _ = fs::write(path, text);
    }
}

/// How it stands, for the Settings page.
pub fn standing(sharing: bool) -> String {
    let sent = last_letter().and_then(|path| fs::metadata(path).ok()?.modified().ok());
    let ago = sent.and_then(|at| at.elapsed().ok());
    match (ago.map(|t| t.as_secs() / 60), sharing) {
        (Some(minutes), _) => {
            let ago = match minutes {
                0..=1 => "just now".into(),
                2..=119 => format!("{minutes} minutes ago"),
                120..=2879 => format!("{} hours ago", minutes / 60),
                _ => format!("{} days ago", minutes / 1440),
            };
            format!("The last letter was sent {ago}. You can read it word for word.")
        }
        (None, true) => {
            "Nothing was sent yet. The first letter goes out a few minutes after Headroom starts."
                .into()
        }
        (None, false) => "Nothing was ever sent from this laptop.".into(),
    }
}

/// Asks the database to delete everything with this number. Waits for the answer, so not on the thread of the window.
pub fn forget(person: &str) -> bool {
    let body = headroom_core::account::object(&[("who", person)]);
    let answer = headroom_win::ask_online("POST", "/rest/v1/rpc/forget", None, "", &body);
    let gone = matches!(answer, Ok((200..=299, _)));
    if gone && let Some(path) = last_letter() {
        // What it says is not online any more.
        let _ = fs::remove_file(path);
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_collected_without_a_yes() {
        choose(None);
        note(&thing("page"));
        assert!(!wants_look() && open().is_none());
        let number = number().expect("chance");
        choose(Some(&number));
        assert!(wants_look());
        look(Look::default());
        assert!(!wants_look());
        keep();
        let file = waiting().expect("folder");
        assert!(fs::read_to_string(&file).expect("kept").contains(&number));
        choose(None);
        assert!(!file.exists(), "a no takes away what waits");
    }
}
