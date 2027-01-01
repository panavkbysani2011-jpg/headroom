//! What happens behind Tools, What takes up space, Installed apps, This laptop, Free memory and Power mode.
//! Everything slow runs on its own thread and answers through the window.

use crate::{
    app::Controller,
    develop, keeper,
    settings::{self, Settings},
    tasks::{Kind, Line},
    trial,
    ui::{
        BoxRow, Clean, CommandRow, DeepRow, FileRow, Main, PartFact, ProgramRow, SizeRow, Status,
        Tools, UpdateRow,
    },
};
use headroom_core::{
    boxes::Area,
    checkup::Level,
    commands::{self, COMMANDS, Facts, Fit, Label, Topic, fit},
    count_text,
    deep::{self, Detail, Inside},
    guard,
    programs::{self, Cooling, Program, Update, freed_text},
    size_text, small_size_text,
    store::may_run,
    story::Reading,
};
use headroom_win::{Installer, Place, PowerMode, Space};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// An answer from another thread.
#[derive(Debug)]
pub enum News {
    Facts(Box<Facts>),
    Ran {
        index: usize,
        worked: bool,
        text: String,
    },
    Develop(develop::Told),
    /// Files and bytes counted so far, and how much there is on that drive if that is known.
    Walked(usize, u64, Option<u64>),
    /// What Windows remembers of the last weeks, and every installed app.
    Since(Box<(Option<headroom_core::changed::Past>, Vec<Program>)>),
    Space(Box<Space>),
    /// Every installed app, and when it was last opened if Windows has counted that.
    Programs(Vec<(Program, Option<u64>)>),
    Updates(Result<Vec<Update>, String>),
    Updated(String, bool),
    Laptop(Vec<(&'static str, String, String)>),
    Deep(Box<Inside>),
    CoolStep(f32),
    Cooled(Option<Cooling>, Option<bool>),
    Freed(String, bool),
    /// Whether everything that this laptop sent is deleted online.
    Forgot(bool),
    /// Whether a report to the maker has arrived.
    Reported(bool),
    /// Whether the internet said which Headroom is the newest.
    Looked(bool),
    /// The minutes since midnight, for the picture on Home.
    Today(Vec<headroom_core::past::Minute>),
    /// Whether memory of Windows may be cleared, and whether the person was just asked.
    Deeper(bool, bool),
    /// Which app gave back how much.
    Gave(Vec<SizeRow>),
    /// Browsers in the background that could sleep, by name.
    Sleepy(String),
    Told(Box<crate::deeper::Told>),
    Account(crate::account::Told),
    Answer(&'static str, String),
    /// The volume or the brightness: before and now, in percent. Nothing if it cannot be changed here.
    Turned(headroom_core::reply::Knob, Option<(u8, u8)>),
    /// The answer to a question, read from one of the lists of Windows.
    Listed(&'static str, Box<headroom_core::reply::Reply>),
    Data(u32, Option<headroom_win::DataUsed>),
    Battery(Box<headroom_core::battery::Past>),
    File(Result<Box<headroom_win::What>, String>),
    /// The last 30 days, one hour of them, and the time somebody asked about.
    Past(Box<crate::past::Whole>),
    PastHour(u64, Vec<headroom_core::past::Minute>),
    PastAsked(u64, u64, Vec<headroom_core::past::Minute>),
    Heard(Option<Vec<headroom_win::Heard>>),
    Net(Box<crate::network::Seen>),
    Names(Vec<(std::net::IpAddr, Option<String>)>),
    Known(Box<headroom_core::begin::Known>),
    /// The number of the check, and one part of it.
    Whole(u32, crate::whole::Piece),
    Installers(Vec<Installer>),
    /// The one that was asked about, and what happened.
    Binned(Installer, Result<(), String>),
}

#[derive(Default)]
pub struct Kit {
    news: Arc<Mutex<VecDeque<News>>>,
    facts: Facts,
    stop_run: Arc<AtomicBool>,
    stop_look: Arc<AtomicBool>,
    stop_cool: Arc<AtomicBool>,
    space: Space,
    /// The way from its root to the folder that is open, each step a number in the list before.
    way: Vec<usize>,
    installed: Vec<(Program, Option<u64>)>,
    /// The ones on the page, in the same order.
    programs: Vec<Program>,
    deep: Vec<Detail>,
    updates: Vec<Update>,
    /// Old installers in Downloads.
    installers: Vec<Installer>,
    /// The search for updates has given a list.
    searched: bool,
}

impl Kit {
    /// The folder that is open in the map.
    fn folder(&self) -> PathBuf {
        let mut path = self.space.root.clone();
        let mut place = &self.space.tree;
        for index in &self.way {
            let Some(next) = place.inside.get(*index) else {
                break;
            };
            path.push(&next.name);
            place = next;
        }
        path
    }

    /// Name, size and last opening of the apps that Windows has not seen opened for so many seconds.
    pub fn unopened(&self, now: u64, long: u64) -> Vec<(String, u64, u64)> {
        let old = |last: &u64| now.saturating_sub(*last) >= long;
        self.installed
            .iter()
            .filter_map(|(p, last)| Some((p.name.clone(), p.size?, last.filter(old)?)))
            .collect()
    }
}

pub fn deep_rows(list: &[Detail]) -> ModelRc<DeepRow> {
    let rows = list.iter().map(|d| DeepRow {
        name: d.name.into(),
        value: d.value.as_str().into(),
        text: d.text.as_str().into(),
        trouble: d.level != Level::Good,
        button: d.place.map_or("", crate::doctor::place_button).into(),
    });
    model(rows.collect())
}

/// More than this is too much to read on a page.
const MOST_LETTERS: usize = 6000;
/// Boxes in the map of a folder, and lines below it.
const MOST_BOXES: usize = 20;
const MOST_LINES: usize = 60;
/// The map is this many times as wide as it is high.
pub const BOXES_WIDE: f64 = 2.2;

const NAMES: [&str; 3] = ["Save power", "Balanced", "Fast"];

fn mode_name(mode: u8) -> &'static str {
    NAMES.get(usize::from(mode)).copied().unwrap_or("Balanced")
}

pub fn mode_index() -> Option<u8> {
    let now = headroom_win::power_mode()?;
    let at = PowerMode::ALL.iter().position(|m| *m == now)?;
    u8::try_from(at).ok()
}

/// The remembered mode for the charger or for the battery.
fn before(settings: &mut Settings, plugged: bool) -> &mut Option<(u8, u64)> {
    if plugged {
        &mut settings.power_charger
    } else {
        &mut settings.power_battery
    }
}

/// What History shows about the power mode.
pub fn power_lines(settings: &Settings) -> Vec<Line> {
    let line = |batch, note: Option<(u8, u64)>, name: &str| {
        note.map(|(mode, at)| Line {
            kind: Kind::Power,
            batch,
            at,
            name: name.into(),
            what: format!("Changed from {}", mode_name(mode)),
            word: "In effect",
            note: String::new(),
            active: true,
            good: true,
        })
    };
    line(1, settings.power_charger, "Power mode with the charger")
        .into_iter()
        .chain(line(0, settings.power_battery, "Power mode on battery"))
        .collect()
}

/// Puts the power mode back for the power source in use, because Windows only changes that one.
/// Returns how many went back and how many could not.
pub fn restore_power() -> (usize, usize) {
    let mut settings = settings::load();
    let (mut back, mut left) = (0, 0);
    let now = headroom_win::plugged_in();
    for plugged in [true, false] {
        let Some((mode, _)) = *before(&mut settings, plugged) else {
            continue;
        };
        let mode = PowerMode::ALL.get(usize::from(mode));
        let done =
            now == Some(plugged) && mode.is_some_and(|m| headroom_win::set_power_mode(*m).is_ok());
        if done {
            *before(&mut settings, plugged) = None;
            back += 1;
        } else {
            left += 1;
        }
    }
    if back > 0 {
        // Without this note it would only be put back once more, to the same mode.
        let _ = settings::save(&settings);
    }
    (back, left)
}

pub fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn label_status(label: Label) -> Status {
    match label {
        Label::Look | Label::Safe => Status::Good,
        Label::Changes => Status::Unknown,
        Label::Careful => Status::Warning,
    }
}

fn command_rows(search: &str, facts: &Facts) -> Vec<CommandRow> {
    let found = commands::matching(search);
    let mut rows = Vec::new();
    let needed = |i: &usize| fit(COMMANDS[*i].need, facts).0 == Fit::Needed;
    // What may help now comes first, and only there.
    let first = found.iter().copied().filter(needed).collect();
    let mut groups: Vec<(&str, Vec<usize>)> = vec![("May help now", first)];
    for topic in Topic::ALL {
        let rest = found.iter().copied();
        let rest = rest.filter(|i| COMMANDS[*i].topic == topic && !needed(i));
        groups.push((topic.name(), rest.collect()));
    }
    for (mut heading, group) in groups {
        for index in group {
            let card = &COMMANDS[index];
            let (fits, why) = fit(card.need, facts);
            rows.push(CommandRow {
                index: index as i32,
                heading: std::mem::take(&mut heading).into(),
                name: card.name.into(),
                when: card.when.into(),
                what: card.what.into(),
                undo: card.undo.into(),
                time: card.time.into(),
                line: card.text().into(),
                label: card.label.word().into(),
                status: label_status(card.label),
                admin: card.admin,
                read_first: matches!(card.label, Label::Changes | Label::Careful),
                needed: fits == Fit::Needed,
                fit: match fits {
                    Fit::Needed => why.into(),
                    Fit::NotNow => format!("Not needed now. {why}").into(),
                    Fit::Open => "".into(),
                },
            });
        }
    }
    rows
}

/// Output as Windows gave it, without empty lines at the ends and not endlessly long.
fn tidy(text: &str) -> String {
    let text = text.replace('\r', "");
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    let text = lines.join("\n");
    let text = text.trim_matches('\n');
    if text.chars().count() <= MOST_LETTERS {
        return text.into();
    }
    let short: String = text.chars().take(MOST_LETTERS).collect();
    format!(
        "{short}\n\nOnly the first part is shown. Copy the command to see everything in a terminal."
    )
}

impl Controller {
    fn kit<T>(&self, act: impl FnOnce(&mut Kit) -> T) -> T {
        act(&mut self.state().borrow_mut().kit)
    }

    /// Runs on another thread and gives back news. Tests bring their own news, so nothing on their laptop is touched.
    pub fn apart(&self, work: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
        if cfg!(test) {
            return;
        }
        let (post, weak) = (self.kit(|k| k.news.clone()), self.window().clone());
        std::thread::spawn(move || {
            work(&|news| {
                if let Ok(mut list) = post.lock() {
                    list.push_back(news);
                }
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_tool_news());
            });
        });
    }

    /// Posts news from another thread, for work that was not started with `apart`.
    pub fn clone_news(&self) -> impl Fn(News) + Send + 'static {
        let post = self.kit(|k| k.news.clone());
        move |news| {
            if let Ok(mut list) = post.lock() {
                list.push_back(news);
            }
        }
    }

    /// Reads what a page needs when it opens.
    pub fn open_kit_page(&self, window: &Main) {
        use crate::ui::Page;
        let tools = window.global::<Tools>();
        match window.get_page() {
            Page::Fix => {
                self.show_commands(window);
                self.check_facts(window);
            }
            Page::Clean => {
                self.apart(|tell| tell(News::Installers(headroom_win::installers(keeper::now()))));
            }
            Page::Programs => {
                if tools.get_programs().row_count() == 0 {
                    tools.set_programs_note("Reading the list".into());
                }
                self.read_programs();
            }
            Page::Laptop => {
                // Settings may have changed since the last visit, the parts inside have not.
                let known = tools.get_laptop().row_count() > 0;
                let draining = self.draining();
                self.apart(move |tell| {
                    tell(News::Deep(Box::new(headroom_win::inside(draining))));
                    if !known {
                        tell(News::Laptop(headroom_win::laptop()));
                    }
                });
            }
            Page::Battery => {
                self.show_power(window);
                self.ask_battery(window);
            }
            Page::Network => self.ask_data(window),
            Page::Space => {
                if tools.get_roots().row_count() == 0 {
                    let drives = headroom_win::volumes().into_iter();
                    let names = drives.map(|v| v.name.into());
                    let all = std::iter::once("My files".into()).chain(names).collect();
                    tools.set_roots(model(all));
                }
                // Whoever opens this page wants to see it, so nobody has to press a button first.
                if tools.get_boxes().row_count() == 0
                    && !tools.get_looking()
                    && tools.get_space_note().is_empty()
                {
                    self.look_for_space(window);
                }
            }
            _ => {}
        }
        if window.get_page() != Page::Laptop {
            // Nobody watches it any more, and it keeps the laptop busy.
            self.kit(|k| k.stop_cool.store(true, Ordering::Relaxed));
            tools.set_cooling(false);
        }
    }

    pub fn show_deep(&self, window: &Main, inside: &Inside) {
        let tools = window.global::<Tools>();
        let list = deep::inspect(inside);
        let bad = list.iter().filter(|d| d.level != Level::Good).count();
        tools.set_deep_title(
            match bad {
                0 => format!("{} things looked at, all fine", list.len()),
                1 => format!("1 of {} things may slow it down", list.len()),
                n => format!("{n} of {} things may slow it down", list.len()),
            }
            .into(),
        );
        tools.set_deep(deep_rows(&list));
        let usual = |which| {
            let state = self.state().borrow();
            let mut all = state.watchdog.memory.usual.iter();
            let found = all.find(|(r, _)| *r == which);
            found.and_then(|(_, pair)| *pair)
        };
        let advice = deep::upgrade(
            inside.memory,
            usual(Reading::Memory),
            usual(Reading::Drive),
            inside.slow_drive,
        );
        let (title, text) = advice.unwrap_or_default();
        tools.set_upgrade_title(title.into());
        tools.set_upgrade_text(text.into());
        self.kit(|k| k.deep = list);
    }

    fn check_facts(&self, window: &Main) {
        window
            .global::<Tools>()
            .set_checked("Checking what your laptop needs now".into());
        self.apart(|tell| tell(News::Facts(Box::new(headroom_win::command_facts()))));
    }

    fn show_commands(&self, window: &Main) {
        let tools = window.global::<Tools>();
        let rows = self.kit(|k| command_rows(&tools.get_search(), &k.facts));
        let mut all = self.kit(|k| command_rows("", &k.facts));
        all.sort_by_key(|row| row.index);
        let known = tools.get_all();
        if known.row_count() == all.len() {
            for (i, row) in all.into_iter().enumerate() {
                if known.row_data(i).as_ref() != Some(&row) {
                    known.set_row_data(i, row);
                }
            }
        } else {
            tools.set_all(model(all));
        }
        // Same cards in the same places: only change what is different, so an open explanation stays open.
        let shown = tools.get_commands();
        let same = shown.row_count() == rows.len()
            && shown.iter().zip(&rows).all(|(a, b)| a.index == b.index);
        if same {
            for (i, row) in rows.into_iter().enumerate() {
                if shown.row_data(i).as_ref() != Some(&row) {
                    shown.set_row_data(i, row);
                }
            }
        } else {
            tools.set_commands(model(rows));
        }
    }

    pub fn show_power(&self, window: &Main) {
        let tools = window.global::<Tools>();
        let (mode, plugged) = (mode_index(), headroom_win::plugged_in());
        let plan = !cfg!(test) && headroom_win::power_plan_decides();
        tools.set_power_fixed(plan);
        tools.set_power(mode.map_or(-1, i32::from));
        tools.set_power_note(
            match (mode, plugged) {
                _ if plan => "This laptop does not use the power plan Balanced, and then Windows ignores the power mode. To use it, choose Balanced in the Control Panel under Power Options. A plan such as High performance uses more battery.",
                (None, _) => "Windows does not tell the power mode of this laptop.",
                (_, Some(true)) => "The same switch as in Windows Settings. This is the mode with the charger in. Windows remembers another one for the battery.",
                (_, Some(false)) => "The same switch as in Windows Settings. This is the mode on battery. Windows remembers another one for the charger.",
                _ => "The same switch as in Windows Settings. Save power lasts longer, Fast works harder and gets warmer.",
            }
            .into(),
        );
        let old = plugged.and_then(|p| *before(&mut self.state().borrow_mut().settings, p));
        tools.set_power_back(old.map_or("".into(), |(mode, _)| {
            format!("Put it back to {}", mode_name(mode)).into()
        }));
    }

    fn choose_power(&self, window: &Main, index: i32) {
        let Some(mode) = usize::try_from(index)
            .ok()
            .and_then(|i| PowerMode::ALL.get(i))
        else {
            return;
        };
        let (Some(was), Some(plugged)) = (mode_index(), headroom_win::plugged_in()) else {
            return self.toast(
                window,
                "Windows does not tell the power mode, so Headroom leaves it alone.",
                "",
            );
        };
        if i32::from(was) == index || cfg!(test) {
            return;
        }
        let worked = self.use_mode(window, (*mode, was, plugged));
        let said = if worked {
            "The power mode is changed. You can put it back here or under Changes made."
        } else {
            "Windows did not allow it. Some makers' own apps decide this instead."
        };
        self.toast(window, said, "");
    }

    /// For the person's own rules, which say themselves what they do.
    pub fn set_mode(&self, window: &Main, index: u8) {
        let mode = PowerMode::ALL.get(usize::from(index)).copied();
        if let (Some(mode), Some(was), Some(plugged)) =
            (mode, mode_index(), headroom_win::plugged_in())
            && was != index
            && !cfg!(test)
        {
            self.use_mode(window, (mode, was, plugged));
        }
    }

    fn use_mode(&self, window: &Main, (mode, was, plugged): (PowerMode, u8, bool)) -> bool {
        // Written down first, so it can be undone even after a power cut.
        self.change(window, |s| {
            before(s, plugged).get_or_insert((was, keeper::now()));
        });
        let worked =
            headroom_win::set_power_mode(mode).is_ok() && headroom_win::power_mode() == Some(mode);
        let back = mode_index();
        self.change(window, |s| {
            let note = before(s, plugged);
            if note.is_some_and(|(old, _)| Some(old) == back) {
                *note = None;
            }
        });
        self.show_power(window);
        self.show_changes(window);
        worked
    }

    /// Batch 1 is the mode with the charger, 0 the one on battery.
    pub fn undo_power(&self, window: &Main, batch: i32) {
        let plugged = batch == 1;
        let old = *before(&mut self.state().borrow_mut().settings, plugged);
        let Some((mode, _)) = old else {
            return;
        };
        if headroom_win::plugged_in() != Some(plugged) {
            let first = if plugged {
                "Plug in the charger first. Windows only changes the mode in use."
            } else {
                "Unplug the charger first. Windows only changes the mode in use."
            };
            return self.toast(window, first, "");
        }
        let mode = PowerMode::ALL.get(usize::from(mode));
        let worked = !cfg!(test) && mode.is_some_and(|m| headroom_win::set_power_mode(*m).is_ok());
        if worked {
            self.change(window, |s| *before(s, plugged) = None);
        }
        self.show_power(window);
        self.show_changes(window);
        let said = if worked {
            "The power mode is as it was."
        } else {
            "Windows did not allow it. Change it in Windows Settings."
        };
        self.toast(window, said, "");
    }

    pub fn undo_power_now(&self, window: &Main) {
        let lines = power_lines(&self.state().borrow().settings);
        let now = headroom_win::plugged_in();
        for line in lines {
            if now == Some(line.batch == 1) {
                self.undo_power(window, i32::try_from(line.batch).unwrap_or_default());
            }
        }
    }

    pub fn connect_kit(&self, window: &Main) {
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window);
                }
            }
        };
        let with = |act: fn(&Controller, &Main, i32)| {
            let this = self.clone();
            move |index| {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window, index);
                }
            }
        };
        window.on_tool_news(on(|this, window| {
            let post = this.kit(|k| k.news.clone());
            while let Some(news) = post.lock().ok().and_then(|mut list| list.pop_front()) {
                this.show_kit(window, news);
            }
        }));
        let tools = window.global::<Tools>();
        let this = self.clone();
        tools.on_searched(move |text| {
            if let Some(window) = this.window().upgrade() {
                crate::app::show_topics(&window, &text);
                this.show_commands(&window);
            }
        });
        tools.on_check(on(|this, window| this.check_facts(window)));
        tools.on_copied(on(|this, window| this.toast(window, "Copied.", "")));
        tools.on_run(with(|this, window, index| this.run_command(window, index)));
        tools.on_stop(on(|this, _| {
            this.kit(|k| k.stop_run.store(true, Ordering::Relaxed));
        }));
        tools.on_look(on(|this, window| this.look_for_space(window)));
        tools.on_stop_look(on(|this, window| {
            this.kit(|k| k.stop_look.store(true, Ordering::Relaxed));
            let tools = window.global::<Tools>();
            tools.set_looking(false);
            tools.set_space_note("Stopped.".into());
        }));
        let this = self.clone();
        tools.on_show(move |list, index| {
            let path = this.kit(|k| {
                let at = usize::try_from(index).ok()?;
                match list {
                    1 => k.space.large.get(at).map(|f| f.0.clone()),
                    _ => k.space.caches.get(at).map(|f| f.2.clone()),
                }
            });
            if let (Some(path), Some(window)) = (path, this.window().upgrade()) {
                this.show_in_windows(&window, &path);
            }
        });
        tools.on_open_box(with(|this, window, index| this.open_box(window, index)));
        tools.on_show_here(on(|this, window| {
            this.show_in_windows(window, &this.kit(|k| k.folder()));
        }));
        tools.on_up_to(with(|this, window, steps| {
            this.kit(|k| k.way.truncate(usize::try_from(steps).unwrap_or(0)));
            this.show_map(window);
        }));
        tools.on_choose_root(with(|this, window, index| {
            window.global::<Tools>().set_root(index);
            this.look_for_space(window);
        }));
        tools.on_uninstall(with(|this, window, index| {
            let program = this.kit(|k| k.programs.get(usize::try_from(index).ok()?).cloned());
            let Some(program) = program else {
                return;
            };
            let started = !cfg!(test) && headroom_win::start_uninstaller(&program);
            let said = if started {
                format!("The uninstaller of {} is open. Follow its steps.", program.name)
            } else {
                format!("The uninstaller of {} did not start. Remove it in Windows Settings under Apps.", program.name)
            };
            this.toast(window, &said, "");
        }));
        let this = self.clone();
        window.global::<Clean>().on_to_bin(move |index| {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let one = this.kit(|k| k.installers.get(usize::try_from(index).ok()?).cloned());
            if let Some(one) = one {
                let owner = crate::app::native_handle(window.window()).unwrap_or(0);
                this.apart(move |tell| {
                    let done = headroom_win::installer_to_the_bin(&one, owner);
                    tell(News::Binned(one, done.map_err(|e| e.to_string())));
                });
            }
        });
        tools.on_choose_programs(with(|this, window, only| {
            window.global::<Tools>().set_programs_only(only);
            this.show_programs(window);
        }));
        tools.on_find_updates(on(|this, window| {
            let tools = window.global::<Tools>();
            tools.set_updates_busy(true);
            tools.set_updates_note("Asking Windows' package manager. This can take a minute.".into());
            this.apart(|tell| {
                let answer = headroom_win::list_updates(&AtomicBool::new(false));
                tell(News::Updates(match answer {
                    Err(_) => Err("This Windows has no package manager. Update App Installer in the Microsoft Store and try again.".into()),
                    Ok((worked, text)) => {
                        let list = programs::updates(&text);
                        if worked || !list.is_empty() {
                            Ok(list)
                        } else {
                            Err("The package manager gave no list. Check the internet. If you never used it, open a terminal, type winget upgrade once and read its terms.".into())
                        }
                    }
                }));
            });
        }));
        tools.on_update(with(|this, window, index| {
            let id = this.kit(|k| {
                k.updates
                    .get(usize::try_from(index).ok()?)
                    .map(|u| u.id.clone())
            });
            let rows = window.global::<Tools>().get_updates();
            if let (Some(id), Ok(at)) = (id, usize::try_from(index)) {
                if let Some(mut row) = rows.row_data(at) {
                    row.busy = true;
                    rows.set_row_data(at, row);
                }
                this.apart(move |tell| {
                    let worked = headroom_win::update_app(&id).unwrap_or(false);
                    tell(News::Updated(id, worked));
                });
            }
        }));
        tools.on_cool(on(|this, window| this.start_cooling(window)));
        tools.on_stop_cool(on(|this, window| {
            this.kit(|k| k.stop_cool.store(true, Ordering::Relaxed));
            window.global::<Tools>().set_cooling(false);
        }));
        tools.on_open_deep(with(|this, window, index| {
            let place = this.kit(|k| k.deep.get(index as usize).and_then(|d| d.place));
            if let Some(place) = place {
                this.open_place(window, place);
            }
        }));
        tools.on_free(on(|this, window| this.free_memory(window)));
        tools.on_let_sleep(on(|this, window| {
            this.change(window, |s| s.sleep_browsers = true);
            window.global::<Tools>().set_sleepy("".into());
            this.toast(window, "Browsers sleep after ten unused minutes from now on. You can change that in Settings, Automatic help.", "");
        }));
        let weak = window.as_weak();
        tools.on_feels_faster(move |faster| {
            if let Some(window) = weak.upgrade() {
                window.global::<Tools>().set_felt(2);
            }
            crate::letters::note(&headroom_core::letter::Thing {
                helped: Some(faster),
                place: Some("feels-faster".into()),
                ..crate::letters::thing("button")
            });
        });
        let this = self.clone();
        tools.on_allow_deeper(move |wanted| {
            if let Some(window) = this.window().upgrade() {
                this.allow_deeper(&window, wanted);
            }
        });
        self.apart(|tell| tell(News::Deeper(headroom_win::can_purge(), false)));
        tools.on_choose_power(with(|this, window, index| this.choose_power(window, index)));
        tools.on_undo_power(on(|this, window| {
            let plugged = headroom_win::plugged_in() == Some(true);
            this.undo_power(window, i32::from(plugged));
        }));
    }

    fn run_command(&self, window: &Main, index: i32) {
        let Some((at, card)) = usize::try_from(index)
            .ok()
            .and_then(|i| Some((i, COMMANDS.get(i)?)))
            .filter(|(_, card)| may_run(card))
        else {
            return;
        };
        let tools = window.global::<Tools>();
        if tools.get_running() >= 0 {
            return;
        }
        tools.set_running(index);
        tools.set_answered(-1);
        let stop = Arc::new(AtomicBool::new(false));
        self.kit(|k| k.stop_run = stop.clone());
        self.apart(move |tell| {
            let (worked, text) = if card.admin {
                (headroom_win::run_as_admin(card), String::new())
            } else {
                headroom_win::run_card(card, &stop).unwrap_or_default()
            };
            tell(News::Ran {
                index: at,
                worked,
                text,
            });
        });
    }

    fn look_for_space(&self, window: &Main) {
        let tools = window.global::<Tools>();
        tools.set_looking(true);
        tools.set_space_note("Counting. Nothing is changed.".into());
        let root = usize::try_from(tools.get_root()).unwrap_or(0);
        // The first is the person's own folder, the others are drives.
        let drive = tools.get_roots().row_data(root).filter(|_| root > 0);
        let stop = Arc::new(AtomicBool::new(false));
        self.kit(|k| {
            // Two at once would only fight for the drive.
            k.stop_look.store(true, Ordering::Relaxed);
            k.stop_look = stop.clone();
        });
        let drive = drive.map(String::from);
        tools.set_pile(0);
        tools.set_counted("".into());
        let from = drive
            .as_ref()
            .map(|name| PathBuf::from(format!("{name}\\")));
        self.apart(move |tell| {
            let home = || std::env::var_os("USERPROFILE").map(PathBuf::from);
            let own = from.is_none();
            let Some(root) = from.or_else(home) else {
                return;
            };
            let seen = headroom_win::Counted::default();
            let all = drive.and_then(|name| {
                let volume = headroom_win::volumes()
                    .into_iter()
                    .find(|v| v.name == name)?;
                Some(volume.total.saturating_sub(volume.free))
            });
            let done = AtomicBool::new(false);
            let found = std::thread::scope(|scope| {
                let work = scope.spawn(|| {
                    let found = headroom_win::space(&root, own, &stop, &seen);
                    done.store(true, Ordering::Relaxed);
                    found
                });
                while !done.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(300));
                    if !stop.load(Ordering::Relaxed) {
                        let (files, bytes) = seen.so_far();
                        tell(News::Walked(files, bytes, all));
                    }
                }
                work.join().ok().flatten()
            });
            if let Some(found) = found {
                tell(News::Space(Box::new(found)));
            }
        });
    }

    fn start_cooling(&self, window: &Main) {
        let tools = window.global::<Tools>();
        tools.set_cooling(true);
        tools.set_cooling_share(0.0);
        tools.set_cooling_title("".into());
        let stop = Arc::new(AtomicBool::new(false));
        self.kit(|k| k.stop_cool = stop.clone());
        self.apart(move |tell| {
            let plugged = headroom_win::plugged_in();
            let result = trial::strain(&stop, &|share| tell(News::CoolStep(share)));
            if !stop.load(Ordering::Relaxed) {
                tell(News::Cooled(result, plugged));
            }
        });
    }

    fn allow_deeper(&self, window: &Main, wanted: bool) {
        window.global::<Tools>().set_deeper_asking(true);
        self.apart(move |tell| tell(News::Deeper(headroom_win::ask_purge(wanted), true)));
    }

    fn free_memory(&self, window: &Main) {
        let tools = window.global::<Tools>();
        tools.set_freeing(true);
        tools.set_freed("".into());
        // One answer is enough until Headroom starts again.
        if tools.get_felt() != 2 {
            tools.set_felt(0);
        }
        tools.set_gave(ModelRc::default());
        tools.set_sleepy("".into());
        let (protected, keeps, asks) = {
            let state = self.state().borrow();
            let rules = state.settings.rules();
            let keeps = rules.on && !rules.skip.contains(&headroom_core::smooth::Cause::Memory);
            let asks = rules.on && !rules.sleep;
            (state.settings.protected.clone(), keeps, asks)
        };
        self.order(keeper::Order::Hold);
        self.apart(move |tell| {
            let sorry = "Windows did not say how much memory is free, so nothing was done.";
            let Some(before) = headroom_win::free_memory() else {
                return tell(News::Freed(sorry.into(), true));
            };
            if headroom_win::running().map_or(true, |all| guard::standing_down(&all)) {
                let exam =
                    "Exam or anti-cheat software is running, so Headroom touches nothing now.";
                return tell(News::Freed(exam.into(), true));
            }
            // Read before, because Windows gives no list of who gave back what.
            let full = headroom_win::processes().unwrap_or_default();
            let mut asked = headroom_win::trim_apps(&protected);
            if headroom_win::can_purge() {
                let leave = headroom_win::left_alone(&protected);
                if headroom_win::purge(headroom_win::USUAL, &leave) {
                    asked = { full.iter() }
                        .map(|p| headroom_core::plain_name(&p.name))
                        .collect();
                    asked.sort();
                    asked.dedup();
                }
            }
            let mut had: HashMap<String, u64> = HashMap::new();
            for process in full {
                *had.entry(headroom_core::plain_name(&process.name))
                    .or_insert(0) += process.memory;
            }
            std::thread::sleep(Duration::from_secs(1));
            let has = headroom_win::held(&asked);
            tell(News::Gave(gave(&asked, &had, &has, None)));
            let after = headroom_win::free_memory().unwrap_or(before);
            let first = freed_text(before, after, None, keeps);
            let useful = after.saturating_sub(before) >= 50 << 20;
            crate::letters::note(&headroom_core::letter::Thing {
                by_itself: Some(false),
                helped: Some(useful),
                freed: Some((before, after)),
                ..crate::letters::thing("freed")
            });
            if asks {
                tell(News::Sleepy(sleepy(&had)));
            }
            tell(News::Freed(first, !useful));
            if useful {
                std::thread::sleep(Duration::from_secs(60));
                let later = headroom_win::free_memory();
                tell(News::Freed(freed_text(before, after, later, keeps), true));
                let later = headroom_win::held(&asked);
                tell(News::Gave(gave(&asked, &had, &has, Some(&later))));
            }
        });
    }

    pub fn show_kit(&self, window: &Main, news: News) {
        let tools = window.global::<Tools>();
        match news {
            News::Answer(id, text) => self.answered(window, id, text),
            News::Turned(what, values) => self.show_turned(window, what, values),
            News::Listed(id, reply) => self.show_listed(window, id, *reply),
            News::Account(told) => self.show_account(window, told),
            News::Told(told) => self.told_deeper(window, *told),
            News::Forgot(gone) => self.forgot(window, gone),
            News::Reported(arrived) => self.reported(window, arrived),
            News::Looked(reached) => self.show_newer(window, Some(reached)),
            News::Deeper(on, asked) => {
                let had = tools.get_deeper();
                tools.set_deeper_asking(false);
                tools.set_deeper(on);
                if asked && on && !had && window.get_tour() < 0 {
                    self.free_memory(window);
                } else if asked && on == had {
                    let text = "Nothing was changed. Windows did not get a yes.";
                    self.toast(window, text, "");
                }
            }
            News::Battery(past) => crate::deeper::show_battery(window, &past),
            News::File(what) => self.show_file(window, what),
            News::Past(whole) => self.past_read(window, *whole),
            News::PastHour(hour, minutes) => self.past_hour(window, hour, minutes),
            News::PastAsked(from, to, minutes) => self.answer_past(window, from, to, &minutes),
            News::Heard(list) => self.show_heard(window, list),
            News::Net(seen) => self.network_seen(window, *seen),
            News::Names(names) => self.names_known(window, names),
            News::Known(known) => self.begin_known(window, *known),
            News::Whole(number, piece) => self.whole_piece(window, number, piece),
            News::Since(read) => self.show_since(window, read.0.as_ref(), &read.1),
            News::Data(days, used) => self.show_data(window, days, used),
            News::Facts(facts) => {
                let needed = COMMANDS
                    .iter()
                    .filter(|c| fit(c.need, &facts).0 == Fit::Needed);
                tools.set_checked(match needed.count() {
                    0 => "Checked just now. Your laptop does not need any of these. They are here for when something goes wrong.".into(),
                    1 => "Checked just now. 1 tool may help. It is shown first.".into(),
                    n => format!("Checked just now. {n} tools may help. They are shown first.").into(),
                });
                self.kit(|k| k.facts = *facts);
                self.show_commands(window);
            }
            News::Ran {
                index,
                worked,
                text,
            } => {
                let card = &COMMANDS[index];
                tools.set_running(-1);
                tools.set_worked(worked);
                tools.set_said(
                    match (worked, card.admin, card.label == Label::Look) {
                        (true, true, _) => "Started in its own window. Read the result there.",
                        (false, true, _) => {
                            "Not started. You or Windows said no. Nothing was changed."
                        }
                        (true, false, true) => "Here is what Windows says:",
                        (true, false, false) => "Done.",
                        (false, false, _) => {
                            "It stopped before it was finished, or Windows reported a problem."
                        }
                    }
                    .into(),
                );
                tools.set_output(tidy(&text).into());
                tools.set_answered(index as i32);
                if card.label != Label::Look && !card.admin {
                    self.check_facts(window);
                }
            }
            News::Walked(count, bytes, all) if tools.get_looking() => {
                let (put, each) = headroom_core::pile::pile(bytes, all);
                tools.set_pile(put as i32);
                tools.set_pile_note(each.into());
                tools.set_counted(headroom_core::size_text(bytes).into());
                tools.set_space_note(
                    format!(
                        "Counted {} files so far. Nothing is changed.",
                        count_text(count as u64)
                    )
                    .into(),
                );
            }
            News::Walked(..) => {}
            News::Develop(told) => self.show_develop(window, told),
            News::Space(space) => self.show_space(window, *space),
            News::Programs(list) => {
                self.kit(|k| k.installed = list);
                self.show_programs(window);
                self.show_begin(window);
            }
            News::Updates(answer) => {
                tools.set_updates_busy(false);
                self.kit(|k| k.searched |= answer.is_ok());
                let list = match answer {
                    Ok(list) => {
                        tools.set_updates_note(match list.len() {
                            0 => "Windows' package manager knows no newer version of your apps."
                                .into(),
                            1 => "1 app has an update.".into(),
                            n => format!("{n} apps have an update.").into(),
                        });
                        list
                    }
                    Err(why) => {
                        tools.set_updates_note(why.into());
                        Vec::new()
                    }
                };
                let rows = list.iter().map(|u| UpdateRow {
                    name: u.name.as_str().into(),
                    detail: format!("{} to {}", u.now, u.new).into(),
                    busy: false,
                });
                tools.set_updates(model(rows.collect()));
                self.kit(|k| k.updates = list);
            }
            News::Updated(id, worked) => {
                let at = self.kit(|k| k.updates.iter().position(|u| u.id == id));
                let rows = tools.get_updates();
                if let Some((at, mut row)) = at.and_then(|at| Some((at, rows.row_data(at)?))) {
                    let name = row.name.clone();
                    if worked {
                        let kept = rows.iter().enumerate().filter(|(i, _)| *i != at);
                        let kept = kept.map(|(_, r)| r).collect();
                        self.kit(|k| k.updates.remove(at));
                        tools.set_updates(model(kept));
                        self.toast(window, &format!("{name} is up to date."), "");
                    } else {
                        row.busy = false;
                        rows.set_row_data(at, row);
                        self.toast(window, &format!("{name} was not updated. Close it and try again, or update it inside the app."), "");
                    }
                }
            }
            News::Laptop(list) => {
                let text: Vec<String> = list.iter().map(|(n, v, _)| format!("{n}: {v}")).collect();
                tools.set_laptop_text(text.join("\r\n").into());
                let rows = list.into_iter().map(|(name, value, meaning)| PartFact {
                    name: name.into(),
                    value: value.into(),
                    meaning: meaning.into(),
                });
                tools.set_laptop(model(rows.collect()));
            }
            News::Deep(inside) => self.show_deep(window, &inside),
            News::CoolStep(share) => tools.set_cooling_share(share),
            News::Cooled(result, plugged) => {
                tools.set_cooling(false);
                let (title, mut text) = result.map_or_else(
                    || ("The check could not run", "Exam software is running, or Windows ended it early. Nothing was changed.".into()),
                    |c| c.words(),
                );
                if plugged == Some(false) {
                    text += " It ran on battery, where many laptops hold back on purpose. Try it with the charger too.";
                }
                tools.set_cooling_title(title.into());
                tools.set_cooling_text(text.into());
            }
            News::Installers(list) => {
                self.kit(|k| k.installers = list);
                self.show_installers(window);
            }
            News::Binned(one, done) => {
                let name = one.path.file_name().unwrap_or_default();
                let name = name.to_string_lossy().into_owned();
                match done {
                    Ok(()) => {
                        self.kit(|k| k.installers.retain(|i| i.path != one.path));
                        let text =
                            format!("{name} is in the Recycle Bin. You can get it back there.");
                        self.toast(window, &text, "");
                    }
                    Err(why) => self.toast(window, &format!("{name} stays. {why}."), ""),
                }
                self.show_installers(window);
            }
            News::Today(minutes) => self.show_band(window, &minutes),
            News::Gave(rows) => tools.set_gave(model(rows)),
            News::Sleepy(names) => tools.set_sleepy(names.into()),
            News::Freed(text, done) => {
                self.freed(window, &text);
                tools.set_freed(text.into());
                tools.set_freeing(!done);
                // Asked only where it came to something, and where the answer may be sent.
                if !done && tools.get_felt() == 0 && self.state().borrow().settings.sharing {
                    tools.set_felt(1);
                }
            }
        }
    }

    fn show_installers(&self, window: &Main) {
        let ui = window.global::<Clean>();
        let now = keeper::now();
        let (rows, size) = self.kit(|k| {
            let rows = k.installers.iter().map(|i| FileRow {
                name: { i.path.file_name().unwrap_or_default() }
                    .to_string_lossy()
                    .as_ref()
                    .into(),
                place: format!("Downloaded {}", keeper::ago(i.at, now)).into(),
                size: small_size_text(i.size).into(),
            });
            let size: u64 = k.installers.iter().map(|i| i.size).sum();
            (rows.collect::<Vec<_>>(), size)
        });
        ui.set_installers_text(
            match rows.len() {
                0 => String::new(),
                1 => format!("1 installer in Downloads, {}", size_text(size)),
                n => format!("{n} installers in Downloads, {} together", size_text(size)),
            }
            .into(),
        );
        ui.set_installers(model(rows));
    }

    /// Installed apps and those not opened for `long` seconds, and how many updates wait. None before each was read.
    pub fn apps_known(&self, now: u64, long: u64) -> (Option<(usize, usize)>, Option<usize>) {
        self.kit(|k| {
            let old = |last: &Option<u64>| last.is_some_and(|l| now.saturating_sub(l) >= long);
            let apps = (!k.installed.is_empty()).then(|| {
                let unused = k.installed.iter().filter(|(_, last)| old(last)).count();
                (k.installed.len(), unused)
            });
            (apps, k.searched.then_some(k.updates.len()))
        })
    }

    /// The list of installed apps, all of them or those that were not opened for a long time.
    pub fn read_programs(&self) {
        self.apart(|tell| {
            let opened = headroom_win::opened();
            let list = headroom_win::programs().into_iter().map(|p| {
                let last = programs::last_opened(&p, &opened);
                (p, last)
            });
            tell(News::Programs(list.collect()));
        });
    }

    fn show_programs(&self, window: &Main) {
        const LONG: u64 = 90 * 86_400;
        let tools = window.global::<Tools>();
        let now = keeper::now();
        let old = tools.get_programs_only() == 1;
        let shown: Vec<(Program, Option<u64>)> = self.kit(|k| {
            let all = k.installed.iter();
            all.filter(|(_, last)| !old || last.is_some_and(|l| now.saturating_sub(l) >= LONG))
                .cloned()
                .collect()
        });
        let known: u64 = shown.iter().filter_map(|(p, _)| p.size).sum();
        let note = match (shown.len(), old) {
            (0, true) => {
                "Every app that Windows counts was opened in the last 90 days.".to_string()
            }
            (1, true) => format!(
                "1 app was last opened more than 90 days ago, about {}.",
                size_text(known)
            ),
            (n, true) => format!(
                "{n} apps were last opened more than 90 days ago, about {}. The largest are first.",
                size_text(known)
            ),
            (n, false) => format!(
                "{n} apps, about {}. The largest are first.",
                size_text(known)
            ),
        };
        tools.set_programs_note(note.into());
        let rows = shown.iter().map(|(p, last)| {
            let opened = last.map_or(String::new(), |l| format!("Opened {}", keeper::ago(l, now)));
            let about = [opened.as_str(), p.maker.as_str(), p.version.as_str()];
            let about: Vec<&str> = about.into_iter().filter(|t| !t.is_empty()).collect();
            ProgramRow {
                name: p.name.as_str().into(),
                detail: about.join(", ").into(),
                size: p.size.map_or("Not known".into(), small_size_text).into(),
            }
        });
        tools.set_programs(model(rows.collect()));
        self.kit(|k| k.programs = shown.into_iter().map(|(p, _)| p).collect());
    }

    fn show_space(&self, window: &Main, space: Space) {
        let tools = window.global::<Tools>();
        let part =
            |path: Option<&std::ffi::OsStr>| path.unwrap_or_default().to_string_lossy().to_string();
        let large = space.large.iter().map(|(path, size)| SizeRow {
            name: part(path.file_name()).into(),
            detail: part(path.parent().map(|p| p.as_os_str())).into(),
            size: size_text(*size).into(),
            share: 0.0,
        });
        tools.set_large(model(large.collect()));
        let caches = space.caches.iter().map(|(name, how, _, size)| SizeRow {
            name: (*name).into(),
            detail: (*how).into(),
            size: small_size_text(*size).into(),
            share: 0.0,
        });
        tools.set_caches(model(caches.collect()));
        let note = format!(
            "Read {} files with {} together.{}",
            count_text(space.tree.files),
            size_text(space.tree.size),
            unseen(&space).unwrap_or_default()
        );
        tools.set_space_note(note.into());
        tools.set_looking(false);
        show_grown(&tools, &space);
        self.kit(|k| {
            k.space = space;
            k.way.clear();
        });
        self.show_map(window);
    }

    /// The folder that is open in the map: its way, its boxes and its list.
    fn show_map(&self, window: &Main) {
        let tools = window.global::<Tools>();
        let (way, rows, about) = self.kit(|k| {
            let mut names = vec![root_name(&k.space.root)];
            let mut place = &k.space.tree;
            for index in &k.way {
                let Some(next) = place.inside.get(*index) else {
                    break;
                };
                names.push(next.name.clone().into());
                place = next;
            }
            (names, box_rows(place), place_text(place))
        });
        tools.set_way(model(way));
        tools.set_boxes(model(rows));
        tools.set_place_note(about.into());
    }

    fn open_box(&self, window: &Main, index: i32) {
        let file = self.kit(|k| {
            let index = usize::try_from(index).ok()?;
            let one = place_at(&k.space.tree, &k.way)?.inside.get(index)?;
            // An empty map would say nothing, so Windows shows such a folder.
            if one.folder && !one.inside.is_empty() {
                k.way.push(index);
                return None;
            }
            Some(k.folder().join(&one.name))
        });
        match file {
            Some(path) if !path.is_dir() => self.look_at_file(window, &path),
            Some(path) => self.show_in_windows(window, &path),
            None => self.show_map(window),
        }
    }

    pub fn show_in_windows(&self, window: &Main, path: &std::path::Path) {
        if cfg!(test) || headroom_win::show_in_folder(path).is_err() {
            self.toast(window, "Windows could not open the folder.", "");
        }
    }
}

