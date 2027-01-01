//! Facts for the Tools pages: what runs, what is installed, what is inside this laptop. Read only.

use crate::{
    net::{WINDOWS_TEST, way},
    registry,
    system::{system_drive, wide},
};
use headroom_core::{commands::Facts, internet::Fetch, programs::Program, size_text};
use serde::Deserialize;
use std::{collections::BTreeMap, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    System::{
        Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        SystemInformation::{GetLocalTime, GetSystemDirectoryW},
    },
    UI::WindowsAndMessaging::{FindWindowW, IsHungAppWindow},
};
use wmi::WMIConnection;

/// Windows' own folder, asked from Windows and not from a variable that anyone can change.
pub fn system_folder() -> Option<PathBuf> {
    let mut text = [0u16; 260];
    // SAFETY: the buffer is given with its own length.
    let len = unsafe { GetSystemDirectoryW(text.as_mut_ptr(), text.len() as u32) } as usize;
    (len > 0 && len < text.len()).then(|| OsString::from_wide(&text[..len]).into())
}

/// "2026-01-05 14:03" by the clock of this laptop.
pub fn local_time() -> String {
    // SAFETY: an all-zero value is valid for this plain struct, and the call only fills it.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
    )
}

/// The hour of the day by the clock of this laptop, 0 to 23.
pub fn local_hour() -> u8 {
    // SAFETY: an all-zero value is valid for this plain struct, and the call only fills it.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    t.wHour as u8
}

/// The day of the week by the clock of this laptop. 0 is Monday.
pub fn local_day() -> u8 {
    // SAFETY: an all-zero value is valid for this plain struct, and the call only fills it.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    // Windows begins with Sunday.
    ((t.wDayOfWeek + 6) % 7) as u8
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Service {
    name: String,
    state: String,
}

#[derive(Deserialize)]
struct Count {}

/// What the command cards want to know. Asks for Windows' own small test page, like the internet check.
pub fn command_facts() -> Facts {
    let mut facts = Facts {
        space: system_drive().map(|(_, free, total)| (free, total)),
        proxy: Some(
            registry::number(
                HKEY_CURRENT_USER,
                r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                "ProxyEnable",
            )
            .unwrap_or(0)
                != 0,
        ),
        ..Facts::default()
    };
    let bar = wide("Shell_TrayWnd");
    // SAFETY: the text is null terminated; a missing window gives null, which the next call takes as not stuck.
    facts.taskbar_stuck = Some(unsafe {
        let window = FindWindowW(bar.as_ptr(), std::ptr::null());
        window.is_null() || IsHungAppWindow(window) != 0
    });
    let file = system_folder().and_then(|f| Some(f.ancestors().last()?.join("hiberfil.sys")));
    // The file itself is locked. Its folder still tells the size.
    facts.hibernate_file = file.map(|file| {
        std::fs::read_dir(file.parent().unwrap_or(&file))
            .into_iter()
            .flatten()
            .flatten()
            .find(|e| e.file_name().eq_ignore_ascii_case("hiberfil.sys"))
            .and_then(|e| e.metadata().ok())
            .map_or(0, |m| m.len())
    });
    if let Some(way) = way(WINDOWS_TEST, |_| true) {
        facts.connected = way.connected;
        facts.names_work = way.names;
        facts.page_works = way.page.map(|page| page != Fetch::Failed);
    }
    let Ok(windows) = WMIConnection::new() else {
        return facts;
    };
    let services: Vec<Service> = windows
        .raw_query("SELECT Name, State FROM Win32_Service WHERE Name='Audiosrv' OR Name='Spooler' OR Name='bthserv'")
        .unwrap_or_default();
    let runs = |name: &str| {
        services
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| s.state == "Running")
    };
    (facts.sound, facts.printer, facts.bluetooth) =
        (runs("audiosrv"), runs("spooler"), runs("bthserv"));
    let count = |ask: &str| windows.raw_query::<Count>(ask).ok().map(|list| list.len());
    facts.pages_waiting = count("SELECT JobId FROM Win32_PrintJob");
    facts.broken_devices = count(
        "SELECT DeviceID FROM Win32_PnPEntity WHERE ConfigManagerErrorCode <> 0 AND ConfigManagerErrorCode <> 45",
    );
    facts
}

