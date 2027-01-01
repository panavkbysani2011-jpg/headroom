//! Reads the places where something can start by itself and that Task Manager does not show. What they mean is decided in
//! `headroom_core::hidden`. Reads only, without administrator rights. The few entries that belong to this person alone can
//! be taken out and put back: they wait in a key of Headroom, word for word.

use crate::{clean::known, registry, safety::proven, startup::about, system};
use headroom_core::{
    hidden::{Folders, Found, Spot, as_delivered, full_path},
    startup::{is_on, program},
};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
};
use windows_sys::Win32::{
    System::Registry::{HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    UI::Shell::FOLDERID_Downloads,
};
use wmi::WMIConnection;

const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const CURRENT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
const NT_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows NT\CurrentVersion";
const CURRENT_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion";
const CONTROL: &str = r"SYSTEM\CurrentControlSet\Control";
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

/// Entries of this person that nothing in Windows needs: without them Windows takes its own.
const OWN: [(Spot, &str, &str); 5] = [
    (Spot::Script, "Environment", "UserInitMprLogonScript"),
    (
        Spot::SignIn,
        r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon",
        "Shell",
    ),
    (
        Spot::SignIn,
        r"Software\Microsoft\Windows NT\CurrentVersion\Windows",
        "Load",
    ),
    (
        Spot::SignIn,
        r"Software\Microsoft\Windows NT\CurrentVersion\Windows",
        "Run",
    ),
    (
        Spot::Prompt,
        r"Software\Microsoft\Command Processor",
        "AutoRun",
    ),
];
/// Where an entry waits that was switched off here.
const WAITING: &str = r"Software\Headroom switched off";
#[cfg(test)]
const TEST: (&str, &str) = (r"Software\HeadroomTest hidden", "Entry");

/// What was found, the places that Windows did not let us read, and the folders to judge by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hidden {
    pub list: Vec<Found>,
    pub blind: Vec<Spot>,
    pub folders: Folders,
}

/// The place and the name behind a key, only for entries that may be changed.
fn allowed(key: &str) -> io::Result<(&str, &str)> {
    let (place, name) = key
        .split_once('|')
        .ok_or_else(|| io::Error::other("not an entry"))?;
    #[cfg(test)]
    if (place, name) == TEST {
        return Ok((place, name));
    }
    if OWN.iter().any(|(_, p, n)| (*p, *n) == (place, name)) {
        return Ok((place, name));
    }
    Err(io::Error::other("Headroom does not change this"))
}

/// In the form of the notes that Windows keeps for startup apps: an even first number is on, an odd one off. The entry
/// itself stands behind it. None if it is nowhere.
pub(crate) fn read(key: &str) -> io::Result<Option<Vec<u8>>> {
    let (place, name) = allowed(key)?;
    let with = |first: u8, rest: Vec<u8>| std::iter::once(first).chain(rest).collect();
    if let Some(there) = registry::exact_text(HKEY_CURRENT_USER, place, name)? {
        return Ok(Some(with(2, there)));
    }
    let waits = registry::bytes(HKEY_CURRENT_USER, WAITING, key)?;
    Ok(waits.map(|waits| with(3, waits)))
}

/// Each step leaves the entry in at least one of the two places, so a power cut cannot lose it.
pub(crate) fn write(key: &str, note: Option<&[u8]>) -> io::Result<()> {
    let (place, name) = allowed(key)?;
    let exact = note
        .and_then(|n| n.get(1..))
        .filter(|rest| rest.len() > 1)
        .ok_or_else(|| io::Error::other("there is nothing to put there"))?;
    if is_on(note) {
        registry::set_exact_text(HKEY_CURRENT_USER, place, name, exact)?;
        registry::delete_value(HKEY_CURRENT_USER, WAITING, key)?;
        if registry::value_names(HKEY_CURRENT_USER, WAITING).is_empty() {
            registry::delete_key(HKEY_CURRENT_USER, WAITING)?;
        }
        Ok(())
    } else {
        registry::set_bytes(HKEY_CURRENT_USER, WAITING, key, exact)?;
        registry::delete_value(HKEY_CURRENT_USER, place, name)
    }
}

