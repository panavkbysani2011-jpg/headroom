//! The page for people who write code. All lists are read after a click, on a thread of their own.

use crate::{
    app::Controller,
    kit::{News, model},
    ui::{BuiltRow, CacheRow, Develop, Main, Page as Which, PortRow, ToolRow, WorkRow},
};
use headroom_core::{
    develop::{Entry, Port},
    size_text,
    today::time_text,
};
use headroom_win::{Built, Projects};
use slint::{ComponentHandle, Model};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// What waits for a yes.
#[derive(Clone, Debug, Default)]
pub enum Asked {
    #[default]
    Nothing,
    End(Port),
    Throw(PathBuf),
}

#[derive(Default)]
pub struct Page {
    ports: Vec<Port>,
    /// The ports on the page, in the same order.
    shown: Vec<Port>,
    projects: Projects,
    asked: Asked,
    stop: Arc<AtomicBool>,
}

/// What another thread found out.
#[derive(Debug)]
pub enum Told {
    Ports(Vec<Port>),
    Counted(usize),
    Projects(Option<Projects>),
    Line(Vec<Entry>, Vec<(&'static str, Vec<String>)>),
    Ended(Port, Result<(), String>, Vec<Port>),
    Thrown(PathBuf, Result<(), String>),
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn port_row(port: &Port) -> PortRow {
    let reach = if port.open {
        "Others in your network can reach it"
    } else {
        "Only this laptop can reach it"
    };
    let detail = format!(
        "{reach}, for {}, {}{}",
        match port.age / 86_400.0 {
            days if days >= 2.0 => count(days as usize, "day"),
            _ => time_text(port.age),
        },
        size_text(port.memory),
        if port.forgotten() {
            ". The program that started it is gone"
        } else if port.windows {
            ", part of Windows or of another user"
        } else {
            ""
        }
    );
    PortRow {
        number: port.number.to_string().into(),
        name: port.app.as_str().into(),
        place: Path::new(&port.place)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            // Its own name again says nothing.
            .filter(|n| headroom_win::app_name(n) != port.app)
            .unwrap_or_default()
            .into(),
        detail: detail.into(),
        lost: port.forgotten(),
        can: !port.windows,
    }
}

/// Those of the person first, and only what fits the search.
fn pick(all: &[Port], search: &str) -> Vec<Port> {
    let search = search.trim().to_lowercase();
    let mut list: Vec<Port> = all
        .iter()
        .filter(|p| p.number.to_string().starts_with(&search) || p.app.contains(&search))
        .cloned()
        .collect();
    list.sort_by_key(|p| (p.windows, !p.forgotten(), p.number));
    list
}

fn ports_note(all: &[Port], shown: usize, search: &str) -> String {
    let own = all.iter().filter(|p| !p.windows).count();
    let open = all.iter().filter(|p| !p.windows && p.open).count();
    match (search.trim(), shown) {
        ("", _) => format!(
            "{} of yours, {} of Windows. Others in your network can reach {open} of yours.",
            count(own, "port"),
            all.len() - own
        ),
        (text, 0) if text.parse::<u16>().is_ok() => format!("Nobody holds port {text}."),
        (_, 0) => "Nothing fits.".into(),
        (_, n) => format!("{} fit.", count(n, "port")),
    }
}

/// The last two folders, enough to know it again.
fn short(path: &Path) -> String {
    let parts: Vec<_> = path.components().rev().take(2).collect();
    let parts = parts.iter().rev();
    parts
        .map(|p| p.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join(r"\")
}

fn built_row(built: &Built) -> BuiltRow {
    let used = match built.days {
        0 => "Used today".to_string(),
        n => format!("Not touched for {}", count(n as usize, "day")),
    };
    let note = built.kind.note;
    BuiltRow {
        name: short(&built.path).into(),
        detail: format!(
            "{used}. {} makes it again.{}{note}",
            built.kind.command,
            if note.is_empty() { "" } else { " " }
        )
        .into(),
        size: size_text(built.size).into(),
    }
}

impl Controller {
    fn develop_apart(&self, work: impl FnOnce(&dyn Fn(Told)) + Send + 'static) {
        self.apart(move |tell| work(&|told| tell(News::Develop(told))));
    }

    pub fn connect_develop(&self, window: &Main) {
        let ui = window.global::<Develop>();
        let on = |act: fn(&Controller, &Main)| {
            let this = self.clone();
            move || {
                if let Some(window) = this.window().upgrade() {
                    act(&this, &window);
                }
            }
        };
        let with = |act: fn(&Controller, &Main, usize)| {
            let this = self.clone();
            move |index: i32| {
                if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index))
                {
                    act(&this, &window, index);
                }
            }
        };
        ui.on_choose(with(|this, window, tab| {
            window.global::<Develop>().set_tab(tab as i32);
            this.open_develop(window);
        }));
        ui.on_again(on(|this, window| this.open_develop(window)));
        let this = self.clone();
        ui.on_searched(move |_| {
            if let Some(window) = this.window().upgrade() {
                this.show_ports(&window);
            }
        });
        ui.on_look(on(|this, window| this.look_for_projects(window)));
        ui.on_stop(on(|this, _| {
            this.state()
                .borrow()
                .develop
                .stop
                .store(true, Ordering::Relaxed);
        }));
        ui.on_open_work(with(|this, window, i| {
            let path = this
                .state()
                .borrow()
                .develop
                .projects
                .git
                .get(i)
                .map(|(p, _)| p.clone());
            this.show_place(window, path);
        }));
        ui.on_open_built(with(|this, window, i| {
            let path = this
                .state()
                .borrow()
                .develop
                .projects
                .built
                .get(i)
                .map(|b| b.path.clone());
            this.show_place(window, path);
        }));
        ui.on_open_cache(with(|this, window, i| {
            let state = this.state().borrow();
            let path = { state.develop.projects.caches.get(i) }.map(|(_, path, _)| path.clone());
            drop(state);
            this.show_place(window, path);
        }));
        ui.on_copy_cache(with(|this, window, _| {
            this.toast(
                window,
                "Copied. Paste it into Terminal and press Enter.",
                "",
            );
        }));
        ui.on_ask_end(with(|this, window, i| {
            let port = this.state().borrow().develop.shown.get(i).cloned();
            let Some(port) = port.filter(|p| !p.windows) else {
                return;
            };
            let ui = window.global::<Develop>();
            ui.set_question(format!("End {} at port {}?", port.app, port.number).into());
            ui.set_warning(
                format!(
                    "It has run for {} and holds {}. It is ended at once, not asked to close: what it has not saved is lost. This cannot be undone.",
                    time_text(port.age),
                    size_text(port.memory)
                )
                .into(),
            );
            ui.set_answer("End it".into());
            this.state().borrow_mut().develop.asked = Asked::End(port);
        }));
        ui.on_ask_throw(with(|this, window, i| {
            let found = this.state().borrow().develop.projects.built.get(i).cloned();
            let Some(built) = found else {
                return;
            };
            let ui = window.global::<Develop>();
            ui.set_question(format!("Move {} to the Recycle Bin?", short(&built.path)).into());
            ui.set_warning(
                format!(
                    "{} makes it again. {} {} becomes free when you empty the Recycle Bin. Windows asks you itself if it is too large for the bin.",
                    built.kind.command,
                    built.kind.note,
                    size_text(built.size)
                )
                .into(),
            );
            ui.set_answer("Move it".into());
            this.state().borrow_mut().develop.asked = Asked::Throw(built.path);
        }));
        ui.on_go(on(|this, window| this.do_asked(window)));
    }

    fn show_place(&self, window: &Main, path: Option<PathBuf>) {
        if let Some(path) = path
            && (cfg!(test) || headroom_win::show_in_folder(&path).is_err())
        {
            self.toast(window, "Windows could not open the folder.", "");
        }
    }

    /// Reads what the chosen part shows.
    pub fn open_develop(&self, window: &Main) {
        if window.get_page() != Which::Develop {
            return;
        }
        let ui = window.global::<Develop>();
        match ui.get_tab() {
            0 => {
                if ui.get_ports().row_count() == 0 {
                    ui.set_ports_note("Reading the ports".into());
                }
                self.develop_apart(|tell| tell(Told::Ports(headroom_win::ports())));
            }
            1 if ui.get_looked().is_empty() => ui.set_looked(
                "Headroom looks through your own folder for projects, reads names and sizes, and asks Git what was not sent. It changes nothing."
                    .into(),
            ),
            1 => {}
            _ => self.develop_apart(|tell| {
                let path = headroom_win::path_entries();
                let tools = headroom_win::code_tools(&path);
                tell(Told::Line(path, tools));
            }),
        }
    }

    fn look_for_projects(&self, window: &Main) {
        let ui = window.global::<Develop>();
        ui.set_looking(true);
        ui.set_looked("Looking".into());
        let stop = Arc::new(AtomicBool::new(false));
        self.state().borrow_mut().develop.stop = stop.clone();
        self.develop_apart(move |tell| {
            let Some(home) = std::env::home_dir() else {
                tell(Told::Projects(None));
                return;
            };
            let seen = Arc::new(AtomicUsize::new(0));
            let (counted, halt) = (seen.clone(), stop.clone());
            let local = std::env::var_os("LOCALAPPDATA")
                .map_or_else(|| home.join(r"AppData\Local"), PathBuf::from);
            let work =
                std::thread::spawn(move || headroom_win::projects(&home, &local, &halt, &counted));
            while !work.is_finished() {
                tell(Told::Counted(seen.load(Ordering::Relaxed)));
                std::thread::sleep(Duration::from_millis(400));
            }
            tell(Told::Projects(work.join().ok().flatten()));
        });
    }

    fn do_asked(&self, window: &Main) {
        match std::mem::take(&mut self.state().borrow_mut().develop.asked) {
            Asked::Nothing => {}
            Asked::End(port) => self.develop_apart(move |tell| {
                let done = headroom_win::end_port(&port).map_err(|e| e.to_string());
                // Some come back, because another program starts them again.
                std::thread::sleep(Duration::from_secs(2));
                tell(Told::Ended(port, done, headroom_win::ports()));
            }),
            Asked::Throw(path) => {
                let owner = crate::app::native_handle(window.window()).unwrap_or(0);
                self.develop_apart(move |tell| {
                    let done = headroom_win::to_the_bin(&path, owner).map_err(|e| e.to_string());
                    tell(Told::Thrown(path, done));
                });
            }
        }
    }

    fn show_ports(&self, window: &Main) {
        let ui = window.global::<Develop>();
        let search = ui.get_search();
        let mut state = self.state().borrow_mut();
        let page = &mut state.develop;
        page.shown = pick(&page.ports, &search);
        ui.set_ports_note(ports_note(&page.ports, page.shown.len(), &search).into());
        ui.set_ports(model(page.shown.iter().map(port_row).collect()));
    }

    fn show_projects(&self, window: &Main) {
        let ui = window.global::<Develop>();
        let state = self.state().borrow();
        let projects = &state.develop.projects;
        let here = |w: &Option<headroom_core::develop::Work>| w.is_some_and(|w| w.only_here());
        let only = projects.git.iter().filter(|(_, w)| here(w)).count();
        ui.set_work_note(
            match (projects.git.len(), only) {
                (0, _) => String::new(),
                (n, 0) => format!("{} with Git. Everything is sent.", count(n, "project")),
                (_, 1) => "1 project has work that is nowhere else than on this laptop".into(),
                (_, n) => {
                    format!("{n} projects have work that is nowhere else than on this laptop")
                }
            }
            .into(),
        );
        let rows = projects.git.iter().map(|(path, work)| WorkRow {
            name: short(path).into(),
            text: work
                .map_or("Git gave no answer".into(), |w| w.text())
                .into(),
            only_here: here(work),
        });
        ui.set_work(model(rows.collect()));
        let sum: u64 = projects.built.iter().map(|b| b.size).sum();
        ui.set_built_note(if projects.built.is_empty() {
            "".into()
        } else {
            format!("{} can be built again", size_text(sum)).into()
        });
        ui.set_built(model(projects.built.iter().map(built_row).collect()));
        let sum: u64 = projects.caches.iter().map(|(.., size)| size).sum();
        ui.set_caches_note(if projects.caches.is_empty() {
            "".into()
        } else {
            format!("{} of downloads that your tools keep", size_text(sum)).into()
        });
        let rows = projects.caches.iter().map(|(cache, _, size)| CacheRow {
            name: cache.tool.into(),
            detail: if cache.command.is_empty() {
                "It throws away by itself what was not used for a long time. Leave it.".into()
            } else {
                format!("{} empties it.", cache.command).into()
            },
            size: size_text(*size).into(),
            command: cache.command.into(),
        });
        ui.set_caches(model(rows.collect()));
    }

    pub fn show_develop(&self, window: &Main, told: Told) {
        let ui = window.global::<Develop>();
        match told {
            Told::Ports(all) => {
                self.state().borrow_mut().develop.ports = all;
                self.show_ports(window);
            }
            Told::Counted(n) if ui.get_looking() => {
                ui.set_looked(
                    format!("Looked at {n} files and folders so far. Nothing is changed.").into(),
                );
            }
            Told::Counted(_) => {}
            Told::Projects(found) => {
                ui.set_looking(false);
                let Some(found) = found else {
                    ui.set_looked("Stopped.".into());
                    return;
                };
                ui.set_looked(
                    if found.git.is_empty() && found.built.is_empty() && found.caches.is_empty() {
                        "No projects were found in your own folder."
                    } else {
                        "Looked just now. Nothing was changed."
                    }
                    .into(),
                );
                self.state().borrow_mut().develop.projects = found;
                self.show_projects(window);
            }
            Told::Line(path, tools) => show_line(&ui, &path, &tools),
            Told::Ended(port, done, now) => {
                let back = now.iter().any(|p| p.number == port.number);
                let text = match (done, back) {
                    (Err(why), _) => format!("Not ended. {why}."),
                    (Ok(()), true) => format!(
                        "Ended, but port {} is held again. Another program starts it.",
                        port.number
                    ),
                    (Ok(()), false) => format!("Port {} is free.", port.number),
                };
                self.toast(window, &text, "");
                self.show_develop(window, Told::Ports(now));
            }
            Told::Thrown(path, done) => {
                match done {
                    Ok(()) => {
                        let built = &mut self.state().borrow_mut().develop.projects.built;
                        built.retain(|b| b.path != path);
                        self.toast(window, "Moved to the Recycle Bin.", "");
                    }
                    Err(why) => self.toast(window, &format!("Not moved. {why}."), ""),
                }
                self.show_projects(window);
            }
        }
    }
}

fn show_line(ui: &Develop, path: &[Entry], tools: &[(&'static str, Vec<String>)]) {
    let more = tools.iter().filter(|(_, places)| places.len() > 1).count();
    ui.set_tools_note(
        match more {
            0 => format!("{} found, each in one place", count(tools.len(), "tool")),
            1 => format!(
                "{} found, 1 of them in more than one place",
                count(tools.len(), "tool")
            ),
            n => format!(
                "{} found, {n} of them in more than one place",
                count(tools.len(), "tool")
            ),
        }
        .into(),
    );
    let mut order: Vec<_> = tools.iter().collect();
    order.sort_by_key(|(_, places)| places.len() < 2);
    let rows = order.into_iter().map(|(name, places)| ToolRow {
        name: (*name).into(),
        wins: places[0].as_str().into(),
        others: if places.len() > 1 {
            format!("This one wins. Not used: {}", places[1..].join(", ")).into()
        } else {
            "".into()
        },
    });
    ui.set_tools(model(rows.collect()));
    let gone = path.iter().filter(|e| !e.there).count();
    let twice = path.iter().filter(|e| e.twice).count();
    ui.set_path_note(
        format!(
            "PATH has {}. {}",
            count(path.len(), "folder"),
            match (gone, twice) {
                (0, 0) => "All are there, none twice.".to_string(),
                _ => format!("Gone: {gone}. There twice: {twice}."),
            }
        )
        .into(),
    );
    let odd = path.iter().filter(|e| !e.there || e.twice);
    let rows = odd.map(|e| WorkRow {
        name: e.folder.as_str().into(),
        text: match (e.there, e.own) {
            (false, true) => "This folder is gone. It is in your own part of PATH.",
            (false, false) => "This folder is gone. It is in the part for the whole laptop.",
            _ => "It stands further up already. That is harmless.",
        }
        .into(),
        only_here: !e.there,
    });
    ui.set_path(model(rows.collect()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(number: u16, app: &str, windows: bool) -> Port {
        Port {
            number,
            app: app.into(),
            windows,
            ..Port::default()
        }
    }

    #[test]
    fn a_port_is_found_by_number_or_name() {
        let all = [
            port(135, "svchost", true),
            port(5173, "node", false),
            port(3000, "node", false),
        ];
        let numbers = |s: &str| pick(&all, s).iter().map(|p| p.number).collect::<Vec<_>>();
        assert_eq!(numbers(""), [3000, 5173, 135], "own ones first");
        assert_eq!(numbers("300"), [3000]);
        assert_eq!(numbers("Node"), [3000, 5173]);
        assert_eq!(ports_note(&all, 0, "8080"), "Nobody holds port 8080.");
        assert!(ports_note(&all, 3, "").starts_with("2 ports of yours, 1 of Windows"));
    }

    #[test]
    fn two_folders_are_enough_to_know_it_again() {
        assert_eq!(
            short(Path::new(r"C:\a\b\shop\node_modules")),
            r"shop\node_modules"
        );
    }
}