/// Desktop apps from the three lists that Windows itself shows, largest first.
pub fn programs() -> Vec<Program> {
    const LIST: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const LIST_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut all: BTreeMap<(String, String), Program> = BTreeMap::new();
    for (hive, list) in [
        (HKEY_LOCAL_MACHINE, LIST),
        (HKEY_LOCAL_MACHINE, LIST_32),
        (HKEY_CURRENT_USER, LIST),
    ] {
        for name in registry::key_names(hive, list) {
            let key = format!(r"{list}\{name}");
            let text = |value| registry::text(hive, &key, value).unwrap_or_default();
            let hidden = registry::number(hive, &key, "SystemComponent") == Some(1)
                || !text("ParentKeyName").is_empty()
                || !text("ReleaseType").is_empty();
            let program = Program {
                name: text("DisplayName").trim().into(),
                maker: text("Publisher").trim().into(),
                version: text("DisplayVersion").trim().into(),
                size: registry::number(hive, &key, "EstimatedSize").map(|kb| u64::from(kb) << 10),
                remove: text("UninstallString"),
                folder: text("InstallLocation").trim_matches('"').into(),
                day: text("InstallDate"),
            };
            if !hidden && !program.name.is_empty() && !program.remove.is_empty() {
                // The lists of the whole laptop come first. An entry that any program could write must not replace them.
                all.entry((program.name.to_lowercase(), program.version.clone()))
                    .or_insert(program);
            }
        }
    }
    let mut all: Vec<Program> = all.into_values().collect();
    all.sort_by_key(|p| std::cmp::Reverse(p.size));
    all
}

