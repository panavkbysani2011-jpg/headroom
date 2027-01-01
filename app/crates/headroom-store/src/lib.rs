//! The journal of changes, in one SQLite file. Losing it would mean not knowing how to undo.

use headroom_core::{
    auto::Learned,
    changes::{Change, How, Journal, Speed, State},
    clean::waited,
    model::Own,
    moment::Moment,
    numbers::Number,
    past::{self, Minute},
    records::{Record, Trouble, Whose},
    smooth::Cause,
    startup::{Book, Place, State as SwitchState, Switch},
    story::{Event, Reading, STEPS, Usual, What},
    watch::Habit,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use std::{collections::HashMap, fs, io, path::Path, time::Duration};

const DAYS_KEPT: u64 = 90;
/// Windows forgets crashes after about a month, so Headroom remembers them itself.
/// Days for which it is kept what each app did.
const DID_DAYS: u64 = 31;
const TROUBLE_DAYS: u64 = 365;
/// Stops of the laptop that can be opened.
const MOMENTS: i64 = 40;
const COLUMNS: &str = "id, batch, at, ended, app, pid, started,
    old_priority, old_mask, old_state, new_priority, new_mask, new_state, state,
    old_drive, old_memory, new_drive, new_memory, how";

/// One place of a setting of Windows that was changed: what stood there, and what was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Was {
    pub id: String,
    pub spot: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
}

pub struct Store(Connection);

/// A file in the holding folder. Its name there is its number.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: i64,
    /// Files moved by one click share this.
    pub batch: i64,
    pub at: u64,
    pub from: String,
    pub size: u64,
    pub state: HeldState,
    /// Days it has waited, and when the last one was counted.
    pub days: u32,
    pub counted: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeldState {
    /// Written down, and perhaps moved. Looking for the file tells.
    Planned,
    Held,
    Back,
    Gone,
}

impl HeldState {
    const ALL: [HeldState; 4] = [Self::Planned, Self::Held, Self::Back, Self::Gone];

    fn word(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Held => "held",
            Self::Back => "back",
            Self::Gone => "gone",
        }
    }
}

/// Words, so the file stays readable and an order change in the code cannot change its meaning.
fn word(state: State) -> &'static str {
    match state {
        State::Planned => "planned",
        State::Active => "active",
        State::Undone => "undone",
        State::Kept => "kept",
        State::Closed => "closed",
        State::Failed => "failed",
    }
}

