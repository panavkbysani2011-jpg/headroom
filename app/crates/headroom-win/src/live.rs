//! What happens right now: windows that do not answer, the taskbar, and devices that do not work.

use crate::{
    process, registry,
    system::{wide, windows_folder},
};
use headroom_core::live::{Mark, Silent};
use std::io;
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::{
        CM_DEVCAP_HARDWAREDISABLED, CM_DRP_CAPABILITIES, CM_DRP_DEVICEDESC, CM_DRP_FRIENDLYNAME,
        CM_DRP_REMOVAL_POLICY, CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT,
        CM_Get_DevNode_PropertyW, CM_Get_DevNode_Registry_PropertyW, CM_Get_DevNode_Status,
        CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
        CM_Locate_DevNodeW, CM_REMOVAL_POLICY_EXPECT_NO_REMOVAL, CR_SUCCESS, DN_HAS_PROBLEM,
    },
    Foundation::DEVPROPKEY,
    System::{Registry::HKEY_CURRENT_USER, WindowsProgramming::QueryUnbiasedInterruptTime},
    UI::WindowsAndMessaging::FindWindowW,
};

/// Programs with a window on the screen that has not answered Windows for five seconds.
pub fn silent() -> Vec<Silent> {
    let mut list: Vec<Silent> = crate::look::frozen_pids()
        .into_iter()
        .filter_map(|pid| {
            Some(Silent {
                app: headroom_core::plain_name(&process::app_name_of(pid)?),
                pid,
                started: process::started_at(pid)?,
            })
        })
        .collect();
    list.dedup();
    list
}

/// Ends one program by force, if it is still the same one. Work in it that is not saved is lost, so only after asking.
pub fn end_by_force(one: &Silent) -> io::Result<()> {
    process::end_same(one.pid, one.started)
}

/// What harmful programs like to change. Stays on the laptop and is only compared with the next look.
pub fn marks() -> Vec<(Mark, String)> {
    const NET: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    const PAGES: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https";
    let text = |key: &str, name: &str| registry::text(HKEY_CURRENT_USER, key, name);
    // Newer versions of Windows keep it in the first place, and leave an old one in the second.
    let browser = [r"UserChoiceLatest\ProgId", "UserChoice"]
        .iter()
        .find_map(|place| text(&format!(r"{PAGES}\{place}"), "ProgId"))
        .unwrap_or_default();
    // "ChromeHTML", "FirefoxURL-308046B0AF4A39CB", "MSEdgeHTM"
    let browser = browser.split(['-', '.']).next().unwrap_or_default();
    let browser = ["HTML", "HTM", "URL", "Hash"]
        .iter()
        .find_map(|end| browser.strip_suffix(end))
        .unwrap_or(browser);
    let on = registry::number(HKEY_CURRENT_USER, NET, "ProxyEnable") == Some(1);
    let server = on.then(|| text(NET, "ProxyServer")).flatten();
    let proxy = server.or_else(|| text(NET, "AutoConfigURL"));
    let hosts = windows_folder()
        .and_then(|w| std::fs::metadata(w.join(r"System32\drivers\etc\hosts")).ok())
        .map(|file| format!("{} {:?}", file.len(), file.modified().ok()));
    vec![
        (Mark::Browser, browser.into()),
        (Mark::Proxy, proxy.unwrap_or_default()),
        (Mark::Hosts, hosts.unwrap_or_default()),
    ]
}

/// Seconds since the start in which the laptop was not asleep.
pub fn awake() -> f64 {
    let mut time = 0;
    // SAFETY: writes one number into `time`.
    unsafe { QueryUnbiasedInterruptTime(&mut time) };
    time as f64 / 1e7
}

/// True if this program still runs, and not another one with the same number.
pub fn runs(one: &Silent) -> bool {
    process::started_at(one.pid) == Some(one.started)
}

// windows-sys does not list this one. It is the call behind "ipconfig /flushdns" and needs no administrator.
#[link(name = "dnsapi")]
unsafe extern "system" {
    fn DnsFlushResolverCache() -> i32;
}

/// Empties the list of addresses that Windows remembers for sites. It asks again at the next visit.
pub fn forget_addresses() -> bool {
    // SAFETY: takes nothing and answers with yes or no.
    unsafe { DnsFlushResolverCache() != 0 }
}

/// The number of the program that draws the taskbar.
pub fn taskbar() -> Option<u32> {
    let class = wide("Shell_TrayWnd");
    // SAFETY: a null terminated text; the title may be null.
    let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    process::owner(window as isize)
}

/// Starts the taskbar and the desktop, as Windows does at sign-in.
pub fn start_taskbar() -> io::Result<()> {
    let folder =
        windows_folder().ok_or_else(|| io::Error::other("Windows does not say where it is"))?;
    std::process::Command::new(folder.join("explorer.exe"))
        .spawn()
        .map(drop)
}

/// Devices that are there and do not work, with the number Windows gives the trouble.
pub fn broken_devices() -> Vec<(String, u32)> {
    let mut list: Vec<(String, u32)> = ids(None)
        .unwrap_or_default()
        .iter()
        .filter_map(|id| look_at(id, false))
        .collect();
    list.sort();
    list.dedup();
    list
}

/// The devices of one kind, by the number that Windows gives the kind. Zero means that it works.
pub(crate) fn devices_of(class: &str) -> Option<Vec<(String, u32)>> {
    Some(
        ids(Some(class))?
            .iter()
            .filter_map(|id| look_at(id, true))
            .collect(),
    )
}

/// A device that is there, with the handle that Windows knows it by.
pub(crate) struct Thing {
    pub id: String,
    pub device: u32,
    pub name: String,
    /// The number of its trouble, 0 for none.
    pub trouble: u32,
}

