//! Fills the Network page: the way to the internet, the Wi-Fi, and which app is connected to what. Reads only while the
//! page is open. The only call that leaves the laptop by itself goes to the person's own router.

use crate::{
    app::Controller,
    kit::{News, model},
    ui::{CallBar, FactRow, Main, Net, OnlineRow, Page as Which, PlaceRow, SpotRow, Status},
};
use headroom_core::online::{self, Online, Verdict, Way};
use headroom_win::{Cost, Reach, Wifi};
use slint::ComponentHandle;
use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const STEP: Duration = Duration::from_secs(2);
/// The Wi-Fi and the connections change slowly, so they are read every second step.
const SLOW: u32 = 2;
/// More lines would be a wall of addresses.
const PLACES: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// The outer None: no router.
    pub call: Option<Option<f64>>,
    pub reach: Option<Reach>,
    /// None when they were not read this time.
    pub slow: Option<(Option<Wifi>, Vec<Online>, Option<Cost>)>,
}

#[derive(Default)]
pub struct Page {
    stop: Option<Arc<AtomicBool>>,
    way: Way,
    router: bool,
    reach: Option<Reach>,
    /// Whether every bit counts on this connection.
    pub cost: Option<Cost>,
    wifi: Option<Wifi>,
    apps: Vec<Online>,
    open: Option<String>,
    names: HashMap<IpAddr, Option<String>>,
    /// The last few strengths, the newest last. One alone jumps too much to compare places.
    strengths: VecDeque<f64>,
    spots: Vec<Spot>,
}

/// The Wi-Fi at one place that the person chose.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    strength: f64,
    /// Usual answer of the router, None when it did not answer.
    answer: Option<f64>,
}

/// Readings that make one place. Two seconds for each call and four for each strength.
const SPOT_CALLS: usize = 5;
const SPOT_STRENGTHS: usize = 3;
const SPOTS: usize = 6;

impl Page {
    fn here(&self) -> Option<Spot> {
        if self.strengths.len() < SPOT_STRENGTHS {
            return None;
        }
        let calls: Vec<Option<f64>> = self.way.calls().collect();
        let mut times: Vec<f64> = { calls.iter().rev().take(SPOT_CALLS) }
            .filter_map(|c| *c)
            .collect();
        times.sort_by(f64::total_cmp);
        Some(Spot {
            strength: self.strengths.iter().sum::<f64>() / self.strengths.len() as f64,
            answer: times.get(times.len() / 2).copied(),
        })
    }
}

fn spot_rows(spots: &[Spot]) -> Vec<SpotRow> {
    let best = { spots.iter().map(|s| s.strength) }.fold(f64::NEG_INFINITY, f64::max);
    { spots.iter().enumerate() }
        .map(|(i, spot)| SpotRow {
            name: format!("Place {}", i + 1).into(),
            value: format!("{:.0} dBm", spot.strength).into(),
            detail: { spot.answer }
                .map_or("Router silent".into(), |t| format!("{} answer", millis(t)))
                .into(),
            share: signal(spot.strength).2,
            // Under 3 dB nobody feels a difference, so nearly equal places are all best.
            best: spots.len() > 1 && best - spot.strength < 3.0,
        })
        .collect()
}

fn millis(time: f64) -> String {
    if time < 1.0 {
        "Under 1 ms".into()
    } else {
        format!("{time:.0} ms")
    }
}