/// The note that switches an entry on or off. The entry itself stays in it, word for word. None if it is gone.
pub fn hidden_note(key: &str, on: bool) -> io::Result<Option<Vec<u8>>> {
    Ok(read(key)?.map(|mut note| {
        note[0] = if on { 2 } else { 3 };
        note
    }))
}

/// The text behind the kind of an entry.
fn text_of(exact: &[u8]) -> String {
    let letters: Vec<u16> = { exact.get(1..).unwrap_or_default().as_chunks::<2>().0.iter() }
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|c| *c != 0)
        .collect();
    String::from_utf16_lossy(&letters)
}

/// What a file says, kept because many entries share one file.
#[derive(Clone, Default)]
struct Known {
    title: String,
    maker: String,
    missing: bool,
    proven: Option<bool>,
}

struct Search {
    windows: String,
    /// Also checks the signatures. That takes a while.
    deep: bool,
    files: HashMap<String, Known>,
    seen: HashSet<String>,
    out: Hidden,
}

impl Search {
    /// The file behind a line. Short names lie in the folder of Windows.
    fn file_of(&self, line: &str) -> String {
        let line = line.trim();
        let mut file = full_path(program(line), &self.windows);
        // These two only carry a library, and that is what matters.
        let lower = file.to_ascii_lowercase();
        if lower.ends_with("rundll32.exe") || lower.ends_with("regsvr32.exe") {
            let carried = { line.split(['"', ',', ' ']) }
                .find(|w| w.to_ascii_lowercase().ends_with(".dll") && w.contains(":\\"));
            if let Some(carried) = carried {
                file = carried.into();
            }
        }
        if file.is_empty() || Path::new(&file).is_absolute() {
            return file;
        }
        let first = file.split_whitespace().next().unwrap_or_default();
        for ending in ["", ".exe", ".dll"] {
            for folder in [r"\System32", ""] {
                let whole = format!("{}{folder}\\{first}{ending}", self.windows);
                if Path::new(&whole).is_file() {
                    return whole;
                }
            }
        }
        file
    }