/// Which browsers are open and not in front, and hold enough to be worth it.
fn sleepy(had: &HashMap<String, u64>) -> String {
    let front = headroom_win::front();
    let open = headroom_core::hold::BROWSERS.iter().filter(|b| {
        front.as_deref() != Some(**b) && had.get(**b).is_some_and(|held| *held >= 100 << 20)
    });
    let names: Vec<String> = open.map(|b| headroom_core::diagnose::plain(b)).collect();
    names.join(" and ")
}

/// What each app gave back after it was asked, and whether it still does a minute later. Largest first.
fn gave(
    asked: &[String],
    had: &HashMap<String, u64>,
    has: &HashMap<String, u64>,
    later: Option<&HashMap<String, u64>>,
) -> Vec<SizeRow> {
    const WORTH: u64 = 10 << 20;
    // Less would be a long list that says nothing.
    const MOST: usize = 10;
    let mut list: Vec<(&String, u64, u64)> = asked
        .iter()
        .filter_map(|app| {
            let (before, after) = (*had.get(app)?, *has.get(app)?);
            let given = before.saturating_sub(after);
            (given >= WORTH).then_some((app, before, given))
        })
        .collect();
    list.sort_by_key(|(_, _, given)| std::cmp::Reverse(*given));
    let most = list.first().map_or(1, |l| l.2) as f32;
    { list.into_iter().take(MOST) }
        .map(|(app, before, given)| {
            let back = later
                .and_then(|l| l.get(app))
                .map(|now| given.saturating_sub(before.saturating_sub(*now)));
            SizeRow {
                name: app.as_str().into(),
                detail: match back {
                    None => format!("Held {} before.", small_size_text(before)),
                    Some(back) if back < WORTH => {
                        "A minute later it still did without it.".to_string()
                    }
                    Some(back) => format!("Took {} of it back in a minute.", small_size_text(back)),
                }
                .into(),
                size: small_size_text(given).into(),
                share: given as f32 / most,
            }
        })
        .collect()
}

