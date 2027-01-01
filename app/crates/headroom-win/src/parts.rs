//! What can be asked about sound, microphone, camera and printers. Never listens and never looks through the camera.

use crate::{
    listen::listened,
    live::devices_of,
    process,
    registry::{key_names, text},
    sound::{endpoint_name, heard, on_own_thread},
    system::wide,
};
use headroom_core::parts::{Allowed, Device, Paper, Printer, Printing, Sound, Talk};
use windows::Win32::{
    Media::Audio::{
        DEVICE_STATE_ACTIVE, DigitalAudioDisplayDevice, EDataFlow, Endpoints::IAudioEndpointVolume,
        IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        PKEY_AudioEndpoint_FormFactor, eCapture, eConsole, eRender,
    },
    System::Com::{
        CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
        StructuredStorage::PropVariantToUInt32,
    },
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    Graphics::Printing::{
        ClosePrinter, EnumJobsW, EnumPrintersW, GetDefaultPrinterW, JOB_INFO_1W,
        JOB_STATUS_BLOCKED_DEVQ, JOB_STATUS_ERROR, OpenPrinterW, PRINTER_ATTRIBUTE_WORK_OFFLINE,
        PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_2W,
        PRINTER_STATUS_DOOR_OPEN, PRINTER_STATUS_ERROR, PRINTER_STATUS_NO_TONER,
        PRINTER_STATUS_NOT_AVAILABLE, PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PAPER_JAM,
        PRINTER_STATUS_PAPER_OUT, PRINTER_STATUS_PAPER_PROBLEM, PRINTER_STATUS_PAUSED,
        PRINTER_STATUS_USER_INTERVENTION,
    },
    System::{
        Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        SystemInformation::GetSystemTimeAsFileTime,
        Time::SystemTimeToFileTime,
    },
};

const CAMERAS: [&str; 2] = [
    "{ca3e7ab9-b4c3-4ae6-8251-579ef933890f}",
    "{6bdd1fc6-810f-11d0-bec7-08002be2092f}",
];
const CONSENT: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
/// What the buttons set when the volume was near zero.
const NORMAL: (f32, f32) = (0.3, 0.8);

fn volume_of(device: &IMMDevice) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: a plain call on an object that Windows gave us.
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

fn rate_of(device: &IMMDevice) -> windows::core::Result<u32> {
    // SAFETY: Windows gives memory with the format in it. It is read before it is given back once.
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let rate = (*format).nSamplesPerSec;
        CoTaskMemFree(Some(format.cast_const().cast()));
        Ok(rate)
    }
}

/// The one that is used now, and the names of the others.
fn device(flow: EDataFlow) -> Option<(Option<Device>, Vec<String>)> {
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let list = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            let mut names = Vec::new();
            for i in 0..list.GetCount()? {
                names.push(endpoint_name(&list.Item(i)?)?);
            }
            // Fails if there is none.
            let Ok(one) = all.GetDefaultAudioEndpoint(flow, eConsole) else {
                return Ok((None, names));
            };
            let name = endpoint_name(&one)?;
            names.retain(|n| *n != name);
            let volume = volume_of(&one).ok();
            let form = one
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_AudioEndpoint_FormFactor)
                .and_then(|value| PropVariantToUInt32(&value));
            let device = Device {
                name,
                volume: { volume.as_ref() }
                    .and_then(|v| v.GetMasterVolumeLevelScalar().ok())
                    .map(f64::from),
                muted: { volume.as_ref() }
                    .and_then(|v| v.GetMute().ok())
                    .is_some_and(|m| m.as_bool()),
                rate: rate_of(&one).ok(),
                screen: form.is_ok_and(|f| f as i32 == DigitalAudioDisplayDevice.0),
            };
            Ok((Some(device), names))
        }
    })
}

/// Turns the speaker or the microphone on, and up if it was near zero. Only after a click.
pub fn turn_on(microphone: bool) -> bool {
    on_own_thread(move || {
        // SAFETY: plain calls on objects that Windows gave us. Without a sender nobody is confused.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let (flow, normal) = if microphone {
                (eCapture, NORMAL.1)
            } else {
                (eRender, NORMAL.0)
            };
            let volume = volume_of(&all.GetDefaultAudioEndpoint(flow, eConsole)?)?;
            volume.SetMute(false, std::ptr::null())?;
            if volume.GetMasterVolumeLevelScalar()? < 0.05 {
                volume.SetMasterVolumeLevelScalar(normal, std::ptr::null())?;
            }
        }
        Ok(())
    })
    .is_some()
}

pub fn sound_facts(now: u64) -> Sound {
    let (device, others) = device(eRender).unzip();
    Sound {
        device,
        others: others.unwrap_or_default(),
        apps: heard().map(|all| all.into_iter().map(|h| (h.app, h.level, h.muted)).collect()),
        talks: { crate::on_air(now) },
    }
}