    fn known(&mut self, file: &str, spot: Spot) -> Known {
        if file.is_empty() {
            return Known::default();
        }
        let key = file.to_lowercase();
        if let Some(known) = self.files.get(&key) {
            return known.clone();
        }
        let path = Path::new(file);
        let whole = path.is_absolute();
        let missing = whole && !path.exists();
        let (title, maker) = about(path).unwrap_or_default();
        // Files in the folder of Windows and drivers are vouched for in a list of Windows, not in the file itself. Asking the
        // file would call them all unproven. Apps of the Store are proven by Windows too.
        let elsewhere = key.starts_with(&self.windows.to_lowercase())
            || key.contains(r"\windowsapps\")
            || spot == Spot::Driver;
        let known = Known {
            title,
            maker,
            missing,
            proven: (self.deep && whole && !missing && !elsewhere).then(|| proven(path)),
        };
        self.files.insert(key, known.clone());
        known
    }

    fn add_file(&mut self, spot: Spot, name: &str, line: &str, file: String, own: Option<&str>) {
        let known = self.known(&file, spot);
        // Names that only programs can read are replaced by what the file says, or by the name of the file.
        let raw = name.is_empty()
            || name.starts_with(['@', '{'])
            || matches!(
                spot,
                Spot::SignIn
                    | Spot::Script
                    | Spot::Prompt
                    | Spot::Inside
                    | Spot::Saver
                    | Spot::Login
            );
        let short = file.rsplit('\\').next().unwrap_or_default();
        let id = if name.is_empty() { short } else { name };
        let name = match (raw, known.title.as_str(), short) {
            (false, ..) | (true, "", "") => id,
            (true, "", short) => short,
            (true, title, _) => title,
        };
        let twice = format!("{}|{id}|{file}", spot.word()).to_lowercase();
        if name.is_empty() || !self.seen.insert(twice) {
            return;
        }
        self.out.list.push(Found {
            spot,
            id: id.into(),
            name: name.into(),
            line: line.trim().into(),
            maker: known.maker,
            proven: known.proven,
            missing: known.missing,
            own: own.map(Into::into),
            on: true,
            file,
        });
    }

    fn add(&mut self, spot: Spot, name: &str, line: &str) {
        let file = self.file_of(line);
        self.add_file(spot, name, line, file, None);
    }

    /// One well-known value. Left out if it is empty or the one of Windows.
    fn value(&mut self, spot: Spot, hive: HKEY, key: &str, name: &str) {
        let Some(line) = registry::text(hive, key, name) else {
            return;
        };
        if line.trim().is_empty() || as_delivered(name, &line, &self.out.folders) {
            return;
        }
        // Behind the program of Windows another one may be written, and that is the one to tell.
        let extra = line
            .split(',')
            .map(str::trim)
            .find(|part| !part.is_empty() && !as_delivered(name, part, &self.out.folders));
        let file = self.file_of(extra.unwrap_or(&line));
        self.add_file(spot, name, &line, file, None);
    }

    /// Every value of a key is an entry.
    fn values(&mut self, spot: Spot, hive: HKEY, key: &str) {
        for name in registry::value_names(hive, key) {
            if let Some(line) = registry::text(hive, key, &name).filter(|l| !l.trim().is_empty()) {
                self.add(spot, &name, &line);
            }
        }
    }

    /// The entries of this person that can be switched off here, also those that are.
    fn own(&mut self) {
        for (spot, place, name) in OWN {
            let key = format!("{place}|{name}");
            let Some(note) = read(&key).ok().flatten() else {
                continue;
            };
            let line = text_of(&note[1..]);
            if line.trim().is_empty() || as_delivered(name, &line, &self.out.folders) {
                continue;
            }
            let file = self.file_of(&line);
            let count = self.out.list.len();
            self.add_file(spot, name, &line, file, Some(&key));
            if let Some(last) = self.out.list.get_mut(count) {
                last.on = is_on(Some(&note));
            }
        }
    }

    fn sign_in(&mut self) {
        let machine = HKEY_LOCAL_MACHINE;
        for name in ["Shell", "Userinit", "Taskman", "AppSetup"] {
            self.value(Spot::SignIn, machine, &format!(r"{NT}\Winlogon"), name);
        }
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            let policies = format!(r"{CURRENT}\Policies");
            self.value(Spot::Policy, hive, &format!(r"{policies}\System"), "Shell");
            self.values(Spot::Policy, hive, &format!(r"{policies}\Explorer\Run"));
            self.values(Spot::Once, hive, &format!(r"{CURRENT}\RunOnce"));
        }
        self.values(Spot::Once, machine, &format!(r"{CURRENT_32}\RunOnce"));
        let prompt = r"SOFTWARE\Microsoft\Command Processor";
        self.value(Spot::Prompt, machine, prompt, "AutoRun");
        for nt in [NT, NT_32] {
            let key = format!(r"{nt}\Windows");
            // Switched off by Windows itself unless this number says otherwise.
            if registry::number(machine, &key, "LoadAppInit_DLLs") == Some(1) {
                self.value(Spot::Inside, machine, &key, "AppInit_DLLs");
            }
        }
        let session = format!(r"{CONTROL}\Session Manager");
        self.values(Spot::Inside, machine, &format!(r"{session}\AppCertDlls"));
        for line in registry::texts(machine, &session, "BootExecute") {
            if !as_delivered("BootExecute", &line, &self.out.folders) {
                self.add(Spot::Early, &line, &line);
            }
        }
        for name in [
            "Authentication Packages",
            "Notification Packages",
            "Security Packages",
        ] {
            for part in registry::texts(machine, &format!(r"{CONTROL}\Lsa"), name) {
                // Windows writes an empty pair of quotes there.
                let part = part.trim_matches('"');
                if !part.is_empty() {
                    self.add(Spot::Login, part, part);
                }
            }
        }
        self.value(
            Spot::Saver,
            HKEY_CURRENT_USER,
            r"Control Panel\Desktop",
            "SCRNSAVE.EXE",
        );
    }

    /// Programs that are opened in place of others, or when others end.
    fn instead(&mut self) {
        for (key, value) in [
            ("Image File Execution Options", "Debugger"),
            ("SilentProcessExit", "MonitorProcess"),
        ] {
            let key = format!(r"{NT}\{key}");
            for name in registry::key_names(HKEY_LOCAL_MACHINE, &key) {
                let line = registry::text(HKEY_LOCAL_MACHINE, &format!(r"{key}\{name}"), value);
                if let Some(line) = line.filter(|l| !l.trim().is_empty()) {
                    self.add(Spot::Instead, &name, &line);
                }
            }
        }
    }

