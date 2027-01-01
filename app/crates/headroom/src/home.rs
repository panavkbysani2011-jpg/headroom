//! The part of Home that adapts: at most three things a reading made true. `headroom_core::suggest` decides.

use crate::{
    app::Controller,
    keeper::{self, Order},
    kit::{News, model},
    ui::{BandRow, CardRow, Main, Offers, OneApp, Options, Page as Which, Shape},
};
use headroom_core::{
    band,
    past::Minute,
    suggest::{Card, Goes, Reply, Seen, Taste, Topic, cards},
};
use slint::{ComponentHandle, SharedString};
use std::time::{Duration, Instant};

/// An app that was not opened for so long is worth a word.
const LONG: u64 = 90 * 86_400;
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// The picture of the day has parts of a quarter of an hour, so this is often enough.
const BAND_EVERY: Duration = Duration::from_secs(180);
/// Installed apps are read again after this.
const APPS_EVERY: Duration = Duration::from_secs(12 * 3600);
/// Looked at for this long and not pressed counts as passed by.
const READ: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct Page {
    /// `None` until the store told what was learned before.
    pub taste: Option<Taste>,
    cards: Vec<Card>,
    looked: Option<Instant>,
    apps_read: Option<Instant>,
    /// When the picture of the day was read last.
    band: Option<Instant>,
    /// Since when Home is seen without a break.
    since: Option<Instant>,
}

/// The last midnight on the clock on the wall, in seconds since 1970.
pub(crate) fn midnight() -> u64 {
    let now = keeper::now();
    let ahead = headroom_core::today::ahead(now, &headroom_win::local_time());
    let gone = (now as i64 + ahead).rem_euclid(86_400) as u64;
    now - gone
}

fn shape(topic: Topic) -> Shape {
    match topic {
        Topic::Speed => Shape::Memory,
        Topic::Startup => Shape::Play,
        Topic::Space | Topic::Drives => Shape::Storage,
        Topic::Battery => Shape::Battery,
        Topic::Heat => Shape::Laptop,
        Topic::Internet => Shape::Network,
        Topic::Crashes => Shape::Crashes,
        Topic::Files => Shape::Storage,
        Topic::Again => Shape::Apps,
        Topic::Helpers => Shape::Play,
    }
}

fn row(card: &Card) -> CardRow {
    CardRow {
        shape: shape(card.topic),
        title: card.title.as_str().into(),
        why: card.why.as_str().into(),
        button: card.button.into(),
        topic: card.topic.word().into(),
    }
}

impl Controller {
    pub fn connect_home(&self, window: &Main) {
        let offers = window.global::<Offers>();
        let this = self.clone();
        let on = move |reply| {
            let this = this.clone();
            move |index: i32| {
                if let Some(window) = this.window().upgrade() {
                    this.answer_card(&window, index as usize, reply);
                }
            }
        };
        offers.on_press(on(Reply::Pressed));
        offers.on_not_now(on(Reply::NotNow));
        offers.on_less(on(Reply::Less));
        let this = self.clone();
        offers.on_open_band(move |step| {
            if let Some(window) = this.window().upgrade() {
                this.go_past(&window, midnight() + step.max(0) as u64 * 900);
            }
        });
    }