fn allowed(part: &str) -> Option<Allowed> {
    let ask = |hive: HKEY, more: &str| text(hive, &format!(r"{CONSENT}\{part}{more}"), "Value");
    let no = |answer: &Option<String>| answer.as_deref() == Some("Deny");
    let here = ask(HKEY_LOCAL_MACHINE, "");
    let you = ask(HKEY_CURRENT_USER, "");
    if here.is_none() && you.is_none() {
        return None;
    }
    Some(if no(&here) {
        Allowed::NotHere
    } else if no(&you) {
        Allowed::NotYou
    } else if no(&ask(HKEY_CURRENT_USER, r"\NonPackaged")) {
        Allowed::NotPrograms
    } else {
        Allowed::Yes
    })
}

/// Apps from the Store that asked and were refused.
fn refused(part: &str) -> Vec<String> {
    let folder = format!(r"{CONSENT}\{part}");
    let mut all: Vec<String> = key_names(HKEY_CURRENT_USER, &folder)
        .into_iter()
        .filter(|key| key != "NonPackaged")
        .filter(|key| {
            text(HKEY_CURRENT_USER, &format!(r"{folder}\{key}"), "Value").as_deref() == Some("Deny")
        })
        .map(|key| headroom_core::startup::store_name(&key))
        .collect();
    all.sort();
    all.dedup();
    all
}

pub fn talk_facts(now: u64) -> Talk {
    let (microphone, other_microphones) = device(eCapture).unzip();
    let air = crate::on_air(now);
    let using = |camera: bool| -> Vec<String> {
        let mut all: Vec<String> = listened()
            .into_iter()
            .filter(|l| l.until.is_none() && l.camera == camera && air.contains(&l.app))
            .map(|l| l.app)
            .collect();
        all.sort();
        all.dedup();
        all
    };
    let cameras: Option<Vec<Vec<(String, u32)>>> =
        CAMERAS.iter().map(|class| devices_of(class)).collect();
    Talk {
        microphone,
        other_microphones: other_microphones.unwrap_or_default(),
        cameras: cameras.map(|all| all.concat()),
        hear: allowed("microphone"),
        see: allowed("webcam"),
        refused: (refused("microphone"), refused("webcam")),
        using: (using(false), using(true)),
    }
}

/// A list that Windows writes into memory of ours. `ask` gets the memory, its size, and where to put the size that is
/// needed and the count.
fn list(ask: impl Fn(*mut u8, u32, &mut u32, &mut u32) -> i32) -> Option<(Vec<u64>, usize)> {
    let (mut needed, mut count) = (0, 0);
    if ask(std::ptr::null_mut(), 0, &mut needed, &mut count) != 0 {
        // There was nothing to write.
        return Some((Vec::new(), 0));
    }
    if needed == 0 || needed > 1 << 22 {
        return None;
    }
    // In eights, because the list holds addresses.
    let mut memory = vec![0u64; (needed as usize).div_ceil(8)];
    let size = needed;
    (ask(memory.as_mut_ptr().cast(), size, &mut needed, &mut count) != 0)
        .then_some((memory, count as usize))
}

/// # Safety
/// `text` is null or a null terminated text that is still there.
unsafe fn read(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: see above. Stops at the zero.
    let letters = unsafe {
        let len = (0..1024).take_while(|i| *text.add(*i) != 0).count();
        std::slice::from_raw_parts(text, len)
    };
    String::from_utf16_lossy(letters)
}

fn minutes_since(then: &SYSTEMTIME) -> u64 {
    let (mut a, mut b) = (FILETIME::default(), FILETIME::default());
    // SAFETY: only writes the two values.
    if unsafe { SystemTimeToFileTime(then, &mut a) } == 0 {
        return 0;
    }
    // SAFETY: as above.
    unsafe { GetSystemTimeAsFileTime(&mut b) };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ticks(b).saturating_sub(ticks(a)) / 600_000_000
}

/// Documents that wait, minutes since the first one came, and whether it has a fault.
fn waiting(name: &str) -> (u32, u64, bool) {
    let text = wide(name);
    let mut handle = PRINTER_HANDLE::default();
    // SAFETY: a null terminated text and a place for the handle.
    if unsafe { OpenPrinterW(text.as_ptr(), &mut handle, std::ptr::null()) } == 0 {
        return (0, 0, false);
    }
    let found = list(|memory, size, needed, count| {
        // SAFETY: an open handle; the size is that of the memory.
        unsafe { EnumJobsW(handle, 0, 100, 1, memory, size, needed, count) }
    });
    // SAFETY: closed once, not used afterwards.
    unsafe { ClosePrinter(handle) };
    let Some((memory, count)) = found.filter(|f| f.1 > 0) else {
        return (0, 0, false);
    };
    // SAFETY: Windows wrote at least one entry at the start of this memory, which is aligned to eight.
    let first = unsafe { &*memory.as_ptr().cast::<JOB_INFO_1W>() };
    let fault = first.Status & (JOB_STATUS_ERROR | JOB_STATUS_BLOCKED_DEVQ) != 0;
    (count as u32, minutes_since(&first.Submitted), fault)
}