    fn first_time(&mut self) {
        for folder in [CURRENT, CURRENT_32] {
            // Not below "CurrentVersion", as everything else is.
            let key = folder.replace(
                r"Windows\CurrentVersion",
                r"Active Setup\Installed Components",
            );
            for name in registry::key_names(HKEY_LOCAL_MACHINE, &key) {
                let place = format!(r"{key}\{name}");
                let line = registry::text(HKEY_LOCAL_MACHINE, &place, "StubPath");
                if let Some(line) = line.filter(|l| !l.trim().is_empty()) {
                    let title = registry::text(HKEY_LOCAL_MACHINE, &place, "").unwrap_or_default();
                    let title = if title.is_empty() { name } else { title };
                    self.add(Spot::FirstTime, &title, &line);
                }
            }
        }
    }

    fn explorer(&mut self) {
        let mut handlers = Vec::new();
        for kind in [
            "*",
            "Directory",
            r"Directory\Background",
            "Folder",
            "Drive",
            "AllFilesystemObjects",
        ] {
            let key = format!(r"{kind}\shellex\ContextMenuHandlers");
            for name in registry::key_names(HKEY_CLASSES_ROOT, &key) {
                let id = registry::text(HKEY_CLASSES_ROOT, &format!(r"{key}\{name}"), "");
                handlers.push((name, id));
            }
        }
        let marks = format!(r"{CURRENT}\Explorer\ShellIconOverlayIdentifiers");
        for name in registry::key_names(HKEY_LOCAL_MACHINE, &marks) {
            let id = registry::text(HKEY_LOCAL_MACHINE, &format!(r"{marks}\{name}"), "");
            handlers.push((name, id));
        }
        for (name, id) in handlers {
            // The number of the add-on is either the value or the name itself.
            let id = id.filter(|i| i.starts_with('{')).unwrap_or(name.clone());
            let file = registry::text(
                HKEY_CLASSES_ROOT,
                &format!(r"CLSID\{id}\InprocServer32"),
                "",
            );
            if let Some(line) = file.filter(|f| !f.trim().is_empty()) {
                let file = self.file_of(&line);
                self.add_file(Spot::Explorer, name.trim(), &line, file, None);
            }
        }
    }

    fn printing(&mut self) {
        let key = format!(r"{CONTROL}\Print\Monitors");
        for name in registry::key_names(HKEY_LOCAL_MACHINE, &key) {
            let place = format!(r"{key}\{name}");
            if let Some(line) = registry::text(HKEY_LOCAL_MACHINE, &place, "Driver") {
                self.add(Spot::Printer, &name, &line);
            }
        }
    }