/// Folders with their way, down to the second step. Smaller ones are not worth a line in the record.
fn folders(space: &Space) -> Vec<(String, u64)> {
    const WORTH: u64 = 50 << 20;
    let mut list = Vec::new();
    for outer in space.tree.inside.iter().filter(|p| p.folder) {
        for inner in outer.inside.iter().filter(|p| p.folder && p.size >= WORTH) {
            list.push((format!(r"{}\{}", outer.name, inner.name), inner.size));
        }
        if outer.size >= WORTH {
            list.push((outer.name.clone(), outer.size));
        }
    }
    list
}

/// Compares with the last look at the same place that is old enough, and writes this one down when that is a week old.
fn show_grown(tools: &Tools, space: &Space) {
    const WEEK: u64 = 7 * 86_400;
    // The pictures and tests must not write into the person's record.
    if cfg!(test) || space.tree.files == 0 {
        return;
    }
    let kind = format!("room-{}|", space.root.display());
    let now = keeper::now();
    let list = folders(space);
    let Ok(Ok((mut store, _))) = keeper::journal_file().map(|f| headroom_store::Store::open(&f))
    else {
        return;
    };
    let old = store.numbers(&kind).unwrap_or_default();
    let since = old.first().map(|n| n.at);
    if let Some(since) = since {
        let before: Vec<(String, u64)> = { old.iter() }
            .map(|n| (n.a.clone(), n.value as u64))
            .collect();
        put_grown(
            tools,
            &headroom_core::grown::changes(&before, &list),
            since,
            now,
        );
    } else {
        tools.set_grown_note("This was the first look here. The next one shows what grew.".into());
        tools.set_grown(ModelRc::default());
    }
    if since.is_none_or(|s| now.saturating_sub(s) >= WEEK) {
        let numbers: Vec<headroom_core::numbers::Number> = list
            .into_iter()
            .map(|(place, size)| headroom_core::numbers::Number {
                kind: kind.clone(),
                a: place,
                b: String::new(),
                value: size as f64,
                at: now,
            })
            .collect();
        // Without it the next look has nothing to compare with, and says so.
        let _ = store.keep_numbers(&kind, &numbers);
    }
}

