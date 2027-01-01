//! Which screens are connected, and whether each gets the best picture it can show. Changes nothing.

use crate::system::wide;
use headroom_core::plugs::Display;
use windows_sys::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, DISPLAYCONFIG_DEVICE_INFO_HEADER,
        DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
        DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
        DISPLAYCONFIG_TARGET_DEVICE_NAME, DISPLAYCONFIG_TARGET_PREFERRED_MODE,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ALL_PATHS, QueryDisplayConfig,
    },
    Foundation::LUID,
    Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW},
};

/// Set in a path that carries a picture now.
const ACTIVE: u32 = 1;

fn paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    // A screen may come or go between the two questions, so it is asked a few times.
    for _ in 0..3 {
        let (mut many, mut modes) = (0, 0);
        // SAFETY: writes two numbers.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut many, &mut modes) } != 0 {
            return None;
        }
        let mut list = vec![DISPLAYCONFIG_PATH_INFO::default(); many as usize];
        let mut other = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        // SAFETY: the two numbers are the lengths of the two lists; the last may be null for this question.
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ALL_PATHS,
                &mut many,
                list.as_mut_ptr(),
                &mut modes,
                other.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        if result == 0 {
            list.truncate(many as usize);
            return Some(list);
        }
    }
    None
}

/// Asks one question about a screen. `T` begins with the header, as every such question does.
fn ask<T>(kind: i32, adapter: LUID, id: u32, mut question: T) -> Option<T> {
    let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size_of::<T>() as u32,
        adapterId: adapter,
        id,
    };
    let place = (&raw mut question).cast::<DISPLAYCONFIG_DEVICE_INFO_HEADER>();
    // SAFETY: every type used here begins with the header, and the size in it is that of the whole.
    let result = unsafe {
        place.write(header);
        DisplayConfigGetDeviceInfo(place)
    };
    (result == 0).then_some(question)
}

fn text(letters: &[u16]) -> String {
    let end = letters.iter().position(|c| *c == 0);
    String::from_utf16_lossy(
        letters
            .get(..end.unwrap_or(letters.len()))
            .unwrap_or_default(),
    )
}

fn mode(screen: &[u16], number: u32) -> Option<DEVMODEW> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..DEVMODEW::default()
    };
    // SAFETY: a null terminated text and a value of ours with its size in it.
    (unsafe { EnumDisplaySettingsW(screen.as_ptr(), number, &mut mode) } != 0).then_some(mode)
}

/// Dots, and pictures a second: now and the most at this size.
fn now(screen: &str) -> Option<((u32, u32), (u32, u32))> {
    let screen = wide(screen);
    let now = mode(&screen, ENUM_CURRENT_SETTINGS)?;
    let size = (now.dmPelsWidth, now.dmPelsHeight);
    let most = (0..2000)
        .map_while(|i| mode(&screen, i))
        .filter(|m| (m.dmPelsWidth, m.dmPelsHeight) == size)
        .map(|m| m.dmDisplayFrequency)
        .max();
    let speed = now.dmDisplayFrequency;
    Some((size, (speed, most.unwrap_or(speed).max(speed))))
}

pub fn displays() -> Option<Vec<Display>> {
    let mut all = paths()?;
    all.retain(|p| p.targetInfo.targetAvailable != 0);
    // The same screen has a path from each part that could feed it. The one in use comes first.
    all.sort_by_key(|p| p.flags & ACTIVE == 0);
    let mut seen = Vec::new();
    let mut list = Vec::new();
    for path in all {
        let (to, from) = (path.targetInfo, path.sourceInfo);
        let key = (to.adapterId.HighPart, to.adapterId.LowPart, to.id);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let name = ask(
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            to.adapterId,
            to.id,
            DISPLAYCONFIG_TARGET_DEVICE_NAME::default(),
        );
        let best = ask(
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE,
            to.adapterId,
            to.id,
            DISPLAYCONFIG_TARGET_PREFERRED_MODE::default(),
        );
        let on = path.flags & ACTIVE != 0;
        let picture = on
            .then(|| {
                ask(
                    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    from.adapterId,
                    from.id,
                    DISPLAYCONFIG_SOURCE_DEVICE_NAME::default(),
                )
            })
            .flatten()
            .and_then(|s| now(&text(&s.viewGdiDeviceName)));
        list.push(Display {
            name: { name.map(|n| text(&n.monitorFriendlyDeviceName)) }
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| "The other screen".into()),
            built_in: [
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
            ]
            .contains(&to.outputTechnology),
            on,
            size: picture.map(|p| p.0),
            best: best.map(|b| (b.width, b.height)).filter(|b| b.0 > 0),
            speed: picture.map(|p| p.1),
        });
    }
    Some(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_tells_its_screens() {
        let start = std::time::Instant::now();
        let all = displays().expect("Windows answers");
        println!("screens {all:?} in {:?}", start.elapsed());
        // Nothing is on while the lid is closed or nobody is signed in.
        for one in all.iter().filter(|d| d.on) {
            assert!(one.size.is_some_and(|s| s.0 > 300 && s.1 > 300));
            assert!(one.speed.is_some_and(|s| s.0 <= s.1));
        }
    }
}