    /// Add-ons that the browser was told to install, without asking the person. Only the registry is read, never the folder of
    /// a browser.
    fn browsers(&mut self) {
        for (browser, key) in [
            ("Chrome", r"SOFTWARE\Policies\Google\Chrome"),
            ("Edge", r"SOFTWARE\Policies\Microsoft\Edge"),
            ("Brave", r"SOFTWARE\Policies\BraveSoftware\Brave"),
        ] {
            let key = format!(r"{key}\ExtensionInstallForcelist");
            for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
                for name in registry::value_names(hive, &key) {
                    let line = registry::text(hive, &key, &name).unwrap_or_default();
                    let id = line.split(';').next().unwrap_or_default().to_string();
                    if !id.is_empty() {
                        let name = format!("{browser}: {id}");
                        self.add_file(Spot::Browser, &name, &line, String::new(), None);
                    }
                }
            }
        }
    }

    /// Services and drivers that start with the laptop, also those that have stopped again since.
    fn services(&mut self) {
        for name in registry::key_names(HKEY_LOCAL_MACHINE, SERVICES) {
            let key = format!(r"{SERVICES}\{name}");
            let number = |value| registry::number(HKEY_LOCAL_MACHINE, &key, value);
            // 0 to 2: with the drive, with the core of Windows, by itself.
            let (Some(0..=2), Some(kind)) = (number("Start"), number("Type")) else {
                continue;
            };
            let spot = match kind {
                1 | 2 | 8 => Spot::Driver,
                // A copy that Windows makes for each person. The one it was made from is in the list.
                k if k & 0x80 != 0 => continue,
                k if k & 0x30 != 0 => Spot::Service,
                _ => continue,
            };
            let line = registry::text(HKEY_LOCAL_MACHINE, &key, "ImagePath").unwrap_or_default();
            let mut file = full_path(&line, &self.windows);
            if file.is_empty() && spot == Spot::Driver {
                file = format!(r"{}\System32\drivers\{name}.sys", self.windows);
            }
            if file.to_ascii_lowercase().ends_with(r"\svchost.exe") {
                // Many services share this program. What they do stands in a library of their own.
                let library = |key: &str| registry::text(HKEY_LOCAL_MACHINE, key, "ServiceDll");
                let library = library(&format!(r"{key}\Parameters")).or_else(|| library(&key));
                if let Some(library) = library {
                    file = full_path(&library, &self.windows);
                }
            }
            let title = registry::text(HKEY_LOCAL_MACHINE, &key, "DisplayName").unwrap_or_default();
            let title = if title.is_empty() || title.starts_with('@') {
                name
            } else {
                title
            };
            self.add_file(spot, &title, &line, file, None);
        }
    }

    /// The startup apps of the list above are looked at as well, but only odd ones are told twice.
    fn listed(&mut self) {
        for (hive, key) in [
            (HKEY_CURRENT_USER, format!(r"{CURRENT}\Run")),
            (HKEY_LOCAL_MACHINE, format!(r"{CURRENT}\Run")),
            (HKEY_LOCAL_MACHINE, format!(r"{CURRENT_32}\Run")),
        ] {
            self.values(Spot::Run, hive, &key);
        }
        for task in crate::planned::all().into_iter().filter(|t| t.on) {
            // Some makers write the quotes twice.
            let start = task.program.trim_matches('"');
            let file = self.file_of(&format!("\"{start}\""));
            let line = format!("{start} {}", task.words);
            self.add_file(Spot::Task, &task.name, &line, file, None);
        }
    }

    /// Programs and scripts that wait inside Windows for an event. False if Windows does not let us look.
    fn events(&mut self) -> bool {
        let Ok(inside) = WMIConnection::with_namespace_path(r"ROOT\subscription") else {
            return false;
        };
        let (Ok(lines), Ok(scripts)) = (inside.query::<Command>(), inside.query::<Script>()) else {
            return false;
        };
        for one in lines {
            let line = { one.command_line_template }
                .or(one.executable_path)
                .unwrap_or_default();
            self.add(Spot::Event, &one.name, &line);
        }
        for one in scripts {
            let file = one.script_file_name.unwrap_or_default();
            // The words of a script can be long. The beginning is enough to judge it.
            let line: String = match one.script_text {
                Some(text) if file.is_empty() => text.chars().take(400).collect(),
                _ => file.clone(),
            };
            self.add_file(Spot::Event, &one.name, &line, file, None);
        }
        true
    }
}

#[derive(Deserialize)]
#[serde(rename = "CommandLineEventConsumer", rename_all = "PascalCase")]
struct Command {
    name: String,
    command_line_template: Option<String>,
    executable_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "ActiveScriptEventConsumer", rename_all = "PascalCase")]
struct Script {
    name: String,
    script_file_name: Option<String>,
    script_text: Option<String>,
}

