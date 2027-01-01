//! Jobs that take a moment: old files, startup apps, and what History shows about them.
//! Each runs on its own thread, one after the other.

use crate::{keeper::now, settings};
use headroom_core::{
    clean::{DAYS_HELD, Skip, files_text},
    size_text,
    startup::{self, Book, Item, note},
};
use headroom_store::{Held, HeldState, Store};
use headroom_win::{Found, StartupNotes};
use std::{
    fs, io,
    path::PathBuf,
    sync::{Mutex, atomic::AtomicBool},
};

/// Which list an undo is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Calm,
    Startup,
    Files,
    Power,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Calm, Kind::Startup, Kind::Files, Kind::Power];
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// At the start: puts the records right and deletes what has waited long enough.
    Begin,
    Look,
    Move(Vec<Found>),
    /// Looks and moves in one go, without anyone watching.
    Tidy,
    /// Opens apps that wait for a quieter moment after signing in.
    StartLater(Vec<Item>),
    /// All held files, or those of one click.
    PutBack(Option<i64>),
    Destroy,
    List,
    /// Looks at the places that Task Manager does not show. True checks the signatures too, which takes longer.
    Hidden(bool),
    Turn(Item, bool),
    UndoSwitch(i64),
    UndoAll,
    /// Deletes the lines under Changes made about finished changes. Open ones stay, so they can still be undone.
    Forget,
}

/// One line for History.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub batch: i64,
    pub at: u64,
    pub name: String,
    pub what: String,
    pub word: &'static str,
    pub note: String,
    pub active: bool,
    pub good: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    pub found: Option<(Vec<Found>, Vec<Skip>)>,
    pub items: Option<Vec<Item>>,
    pub hidden: Option<headroom_win::Hidden>,
    /// Services of other makers that run now, by maker.
    pub teams: Option<Vec<headroom_core::services::Team>>,
    pub signin: Option<headroom_core::signin::Told>,
    pub said: Option<String>,
    /// Finished changes are not in the store any more.
    pub forgot: bool,
    pub lines: Vec<Line>,
    /// Number and size of the files that wait.
    pub held: (usize, u64),
}

/// Two jobs must never work on the same records.
static ONE: Mutex<()> = Mutex::new(());