/// The devices whose address is wanted. The address is in capital letters.
pub(crate) fn devices_with(wanted: impl Fn(&str) -> bool) -> Option<Vec<Thing>> {
    let list = ids(None)?.into_iter().filter_map(|id| {
        let end = id.len().saturating_sub(1);
        let text = String::from_utf16_lossy(id.get(..end)?).to_uppercase();
        if !wanted(&text) {
            return None;
        }
        let (name, trouble) = look_at(&id, true)?;
        let mut device = 0;
        // SAFETY: a null terminated text and a number of ours.
        let result =
            unsafe { CM_Locate_DevNodeW(&mut device, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        (result == CR_SUCCESS).then_some(Thing {
            id: text,
            device,
            name,
            trouble,
        })
    });
    Some(list.collect())
}

/// Built in, so that Windows never expects it to be taken out.
pub(crate) fn stays_in(device: u32) -> bool {
    property(device, CM_DRP_REMOVAL_POLICY)
        .and_then(|b| b.first().copied())
        .is_some_and(|p| u32::from(p) == CM_REMOVAL_POLICY_EXPECT_NO_REMOVAL)
}

/// A fact about a device that is one byte long: a yes, a no or a percentage.
pub(crate) fn flag_of(device: u32, key: &DEVPROPKEY) -> Option<u8> {
    let (mut value, mut size, mut kind) = (0u8, 1, 0);
    // SAFETY: a key and numbers of ours; the size is that of the one byte.
    let result =
        unsafe { CM_Get_DevNode_PropertyW(device, key, &mut kind, &mut value, &mut size, 0) };
    (result == CR_SUCCESS && size == 1).then_some(value)
}

/// The addresses of all devices that are there, each with a zero at its end.
fn ids(class: Option<&str>) -> Option<Vec<Vec<u16>>> {
    let text = class.map(wide);
    let filter = text.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
    let flags = CM_GETIDLIST_FILTER_PRESENT
        | if class.is_some() {
            CM_GETIDLIST_FILTER_CLASS
        } else {
            0
        };
    let mut size = 0;
    // SAFETY: writes one number; the filter is null or a null terminated text.
    let result = unsafe { CM_Get_Device_ID_List_SizeW(&mut size, filter, flags) };
    if result != CR_SUCCESS || size > 1 << 22 {
        return None;
    }
    let mut all = vec![0u16; size as usize];
    // SAFETY: the size given is that of the buffer; the filter as above.
    let result = unsafe { CM_Get_Device_ID_ListW(filter, all.as_mut_ptr(), size, flags) };
    if result != CR_SUCCESS {
        return None;
    }
    // Texts one after the other, each with a zero at its end.
    let ids = all.split(|c| *c == 0).filter(|id| !id.is_empty());
    Some(
        ids.map(|id| id.iter().copied().chain([0]).collect())
            .collect(),
    )
}

/// Its name and the number of its trouble, 0 for none. Those that work are left out unless `all` is asked for, because
/// a laptop has hundreds and every name is a question to Windows.
fn look_at(id: &[u16], all: bool) -> Option<(String, u32)> {
    let (mut device, mut status, mut problem) = (0, 0, 0);
    // SAFETY: a null terminated text and numbers that we own.
    unsafe {
        if CM_Locate_DevNodeW(&mut device, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_DevNode_Status(&mut status, &mut problem, device, 0) != CR_SUCCESS
        {
            return None;
        }
    }
    let mut problem = if status & DN_HAS_PROBLEM == 0 {
        0
    } else {
        problem
    };
    // Switched off with a key or in the firmware. That is a choice, not a fault.
    if problem != 0 {
        let able = property(device, CM_DRP_CAPABILITIES).and_then(|b| b.first().copied());
        if able.is_some_and(|a| u32::from(a) & CM_DEVCAP_HARDWAREDISABLED != 0) {
            problem = 0;
        }
    }
    if problem == 0 && !all {
        return None;
    }
    let name = property(device, CM_DRP_FRIENDLYNAME)
        .or_else(|| property(device, CM_DRP_DEVICEDESC))
        .map(|text| String::from_utf16_lossy(&text))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "A device without a name".into());
    Some((name, problem))
}

fn property(device: u32, what: u32) -> Option<Vec<u16>> {
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the size is that of the buffer; the kind may be left out.
    let result = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            device,
            what,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    if result != CR_SUCCESS {
        return None;
    }
    let text = text.get(..size as usize / 2)?;
    Some(text.iter().copied().take_while(|c| *c != 0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_can_be_asked_what_happens_now() {
        assert!(taskbar().is_some(), "the taskbar is there");
        let start = std::time::Instant::now();
        println!("{:?} in {:?}", broken_devices(), start.elapsed());
        let start = std::time::Instant::now();
        println!("{:?} in {:?}", silent(), start.elapsed());
        let marks = marks();
        assert_eq!(marks.len(), 3);
        assert!(
            !marks[0].1.is_empty() && !marks[2].1.is_empty(),
            "{marks:?}"
        );
        println!("{:?}", marks[0]);
        let before = awake();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!((0.09..5.0).contains(&(awake() - before)));
        assert!(
            forget_addresses(),
            "Windows takes it without an administrator"
        );
    }

    #[test]
    fn only_the_same_program_is_ended() {
        let child = std::process::Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn();
        let mut child = child.expect("starts");
        let mut one = Silent {
            app: "ping".into(),
            pid: child.id(),
            started: 1,
        };
        assert!(
            end_by_force(&one).is_err(),
            "another program with this number"
        );
        assert!(child.try_wait().expect("asked").is_none());
        one.started = process::started_at(one.pid).expect("runs");
        end_by_force(&one).expect("ended");
        assert!(!child.wait().expect("over").success());
    }
}
