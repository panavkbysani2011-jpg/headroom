//! Asks Windows about everything in the list of `headroom_core::explore`, and reads folders, loaded files and logs.
//! Read only, without administrator rights, and only when a person opens something. Every call here can take a second.

use crate::{process, records, registry, startup, system::wide, tools};
use headroom_core::{
    explore::{From, Meaning, Meanings, Row, Value, items, plain_class},
    startup::store_name,
};
use std::{
    collections::HashMap,
    os::windows::fs::MetadataExt,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::UNIX_EPOCH,
};
use windows::{
    Win32::System::{
        Com::{
            CLSCTX_ALL, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        },
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::VARIANT,
        Wmi::{
            IWbemClassObject, IWbemLocator, IWbemQualifierSet, WBEM_FLAG_USE_AMENDED_QUALIFIERS,
            WbemLocator,
        },
    },
    core::{BSTR, HSTRING},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE, SYSTEMTIME},
    NetworkManagement::WiFi::{
        WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE, WLAN_STATISTICS, WlanCloseHandle,
        WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
        wlan_intf_opcode_channel_number, wlan_intf_opcode_rssi, wlan_intf_opcode_statistics,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW,
            TH32CS_SNAPMODULE,
        },
        Registry::HKEY_CURRENT_USER,
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    },
};
use wmi::{IWbemClassWrapper, Variant, WMIConnection, WMIError};

/// A longer list helps nobody, and would only be slow.
const MOST: usize = 3_000;
/// Things inside things inside things.
const DEEPEST: u8 = 3;

/// Why there is nothing to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// Only an administrator may see it.
    Admin,
    /// This laptop or this version of Windows does not have it.
    Missing,
    Failed(i32),
}

fn closed(error: &WMIError) -> Closed {
    let WMIError::HResultError { hres } = error else {
        return Closed::Failed(0);
    };
    match *hres as u32 {
        // Access denied, in the words of WMI, of Windows, and of the parts behind them.
        0x8004_1003 | 0x8007_0005 | 0x8004_1062 => Closed::Admin,
        // No such class, no such place, not possible here.
        0x8004_1010 | 0x8004_100E | 0x8004_100C | 0x8004_1002 => Closed::Missing,
        // The part of Windows behind it is not running, cannot list them, or does not start here.
        0x8004_1001 | 0x8004_1004 | 0x8004_1024 | 0x8004_1014 => Closed::Missing,
        _ => Closed::Failed(*hres),
    }
}

fn value(from: Variant, deep: u8) -> Value {
    match from {
        Variant::String(text) => Value::Text(text),
        Variant::I1(n) => Value::Number(n.into()),
        Variant::I2(n) => Value::Number(n.into()),
        Variant::I4(n) => Value::Number(n.into()),
        Variant::I8(n) => Value::Number(n as f64),
        Variant::R4(n) => Value::Number(n.into()),
        Variant::R8(n) => Value::Number(n),
        Variant::Bool(yes) => Value::Yes(yes),
        Variant::UI1(n) => Value::Number(n.into()),
        Variant::UI2(n) => Value::Number(n.into()),
        Variant::UI4(n) => Value::Number(n.into()),
        Variant::UI8(n) => Value::Number(n as f64),
        Variant::Array(list) => Value::List(list.into_iter().map(|v| value(v, deep)).collect()),
        Variant::Object(thing) if deep < DEEPEST => Value::Inside(row(&thing, deep + 1)),
        _ => Value::Nothing,
    }
}

fn row(thing: &IWbemClassWrapper, deep: u8) -> Row {
    let names = thing.list_properties().unwrap_or_default();
    let read = |name: String| {
        let value = value(thing.get_property(&name).ok()?, deep);
        Some((name, value))
    };
    names.into_iter().filter_map(read).collect()
}

/// The answer to one question. Call it on a thread of its own.
pub fn ask(place: &str, question: &str) -> Result<Vec<Row>, Closed> {
    ask_until(place, question, &AtomicBool::new(false))
}

