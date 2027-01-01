//! Installs and removes Headroom, for this person only and without administrator rights.
//! The setup file is Headroom itself under another name, so there is only one program to trust.

use crate::{
    keeper, kit, look, settings, tasks,
    ui::{Setup, SetupPhase},
};
use headroom_win::{Shortcut, ShowSignal};
use slint::ComponentHandle;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const RUNNING: &str = r"Local\Headroom.single";
pub const QUIT: &str = r"Local\Headroom.quit";
const PROGRAM: &str = "headroom.exe";
/// The first Windows version Headroom is made for: Windows 10 22H2.
const OLDEST: u32 = 19_045;
const NEEDED: u64 = 100 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choices {
    pub start_with_windows: bool,
    pub desktop: bool,
    /// None if it was not asked, because it was chosen before.
    pub shares: Option<bool>,
}

/// True if this file is the setup file: it was given that name.
pub fn is_setup_file(program: &Path) -> bool {
    let name = program.file_stem().and_then(|n| n.to_str());
    name.is_some_and(|n| n.to_lowercase().starts_with("headroom-setup"))
}

fn text(what: &str) -> impl Fn(io::Error) -> String {
    let what = what.to_string();
    move |error| format!("{what} {error}")
}

/// Tries for ten seconds. Virus scanners often hold a new file for a moment.
fn patiently(mut work: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let begin = Instant::now();
    loop {
        match work() {
            Err(_) if begin.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

/// Asks a running Headroom to undo its changes and end.
fn stop_running() -> Result<(), String> {
    if !headroom_win::is_running(RUNNING) {
        return Ok(());
    }
    let signal = ShowSignal::new(QUIT);
    // A full laptop needs its time, and changes are undone first.
    let begin = Instant::now();
    while headroom_win::is_running(RUNNING) && begin.elapsed() < Duration::from_secs(40) {
        // Again and again, because one that is just starting throws old signals away.
        if let Some(signal) = &signal {
            signal.send();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if headroom_win::is_running(RUNNING) {
        return Err(
        "Headroom is still running. Right-click its icon next to the clock, choose Quit, and try again.".into(),
        );
    }
    Ok(())
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Puts the new program in place. If anything fails the old one is still there.
fn place(from: &Path, folder: &Path) -> io::Result<PathBuf> {
    let [program, new, old] =
        [PROGRAM, "headroom.new", "headroom.old"].map(|name| folder.join(name));
    fs::create_dir_all(folder)?;
    remove(&new)?;
    fs::copy(from, &new)?;
    if fs::read(from)? != fs::read(&new)? {
        remove(&new)?;
        return Err(io::Error::other(
            "The copy is not the same as the original.",
        ));
    }
    let had = program.exists();
    if had {
        patiently(|| remove(&old))?;
        patiently(|| fs::rename(&program, &old))?;
    }
    if let Err(error) = patiently(|| fs::rename(&new, &program)) {
        if had {
            fs::rename(&old, &program)?;
        }
        return Err(error);
    }
    // One that is still in use is removed by the next update.
    let _ = remove(&old);
    Ok(program)
}

pub fn install(choices: Choices) -> Result<PathBuf, String> {
    if headroom_win::windows_build().is_none_or(|build| build < OLDEST) {
        return Err("Headroom needs Windows 10 version 22H2 or Windows 11.".into());
    }
    let free = headroom_win::system_drive().map(|(_, free, _)| free);
    if free.is_some_and(|free| free < NEEDED) {
        return Err("There is not enough free space. Headroom needs 100 MB.".into());
    }
    let folder = headroom_win::program_folder().ok_or("Windows did not say where apps go.")?;
    let own = std::env::current_exe().map_err(text("The setup file cannot be read."))?;
    if own.parent() == Some(&folder) {
        return Err("This Headroom is installed already.".into());
    }
    stop_running()?;
    let fresh = !folder.join(PROGRAM).exists();
    let program = place(&own, &folder).map_err(text("Headroom could not be copied."))?;
    let size = fs::metadata(&program).map_or(0, |m| m.len());
    let tell_windows = || -> io::Result<()> {
        headroom_win::register(&program, env!("CARGO_PKG_VERSION"), size)?;
        headroom_win::set_shortcut(Shortcut::StartMenu, Some(&program))?;
        headroom_win::set_shortcut(Shortcut::Desktop, choices.desktop.then_some(&*program))?;
        headroom_win::start_with_windows(choices.start_with_windows.then_some(&*program))
    };
    if let Err(error) = tell_windows() {
        if fresh {
            // Half an installation is worse than none.
            let _ = forget();
            let _ = remove_program(&folder);
        }
        return Err(format!("Windows did not accept it. {error}"));
    }
    if let Some(shares) = choices.shares {
        remember(shares).map_err(text(
            "Headroom is installed, but your choice could not be saved.",
        ))?;
    }
    Ok(program)
}

/// True if nobody has chosen about sharing on this laptop yet.
fn asks_sharing(kept: &settings::Settings) -> bool {
    !kept.toured && kept.log_number.is_empty()
}

/// Keeps a no for the first start. Nothing is ever sent before its last page, so a yes needs no more than that.
fn remember(shares: bool) -> io::Result<()> {
    let mut kept = settings::load();
    if !asks_sharing(&kept) || kept.declined != shares {
        return Ok(());
    }
    kept.declined = !shares;
    settings::save(&kept)
}

/// Removes everything Windows knows about Headroom.
fn forget() -> io::Result<()> {
    headroom_win::start_with_windows(None)?;
    headroom_win::set_shortcut(Shortcut::Desktop, None)?;
    headroom_win::set_shortcut(Shortcut::StartMenu, None)?;
    headroom_win::unregister()
}

/// Removes only files Headroom made. The folder goes only if nothing else is in it.
fn remove_known(folder: &Path, names: &[&str]) -> io::Result<()> {
    for name in names {
        patiently(|| remove(&folder.join(name)))?;
    }
    // Anything else in there belongs to someone else.
    let _ = fs::remove_dir(folder);
    Ok(())
}

fn remove_program(folder: &Path) -> io::Result<()> {
    remove_known(folder, &[PROGRAM, "headroom.new", "headroom.old"])
}

fn remove_data() -> io::Result<()> {
    let folder = settings::folder().ok_or_else(|| io::Error::other("no settings folder"))?;
    // Empty by now, because every file went back.
    let _ = fs::remove_dir(folder.join("held"));
    remove_known(&folder, &settings::FILES)
}

/// Undoes every change, then removes Headroom. Returns what to tell the person.
pub fn uninstall(delete_data: bool, ask: bool) -> Result<String, String> {
    stop_running()?;
    let calm = keeper::restore();
    let (back, stuck) = tasks::restore().map_err(text("The changes could not be put back."))?;
    let (power_back, power_left) = kit::restore_power();
    let back = back + power_back;
    if !calm || stuck > 0 {
        return Err("Some changes could not be put back, so Headroom is still installed. Open it and look at Changes made, or restart the laptop and try again.".into());
    }
    forget().map_err(text("Windows did not let go of Headroom."))?;
    let mut receipt = match back {
        0 => "Nothing had to be put back.".to_string(),
        1 => "1 change was put back.".to_string(),
        more => format!("{more} changes were put back."),
    };
    // It lies where only an administrator can remove it, so Windows asks once more.
    if headroom_win::can_purge() && !(ask && !headroom_win::ask_purge(false)) {
        receipt += " The small copy that clears memory is still in Program Files, because Windows did not get a yes for removing it. It does nothing without Headroom. An administrator can delete the folder Headroom there and the task Headroom clear memory.";
    }
    if power_left > 0 {
        receipt += " The power mode for the other power source is as you chose it. Change it in Windows Settings under Power.";
    }
    if delete_data {
        remove_data().map_err(text("Your history could not be deleted."))?;
        receipt += " Your settings and history are deleted.";
    } else if let Some(folder) = settings::folder().filter(|f| f.exists()) {
        receipt += &format!(
            " Your settings and history are kept in {}.",
            folder.display()
        );
    }
    Ok(receipt)
}

/// The last step. The installed program can only be deleted after it has ended, so this comes at the very end.
fn remove_own_program() -> io::Result<()> {
    let folder = headroom_win::program_folder().ok_or_else(|| io::Error::other("no folder"))?;
    let own = std::env::current_exe()?;
    if own.parent() != Some(&folder) {
        return remove_program(&folder);
    }
    remove_known(&folder, &["headroom.new", "headroom.old"])?;
    headroom_win::delete_own_program(&own, &folder)
}

/// Without a window. For tests and for people who install on many laptops.
pub fn quietly(remove: bool, words: &[String]) -> bool {
    let has = |word: &str| words.iter().any(|w| w == word);
    if remove {
        uninstall(has("--delete-data"), false).is_ok() && remove_own_program().is_ok()
    } else {
        install(Choices {
            start_with_windows: has("--start-with-windows"),
            desktop: has("--desktop"),
            shares: has("--no-sharing").then_some(false),
        })
        .is_ok()
    }
}

pub fn connect(window: &Setup, remove: bool) {
    window.set_removing(remove);
    let update = headroom_win::installed_at().is_some();
    window.set_update(update);
    window.set_starts(!update || headroom_win::starts_with_windows());
    let kept = settings::load();
    window.set_asks_sharing(asks_sharing(&kept));
    window.set_shares(!kept.declined);
    let weak = window.as_weak();
    window.on_go(move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        window.set_phase(SetupPhase::Working);
        let choices = Choices {
            start_with_windows: window.get_starts(),
            desktop: window.get_desktop(),
            shares: window.get_asks_sharing().then(|| window.get_shares()),
        };
        let delete_data = window.get_delete_data();
        let weak = weak.clone();
        std::thread::spawn(move || {
            let result = if remove {
                uninstall(delete_data, true)
            } else {
                install(choices)
                    .map(|_| "Find it in the Start menu or next to the clock.".to_string())
            };
            // Fails only if the window is closing.
            let _ = weak.upgrade_in_event_loop(move |window| {
                let good = result.is_ok();
                window.set_said(result.unwrap_or_else(|error| error).into());
                window.set_phase(if good {
                    SetupPhase::Done
                } else {
                    SetupPhase::Failed
                });
            });
        });
    });
    window.on_open(|| {
        if let Some(folder) = headroom_win::program_folder() {
            // If it does not start, the person sees that and has the Start menu.
            let _ = std::process::Command::new(folder.join(PROGRAM)).spawn();
        }
        let _ = slint::quit_event_loop();
    });
    window.on_read(|page| {
        // Without a browser nothing opens. The address is also on the website the file came from.
        let _ = headroom_win::open_own(page == 1);
    });
    window.on_leave(|| {
        let _ = slint::quit_event_loop();
    });
}

pub fn show(remove: bool) -> Result<(), slint::PlatformError> {
    let window = Setup::new()?;
    look::apply(&window, &settings::load());
    connect(&window, remove);
    window.run()?;
    if remove && window.get_phase() == SetupPhase::Done {
        // Nobody is left to tell. A file that stays does nothing.
        let _ = remove_own_program();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_setup_file_installs() {
        assert!(is_setup_file(Path::new(r"C:\x\Headroom-Setup.exe")));
        assert!(is_setup_file(Path::new(r"C:\x\headroom-setup (1).exe")));
        assert!(!is_setup_file(Path::new(r"C:\x\headroom.exe")));
        assert!(!is_setup_file(Path::new(r"C:\headroom-setup\headroom.exe")));
    }

    #[test]
    fn a_no_while_installing_is_kept_until_somebody_chooses() {
        let mut kept = settings::Settings::default();
        assert!(asks_sharing(&kept) && !kept.declined && !kept.sharing);
        kept.toured = true;
        assert!(!asks_sharing(&kept), "chosen on the first start");
        kept = settings::Settings::default();
        kept.log_number = "1".into();
        assert!(!asks_sharing(&kept), "has shared before");
    }

    #[test]
    fn an_update_replaces_and_removing_leaves_other_files() {
        let base = std::env::temp_dir().join(format!("headroom-place-{}", std::process::id()));
        let folder = base.join("app");
        fs::create_dir_all(&base).expect("made");
        let from = base.join("setup.exe");
        for version in ["one", "two"] {
            fs::write(&from, version).expect("written");
            let program = place(&from, &folder).expect("placed");
            assert_eq!(fs::read_to_string(program).expect("read"), version);
            assert_eq!(fs::read_dir(&folder).expect("list").count(), 1);
        }
        assert!(place(&base.join("not there"), &folder).is_err());
        assert_eq!(
            fs::read_to_string(folder.join(PROGRAM)).expect("read"),
            "two"
        );
        fs::write(folder.join("mine.txt"), "mine").expect("written");
        remove_program(&folder).expect("removed");
        assert!(folder.join("mine.txt").exists() && !folder.join(PROGRAM).exists());
        fs::remove_dir_all(&base).expect("removed");
    }
}