/// Looks at all places and reads who made each file. `deep` also checks the signatures. Takes some seconds either way:
/// call it away from the screen thread.
pub fn hidden(deep: bool) -> Hidden {
    let Some(windows) = system::windows_folder() else {
        return Hidden::default();
    };
    let windows = { windows.to_string_lossy() }
        .trim_end_matches('\\')
        .to_string();
    let small = |p: Option<std::path::PathBuf>| {
        let text = p.unwrap_or_default().to_string_lossy().to_lowercase();
        text.trim_end_matches('\\').to_string()
    };
    let mut search = Search {
        out: Hidden {
            folders: Folders {
                windows: windows.to_lowercase(),
                temporary: small(Some(std::env::temp_dir())),
                downloads: small(known(&FOLDERID_Downloads)),
            },
            ..Hidden::default()
        },
        windows,
        deep,
        files: HashMap::new(),
        seen: HashSet::new(),
    };
    search.own();
    search.sign_in();
    search.instead();
    search.first_time();
    search.explorer();
    search.printing();
    search.browsers();
    search.services();
    search.listed();
    if !search.events() {
        search.out.blind.push(Spot::Event);
    }
    search.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::hidden::{heaps, shown, summary};

    #[test]
    fn this_laptop_tells_its_hidden_places() {
        let begin = std::time::Instant::now();
        let quick = hidden(false);
        println!("without signatures: {:?}", begin.elapsed());
        let begin = std::time::Instant::now();
        let found = hidden(true);
        println!("everything: {:?}", begin.elapsed());
        // How many, and never which: what is on this laptop is private.
        println!("{}", summary(&found.list, &found.folders, &found.blind));
        for heap in heaps(&found.list, &found.folders) {
            println!("{}: {}", heap.spot.told().0, heap.count);
        }
        for (one, judged) in shown(&found.list, &found.folders) {
            println!("{:?} in {}", judged.level, one.spot.told().0);
        }
        let count = |spot| found.list.iter().filter(|f| f.spot == spot).count();
        assert!(count(Spot::Service) > 40, "Windows itself has more");
        assert!(count(Spot::Driver) > 40 && count(Spot::Login) > 0);
        assert!(count(Spot::Explorer) > 0 && count(Spot::Printer) > 0);
        // Both ways remember the same, or every look would bring news.
        let keys = |h: &Hidden| headroom_core::hidden::keys(&h.list, &h.folders);
        assert!(keys(&quick) == keys(&found), "the two looks differ");
        // The parts of a healthy Windows must not look odd, or nobody would believe the rest.
        let odd = { shown(&found.list, &found.folders).into_iter() }
            .filter(|(f, _)| f.maker.contains("Microsoft"))
            .filter(|(_, j)| j.level == headroom_core::hidden::Level::Odd)
            .count();
        assert_eq!(odd, 0);
    }

    #[test]
    fn an_entry_is_taken_out_and_put_back_word_for_word() {
        let (place, name) = TEST;
        let key = format!("{place}|{name}");
        let there = || registry::exact_text(HKEY_CURRENT_USER, place, name).expect("reads");
        // With a name that Windows fills in, which must stay as it is.
        let text: Vec<u8> = { crate::system::wide(r"%TEMP%\a.exe -x").into_iter() }
            .flat_map(u16::to_le_bytes)
            .collect();
        let exact: Vec<u8> = std::iter::once(1).chain(text).collect();
        registry::set_exact_text(HKEY_CURRENT_USER, place, name, &exact).expect("written");
        let on = read(&key).expect("reads").expect("is there");
        assert!(is_on(Some(&on)));
        assert_eq!(text_of(&on[1..]), r"%TEMP%\a.exe -x");
        let mut off = on.clone();
        off[0] = 3;
        assert_eq!(hidden_note(&key, false).expect("reads"), Some(off.clone()));
        write(&key, Some(&off)).expect("taken out");
        assert_eq!(there(), None);
        assert_eq!(read(&key).expect("reads"), Some(off));
        write(&key, Some(&on)).expect("put back");
        assert_eq!(there(), Some(exact));
        assert_eq!(read(&key).expect("reads"), Some(on));
        assert_eq!(
            registry::bytes(HKEY_CURRENT_USER, WAITING, &key).expect("reads"),
            None
        );
        registry::delete_key(HKEY_CURRENT_USER, place).expect("removed");
    }

    #[test]
    fn nothing_else_can_be_changed() {
        for key in [
            r"Software\Microsoft\Windows\CurrentVersion\Run|Sample",
            r"Environment|Path",
            "Environment",
            "",
        ] {
            assert!(read(key).is_err() && write(key, Some(&[3, 0, 1, 0])).is_err());
        }
        let own = r"Environment|UserInitMprLogonScript";
        assert!(write(own, None).is_err(), "an entry is never just deleted");
        assert!(write(own, Some(&[2])).is_err());
    }
}
