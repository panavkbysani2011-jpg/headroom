//! Apps that start together with Windows, and switching them the way Task Manager does.
//!
//! Windows keeps a note of 12 bytes beside each entry. An odd first number means off. The entry itself is
//! never touched, so an app that is switched off is not damaged and can always be switched on again.

use std::io;

/// Where an entry is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Run entries of this person.
    Mine,
    /// Shortcuts in the startup folder of this person.
    Folder,
    /// For everyone on this laptop. Changing it needs an administrator.
    Everyone,
    /// From the Microsoft Store. Windows only lets its own Settings change these.
    Store,
    /// A planned task of Windows that runs at sign-in or at the start. The key is its whole path.
    Task,
    /// The same, but an administrator set it up.
    LockedTask,
    /// One of the few places beside these that belong to this person alone. The key is the place and the name in it.
    Hidden,
}

impl Place {
    pub const CHANGEABLE: [Place; 4] = [Place::Mine, Place::Folder, Place::Task, Place::Hidden];
    /// Headroom can open these later by itself.
    pub const CAN_WAIT: [Place; 2] = [Place::Mine, Place::Folder];

    pub fn word(self) -> &'static str {
        match self {
            Place::Mine => "mine",
            Place::Folder => "folder",
            Place::Everyone => "everyone",
            Place::Store => "store",
            Place::Task => "task",
            Place::LockedTask => "lockedtask",
            Place::Hidden => "hidden",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub place: Place,
    /// The name Windows uses for the entry.
    pub key: String,
    /// The name to show.
    pub name: String,
    /// The plain name of its program, empty if Windows does not say it.
    pub app: String,
    /// Who made it, if the program file says so.
    pub maker: String,
    pub on: bool,
    /// The program is not there any more.
    pub missing: bool,
}

/// No note means on.
pub fn is_on(note: Option<&[u8]>) -> bool {
    note.and_then(|bytes| bytes.first())
        .is_none_or(|first| first % 2 == 0)
}

/// The note Task Manager would write. `time` is in Windows' own counting.
pub fn note(on: bool, time: u64) -> Vec<u8> {
    let mut bytes = vec![if on { 2 } else { 3 }, 0, 0, 0];
    bytes.extend(if on { 0 } else { time }.to_le_bytes());
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Planned,
    Active,
    Undone,
    /// Something else changed it since, so it was left.
    Kept,
    Failed,
}

impl State {
    pub const ALL: [State; 5] = [
        State::Planned,
        State::Active,
        State::Undone,
        State::Kept,
        State::Failed,
    ];

    pub fn word(self) -> &'static str {
        match self {
            State::Planned => "planned",
            State::Active => "active",
            State::Undone => "undone",
            State::Kept => "kept",
            State::Failed => "failed",
        }
    }

