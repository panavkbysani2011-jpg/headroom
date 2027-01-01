//! Starts programs of Windows: only fixed ones, from Windows' own folder, never through a line someone typed.

use crate::{system::wide, tools::system_folder};
use headroom_core::{
    commands::{Command as Card, Step},
    programs::{Program, safe_id, split_line},
};
use std::{
    io::{self, Read},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Globalization::{CP_OEMCP, CP_UTF8, MultiByteToWideChar},
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

const NO_WINDOW: u32 = 0x0800_0000;
const NEW_WINDOW: u32 = 0x0000_0010;

/// Console programs answer in the old letters of the country, some newer ones in UTF-8.
fn letters(bytes: &[u8]) -> String {
    let page = if std::str::from_utf8(bytes).is_ok() {
        CP_UTF8
    } else {
        CP_OEMCP
    };
    let Ok(len) = i32::try_from(bytes.len()) else {
        return String::new();
    };
    let mut text = vec![0u16; bytes.len()];
    if len == 0 {
        return String::new();
    }
    // SAFETY: both buffers are given with their own lengths. One byte never becomes more than one unit.
    let count =
        unsafe { MultiByteToWideChar(page, 0, bytes.as_ptr(), len, text.as_mut_ptr(), len) };
    String::from_utf16_lossy(&text[..count.max(0) as usize])
}

/// Runs without a window and gives what it printed, and whether it says that it worked.
fn capture(
    command: &mut Command,
    longest: Duration,
    stop: &AtomicBool,
) -> io::Result<(bool, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()?;
    let mut out = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("no output"))?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // What was read until an error is still worth showing.
        let _ = out.by_ref().take(1 << 20).read_to_end(&mut bytes);
        bytes
    });
    let start = Instant::now();
    let good = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if start.elapsed() > longest || stop.load(Ordering::Relaxed) {
            child.kill()?;
            child.wait()?;
            break false;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let bytes = reader.join().unwrap_or_default();
    Ok((good, letters(&bytes)))
}

fn full(program: &str) -> Option<PathBuf> {
    Some(system_folder()?.join(program))
}

/// Runs a card that needs no administrator.
pub fn run_card(card: &Card, stop: &AtomicBool) -> io::Result<(bool, String)> {
    if card.admin {
        return Err(io::Error::other("needs an administrator"));
    }
    let (mut good, mut said) = (true, String::new());
    for (program, words) in card.steps {
        let path = full(program).ok_or_else(|| io::Error::other("no system folder"))?;
        let mut command = Command::new(path);
        command.args(*words);
        if program.ends_with("explorer.exe") {
            // It is the taskbar itself and does not end.
            command.spawn()?;
            continue;
        }
        let (worked, text) = capture(&mut command, Duration::from_secs(90), stop)?;
        good &= worked;
        said += &text;
        if stop.load(Ordering::Relaxed) {
            break;
        }
    }
    Ok((good, said))
}

fn quoted(step: &Step) -> Option<String> {
    let mut line = format!("\"{}\"", full(step.0)?.display());
    for word in step.1 {
        line += &if word.contains(' ') {
            format!(" \"{word}\"")
        } else {
            format!(" {word}")
        };
    }
    Some(line)
}

/// Runs a card as administrator in a window of its own that stays open, so the person sees everything.
/// Windows asks first. False if the person said no.
/// `/d` keeps start commands of this user away from the administrator's window.
pub fn run_as_admin(card: &Card) -> bool {
    let lines: Option<Vec<String>> = card.steps.iter().map(quoted).collect();
    let (Some(lines), Some(cmd), Some(folder)) = (lines, full("cmd.exe"), system_folder()) else {
        return false;
    };
    let words = format!(
        "/d /v:off /k \"title Headroom: {} & {} & echo. & echo Done. You can close this window.\"",
        card.name,
        lines.join(" & ")
    );
    open(
        "runas",
        &cmd.to_string_lossy(),
        &words,
        &folder.to_string_lossy(),
    )
}

/// True if Windows started it.
fn open(verb: &str, program: &str, words: &str, folder: &str) -> bool {
    let [verb, program, words, folder] = [verb, program, words, folder].map(wide);
    // SAFETY: all texts are null terminated and live until the call returns.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            program.as_ptr(),
            words.as_ptr(),
            folder.as_ptr(),
            SW_SHOWNORMAL,
        )
    };
    answer as usize > 32
}

/// Starts the app's own uninstaller, exactly as Windows has it on its list.
pub fn start_uninstaller(program: &Program) -> bool {
    let Some((file, words)) = split_line(&program.remove) else {
        return false;
    };
    let file = if file.to_ascii_lowercase().ends_with("msiexec.exe") {
        match full("msiexec.exe") {
            Some(path) => path,
            None => return false,
        }
    } else {
        PathBuf::from(file)
    };
    if !file.is_absolute() || !file.is_file() {
        return false;
    }
    open("open", &file.to_string_lossy(), &words, "")
}

fn winget() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("no folder"))?;
    let path = PathBuf::from(base).join(r"Microsoft\WindowsApps\winget.exe");
    // It is an alias of a Store app, which only shows up as a link.
    std::fs::symlink_metadata(&path)?;
    Ok(path)
}

/// Asks Windows' package manager which apps have an update. Uses the internet.
pub fn list_updates(stop: &AtomicBool) -> io::Result<(bool, String)> {
    let mut command = Command::new(winget()?);
    command.args(["upgrade", "--source", "winget", "--disable-interactivity"]);
    capture(&mut command, Duration::from_secs(120), stop)
}

/// Updates one app in a window that the person can see. Waits, and says whether it worked.
pub fn update_app(id: &str) -> io::Result<bool> {
    if !safe_id(id) {
        return Err(io::Error::other("not a proper name"));
    }
    let status = Command::new(winget()?)
        .args(["upgrade", "--id", id, "--exact", "--source", "winget"])
        .creation_flags(NEW_WINDOW)
        .status()?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::commands::{COMMANDS, Label};

    /// Every program must be where the card says, or the button would do nothing.
    #[test]
    fn every_command_exists_on_this_windows() {
        for card in &COMMANDS {
            for (program, _) in card.steps {
                assert!(full(program).is_some_and(|p| p.is_file()), "{program}");
            }
        }
    }

    /// Only those that look, need no administrator, and stay on this laptop.
    #[test]
    fn the_harmless_ones_really_work() {
        let stop = AtomicBool::new(false);
        let mut ran = 0;
        for card in COMMANDS
            .iter()
            .filter(|c| !c.admin && c.label == Label::Look)
        {
            if card
                .steps
                .iter()
                .any(|(p, _)| ["ping.exe", "tracert.exe", "systeminfo.exe"].contains(p))
            {
                continue;
            }
            let (good, text) = run_card(card, &stop).expect("starts");
            println!("{}: {good}, {} letters", card.name, text.len());
            assert!(!text.trim().is_empty(), "{}", card.name);
            ran += 1;
        }
        assert!(ran >= 5);
    }

    #[test]
    fn an_admin_card_never_runs_quietly() {
        let stop = AtomicBool::new(false);
        for card in COMMANDS.iter().filter(|c| c.admin) {
            assert!(run_card(card, &stop).is_err());
        }
    }

    #[test]
    fn stopping_ends_a_long_one() {
        let stop = AtomicBool::new(true);
        let ping = COMMANDS
            .iter()
            .find(|c| c.name.starts_with("Test the way"))
            .expect("there");
        let start = Instant::now();
        assert!(!run_card(ping, &stop).expect("starts").0);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
