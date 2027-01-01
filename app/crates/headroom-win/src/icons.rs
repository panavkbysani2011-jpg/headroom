//! The picture of an app, as Windows itself shows it.

use crate::{again, process, registry, sound, startup};
use headroom_core::{aware::Seen, diagnose::plain, plain_name};
use std::{collections::BTreeSet, ptr::null_mut};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            HBITMAP, ReleaseDC,
        },
        System::Com::CoTaskMemFree,
        UI::Shell::{
            BHID_EnumItems, IEnumShellItems, IShellItem, IShellItemImageFactory,
            SHCreateItemFromParsingName, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY,
        },
    },
    core::HSTRING,
};
use windows_sys::Win32::{
    System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    UI::Shell::ExtractIconExW,
};

/// A square picture: red, green, blue and alpha of each point. The colours are already multiplied by alpha.
pub struct Picture {
    pub side: u32,
    pub pixels: Vec<u8>,
}

/// Where Windows can find the picture of an app that is running or was installed the usual way.
fn place(app: &str, running: &[Seen]) -> Option<String> {
    let own: BTreeSet<u32> = { running.iter() }
        // Some lists only know the name that people read.
        .filter(|p| plain_name(&p.app) == app || plain(&p.app).to_lowercase() == app)
        .map(|p| p.pid)
        .collect();
    // A program that a Store app started carries the same address, such as Edge WebView inside of WhatsApp. Only what lies
    // in the folder of the Store is that app itself.
    let packed = |pid: &&u32| {
        process::file_of_pid(**pid).is_some_and(|f| f.to_lowercase().contains(r"\windowsapps\"))
    };
    let store = { own.iter().filter(packed) }.find_map(|pid| again::store_address(*pid));
    if let Some(address) = store {
        return Some(format!("shell:AppsFolder\\{address}"));
    }
    let file = { own.iter() }
        .find_map(|pid| process::file_of_pid(*pid))
        .or_else(|| registered(app));
    let Some(file) = file else {
        return from_store(&startup::store_package(app)?).ok().flatten();
    };
    let text: Vec<u16> = file.encode_utf16().chain([0]).collect();
    // SAFETY: asks only how many pictures the file has; the text ends with a zero.
    let many = unsafe { ExtractIconExW(text.as_ptr(), -1, null_mut(), null_mut(), 0) };
    // Windows would answer with the picture of an unknown program.
    (many > 0).then_some(file)
}

/// Where Windows shows the app of this package: `shell:AppsFolder\package!app`.
fn from_store(package: &str) -> windows::core::Result<Option<String>> {
    let start = format!("{}!", package.to_lowercase());
    // SAFETY: plain calls on objects that Windows gave us; each text is copied and then given back once.
    unsafe {
        let all: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from("shell:AppsFolder"), None)?;
        let list: IEnumShellItems = all.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            // An error is the end, too.
            let _ = list.Next(&mut one, None);
            let [Some(item)] = one else {
                return Ok(None);
            };
            let text = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?;
            let address = text.to_string();
            CoTaskMemFree(Some(text.0.cast()));
            if let Ok(address) = address
                && address.to_lowercase().starts_with(&start)
            {
                return Ok(Some(format!("shell:AppsFolder\\{address}")));
            }
        }
    }
}