/// The same, but it ends early once nobody wants to know any more.
pub fn ask_until(place: &str, question: &str, stop: &AtomicBool) -> Result<Vec<Row>, Closed> {
    let windows = WMIConnection::with_namespace_path(place).map_err(|e| closed(&e))?;
    let answers = windows.exec_query(question).map_err(|e| closed(&e))?;
    let mut rows = Vec::new();
    for answer in answers.take(MOST) {
        match answer {
            Ok(thing) => rows.push(row(&thing, 0)),
            Err(error) if rows.is_empty() => return Err(closed(&error)),
            Err(_) => break,
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
    }
    Ok(rows)
}

/// These would search through every file of the drive or every line of every log.
const ENDLESS: [&str; 6] = [
    "CIM_DataFile",
    "Win32_Directory",
    "Win32_ShortcutFile",
    "Win32_CodecFile",
    "Win32_NTLogEvent",
    "Win32_PingStatus",
];

/// Every list that Windows has and that is not on the page already.
pub fn classes() -> Result<Vec<Row>, Closed> {
    const PLACES: [(&str, &str); 4] = [
        (r"ROOT\cimv2", "Windows"),
        (r"ROOT\StandardCimv2", "Network"),
        (r"ROOT\Microsoft\Windows\Storage", "Storage"),
        (r"ROOT\wmi", "Drivers"),
    ];
    let known: Vec<&str> = items()
        .iter()
        .filter_map(|i| match i.from {
            From::Ask(_, class, "") => Some(class),
            _ => None,
        })
        .collect();
    let mut rows = Vec::new();
    for (place, area) in PLACES {
        let windows = WMIConnection::with_namespace_path(place).map_err(|e| closed(&e))?;
        let all = windows
            .exec_query("SELECT * FROM meta_class")
            .map_err(|e| closed(&e))?;
        for class in all.flatten() {
            let Ok(name) = class.class() else { continue };
            // SAFETY: a plain call on an object that Windows gave us.
            let Ok(notes) = (unsafe { class.inner.GetQualifierSet() }) else {
                continue;
            };
            let has = |what: &str| note(&notes, what) != Value::Nothing;
            let from = note(&notes, "provider").raw();
            // Only lists that are filled when asked. The one about installed packages is left out for good:
            // Windows checks and repairs every program when somebody only reads it.
            let good = has("dynamic")
                && !has("association")
                && !from.is_empty()
                && !from.contains("MSI")
                && !name.contains("PerfRawData")
                && !name.contains("Event")
                && !ENDLESS.contains(&name.as_str())
                && !known.contains(&name.as_str());
            if good {
                rows.push(vec![
                    text("ListName", plain_class(&name)),
                    text("Area", area),
                    text("Class", name),
                    text("Place", place),
                ]);
            }
        }
    }
    rows.sort_by_key(|r| r.first().map(|(_, name)| name.raw().to_lowercase()));
    Ok(rows)
}

/// What is in one of those lists. Each line gets the first name that it has.
pub fn rows_of(place: &str, class: &str, stop: &AtomicBool) -> Result<Vec<Row>, Closed> {
    const NAMES: [&str; 9] = [
        "Name",
        "Caption",
        "DisplayName",
        "FriendlyName",
        "ElementName",
        "InstanceName",
        "Description",
        "DeviceID",
        "InstanceID",
    ];
    let good = |t: &str| t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    // It goes into the question, so it may only be a name.
    if !good(class) || class.is_empty() {
        return Err(Closed::Missing);
    }
    let mut rows = ask_until(place, &format!("SELECT * FROM {class}"), stop)?;
    for (at, row) in rows.iter_mut().enumerate() {
        let name = NAMES.iter().find_map(|name| {
            let (_, value) = row.iter().find(|(key, _)| key == name)?;
            Some(value.raw()).filter(|v| !v.is_empty())
        });
        let name = name.unwrap_or_else(|| format!("Number {}", at + 1));
        row.push(text("LineName", name));
    }
    Ok(rows)
}

/// Every installed program that Windows lists, largest first.
pub fn programs() -> Result<Vec<Row>, Closed> {
    let all = tools::programs().into_iter().map(|p| {
        vec![
            text("Name", p.name),
            p.size
                .map_or(("Size".into(), Value::Nothing), |s| size("Size", s)),
            text("Version", p.version),
            text("CompanyName", p.maker),
            text("Path", p.folder),
            text("InstallDate", p.day),
            text("UninstallString", p.remove),
        ]
    });
    Ok(all.collect())
}

/// Every app from the Store for this person, by name.
pub fn store_apps() -> Result<Vec<Row>, Closed> {
    const LIST: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let mut rows: Vec<Row> = registry::key_names(HKEY_CURRENT_USER, LIST)
        .into_iter()
        .filter_map(|full| {
            // "Maker.App_1.2.3.0_x64__a1b2c3"
            let mut parts = full.split('_');
            let (name, version, kind) = (parts.next()?, parts.next()?, parts.next()?);
            let path = registry::text(
                HKEY_CURRENT_USER,
                &format!(r"{LIST}\{full}"),
                "PackageRootFolder",
            );
            // Windows also remembers those that are gone.
            let path = path.filter(|p| Path::new(p).exists())?;
            Some(vec![
                text("Name", store_name(name)),
                text("Version", version),
                text("Architecture", kind),
                text("PackageName", name),
                text("Path", path),
            ])
        })
        .collect();
    rows.sort_by_key(|r| r.first().map(|(_, name)| name.raw().to_lowercase()));
    if rows.is_empty() {
        return Err(Closed::Missing);
    }
    Ok(rows)
}

/// Memory that the Wi-Fi part of Windows gave us.
struct Given<T>(*mut T);

impl<T> Drop for Given<T> {
    fn drop(&mut self) {
        // SAFETY: it came from that part of Windows and is freed once.
        unsafe { WlanFreeMemory(self.0.cast()) };
    }
}

struct Wlan(HANDLE);

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: opened once and closed once.
        unsafe { WlanCloseHandle(self.0, std::ptr::null()) };
    }
}

