//! What Windows knows about Bluetooth and about things in the USB ports. Only asks, never searches or connects.

use crate::{
    live::{devices_with, flag_of, stays_in},
    sound::on_own_thread,
    system::wide,
};
use headroom_core::plugs::{Paired, Plugged, Radio, Stick, Wireless};
use serde::Deserialize;
use windows::Devices::Radios::{Radio as Part, RadioKind, RadioState};
use windows_sys::{
    Win32::{
        Foundation::DEVPROPKEY,
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW},
        System::{
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
            Services::{
                CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
                SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
            },
            SystemServices::FILE_READ_ONLY_VOLUME,
        },
    },
    core::GUID,
};
use wmi::WMIConnection;

/// What the Bluetooth page of Windows shows too: connected or not, and the battery of the thing.
const CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
/// The numbers of Windows for the way a drive is connected.
const USB: u16 = 7;
const CARD: u16 = 12;

fn radio() -> Option<Radio> {
    on_own_thread(|| {
        let all = Part::GetRadiosAsync()?.join()?;
        for one in all {
            if one.Kind()? == RadioKind::Bluetooth {
                return Ok(match one.State()? {
                    RadioState::On => Radio::On,
                    RadioState::Off => Radio::Off,
                    _ => Radio::Blocked,
                });
            }
        }
        Ok(Radio::Missing)
    })
}

/// "BTHENUM\DEV_0011AABBCCDD\..." has the address of the thing in it, and so do all of its parts.
fn address(id: &str) -> Option<&str> {
    let rest = { id.strip_prefix(r"BTHENUM\DEV_") }.or_else(|| id.strip_prefix(r"BTHLE\DEV_"))?;
    rest.get(..12)
}

fn paired() -> Option<Vec<Paired>> {
    let all = devices_with(|id| id.starts_with("BTH"))?;
    let list = { all.iter() }.filter_map(|one| {
        let address = address(&one.id)?;
        // A headset tells its battery in one of its parts, a mouse in itself.
        let battery = { all.iter() }
            .filter(|part| part.id.contains(address))
            .find_map(|part| flag_of(part.device, &BATTERY));
        Some(Paired {
            name: one.name.clone(),
            connected: flag_of(one.device, &CONNECTED).is_some_and(|c| c != 0),
            battery: battery.filter(|b| (1..=100).contains(b)),
            trouble: one.trouble,
        })
    });
    Some(list.collect())
}

/// Whether a part of Windows runs. `None` if Windows does not say.
fn runs(name: &str) -> Option<bool> {
    let name = wide(name);
    let mut status = SERVICE_STATUS::default();
    // SAFETY: a null terminated text and a value of ours; each handle is closed once and not used afterwards.
    let told = unsafe {
        let all = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if all.is_null() {
            return None;
        }
        let one = OpenServiceW(all, name.as_ptr(), SERVICE_QUERY_STATUS);
        let told = !one.is_null() && QueryServiceStatus(one, &mut status) != 0;
        if !one.is_null() {
            CloseServiceHandle(one);
        }
        CloseServiceHandle(all);
        told
    };
    told.then_some(status.dwCurrentState == SERVICE_RUNNING)
}

pub fn wireless_facts() -> Wireless {
    Wireless {
        radio: radio(),
        service: runs("bthserv"),
        paired: paired(),
    }
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_Disk", rename_all = "PascalCase")]
struct Disk {
    number: u32,
    friendly_name: Option<String>,
    bus_type: u16,
    is_offline: Option<bool>,
    is_read_only: Option<bool>,
    size: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_Partition", rename_all = "PascalCase")]
struct Share {
    disk_number: u32,
    /// "E:\" and the long name of the same place.
    access_paths: Option<Vec<String>>,
}

fn letter(paths: &[String]) -> Option<char> {
    { paths.iter() }
        .find(|p| p.len() <= 3 && p.as_bytes().get(1) == Some(&b':'))
        .and_then(|p| p.chars().next())
}

/// Whether it can be read, whether it is locked, and whether it is written in the old way.
fn read(letter: char) -> Option<(bool, bool)> {
    let root = wide(&format!("{letter}:\\"));
    let (mut flags, mut kind) = (0, [0u16; 16]);
    // SAFETY: a null terminated text; the size is that of the buffer; what is not wanted may be null.
    let good = unsafe {
        // Otherwise Windows would show a box of its own for an empty slot.
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut flags,
            kind.as_mut_ptr(),
            kind.len() as u32,
        )
    } != 0;
    let kind = String::from_utf16_lossy(&kind);
    good.then(|| (flags & FILE_READ_ONLY_VOLUME != 0, kind.starts_with("FAT")))
}

fn space(letter: char) -> Option<(u64, u64)> {
    let root = wide(&format!("{letter}:\\"));
    let (mut free, mut all) = (0, 0);
    // SAFETY: a null terminated text and two numbers of ours; the third may be null.
    let good =
        unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut all, std::ptr::null_mut()) };
    (good != 0 && all > 0).then_some((free, all))
}

