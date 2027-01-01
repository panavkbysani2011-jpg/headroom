//! Windows' own power mode, the same switch as in Settings under Power and battery.

use std::io;
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree},
        System::Power::{
            CallNtPowerInformation, ES_DISPLAY_REQUIRED, GetSystemPowerStatus, PowerClearRequest,
            PowerCreateRequest, PowerGetActiveScheme, PowerRequestSystemRequired, PowerSetRequest,
            SYSTEM_POWER_STATUS, SystemExecutionState,
        },
        System::SystemServices::POWER_REQUEST_CONTEXT_VERSION,
        System::Threading::{
            POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
        },
    },
    core::GUID,
};

// Windows' own Settings page uses these. They are in the system library but in no header file.
#[link(name = "powrprof", kind = "raw-dylib")]
unsafe extern "system" {
    fn PowerGetActualOverlayScheme(scheme: *mut GUID) -> u32;
    fn PowerSetActiveOverlayScheme(scheme: *const GUID) -> u32;
}

/// While this lives, the laptop does not go to sleep by itself. The screen may still switch off, and closing the lid
/// works as always. Windows ends it with our process, and lists it with its reason under `powercfg /requests`.
pub struct Awake(HANDLE);

// SAFETY: the handle is only used to end the request, which may happen on any thread.
unsafe impl Send for Awake {}

impl Awake {
    pub fn new(reason: &str) -> Option<Self> {
        let mut reason: Vec<u16> = reason.encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: a complete structure whose text outlives the call. Windows copies it.
        let handle = unsafe { PowerCreateRequest(&context) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let awake = Awake(handle);
        // SAFETY: a handle of ours that is open.
        (unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) } != 0).then_some(awake)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once.
        unsafe {
            PowerClearRequest(self.0, PowerRequestSystemRequired);
            CloseHandle(self.0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PowerMode {
    Saving,
    Balanced,
    Fast,
}

impl PowerMode {
    pub const ALL: [PowerMode; 3] = [PowerMode::Saving, PowerMode::Balanced, PowerMode::Fast];

    fn guid(self) -> GUID {
        GUID::from_u128(match self {
            PowerMode::Saving => 0x961cc777_2547_4f9d_8174_7d86181b8a7a,
            PowerMode::Balanced => 0,
            PowerMode::Fast => 0xded574b5_45a0_4f42_8737_46345c09c238,
        })
    }
}

fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

/// True if another power plan than Balanced is in use, such as High performance. Windows then ignores the mode.
pub fn power_plan_decides() -> bool {
    const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
    let mut plan: *mut GUID = std::ptr::null_mut();
    // SAFETY: Windows gives a GUID that we copy and free. Nothing is read if it failed.
    unsafe {
        if PowerGetActiveScheme(std::ptr::null_mut(), &mut plan) != 0 || plan.is_null() {
            return false;
        }
        let other = !same(&*plan, &BALANCED);
        LocalFree(plan.cast());
        other
    }
}

/// The mode that was chosen. None if Windows does not say, or uses a mode that Headroom does not know.
pub fn power_mode() -> Option<PowerMode> {
    let mut now = GUID::from_u128(0);
    // SAFETY: writes one GUID.
    if unsafe { PowerGetActualOverlayScheme(&mut now) } != 0 {
        return None;
    }
    PowerMode::ALL.into_iter().find(|m| same(&m.guid(), &now))
}

/// Windows keeps one mode for the charger and one for the battery. This sets the one that counts now.
pub fn set_power_mode(mode: PowerMode) -> io::Result<()> {
    // SAFETY: reads one GUID.
    match unsafe { PowerSetActiveOverlayScheme(&mode.guid()) } {
        0 => Ok(()),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

/// Some program asked Windows to keep the screen on, as players of films do. So a person may be watching without
/// touching anything.
pub fn screen_kept_on() -> bool {
    let mut state = 0_u32;
    // SAFETY: takes nothing in, and writes one number whose size is passed.
    let result = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            std::ptr::null(),
            0,
            (&raw mut state).cast(),
            size_of::<u32>() as u32,
        )
    };
    result == 0 && state & ES_DISPLAY_REQUIRED != 0
}

/// None if Windows does not know.
pub fn plugged_in() -> Option<bool> {
    // SAFETY: an all-zero value is valid for this plain struct.
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: writes one struct.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    match status.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn staying_awake_can_be_asked_for_and_ended() {
        drop(super::Awake::new("Headroom test").expect("Windows takes it"));
    }

    #[test]
    fn windows_tells_the_power_mode() {
        println!(
            "{:?}, plugged in: {:?}",
            super::power_mode(),
            super::plugged_in()
        );
        assert!(super::plugged_in().is_some());
    }

    /// Changes the real setting for a moment, so it runs only when asked for.
    #[test]
    #[ignore = "changes the power mode of this laptop and puts it back"]
    fn each_mode_can_be_set_and_put_back() {
        let was = super::power_mode().expect("known");
        for mode in super::PowerMode::ALL {
            let set = super::set_power_mode(mode);
            let now = super::power_mode();
            super::set_power_mode(was).expect("put back");
            assert!(
                set.is_ok() && now == Some(mode),
                "{mode:?}: {set:?} {now:?}"
            );
        }
        assert_eq!(super::power_mode(), Some(was));
    }
}
