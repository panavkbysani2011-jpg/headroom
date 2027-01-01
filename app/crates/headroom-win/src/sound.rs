//! Which processes play or record sound right now. That covers music, films and calls.

use std::{collections::BTreeMap, time::Duration};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::Audio::{
        AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE,
        Endpoints::IAudioMeterInformation, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
        IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eAll, eCapture, eConsole,
        eRender,
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ, StructuredStorage::PropVariantToStringAlloc,
    },
};
use windows::core::Interface;

/// Looks at every speaker, headset and microphone.
pub fn sound() -> Option<Vec<u32>> {
    on_own_thread(ask)
}

/// How many microphones are ready. Does not listen.
pub fn microphones() -> Option<u32> {
    on_own_thread(|| {
        // SAFETY: plain calls on objects that Windows gave us and that live until the end of this closure.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?
                .GetCount()
        }
    })
}

/// On a thread of its own, so its set-up disturbs nobody.
pub(crate) fn on_own_thread<T: Send + 'static>(
    ask: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
) -> Option<T> {
    crate::system::keep_ready();
    std::thread::spawn(move || {
        // SAFETY: paired with CoUninitialize below, after every object from `ask` is gone.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ok()?;
        let answer = ask().ok();
        // SAFETY: see above.
        unsafe { CoUninitialize() };
        answer
    })
    .join()
    .ok()?
}

fn ask() -> windows::core::Result<Vec<u32>> {
    let mut pids = Vec::new();
    // SAFETY: plain calls on objects that Windows gave us and that live until the end of this function.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = all.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let manager: IAudioSessionManager2 = devices.Item(i)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                if session.GetState()? == AudioSessionStateActive {
                    pids.push(session.GetProcessId()?);
                }
            }
        }
    }
    Ok(pids)
}

/// The name of a speaker or microphone, as Windows shows it.
pub(crate) fn endpoint_name(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: plain calls on an object that Windows gave us. The text is copied and then given back once.
    unsafe {
        let value = device
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_Device_FriendlyName)?;
        let text = PropVariantToStringAlloc(&value)?;
        let name = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(name?)
    }
}

/// The name of the speaker or headset that plays now.
pub fn speaker() -> Option<String> {
    on_own_thread(|| {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            endpoint_name(&all.GetDefaultAudioEndpoint(eRender, eConsole)?)
        }
    })
}

/// One app and its sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub app: String,
    /// How loud it was in the last moment, 0 to 1. Zero means that it is open for sound and silent.
    pub level: f64,
    pub muted: bool,
}

type Own = (u32, ISimpleAudioVolume, IAudioMeterInformation, bool);

/// The sound of every app at every speaker.
fn own_sounds() -> windows::core::Result<Vec<Own>> {
    let mut found = Vec::new();
    // SAFETY: plain calls on objects that Windows gave us, each kept alive by its own count.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let manager: IAudioSessionManager2 = devices.Item(i)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                let state = session.GetState()?;
                // Number 0 is the sound of Windows itself.
                let pid = session.GetProcessId().unwrap_or(0);
                if state == AudioSessionStateExpired || pid == 0 {
                    continue;
                }
                let volume = session.cast()?;
                let meter = session.cast()?;
                found.push((pid, volume, meter, state == AudioSessionStateActive));
            }
        }
    }
    Ok(found)
}

/// Which apps can be heard now, the loudest first. Those that were muted are in the list too, or nobody could bring
/// their sound back. Takes a third of a second, because sound has pauses. Listens to the level only, never to the sound.
pub fn heard() -> Option<Vec<Heard>> {
    on_own_thread(|| {
        let own = own_sounds()?;
        let mut levels = vec![0f32; own.len()];
        for _ in 0..6 {
            for (level, (_, _, meter, _)) in levels.iter_mut().zip(&own) {
                // SAFETY: a plain call on an object that is alive.
                *level = level.max(unsafe { meter.GetPeakValue() }.unwrap_or(0.0));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut apps: BTreeMap<String, Heard> = BTreeMap::new();
        for (level, (pid, volume, _, active)) in levels.into_iter().zip(&own) {
            // SAFETY: as above.
            let muted = unsafe { volume.GetMute() }.is_ok_and(|m| m.as_bool());
            let Some(app) = crate::process::app_name_of(*pid).filter(|_| *active || muted) else {
                continue;
            };
            let one = apps.entry(app.clone()).or_insert(Heard {
                app,
                level: 0.0,
                muted: false,
            });
            one.level = one.level.max(f64::from(level));
            one.muted |= muted;
        }
        let mut list: Vec<Heard> = apps.into_values().collect();
        list.sort_by(|a, b| b.level.total_cmp(&a.level));
        Ok(list)
    })
}

/// Turns the sound of one app off or on, as the volume mixer of Windows does. Windows remembers it.
/// False if the app has no sound now.
pub fn mute(app: &str, off: bool) -> bool {
    let app = app.to_string();
    on_own_thread(move || {
        let mut done = false;
        for (pid, volume, _, _) in own_sounds()? {
            if crate::process::app_name_of(pid).as_ref() == Some(&app) {
                // SAFETY: a plain call on an object that is alive. Without a sender nobody is confused.
                done |= unsafe { volume.SetMute(off, std::ptr::null()) }.is_ok();
            }
        }
        Ok(done)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn who_can_be_heard_is_told_without_touching_it() {
        let before = super::heard().expect("windows answers");
        assert!(
            before
                .iter()
                .all(|h| (0.0..=1.0).contains(&h.level) && !h.app.is_empty())
        );
        assert!(!super::mute("no-such-app-anywhere", true));
        if let Some(name) = super::speaker() {
            assert!(!name.trim().is_empty());
        }
    }

    #[test]
    fn windows_answers() {
        // A build machine without any sound device still answers, with an empty list.
        assert!(super::sound().is_some());
    }
}