    fn answer_card(&self, window: &Main, index: usize, reply: Reply) {
        let card = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.home;
            let (Some(card), Some(taste)) = (page.cards.get(index).cloned(), &mut page.taste)
            else {
                return;
            };
            taste.reply(keeper::now(), &card, reply);
            page.looked = None;
            card
        };
        self.keep_taste();
        match reply {
            Reply::Pressed => self.follow(window, &card.goes),
            Reply::NotNow => self.toast(window, "Gone for two weeks.", ""),
            Reply::Less => {
                let text = format!("Nothing about {} here for two weeks.", card.topic.word());
                self.toast(window, &text, "");
            }
            Reply::Passed => return,
        }
        self.show_offers(window);
    }

    pub fn follow(&self, window: &Main, goes: &Goes) {
        window.set_page(match goes {
            Goes::Space => Which::Space,
            Goes::Since => return self.go(window, headroom_core::begin::Way::Since),
            Goes::Startup => Which::Startup,
            Goes::Programs => Which::Programs,
            Goes::Crashes => Which::Crashes,
            Goes::Watchdog => Which::Watchdog,
            Goes::Battery => Which::Battery,
            Goes::Laptop => Which::Laptop,
            Goes::Memory => Which::Memory,
            Goes::Network => Which::Network,
            Goes::App(name) => return window.global::<OneApp>().invoke_look(name.as_str().into()),
            Goes::File(path) => {
                window.set_page(Which::Fix);
                return self.look_at_file(window, path);
            }
            Goes::Again => {
                let things = std::mem::take(&mut self.state().borrow_mut().watchdog.memory.back);
                self.order(Order::Back);
                self.toast(window, "Opening them. Look at the taskbar.", "");
                std::thread::spawn(move || {
                    for thing in things {
                        // One that was removed meanwhile is left out.
                        headroom_win::open_again(&thing);
                        // All at once would be the kind of rush that Headroom is there to prevent.
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                    }
                });
                return;
            }
            Goes::Help => return window.global::<Options>().invoke_choose_automatic(true),
        });
    }

    fn keep_taste(&self) {
        let numbers = {
            let state = self.state().borrow();
            state.home.taste.as_ref().map(|t| t.numbers(keeper::now()))
        };
        if let Some(numbers) = numbers {
            self.order(Order::Keep("card-", numbers));
        }
    }

    /// Called with every reading. Does its little work only while Home is seen.
    pub fn mind_offers(&self, window: &Main) {
        let seen = window.get_page() == Which::Home && self.wish(window).open;
        let (due, read, passed, band) = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.home;
            if !seen {
                page.since = None;
                return;
            }
            let since = *page.since.get_or_insert_with(Instant::now);
            let old = |at: Option<Instant>, most| at.is_none_or(|t| t.elapsed() >= most);
            let read = old(page.apps_read, APPS_EVERY);
            if read {
                page.apps_read = Some(Instant::now());
            }
            let passed = since.elapsed() >= READ;
            if passed {
                // Counted once a day anyway, so once for each visit is enough.
                page.since = Some(Instant::now() + Duration::from_secs(3600));
            }
            let band = old(page.band, BAND_EVERY);
            if band {
                page.band = Some(Instant::now());
            }
            (old(page.looked, LOOK_EVERY), read, passed, band)
        };
        if read {
            self.read_programs();
        }
        if band {
            let from = midnight();
            self.apart(move |tell| {
                let mut minutes = Vec::new();
                keeper::past_of(from, u64::MAX, |some| minutes.extend(some));
                tell(News::Today(minutes));
            });
        }
        if due {
            self.show_offers(window);
        }
        if passed {
            self.passed_by();
        }
    }

    /// The day so far as one picture, under the headline.
    pub fn show_band(&self, window: &Main, minutes: &[Minute]) {
        let steps = {
            let state = self.state().borrow();
            band::band(minutes, &state.watchdog.memory.events, midnight())
        };
        let now = ((keeper::now() - midnight()) / 900) as usize;
        let rows = steps.iter().enumerate().map(|(i, step)| BandRow {
            share: step.memory.unwrap_or(0.0) as f32,
            full: step.memory.is_some_and(|m| m >= headroom_core::past::FULL),
            stutter: step.stutters > 0,
            helped: step.helped > 0,
            text: if i > now {
                SharedString::default()
            } else {
                step.text().into()
            },
            when: band::clock(i).into(),
        });
        let offers = window.global::<Offers>();
        offers.set_band(model(rows.collect()));
        // Where a mark for help stands, that is the colour of the mark, so only the others are stutters to see.
        offers.set_stuttered(steps.iter().any(|s| s.stutters > 0 && s.helped == 0));
        offers.set_helped(steps.iter().any(|s| s.helped > 0));
    }

    fn passed_by(&self) {
        {
            let mut state = self.state().borrow_mut();
            let page = &mut state.home;
            let Some(taste) = &mut page.taste else {
                return;
            };
            // Only the first one is on the screen.
            for card in page.cards.iter().take(1) {
                taste.reply(keeper::now(), card, Reply::Passed);
            }
        }
        self.keep_taste();
    }

    pub fn show_offers(&self, window: &Main) {
        let now = keeper::now();
        let today: String = headroom_win::local_time().chars().take(10).collect();
        let (rows, new) = {
            let mut state = self.state().borrow_mut();
            let state = &mut *state;
            let Some(taste) = &mut state.home.taste else {
                return;
            };
            let on = state.items.iter().filter(|i| i.on && i.name != "Headroom");
            let story = &state.watchdog.memory;
            let all = cards(&Seen {
                now,
                space: state.space,
                days: &story.days,
                slower: headroom_core::changed::slower(&story.days, &today),
                events: &story.events,
                found: &story.found,
                cases: state.crashes.cases().unwrap_or_default(),
                records: state.crashes.records(),
                new_startup: { on.clone() }
                    .filter(|i| state.new_startup.contains(&i.key))
                    .map(|i| i.name.clone())
                    .collect(),
                startup: on.map(|i| i.name.clone()).collect(),
                unopened: state.kit.unopened(now, LONG),
                wear: state.wear.as_ref().and_then(|w| w.share()),
                draining: state.draining == Some(true),
                helps: state.settings.automatic,
                loose: &story.loose,
                missing: &story.missing,
                back: &story.back,
                forgotten: &story.forgotten,
            });
            let before = taste.clone();
            let chosen = taste.choose(now, &all);
            state.home.looked = Some(Instant::now());
            state.home.cards = chosen;
            (
                state.home.cards.iter().map(row).collect::<Vec<_>>(),
                state.home.taste.as_ref() != Some(&before),
            )
        };
        window.global::<Offers>().set_cards(model(rows));
        if new {
            self.keep_taste();
        }
    }
}
