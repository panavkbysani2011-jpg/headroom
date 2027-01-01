//! Asks Windows what trouble it wrote down. Read only, and without administrator rights.

use crate::system::wide;
use headroom_core::{
    changed::{self, Past},
    explore::{Row, Value},
    records::{Record, question, read, unescape},
};
use std::collections::HashMap;
use windows_sys::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtFormatMessage, EvtFormatMessageEvent, EvtFormatMessageLevel, EvtNext,
    EvtOpenPublisherMetadata, EvtQuery, EvtQueryChannelPath, EvtQueryForwardDirection,
    EvtQueryReverseDirection, EvtQueryTolerateQueryErrors, EvtRender, EvtRenderEventXml,
    EvtSubscribe, EvtSubscribeActionDeliver, EvtSubscribeToFutureEvents,
    EvtSubscribeTolerateQueryErrors,
};

/// More would only make the same lines longer.
const MOST: usize = 2_000;
struct Handle(EVT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by Windows for us and closed once.
        unsafe { EvtClose(self.0) };
    }
}

fn text(event: &Handle) -> Option<String> {
    let mut room = vec![0u16; 8_192];
    loop {
        let (mut used, mut parts) = (0, 0);
        // SAFETY: the buffer lives through the call, and its size is given in bytes.
        let good = unsafe {
            EvtRender(
                0,
                event.0,
                EvtRenderEventXml,
                (room.len() * 2) as u32,
                room.as_mut_ptr().cast(),
                &mut used,
                &mut parts,
            )
        } != 0;
        let needed = used as usize / 2;
        if good {
            let end = room[..needed.min(room.len())]
                .iter()
                .position(|c| *c == 0)?;
            return Some(String::from_utf16_lossy(&room[..end]));
        }
        if needed <= room.len() || needed > 1 << 20 {
            return None;
        }
        room.resize(needed, 0);
    }
}

/// Goes through the lines that answer a question, the newest first or the oldest first.
fn lines(log: Option<&str>, ask: &str, turn: u32, most: usize, mut take: impl FnMut(&str)) -> bool {
    let (ask, log) = (wide(ask), log.map(wide));
    // SAFETY: the texts end with a zero and live through the call. Without a log the question names its own places, and
    // one that a laptop does not have is left out.
    let found = unsafe {
        EvtQuery(
            0,
            log.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()),
            ask.as_ptr(),
            EvtQueryChannelPath | turn | EvtQueryTolerateQueryErrors,
        )
    };
    if found == 0 {
        return false;
    }
    let found = Handle(found);
    let mut left = most;
    while left > 0 {
        let mut some: [EVT_HANDLE; 32] = [0; 32];
        let (mut count, want) = (0, left.min(32) as u32);
        // SAFETY: the list has room for the number that is given.
        if unsafe { EvtNext(found.0, want, some.as_mut_ptr(), 2_000, 0, &mut count) } == 0 {
            break;
        }
        for event in some.into_iter().take(count as usize).map(Handle) {
            if let Some(text) = text(&event) {
                take(&text);
            }
        }
        left = left.saturating_sub(count as usize);
    }
    true
}

/// On which days the laptop was on, which updates went in, and how far back the record of crashes reaches. Takes about
/// a second: call it away from the screen. None if Windows does not let us read it.
pub fn past() -> Option<Past> {
    let mut past = Past::default();
    let ask = changed::question();
    let read = lines(None, &ask, EvtQueryReverseDirection, MOST, |xml| {
        past.marks.extend(changed::mark(xml));
    });
    lines(
        Some("Application"),
        "*",
        EvtQueryForwardDirection,
        1,
        |xml| {
            past.since = changed::at(xml);
        },
    );
    read.then_some(past)
}

/// Troubles of the last seconds, the newest first. Takes up to a second or two: call it away from the screen.
pub fn records(seconds: u64) -> Vec<Record> {
    let mut all = Vec::new();
    let ask = question(Some(seconds));
    lines(None, &ask, EvtQueryReverseDirection, MOST, |xml| {
        all.extend(read(xml));
    });
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    all
}

/// The sentence that the maker wrote for this event, or the word for its level.
fn sentence(maker: &Handle, event: &Handle, what: u32) -> String {
    let mut room = vec![0u16; 4_096];
    let mut used = 0;
    // SAFETY: both handles are open, and the buffer is given with its size in letters.
    let good = unsafe {
        EvtFormatMessage(
            maker.0,
            event.0,
            0,
            0,
            std::ptr::null(),
            what,
            room.len() as u32,
            room.as_mut_ptr(),
            &mut used,
        )
    };
    // A longer one is cut off, but still there.
    let end = room.iter().position(|c| *c == 0).unwrap_or(room.len() - 1);
    if good == 0 && end == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&room[..end]).trim().into()
}