/// Who used the microphone and the camera.
pub fn listening() -> Result<Vec<Row>, Closed> {
    let line = |l: crate::Listened| {
        let what = if l.camera { "Camera" } else { "Microphone" };
        let when = match l.until {
            None => "Now".to_string(),
            Some(until) => local_text(until as i64),
        };
        let long = l.until.map(|until| (until - l.from.min(until)) as f64);
        let mut row = Row::from([
            text("App", l.app),
            text("Used", what),
            text("Last", format!("{what}, {when}")),
            text("Began", local_text(l.from as i64)),
        ]);
        row.extend(long.map(|s| ("Seconds".to_string(), Value::Number(s))));
        row
    };
    Ok(crate::listened().into_iter().map(line).collect())
}

/// The radio link. Only what Windows tells without asking the person for the place where they are, so no names of
/// networks.
pub fn wifi() -> Result<Vec<Row>, Closed> {
    let (mut version, mut handle) = (0, std::ptr::null_mut());
    // SAFETY: both only receive a number and a handle.
    if unsafe { WlanOpenHandle(2, std::ptr::null(), &mut version, &mut handle) } != 0 {
        return Err(Closed::Missing);
    }
    let handle = Wlan(handle);
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    // SAFETY: the handle is open and `list` receives memory that `Given` frees.
    if unsafe { WlanEnumInterfaces(handle.0, std::ptr::null(), &mut list) } != 0 || list.is_null() {
        return Err(Closed::Missing);
    }
    let list = Given(list);
    // SAFETY: Windows filled it; the parts stand behind each other, as many as it says.
    let parts = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*list.0).InterfaceInfo)
                .cast::<windows_sys::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO>(),
            (*list.0).dwNumberOfItems as usize,
        )
    };
    let mut rows = Vec::new();
    for part in parts {
        let read = |what: WLAN_INTF_OPCODE, least: usize| {
            let (mut size, mut data) = (0u32, std::ptr::null_mut());
            // SAFETY: the handle is open, the id lives through the call, and `data` is freed by `Given`.
            let result = unsafe {
                WlanQueryInterface(
                    handle.0,
                    &part.InterfaceGuid,
                    what,
                    std::ptr::null(),
                    &mut size,
                    &mut data,
                    std::ptr::null_mut(),
                )
            };
            (result == 0 && !data.is_null())
                .then(|| Given(data.cast::<u8>()))
                .filter(|_| size as usize >= least)
        };
        let small = |what| {
            // SAFETY: Windows gave at least four bytes, and they are read wherever they lie.
            read(what, 4).map(|d| unsafe { d.0.cast::<i32>().read_unaligned() })
        };
        let end = part.strInterfaceDescription.iter().position(|c| *c == 0);
        let name = String::from_utf16_lossy(&part.strInterfaceDescription[..end.unwrap_or(256)]);
        let mut row = vec![text("Description", name)];
        if let Some(strength) = small(wlan_intf_opcode_rssi).filter(|s| (-120..0).contains(s)) {
            let share = ((strength + 100) * 2).clamp(0, 100);
            row.push(("WifiQuality".into(), Value::Number(share.into())));
            row.push(text("WifiStrength", format!("{strength} dBm")));
        }
        if let Some(channel) = small(wlan_intf_opcode_channel_number).filter(|c| *c > 0) {
            row.push(("WifiChannel".into(), Value::Number(channel.into())));
            let band = if channel <= 14 {
                "2.4 GHz"
            } else {
                "5 or 6 GHz"
            };
            row.push(text("WifiBand", band));
        }
        if let Some(data) = read(wlan_intf_opcode_statistics, size_of::<WLAN_STATISTICS>()) {
            // SAFETY: the size was checked, and it is read wherever it lies.
            let all = unsafe { data.0.cast::<WLAN_STATISTICS>().read_unaligned() };
            let [radio] = all.PhyCounters;
            for (name, count) in [
                ("WifiSent", all.MacUcastCounters.ullTransmittedFrameCount),
                ("WifiReceived", all.MacUcastCounters.ullReceivedFrameCount),
                ("WifiRetried", radio.ullRetryCount),
                ("WifiFailed", radio.ullFailedCount),
                ("WifiBroken", radio.ullFCSErrorCount),
                ("WifiHandshake", all.ullFourWayHandshakeFailures),
            ] {
                // The largest number stands for "this part does not count it".
                if count != u64::MAX {
                    row.push((name.into(), Value::Number(count as f64)));
                }
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

fn note(all: &IWbemQualifierSet, name: &str) -> Value {
    let mut found = VARIANT::default();
    // SAFETY: Windows fills `found`, which is a valid empty one and clears itself.
    let good = unsafe { all.Get(&HSTRING::from(name), 0, &mut found, std::ptr::null_mut()) };
    match good.ok().and_then(|()| Variant::from_variant(&found).ok()) {
        Some(read) => value(read, 0),
        None => Value::Nothing,
    }
}

fn texts(from: Value) -> Vec<String> {
    match from {
        Value::List(list) => list.iter().map(Value::raw).collect(),
        _ => Vec::new(),
    }
}

fn class(place: &str, name: &str) -> windows::core::Result<IWbemClassObject> {
    // SAFETY: plain calls on objects that Windows gave us; every text lives through its call.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_ALL)?;
        let none = BSTR::new();
        let services =
            locator.ConnectServer(&BSTR::from(place), &none, &none, &none, 0, &none, None)?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        let mut found = None;
        services.GetObject(
            &BSTR::from(name),
            WBEM_FLAG_USE_AMENDED_QUALIFIERS,
            None,
            Some(&mut found),
            None,
        )?;
        found.ok_or_else(windows::core::Error::empty)
    }
}

/// What Windows itself says about each value of a class: an explanation, the unit, and words for codes.
pub fn meanings(place: &str, name: &str) -> Meanings {
    let mut all = Meanings {
        class: name.into(),
        ..Meanings::default()
    };
    // Also starts what is needed on this thread.
    let Ok(_windows) = WMIConnection::with_namespace_path(place) else {
        return all;
    };
    let Ok(class) = class(place, name) else {
        return all;
    };
    let names = IWbemClassWrapper::new(class.clone()).list_properties();
    for name in names.unwrap_or_default() {
        // SAFETY: the name lives through the call.
        let Ok(notes) = (unsafe { class.GetPropertyQualifierSet(&HSTRING::from(&name)) }) else {
            continue;
        };
        let words = texts(note(&notes, "Values"));
        let codes = texts(note(&notes, "ValueMap"));
        let words = if codes.is_empty() {
            // Without a list of codes they are counted from 0.
            words
                .into_iter()
                .enumerate()
                .map(|(i, w)| (i.to_string(), w))
                .collect()
        } else {
            codes.into_iter().zip(words).collect()
        };
        all.all.insert(
            name,
            Meaning {
                text: note(&notes, "Description").raw(),
                units: note(&notes, "Units").raw(),
                words,
            },
        );
    }
    all
}

/// The numbers and names of everything that runs.
pub fn program_names() -> HashMap<u32, String> {
    let all = process::family().unwrap_or_default();
    all.iter()
        .map(|(pid, _, name)| (*pid, name.clone()))
        .collect()
}

/// "24 Dec 2026, 18:45" by the clock of this laptop.
pub fn local_text(at: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let ticks = (at + 11_644_473_600).max(0) as u64 * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut world, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: both only fill the structs; without a time zone the one of this laptop is used.
    let good = unsafe {
        FileTimeToSystemTime(&file, &mut world) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &world, &mut here) != 0
    };
    if !good {
        return String::new();
    }
    let month = MONTHS
        .get(usize::from(here.wMonth.max(1)) - 1)
        .copied()
        .unwrap_or_default();
    format!(
        "{} {month} {}, {:02}:{:02}",
        here.wDay, here.wYear, here.wHour, here.wMinute
    )
}

fn text(name: &str, value: impl Into<String>) -> (String, Value) {
    (name.into(), Value::Text(value.into()))
}

fn size(name: &str, value: u64) -> (String, Value) {
    (name.into(), Value::Number(value as f64))
}

/// Files that are elsewhere, such as links and those only in the cloud, take no room here.
const ELSEWHERE: u32 = 0x0000_0400 | 0x0000_1000 | 0x0004_0000 | 0x0040_0000;

fn inside(folder: &Path, stop: &AtomicBool, closed: &AtomicUsize) -> (u64, u64) {
    let (mut bytes, mut count) = (0, 0);
    let mut todo = vec![folder.to_path_buf()];
    while let Some(folder) = todo.pop() {
        let Ok(list) = std::fs::read_dir(&folder) else {
            closed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        for entry in list.flatten() {
            if stop.load(Ordering::Relaxed) {
                return (bytes, count);
            }
            // From the folder's own list, so no file is opened.
            let Ok(facts) = entry.metadata() else {
                continue;
            };
            if facts.file_attributes() & ELSEWHERE != 0 {
                continue;
            }
            if facts.is_dir() {
                todo.push(entry.path());
            } else {
                bytes += facts.len();
                count += 1;
            }
        }
    }
    (bytes, count)
}

/// A folder: each thing in it with its size. Large folders take a while, so `tell` gets what is known so far.
/// Gives back how many folders may only be opened by an administrator.
pub fn folder(
    path: &str,
    stop: &AtomicBool,
    mut tell: impl FnMut(&[Row]),
) -> Result<usize, Closed> {
    let refused = AtomicUsize::new(0);
    let list = std::fs::read_dir(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => Closed::Admin,
        std::io::ErrorKind::NotFound => Closed::Missing,
        _ => Closed::Failed(e.raw_os_error().unwrap_or_default()),
    })?;
    let (mut rows, mut folders) = (Vec::new(), Vec::new());
    for entry in list.flatten() {
        let Ok(facts) = entry.metadata() else {
            continue;
        };
        let (place, name) = (
            entry.path(),
            entry.file_name().to_string_lossy().into_owned(),
        );
        let away = facts.file_attributes() & ELSEWHERE != 0;
        let seconds = |t: std::io::Result<std::time::SystemTime>| {
            let since = t.ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(local_text(since.as_secs() as i64))
        };
        let mut row = vec![
            text("FileName", name),
            text("Path", place.to_string_lossy()),
        ];
        for (key, time) in [
            ("Changed", facts.modified()),
            ("Created", facts.created()),
            ("Opened", facts.accessed()),
        ] {
            row.extend(seconds(time).map(|t| text(key, t)));
        }
        let marks = [
            (0x1, "read only"),
            (0x2, "hidden"),
            (0x4, "belongs to Windows"),
            (0x800, "pressed small"),
            (0x4000, "locked for others"),
        ];
        let marks: Vec<&str> = marks
            .iter()
            .filter(|(bit, _)| facts.file_attributes() & bit != 0)
            .map(|(_, w)| *w)
            .collect();
        row.push(text("Marks", marks.join(", ")));
        if away {
            row.push(text(
                "Elsewhere",
                "A link, or a file that is only in the cloud. It takes no room here.",
            ));
            row.push(size("FileSize", 0));
        } else if facts.is_dir() {
            folders.push((rows.len(), place.clone()));
            // Opens the next step.
            row.push(text("Folder", place.to_string_lossy()));
            row.push(size("FileSize", 0));
        } else {
            row.push(size("FileSize", facts.len()));
            if let Some((product, maker)) = place
                .extension()
                .is_some_and(|e| {
                    ["exe", "dll", "sys"]
                        .iter()
                        .any(|k| e.eq_ignore_ascii_case(k))
                })
                .then(|| startup::about(&place))
                .flatten()
            {
                row.push(text("Product", product));
                row.push(text("CompanyName", maker));
            }
        }
        rows.push(row);
    }
    tell(&rows);
    let mut told = std::time::Instant::now();
    for (at, place) in folders {
        let (bytes, files) = inside(&place, stop, &refused);
        if stop.load(Ordering::Relaxed) {
            return Ok(0);
        }
        if let Some(row) = rows.get_mut(at) {
            if let Some((_, value)) = row.iter_mut().find(|(k, _)| k == "FileSize") {
                *value = Value::Number(bytes as f64);
            }
            row.push(size("Files", files));
        }
        if told.elapsed().as_millis() > 700 {
            tell(&rows);
            told = std::time::Instant::now();
        }
    }
    tell(&rows);
    Ok(refused.into_inner())
}

/// Every file that a program has loaded, those of others first.
pub fn modules(pid: u32) -> Result<Vec<Row>, Closed> {
    // SAFETY: gives a handle that is closed when `list` is dropped, or -1.
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) };
    if list as isize == -1 {
        return Err(Closed::Admin);
    }
    let list = process::Handle(list);
    let mut entry = MODULEENTRY32W {
        dwSize: size_of::<MODULEENTRY32W>() as u32,
        ..Default::default()
    };
    let own = process::file_of_pid(pid).unwrap_or_default();
    let own = startup::about(Path::new(&own))
        .map(|(_, maker)| maker)
        .unwrap_or_default();
    let mut rows = Vec::new();
    // SAFETY: the list is open and dwSize is set.
    let mut more = unsafe { Module32FirstW(list.0, &mut entry) } != 0;
    while more {
        let read = |units: &[u16]| {
            let end = units.iter().position(|c| *c == 0).unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end])
        };
        let (name, path) = (read(&entry.szModule), read(&entry.szExePath));
        let (product, maker) = startup::about(Path::new(&path)).unwrap_or_default();
        let whose = match () {
            () if maker.contains("Microsoft") => "Windows",
            () if !maker.is_empty() && maker == own => "The app itself",
            () if maker.is_empty() => "It does not say whose it is",
            () => "Another maker",
        };
        rows.push(vec![
            text("FileName", name),
            text("Whose", whose),
            text("Product", product),
            text("CompanyName", maker),
            text("Path", path),
            size("ModuleSize", entry.modBaseSize.into()),
        ]);
        // SAFETY: see above.
        more = unsafe { Module32NextW(list.0, &mut entry) } != 0;
    }
    let order = |row: &Row| {
        let whose = row.iter().find(|(k, _)| k == "Whose").map(|(_, v)| v.raw());
        match whose.as_deref() {
            Some("Another maker") => 0,
            Some("It does not say whose it is") => 1,
            Some("The app itself") => 2,
            _ => 3,
        }
    };
    rows.sort_by_key(order);
    Ok(rows)
}