fn state(status: u32, attributes: u32) -> Paper {
    let has = |bits| status & bits != 0;
    if has(PRINTER_STATUS_OFFLINE | PRINTER_STATUS_NOT_AVAILABLE)
        || attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0
    {
        Paper::Offline
    } else if has(PRINTER_STATUS_PAUSED) {
        Paper::Paused
    } else if has(PRINTER_STATUS_PAPER_JAM) {
        Paper::Jam
    } else if has(PRINTER_STATUS_DOOR_OPEN) {
        Paper::Door
    } else if has(PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_PAPER_PROBLEM) {
        Paper::NoPaper
    } else if has(PRINTER_STATUS_NO_TONER) {
        Paper::NoInk
    } else if has(PRINTER_STATUS_USER_INTERVENTION) {
        Paper::Needs
    } else if has(PRINTER_STATUS_ERROR) {
        Paper::Fault
    } else {
        Paper::Ready
    }
}

/// Where the printed thing goes if it is no printer: into a file, a note or a fax.
fn is_file(port: &str) -> bool {
    let port = port.to_uppercase();
    ["PORTPROMPT:", "FILE:", "NUL:", "SHRFAX:", "XPSPORT:"].contains(&port.as_str())
        || port.starts_with("MICROSOFT.OFFICE.ONENOTE")
        || port.ends_with(".PDF")
}

pub fn printing_facts() -> Printing {
    let queue = crate::processes()
        .ok()
        .map(|all| all.iter().any(|p| process::app_name(&p.name) == "spoolsv"));
    if queue == Some(false) {
        return Printing {
            queue,
            printers: None,
        };
    }
    let mut text = [0u16; 512];
    let mut size = text.len() as u32;
    // SAFETY: text and size describe the same buffer.
    let known = unsafe { GetDefaultPrinterW(text.as_mut_ptr(), &mut size) } != 0;
    let end = text.iter().position(|c| *c == 0).unwrap_or(0);
    let main = known.then(|| String::from_utf16_lossy(text.get(..end).unwrap_or_default()));
    let found = list(|memory, size, needed, count| {
        let kinds = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        // SAFETY: no name is given; the size is that of the memory.
        unsafe { EnumPrintersW(kinds, std::ptr::null(), 2, memory, size, needed, count) }
    });
    let printers = found.map(|(memory, count)| {
        if count == 0 {
            return Vec::new();
        }
        // SAFETY: Windows wrote so many entries at the start of this memory, which is aligned to eight.
        let all =
            unsafe { std::slice::from_raw_parts(memory.as_ptr().cast::<PRINTER_INFO_2W>(), count) };
        all.iter()
            .map(|p| {
                // SAFETY: the texts lie in the same memory, which is still there.
                let (name, port) = unsafe { (read(p.pPrinterName), read(p.pPortName)) };
                Printer {
                    main: main.as_ref() == Some(&name),
                    file: is_file(&port),
                    state: state(p.Status, p.Attributes),
                    waiting: if p.cJobs > 0 {
                        waiting(&name)
                    } else {
                        (0, 0, false)
                    },
                    name,
                }
            })
            .collect()
    });
    Printing { queue, printers }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers_every_question() {
        let sound = sound_facts(0);
        if let Some(Some(device)) = &sound.device {
            assert!(!device.name.is_empty());
            assert!(device.volume.is_none_or(|v| (0.0..=1.0).contains(&v)));
            assert!(device.rate.is_none_or(|r| (4_000..=768_000).contains(&r)));
        }
        let talk = talk_facts(0);
        assert!(talk.cameras.is_some());
        assert!(talk.hear.is_some() && talk.see.is_some());
        let printing = printing_facts();
        assert!(printing.queue.is_some());
        if printing.queue == Some(true) {
            let all = printing.printers.expect("a list, if only an empty one");
            assert!(all.iter().filter(|p| p.main).count() <= 1);
            assert!(all.iter().all(|p| !p.name.is_empty()));
        }
    }

    #[test]
    fn states_and_ports_are_told_apart() {
        assert_eq!(state(0, 0), Paper::Ready);
        assert_eq!(
            state(PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_ERROR, 0),
            Paper::NoPaper
        );
        assert_eq!(state(0, PRINTER_ATTRIBUTE_WORK_OFFLINE), Paper::Offline);
        assert!(
            is_file("PORTPROMPT:") && is_file("nul:") && !is_file("WSD-1234") && !is_file("USB001")
        );
    }
}