fn sticks() -> Option<Vec<Stick>> {
    let windows = WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Storage").ok()?;
    let disks: Vec<Disk> = windows.query().ok()?;
    let disks: Vec<Disk> = { disks.into_iter() }
        // A slot without a card has no size.
        .filter(|d| [USB, CARD].contains(&d.bus_type) && d.size.is_some_and(|s| s > 0))
        .collect();
    if disks.is_empty() {
        return Some(Vec::new());
    }
    let shares: Vec<Share> = windows.query().ok()?;
    let one = |disk: Disk| {
        let letter = { shares.iter() }
            .filter(|s| s.disk_number == disk.number)
            .find_map(|s| letter(s.access_paths.as_deref()?));
        let seen = letter.and_then(read);
        Stick {
            name: disk
                .friendly_name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "A drive without a name".into()),
            letter,
            readable: seen.is_some(),
            locked: disk.is_read_only == Some(true) || seen.is_some_and(|s| s.0),
            offline: disk.is_offline == Some(true),
            small_files: seen.is_some_and(|s| s.1),
            space: letter.and_then(space),
        }
    };
    Some(disks.into_iter().map(one).collect())
}

pub fn plugged_facts() -> Plugged {
    // Hubs are built in, and so is what Windows does not expect to be taken out.
    let things = devices_with(|id| id.starts_with(r"USB\") && !id.starts_with(r"USB\ROOT_HUB"));
    Plugged {
        things: things.map(|all| {
            { all.into_iter() }
                .filter(|t| !t.id.contains("&MI_") && (t.trouble != 0 || !stays_in(t.device)))
                .map(|t| (t.name, t.trouble))
                .collect()
        }),
        // WMI wants a thread of its own.
        sticks: std::thread::spawn(sticks).join().ok().flatten(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_letters_are_read_from_what_windows_says() {
        assert_eq!(
            address(r"BTHENUM\DEV_0011AABBCCDD\7&1&0&BLUETOOTHDEVICE"),
            Some("0011AABBCCDD")
        );
        assert_eq!(address(r"BTHENUM\{0000111E-0000}\8"), None);
        let paths = [r"\\?\Volume{1}\".to_string(), r"E:\".to_string()];
        assert_eq!(letter(&paths), Some('E'));
        assert_eq!(letter(&paths[..1]), None);
        assert!(read('C').is_some_and(|c| !c.0 && !c.1));
        assert!(space('C').is_some_and(|c| c.0 <= c.1));
    }

    #[test]
    fn this_laptop_answers_about_bluetooth_and_usb() {
        let start = std::time::Instant::now();
        let air = wireless_facts();
        // No names: they are often those of people.
        println!(
            "radio {:?}, service {:?}, paired {:?}, in {:?}",
            air.radio,
            air.service,
            air.paired.map(|p| p.len()),
            start.elapsed()
        );
        let start = std::time::Instant::now();
        let usb = plugged_facts();
        println!(
            "things {:?}, sticks {:?}, in {:?}",
            usb.things.map(|t| t.len()),
            usb.sticks.as_ref().map(Vec::len),
            start.elapsed()
        );
        assert!(usb.sticks.is_some(), "the drives can be asked");
    }
}