/// The newest lines of one log. None if it may not be read.
pub(crate) fn newest(log: &[u16], most: usize) -> Option<Vec<Row>> {
    let every = wide("*");
    // SAFETY: both texts end with a zero and live through the call.
    let found = unsafe {
        EvtQuery(
            0,
            log.as_ptr(),
            every.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    };
    if found == 0 {
        return None;
    }
    let found = Handle(found);
    let mut makers: HashMap<String, Handle> = HashMap::new();
    let mut rows = Vec::new();
    while rows.len() < most {
        let (mut some, mut count) = ([0; 32], 0);
        // SAFETY: the list has room for the number that is given.
        if unsafe { EvtNext(found.0, 32, some.as_mut_ptr(), 2_000, 0, &mut count) } == 0 {
            break;
        }
        for event in some.into_iter().take(count as usize).map(Handle) {
            let Some(xml) = text(&event) else {
                continue;
            };
            let part = |from: &str, to: &str| {
                let rest = &xml[xml.find(from)? + from.len()..];
                Some(unescape(&rest[..rest.find(to)?]))
            };
            let source = part("Provider Name='", "'").unwrap_or_default();
            let maker = makers.entry(source.clone()).or_insert_with(|| {
                let name = wide(&source);
                // SAFETY: the name ends with a zero. 0 if the maker is not known, which the next call understands.
                Handle(unsafe {
                    EvtOpenPublisherMetadata(0, name.as_ptr(), std::ptr::null(), 0, 0)
                })
            });
            let mut row: Row = Vec::new();
            let mut put = |key: &str, value: String| row.push((key.into(), Value::Text(value)));
            put("Message", sentence(maker, &event, EvtFormatMessageEvent));
            put("Level", sentence(maker, &event, EvtFormatMessageLevel));
            // "2026-12-24T18:45:01.1234567Z" as Windows writes a moment elsewhere.
            let when = part("SystemTime='", "'").unwrap_or_default();
            let digits: String = when.chars().filter(char::is_ascii_digit).take(14).collect();
            put("When", format!("{digits}.000000+000"));
            put("Source", source);
            put(
                "EventNumber",
                part("<EventID", "</EventID>")
                    .and_then(|t| Some(t.split_once('>')?.1.into()))
                    .unwrap_or_default(),
            );
            for piece in xml.split("<Data").skip(1) {
                let Some((head, rest)) = piece.split_once('>') else {
                    continue;
                };
                let name = head
                    .split_once("Name='")
                    .and_then(|(_, n)| n.split('\'').next());
                let value = rest.split("</Data>").next().unwrap_or_default();
                if let Some(name) = name.filter(|_| !head.ends_with('/')) {
                    put(name, unescape(value));
                }
            }
            rows.push(row);
        }
    }
    Some(rows)
}

type Tell = dyn Fn(Record) + Send + Sync;

/// Told about new troubles as they are written down. Windows does the waiting, so it costs nothing until one comes.
pub struct RecordWatch {
    // Goes first: no call may come after the box below is gone.
    _listening: Handle,
    _tell: Box<Box<Tell>>,
}

unsafe extern "system" fn happened(
    action: i32,
    tell: *const std::ffi::c_void,
    event: EVT_HANDLE,
) -> u32 {
    if action == EvtSubscribeActionDeliver {
        // The event belongs to Windows here and is not closed by us.
        let event = std::mem::ManuallyDrop::new(Handle(event));
        if let Some(record) = text(&event).as_deref().and_then(read) {
            // SAFETY: points to the box that the watch keeps for as long as it listens.
            let tell = unsafe { &*tell.cast::<Box<Tell>>() };
            tell(record);
        }
    }
    0
}

impl RecordWatch {
    pub fn new(tell: impl Fn(Record) + Send + Sync + 'static) -> Option<Self> {
        let tell: Box<Box<Tell>> = Box::new(Box::new(tell));
        let ask = wide(&question(None));
        // SAFETY: the text lives through the call, and the box for as long as the subscription.
        let listening = unsafe {
            EvtSubscribe(
                0,
                std::ptr::null_mut(),
                std::ptr::null(),
                ask.as_ptr(),
                0,
                (&raw const *tell).cast(),
                Some(happened),
                EvtSubscribeToFutureEvents | EvtSubscribeTolerateQueryErrors,
            )
        };
        (listening != 0).then(|| RecordWatch {
            _listening: Handle(listening),
            _tell: tell,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gives_out_its_records() {
        let started = std::time::Instant::now();
        let all = records(30 * 86_400);
        println!("{} records in {:?}", all.len(), started.elapsed());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_secs();
        for line in headroom_core::records::summary(&all, now) {
            println!("{}: {}\n    {}", line.name, line.value, line.text);
        }
        for case in headroom_core::cases::cases(&all, now) {
            println!("{case:?}");
        }
        assert!(all.iter().all(|r| r.at <= now && r.at + 31 * 86_400 > now));
    }

    #[test]
    fn windows_tells_what_came_and_when_it_was_on() {
        let started = std::time::Instant::now();
        let past = past().expect("the record may be read");
        let updates = past.marks.iter().filter(|m| m.update.is_some()).count();
        println!(
            "{} marks, {updates} updates in {:?}",
            past.marks.len(),
            started.elapsed()
        );
        assert!(!past.marks.is_empty(), "this laptop is on");
        assert!(past.since.is_some());
    }

    #[test]
    fn windows_accepts_the_question_for_what_is_to_come() {
        assert!(RecordWatch::new(|_| {}).is_some());
    }
}