fn put_grown(tools: &Tools, changes: &[headroom_core::grown::Change], since: u64, now: u64) {
    let when = keeper::ago(since, now);
    tools.set_grown_note(
        if changes.is_empty() {
            format!("No folder changed by more than 100 MB since the look {when}.")
        } else {
            format!("Compared with the look {when}. Changes below 100 MB are left out.")
        }
        .into(),
    );
    let most = changes.first().map_or(1, |c| c.by()) as f32;
    let rows = changes.iter().map(|c| SizeRow {
        name: c.place.as_str().into(),
        detail: match (c.before, c.now) {
            (0, now) => format!("New, {}", size_text(now)),
            (before, 0) => format!("Gone or nearly empty, was {}", size_text(before)),
            (before, now) => format!("{} before, {} now", size_text(before), size_text(now)),
        }
        .into(),
        size: format!("{}{}", if c.grew() { "+" } else { "-" }, size_text(c.by())).into(),
        share: c.by() as f32 / most,
    });
    tools.set_grown(model(rows.collect()));
}

fn place_at<'a>(tree: &'a Place, way: &[usize]) -> Option<&'a Place> {
    way.iter().try_fold(tree, |place, i| place.inside.get(*i))
}

fn root_name(root: &std::path::Path) -> SharedString {
    if root.parent().is_none() {
        root.to_string_lossy().trim_end_matches('\\').into()
    } else {
        "My files".into()
    }
}