fn read(row: &Row) -> rusqlite::Result<Change> {
    let speed = |at: usize, more: usize| {
        Ok::<_, rusqlite::Error>(Speed {
            priority: row.get(at)?,
            throttle: (row.get(at + 1)?, row.get(at + 2)?),
            drive: row.get(more)?,
            memory: row.get(more + 1)?,
        })
    };
    let text: String = row.get(13)?;
    Ok(Change {
        id: row.get(0)?,
        batch: row.get(1)?,
        at: row.get::<_, i64>(2)? as u64,
        ended: row.get::<_, Option<i64>>(3)?.map(|t| t as u64),
        app: row.get(4)?,
        pid: row.get(5)?,
        started: row.get::<_, i64>(6)? as u64,
        old: speed(7, 14)?,
        new: speed(10, 16)?,
        // An unknown one comes from a later version. Waking an app that is awake does nothing, so that is the safe guess.
        how: { usize::try_from(row.get::<_, i64>(18)?).ok() }
            .and_then(|at| How::ALL.get(at).copied())
            .unwrap_or(How::Pause),
        // The table only takes these words, so an unknown one cannot be read.
        state: State::ALL
            .into_iter()
            .find(|s| word(*s) == text)
            .unwrap_or(State::Planned),
    })
}

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    // The watcher or a second start may be writing at the same moment.
    db.busy_timeout(Duration::from_secs(5))?;
    // The file lies in a folder that other programs can write to, so nothing inside it may run anything.
    db.pragma_update(None, "trusted_schema", "OFF")?;
    db.pragma_update(None, "cell_size_check", "ON")?;
    // New lines go to the end of a second file, and nobody waits for the drive. On an overloaded laptop that wait takes
    // seconds, and then help would come too late. A crash of Headroom loses nothing. A power cut can lose the last lines,
    // but by then the changes to running apps are gone too. What stays on the laptop is written by `surely`.
    // The file remembers this. Two that change it at the same moment get "busy" at once, without any waiting.
    let mode = |ask: &str| db.query_row(ask, [], |row| row.get::<_, String>(0));
    let mut tries = 0;
    while mode("PRAGMA journal_mode")? != "wal" && tries < 100 {
        if mode("PRAGMA journal_mode = WAL").is_err() {
            std::thread::sleep(Duration::from_millis(20));
        }
        tries += 1;
    }
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.execute_batch(
        "BEGIN IMMEDIATE;
        CREATE TABLE IF NOT EXISTS changes (
            id INTEGER PRIMARY KEY, batch INTEGER NOT NULL, at INTEGER NOT NULL, ended INTEGER,
            app TEXT NOT NULL, pid INTEGER NOT NULL, started INTEGER NOT NULL,
            old_priority INTEGER NOT NULL, old_mask INTEGER NOT NULL, old_state INTEGER NOT NULL,
            new_priority INTEGER NOT NULL, new_mask INTEGER NOT NULL, new_state INTEGER NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('planned','active','undone','kept','closed','failed'))
        ) STRICT;
        CREATE TABLE IF NOT EXISTS held (
            id INTEGER PRIMARY KEY, batch INTEGER NOT NULL, at INTEGER NOT NULL, origin TEXT NOT NULL,
            size INTEGER NOT NULL, days INTEGER NOT NULL, counted INTEGER NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('planned','held','back','gone'))
        ) STRICT;
        CREATE TABLE IF NOT EXISTS switches (
            id INTEGER PRIMARY KEY, at INTEGER NOT NULL, place TEXT NOT NULL CHECK (place IN ('mine','folder')),
            key TEXT NOT NULL, name TEXT NOT NULL, old BLOB, new BLOB NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('planned','active','undone','kept','failed'))
        ) STRICT;
        CREATE TABLE IF NOT EXISTS notes (batch INTEGER PRIMARY KEY, note TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS learned (
            app TEXT PRIMARY KEY, helped INTEGER NOT NULL, failed INTEGER NOT NULL, last INTEGER NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY, at INTEGER NOT NULL, what TEXT NOT NULL, cause TEXT, apps TEXT NOT NULL,
            before REAL, after REAL, expected REAL, sure REAL, text TEXT NOT NULL
        ) STRICT;
        CREATE INDEX IF NOT EXISTS events_at ON events (at);
        CREATE TABLE IF NOT EXISTS usual (
            reading TEXT NOT NULL, step INTEGER NOT NULL, count REAL NOT NULL, PRIMARY KEY (reading, step)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS numbers (
            kind TEXT NOT NULL, a TEXT NOT NULL, b TEXT NOT NULL, value REAL NOT NULL, at INTEGER NOT NULL,
            PRIMARY KEY (kind, a, b)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS troubles (
            at INTEGER NOT NULL, what TEXT NOT NULL, name TEXT NOT NULL, value INTEGER NOT NULL, part TEXT NOT NULL,
            whose TEXT NOT NULL, code INTEGER NOT NULL, PRIMARY KEY (at, what, name)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS moments (at INTEGER PRIMARY KEY, text TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS past (hour INTEGER PRIMARY KEY, text TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS options (
            spot TEXT PRIMARY KEY, id TEXT NOT NULL, old INTEGER, new INTEGER, at INTEGER NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS habits (
            app TEXT PRIMARY KEY, looks REAL NOT NULL, level REAL NOT NULL, spread REAL NOT NULL, last INTEGER NOT NULL
        ) STRICT;
        COMMIT;",
    )?;
    // A list from an earlier version has no places for the drive and memory. The usual values mean: not changed.
    for (table, column, kind) in [
        ("changes", "old_drive", "INTEGER NOT NULL DEFAULT 2"),
        ("changes", "old_memory", "INTEGER NOT NULL DEFAULT 5"),
        ("changes", "new_drive", "INTEGER NOT NULL DEFAULT 2"),
        ("changes", "new_memory", "INTEGER NOT NULL DEFAULT 5"),
        ("changes", "how", "INTEGER NOT NULL DEFAULT 0"),
        ("learned", "tries", "REAL NOT NULL DEFAULT 0"),
        ("learned", "off", "REAL NOT NULL DEFAULT 0"),
    ] {
        let known: bool = db.query_row(
            "SELECT count(*) FROM pragma_table_info(?1) WHERE name = ?2",
            [table, column],
            |row| row.get(0),
        )?;
        if !known {
            let added =
                db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"));
            // The watcher may have added it in this very moment.
            if added
                .as_ref()
                .is_err_and(|e| !e.to_string().contains("duplicate column"))
            {
                added?;
            }
        }
    }
    let healthy: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if healthy == "ok" {
        Ok(db)
    } else {
        Err(rusqlite::Error::InvalidQuery)
    }
}

fn damaged(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(error, rusqlite::Error::InvalidQuery)
        || matches!(
            error.sqlite_error_code(),
            Some(DatabaseCorrupt | NotADatabase)
        )
}

impl Store {
    /// Opens or makes the journal. True means the old one was damaged: it is kept beside the new one.
    pub fn open(path: &Path) -> io::Result<(Self, bool)> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        match connect(path) {
            Ok(db) => Ok((Store(db), false)),
            Err(error) if damaged(&error) => {
                fs::rename(path, path.with_extension("damaged.db"))?;
                // They belong to the damaged one.
                for more in ["db-wal", "db-shm"] {
                    let _ = fs::remove_file(path.with_extension(more));
                }
                Ok((Store(connect(path).map_err(io::Error::other)?), true))
            }
            Err(error) => Err(io::Error::other(error)),
        }
    }

    /// For what outlives a restart: moved files, startup apps and settings of Windows. The commit waits until the drive
    /// says it is written.
    fn surely<T>(&mut self, work: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        let wait = |db: &Connection, how| db.pragma_update(None, "synchronous", how);
        wait(&self.0, "FULL").map_err(io::Error::other)?;
        let done = work(self);
        // If this fails, later lines only take longer.
        let _ = wait(&self.0, "NORMAL");
        done
    }

    fn list(&self, rest: &str) -> rusqlite::Result<Vec<Change>> {
        self.0
            .prepare_cached(&format!("SELECT {COLUMNS} FROM changes {rest}"))?
            .query_map([], read)?
            .collect()
    }

    /// The newest changes, oldest first.
    pub fn recent(&self) -> io::Result<Vec<Change>> {
        let mut list = self
            .list("ORDER BY id DESC LIMIT 1000")
            .map_err(io::Error::other)?;
        list.reverse();
        Ok(list)
    }

    /// Forgets finished changes after 90 days. An open one is never forgotten.
    pub fn tidy(&self, now: u64) -> io::Result<()> {
        let before = now.saturating_sub(DAYS_KEPT * 86_400) as i64;
        self.0
            .execute(
                "DELETE FROM changes WHERE state NOT IN ('planned','active') AND at < ?1",
                [before],
            )
            .and_then(|_| {
                self.0.execute(
                    "DELETE FROM notes WHERE batch NOT IN (SELECT batch FROM changes)",
                    [],
                )
            })
            .and_then(|_| {
                self.0.execute(
                    "DELETE FROM held WHERE state IN ('back','gone') AND at < ?1",
                    [before],
                )
            })
            .and_then(|_| {
                self.0.execute(
                    "DELETE FROM switches WHERE state NOT IN ('planned','active') AND at < ?1",
                    [before],
                )
            })
            .and_then(|_| self.0.execute("DELETE FROM events WHERE at < ?1", [before]))
            .and_then(|_| {
                // What apps did is only shown for the last days.
                let before = now.saturating_sub(DID_DAYS * 86_400) as i64;
                self.0.execute(
                    "DELETE FROM numbers WHERE substr(kind, 1, 4) = 'did-' AND at < ?1",
                    [before],
                )
            })
            .and_then(|_| {
                let before = now.saturating_sub(TROUBLE_DAYS * 86_400) as i64;
                self.0
                    .execute("DELETE FROM troubles WHERE at < ?1", [before])
            })
            .and_then(|_| {
                let before = now.saturating_sub(past::DAYS * 86_400) as i64;
                self.0.execute("DELETE FROM past WHERE hour < ?1", [before])
            })
            .map(drop)
            .map_err(io::Error::other)
    }

    /// Writes down files that are about to be moved. Fills in `id` and `batch`. They survive a power cut.
    pub fn plan_held(&mut self, files: &mut [Held]) -> io::Result<()> {
        self.surely(|this| {
            let mut write = || {
                let all = this.0.transaction()?;
                let first: i64 =
                    all.query_row("SELECT coalesce(max(id), 0) + 1 FROM held", [], |row| {
                        row.get(0)
                    })?;
                for (id, file) in (first..).zip(files.iter_mut()) {
                    (file.id, file.batch) = (id, first);
                    all.execute(
                        "INSERT INTO held (id, batch, at, origin, size, days, counted, state)
                    VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                        params![
                            file.id,
                            file.batch,
                            file.at as i64,
                            file.from,
                            file.size as i64,
                            file.days,
                            file.counted as i64,
                            file.state.word(),
                        ],
                    )?;
                }
                all.commit()
            };
            write().map_err(io::Error::other)
        })
    }

    /// Newest first.
    pub fn held(&self) -> io::Result<Vec<Held>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT id, batch, at, origin, size, days, counted, state FROM held ORDER BY id DESC",
                )?
                .query_map([], |row| {
                    let text: String = row.get(7)?;
                    Ok(Held {
                        id: row.get(0)?,
                        batch: row.get(1)?,
                        at: row.get::<_, i64>(2)? as u64,
                        from: row.get(3)?,
                        size: row.get::<_, i64>(4)? as u64,
                        days: row.get(5)?,
                        counted: row.get::<_, i64>(6)? as u64,
                        state: HeldState::ALL
                            .into_iter()
                            .find(|s| s.word() == text)
                            .unwrap_or(HeldState::Planned),
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// `None` forgets the file, because it never moved.
    pub fn mark_held(&mut self, files: &[(i64, Option<HeldState>)]) -> io::Result<()> {
        self.surely(|this| {
            let mut write = || {
                let all = this.0.transaction()?;
                for (id, state) in files {
                    match state {
                        Some(state) => all.execute(
                            "UPDATE held SET state = ?2 WHERE id = ?1",
                            params![id, state.word()],
                        )?,
                        None => all.execute("DELETE FROM held WHERE id = ?1", [id])?,
                    };
                }
                all.commit()
            };
            write().map_err(io::Error::other)
        })
    }

    /// Counts today for every file that waits.
    pub fn count_day(&mut self, now: u64) -> io::Result<()> {
        let waiting = self.held()?;
        let mut write = || {
            let all = self.0.transaction()?;
            for file in waiting.iter().filter(|f| f.state == HeldState::Held) {
                let (days, counted) = waited(file.days, file.counted, now);
                all.execute(
                    "UPDATE held SET days = ?2, counted = ?3 WHERE id = ?1",
                    params![file.id, days, counted as i64],
                )?;
            }
            all.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Every switch of a startup app, newest first.
    pub fn switches(&self) -> io::Result<Vec<Switch>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT id, at, place, key, name, old, new, state FROM switches ORDER BY id DESC",
                )?
                .query_map([], |row| {
                    let (place, state): (String, String) = (row.get(2)?, row.get(7)?);
                    Ok(Switch {
                        id: row.get(0)?,
                        at: row.get::<_, i64>(1)? as u64,
                        place: if place == Place::Folder.word() {
                            Place::Folder
                        } else if place == Place::Task.word() {
                            Place::Task
                        } else if place == Place::Hidden.word() {
                            Place::Hidden
                        } else {
                            Place::Mine
                        },
                        key: row.get(3)?,
                        name: row.get(4)?,
                        old: row.get(5)?,
                        new: row.get(6)?,
                        state: SwitchState::ALL
                            .into_iter()
                            .find(|s| s.word() == state)
                            .unwrap_or(SwitchState::Planned),
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// What Headroom measured for a change it made by itself. Only such changes have a note.
    pub fn note(&self, batch: i64, note: &str) -> io::Result<()> {
        self.0
            .execute(
                "INSERT INTO notes (batch, note) VALUES (?1, ?2)
                ON CONFLICT (batch) DO UPDATE SET note = excluded.note",
                params![batch, note],
            )
            .map(drop)
            .map_err(io::Error::other)
    }

    /// What automatic help has learned about each app.
    pub fn learned(&self) -> io::Result<Vec<Learned>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT app, helped, failed, last, tries, off FROM learned ORDER BY last DESC",
                )?
                .query_map([], |row| {
                    Ok(Learned {
                        app: row.get(0)?,
                        helped: row.get(1)?,
                        failed: row.get(2)?,
                        last: row.get::<_, i64>(3)? as u64,
                        own: Own {
                            tries: row.get(4)?,
                            off: row.get(5)?,
                        },
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    pub fn learn(&self, app: &str, helped: bool, own: Own, now: u64) -> io::Result<()> {
        self.0
            .execute(
                "INSERT INTO learned (app, helped, failed, last, tries, off) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT (app) DO UPDATE SET helped = helped + excluded.helped,
                failed = failed + excluded.failed, last = excluded.last, tries = excluded.tries, off = excluded.off",
                params![app, helped as i64, !helped as i64, now as i64, own.tries, own.off],
            )
            .map(drop)
            .map_err(io::Error::other)
    }

    pub fn add_event(&self, event: &Event) -> io::Result<()> {
        let (before, after) = event.times.unzip();
        let (expected, sure) = event.expected.unzip();
        self.0
            .execute(
                "INSERT INTO events (at, what, cause, apps, before, after, expected, sure, text)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    event.at as i64,
                    event.what.word(),
                    event.cause.map(Cause::word),
                    event.apps,
                    before,
                    after,
                    expected,
                    sure,
                    event.text
                ],
            )
            .map(drop)
            .map_err(io::Error::other)
    }

    /// Everything since then, the newest first.
    pub fn events(&self, since: u64) -> io::Result<Vec<Event>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT at, what, cause, apps, before, after, expected, sure, text
                    FROM events WHERE at >= ?1 ORDER BY id DESC LIMIT 5000",
                )?
                .query_map([since as i64], |row| {
                    let (what, cause): (String, Option<String>) = (row.get(1)?, row.get(2)?);
                    let pair = |at: usize| {
                        let (a, b): (Option<f64>, Option<f64>) = (row.get(at)?, row.get(at + 1)?);
                        Ok::<_, rusqlite::Error>(a.zip(b))
                    };
                    Ok(Event {
                        at: row.get::<_, i64>(0)? as u64,
                        // Only a later version can write a word that is not known here.
                        what: What::ALL
                            .into_iter()
                            .find(|w| w.word() == what)
                            .unwrap_or(What::Found),
                        cause: Cause::ALL
                            .into_iter()
                            .find(|c| cause.as_deref() == Some(c.word())),
                        apps: row.get(3)?,
                        times: pair(4)?,
                        expected: pair(6)?,
                        text: row.get(8)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    pub fn usual(&self) -> io::Result<Vec<(Reading, Usual)>> {
        let read = || {
            let mut all: Vec<_> = Reading::ALL.map(|r| (r, Usual::default())).into();
            let mut ask = self
                .0
                .prepare_cached("SELECT reading, step, count FROM usual")?;
            let mut rows = ask.query([])?;
            while let Some(row) = rows.next()? {
                let (word, step, count): (String, usize, f64) =
                    (row.get(0)?, row.get(1)?, row.get(2)?);
                let place = all.iter_mut().find(|(r, _)| r.word() == word);
                if let Some((_, usual)) = place.filter(|_| step < STEPS) {
                    usual.counts[step] = count;
                }
            }
            Ok::<_, rusqlite::Error>(all)
        };
        read().map_err(io::Error::other)
    }

    pub fn keep_usual(&mut self, all: &[(Reading, Usual)]) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            for (reading, usual) in all {
                for (step, count) in usual.counts.iter().enumerate().filter(|(_, c)| **c > 0.0) {
                    work.prepare_cached("INSERT OR REPLACE INTO usual VALUES (?1, ?2, ?3)")?
                        .execute(params![reading.word(), step, count])?;
                }
            }
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// What each app usually holds.
    pub fn habits(&self) -> io::Result<HashMap<String, Habit>> {
        let read = || {
            self.0
                .prepare_cached("SELECT app, looks, level, spread FROM habits")?
                .query_map([], |row| {
                    let habit = Habit {
                        looks: row.get(1)?,
                        level: row.get(2)?,
                        spread: row.get(3)?,
                        now: 0,
                    };
                    Ok((row.get(0)?, habit))
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// Writes down the apps that run now. Apps not seen for 90 days are forgotten.
    pub fn keep_habits(&mut self, all: &HashMap<String, Habit>, now: u64) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            for (app, habit) in all.iter().filter(|(_, h)| h.now > 0) {
                work.prepare_cached("INSERT OR REPLACE INTO habits VALUES (?1, ?2, ?3, ?4, ?5)")?
                    .execute(params![
                        app,
                        habit.looks,
                        habit.level,
                        habit.spread,
                        now as i64
                    ])?;
            }
            work.execute(
                "DELETE FROM habits WHERE last < ?1",
                [now.saturating_sub(90 * 86_400) as i64],
            )?;
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Every number whose kind begins like this.
    pub fn numbers(&self, kind: &str) -> io::Result<Vec<Number>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT kind, a, b, value, at FROM numbers WHERE substr(kind, 1, length(?1)) = ?1 ORDER BY kind, a, b",
                )?
                .query_map([kind], |row| {
                    Ok(Number {
                        kind: row.get(0)?,
                        a: row.get(1)?,
                        b: row.get(2)?,
                        value: row.get(3)?,
                        at: row.get::<_, i64>(4)? as u64,
                    })
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// Puts these in the place of everything whose kind begins like this.
    pub fn keep_numbers(&mut self, kind: &str, all: &[Number]) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            work.execute(
                "DELETE FROM numbers WHERE substr(kind, 1, length(?1)) = ?1",
                [kind],
            )?;
            for n in all.iter().filter(|n| n.value.is_finite()) {
                work.prepare_cached("INSERT OR REPLACE INTO numbers VALUES (?1, ?2, ?3, ?4, ?5)")?
                    .execute(params![n.kind, n.a, n.b, n.value, n.at as i64])?;
            }
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Numbers of one day. With `true` it is added to what is there, otherwise the new one counts.
    pub fn day_numbers(&mut self, all: &[(Number, bool)]) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            for (n, more) in all.iter().filter(|(n, _)| n.value.is_finite()) {
                work.prepare_cached(
                    "INSERT INTO numbers VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE
                        SET value = excluded.value + CASE WHEN ?6 THEN value ELSE 0 END, at = excluded.at",
                )?
                .execute(params![n.kind, n.a, n.b, n.value, n.at as i64, more])?;
            }
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Writes down what stood there before a setting of Windows is changed. The first one stays: that is the person's own.
    pub fn keep_option(
        &mut self,
        id: &str,
        spot: &str,
        old: Option<u32>,
        new: Option<u32>,
        at: u64,
    ) -> io::Result<()> {
        self.surely(|this| {
            this.0
                .execute(
                    "INSERT INTO options VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (spot) DO UPDATE SET new = excluded.new, at = excluded.at",
                    params![spot, id, old, new, at as i64],
                )
                .map(drop)
                .map_err(io::Error::other)
        })
    }

    /// Every setting of Windows that was changed here and not put back.
    pub fn options(&self) -> io::Result<Vec<Was>> {
        let read = || -> rusqlite::Result<Vec<Was>> {
            self.0
                .prepare_cached("SELECT id, spot, old, new FROM options")?
                .query_map([], |row| {
                    Ok(Was {
                        id: row.get(0)?,
                        spot: row.get(1)?,
                        old: row.get(2)?,
                        new: row.get(3)?,
                    })
                })?
                .collect()
        };
        read().map_err(io::Error::other)
    }

    pub fn forget_option(&mut self, id: &str) -> io::Result<()> {
        self.surely(|this| {
            this.0
                .execute("DELETE FROM options WHERE id = ?1", [id])
                .map(drop)
                .map_err(io::Error::other)
        })
    }

    /// Writes down what Windows wrote down. The same trouble twice stays one.
    pub fn add_troubles(&mut self, all: &[Record]) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            for r in all {
                work.prepare_cached(
                    "INSERT OR IGNORE INTO troubles VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )?
                .execute(params![
                    r.at as i64,
                    r.what.word(),
                    r.name,
                    i64::try_from(r.value).unwrap_or(i64::MAX),
                    r.part,
                    r.whose.word(),
                    r.code
                ])?;
            }
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Everything since then, the newest first.
    pub fn troubles(&self, since: u64) -> io::Result<Vec<Record>> {
        let read = || {
            self.0
                .prepare_cached(
                    "SELECT at, what, name, value, part, whose, code FROM troubles WHERE at >= ?1
                    ORDER BY at DESC LIMIT 5000",
                )?
                .query_map([since as i64], |row| {
                    let (what, whose): (String, String) = (row.get(1)?, row.get(5)?);
                    // Only a later version can write a word that is not known here.
                    let Some(what) = Trouble::ALL.into_iter().find(|t| t.word() == what) else {
                        return Ok(None);
                    };
                    Ok(Some(Record {
                        at: row.get::<_, i64>(0)? as u64,
                        what,
                        name: row.get(2)?,
                        value: row.get::<_, i64>(3)? as u64,
                        part: row.get(4)?,
                        whose: Whose::from_word(&whose),
                        code: row.get(6)?,
                    }))
                })?
                .filter_map(Result::transpose)
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// What was going on when something stood still. Only the last ones are kept.
    pub fn keep_moment(&mut self, moment: &Moment) -> io::Result<()> {
        let mut write = || {
            let work = self.0.transaction()?;
            work.execute(
                "INSERT OR REPLACE INTO moments VALUES (?1, ?2)",
                params![moment.at as i64, moment.write()],
            )?;
            work.execute(
                "DELETE FROM moments WHERE at NOT IN (SELECT at FROM moments ORDER BY at DESC LIMIT ?1)",
                [MOMENTS],
            )?;
            work.execute(
                "DELETE FROM moments WHERE at < ?1",
                [moment.at.saturating_sub(DAYS_KEPT * 86_400) as i64],
            )?;
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// The newest first.
    pub fn moments(&self) -> io::Result<Vec<Moment>> {
        let read = || {
            self.0
                .prepare_cached("SELECT at, text FROM moments ORDER BY at DESC")?
                .query_map([], |row| {
                    let text: String = row.get(1)?;
                    Ok(Moment::read(row.get::<_, i64>(0)? as u64, &text))
                })?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }

    /// Adds minutes to the memory of the last 30 days. One row holds an hour.
    pub fn keep_past(&mut self, minutes: &[Minute]) -> io::Result<()> {
        let start = |m: &Minute| m.at / past::HOUR * past::HOUR;
        let mut write = || {
            let work = self.0.transaction()?;
            for new in minutes.chunk_by(|a, b| start(a) == start(b)) {
                let hour = start(&new[0]);
                let old: Option<String> = work
                    .prepare_cached("SELECT text FROM past WHERE hour = ?1")?
                    .query_row([hour as i64], |row| row.get(0))
                    .optional()?;
                let mut all = old.map_or_else(Vec::new, |text| past::read(hour, &text));
                // After a new start of Headroom the same minute can come twice.
                all.retain(|m| new.iter().all(|n| n.at != m.at));
                all.extend_from_slice(new);
                all.sort_by_key(|m| m.at);
                work.prepare_cached("INSERT OR REPLACE INTO past VALUES (?1, ?2)")?
                    .execute(params![hour as i64, past::write(&all)])?;
            }
            work.commit()
        };
        write().map_err(io::Error::other)
    }

    /// Hands out the minutes from `from` to before `to`, hour by hour, the oldest first. 30 days are never in memory at once.
    pub fn past(&self, from: u64, to: u64, mut each: impl FnMut(Vec<Minute>)) -> io::Result<()> {
        let mut read = || {
            let mut rows = self.0.prepare_cached(
                "SELECT hour, text FROM past WHERE hour > ?1 AND hour < ?2 ORDER BY hour",
            )?;
            let mut rows = rows.query(params![
                from.saturating_sub(past::HOUR) as i64,
                i64::try_from(to).unwrap_or(i64::MAX)
            ])?;
            while let Some(row) = rows.next()? {
                let mut minutes =
                    past::read(row.get::<_, i64>(0)? as u64, row.get_ref(1)?.as_str()?);
                minutes.retain(|m| (from..to).contains(&m.at));
                if !minutes.is_empty() {
                    each(minutes);
                }
            }
            Ok::<_, rusqlite::Error>(())
        };
        read().map_err(io::Error::other)
    }

    /// Everything the watchdog knows: events, what was learned, and what is usual.
    pub fn forget_learned(&self) -> io::Result<()> {
        self.0
            .execute_batch(
                "BEGIN; DELETE FROM learned; DELETE FROM events; DELETE FROM usual; DELETE FROM habits;
                DELETE FROM moments; DELETE FROM past;
                DELETE FROM numbers WHERE kind <> 'day'; COMMIT;",
            )
            .map_err(io::Error::other)
    }

    pub fn notes(&self) -> io::Result<HashMap<i64, String>> {
        let read = || {
            self.0
                .prepare_cached("SELECT batch, note FROM notes")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(io::Error::other)
    }
}

impl Journal for Store {
    fn plan(&mut self, changes: &mut [Change]) -> io::Result<()> {
        let mut write = || {
            let all = self.0.transaction()?;
            let first: i64 =
                all.query_row("SELECT coalesce(max(id), 0) + 1 FROM changes", [], |row| {
                    row.get(0)
                })?;
            for (id, change) in (first..).zip(changes.iter_mut()) {
                (change.id, change.batch) = (id, first);
                all.execute(
                    &format!("INSERT INTO changes ({COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)"),
                    params![
                        change.id,
                        change.batch,
                        change.at as i64,
                        change.ended.map(|t| t as i64),
                        change.app,
                        change.pid,
                        change.started as i64,
                        change.old.priority,
                        change.old.throttle.0,
                        change.old.throttle.1,
                        change.new.priority,
                        change.new.throttle.0,
                        change.new.throttle.1,
                        word(change.state),
                        change.old.drive,
                        change.old.memory,
                        change.new.drive,
                        change.new.memory,
                        How::ALL.iter().position(|h| *h == change.how).unwrap_or(1) as i64,
                    ],
                )?;
            }
            all.commit()
        };
        write().map_err(io::Error::other)
    }

    fn mark(&mut self, states: &[(i64, State)], now: u64) -> io::Result<()> {
        let mut write = || {
            let all = self.0.transaction()?;
            for (id, state) in states {
                let ended = (!state.open()).then_some(now as i64);
                all.execute(
                    "UPDATE changes SET state = ?2, ended = ?3 WHERE id = ?1",
                    params![id, word(*state), ended],
                )?;
            }
            all.commit()
        };
        write().map_err(io::Error::other)
    }

    fn open(&self) -> io::Result<Vec<Change>> {
        self.list("WHERE state IN ('planned','active') ORDER BY id")
            .map_err(io::Error::other)
    }
}

impl Book for Store {
    fn plan_switch(&mut self, switch: &mut Switch) -> io::Result<()> {
        self.surely(|this| {
        let done = this.0.execute(
            "INSERT INTO switches (at, place, key, name, old, new, state) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                switch.at as i64,
                switch.place.word(),
                switch.key,
                switch.name,
                switch.old,
                switch.new,
                switch.state.word(),
            ],
        );
        done.map_err(io::Error::other)?;
        switch.id = this.0.last_insert_rowid();
        Ok(())
        })
    }

    fn mark_switch(&mut self, id: i64, state: SwitchState, _now: u64) -> io::Result<()> {
        self.surely(|this| {
            this.0
                .execute(
                    "UPDATE switches SET state = ?2 WHERE id = ?1",
                    params![id, state.word()],
                )
                .map(drop)
                .map_err(io::Error::other)
        })
    }

    fn open_switches(&self) -> io::Result<Vec<Switch>> {
        let mut list = self.switches()?;
        list.retain(|s| s.state.open());
        list.reverse();
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn place(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("headroom-store-{}-{name}", std::process::id()));
        folder.join("journal.db")
    }

    fn change(app: &str, at: u64) -> Change {
        Change {
            id: 0,
            batch: 0,
            at,
            ended: None,
            app: app.into(),
            pid: 7,
            started: u64::MAX,
            old: Speed {
                priority: 0x20,
                throttle: (0, 0),
                drive: 2,
                memory: 5,
            },
            new: Speed::CALM,
            how: How::Calm,
            state: State::Planned,
        }
    }

    #[test]
    fn troubles_are_kept_once_and_for_a_year() {
        let path = place("troubles");
        let (mut store, _) = Store::open(&path).expect("opens");
        let crash = Record {
            at: 500 * 86_400,
            name: "game".into(),
            value: 7,
            part: "hook.dll".into(),
            whose: Whose::Other("Overlay".into()),
            code: 0xc000_0005,
            ..Record::new(Trouble::Crash)
        };
        let old = Record {
            at: 86_400,
            ..Record::new(Trouble::Hot)
        };
        store
            .add_troubles(&[crash.clone(), old.clone(), crash.clone()])
            .expect("writes");
        store
            .add_troubles(std::slice::from_ref(&crash))
            .expect("again");
        assert_eq!(store.troubles(0).expect("reads"), [crash.clone(), old]);
        store.tidy(501 * 86_400).expect("tidies");
        assert_eq!(store.troubles(0).expect("reads"), [crash]);
    }

    #[test]
    fn what_is_planned_is_there_after_opening_again() {
        let path = place("plan");
        let (mut store, new) = Store::open(&path).expect("opens");
        assert!(!new);
        let mut list = [change("a", 5), change("b", 5)];
        store.plan(&mut list).expect("plans");
        store.mark(&[(1, State::Undone)], 9).expect("marks");
        drop(store);
        let (store, _) = Store::open(&path).expect("opens");
        assert_eq!(store.open().expect("reads"), [list[1].clone()]);
        store.note(1, "first").expect("notes");
        store.note(1, "second").expect("notes");
        store.note(99, "of nothing").expect("notes");
        store.tidy(9).expect("tidies");
        assert_eq!(
            store.notes().expect("reads"),
            HashMap::from([(1, "second".to_string())])
        );
        let all = store.recent().expect("reads");
        assert_eq!((all[0].state, all[0].ended), (State::Undone, Some(9)));
        assert!(all.iter().all(|c| c.batch == 1));

        store.tidy(200 * 86_400).expect("tidies");
        let left = store.recent().expect("reads");
        assert_eq!(
            left,
            [list[1].clone()],
            "an open change is never thrown away"
        );
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn a_journal_from_before_drive_and_memory_still_opens() {
        let path = place("older");
        let (mut store, _) = Store::open(&path).expect("opens");
        store.plan(&mut [change("a", 5)]).expect("plans");
        for column in ["old_drive", "old_memory", "new_drive", "new_memory", "how"] {
            let line = format!("ALTER TABLE changes DROP COLUMN {column}");
            store.0.execute_batch(&line).expect("made older");
        }
        drop(store);
        let (store, new) = Store::open(&path).expect("opens");
        assert!(!new);
        let list = store.open().expect("reads");
        assert_eq!(list.len(), 1, "nothing is lost");
        assert_eq!((list[0].old.drive, list[0].old.memory), (2, 5));
        assert_eq!(
            (list[0].new.drive, list[0].new.memory),
            (2, 5),
            "it did not touch these"
        );
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn what_helped_is_counted_for_each_app() {
        let path = place("learned");
        let (mut store, _) = Store::open(&path).expect("opens");
        let own = Own {
            tries: 2.0,
            off: -0.25,
        };
        store.learn("a", true, Own::default(), 5).expect("learns");
        store.learn("a", false, Own::default(), 6).expect("learns");
        store.learn("a", true, own, 7).expect("learns");
        store.learn("b", false, own, 9).expect("learns");
        let list = store.learned().expect("reads");
        let one = |app: &str, helped, failed, last| Learned {
            app: app.into(),
            helped,
            failed,
            last,
            own,
        };
        assert_eq!(list, [one("b", 0, 1, 9), one("a", 2, 1, 7)]);
        let event = |at, what, times| Event {
            at,
            what,
            cause: Some(Cause::Drive),
            apps: "copy".into(),
            times,
            expected: Some((3.5, 0.9)),
            text: "It's fine".into(),
        };
        let (old, new) = (
            event(100, What::Stutter, None),
            event(200, What::Eased, Some((14.0, 0.2))),
        );
        store.add_event(&old).expect("writes");
        store.add_event(&new).expect("writes");
        assert_eq!(store.events(0).expect("reads"), [new.clone(), old]);
        assert_eq!(store.events(150).expect("reads"), [new]);
        let mut usual = store.usual().expect("reads");
        assert!(usual.iter().all(|(_, u)| u.seen() == 0.0));
        (0..300).for_each(|_| usual[0].1.add(Reading::Memory, 0.7));
        store.keep_usual(&usual).expect("writes");
        store.keep_usual(&usual).expect("writes again");
        assert_eq!(store.usual().expect("reads"), usual);
        let habit = |looks, now| Habit {
            looks,
            level: 30.0,
            spread: 0.2,
            now,
        };
        let day = 86_400;
        let one = |app: &str, habit| HashMap::from([(app.to_string(), habit)]);
        store
            .keep_habits(&one("mail", habit(9.0, 5)), day)
            .expect("writes");
        store
            .keep_habits(&one("chat", habit(7.0, 0)), day)
            .expect("nothing to write");
        assert_eq!(
            store.habits().expect("reads"),
            one("mail", habit(9.0, 0)),
            "only apps that run are written"
        );
        store
            .keep_habits(&one("chat", habit(7.0, 5)), 100 * day)
            .expect("writes");
        assert_eq!(
            store.habits().expect("reads"),
            one("chat", habit(7.0, 0)),
            "not seen for 90 days"
        );
        store.forget_learned().expect("forgets");
        assert!(store.habits().expect("reads").is_empty());
        assert!(store.events(0).expect("reads").is_empty());
        assert_eq!(store.usual().expect("reads")[0].1, Usual::default());
        assert!(store.learned().expect("reads").is_empty());
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn held_files_and_switches_are_remembered() {
        let path = place("held");
        let day = 86_400;
        let (mut store, _) = Store::open(&path).expect("opens");
        let file = |from: &str| Held {
            id: 0,
            batch: 0,
            at: day,
            from: from.into(),
            size: 5_000_000_000,
            state: HeldState::Planned,
            days: 0,
            counted: day,
        };
        let mut files = [file("a"), file("b"), file("c")];
        store.plan_held(&mut files).expect("plans");
        store
            .mark_held(&[
                (1, Some(HeldState::Held)),
                (2, None),
                (3, Some(HeldState::Back)),
            ])
            .expect("marks");
        store.count_day(2 * day).expect("counts");
        store.count_day(2 * day + 60).expect("counts once a day");
        let mut switch = Switch {
            id: 0,
            at: 5,
            place: Place::Folder,
            key: "a.lnk".into(),
            name: "a".into(),
            old: None,
            new: vec![3, 0],
            state: SwitchState::Planned,
        };
        store.plan_switch(&mut switch).expect("plans");
        drop(store);

        let (mut store, _) = Store::open(&path).expect("opens");
        let held = store.held().expect("reads");
        assert_eq!(held.len(), 2);
        assert_eq!((held[1].days, held[1].size), (1, 5_000_000_000));
        assert_eq!((held[0].days, held[0].state), (0, HeldState::Back));
        assert_eq!(store.open_switches().expect("reads"), [switch.clone()]);
        store.tidy(200 * day).expect("tidies");
        assert_eq!(
            store.held().expect("reads").len(),
            1,
            "a held file stays known"
        );
        assert_eq!(store.switches().expect("reads").len(), 1);
        store
            .mark_switch(switch.id, SwitchState::Undone, 6)
            .expect("marks");
        assert!(store.open_switches().expect("reads").is_empty());
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn only_the_last_moments_are_kept() {
        let path = place("moments");
        let (mut store, _) = Store::open(&path).expect("opens");
        for at in 0..60 {
            let moment = Moment {
                at,
                ..Moment::default()
            };
            store.keep_moment(&moment).expect("writes");
        }
        let all = store.moments().expect("reads");
        assert_eq!((all.len(), all[0].at), (MOMENTS as usize, 59));
        store.forget_learned().expect("forgets");
        assert!(store.moments().expect("reads").is_empty());
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn the_past_is_kept_hour_by_hour_for_30_days() {
        let path = place("past");
        let (mut store, _) = Store::open(&path).expect("opens");
        let minute = |at: u64, processor| Minute {
            at,
            processor,
            memory: 0.5,
            apps: Vec::new(),
        };
        let hour = 500_000 * past::HOUR;
        let first = [minute(hour + 3540, 0.1), minute(hour + 3600, 0.2)];
        store.keep_past(&first).expect("writes");
        // Later minutes of the same hour are added, and one that comes twice counts once.
        let more = [minute(hour + 3600, 0.4), minute(hour + 3660, 0.3)];
        store.keep_past(&more).expect("writes");
        let read = |store: &Store, from, to| {
            let mut all = Vec::new();
            store.past(from, to, |m| all.extend(m)).expect("reads");
            all.iter().map(|m| m.at - hour).collect::<Vec<_>>()
        };
        assert_eq!(read(&store, 0, u64::MAX), [3540, 3600, 3660]);
        assert_eq!(read(&store, hour + 3570, hour + 3660), [3600]);
        store.tidy(hour + 20 * 86_400).expect("tidies");
        assert_eq!(read(&store, 0, u64::MAX).len(), 3);
        store.tidy(hour + 31 * 86_400).expect("tidies");
        assert!(read(&store, 0, u64::MAX).is_empty());
        store.keep_past(&more).expect("writes");
        store.forget_learned().expect("forgets");
        assert!(read(&store, 0, u64::MAX).is_empty());
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    /// The window, the helper and the page of files open it at the same moment when Headroom starts.
    #[test]
    fn many_can_open_a_new_journal_at_once() {
        for round in 0..12 {
            let path = place(&format!("together{round}"));
            let gate = std::sync::Arc::new(std::sync::Barrier::new(6));
            let all: Vec<_> = (0..6)
                .map(|_| {
                    let (path, gate) = (path.clone(), gate.clone());
                    std::thread::spawn(move || {
                        gate.wait();
                        Store::open(&path).map(|(_, damaged)| damaged)
                    })
                })
                .collect();
            for one in all {
                assert!(!one.join().expect("ends").expect("opens"));
            }
            fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
        }
    }

    #[test]
    fn a_damaged_journal_is_kept_aside() {
        let path = place("damaged");
        fs::create_dir_all(path.parent().expect("folder")).expect("made");
        fs::write(
            &path,
            "this is not a journal, but it is long enough to look at. ".repeat(40),
        )
        .expect("written");
        let (store, was_damaged) = Store::open(&path).expect("opens");
        assert!(was_damaged && store.recent().expect("reads").is_empty());
        assert!(path.with_extension("damaged.db").exists());
        drop(store);
        fs::remove_dir_all(path.parent().expect("folder")).expect("removed");
    }

    #[test]
    fn a_place_that_cannot_be_written_is_an_error_not_a_surprise() {
        assert!(Store::open(&std::env::temp_dir()).is_err());
    }
}