/// Many installers tell Windows where their program lies.
fn registered(app: &str) -> Option<String> {
    let path = format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{app}.exe");
    { [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter() }
        .filter_map(|hive| registry::text(hive, &path, ""))
        .map(|text| text.trim_matches('"').to_string())
        .find(|file| std::path::Path::new(file).is_file())
}

/// Asks for the pictures of these apps, one after the other. `None` for an app without one.
pub fn pictures(apps: Vec<(String, u32)>) -> Vec<(String, u32, Option<Picture>)> {
    let wanted = apps.clone();
    let found = sound::on_own_thread(move || {
        let running = process::everything().unwrap_or_default();
        Ok({ apps.iter() }
            .map(|(app, side)| place(app, &running).and_then(|p| draw(&p, *side).ok()))
            .collect::<Vec<_>>())
    });
    let mut found = found.unwrap_or_default().into_iter();
    { wanted.into_iter() }
        .map(|(app, side)| (app, side, found.next().flatten()))
        .collect()
}

fn draw(place: &str, side: u32) -> windows::core::Result<Picture> {
    let size = SIZE {
        cx: side as i32,
        cy: side as i32,
    };
    // SAFETY: plain calls on an object that Windows gave us; the bitmap is ours and is deleted below.
    let bitmap = unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(place), None)?;
        item.GetImage(size, SIIGBF_ICONONLY)?
    };
    let pixels = read(bitmap, side);
    // SAFETY: nobody else uses the bitmap.
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    let mut pixels = pixels.ok_or_else(windows::core::Error::from_thread)?;
    mixed(&mut pixels);
    Ok(Picture { side, pixels })
}

/// Windows' order of colours turned into ours, with every colour already dimmed by how see-through the point is.
fn mixed(pixels: &mut [u8]) {
    let points = || pixels.as_chunks::<4>().0.iter();
    // Old pictures have no alpha at all. Without this they would be invisible.
    let solid = points().all(|p| p[3] == 0);
    // Windows gives some pictures dimmed and some not. A colour above its alpha can only be one that is not.
    let bright = points().any(|p| p[..3].iter().any(|c| *c > p[3]));
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if solid {
            p[3] = 255;
        } else if bright {
            let alpha = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = (u16::from(*c) * alpha / 255) as u8;
            }
        }
    }
}

fn read(bitmap: HBITMAP, side: u32) -> Option<Vec<u8>> {
    let mut about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            // From the top down.
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (side * side * 4) as usize];
    // SAFETY: the buffer holds side by side points of four bytes, as the header says; the screen is given back.
    let lines = unsafe {
        let screen = GetDC(None);
        let lines = GetDIBits(
            screen,
            bitmap,
            0,
            side,
            Some(pixels.as_mut_ptr().cast()),
            &mut about,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        lines
    };
    (lines == side as i32).then_some(pixels)
}

#[cfg(test)]
mod tests {
    #[test]
    fn soft_edges_stay_soft() {
        let mut undimmed = [200, 100, 50, 128, 10, 20, 30, 255];
        super::mixed(&mut undimmed);
        assert_eq!(undimmed, [25, 50, 100, 128, 30, 20, 10, 255]);
        let mut dimmed = [100, 50, 25, 128];
        super::mixed(&mut dimmed);
        assert_eq!(dimmed, [25, 50, 100, 128]);
        let mut old = [1, 2, 3, 0];
        super::mixed(&mut old);
        assert_eq!(old, [3, 2, 1, 255]);
    }

    #[test]
    fn explorer_has_a_picture_and_nonsense_has_none() {
        let asked = vec![
            ("explorer".to_string(), 24),
            ("no such app here".to_string(), 24),
        ];
        let got = super::pictures(asked);
        let first = got[0].2.as_ref().expect("explorer always runs");
        assert_eq!((first.side, first.pixels.len()), (24, 24 * 24 * 4));
        assert!(first.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 200));
        assert!(got[1].2.is_none());
    }

    #[test]
    fn apps_from_the_store_that_do_not_run_have_one_too() {
        let store = { crate::startup_items().into_iter() }
            .filter(|i| i.place == headroom_core::startup::Place::Store);
        let names: Vec<_> = store.map(|i| (i.name.to_lowercase(), 24)).collect();
        let all = names.len();
        let found = { super::pictures(names).into_iter() }
            .filter(|p| p.2.is_some())
            .count();
        println!("{found} of {all}");
        assert!(found * 2 >= all, "{found} of {all}");
    }
}