/// What a whole drive holds that could not be read. Silence about it would look like a mistake.
fn unseen(space: &Space) -> Option<String> {
    if space.root.parent().is_some() {
        return None;
    }
    let name = root_name(&space.root);
    let drive = { headroom_win::volumes().into_iter() }.find(|v| v.name == name.as_str())?;
    let missing = { drive.total - drive.free.min(drive.total) }.checked_sub(space.tree.size)?;
    (missing >= 1 << 30).then(|| {
        format!(
            " Another {} belong to Windows or other accounts, and Windows does not let Headroom look there.",
            size_text(missing)
        )
    })
}

fn place_text(place: &Place) -> String {
    let (few, small) = place.small;
    let mut text = format!(
        "{} in {} files.",
        small_size_text(place.size),
        count_text(place.files)
    );
    if few > 0 {
        text += &format!(
            " {few} smaller things hold {} together and are not listed.",
            small_size_text(small)
        );
    }
    text
}

/// What a folder is for, where a wrong step would break something.
fn careful(name: &str) -> &'static str {
    match name.to_lowercase().as_str() {
        "appdata" | "programdata" => {
            "Where apps keep their own files. Do not delete anything here by hand."
        }
        "windows" => "Windows itself. Do not delete anything here by hand.",
        "winsxs" => {
            "Parts of Windows. Many are counted twice here, so it is smaller than it looks."
        }
        "program files" | "program files (x86)" => {
            "Installed apps. Remove them under Installed apps, not here."
        }
        "pagefile.sys" | "swapfile.sys" => {
            "Helps when memory is full. Windows needs it and sets its size."
        }
        "hiberfil.sys" => {
            "Keeps your work while the laptop is in deep sleep, and makes it start faster."
        }
        "system volume information" => "Restore points of Windows.",
        "$recycle.bin" => "The Recycle Bin. Emptying it frees this.",
        "windows.old" => {
            "The Windows from before the last large update. Windows deletes it after ten days."
        }
        _ => "",
    }
}

