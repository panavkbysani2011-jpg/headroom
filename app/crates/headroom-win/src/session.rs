//! When this person signed in, and whether they are the one at the laptop. Unlocking the screen does not count as signing
//! in.

use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CONNECTSTATE_CLASS, WTS_CURRENT_SESSION, WTSActive, WTSConnectState, WTSFreeMemory,
    WTSINFOW, WTSQuerySessionInformationW, WTSSessionInfo,
};

/// Seconds since signing in.
pub fn since_sign_in() -> Option<f64> {
    let (mut place, mut size) = (std::ptr::null_mut(), 0);
    // SAFETY: no server means this laptop; both places are ours.
    let good = unsafe {
        WTSQuerySessionInformationW(
            std::ptr::null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfo,
            &mut place,
            &mut size,
        )
    };
    if good == 0 || place.is_null() {
        return None;
    }
    // SAFETY: Windows gave memory with this structure in it if it is large enough. It is given back once.
    let times = unsafe {
        let told = (size as usize >= size_of::<WTSINFOW>())
            .then(|| place.cast::<WTSINFOW>().read_unaligned())
            .map(|i| (i.LogonTime, i.CurrentTime));
        WTSFreeMemory(place.cast());
        told
    };
    let (then, now) = times?;
    // In tenths of a millionth of a second. Zero means that Windows does not know it.
    (then > 0 && now >= then).then(|| (now - then) as f64 / 1e7)
}

/// False after somebody switched to another user without signing out. Then this person's apps wait in the background, and
/// Headroom must not decide anything for the other one. If Windows does not say, it is this one.
pub fn at_the_laptop() -> bool {
    let (mut place, mut size) = (std::ptr::null_mut(), 0);
    // SAFETY: no server means this laptop; both places are ours.
    let good = unsafe {
        WTSQuerySessionInformationW(
            std::ptr::null_mut(),
            WTS_CURRENT_SESSION,
            WTSConnectState,
            &mut place,
            &mut size,
        )
    };
    if good == 0 || place.is_null() {
        return true;
    }
    // SAFETY: Windows gave memory with this number in it if it is large enough. It is given back once.
    unsafe {
        let state = (size as usize >= size_of::<WTS_CONNECTSTATE_CLASS>())
            .then(|| place.cast::<WTS_CONNECTSTATE_CLASS>().read_unaligned());
        WTSFreeMemory(place.cast());
        state.is_none_or(|state| state == WTSActive)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_laptop_knows_when_somebody_signed_in() {
        let since = super::since_sign_in();
        println!("signed in {since:?} seconds ago");
        assert!(since.is_none_or(|s| s < 60.0 * 86_400.0 * 6.0));
    }

    #[test]
    fn whoever_runs_the_tests_can_ask() {
        // Which answer is right depends on who sits there. It must only never fail.
        println!("at the laptop: {}", super::at_the_laptop());
    }
}
