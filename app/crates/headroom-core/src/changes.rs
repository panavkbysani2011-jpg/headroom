//! Every change Headroom makes: written down first, then made, then looked at again, and always undoable.

use crate::guard::Part;
use std::io;

/// How hard Windows lets a process work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// A Windows priority class.
    pub priority: u32,
    /// Power throttling ("efficiency mode"): which parts are set, and to what.
    pub throttle: (u32, u32),
    /// Whose turn it is at the drive: 2 is usual, 1 lets others go first.
    pub drive: u32,
    /// Whose memory Windows takes first when it runs short: 5 is usual, 1 goes first.
    pub memory: u32,
}

impl Speed {
    /// Other apps go first at the processor, at the drive and in memory.
    pub const CALM: Speed = Speed {
        priority: 0x40,
        throttle: (1, 1),
        drive: 1,
        memory: 1,
    };

    /// This speed made calm. What is already lower stays, and so does a turn at the drive that is higher than
    /// usual: Windows would not let us give that back.
    pub fn calmer(self) -> Speed {
        Speed {
            drive: if self.drive > 2 {
                self.drive
            } else {
                self.drive.min(Speed::CALM.drive)
            },
            memory: self.memory.min(Speed::CALM.memory),
            ..Speed::CALM
        }
    }

    /// This speed for an app in the background that has a window. It works economically and gives its memory earlier, but it
    /// keeps its turn at the processor and the drive. Measured with a busy processor: one step behind, a window answers
    /// after 2.6 seconds, this way after 0.03, and the app in front gains the same.
    pub fn easier(self) -> Speed {
        Speed {
            priority: if matches!(self.priority, ABOVE | HIGH) {
                USUAL
            } else {
                self.priority
            },
            throttle: (1, 1),
            memory: self.memory.min(3),
            ..self
        }
    }

    /// This speed for the app that the person uses while the laptop is under pressure: one step before the others at the
    /// processor, and never held back to save power. An app that chose another priority itself keeps it.
    pub fn first(self) -> Speed {
        if self.priority == USUAL {
            Speed {
                priority: ABOVE,
                throttle: (1, 0),
                ..self
            }
        } else {
            self
        }
    }

    /// This speed in the economical way of the processor. It keeps its place in the line.
    pub fn saving(self) -> Speed {
        Speed {
            throttle: (1, 1),
            ..self
        }
    }

    /// What to set to undo `old` to `new`. Only what is still ours goes back,
    /// so a change made by the person or another program since then is kept.
    fn back(self, old: Speed, new: Speed) -> Speed {
        fn one<T: PartialEq>(now: T, old: T, new: T) -> T {
            if now == new { old } else { now }
        }
        Speed {
            priority: one(self.priority, old.priority, new.priority),
            throttle: one(self.throttle, old.throttle, new.throttle),
            drive: one(self.drive, old.drive, new.drive),
            memory: one(self.memory, old.memory, new.memory),
        }
    }
}

/// Priority classes of Windows.
const USUAL: u32 = 0x20;
const ABOVE: u32 = 0x8000;
const HIGH: u32 = 0x80;

/// What was done to a process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Others go first.
    #[default]
    Calm,
    /// Stands still. Everything it holds stays where it is, and it goes on where it stopped.
    Pause,
    /// Goes before the others.
    First,
    /// Runs in the economical way of the processor while the charger is out.
    Save,
    /// Waits a little. For apps with a window, which must still answer.
    Ease,
}

impl How {
    /// The list of changes on the drive keeps the place in this list, so new ones only come at the end.
    pub const ALL: [How; 5] = [How::Calm, How::Pause, How::First, How::Save, How::Ease];

    /// It is behind the others or stands still, so Headroom could be the reason if it does not answer.
    pub fn holds_back(self) -> bool {
        matches!(self, How::Calm | How::Pause | How::Ease)
    }