/// The newest lines of a log, with the sentence that Event Viewer shows.
pub fn log(name: &str) -> Result<Vec<Row>, Closed> {
    records::newest(&wide(name), 200).ok_or(Closed::Admin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use headroom_core::explore::{Around, From, facts, item, items};

    /// Takes half a minute, so it is asked for by name: cargo test every_question -- --ignored --nocapture
    #[test]
    #[ignore = "asks Windows everything"]
    fn every_question_is_understood() {
        let names = program_names();
        let around = Around {
            program: &|p| names.get(&p).cloned(),
            time: &local_text,
        };
        let mut bad = 0;
        for i in items().iter().filter(|i| i.group != "behind") {
            let From::Ask(place, class, _) = i.from else {
                continue;
            };
            if let Some(question) = i.quick() {
                let start = std::time::Instant::now();
                let rows = ask(place, &question).unwrap_or_default();
                let words = i.answer(&rows, &meanings(place, class), &around);
                println!(
                    "{:18} -> {words} [{} ms]",
                    i.id,
                    start.elapsed().as_millis()
                );
            }
            let start = std::time::Instant::now();
            let answer = ask(place, &i.question(&Vec::new()));
            let words = meanings(place, class);
            let took = start.elapsed().as_millis();
            match answer {
                Err(why) => {
                    println!("{:18} {why:?} {took} ms", i.id);
                    bad += u32::from(matches!(why, Closed::Failed(_)));
                }
                Ok(rows) => {
                    println!(
                        "{:18} {} rows, {} explained, {took} ms",
                        i.id,
                        rows.len(),
                        words.all.len()
                    );
                    for (at, line) in i.lines(&rows, &words, &around).into_iter().take(2) {
                        println!("    {} | {} | {:.2}", line.name, line.value, line.share);
                        for f in facts(&rows[at], &words, &around)
                            .iter()
                            .take(if std::env::var("ALL").is_ok() { 99 } else { 4 })
                        {
                            println!("        {}: {}   [{}]", f.name, f.value, f.meaning);
                        }
                        for (next, with) in i.deeper(&rows[at]) {
                            if let From::Ask(place, ..) = next.from {
                                let got = ask(place, &next.question(&with)).map(|r| r.len());
                                println!("        > {} {got:?}", next.title);
                                bad += u32::from(matches!(got, Err(Closed::Failed(_))));
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(bad, 0);
    }

    #[test]
    fn windows_answers_and_explains() {
        let From::Ask(place, class, _) = item("memory-now").expect("there").from else {
            panic!("a question");
        };
        let rows =
            ask(place, "SELECT * FROM Win32_PerfFormattedData_PerfOS_Memory").expect("answers");
        let free = rows[0]
            .iter()
            .find(|(k, _)| k == "AvailableBytes")
            .expect("there");
        assert!(matches!(free.1, Value::Number(n) if n > 0.0), "{free:?}");
        assert!(!meanings(place, class).all["AvailableBytes"].text.is_empty());
        assert_eq!(
            ask(place, "SELECT * FROM NoSuchThing_x"),
            Err(Closed::Missing)
        );
    }

    #[test]
    fn the_rest_of_windows_can_be_opened() {
        let all = classes().expect("answers");
        let get = |row: &Row, key: &str| {
            let found = row.iter().find(|(k, _)| k == key);
            found.map(|(_, v)| v.raw()).unwrap_or_default()
        };
        println!("{} lists", all.len());
        assert!(all.len() > 100);
        // Reading this one would make Windows repair programs.
        for never in ["Win32_Product", "Win32_SoftwareFeature", "CIM_DataFile"] {
            assert!(all.iter().all(|r| get(r, "Class") != never), "{never}");
        }
        let one = all.iter().find(|r| get(r, "Class") == "Win32_SystemBIOS");
        println!("{one:?}");
        let zones = rows_of(r"ROOT\cimv2", "Win32_TimeZone", &AtomicBool::new(false));
        assert!(!get(&zones.expect("answers")[0], "LineName").is_empty());
        let never = rows_of(r"ROOT\cimv2", "x WHERE 1=1", &AtomicBool::new(false));
        assert_eq!(never, Err(Closed::Missing));
        if std::env::var("ALL").is_ok() {
            let (mut full, mut slow) = (0, Vec::new());
            for row in &all {
                let start = std::time::Instant::now();
                let got = rows_of(
                    &get(row, "Place"),
                    &get(row, "Class"),
                    &AtomicBool::new(false),
                );
                full += u32::from(got.as_ref().is_ok_and(|r| !r.is_empty()));
                let took = start.elapsed().as_millis();
                if took > 3000 || matches!(got, Err(Closed::Failed(_))) {
                    slow.push(format!(
                        "{} {took} ms {:?}",
                        get(row, "Class"),
                        got.map(|r| r.len())
                    ));
                }
            }
            println!("{full} are not empty\n{}", slow.join("\n"));
        }
    }

    #[test]
    fn programs_and_the_radio_are_read() {
        let all = programs().expect("a list");
        assert!(all.iter().all(|r| !r[0].1.raw().is_empty()));
        let store = store_apps().map(|l| l.len());
        println!("{} programs, {store:?} store apps", all.len());
        println!("{:?}", all.first().map(|r| &r[1..4]));
        // A computer without Wi-Fi has none.
        if let Ok(parts) = wifi() {
            println!("{parts:#?}");
        }
    }

    #[test]
    fn a_folder_is_measured_and_a_file_loaded() {
        let base = std::env::temp_dir().join(format!("headroom-explore-{}", std::process::id()));
        std::fs::create_dir_all(base.join(r"a\deep")).expect("made");
        std::fs::write(base.join(r"a\deep\one"), vec![0; 3000]).expect("written");
        std::fs::write(base.join("two"), vec![0; 500]).expect("written");
        let mut last = Vec::new();
        let refused = folder(&base.to_string_lossy(), &AtomicBool::new(false), |rows| {
            last = rows.to_vec()
        });
        std::fs::remove_dir_all(&base).expect("removed");
        assert_eq!(refused, Ok(0));
        let get = |name: &str, key: &str| {
            let row = last.iter().find(|r| r[0].1.raw() == name).expect("there");
            row.iter().find(|(k, _)| k == key).map(|(_, v)| v.raw())
        };
        assert_eq!(get("a", "FileSize").as_deref(), Some("3000"));
        assert_eq!(get("a", "Files").as_deref(), Some("1"));
        assert_eq!(get("two", "FileSize").as_deref(), Some("500"));
        assert_eq!(get("two", "Folder"), None);

        let own = modules(std::process::id()).expect("may look at itself");
        assert!(
            own.iter()
                .any(|r| r[0].1.raw().eq_ignore_ascii_case("kernel32.dll"))
        );
    }

    #[test]
    fn the_log_has_sentences() {
        let rows = log("Application").expect("may be read");
        println!("{:#?}", rows.first());
        assert!(rows.len() > 5);
        let said = rows
            .iter()
            .filter(|r| r.iter().any(|(k, v)| k == "Message" && !v.raw().is_empty()));
        assert!(said.count() * 2 > rows.len());
    }
}
