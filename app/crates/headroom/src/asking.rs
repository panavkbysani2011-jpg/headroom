//! The box where a person asks in their own words. What the words mean and what is answered is decided in the core;
//! here the readings are collected and the buttons do what they say.

use crate::{
    app::{Controller, Rule},
    doctor::Kind,
    keeper::{self, Order},
    kit::News,
    ui::{
        Choices, Live, Main, OneApp, Options, Page as Which, Talk, TalkBar, TalkFound, TalkRow,
        TalkStep, Tools,
    },
};
use headroom_core::{
    ask::{self, Before, Learned, Understood},
    diagnose::plain,
    explore::Row,
    find::{self, Kind as Found, Thing},
    order,
    past::Minute,
    reply::{Does, Knob, Now, Reply, found, reply},
    story::Reading,
    suggest::Goes,
    terms,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

/// Three months.
const LONG: u64 = 90 * 86_400;

#[derive(Default)]
pub struct Page {
    /// `None` until the store told what was learned before.
    pub learned: Option<Learned>,
    asked: String,
    got: Vec<Understood>,
    replies: Vec<Reply>,
    done: Vec<bool>,
    /// What puts each answer back that was carried out, in the order in which it has to be done.
    back: Vec<Vec<Does>>,
    /// The last order, so that "and Discord?" asks for the same again.
    ordered: Option<Does>,
    before: Option<Before>,
    /// What else could have been meant, as it is shown.
    others: Vec<&'static str>,
    /// What else fits the words: pages of Windows, switches, commands.
    found: Vec<&'static Thing>,
}

/// From here on a thing is worth showing beside an answer.
const BESIDE: f32 = 0.5;

fn list<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn words(all: impl IntoIterator<Item = &'static str>) -> ModelRc<SharedString> {
    list(all.into_iter().map(SharedString::from).collect())
}

fn row(reply: &Reply, done: bool, undo: bool) -> TalkRow {
    let steps = { reply.steps.iter() }.map(|s| TalkStep {
        text: s.text.as_str().into(),
        done,
    });
    let bars = { reply.bars.iter() }.map(|b| TalkBar {
        name: b.name.as_str().into(),
        value: b.value.as_str().into(),
        share: b.share as f32,
    });
    TalkRow {
        title: reply.title.as_str().into(),
        text: reply.text.as_str().into(),
        urgent: reply.urgent,
        bars: list(bars.collect()),
        button: match (done, undo) {
            (true, true) => "Undo",
            (true, false) => "Done",
            _ => reply.button,
        }
        .into(),
        done,
        undo,
        busy: matches!(reply.does, Some(Does::Read(_))),
        steps: list(steps.collect()),
    }
}

impl Controller {
    pub fn connect_talk(&self, window: &Main) {
        let talk = window.global::<Talk>();
        // The first question has to read the network from the drive. That starts with the first letter, not with Enter.
        let warm = std::cell::Cell::new(false);
        talk.on_typing(move || {
            if !warm.replace(true) {
                std::thread::spawn(|| find::place_of("ready"));
            }
            headroom_win::know_apps();
        });
        let this = self.clone();
        talk.on_open_found(move |index| {
            let index = usize::try_from(index).unwrap_or(usize::MAX);
            let thing = this.state().borrow().asking.found.get(index).copied();
            if let Some((window, thing)) = this.window().upgrade().zip(thing) {
                this.lead(&window, Does::Open(thing.kind, thing.key));
            }
        });
        let this = self.clone();
        talk.on_ask(move |text| {
            // Only that something was asked, never what.
            crate::letters::note(&crate::letters::thing("asked"));
            if let Some(window) = this.window().upgrade() {
                this.ask(&window, &text);
            }
        });
        let this = self.clone();
        talk.on_press(move |index| {
            if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index)) {
                this.do_it(&window, index);
            }
        });
        let this = self.clone();
        talk.on_meant(move |index| {
            if let (Some(window), Ok(index)) = (this.window().upgrade(), usize::try_from(index)) {
                this.meant(&window, index);
            }
        });
        let this = self.clone();
        talk.on_close(move || {
            if let Some(window) = this.window().upgrade() {
                this.close_talk(&window);
            }
        });
    }

    fn close_talk(&self, window: &Main) {
        let page = &mut self.state().borrow_mut().asking;
        *page = Page {
            learned: page.learned.take(),
            ..Page::default()
        };
        let talk = window.global::<Talk>();
        talk.set_answers(ModelRc::default());
        talk.set_next(ModelRc::default());
        talk.set_others(ModelRc::default());
        talk.set_found(ModelRc::default());
        talk.set_unsure(false);
    }

    /// The names a person can say: what the file is called and what its maker calls it.
    fn names_said(&self) -> Vec<(String, String)> {
        let state = self.state().borrow();
        let key = |name: &str| headroom_core::plain_name(name);
        state
            .apps
            .iter()
            .map(|a| (key(&a.name), plain(&a.name)))
            .collect()
    }

    pub fn ask(&self, window: &Main, text: &str) {
        let last = self
            .state()
            .borrow()
            .asking
            .replies
            .first()
            .map(|r| r.does.is_some());
        if ask::is_yes(text) && last == Some(true) && !self.undoable(0) {
            return self.do_it(window, 0);
        }
        if order::is_undo(text) && self.undoable(0) {
            window.global::<Talk>().set_text("".into());
            return self.do_it(window, 0);
        }
        if ask::is_no(text) && last.is_some() {
            window.global::<Talk>().set_text("".into());
            return self.close_talk(window);
        }
        if let Some(answer) = headroom_core::small::answer(text, &headroom_win::local_time()) {
            self.state().borrow_mut().asking.ordered = None;
            return self.show_one(window, text, answer);
        }
        let wall = keeper::now().saturating_add_signed(headroom_core::today::ahead(
            keeper::now(),
            &headroom_win::local_time(),
        ));
        if let Some((from, to)) = headroom_core::past::asked(text, wall) {
            self.state().borrow_mut().asking.ordered = None;
            text.clone_into(&mut self.state().borrow_mut().asking.asked);
            return self.ask_past(from, to);
        }
        let apps = self.names_said();
        let (before, it) = {
            let page = &self.state().borrow().asking;
            let it = page.before.as_ref().and_then(|b| b.app.clone());
            (page.ordered.clone(), it)
        };
        // "It" is the app that was used last, if nobody was named.
        let it = it.or_else(|| self.last_used());
        let wish = before
            .and_then(|b| order::again(text, &apps, &b))
            .or_else(|| order::order(text, &apps, it.as_deref()))
            .or_else(|| {
                let (name, address) = headroom_win::startable(&order::opens(text)?)?;
                Some(order::Order::Does(Does::Start(name, address)))
            });
        if let Some(wish) = wish {
            let answer = self.with_now(window, |now| order::reply(&wish, now));
            self.show_one(window, text, answer);
            let page = &mut self.state().borrow_mut().asking;
            if let order::Order::Does(does) = wish {
                page.before = does.app().map(|app| Before {
                    meaning: "app".into(),
                    app: Some(app.into()),
                });
                page.ordered = Some(does);
            }
            return;
        }
        // Something else was asked in between, so "and Discord?" is not about the old order any more.
        self.state().borrow_mut().asking.ordered = None;
        if let Some(answer) = terms::explain(text) {
            return self.show_one(window, text, answer);
        }
        let (mut got, mut unsure) = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.asking;
            let nothing = Learned::default();
            let learned = page.learned.as_ref().unwrap_or(&nothing);
            let got = ask::understand(text, &apps, page.before.as_ref(), learned);
            let Some(first) = got.first() else {
                return;
            };
            // Two wishes in one sentence were each clear by themselves.
            let sure = if got.len() > 1 {
                1.0
            } else {
                first.meant[0].sure
            };
            let unsure = sure < ask::GUESS;
            let real = |m: &&ask::Meant| !["none", "hello"].contains(&m.meaning);
            page.others = if sure >= ask::SURE {
                Vec::new()
            } else {
                { first.meant.iter().skip(usize::from(!unsure)).filter(real) }
                    .map(|m| m.meaning)
                    .collect()
            };
            text.clone_into(&mut page.asked);
            page.before = Some(Before {
                meaning: first.meant[0].meaning.into(),
                app: first.app.clone(),
            });
            page.got.clone_from(&got);
            page.ordered = None;
            (got, unsure)
        };
        // One of the lists of Windows or a how-to holds the answer, unless this is about danger or about more than one thing.
        let place = find::place_of(text);
        // An example that says almost the same is worth more than a guess.
        let lost = terms::is_lost(got[0].meant[0].meaning, got[0].meant[0].sure);
        let told = (got.len() == 1 && got[0].meant[0].meaning != "danger")
            .then(|| terms::meant(&place, lost))
            .flatten();
        if let Some(meaning) = told {
            got[0].meant = vec![ask::Meant { meaning, sure: 1.0 }];
            unsure = false;
            let page = &mut self.state().borrow_mut().asking;
            page.others.clear();
            page.got.clone_from(&got);
            if let Some(before) = page.before.as_mut() {
                before.meaning = meaning.into();
            }
        }
        let meaning = got[0].meant[0].meaning;
        // "Turn on dark mode" is an order: a switch that Headroom has comes before a text about where to find it.
        let low = text.to_lowercase();
        let orders = ["turn on", "turn off", "switch on", "switch off"].iter();
        let near = find::find(&place, |_| true, 1);
        let switch = meaning == "option"
            && !low.trim_start().starts_with("how")
            && { orders }.any(|order| low.contains(order))
            && { near.first() }.is_some_and(|(thing, _)| thing.kind == Found::Switch);
        let list = (got.len() == 1 && meaning != "danger" && !switch)
            .then(|| terms::answer(&place, lost))
            .flatten();
        if let Some(answer) = list {
            return self.show_one(window, text, answer);
        }
        self.answer(window, &got, unsure);
        // Asking background apps for memory closes nothing and changes nothing, so the words are enough.
        let top = &got[0].meant[0];
        if got.len() == 1 && top.meaning == "free" && top.sure >= ask::SURE {
            self.do_it(window, 0);
        }
    }

    /// The answer about a time in the past. It was read, so there is nothing to be unsure about.
    pub fn answer_past(&self, window: &Main, from: u64, to: u64, minutes: &[Minute]) {
        let asked = self.state().borrow().asking.asked.clone();
        let reply = self.past_reply(from, to, minutes, &asked);
        let talk = window.global::<Talk>();
        talk.set_asked(asked.into());
        talk.set_answers(list(vec![row(&reply, false, false)]));
        talk.set_next(words(reply.next.iter().copied()));
        talk.set_others(ModelRc::default());
        talk.set_found(ModelRc::default());
        talk.set_unsure(false);
        let page = &mut self.state().borrow_mut().asking;
        page.others.clear();
        page.found.clear();
        page.got.clear();
        page.before = None;
        page.done = vec![false];
        page.back = vec![Vec::new()];
        page.replies = vec![reply];
    }

    /// One answer that is certain. What was clearly asked for and disturbs nothing is carried out at once.
    fn show_one(&self, window: &Main, text: &str, reply: Reply) {
        text.clone_into(&mut self.state().borrow_mut().asking.asked);
        let at_once = reply.at_once;
        self.set_one(window, reply);
        if at_once {
            self.do_it(window, 0);
        }
    }

    fn set_one(&self, window: &Main, reply: Reply) {
        let talk = window.global::<Talk>();
        let asked = self.state().borrow().asking.asked.clone();
        talk.set_asked(asked.into());
        talk.set_answers(list(vec![row(&reply, false, false)]));
        talk.set_next(words(reply.next.iter().copied()));
        talk.set_others(ModelRc::default());
        talk.set_found(ModelRc::default());
        talk.set_unsure(false);
        let page = &mut self.state().borrow_mut().asking;
        page.others.clear();
        page.found.clear();
        page.got.clear();
        page.done = vec![false];
        page.back = vec![Vec::new()];
        page.replies = vec![reply];
    }

    fn first_does(&self) -> Option<Does> {
        let page = &self.state().borrow().asking;
        page.replies.first().and_then(|r| r.does.clone())
    }

    /// The list was read. If something else was asked in between, nobody waits for it any more.
    pub fn show_listed(&self, window: &Main, id: &str, reply: Reply) {
        if matches!(self.first_does(), Some(Does::Read(i)) if i == id) {
            self.set_one(window, reply);
        }
    }

    /// The volume or the brightness was changed. Now the old value is known, and with it the way back.
    pub fn show_turned(&self, window: &Main, what: Knob, values: Option<(u8, u8)>) {
        if matches!(self.first_does(), Some(Does::Turn(w, _)) if w == what) {
            let (reply, back) = order::turned(what, values);
            self.set_one(window, reply);
            if let Some(back) = back {
                self.state().borrow_mut().asking.back[0] = vec![back];
                self.mark(window, 0, true);
            }
        }
    }

    fn undoable(&self, index: usize) -> bool {
        let page = &self.state().borrow().asking;
        page.done.get(index) == Some(&true) && page.back.get(index).is_some_and(|b| !b.is_empty())
    }

    /// The person chose what was meant. That is remembered in numbers, without the sentence.
    fn meant(&self, window: &Main, index: usize) {
        let apps = self.names_said();
        let (got, numbers) = {
            let mut state = self.state().borrow_mut();
            let page = &mut state.asking;
            let (Some(right), Some(first)) = (page.others.get(index).copied(), page.got.first())
            else {
                return;
            };
            let wrong = first.meant[0].meaning;
            let now = keeper::now();
            let learned = page.learned.get_or_insert_with(Learned::default);
            learned.correct(&page.asked, &apps, right, wrong, now);
            let numbers = learned.numbers(now);
            let got = vec![Understood {
                meant: vec![ask::Meant {
                    meaning: right,
                    sure: 1.0,
                }],
                ..first.clone()
            }];
            page.before = Some(Before {
                meaning: right.into(),
                app: first.app.clone(),
            });
            page.others.clear();
            page.got.clone_from(&got);
            (got, numbers)
        };
        self.order(Order::Keep(ask::KIND, numbers));
        self.answer(window, &got, false);
    }

    /// Everything that is known at this moment.
    fn with_now<T>(&self, window: &Main, act: impl FnOnce(&Now) -> T) -> T {
        let live = window.global::<Live>();
        let level = |value: f32| (value > 0.0).then_some(f64::from(value));
        let number = |text: SharedString| text.split(' ').next().and_then(|t| t.parse().ok());
        let state = self.state().borrow();
        let now = keeper::now();
        let story = &state.watchdog.memory;
        let on = { state.items.iter() }.filter(|i| i.on && i.name != "Headroom");
        let usual = |which| {
            let found = story.usual.iter().find(|(r, _)| *r == which);
            found.and_then(|(_, pair)| *pair)
        };
        let known = Now {
            now,
            memory: state.asking_memory.clone(),
            apps: &state.apps,
            processor: level(live.get_processor_level()),
            heat: number(live.get_heat()),
            battery: state.battery.as_ref(),
            wear: state.wear.as_ref().and_then(|w| w.share()),
            draining: state.draining == Some(true),
            space: state.space,
            uptime: state.uptime,
            startup: on.map(|i| i.name.as_str()).collect(),
            cases: state.crashes.cases(),
            events: &story.events,
            lag: Some((state.risk.0, state.risk.1.clone())),
            hours: crate::watchdog::hours_text(&story.events, now),
            expects: state.expects.clone(),
            today: &state.did[0],
            week: &state.did[1],
            connected: state.connected,
            helps: state.settings.automatic,
            unopened: { state.kit.unopened(now, LONG).into_iter() }
                .map(|(name, _, _)| name)
                .collect(),
            back: story.back.len(),
            warned: state.warned,
            usual: [Reading::Memory, Reading::Drive].map(usual),
            corrected: state.asking.learned.as_ref().map_or(0, Learned::times),
            mode: crate::kit::mode_index(),
            front: state.routines.last().map(String::from),
            first: state.first.clone(),
            rules: &state.settings.own_rules,
        };
        act(&known)
    }

    /// Works out the answers from what is known right now, and shows them.
    fn answer(&self, window: &Main, got: &[Understood], unsure: bool) {
        let asked = self.state().borrow().asking.asked.clone();
        let near = find::find(&find::place_of(&asked), |_| true, 4);
        let answer = |one: &Understood, known: &Now| {
            let meaning = one.meant.first().map_or("none", |m| m.meaning);
            let mut one = found(meaning, &near).unwrap_or_else(|| reply(one, &asked, known));
            // A switch that is on already can only be switched off.
            if let Some(Does::Flip(title, on)) = &mut one.does
                && crate::options::is_on(title)
            {
                *on = false;
                one.text += " It is on now.";
                one.button = "Switch it off";
            }
            one
        };
        let replies: Vec<Reply> = if unsure {
            Vec::new()
        } else {
            self.with_now(window, |known| {
                got.iter().map(|one| answer(one, known)).collect()
            })
        };
        let page = &mut self.state().borrow_mut().asking;
        page.replies = replies;
        let shown = |t: &Thing| {
            page.replies.iter().any(|r| match r.does {
                Some(Does::Open(kind, key)) => kind == t.kind && key == t.key,
                Some(Does::Steps(title) | Does::Flip(title, _)) => title == t.title,
                _ => false,
            })
        };
        // After "turn off the touchpad" the other pages count too, even if they are less near.
        let asks = got
            .iter()
            .any(|one| one.meant.first().is_some_and(|m| m.meaning == "option"));
        page.found = { near.iter() }
            .filter(|(t, how)| (asks || *how >= BESIDE) && !shown(t))
            .map(|(t, _)| *t)
            .take(3)
            .collect();
        page.done = vec![false; page.replies.len()];
        page.back = vec![Vec::new(); page.replies.len()];
        let talk = window.global::<Talk>();
        talk.set_asked(page.asked.as_str().into());
        talk.set_answers(list(
            page.replies.iter().map(|r| row(r, false, false)).collect(),
        ));
        talk.set_others(words(page.others.iter().map(|m| ask::question(m))));
        let mut next: Vec<&str> = Vec::new();
        for one in page.replies.iter().flat_map(|r| &r.next) {
            if !next.contains(one) {
                next.push(one);
            }
        }
        talk.set_next(words(next.into_iter().take(4)));
        talk.set_unsure(unsure);
        let line = |t: &&Thing| TalkFound {
            title: t.title.into(),
            detail: t.shows.into(),
            leads: t.kind.word().into(),
        };
        talk.set_found(list(page.found.iter().map(line).collect()));
    }

    fn do_it(&self, window: &Main, index: usize) {
        if self.undoable(index) {
            let back = std::mem::take(&mut self.state().borrow_mut().asking.back[index]);
            let turned = matches!(back[..], [Does::Turn(..)]);
            if let [turn @ Does::Turn(..)] = &back[..] {
                // So that the answer of Windows is known to belong here.
                self.state().borrow_mut().asking.replies[index].does = Some(turn.clone());
            }
            for does in back {
                self.carry_out(window, does);
            }
            // The new number comes in a moment, with the way back to this one.
            if turned {
                return;
            }
            return self.mark(window, index, false);
        }
        let does = {
            let page = &self.state().borrow().asking;
            if page.done.get(index) != Some(&false) {
                return;
            }
            let reply = page.replies.get(index);
            reply.and_then(|r| match &r.does {
                Some(Does::All) => Some(r.steps.iter().map(|s| s.does.clone()).collect()),
                Some(one) => Some(vec![one.clone()]),
                None => None,
            })
        };
        let does: Vec<Does> = does.unwrap_or_default();
        // How it was before, asked before anything changes. The last thing is put back first.
        let mut back: Vec<Does> = self.with_now(window, |now| {
            let rule = |app: &str| crate::app::rule_of(&self.state().borrow().settings, app);
            // Where there was a rule for this app already, taking the new one away would lose it.
            let ruled = |d: &Does| matches!(d, Does::Never(app, true) if rule(app) != Rule::Decide);
            { does.iter().filter(|d| !ruled(d)) }
                .filter_map(|d| order::back(d, now))
                .collect()
        });
        back.reverse();
        // What stays on this page shows that it was done.
        let mut done = !does.is_empty();
        for one in does {
            done &= self.carry_out(window, one);
        }
        // The answer may be another one by now.
        if done && index < self.state().borrow().asking.done.len() {
            self.state().borrow_mut().asking.back[index] = back;
            self.mark(window, index, true);
        }
    }

    fn mark(&self, window: &Main, index: usize, done: bool) {
        let undo = done && !self.state().borrow().asking.back[index].is_empty();
        let page = &mut self.state().borrow_mut().asking;
        page.done[index] = done;
        let new = row(&page.replies[index], done, undo);
        let rows = window.global::<Talk>().get_answers();
        let Some(mut old) = rows.row_data(index) else {
            return;
        };
        // The same list of steps stays, so that each tick can come by itself.
        for (i, step) in new.steps.iter().enumerate() {
            old.steps.set_row_data(i, step);
        }
        (old.button, old.done, old.undo) = (new.button, new.done, new.undo);
        rows.set_row_data(index, old);
    }

    /// Does one thing. False if it leads somewhere else or did not work.
    fn carry_out(&self, window: &Main, does: Does) -> bool {
        match does {
            Does::Free => window.global::<Tools>().invoke_free(),
            Does::Calm(app) => {
                self.order(Order::Calm(app.clone()));
                let text = format!("{} is slowed down until you open it again.", plain(&app));
                self.toast(window, &text, "");
            }
            Does::Help(on) => window.global::<Options>().invoke_choose_automatic(on),
            Does::Flip(title, on) => return self.flip(window, title, on),
            Does::Again => self.follow(window, &Goes::Again),
            Does::First(app) => self.order(Order::First(app)),
            Does::Tell(app) => self.order(Order::Tell(app)),
            Does::Pause(app) => self.order(Order::Pause(app)),
            Does::Wake(app) => self.order(Order::Wake(app)),
            Does::Mode(mode) => window.global::<Tools>().invoke_choose_power(mode.into()),
            Does::Never(app, on) => {
                self.set_rule(&app, if on { Rule::Never } else { Rule::Decide });
            }
            Does::Rule(rule, true) => self.add_rule(window, rule),
            Does::Rule(rule, false) => self.drop_rule(window, &rule),
            Does::Mute(app, off) => {
                let weak = self.window().clone();
                self.apart(move |_| {
                    if !headroom_win::mute(&app, off) {
                        let text = format!("{} is not open for sound at this moment.", plain(&app));
                        // Fails only if the app is closing.
                        let _ = weak.upgrade_in_event_loop(move |w| w.invoke_say(text.into()));
                    }
                });
            }
            Does::Turn(what, to) => {
                self.apart(move |tell| tell(News::Turned(what, headroom_win::turn(what, to))));
            }
            Does::Start(name, address) => {
                if !headroom_win::start_app(&address) {
                    self.toast(window, &format!("Windows could not open {name}."), "");
                    return false;
                }
            }
            Does::Lock => return headroom_win::lock_laptop(),
            Does::Snip => return headroom_win::snip(),
            Does::Read(id) => {
                if let Some(item) = headroom_core::explore::item(id) {
                    self.apart(move |tell| {
                        tell(News::Listed(id, Box::new(crate::deeper::read_once(item))));
                    });
                }
                return false;
            }
            Does::Close(app) => {
                window.global::<OneApp>().invoke_ask_close(app.into());
                return false;
            }
            other => {
                self.lead(window, other);
                return false;
            }
        }
        true
    }

    /// Everything that is on another page.
    fn lead(&self, window: &Main, does: Does) {
        let check = |kind: Kind| {
            window.set_page(Which::Fix);
            self.start_check(window, kind);
        };
        match does {
            Does::Go(way) => self.go(window, way),
            Does::App(name) => window.global::<OneApp>().invoke_look(name.into()),
            Does::Check(title) => match Kind::for_topic(title) {
                Some(kind) => check(kind),
                None => self.lead(window, Does::Steps(title)),
            },
            Does::Steps(title) => {
                self.close_talk(window);
                window.global::<Talk>().set_text(title.into());
                window.set_page(Which::Fix);
                let tools = window.global::<Tools>();
                tools.set_search(title.into());
                tools.invoke_searched(title.into());
            }
            Does::Setting(search) => {
                window.set_page(Which::Options);
                let choices = window.global::<Choices>();
                choices.set_search(search.as_str().into());
                choices.invoke_searched(search.into());
            }
            Does::Open(Found::Page, key) => {
                if !headroom_win::open_page(key) {
                    self.toast(window, "Windows could not open that page.", "");
                }
            }
            Does::Open(Found::Switch, title) => self.lead(window, Does::Setting(title.into())),
            Does::Open(Found::Command | Found::Steps, title) => {
                self.lead(window, Does::Steps(title));
            }
            Does::Open(Found::Detail, id) => self.go_deeper(window, id, Row::new()),
            Does::Ready => check(Kind::Class),
            Does::Leave => check(Kind::Leave),
            Does::Past(at) => self.go_past(window, at),
            Does::Data => window.set_page(Which::Settings),
            // Everything else is done where it was asked for.
            _ => {}
        }
    }
}