/// The largest as boxes, and more of them as a list. The last box is everything that has none of its own.
fn box_rows(place: &Place) -> Vec<BoxRow> {
    let drawn = place.inside.iter().take(MOST_BOXES).filter(|p| p.size > 0);
    let mut sizes: Vec<u64> = drawn.map(|p| p.size).collect();
    let count = sizes.len();
    let rest = place.size - sizes.iter().sum::<u64>().min(place.size);
    if rest > 0 {
        sizes.push(rest);
    }
    let areas = headroom_core::boxes::boxes(&sizes, BOXES_WIDE);
    let row = |index: i32, name: &str, size: u64, area: Area| BoxRow {
        index,
        name: name.into(),
        size: small_size_text(size).into(),
        share: (size as f64 / place.size.max(1) as f64) as f32,
        x: area.x as f32,
        y: area.y as f32,
        width: area.width as f32,
        height: area.height as f32,
        ..Default::default()
    };
    let mut rows: Vec<BoxRow> = { place.inside.iter().take(MOST_LINES).enumerate() }
        .map(|(i, one)| BoxRow {
            folder: one.folder,
            opens: one.folder && !one.inside.is_empty(),
            detail: if one.closed {
                "Windows does not let this account look inside."
            } else {
                careful(&one.name)
            }
            .into(),
            ..row(
                i as i32,
                &one.name,
                one.size,
                areas
                    .get(i)
                    .filter(|_| i < count)
                    .copied()
                    .unwrap_or_default(),
            )
        })
        .collect();
    if rest > 0
        && let Some(area) = areas.last()
    {
        rows.push(row(-1, "Everything else", rest, *area));
    }
    rows
}