    pub fn open(self) -> bool {
        matches!(self, State::Planned | State::Active)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    /// Given by the book.
    pub id: i64,
    pub at: u64,
    pub place: Place,
    pub key: String,
    pub name: String,
    pub old: Option<Vec<u8>>,
    pub new: Vec<u8>,
    pub state: State,
}

/// The notes Windows keeps.
pub trait Notes {
    fn read(&self, place: Place, key: &str) -> io::Result<Option<Vec<u8>>>;
    /// `None` removes the note.
    fn write(&self, place: Place, key: &str, note: Option<&[u8]>) -> io::Result<()>;
}

/// Kept on the drive. When `plan_switch` returns, the switch must survive a power cut.
pub trait Book {
    fn plan_switch(&mut self, switch: &mut Switch) -> io::Result<()>;
    fn mark_switch(&mut self, id: i64, state: State, now: u64) -> io::Result<()>;
    /// Oldest first.
    fn open_switches(&self) -> io::Result<Vec<Switch>>;
}

/// Switches one app on or off. True if it worked.
pub fn turn(
    book: &mut impl Book,
    notes: &impl Notes,
    item: &Item,
    new: Vec<u8>,
    now: u64,
) -> io::Result<bool> {
    if !Place::CHANGEABLE.contains(&item.place) {
        return Ok(false);
    }
    // No old value, no change.
    let old = notes.read(item.place, &item.key)?;
    if is_on(old.as_deref()) == is_on(Some(&new)) {
        return Ok(true);
    }
    // Switching back what Headroom switched is an undo, which leaves the exact old note.
    let earlier = book
        .open_switches()?
        .into_iter()
        .rev()
        .find(|s| (s.place, &s.key) == (item.place, &item.key) && old.as_ref() == Some(&s.new));
    if let Some(earlier) = earlier
        && is_on(earlier.old.as_deref()) == is_on(Some(&new))
    {
        return Ok(undo(book, notes, now, |s| s.id == earlier.id)? == 0);
    }
    let mut switch = Switch {
        id: 0,
        at: now,
        place: item.place,
        key: item.key.clone(),
        name: item.name.clone(),
        old,
        new,
        state: State::Planned,
    };
    book.plan_switch(&mut switch)?;
    // Reading back decides, not the answer.
    let _ = notes.write(switch.place, &switch.key, Some(&switch.new));
    let worked = notes.read(switch.place, &switch.key)?.as_ref() == Some(&switch.new);
    let state = if worked { State::Active } else { State::Failed };
    book.mark_switch(switch.id, state, now)?;
    Ok(worked)
}

/// Undoes the open switches that `which` picks. Safe to do twice. Returns how many could not be undone.
pub fn undo(
    book: &mut impl Book,
    notes: &impl Notes,
    now: u64,
    which: impl Fn(&Switch) -> bool,
) -> io::Result<usize> {
    let mut left = 0;
    // Newest first, so two switches of one app unwind in the right order.
    for switch in book.open_switches()?.iter().rev().filter(|s| which(s)) {
        let read = || notes.read(switch.place, &switch.key);
        let state = match read() {
            Ok(found) if found == switch.old => Some(State::Undone),
            Ok(found) if found.as_ref() == Some(&switch.new) => {
                let _ = notes.write(switch.place, &switch.key, switch.old.as_deref());
                read()
                    .is_ok_and(|n| n == switch.old)
                    .then_some(State::Undone)
            }
            Ok(_) => Some(State::Kept),
            Err(_) => None,
        };
        match state {
            Some(state) => book.mark_switch(switch.id, state, now)?,
            None => left += 1,
        }
    }
    Ok(left)
}

/// "5319275A.WhatsAppDesktop_cv1g1gvanyjgm" becomes "WhatsAppDesktop".
pub fn store_name(package: &str) -> String {
    let name = package.split('_').next().unwrap_or(package);
    name.rsplit('.').next().unwrap_or(name).to_string()
}

/// The program in a start command: `"C:\a b\c.exe" --quiet` or `C:\a b\c.exe /x`.
pub fn program(command: &str) -> &str {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    // Not `to_lowercase`, which can change the length of the text.
    let end = command.to_ascii_lowercase().find(".exe");
    end.map_or(command, |at| &command[..at + 4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    #[derive(Default, Clone)]
    struct Fake {
        notes: RefCell<BTreeMap<String, Vec<u8>>>,
        drive: RefCell<Vec<Switch>>,
        steps: Cell<usize>,
        power: Cell<Option<usize>>,
        refuses: Cell<bool>,
    }

    impl Fake {
        fn step(&self) {
            if self.power.get() == Some(self.steps.get()) {
                std::panic::resume_unwind(Box::new(()));
            }
            self.steps.set(self.steps.get() + 1);
        }
    }

    impl Notes for &Fake {
        fn read(&self, _: Place, key: &str) -> io::Result<Option<Vec<u8>>> {
            Ok(self.notes.borrow().get(key).cloned())
        }
        fn write(&self, _: Place, key: &str, note: Option<&[u8]>) -> io::Result<()> {
            self.step();
            if self.refuses.get() {
                return Err(io::Error::other("refused"));
            }
            match note {
                Some(note) => self.notes.borrow_mut().insert(key.into(), note.into()),
                None => self.notes.borrow_mut().remove(key),
            };
            Ok(())
        }
    }

    impl Book for &Fake {
        fn plan_switch(&mut self, switch: &mut Switch) -> io::Result<()> {
            self.step();
            let mut drive = self.drive.borrow_mut();
            switch.id = drive.len() as i64;
            drive.push(switch.clone());
            Ok(())
        }
        fn mark_switch(&mut self, id: i64, state: State, _: u64) -> io::Result<()> {
            self.step();
            self.drive.borrow_mut()[id as usize].state = state;
            Ok(())
        }
        fn open_switches(&self) -> io::Result<Vec<Switch>> {
            let drive = self.drive.borrow();
            Ok(drive.iter().filter(|s| s.state.open()).cloned().collect())
        }
    }

    fn item(key: &str) -> Item {
        Item {
            place: Place::Mine,
            key: key.into(),
            name: key.into(),
            app: String::new(),
            maker: String::new(),
            on: true,
            missing: false,
        }
    }

    #[test]
    fn reads_the_notes_found_on_a_real_laptop() {
        let off = [3, 0, 0, 0, 0xd2, 0x0f, 0x0c, 0xe3, 0x1e, 0xb4, 0xdb, 0x01];
        assert!(!is_on(Some(&off)));
        assert!(!is_on(Some(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(is_on(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(is_on(Some(&[6])) && is_on(None) && is_on(Some(&[])));
        assert_eq!(note(false, 0x01dbb41ee30c0fd2), off);
        assert_eq!(note(true, 9), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_power_cut_at_any_step_can_still_be_undone() {
        for old in [None, Some(note(true, 0)), Some(vec![6, 1, 2])] {
            let mut cuts = 0;
            loop {
                let fake = Fake::default();
                if let Some(old) = &old {
                    fake.notes.borrow_mut().insert("a".into(), old.clone());
                }
                let start = fake.notes.borrow().clone();
                fake.power.set(Some(cuts));
                let work = || {
                    assert!(
                        turn(&mut &fake, &&fake, &item("a"), note(false, 7), 1).expect("turns")
                    );
                    undo(&mut &fake, &&fake, 2, |_| true).expect("undoes");
                };
                let whole = catch_unwind(AssertUnwindSafe(work)).is_ok();
                fake.power.set(None);
                assert_eq!(undo(&mut &fake, &&fake, 3, |_| true).expect("undoes"), 0);
                assert_eq!(*fake.notes.borrow(), start, "cut {cuts}");
                if whole {
                    break;
                }
                cuts += 1;
            }
            assert_eq!(cuts, 5);
        }
    }

    #[test]
    fn switching_back_leaves_no_trace() {
        let fake = Fake::default();
        assert!(turn(&mut &fake, &&fake, &item("a"), note(false, 7), 1).expect("turns"));
        assert!(turn(&mut &fake, &&fake, &item("a"), note(true, 0), 2).expect("turns"));
        assert!(fake.notes.borrow().is_empty());
        assert_eq!(fake.drive.borrow().len(), 1);
        assert_eq!(fake.drive.borrow()[0].state, State::Undone);
    }

    #[test]
    fn what_someone_else_changed_is_left() {
        let fake = Fake::default();
        turn(&mut &fake, &&fake, &item("a"), note(false, 7), 1).expect("turns");
        let theirs = note(false, 99);
        fake.notes.borrow_mut().insert("a".into(), theirs.clone());
        assert_eq!(undo(&mut &fake, &&fake, 2, |_| true).expect("undoes"), 0);
        assert_eq!(fake.notes.borrow()["a"], theirs);
        assert_eq!(fake.drive.borrow()[0].state, State::Kept);
    }

    #[test]
    fn refusals_are_told_and_locked_places_are_never_tried() {
        let fake = Fake::default();
        fake.refuses.set(true);
        assert!(!turn(&mut &fake, &&fake, &item("a"), note(false, 7), 1).expect("answers"));
        assert_eq!(fake.drive.borrow()[0].state, State::Failed);
        for place in [Place::Everyone, Place::Store] {
            let item = Item { place, ..item("b") };
            assert!(!turn(&mut &fake, &&fake, &item, note(false, 7), 1).expect("answers"));
        }
        assert_eq!(fake.drive.borrow().len(), 1);
    }

    #[test]
    fn names_and_programs_are_found() {
        assert_eq!(
            store_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
            "WhatsAppDesktop"
        );
        assert_eq!(store_name("MSTeams_8wekyb3d8bbwe"), "MSTeams");
        assert_eq!(program(r#""C:\a b\c.exe" --quiet"#), r"C:\a b\c.exe");
        assert_eq!(program(r"C:\a b\c.EXE /x"), r"C:\a b\c.EXE");
        assert_eq!(program("tool"), "tool");
        assert_eq!(program("\""), "");
    }
}
