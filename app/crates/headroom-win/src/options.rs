//! Reads and writes the settings of Windows that people look for. Always the person's own part, never the whole laptop.

use crate::{registry, system::wide};
use headroom_core::options::{Call, Spot};
use std::io;
use windows_sys::Win32::{
    System::Registry::HKEY_CURRENT_USER,
    UI::{
        Accessibility::{FILTERKEYS, SKF_HOTKEYACTIVE, STICKYKEYS, TOGGLEKEYS},
        WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETCLIENTAREAANIMATION, SPI_GETFILTERKEYS,
            SPI_GETMOUSE, SPI_GETSTICKYKEYS, SPI_GETTOGGLEKEYS, SPI_SETCLIENTAREAANIMATION,
            SPI_SETFILTERKEYS, SPI_SETMOUSE, SPI_SETSTICKYKEYS, SPI_SETTOGGLEKEYS, SPIF_SENDCHANGE,
            SPIF_UPDATEINIFILE, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
        },
    },
};

// From winuser.h. windows-sys does not list these two.
const FKF_HOTKEYACTIVE: u32 = 4;
const TKF_TOGGLEKEYSON: u32 = 1;

/// Asks or tells Windows one of its settings. `value` must be what this question expects.
fn ask<T>(what: u32, size: u32, value: &mut T, set: bool) -> io::Result<()> {
    let flags = if set {
        SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
    } else {
        0
    };
    // SAFETY: each caller below gives the structure that belongs to this question, with its own size in it.
    let ok = unsafe { SystemParametersInfoW(what, size, std::ptr::from_mut(value).cast(), flags) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

const fn size<T>() -> u32 {
    size_of::<T>() as u32
}

fn sticky() -> io::Result<STICKYKEYS> {
    let mut keys = STICKYKEYS {
        cbSize: size::<STICKYKEYS>(),
        ..Default::default()
    };
    ask(SPI_GETSTICKYKEYS, keys.cbSize, &mut keys, false)?;
    Ok(keys)
}

fn filter() -> io::Result<FILTERKEYS> {
    let mut keys = FILTERKEYS {
        cbSize: size::<FILTERKEYS>(),
        ..Default::default()
    };
    ask(SPI_GETFILTERKEYS, keys.cbSize, &mut keys, false)?;
    Ok(keys)
}

fn toggle() -> io::Result<TOGGLEKEYS> {
    let mut keys = TOGGLEKEYS {
        cbSize: size::<TOGGLEKEYS>(),
        ..Default::default()
    };
    ask(SPI_GETTOGGLEKEYS, keys.cbSize, &mut keys, false)?;
    Ok(keys)
}

/// Two distances and the speed-up. The speed-up is 0 when it is off.
fn mouse() -> io::Result<[i32; 3]> {
    let mut three = [0; 3];
    ask(SPI_GETMOUSE, 0, &mut three, false)?;
    Ok(three)
}

fn read_call(call: Call) -> io::Result<bool> {
    Ok(match call {
        Call::Sticky => sticky()?.dwFlags & SKF_HOTKEYACTIVE != 0,
        Call::Filter => filter()?.dwFlags & FKF_HOTKEYACTIVE != 0,
        Call::Toggle => toggle()?.dwFlags & TKF_TOGGLEKEYSON != 0,
        Call::Mouse => mouse()?[2] != 0,
        Call::Animations => {
            let mut on = 0i32;
            ask(SPI_GETCLIENTAREAANIMATION, 0, &mut on, false)?;
            on != 0
        }
    })
}

fn with(flags: u32, one: u32, on: bool) -> u32 {
    if on { flags | one } else { flags & !one }
}

fn write_call(call: Call, on: bool) -> io::Result<()> {
    match call {
        Call::Sticky => {
            let mut keys = sticky()?;
            keys.dwFlags = with(keys.dwFlags, SKF_HOTKEYACTIVE, on);
            ask(SPI_SETSTICKYKEYS, keys.cbSize, &mut keys, true)
        }
        Call::Filter => {
            let mut keys = filter()?;
            keys.dwFlags = with(keys.dwFlags, FKF_HOTKEYACTIVE, on);
            ask(SPI_SETFILTERKEYS, keys.cbSize, &mut keys, true)
        }
        Call::Toggle => {
            let mut keys = toggle()?;
            keys.dwFlags = with(keys.dwFlags, TKF_TOGGLEKEYSON, on);
            ask(SPI_SETTOGGLEKEYS, keys.cbSize, &mut keys, true)
        }
        Call::Mouse => {
            // The distances that Windows ships with.
            let mut three = if on { [6, 10, 1] } else { [0, 0, 0] };
            ask(SPI_SETMOUSE, 0, &mut three, true)
        }
        Call::Animations => {
            // This one takes the yes or no in the place of the pointer.
            let value = std::ptr::without_provenance_mut(usize::from(on));
            // SAFETY: Windows reads the number itself and follows no pointer.
            let ok = unsafe {
                SystemParametersInfoW(
                    SPI_SETCLIENTAREAANIMATION,
                    0,
                    value,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }
}

/// What stands there now. None if there is no number.
pub fn option(spot: &Spot) -> Option<u32> {
    match spot {
        Spot::Call(call) => read_call(*call).ok().map(u32::from),
        Spot::Own(key, name) => registry::number(HKEY_CURRENT_USER, key, name),
    }
}

/// Writes it, or takes it away for None, and reads it again. An answer of yes means that it is really there.
pub fn set_option(spot: &Spot, value: Option<u32>) -> io::Result<()> {
    match (spot, value) {
        (Spot::Call(call), value) => write_call(*call, value != Some(0))?,
        (Spot::Own(key, name), Some(value)) => {
            registry::set_number(HKEY_CURRENT_USER, key, name, value)?;
        }
        (Spot::Own(key, name), None) => registry::delete_value(HKEY_CURRENT_USER, key, name)?,
    }
    if option(spot) == value {
        Ok(())
    } else {
        Err(io::Error::other("Windows did not keep it"))
    }
}

/// Tells every open program that settings have changed. On a thread of its own, because a slow program answers late.
pub fn options_changed() {
    std::thread::spawn(|| {
        for text in ["ImmersiveColorSet", "TraySettings"] {
            let text = wide(text);
            // SAFETY: a null terminated text that outlives the call; the answer may be left out.
            unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    0,
                    text.as_ptr() as isize,
                    SMTO_ABORTIFHUNG,
                    200,
                    std::ptr::null_mut(),
                )
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every setting is written, read again, and put back as it was, on this laptop.
    #[test]
    fn every_option_goes_forward_and_back() {
        for choice in headroom_core::options::all() {
            for write in &choice.writes {
                let before = option(&write.spot);
                if matches!(write.spot, Spot::Call(_)) {
                    // These act at once for the person who works here, so they are only written as they are.
                    assert!(before.is_some(), "{}", choice.id);
                    set_option(&write.spot, before).expect(choice.id);
                    continue;
                }
                for value in [write.on, write.off, before] {
                    set_option(&write.spot, value)
                        .unwrap_or_else(|e| panic!("{} {:?}: {e}", choice.id, write.spot));
                }
                assert_eq!(option(&write.spot), before, "{}", choice.id);
            }
        }
    }
}