fn hold() -> io::Result<PathBuf> {
    let folder = settings::folder().ok_or_else(|| io::Error::other("no settings folder"))?;
    let folder = folder.join("held");
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

fn store() -> io::Result<Store> {
    let folder = settings::folder().ok_or_else(|| io::Error::other("no settings folder"))?;
    Ok(Store::open(&folder.join("journal.db"))?.0)
}

/// The times after signing in, compared around the switches that still hold.
fn signin(store: &Store) -> io::Result<headroom_core::signin::Told> {
    let turned: Vec<_> = { store.switches()?.into_iter() }
        .filter(|s| s.state == startup::State::Active)
        .map(|s| headroom_core::signin::Turned {
            at: s.at,
            on: startup::is_on(Some(&s.new)),
            name: s.name,
        })
        .collect();
    let numbers = store.numbers(headroom_core::signin::KIND)?;
    Ok(headroom_core::signin::told(&numbers, &turned))
}

fn waiting(store: &Store) -> io::Result<Vec<Held>> {
    let mut list = store.held()?;
    list.retain(|f| f.state == HeldState::Held);
    Ok(list)
}

/// After a power cut only the holding folder knows which planned files were really moved.
fn settle(store: &mut Store) -> io::Result<()> {
    let hold = hold()?;
    let planned: Vec<_> = store
        .held()?
        .iter()
        .filter(|f| f.state == HeldState::Planned)
        .map(|f| {
            let there = hold.join(f.id.to_string()).exists();
            (f.id, there.then_some(HeldState::Held))
        })
        .collect();
    if planned.is_empty() {
        return Ok(());
    }
    store.mark_held(&planned)
}

fn begin(store: &mut Store) -> io::Result<()> {
    settle(store)?;
    store.count_day(now())?;
    let hold = hold()?;
    let due = waiting(store)?.into_iter().filter(|f| f.days >= DAYS_HELD);
    let gone = delete(due.collect(), &hold);
    store.mark_held(&gone)
}

fn delete(files: Vec<Held>, hold: &std::path::Path) -> Vec<(i64, Option<HeldState>)> {
    let done = files.iter().filter(|f| {
        let file = hold.join(f.id.to_string());
        // One that vanished is gone too.
        headroom_win::destroy(&file).is_ok() || !file.exists()
    });
    done.map(|f| (f.id, Some(HeldState::Gone))).collect()
}

fn move_files(store: &mut Store, found: &[Found]) -> io::Result<String> {
    if headroom_win::elevated() {
        return Ok("Nothing was moved. Headroom runs as administrator, and then it does not touch files. Start it normally.".into());
    }
    let hold = hold()?;
    settle(store)?;
    let time = now();
    let mut files: Vec<Held> = found
        .iter()
        .map(|f| Held {
            id: 0,
            batch: 0,
            at: time,
            from: f.full().to_string_lossy().into(),
            size: f.facts.size,
            state: HeldState::Planned,
            days: 0,
            counted: time,
        })
        .collect();
    store.plan_held(&mut files)?;
    let mut marks = Vec::new();
    let (mut count, mut size) = (0, 0);
    for (found, file) in found.iter().zip(&files) {
        let moved = headroom_win::take(found, &hold.join(file.id.to_string()), time).is_ok();
        if moved {
            count += 1;
            size += file.size;
        }
        marks.push((file.id, moved.then_some(HeldState::Held)));
    }
    store.mark_held(&marks)?;
    let stayed = found.len() - count;
    let mut said = format!("Moved {}, {}.", files_text(count), size_text(size));
    if stayed > 0 {
        said += &format!(" {} stayed, because something changed.", files_text(stayed));
    }
    Ok(said)
}

/// Returns how many came back and how many did not.
fn put_back(store: &mut Store, which: impl Fn(&Held) -> bool) -> io::Result<(usize, usize)> {
    settle(store)?;
    let hold = hold()?;
    let (mut marks, mut back, mut stuck) = (Vec::new(), 0, 0);
    for file in waiting(store)?.iter().filter(|f| which(f)) {
        let held = hold.join(file.id.to_string());
        if headroom_win::put_back(&held, &PathBuf::from(&file.from)).is_ok() {
            back += 1;
            marks.push((file.id, Some(HeldState::Back)));
        } else if !held.exists() {
            marks.push((file.id, Some(HeldState::Gone)));
        } else {
            stuck += 1;
        }
    }
    store.mark_held(&marks)?;
    Ok((back, stuck))
}

fn back_text((back, stuck): (usize, usize)) -> String {
    let mut said = format!("{} went back.", files_text(back));
    if stuck > 0 {
        said += &format!(
            " {} could not, often because a new file has that name. They are still kept.",
            files_text(stuck)
        );
    }
    said
}

fn undo_switches(store: &mut Store, id: Option<i64>) -> io::Result<usize> {
    startup::undo(store, &StartupNotes, now(), |s| {
        id.is_none_or(|id| s.id == id)
    })
}

fn lines(store: &Store) -> io::Result<Vec<Line>> {
    let mut lines: Vec<Line> = store
        .switches()?
        .into_iter()
        .map(|s| Line {
            kind: Kind::Startup,
            batch: s.id,
            at: s.at,
            what: if startup::is_on(Some(&s.new)) {
                "Starts with Windows again".into()
            } else {
                "Does not start with Windows any more".into()
            },
            name: s.name,
            word: match s.state {
                startup::State::Planned | startup::State::Active => "In effect",
                startup::State::Undone => "Undone",
                startup::State::Kept => "Changed elsewhere",
                startup::State::Failed => "Did not work",
            },
            note: String::new(),
            active: s.state.open(),
            good: s.state != startup::State::Failed,
        })
        .collect();
    let mut batches: Vec<Vec<Held>> = Vec::new();
    for file in store.held()? {
        match batches.last_mut() {
            Some(last) if last[0].batch == file.batch => last.push(file),
            _ => batches.push(vec![file]),
        }
    }
    for files in batches {
        let held = |f: &&Held| f.state == HeldState::Held;
        let left = files
            .iter()
            .filter(held)
            .map(|f| DAYS_HELD.saturating_sub(f.days));
        let left = left.min();
        lines.push(Line {
            kind: Kind::Files,
            batch: files[0].batch,
            at: files[0].at,
            name: "Old temporary files".into(),
            what: format!(
                "Moved {}, {}",
                files_text(files.len()),
                size_text(files.iter().map(|f| f.size).sum())
            ),
            word: if left.is_some() {
                "Kept for now"
            } else if files.iter().any(|f| f.state == HeldState::Back) {
                "Put back"
            } else {
                "Deleted"
            },
            note: left.map_or_else(String::new, |days| {
                format!(
                    "Deleted for good after {days} more {} with Headroom running.",
                    if days == 1 { "day" } else { "days" }
                )
            }),
            active: left.is_some(),
            good: true,
        });
    }
    Ok(lines)
}

fn work(job: Job, stop: &AtomicBool, news: &mut News) -> io::Result<()> {
    let mut store = store()?;
    match job {
        Job::Begin => begin(&mut store)?,
        Job::Look => {
            let places = headroom_win::clean_places();
            news.found = Some(headroom_win::scan(&places, now(), stop));
        }
        Job::Tidy => {
            let (found, _) = headroom_win::scan(&headroom_win::clean_places(), now(), stop);
            if !found.is_empty() {
                // History tells about it. Nobody is there to read a message.
                move_files(&mut store, &found)?;
            }
        }
        Job::StartLater(items) => {
            for item in items {
                // One that cannot start is shown as missing in the list.
                let _ = headroom_win::start_item(item.place, &item.key);
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        }
        Job::Move(found) => news.said = Some(move_files(&mut store, &found)?),
        Job::PutBack(batch) => {
            let done = put_back(&mut store, |f| batch.is_none_or(|b| f.batch == b))?;
            news.said = Some(back_text(done));
        }
        Job::Destroy => {
            settle(&mut store)?;
            let all = waiting(&store)?;
            let count = all.len();
            let gone = delete(all, &hold()?);
            store.mark_held(&gone)?;
            news.said = Some(if gone.len() == count {
                format!("{} deleted for good.", files_text(count))
            } else {
                format!(
                    "{} could not be deleted. Try again later.",
                    files_text(count - gone.len())
                )
            });
        }
        Job::List => {
            news.items = Some(headroom_win::startup_items());
            news.signin = Some(signin(&store)?);
            news.teams = headroom_win::services().map(|all| headroom_core::services::teams(&all));
        }
        // Done before the others had to wait.
        Job::Hidden(_) => {}
        Job::Turn(item, on) if item.place == startup::Place::Hidden => {
            let Some(new) = headroom_win::hidden_note(&item.key, on)? else {
                news.said = Some("It is not there any more.".into());
                return Ok(());
            };
            let worked = startup::turn(&mut store, &StartupNotes, &item, new, now())?;
            news.said = Some(match (worked, on) {
                (true, false) => format!(
                    "{} does not start by itself any more. Changes made can put it back.",
                    item.name
                ),
                (true, true) => format!("{} starts by itself again.", item.name),
                (false, _) => format!("Windows did not allow it. {} is as it was.", item.name),
            });
            news.hidden = Some(headroom_win::hidden(true));
        }
        Job::Turn(item, on) => {
            // A task has no time beside its switch.
            let time = if item.place == startup::Place::Task {
                0
            } else {
                headroom_win::now_in_windows_time()
            };
            let new = note(on, time);
            let worked = startup::turn(&mut store, &StartupNotes, &item, new, now())?;
            news.said = Some(match (worked, on) {
                (true, false) => format!(
                    "{} will not start with Windows. It still works when you open it.",
                    item.name
                ),
                (true, true) => format!("{} will start with Windows.", item.name),
                (false, _) => format!("Windows did not allow it. {} is as it was.", item.name),
            });
            news.items = Some(headroom_win::startup_items());
        }
        Job::UndoSwitch(id) => {
            let left = undo_switches(&mut store, Some(id))?;
            news.said = Some(
                if left == 0 {
                    "Undone."
                } else {
                    "Windows did not allow it. Try again."
                }
                .into(),
            );
            news.items = Some(headroom_win::startup_items());
        }
        Job::Forget => {
            // Everything finished before a day that never comes.
            store.tidy(u64::MAX / 4)?;
            news.forgot = true;
            news.said =
                Some("The finished history is deleted. What can still be undone is kept.".into());
        }
        Job::UndoAll => {
            let had = !store.open_switches()?.is_empty();
            let switches = undo_switches(&mut store, None)?;
            let (back, stuck) = put_back(&mut store, |_| true)?;
            if had || back + stuck > 0 {
                news.said = Some(if switches + stuck == 0 {
                    "Everything Headroom changed is back to how it was.".into()
                } else {
                    "Not everything could be undone. What is left is still listed under Changes made."
                        .into()
                });
            }
            news.items = Some(headroom_win::startup_items());
        }
    }
    Ok(())
}

pub fn run(job: Job, stop: &AtomicBool) -> News {
    let mut news = News::default();
    // Only reads, and takes some seconds. Nothing else has to wait for it.
    if let Job::Hidden(deep) = &job {
        news.hidden = Some(headroom_win::hidden(*deep));
    }
    let _one = ONE.lock();
    if let Err(error) = work(job, stop, &mut news) {
        news.said = Some(format!("That did not work. {error}"));
    }
    if let Ok(store) = store() {
        news.lines = lines(&store).unwrap_or_default();
        let waiting = waiting(&store).unwrap_or_default();
        news.held = (waiting.len(), waiting.iter().map(|f| f.size).sum());
    }
    news
}

/// Undoes startup switches and puts held files back. For uninstalling and `--restore`.
/// Returns how many things went back, and how many did not.
pub fn restore() -> io::Result<(usize, usize)> {
    let _one = ONE.lock();
    let folder = settings::folder().ok_or_else(|| io::Error::other("no settings folder"))?;
    if !folder.join("journal.db").exists() {
        return Ok((0, 0));
    }
    let mut store = store()?;
    let open = store.open_switches()?.len();
    let stuck = undo_switches(&mut store, None)?;
    let (back, left) = put_back(&mut store, |_| true)?;
    Ok((open - stuck + back, stuck + left))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A power cut between writing down and moving, and between moving and writing that down.
    #[test]
    fn after_a_power_cut_the_folder_tells_what_was_moved() {
        let mut store = store().expect("opens");
        let from = settings::folder()
            .expect("folder")
            .join("from")
            .join("a.tmp");
        let file = Held {
            id: 0,
            batch: 0,
            at: now(),
            from: from.to_string_lossy().into(),
            size: 4,
            state: HeldState::Planned,
            days: 0,
            counted: now(),
        };
        let mut files = [file.clone(), file];
        store.plan_held(&mut files).expect("plans");
        let moved = hold().expect("folder").join(files[0].id.to_string());
        fs::write(&moved, "text").expect("written");
        drop(store);

        let stop = AtomicBool::new(false);
        let news = run(Job::Begin, &stop);
        assert_eq!(news.held, (1, 4), "the other one never moved");
        let line = news
            .lines
            .iter()
            .find(|l| l.kind == Kind::Files)
            .expect("a line");
        assert!(line.active && line.note.contains("7 more days"), "{line:?}");
        let news = run(Job::PutBack(Some(line.batch)), &stop);
        assert_eq!(news.held, (0, 0), "{news:?}");
        assert_eq!(fs::read_to_string(&from).expect("read"), "text");
        assert!(!moved.exists());
        let news = run(Job::Forget, &stop);
        assert!(news.forgot && news.lines.is_empty(), "{news:?}");
        fs::remove_file(from).expect("removed");
    }
}
