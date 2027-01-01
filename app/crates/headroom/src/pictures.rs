//! Real pictures of apps in the lists. A page that shows an app asks for its picture. The first time a thread fetches it,
//! and until then the page shows a letter.

use crate::{
    app::Controller,
    ui::{Main, Names},
};
use headroom_core::{diagnose::plain, plain_name};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer};
use std::{cell::RefCell, collections::HashMap, time::Duration};

/// Everything a page asks for at once goes to one thread.
const TOGETHER: Duration = Duration::from_millis(30);
/// More than one laptop has. Keeps the memory small if something asks for nonsense.
const MOST: usize = 600;

type Asked = (String, u32);
type Found = (String, u32, Option<headroom_win::Picture>);

#[derive(Default)]
struct Album {
    /// `None` for an app without a picture.
    known: HashMap<Asked, Option<Image>>,
    asked: Vec<Asked>,
    waiting: bool,
}

thread_local! {
    static ALBUM: RefCell<Album> = RefCell::default();
}

impl Controller {
    pub fn connect_pictures(&self, window: &Main) {
        let names = window.global::<Names>();
        names.on_letter(|app| {
            let first = plain(&app).chars().find(|c| c.is_alphanumeric());
            first.map_or("?".into(), |c| c.to_uppercase().collect::<String>().into())
        });
        let weak = window.as_weak();
        names.on_picture(move |app, side, _| {
            let Some(window) = weak.upgrade() else {
                return Image::default();
            };
            let side = (side * window.window().scale_factor())
                .round()
                .clamp(8.0, 256.0) as u32;
            let asked = (plain_name(&app), side);
            ALBUM.with_borrow_mut(|album| {
                if let Some(known) = album.known.get(&asked) {
                    return known.clone().unwrap_or_default();
                }
                if !app.is_empty() && !album.asked.contains(&asked) && album.known.len() < MOST {
                    album.asked.push(asked);
                    if !album.waiting {
                        album.waiting = true;
                        let weak = weak.clone();
                        Timer::single_shot(TOGETHER, move || fetch(weak));
                    }
                }
                Image::default()
            })
        });
    }
}

/// An app that had no picture may be running by now, so another page asks again.
pub fn page_changed() {
    ALBUM.with_borrow_mut(|album| album.known.retain(|_, picture| picture.is_some()));
}

fn fetch(window: slint::Weak<Main>) {
    let asked = ALBUM.with_borrow_mut(|album| {
        album.waiting = false;
        std::mem::take(&mut album.asked)
    });
    // Tests have no event loop that a thread could answer to.
    if cfg!(test) {
        if let Some(window) = window.upgrade() {
            show(&window, found(asked));
        }
        return;
    }
    std::thread::spawn(move || {
        let found = found(asked);
        let _ = window.upgrade_in_event_loop(move |window| show(&window, found));
    });
}

fn show(window: &Main, found: Vec<Found>) {
    ALBUM.with_borrow_mut(|album| {
        for (app, side, picture) in found {
            let image = picture.map(|p| {
                let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice;
                Image::from_rgba8_premultiplied(pixels(&p.pixels, p.side, p.side))
            });
            album.known.insert((app, side), image);
        }
    });
    let names = window.global::<Names>();
    names.set_seen(names.get_seen().wrapping_add(1));
}

#[cfg(not(test))]
fn found(asked: Vec<Asked>) -> Vec<Found> {
    headroom_win::pictures(asked)
}

/// Made up pictures for made up apps. One in five has none, as in real life.
#[cfg(test)]
fn found(asked: Vec<Asked>) -> Vec<Found> {
    const COLOURS: [[u8; 3]; 6] = [
        [0x1F, 0x7A, 0xE0],
        [0xE0, 0x5A, 0x2B],
        [0x12, 0x9A, 0x7F],
        [0x7A, 0x55, 0xD6],
        [0xD8, 0x9A, 0x12],
        [0xCF, 0x3F, 0x78],
    ];
    { asked.into_iter() }
        .map(|(app, side)| {
            let sum = app.bytes().map(usize::from).sum::<usize>();
            let top = 0.35 + (sum % 4) as f32 * 0.1;
            let picture = (sum % 5 != 0).then(|| {
                let drawn = crate::mark::drawn(side, top, COLOURS[sum % 6]);
                let pixels = { drawn.as_chunks::<4>().0.iter() }
                    .flat_map(|&[r, g, b, alpha]| {
                        let by = |c: u8| (u16::from(c) * u16::from(alpha) / 255) as u8;
                        [by(r), by(g), by(b), alpha]
                    })
                    .collect();
                headroom_win::Picture { side, pixels }
            });
            (app, side, picture)
        })
        .collect()
}