/// The signal as people know it from the bars, from what the radio measures.
fn signal(strength: f64) -> (&'static str, &'static str, f32) {
    let share = ((strength + 90.0) / 50.0).clamp(0.02, 1.0) as f32;
    let (word, text) = match strength {
        s if s >= -55.0 => ("Very strong", "Stronger would not make anything faster."),
        s if s >= -67.0 => ("Strong", "Good enough for calls and video."),
        s if s >= -75.0 => (
            "Weak",
            "Pages work, but video and calls can stop for a moment. Moving nearer to the router helps.",
        ),
        _ => (
            "Very weak",
            "This is the likely reason when the internet is slow here. Move nearer to the router, or away from thick walls.",
        ),
    };
    (word, text, share)
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn detail(app: &Online) -> String {
    let mut parts = Vec::new();
    if !app.places.is_empty() {
        parts.push(count(
            app.places.len(),
            "place on the internet",
            "places on the internet",
        ));
    }
    if app.near > 0 {
        parts.push(count(
            app.near,
            "device in your network",
            "devices in your network",
        ));
    }
    if app.open > 0 {
        parts.push(format!("{} not encrypted", app.open));
    }
    parts.join(", ")
}

struct Top {
    value: String,
    word: &'static str,
    status: Status,
    detail: String,
}

fn top(way: &Way, router: bool, reach: Option<Reach>, wifi: Option<&Wifi>) -> Top {
    let made = |value: &str, word, status, detail: &str| Top {
        value: value.into(),
        word,
        status,
        detail: detail.into(),
    };
    let weak = wifi.and_then(|w| w.strength).is_some_and(|s| s < -75.0);
    match (reach, way.verdict()) {
        (Some(Reach::None), _) => made(
            "Not connected",
            "Offline",
            Status::Danger,
            "This laptop is in no network. Look whether Wi-Fi is on, or airplane mode.",
        ),
        (Some(Reach::Local), _) => made(
            "No internet",
            "Router only",
            Status::Danger,
            "The way to your router works, but Windows gets no answer from the internet. The fault is behind the router.",
        ),
        (Some(Reach::SignIn), _) => made(
            "A sign-in page waits",
            "Not open yet",
            Status::Warning,
            "This network wants you to sign in first. Open any page in your browser and its sign-in page appears.",
        ),
        (_, Verdict::Losing) => made(
            &format!("{:.0}% of the calls get lost", way.lost() * 100.0),
            "Unsteady",
            Status::Warning,
            if weak {
                "They get lost between this laptop and your router. The Wi-Fi signal is weak here, which fits."
            } else {
                "They get lost between this laptop and your router. Many devices near you on the same channel can cause that, or a busy router."
            },
        ),
        (_, Verdict::Jumpy) => made(
            "The answers jump",
            "Unsteady",
            Status::Warning,
            "Most calls to your router are quick, but some take very long. In a video call or a game that feels like a stutter.",
        ),
        (_, Verdict::Slow) => made(
            "Your router answers slowly",
            "Slow",
            Status::Warning,
            "Already the first step takes long. A large download, a weak signal or a busy router can cause that.",
        ),
        (Some(Reach::Internet), verdict) => made(
            "Connected",
            if verdict == Verdict::Unknown {
                "Looking"
            } else {
                "Works well"
            },
            if verdict == Verdict::Unknown {
                Status::Unknown
            } else {
                Status::Good
            },
            match verdict {
                Verdict::Silent => {
                    "Windows reaches the internet. Your router does not answer calls, which is normal for some routers."
                }
                _ => {
                    "Your router answers quickly and Windows reaches the internet. If one site is slow, it is that site."
                }
            },
        ),
        (None, _) if !router => made("No router found", "Not known", Status::Unknown, ""),
        (None, _) => made("Connected to your router", "Not known", Status::Unknown, ""),
    }
}

impl Controller {
    pub fn connect_network(&self, window: &Main) {
        let net = window.global::<Net>();
        let this = self.clone();
        net.on_pick(move |index| {
            if let Some(window) = this.window().upgrade() {
                {
                    let page = &mut this.state().borrow_mut().network;
                    let name = { usize::try_from(index).ok() }
                        .and_then(|i| page.apps.get(i))
                        .map(|a| a.app.clone());
                    page.open = name.filter(|n| page.open.as_ref() != Some(n));
                }
                this.show_network(&window);
            }
        });
        let this = self.clone();
        net.on_measure(move || {
            if let Some(window) = this.window().upgrade() {
                {
                    let page = &mut this.state().borrow_mut().network;
                    if let Some(spot) = page.here() {
                        if page.spots.len() == SPOTS {
                            page.spots.remove(0);
                        }
                        page.spots.push(spot);
                        // The next place needs its own readings.
                        page.strengths.clear();
                    }
                }
                this.show_network(&window);
            }
        });
        let this = self.clone();
        net.on_forget_spots(move || {
            if let Some(window) = this.window().upgrade() {
                this.state().borrow_mut().network.spots.clear();
                this.show_network(&window);
            }
        });
        let this = self.clone();
        net.on_ask_names(move || {
            let places: Vec<IpAddr> = {
                let state = this.state().borrow();
                let page = &state.network;
                let app = page
                    .apps
                    .iter()
                    .find(|a| Some(&a.app) == page.open.as_ref());
                app.map_or(Vec::new(), |a| {
                    a.places.iter().take(PLACES).copied().collect()
                })
            };
            if let Some(window) = this.window().upgrade() {
                window.global::<Net>().set_asking(true);
            }
            this.apart(move |tell| {
                // Side by side, because an address without a name takes seconds to say so.
                let asked: Vec<_> = { places.into_iter() }
                    .map(|ip| (ip, std::thread::spawn(move || headroom_win::name_of(ip))))
                    .collect();
                let names = { asked.into_iter() }
                    .map(|(ip, answer)| (ip, answer.join().ok().flatten()))
                    .collect();
                tell(News::Names(names));
            });
        });
    }

    /// Starts reading when the page opens and stops when it closes.
    pub fn mind_network(&self, page: Option<Which>) {
        let wanted = page == Some(Which::Network);
        let stop = {
            let net = &mut self.state().borrow_mut().network;
            match (wanted, &net.stop) {
                (true, None) => {}
                (false, Some(stop)) => {
                    stop.store(true, Ordering::Relaxed);
                    net.stop = None;
                    // Calls from an hour ago say nothing about now.
                    net.way = Way::default();
                    net.strengths.clear();
                    return;
                }
                _ => return,
            }
            let stop = Arc::new(AtomicBool::new(false));
            net.stop = Some(stop.clone());
            stop
        };
        self.apart(move |tell| {
            let mut round = 0u32;
            while !stop.load(Ordering::Relaxed) {
                let slow = round.is_multiple_of(SLOW).then(|| {
                    (
                        headroom_win::wifi_now(),
                        online::together(&headroom_win::links()),
                        headroom_win::connection_cost(),
                    )
                });
                let seen = Seen {
                    call: headroom_win::router_time(),
                    reach: headroom_win::reach(),
                    slow,
                };
                tell(News::Net(Box::new(seen)));
                round += 1;
                std::thread::sleep(STEP);
            }
        });
    }

    pub fn network_seen(&self, window: &Main, seen: Seen) {
        {
            let page = &mut self.state().borrow_mut().network;
            page.router = seen.call.is_some();
            if let Some(call) = seen.call {
                page.way.push(call);
            }
            page.reach = seen.reach;
            if let Some((wifi, apps, cost)) = seen.slow {
                page.cost = cost;
                if let Some(strength) = wifi.as_ref().and_then(|w| w.strength) {
                    page.strengths.push_back(strength);
                    if page.strengths.len() > SPOT_STRENGTHS {
                        page.strengths.pop_front();
                    }
                } else {
                    // Old readings of another place or another network say nothing about here.
                    page.strengths.clear();
                }
                page.wifi = wifi;
                page.apps = apps;
            }
        }
        self.show_network(window);
    }

    pub fn names_known(&self, window: &Main, names: Vec<(IpAddr, Option<String>)>) {
        self.state().borrow_mut().network.names.extend(names);
        window.global::<Net>().set_asking(false);
        self.show_network(window);
    }

    fn show_network(&self, window: &Main) {
        let net = window.global::<Net>();
        let state = self.state().borrow();
        let page = &state.network;
        let way = &page.way;
        let top = top(way, page.router, page.reach, page.wifi.as_ref());
        net.set_value(top.value.into());
        net.set_word(top.word.into());
        net.set_status(top.status);
        net.set_detail(top.detail.into());

        let verdict = way.verdict();
        net.set_to_router(
            match (page.router, way.last()) {
                (false, _) => "No router".to_string(),
                (true, Some(time)) => millis(time),
                (true, None) if verdict == Verdict::Silent => "Does not answer".into(),
                (true, None) => "No answer".into(),
            }
            .into(),
        );
        net.set_router_status(match (page.router, verdict) {
            (false, _) => Status::Danger,
            (_, Verdict::Good) => Status::Good,
            (_, Verdict::Unknown | Verdict::Silent) => Status::Unknown,
            _ => Status::Warning,
        });
        let (text, status) = match page.reach {
            Some(Reach::Internet) => ("Works", Status::Good),
            Some(Reach::SignIn) => ("Sign-in needed", Status::Warning),
            Some(Reach::Local) => ("No answer", Status::Danger),
            Some(Reach::None) => ("Not connected", Status::Danger),
            None => ("Not known", Status::Unknown),
        };
        net.set_to_internet(text.into());
        net.set_internet_status(status);

        // The scale is at least 20 ms, so small differences do not look like trouble.
        let most = way.worst().unwrap_or(0.0).max(20.0);
        let known = way.calls().count();
        let empty = (known..online::CALLS).map(|_| CallBar::default());
        let bars = way.calls().enumerate().map(|(i, call)| CallBar {
            share: call.map_or(0.0, |t| (t / most) as f32),
            lost: call.is_none(),
            text: call.map_or("No answer".into(), millis).into(),
            when: headroom_core::history::time_text((known - 1 - i) as f64 * STEP.as_secs_f64())
                .into(),
        });
        net.set_calls(model(empty.chain(bars).collect()));
        net.set_calls_text(
            match (way.usual(), way.worst()) {
                (Some(usual), Some(worst)) => format!(
                    "Usually {}, at most {}, {} of {known} calls lost. One call every two seconds while this page is open.",
                    millis(usual).to_lowercase(),
                    millis(worst).to_lowercase(),
                    way.calls().filter(Option::is_none).count()
                ),
                _ if known == 0 => "The first call is on its way.".into(),
                _ => "Your router does not answer such calls. That alone is no fault.".into(),
            }
            .into(),
        );

        match page.wifi.as_ref().and_then(|w| Some((w, w.strength?))) {
            Some((wifi, strength)) => {
                let (word, text, share) = signal(strength);
                net.set_signal(word.into());
                net.set_signal_text(text.into());
                net.set_signal_share(share);
                let mut facts = vec![FactRow {
                    name: "Strength".into(),
                    value: format!("{strength:.0} dBm").into(),
                    meaning: "Nearer to 0 is stronger. Below -75 it gets hard.".into(),
                }];
                if let Some(channel) = wifi.channel {
                    facts.push(FactRow {
                        name: "Channel".into(),
                        value: channel.to_string().into(),
                        meaning: if channel <= 14 {
                            "2.4 GHz: reaches far, but neighbours share it."
                        } else {
                            "5 or 6 GHz: fast, but walls weaken it."
                        }
                        .into(),
                    });
                }
                if let Some((down, up)) = wifi.speed.filter(|(down, _)| *down > 0) {
                    facts.push(FactRow {
                        name: "The link could carry".into(),
                        value: format!("{:.0} Mbit/s", down as f64 / 1e6).into(),
                        meaning: format!(
                            "{:.0} Mbit/s when sending. Real downloads reach about half.",
                            up as f64 / 1e6
                        )
                        .into(),
                    });
                }
                facts.push(FactRow {
                    name: "Broken packets".into(),
                    value: wifi.broken.to_string().into(),
                    meaning: "Arrived damaged or were thrown away since you connected.".into(),
                });
                net.set_wifi(model(facts));
            }
            None => net.set_signal("".into()),
        }
        net.set_can_measure(page.here().is_some());
        net.set_spots(model(spot_rows(&page.spots)));
        net.set_spots_text(
            if page.here().is_none() {
                "Stay where you are. It listens for about ten seconds, then you can press."
            } else if page.spots.is_empty() {
                "Press, walk to another place, wait ten seconds and press again. Headroom shows where the Wi-Fi is strongest."
            } else {
                "Ready for this place."
            }
            .into(),
        );
        self.show_online(&net, page);
    }

    fn show_online(&self, net: &Net, page: &Page) {
        let links: usize = page.apps.iter().map(|a| a.links).sum();
        net.set_apps_text(
            if page.apps.is_empty() {
                "No app holds a connection right now.".to_string()
            } else {
                format!(
                    "{} hold {} right now. Headroom sees where to, never what is sent.",
                    count(page.apps.len(), "app", "apps"),
                    count(links, "connection", "connections")
                )
            }
            .into(),
        );
        let most = page.apps.iter().map(|a| a.links).max().unwrap_or(1).max(1);
        net.set_apps(model(
            { page.apps.iter() }
                .map(|app| OnlineRow {
                    name: headroom_core::diagnose::plain(&app.app).into(),
                    links: count(app.links, "connection", "connections").into(),
                    detail: detail(app).into(),
                    share: app.links as f32 / most as f32,
                    open: page.open.as_ref() == Some(&app.app),
                })
                .collect(),
        ));
        let Some(app) = { page.apps.iter() }.find(|a| Some(&a.app) == page.open.as_ref()) else {
            return;
        };
        let shown = || app.places.iter().take(PLACES);
        let rows = shown().map(|ip| PlaceRow {
            name: match page.names.get(ip) {
                Some(Some(host)) => online::owner(host),
                Some(None) => "Has no public name".into(),
                None => "Not asked yet".into(),
            }
            .into(),
            address: ip.to_string().into(),
        });
        net.set_places(model(rows.collect()));
        let named = shown().all(|ip| page.names.contains_key(ip));
        net.set_named(named);
        let more = app.places.len().saturating_sub(PLACES);
        let mut text = format!("Used for: {}.", app.kinds.join(", "));
        if more > 0 {
            text += &format!(" {more} more places are not shown.");
        }
        text += if named {
            " A name says who runs the computer. Many sites rent theirs, so it can be the landlord and not the site."
        } else {
            " The button asks the internet's phone book who runs these computers. Only the addresses are sent."
        };
        net.set_places_text(text.into());
    }
}

#[cfg(test)]
pub fn example() -> Vec<Seen> {
    let link = |app: &str, to: &str, port| online::Link {
        app: app.into(),
        to: to.parse().expect("address"),
        port,
    };
    let apps = online::together(&[
        link("chrome", "203.0.113.7", 443),
        link("chrome", "203.0.113.7", 443),
        link("chrome", "203.0.113.9", 443),
        link("chrome", "198.51.100.4", 5228),
        link("notes", "198.51.100.20", 443),
        link("spooler", "192.168.1.20", 9100),
        link("oldgame", "198.51.100.30", 80),
    ]);
    let wifi = Wifi {
        strength: Some(-61.0),
        channel: Some(44),
        speed: Some((433_000_000, 390_000_000)),
        broken: 0,
    };
    (0..online::CALLS)
        .map(|i| Seen {
            call: Some(
                (i != 21)
                    .then(|| 3.0 + (i as f64 * 1.7).sin() * 2.0 + if i == 40 { 31.0 } else { 0.0 }),
            ),
            reach: Some(Reach::Internet),
            slow: (i as u32)
                .is_multiple_of(SLOW)
                .then(|| (Some(wifi.clone()), apps.clone(), Some(Cost::Counted))),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_names_the_part_that_fails() {
        let mut way = Way::default();
        (0..12).for_each(|_| way.push(Some(3.0)));
        let said = |way: &Way, reach| top(way, true, Some(reach), None).value;
        assert_eq!(said(&way, Reach::Internet), "Connected");
        assert_eq!(said(&way, Reach::Local), "No internet");
        assert_eq!(said(&way, Reach::SignIn), "A sign-in page waits");
        way.push(None);
        assert_eq!(said(&way, Reach::Internet), "8% of the calls get lost");
    }

    #[test]
    fn what_an_app_is_connected_to_is_said_in_words() {
        let apps = &example()[0].slow.clone().expect("read").1;
        let said = |name: &str| apps.iter().find(|a| a.app == name).map(detail);
        assert_eq!(said("chrome").as_deref(), Some("3 places on the internet"));
        assert_eq!(said("spooler").as_deref(), Some("1 device in your network"));
        assert_eq!(
            said("oldgame").as_deref(),
            Some("1 place on the internet, 1 not encrypted")
        );
    }

    #[test]
    fn places_are_compared_and_nearly_equal_ones_share_the_first_place() {
        let mut page = Page::default();
        assert_eq!(page.here(), None, "too few readings say nothing");
        for time in [4.0, 90.0, 5.0, 3.0, 4.0] {
            page.way.push(Some(time));
        }
        page.strengths = VecDeque::from([-60.0, -62.0, -64.0]);
        let one = page.here().expect("enough readings");
        assert_eq!((one.strength, one.answer), (-62.0, Some(4.0)));
        let far = Spot {
            strength: -80.0,
            answer: None,
        };
        let near = Spot {
            strength: -61.0,
            answer: Some(3.0),
        };
        assert!(!spot_rows(&[one])[0].best, "one place cannot win");
        let rows = spot_rows(&[one, far, near]);
        let best: Vec<bool> = rows.iter().map(|r| r.best).collect();
        assert_eq!(best, [true, false, true]);
    }
}
