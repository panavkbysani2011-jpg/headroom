//! Runs one check at a time on its own thread. Only looks: a fix is always a separate click.

use headroom_core::{
    class, copies,
    diagnose::{Action, Answer, Look, Place, why_slow},
    internet, parts, plugs,
};
use headroom_win::{WINDOWS_TEST, Watch};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How long "Why is it slow?" watches.
pub const SECONDS: u32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Slow,
    Internet,
    Class,
    /// "Can I close it now?"
    Leave,
    Sound,
    /// Microphone and camera.
    Talk,
    Print,
    Bluetooth,
    /// What is plugged in.
    Usb,
    Screens,
    /// Whether the files exist anywhere else.
    Copies,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Slow,
        Kind::Internet,
        Kind::Class,
        Kind::Leave,
        Kind::Sound,
        Kind::Talk,
        Kind::Print,
        Kind::Bluetooth,
        Kind::Usb,
        Kind::Screens,
        Kind::Copies,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Kind::Slow => "Why is it slow?",
            Kind::Internet => "Is it my internet?",
            Kind::Class => "Is everything ready?",
            Kind::Leave => "Can I close it now?",
            Kind::Sound => "Why is there no sound?",
            Kind::Talk => "Microphone and camera",
            Kind::Print => "Why does it not print?",
            Kind::Bluetooth => "Why does Bluetooth not connect?",
            Kind::Usb => "Why is my USB device not there?",
            Kind::Screens => "Why does a second screen stay black?",
            Kind::Copies => "Are my files saved twice?",
        }
    }

    /// The check for a problem from the list, if there is one.
    pub fn for_topic(title: &str) -> Option<Kind> {
        Some(match title {
            "The laptop is slow or stutters" => Kind::Slow,
            "The internet is slow or does not work" => Kind::Internet,
            "No sound" => Kind::Sound,
            "The microphone does not work" | "The camera does not work" => Kind::Talk,
            "The printer does not print" => Kind::Print,
            "Bluetooth does not connect" => Kind::Bluetooth,
            "A USB stick or device is not found" => Kind::Usb,
            "A second screen stays black" => Kind::Screens,
            "My files are only on this laptop" => Kind::Copies,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub enum News {
    /// Share done, and what is being looked at.
    Step(f32, String),
    /// The look is kept to compare with one after a fix.
    Done(Box<Answer>, Option<Box<Look>>),
    Failed,
}

/// News of a run, with the number of that run, on its way to the window.
pub type Post = Arc<Mutex<VecDeque<(u32, News)>>>;

fn slow(stop: &AtomicBool, tell: &dyn Fn(News)) -> Option<News> {
    let Some(watch) = Watch::start() else {
        return Some(News::Failed);
    };
    // In a program of its own at normal speed. Windows holds Headroom back while its window is out of sight,
    // and a time taken in here would then make Calm look better than it is.
    let (send, task) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(time) = crate::trial::time_apart() {
            // Fails only if nobody waits for it any more.
            let _ = send.send(time);
        }
    });
    for second in 0..SECONDS {
        let left = SECONDS - second;
        let text = format!("Watching your laptop, {left} s left. Use it as you normally do.");
        tell(News::Step(second as f32 / SECONDS as f32, text));
        std::thread::sleep(Duration::from_secs(1));
        if stop.load(Ordering::Relaxed) {
            return None;
        }
    }
    let look = Look {
        // Without a time there is no before and after, which is better than a wrong one or an endless wait.
        task: task.recv_timeout(Duration::from_secs(5)).ok(),
        ..watch.finish()
    };
    Some(News::Done(Box::new(why_slow(&look)), Some(Box::new(look))))
}

fn online(stop: &AtomicBool, tell: &dyn Fn(News)) -> Option<Answer> {
    let step = std::cell::Cell::new(0.0);
    let way = headroom_win::way(WINDOWS_TEST, |text| {
        tell(News::Step(step.get(), text.into()));
        step.set(step.get() + 0.25);
        !stop.load(Ordering::Relaxed)
    })?;
    Some(internet::answer(&way))
}

/// `tell` hears each step. After `stop` is set nothing more is told.
pub fn run(kind: Kind, stop: &AtomicBool, tell: &dyn Fn(News)) {
    let news = match kind {
        Kind::Slow => slow(stop, tell),
        Kind::Internet => online(stop, tell).map(|a| News::Done(Box::new(a), None)),
        Kind::Class => online(stop, tell).map(|a| {
            let facts = class::Class {
                internet: Some(a),
                ..headroom_win::class_facts()
            };
            News::Done(Box::new(class::ready(&facts)), None)
        }),
        Kind::Sound => {
            tell(News::Step(0.3, "Looking where the sound goes".into()));
            let facts = headroom_win::sound_facts(crate::keeper::now());
            Some(News::Done(Box::new(parts::no_sound(&facts)), None))
        }
        Kind::Talk => {
            let text = "Looking who may use them. Nothing is recorded";
            tell(News::Step(0.3, text.into()));
            let facts = headroom_win::talk_facts(crate::keeper::now());
            Some(News::Done(Box::new(parts::talk(&facts)), None))
        }
        Kind::Print => {
            tell(News::Step(0.3, "Asking the printers".into()));
            let facts = headroom_win::printing_facts();
            Some(News::Done(Box::new(parts::printing(&facts)), None))
        }
        Kind::Bluetooth => {
            tell(News::Step(
                0.3,
                "Asking which devices are paired. Nothing is searched".into(),
            ));
            let facts = headroom_win::wireless_facts();
            Some(News::Done(Box::new(plugs::wireless(&facts)), None))
        }
        Kind::Usb => {
            tell(News::Step(0.3, "Looking what is plugged in".into()));
            let facts = headroom_win::plugged_facts();
            Some(News::Done(Box::new(plugs::plugged(&facts)), None))
        }
        Kind::Screens => {
            tell(News::Step(0.3, "Asking which screens are connected".into()));
            let all = headroom_win::displays();
            Some(News::Done(Box::new(plugs::screens(all.as_deref())), None))
        }
        Kind::Copies => {
            tell(News::Step(
                0.3,
                "Asking where your folders are kept. No file is opened".into(),
            ));
            let answer = copies::answer(&headroom_win::copies(), crate::keeper::now());
            Some(News::Done(Box::new(answer), None))
        }
        Kind::Leave => {
            tell(News::Step(0.3, "Looking what is still going on".into()));
            let facts =
                headroom_win::leave_facts(crate::keeper::now(), || !stop.load(Ordering::Relaxed));
            facts.map(|f| News::Done(Box::new(headroom_core::leave::can_close(&f)), None))
        }
    };
    if let Some(news) = news.filter(|_| !stop.load(Ordering::Relaxed)) {
        tell(news);
    }
}

pub fn place_button(place: Place) -> &'static str {
    match place {
        Place::Apps => "Open installed apps",
        Place::Backup => "Open Windows Backup",
        Place::Battery => "Open battery settings",
        Place::Bluetooth => "Open Bluetooth settings",
        Place::Camera => "Open camera settings",
        Place::Display => "Open display settings",
        Place::Flight => "Open flight mode",
        Place::Microphone => "Open microphone settings",
        Place::Network => "Open network settings",
        Place::Notifications => "Open notification settings",
        Place::Power => "Open power settings",
        Place::Printers => "Open printer settings",
        Place::Security => "Open Windows Security",
        Place::SignIn => "Open the sign-in page",
        Place::Sound => "Open sound settings",
        Place::Startup => "Open startup apps",
        Place::Storage => "Open storage settings",
        Place::Update => "Open Windows Update",
    }
}