/// The long recording: one line a minute, numbers only.
pub struct Record {
    path: PathBuf,
    lines: usize,
    last: Option<Instant>,
}

const MINUTE: Duration = Duration::from_secs(60);
const HEADER: &str = "time,memory %,processor %,battery %,heat C,free space GB\r\n";

impl Record {
    pub const MOST: usize = 7 * 24 * 60;

    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let lines =
            std::fs::read_to_string(&path).map_or(0, |t| t.lines().count().saturating_sub(1));
        if lines == 0 {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(&path, HEADER)?;
        }
        Ok(Record {
            path,
            lines,
            last: None,
        })
    }

    pub fn full(&self) -> bool {
        self.lines >= Self::MOST
    }

    /// True if a minute has passed since the last line.
    pub fn due(&self) -> bool {
        !self.full() && self.last.is_none_or(|t| t.elapsed() >= MINUTE)
    }

    /// An empty place means that it was not measured.
    pub fn write(&mut self, time: &str, values: [Option<f64>; 5]) -> std::io::Result<()> {
        use std::io::Write;
        let mut line = time.to_string();
        for value in values {
            line.push(',');
            if let Some(value) = value {
                line += &format!("{value:.1}");
            }
        }
        line += "\r\n";
        self.last = Some(Instant::now());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&self.path)?
            .write_all(line.as_bytes())?;
        self.lines += 1;
        Ok(())
    }

    pub fn lines(&self) -> usize {
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_long_recording_adds_lines_and_goes_on_after_a_restart() {
        let path = settings::folder().expect("folder").join("record-test.csv");
        let mut record = Record::open(path.clone()).expect("opens");
        assert!(record.due());
        record
            .write(
                "2026-01-05 14:03",
                [Some(61.25), None, Some(80.0), None, Some(107.0)],
            )
            .expect("writes");
        assert!(!record.due(), "one line a minute");
        let record = Record::open(path.clone()).expect("opens again");
        assert_eq!(record.lines(), 1);
        let text = std::fs::read_to_string(&path).expect("reads");
        assert!(
            text.ends_with("2026-01-05 14:03,61.2,,80.0,,107.0\r\n"),
            "{text}"
        );
        std::fs::remove_file(path).expect("removed");
    }

    #[test]
    fn long_output_is_cut_and_says_so() {
        assert_eq!(tidy("\r\n\r\na\r\n\r\n\r\nb\r\n"), "a\n\nb");
        assert!(tidy(&"x".repeat(9000)).ends_with("in a terminal."));
    }

    #[test]
    fn each_group_has_one_heading() {
        let rows = command_rows("", &Facts::default());
        assert_eq!(rows.len(), COMMANDS.len());
        assert_eq!(
            rows.iter().filter(|r| !r.heading.is_empty()).count(),
            Topic::ALL.len()
        );
    }
}
