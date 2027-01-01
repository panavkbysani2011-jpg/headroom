//! Finds what somebody means among everything there is: the pages of Windows' own Settings, the switches, commands and
//! first steps in Headroom, and the details it can show. Not by the same letters but by the meaning of the sentence
//! (`headroom-net`), so "my clock is wrong" finds "Set the clock" and "make the text bigger" finds "Larger text".

use crate::{commands::COMMANDS, explore, options, store::may_run, topics::TOPICS};
use headroom_net as net;
use std::sync::OnceLock;

/// Below this it is only a chance likeness: questions that have nothing to do with a laptop reach 0.33.
const NEAR: f32 = 0.42;
/// Things that are so close to the best one are shown beside it.
const BESIDE: f32 = 0.14;
/// What only tells something stands behind what can be changed, if both fit equally well.
const ONLY_TELLS: f32 = 0.06;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A page of Windows' own Settings. The key is its address.
    Page,
    /// A switch in Headroom's list of Windows settings.
    Switch,
    /// A ready command.
    Command,
    /// First steps for a problem.
    Steps,
    /// Something Headroom reads from Windows and explains.
    Detail,
}

impl Kind {
    /// Where it leads, in two or three words.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Page => "Windows Settings",
            Kind::Switch => "Switch",
            Kind::Command => "Command",
            Kind::Steps => "First steps",
            Kind::Detail => "System details",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    pub kind: Kind,
    /// What opens it: an address, or the title in the list it comes from.
    pub key: &'static str,
    pub title: &'static str,
    /// Words that belong to it. Part of what is compared.
    pub detail: &'static str,
    /// What a person reads about it.
    pub shows: &'static str,
}

/// Every thing that can be found, always in the same order.
pub fn things() -> &'static [Thing] {
    static ALL: OnceLock<Vec<Thing>> = OnceLock::new();
    ALL.get_or_init(|| {
        let pages = include_str!("pages.txt").lines().filter_map(|line| {
            let mut parts = line.split('|');
            let (key, title, detail) = (parts.next()?, parts.next()?, parts.next()?);
            (!key.starts_with('#')).then_some(Thing {
                kind: Kind::Page,
                key,
                title,
                detail,
                shows: detail,
            })
        });
        let switches = options::all().into_iter().map(|c| Thing {
            kind: Kind::Switch,
            key: c.title,
            title: c.title,
            detail: c.detail,
            shows: c.detail,
        });
        let commands = COMMANDS.iter().filter(|c| may_run(c)).map(|c| Thing {
            kind: Kind::Command,
            key: c.name,
            title: c.name,
            detail: c.when,
            shows: c.what,
        });
        let steps = TOPICS.iter().map(|t| Thing {
            kind: Kind::Steps,
            key: t.title,
            title: t.title,
            detail: t.words,
            shows: t.steps,
        });
        let details = explore::items().iter().map(|i| Thing {
            kind: Kind::Detail,
            key: i.id,
            title: i.title,
            detail: i.detail,
            shows: i.detail,
        });
        pages
            .chain(switches)
            .chain(commands)
            .chain(steps)
            .chain(details)
            .collect()
    })
}

/// Where each thing stands: once by its title, once with what is said about it. Worked out beforehand, because all of
/// them together take ten seconds. A test compares the file with the texts.
fn table() -> &'static [u8] {
    include_bytes!("find.bin")
}

const SMALL: f32 = 400.0;
const ROW: usize = 4 + 2 * net::SIZE;

fn number_of(thing: &Thing) -> u32 {
    let text = format!("{}|{}", thing.title, thing.detail);
    text.bytes().fold(0x811C_9DC5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

fn far(row: &[u8], place: &net::Place) -> f32 {
    let sum: f32 = { row.iter().zip(place) }
        .map(|(a, b)| f32::from(a.cast_signed()) * b)
        .sum();
    sum / SMALL
}

/// What fits a sentence, the best first, at most `most`. Each with how near it is, 0 to 1.
pub fn find(
    place: &net::Place,
    only: impl Fn(&Thing) -> bool,
    most: usize,
) -> Vec<(&'static Thing, f32)> {
    let rows = table().as_chunks::<ROW>().0;
    let mut all: Vec<(&Thing, f32)> = { things().iter().zip(rows) }
        .filter(|(thing, row)| {
            only(thing)
                && row.first_chunk::<4>().map(|n| u32::from_le_bytes(*n)) == Some(number_of(thing))
        })
        .map(|(thing, row)| {
            let title = far(&row[4..4 + net::SIZE], place);
            let whole = far(&row[4 + net::SIZE..], place);
            let tells = if thing.kind == Kind::Detail {
                ONLY_TELLS
            } else {
                0.0
            };
            (thing, title.max(whole) - tells)
        })
        .filter(|(_, near)| *near >= NEAR)
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = all.first().map_or(0.0, |a| a.1);
    all.retain(|a| a.1 >= best - BESIDE);
    all.truncate(most);
    all
}

/// The words of a sentence for the network: small letters, no signs.
pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '\u{2019}'], "")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

pub fn place_of(text: &str) -> net::Place {
    let words = words(text);
    net::place(&words.iter().map(String::as_str).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After a change of any title: HEADROOM_WRITE=1 cargo test -p headroom-core the_table_fits
    #[test]
    fn the_table_fits_the_texts() {
        let rows = table().as_chunks::<ROW>().0;
        let fits = rows.len() == things().len() && { things().iter().zip(rows) }
            .all(|(thing, row)| row[..4] == number_of(thing).to_le_bytes());
        if !fits && std::env::var_os("HEADROOM_WRITE").is_some() {
            let mut file = Vec::new();
            for thing in things() {
                file.extend(number_of(thing).to_le_bytes());
                for text in [
                    thing.title.to_string(),
                    format!("{} {}", thing.title, thing.detail),
                ] {
                    file.extend(
                        place_of(&text)
                            .map(|v| (v * SMALL).round().clamp(-127.0, 127.0) as i8 as u8),
                    );
                }
            }
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/find.bin");
            std::fs::write(path, file).expect("written");
            return;
        }
        assert!(fits, "a text was changed, write the table again");
    }

    #[test]
    fn everyday_words_find_the_right_place() {
        let first = |text: &str| {
            find(&place_of(text), |_| true, 3)
                .first()
                .map(|(t, _)| t.title)
        };
        for (text, title) in [
            ("make the text bigger", "Larger text"),
            (
                "what is the easiest way to disable the touch pad",
                "Touchpad",
            ),
            ("how do i change my time zone", "Date and time"),
            ("turn on dark mode please", "Dark mode"),
            ("my clock is wrong", "Set the clock"),
            ("change my wallpaper", "Desktop picture"),
        ] {
            assert_eq!(first(text), Some(title), "{text}");
        }
        for text in ["who won the match", "write my essay", "whats the weather"] {
            assert_eq!(first(text), None, "{text}");
        }
    }

    #[test]
    fn every_page_has_an_address_a_name_and_words() {
        let pages: Vec<_> = things().iter().filter(|t| t.kind == Kind::Page).collect();
        assert!(pages.len() > 90);
        for page in &pages {
            let plain = |c: char| c.is_ascii_lowercase() || c == '-';
            assert!(
                page.key.chars().all(plain) && !page.title.is_empty() && page.detail.len() > 15,
                "{page:?}"
            );
            assert_eq!(
                pages.iter().filter(|p| p.key == page.key).count(),
                1,
                "{page:?}"
            );
        }
    }
}