#[derive(Deserialize)]
#[serde(rename = "Win32_ComputerSystem", rename_all = "PascalCase")]
struct Computer {
    manufacturer: Option<String>,
    model: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_Processor", rename_all = "PascalCase")]
struct Processor {
    name: Option<String>,
    number_of_cores: Option<u32>,
    number_of_logical_processors: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_PhysicalMemory", rename_all = "PascalCase")]
struct Stick {
    capacity: Option<u64>,
    speed: Option<u32>,
    form_factor: Option<u16>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_PhysicalMemoryArray", rename_all = "PascalCase")]
struct Slots {
    memory_devices: Option<u16>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_VideoController", rename_all = "PascalCase")]
struct Graphics {
    name: Option<String>,
    current_horizontal_resolution: Option<u32>,
    current_vertical_resolution: Option<u32>,
    current_refresh_rate: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_OperatingSystem", rename_all = "PascalCase")]
struct System {
    caption: Option<String>,
    build_number: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename = "Win32_BIOS")]
struct Bios {
    #[serde(rename = "SMBIOSBIOSVersion")]
    version: Option<String>,
}

/// Name, value and what it means. No serial numbers, no names of people or of the computer.
pub fn laptop() -> Vec<(&'static str, String, String)> {
    let mut list = Vec::new();
    let Ok(windows) = WMIConnection::new() else {
        return list;
    };
    if let Some(c) = windows
        .query::<Computer>()
        .unwrap_or_default()
        .into_iter()
        .next()
    {
        let name = format!(
            "{} {}",
            c.manufacturer.unwrap_or_default(),
            c.model.unwrap_or_default()
        );
        list.push((
            "Laptop",
            name.trim().to_string(),
            "Say this name when you ask for a charger, a battery or help.".into(),
        ));
    }
    if let Some(p) = windows
        .query::<Processor>()
        .unwrap_or_default()
        .into_iter()
        .next()
    {
        let note = format!(
            "{} cores that can do {} things at once. It is fixed to the board and cannot be changed.",
            p.number_of_cores.unwrap_or(0),
            p.number_of_logical_processors.unwrap_or(0)
        );
        list.push((
            "Processor",
            p.name.unwrap_or_default().trim().to_string(),
            note,
        ));
    }
    let sticks: Vec<Stick> = windows.query().unwrap_or_default();
    let total: u64 = sticks.iter().filter_map(|s| s.capacity).sum();
    if total > 0 {
        let slots: u16 = windows
            .query::<Slots>()
            .unwrap_or_default()
            .iter()
            .filter_map(|s| s.memory_devices)
            .sum();
        let speed = sticks
            .iter()
            .filter_map(|s| s.speed)
            .max()
            .map_or(String::new(), |s| format!(", {s} MT/s"));
        // 12 is the small module that can be taken out. Soldered chips report other shapes.
        let loose = sticks.iter().filter(|s| s.form_factor == Some(12)).count();
        let free = usize::from(slots).saturating_sub(sticks.len());
        let note = if free > 0 && loose > 0 {
            "Windows reports a free place for more memory. Let a repair shop confirm it before you buy."
        } else if loose > 0 {
            "At least one part looks like it can be changed for a larger one. Let a repair shop confirm it before you buy."
        } else {
            "It does not look changeable, but laptops often report this badly. A repair shop can look."
        };
        let parts = if sticks.len() == 1 {
            "1 part".into()
        } else {
            format!("{} parts", sticks.len())
        };
        list.push((
            "Memory",
            format!("{} in {parts}{speed}", size_text(total)),
            note.into(),
        ));
    }
    for g in windows.query::<Graphics>().unwrap_or_default() {
        let screen = match (
            g.current_horizontal_resolution,
            g.current_vertical_resolution,
        ) {
            (Some(w), Some(h)) => format!(
                "Draws a screen of {w} by {h}{}.",
                g.current_refresh_rate
                    .map_or(String::new(), |r| format!(" at {r} Hz"))
            ),
            _ => "Not used for the screen right now.".into(),
        };
        list.push(("Graphics", g.name.unwrap_or_default(), screen));
    }
    for d in crate::drives().unwrap_or_default() {
        let note = match d.kind {
            "SSD" => "The fast kind, without moving parts.",
            "hard disk" => {
                "The slow kind. An SSD in its place is often the best thing for an old laptop."
            }
            _ => "Windows does not know which kind it is.",
        };
        list.push((
            "Drive",
            format!("{}, {}", d.name.trim(), size_text(d.bytes)),
            note.into(),
        ));
    }
    if let Some(s) = windows
        .query::<System>()
        .unwrap_or_default()
        .into_iter()
        .next()
    {
        let name = s.caption.unwrap_or_default().replace("Microsoft ", "");
        list.push((
            "Windows",
            format!(
                "{}, build {}",
                name.trim(),
                s.build_number.unwrap_or_default()
            ),
            String::new(),
        ));
    }
    if let Some(b) = windows
        .query::<Bios>()
        .unwrap_or_default()
        .into_iter()
        .next()
    {
        list.push((
            "Start-up software",
            b.version.unwrap_or_default(),
            "Also called BIOS. Only update it with the maker's own app.".into(),
        ));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_answers() {
        let facts = command_facts();
        println!("{facts:?}");
        assert!(facts.sound.is_some() && facts.printer.is_some() && facts.space.is_some());
        let all = programs();
        println!(
            "{} programs, {} with a size",
            all.len(),
            all.iter().filter(|p| p.size.is_some()).count()
        );
        assert!(all.len() > 5 && all.windows(2).all(|w| w[0].size >= w[1].size));
        let laptop = laptop();
        let names: Vec<_> = laptop.iter().map(|l| l.0).collect();
        for name in [
            "Laptop",
            "Processor",
            "Memory",
            "Graphics",
            "Drive",
            "Windows",
        ] {
            assert!(names.contains(&name), "{name} is missing: {names:?}");
        }
    }
}