/// The words on the button. Empty means no button.
pub fn button(action: &Action) -> String {
    match action {
        Action::Nothing => String::new(),
        Action::Calm(app) => format!("Slow {} down", headroom_core::diagnose::plain(app)),
        Action::SoundOn => "Turn the sound on".into(),
        Action::AppSound(_) => "Turn its sound on".into(),
        Action::MicrophoneOn => "Turn the microphone on".into(),
        Action::SeeApps => "See apps".into(),
        Action::CheckInternet => "Check my internet".into(),
        Action::Open(place) => place_button(*place).into(),
    }
}

/// Plain text for a message to someone who helps. No names of people, files or networks.
pub fn report(kind: Kind, answer: &Answer) -> String {
    let mut text = format!(
        "Headroom: {}\r\n{} ({})\r\n{}\r\n",
        kind.title(),
        answer.title,
        answer.sure.word(),
        answer.advice
    );
    for step in &answer.steps {
        // Headsets and printers are often named after people, and files say even more.
        if !matches!(kind, Kind::Slow | Kind::Internet | Kind::Class) {
            text += &format!("- {}: {}\r\n", step.name, step.word);
            continue;
        }
        text += &format!("- {}: {}. {}\r\n", step.name, step.word, step.detail);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_no_device() {
        let device = parts::Device {
            name: "Sample's earbuds".into(),
            volume: Some(0.5),
            screen: true,
            ..parts::Device::default()
        };
        let answer = parts::no_sound(&parts::Sound {
            device: Some(Some(device)),
            ..parts::Sound::default()
        });
        assert!(answer.steps.iter().any(|s| s.detail.contains("Sample")));
        assert!(!report(Kind::Sound, &answer).contains("Sample"));
    }

    #[test]
    fn checks_belong_to_real_problems() {
        let named = headroom_core::topics::find("")
            .iter()
            .filter(|t| Kind::for_topic(t.title).is_some())
            .count();
        assert_eq!(named, 10);
    }

    #[test]
    fn stopping_a_check_tells_nothing_more() {
        let stop = AtomicBool::new(true);
        for kind in Kind::ALL {
            run(kind, &stop, &|news| {
                assert!(matches!(news, News::Step(..)), "{kind:?}");
            });
        }
    }
}
