//! Opens one of a few fixed pages of Windows. No text from the screen can end up here.

use crate::system::wide;
use headroom_core::{
    diagnose::Place,
    find::{Kind, Thing, things},
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

fn address(place: Place) -> &'static str {
    match place {
        Place::Apps => "ms-settings:appsfeatures",
        Place::Backup => "ms-settings:backup",
        Place::Battery => "ms-settings:batterysaver",
        Place::Bluetooth => "ms-settings:bluetooth",
        Place::Camera => "ms-settings:privacy-webcam",
        Place::Display => "ms-settings:display",
        Place::Flight => "ms-settings:network-airplanemode",
        Place::Microphone => "ms-settings:privacy-microphone",
        Place::Network => "ms-settings:network-status",
        Place::Notifications => "ms-settings:notifications",
        Place::Power => "ms-settings:powersleep",
        Place::Printers => "ms-settings:printers",
        Place::Security => "windowsdefender:",
        // The page Windows itself opens when a network wants a sign-in.
        Place::SignIn => "http://www.msftconnecttest.com/redirect",
        Place::Sound => "ms-settings:sound",
        Place::Startup => "ms-settings:startupapps",
        Place::Storage => "ms-settings:storagesense",
        Place::Update => "ms-settings:windowsupdate",
    }
}

/// True if Windows took it.
pub fn open(place: Place) -> bool {
    open_text(address(place))
}

/// Opens one page of Windows' own Settings from the fixed list in `find`. Any other text is refused.
pub fn open_page(key: &str) -> bool {
    let known = |t: &&Thing| t.kind == Kind::Page && t.key == key;
    things().iter().any(|t| known(&t)) && open_text(&format!("ms-settings:{key}"))
}

/// Opens the terms or the privacy page of Headroom's own website. True if Windows took it.
pub fn open_own(privacy: bool) -> bool {
    open_text(if privacy {
        "https://headroom-windows.vercel.app/privacy"
    } else {
        "https://headroom-windows.vercel.app/terms"
    })
}

/// Opens the page with the newest Headroom.
pub fn open_download() -> bool {
    open_text("https://headroom-windows.vercel.app/download")
}

/// Opens the page of Google in the person's own browser. Only a proof made by `letters` gets through.
pub fn open_sign_in(proof: &str) -> bool {
    headroom_core::account::way_in(proof).is_some_and(|way| open_text(&way))
}

/// Opens a file that the caller has checked, as a double click would.
pub(crate) fn open_file(file: &std::path::Path) -> bool {
    file.to_str().is_some_and(open_text)
}

pub(crate) fn open_text(address: &str) -> bool {
    let (verb, address) = (wide("open"), wide(address));
    // SAFETY: both texts are null terminated; the other pointers may be null.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            address.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Windows' own rule: above 32 means it worked.
    answer as usize > 32
}