    fn speed(self, old: Speed) -> Speed {
        match self {
            How::Calm | How::Pause => old.calmer(),
            How::First => old.first(),
            How::Save => old.saving(),
            How::Ease => old.easier(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Written down, and perhaps made. Treated as made until proven otherwise.
    Planned,
    Active,
    Undone,
    /// Undone, except for what something else had changed since.
    Kept,
    /// The app closed, which ends the change by itself.
    Closed,
    /// Windows refused, and nothing stayed changed.
    Failed,
}

impl State {
    pub const ALL: [State; 6] = [
        State::Planned,
        State::Active,
        State::Undone,
        State::Kept,
        State::Closed,
        State::Failed,
    ];

    pub fn open(self) -> bool {
        matches!(self, State::Planned | State::Active)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Given by the journal.
    pub id: i64,
    /// Changes made by one click share this.
    pub batch: i64,
    /// Seconds since 1970.
    pub at: u64,
    pub ended: Option<u64>,
    pub app: String,
    pub pid: u32,
    pub started: u64,
    pub old: Speed,
    pub new: Speed,
    pub how: How,
    pub state: State,
}

/// The part of Windows that changes things. `Ok(None)` means this very process no longer runs.
pub trait Laptop {
    fn speed(&self, pid: u32, started: u64) -> io::Result<Option<Speed>>;
    fn set_speed(&self, pid: u32, started: u64, speed: Speed) -> io::Result<Option<()>>;
    /// Lets every thread of the process stand still, or go on.
    fn pause(&self, pid: u32, started: u64, stand: bool) -> io::Result<Option<()>>;
    /// For each process: number and start of everything it started, directly or not, at or after `since` (seconds since
    /// 1970). A process is its number, its start and `since`. Has to work after the process itself has ended.
    /// All at once, because looking through every process of the laptop costs far more than the rest.
    fn children(&self, of: &[(u32, u64, u64)]) -> io::Result<Vec<Vec<(u32, u64)>>>;
}

/// Kept on the drive. When `plan` returns, the changes must survive a power cut.
pub trait Journal {
    /// Fills in `id` and `batch`.
    fn plan(&mut self, changes: &mut [Change]) -> io::Result<()>;
    fn mark(&mut self, states: &[(i64, State)], now: u64) -> io::Result<()>;
    fn open(&self) -> io::Result<Vec<Change>>;
}

/// Calms every part of an app, lets it stand still, or lets it go first. Returns how many parts were changed.
/// An error means that nothing was changed, or that the journal still knows what was.
pub fn change(
    journal: &mut impl Journal,
    laptop: &impl Laptop,
    parts: &[Part],
    now: u64,
    how: How,
) -> io::Result<usize> {
    let mut changes = Vec::new();
    for part in parts {
        // No old value, no change.
        let Ok(Some(old)) = laptop.speed(part.pid, part.started) else {
            continue;
        };
        let new = how.speed(old);
        if old != new || how == How::Pause {
            changes.push(Change {
                id: 0,
                batch: 0,
                at: now,
                ended: None,
                app: part.app.clone(),
                pid: part.pid,
                started: part.started,
                old,
                new,
                how,
                state: State::Planned,
            });
        }
    }
    if changes.is_empty() {
        return Ok(0);
    }
    journal.plan(&mut changes)?;
    let mut states = Vec::new();
    for change in &changes {
        // An error here can still have changed half of it, so reading back decides, not the answer.
        let _ = laptop.set_speed(change.pid, change.started, change.new);
        let stands = how != How::Pause
            || matches!(laptop.pause(change.pid, change.started, true), Ok(Some(())));
        let state = match laptop.speed(change.pid, change.started) {
            Ok(Some(speed)) if speed == change.new && stands => State::Active,
            Ok(None) => State::Closed,
            _ => match put_back(laptop, change) {
                Some(State::Undone | State::Kept) => State::Failed,
                Some(state) => state,
                // Still open, so it is tried again later.
                None => continue,
            },
        };
        states.push((change.id, state));
    }
    journal.mark(&states, now)?;
    Ok(states.iter().filter(|(_, s)| *s == State::Active).count())
}

/// Others go first from now on.
pub fn calm(
    journal: &mut impl Journal,
    laptop: &impl Laptop,
    parts: &[Part],
    now: u64,
) -> io::Result<usize> {
    change(journal, laptop, parts, now, How::Calm)
}

/// Safe to do twice. `None` means it did not work and has to be tried again.
fn put_back(laptop: &impl Laptop, change: &Change) -> Option<State> {
    // Windows does not say whether a process stands still, so it is told to go on in any case. One that runs does not
    // notice that. This comes first: whatever else goes wrong, nothing may stay asleep.
    if change.how == How::Pause && laptop.pause(change.pid, change.started, false).is_err() {
        return None;
    }
    let speed = |()| laptop.speed(change.pid, change.started);
    let Some(now) = speed(()).ok()? else {
        return Some(State::Closed);
    };
    let wanted = now.back(change.old, change.new);
    if wanted != now {
        let _ = laptop.set_speed(change.pid, change.started, wanted);
        match speed(()).ok()? {
            None => return Some(State::Closed),
            Some(after) if after != wanted => return None,
            Some(_) => {}
        }
    }
    Some(if wanted == change.old {
        State::Undone
    } else {
        State::Kept
    })
}

/// Windows gives a new process the low priority of the one that started it. A browser opened by a
/// calmed app would stay slow for good, so whatever a calmed process started gets the usual priority.
pub fn free_children(laptop: &impl Laptop, changes: &[&Change]) -> Vec<bool> {
    // A higher priority is not handed down.
    let mine = |c: &&&Change| c.old.priority != c.new.priority && c.how != How::First;
    let roots: Vec<_> = changes
        .iter()
        .filter(mine)
        .map(|c| (c.pid, c.started, c.at))
        .collect();
    if roots.is_empty() {
        return vec![true; changes.len()];
    }
    let Ok(families) = laptop.children(&roots) else {
        return changes.iter().map(|c| !mine(&c)).collect();
    };
    let mut families = families.into_iter();
    let free = |change: &Change, children: Vec<(u32, u64)>| {
        children.into_iter().all(|(pid, started)| {
            // One that cannot be read runs as someone else, and then this one could not have changed it.
            let Ok(Some(speed)) = laptop.speed(pid, started) else {
                return true;
            };
            // Efficiency mode is not handed down, so a program that has it chose it.
            let throttle = speed.throttle;
            let usual = speed.back(change.old, change.new);
            speed.priority != change.new.priority
                || laptop
                    .set_speed(pid, started, Speed { throttle, ..usual })
                    .is_ok()
        })
    };
    changes
        .iter()
        .map(|c| !mine(&c) || free(c, families.next().unwrap_or_default()))
        .collect()
}

/// Undoes the open changes that `which` picks. Returns how many could not be undone yet.
pub fn undo(
    journal: &mut impl Journal,
    laptop: &impl Laptop,
    now: u64,
    which: impl Fn(&Change) -> bool,
) -> io::Result<usize> {
    // Newest first, so two changes to one process unwind in the right order.
    let open = journal.open()?;
    let all: Vec<&Change> = open.iter().rev().filter(|c| which(c)).collect();
    // The processes first, so none can start another slow one after its children were looked at.
    let back: Vec<Option<State>> = all.iter().map(|c| put_back(laptop, c)).collect();
    let free = free_children(laptop, &all);
    let states: Vec<(i64, State)> = all
        .iter()
        .zip(back)
        .zip(free)
        .filter(|(_, free)| *free)
        .filter_map(|((change, state), _)| Some((change.id, state?)))
        .collect();
    let left = all.len() - states.len();
    if !states.is_empty() {
        journal.mark(&states, now)?;
    }
    Ok(left)
}

/// One line on the History page: what one click did to one app.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub batch: i64,
    pub at: u64,
    pub ended: Option<u64>,
    pub app: String,
    pub parts: usize,
    pub how: How,
    /// The most important state of its parts: anything still open counts first.
    pub state: State,
    /// Headroom did it by itself.
    pub auto: bool,
    /// What was measured, and why it ended.
    pub note: String,
}

/// Newest first.
pub fn entries(changes: &[Change]) -> Vec<Entry> {
    let rank = |state| match state {
        State::Planned | State::Active => 0,
        State::Kept => 1,
        State::Undone => 2,
        State::Closed => 3,
        State::Failed => 4,
    };
    let mut list: Vec<Entry> = Vec::new();
    for change in changes {
        if let Some(entry) = list.iter_mut().find(|e| e.batch == change.batch) {
            entry.parts += 1;
            entry.ended = entry.ended.max(change.ended);
            if rank(change.state) < rank(entry.state) {
                entry.state = change.state;
            }
        } else {
            list.push(Entry {
                batch: change.batch,
                at: change.at,
                ended: change.ended,
                app: change.app.clone(),
                parts: 1,
                how: change.how,
                state: change.state,
                auto: false,
                note: String::new(),
            });
        }
    }
    list.sort_by_key(|e| std::cmp::Reverse(e.batch));
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    const NORMAL: Speed = Speed {
        priority: 0x20,
        throttle: (0, 0),
        drive: 2,
        memory: 5,
    };

    /// A made-up laptop with a journal on a "drive". The power goes out before step `power`.
    #[derive(Default)]
    struct Fake {
        processes: RefCell<BTreeMap<u32, Speed>>,
        drive: RefCell<Vec<Change>>,
        steps: Cell<usize>,
        power: Cell<Option<usize>>,
        /// This process refuses every change.
        stubborn: Cell<u32>,
        full_drive: Cell<bool>,
        /// Child and parent.
        family: RefCell<Vec<(u32, u32)>>,
        asleep: RefCell<Vec<u32>>,
    }

    struct PowerCut;

    impl Fake {
        fn step(&self) {
            if self.power.get() == Some(self.steps.get()) {
                std::panic::resume_unwind(Box::new(PowerCut));
            }
            self.steps.set(self.steps.get() + 1);
        }
    }

    impl Laptop for &Fake {
        fn speed(&self, pid: u32, _: u64) -> io::Result<Option<Speed>> {
            Ok(self.processes.borrow().get(&pid).copied())
        }
        /// Windows needs four calls for this, so the power can go out in between.
        fn set_speed(&self, pid: u32, _: u64, speed: Speed) -> io::Result<Option<()>> {
            if self.stubborn.get() == pid {
                return Err(io::Error::other("refused"));
            }
            for quarter in 0..4 {
                self.step();
                let mut all = self.processes.borrow_mut();
                let Some(process) = all.get_mut(&pid) else {
                    return Ok(None);
                };
                match quarter {
                    0 => process.priority = speed.priority,
                    1 => process.throttle = speed.throttle,
                    2 => process.memory = speed.memory,
                    _ => process.drive = speed.drive,
                }
            }
            Ok(Some(()))
        }
        fn pause(&self, pid: u32, _: u64, stand: bool) -> io::Result<Option<()>> {
            self.step();
            if !self.processes.borrow().contains_key(&pid) {
                return Ok(None);
            }
            let mut asleep = self.asleep.borrow_mut();
            asleep.retain(|p| *p != pid);
            if stand {
                asleep.push(pid);
            }
            Ok(Some(()))
        }
        fn children(&self, of: &[(u32, u64, u64)]) -> io::Result<Vec<Vec<(u32, u64)>>> {
            let family = self.family.borrow();
            let mine = |pid: u32| {
                let mine = family.iter().filter(move |(_, parent)| *parent == pid);
                mine.map(|(child, _)| (*child, 1)).collect()
            };
            Ok(of.iter().map(|(pid, _, _)| mine(*pid)).collect())
        }
    }

    impl Fake {
        /// As Windows does it: the priority is passed on, efficiency mode is not.
        fn start_child(&self, pid: u32, parent: u32) {
            let priority = self.processes.borrow()[&parent].priority;
            let speed = Speed { priority, ..NORMAL };
            self.processes.borrow_mut().insert(pid, speed);
            self.family.borrow_mut().push((pid, parent));
        }
    }

    impl Journal for &Fake {
        fn plan(&mut self, changes: &mut [Change]) -> io::Result<()> {
            self.step();
            if self.full_drive.get() {
                return Err(io::Error::other("drive full"));
            }
            let mut drive = self.drive.borrow_mut();
            let batch = drive.len() as i64 + 1;
            for change in changes {
                change.id = drive.len() as i64 + 1;
                change.batch = batch;
                drive.push(change.clone());
            }
            Ok(())
        }
        fn mark(&mut self, states: &[(i64, State)], now: u64) -> io::Result<()> {
            self.step();
            for (id, state) in states {
                let change = &mut self.drive.borrow_mut()[*id as usize - 1];
                change.state = *state;
                change.ended = (!state.open()).then_some(now);
            }
            Ok(())
        }
        fn open(&self) -> io::Result<Vec<Change>> {
            let drive = self.drive.borrow();
            Ok(drive.iter().filter(|c| c.state.open()).cloned().collect())
        }
    }

    #[test]
    fn an_app_with_a_window_keeps_its_turn_at_the_drive() {
        let easy = NORMAL.easier();
        assert_eq!((easy.drive, easy.memory), (NORMAL.drive, 3));
        assert_eq!((easy.priority, easy.throttle), (USUAL, (1, 1)));
        let high = Speed {
            priority: HIGH,
            ..NORMAL
        };
        assert_eq!(high.easier().priority, USUAL, "not before the others");
        // Never higher than it was before.
        assert_eq!(Speed::CALM.easier(), Speed::CALM);
        assert!(How::Ease.holds_back() && !How::First.holds_back() && !How::Save.holds_back());
        assert_eq!(How::ALL[4], How::Ease, "the store counts on this place");
    }

    fn parts(pids: &[u32]) -> Vec<Part> {
        pids.iter()
            .map(|pid| Part {
                pid: *pid,
                started: 1,
                app: "notes".into(),
                own: false,
                same_user: Some(true),
                inside_windows: Some(false),
                critical: Some(false),
                shielded: Some(false),
            })
            .collect()
    }

    fn laptop() -> (Fake, BTreeMap<u32, Speed>) {
        let start = BTreeMap::from([
            (1, NORMAL),
            (
                2,
                Speed {
                    priority: 0x8000,
                    throttle: (1, 0),
                    drive: 0,
                    memory: 5,
                },
            ),
            (3, Speed::CALM),
        ]);
        let fake = Fake::default();
        *fake.processes.borrow_mut() = start.clone();
        (fake, start)
    }

    #[test]
    fn a_power_cut_at_any_step_is_put_right_at_the_next_start() {
        assert_eq!(cut_everywhere(How::Calm), 19, "every step was cut once");
        assert_eq!(cut_everywhere(How::Pause), 29);
        assert_eq!(cut_everywhere(How::First), 11);
        assert_eq!(cut_everywhere(How::Save), 19);
    }

    fn cut_everywhere(how: How) -> usize {
        let mut cuts = 0;
        for calm_cut in 0..100 {
            let (fake, start) = laptop();
            fake.power.set(Some(calm_cut));
            let work = || {
                change(&mut &fake, &&fake, &parts(&[1, 2, 3]), 5, how).expect("changes");
                undo(&mut &fake, &&fake, 6, |_| true).expect("undoes");
            };
            if catch_unwind(AssertUnwindSafe(work)).is_ok() {
                assert_eq!(*fake.processes.borrow(), start);
                assert!(fake.asleep.borrow().is_empty());
                break;
            }
            cuts += 1;
            // The next start is cut short too, at every one of its own steps.
            for undo_cut in 0..100 {
                let again = Fake {
                    processes: fake.processes.clone(),
                    drive: fake.drive.clone(),
                    asleep: fake.asleep.clone(),
                    power: Cell::new(Some(undo_cut)),
                    ..Default::default()
                };
                let work = || undo(&mut &again, &&again, 7, |_| true).expect("undoes");
                let whole = catch_unwind(AssertUnwindSafe(work)).is_ok();
                again.power.set(None);
                assert_eq!(undo(&mut &again, &&again, 8, |_| true).expect("undoes"), 0);
                assert_eq!(
                    *again.processes.borrow(),
                    start,
                    "cuts {calm_cut}, {undo_cut}"
                );
                assert!((&again).open().expect("reads").is_empty());
                assert!(again.asleep.borrow().is_empty(), "nothing sleeps for ever");
                if whole {
                    break;
                }
            }
        }
        cuts
    }

    #[test]
    fn the_app_in_front_goes_first_unless_it_chose_another_place() {
        let (fake, start) = laptop();
        let count = change(&mut &fake, &&fake, &parts(&[1, 2, 3]), 5, How::First);
        assert_eq!(count.expect("changes"), 1);
        let now = fake.processes.borrow().clone();
        assert_eq!((now[&1].priority, now[&1].throttle), (ABOVE, (1, 0)));
        assert_eq!((now[&2], now[&3]), (start[&2], start[&3]));
        undo(&mut &fake, &&fake, 6, |_| true).expect("undoes");
        assert_eq!(*fake.processes.borrow(), start);
    }

    #[test]
    fn a_calm_app_can_be_paused_and_is_calm_again_after() {
        let (fake, start) = laptop();
        calm(&mut &fake, &&fake, &parts(&[1]), 5).expect("calms");
        change(&mut &fake, &&fake, &parts(&[1]), 6, How::Pause).expect("pauses");
        assert_eq!(*fake.asleep.borrow(), [1]);
        undo(&mut &fake, &&fake, 7, |c| c.how == How::Pause).expect("wakes");
        assert!(fake.asleep.borrow().is_empty());
        assert_eq!(fake.processes.borrow()[&1], Speed::CALM);
        undo(&mut &fake, &&fake, 8, |_| true).expect("undoes");
        assert_eq!(*fake.processes.borrow(), start);
    }

    #[test]
    fn without_a_journal_nothing_is_changed() {
        let (fake, start) = laptop();
        fake.full_drive.set(true);
        assert!(calm(&mut &fake, &&fake, &parts(&[1, 2]), 5).is_err());
        assert_eq!(*fake.processes.borrow(), start);
    }

    #[test]
    fn undo_leaves_what_someone_else_changed() {
        let (fake, _) = laptop();
        assert_eq!(
            calm(&mut &fake, &&fake, &parts(&[1, 2, 3]), 5).expect("calms"),
            2
        );
        let high = 0x80;
        fake.processes
            .borrow_mut()
            .get_mut(&1)
            .expect("there")
            .priority = high;
        fake.processes.borrow_mut().remove(&2);
        undo(&mut &fake, &&fake, 6, |_| true).expect("undoes");
        let one = fake.processes.borrow()[&1];
        assert_eq!((one.priority, one.throttle), (high, NORMAL.throttle));
        assert_eq!(
            fake.processes.borrow()[&3],
            Speed::CALM,
            "it was calm before us"
        );
        let states: Vec<State> = fake.drive.borrow().iter().map(|c| c.state).collect();
        assert_eq!(states, [State::Kept, State::Closed]);
    }

    #[test]
    fn a_refused_change_is_recorded_as_failed_and_a_refused_undo_stays_open() {
        let (fake, start) = laptop();
        fake.stubborn.set(1);
        assert_eq!(
            calm(&mut &fake, &&fake, &parts(&[1, 2]), 5).expect("calms"),
            1
        );
        assert_eq!(fake.drive.borrow()[0].state, State::Failed);
        fake.stubborn.set(2);
        assert_eq!(undo(&mut &fake, &&fake, 6, |_| true).expect("runs"), 1);
        assert_eq!((&fake).open().expect("reads").len(), 1);
        fake.stubborn.set(0);
        assert_eq!(undo(&mut &fake, &&fake, 7, |_| true).expect("runs"), 0);
        assert_eq!(*fake.processes.borrow(), start);
    }

    #[test]
    fn what_a_calm_app_started_does_not_stay_slow() {
        let (fake, _) = laptop();
        calm(&mut &fake, &&fake, &parts(&[1, 2]), 5).expect("calms");
        fake.start_child(10, 1);
        fake.start_child(20, 2);
        assert_eq!(fake.processes.borrow()[&10].priority, Speed::CALM.priority);
        let open = (&fake).open().expect("reads");
        assert_eq!(free_children(&&fake, &[&open[0]]), [true]);
        assert_eq!(fake.processes.borrow()[&10], NORMAL);
        // Its parent is gone when the undo comes.
        fake.processes.borrow_mut().remove(&2);
        undo(&mut &fake, &&fake, 6, |_| true).expect("undoes");
        assert_eq!(fake.processes.borrow()[&20].priority, 0x8000);
    }

    #[test]
    fn one_click_is_one_line_of_history() {
        let (fake, _) = laptop();
        calm(&mut &fake, &&fake, &parts(&[1, 2]), 5).expect("calms");
        fake.processes.borrow_mut().remove(&2);
        undo(&mut &fake, &&fake, 9, |_| true).expect("undoes");
        calm(&mut &fake, &&fake, &parts(&[1]), 20).expect("calms");
        let list = entries(&fake.drive.borrow());
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].at, list[0].state), (20, State::Active));
        assert_eq!(
            (list[1].parts, list[1].state, list[1].ended),
            (2, State::Undone, Some(9))
        );
    }
}
