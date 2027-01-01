//! "Is everything ready?": what can go wrong in an online lesson or exam, looked at before it starts.

use crate::{
    checkup::{Battery, Level},
    diagnose::{Action, Answer, Place, Step, Sure},
    size_text,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Microphone {
    Ready,
    /// There is one, but Windows does not let apps use it.
    Blocked,
    Missing,
}

#[derive(Clone, Debug, Default)]
pub struct Class {
    /// Outer None: Windows gave no answer. Inner None: a computer without a battery.
    pub battery: Option<Option<Battery>>,
    /// The answer of the internet check.
    pub internet: Option<Answer>,
    pub microphone: Option<Microphone>,
    pub space: Option<(String, u64, u64)>,
    /// Windows wants to restart to finish an update.
    pub restart: Option<bool>,
}

const LESSON_MINUTES: u32 = 90;

pub fn ready(class: &Class) -> Answer {
    use Level::{Danger, Good, Unknown, Warning};
    let mut steps = Vec::new();
    let mut fixes: Vec<(Level, &str, Action)> = Vec::new();
    let mut add = |name, level, word, detail: String, fix, action| {
        steps.push(Step {
            name,
            level,
            word,
            detail,
        });
        if matches!(level, Warning | Danger) {
            fixes.push((level, fix, action));
        }
    };
    let none = || "Windows gave no answer".to_string();

    match &class.internet {
        None => add(
            "Internet",
            Unknown,
            "Not checked",
            none(),
            "",
            Action::Nothing,
        ),
        Some(a) if a.sure == Sure::NotSure => add(
            "Internet",
            Unknown,
            "Not sure",
            a.title.clone(),
            "",
            Action::Nothing,
        ),
        Some(a) => add(
            "Internet",
            a.level,
            if a.level == Good {
                "Works"
            } else {
                "Look at this"
            },
            a.title.clone(),
            "Check the internet.",
            Action::CheckInternet,
        ),
    }
    match &class.battery {
        None => add(
            "Battery",
            Unknown,
            "Not checked",
            none(),
            "",
            Action::Nothing,
        ),
        Some(None) => add(
            "Battery",
            Good,
            "Not needed",
            "This computer runs on mains power".into(),
            "",
            Action::Nothing,
        ),
        Some(Some(b)) if b.plugged => add(
            "Battery",
            Good,
            "Plugged in",
            format!("{}%", b.percent),
            "",
            Action::Nothing,
        ),
        Some(Some(b)) => {
            let minutes = b.seconds_left.map(|s| s / 60);
            let short = minutes.is_some_and(|m| m < LESSON_MINUTES) || b.percent < 40;
            let left = minutes.map(|m| format!(", about {m} minutes left"));
            add(
                "Battery",
                if b.percent < 20 {
                    Danger
                } else if short {
                    Warning
                } else {
                    Good
                },
                if short { "May run out" } else { "Will last" },
                format!("{}%{}", b.percent, left.unwrap_or_default()),
                "Plug the laptop in.",
                Action::Nothing,
            );
        }
    }
    match class.microphone {
        None => add(
            "Microphone",
            Unknown,
            "Not checked",
            none(),
            "",
            Action::Nothing,
        ),
        Some(Microphone::Ready) => add(
            "Microphone",
            Good,
            "Ready",
            "Found, and apps may use it. Headroom did not listen".into(),
            "",
            Action::Nothing,
        ),
        Some(Microphone::Blocked) => add(
            "Microphone",
            Danger,
            "Turned off",
            "Windows does not let apps use it".into(),
            "Let apps use the microphone.",
            Action::Open(Place::Microphone),
        ),
        Some(Microphone::Missing) => add(
            "Microphone",
            Danger,
            "Not found",
            "Windows sees no microphone".into(),
            "Plug in a headset, or check the sound settings.",
            Action::Open(Place::Sound),
        ),
    }
    match class.restart {
        None => add(
            "Updates",
            Unknown,
            "Not checked",
            none(),
            "",
            Action::Nothing,
        ),
        Some(false) => add(
            "Updates",
            Good,
            "Nothing waiting",
            "No restart is asked for".into(),
            "",
            Action::Nothing,
        ),
        Some(true) => add(
            "Updates",
            Warning,
            "Wants a restart",
            "An update is waiting to finish".into(),
            "Restart now if there is time, not during the lesson.",
            Action::Open(Place::Update),
        ),
    }
    match &class.space {
        None => add(
            "Free space",
            Unknown,
            "Not checked",
            none(),
            "",
            Action::Nothing,
        ),
        Some((name, free, _)) => {
            let low = *free < 2 << 30;
            add(
                "Free space",
                if low { Danger } else { Good },
                if low { "Almost none" } else { "Enough" },
                format!("{name} has {} free", size_text(*free)),
                "Free some space, or a recording cannot be saved.",
                Action::Open(Place::Storage),
            );
        }
    }

    let unknown = steps.iter().filter(|s| s.level == Unknown).count();
    // The button belongs to the first fix, so the worst one comes first.
    fixes.sort_by_key(|(level, ..)| *level != Danger);
    let level = match (fixes.first(), unknown) {
        (Some((level, ..)), _) => *level,
        (None, 0) => Good,
        _ => Unknown,
    };
    let texts: Vec<&str> = fixes.iter().map(|(_, text, _)| *text).collect();
    let mut advice = texts.join(" ");
    if advice.is_empty() {
        advice = "Open the lesson a few minutes early and say hello to test the sound.".into();
    }
    if unknown > 0 {
        advice += " Something could not be checked, see the list.";
    }
    let title = match (fixes.len(), unknown) {
        (0, 0) => "Everything is ready".to_string(),
        (0, _) => "Probably ready, but not everything could be checked".into(),
        (1, _) => "One thing to do before class".into(),
        (n, _) => format!("{n} things to do before class"),
    };
    let action = fixes
        .into_iter()
        .map(|(_, _, action)| action)
        .find(|a| *a != Action::Nothing);
    Answer {
        title,
        sure: if unknown > 0 {
            Sure::Likely
        } else {
            Sure::Sure
        },
        level,
        advice,
        see: "",
        action: action.unwrap_or(Action::Nothing),
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internet::{self, Echo, Fetch, Way};

    fn good() -> Class {
        let way = Way {
            connected: Some(true),
            address: Some(true),
            router: Some(Echo {
                sent: 4,
                back: 4,
                time: 2.0,
            }),
            names: Some(true),
            page: Some(Fetch::Right(90.0)),
            direct: None,
        };
        Class {
            battery: Some(Some(Battery {
                percent: 90,
                seconds_left: Some(10_000),
                ..Default::default()
            })),
            internet: Some(internet::answer(&way)),
            microphone: Some(Microphone::Ready),
            space: Some(("C:".into(), 50 << 30, 200 << 30)),
            restart: Some(false),
        }
    }

    #[test]
    fn ready_only_when_everything_was_checked() {
        assert_eq!(ready(&good()).title, "Everything is ready");
        let unsure = ready(&Class {
            microphone: None,
            ..good()
        });
        assert!(unsure.title.starts_with("Probably ready"));
        assert_eq!(unsure.level, Level::Unknown);
        assert_eq!(ready(&Class::default()).level, Level::Unknown);
    }

    #[test]
    fn each_problem_is_found_and_the_worst_gets_the_button() {
        let low = Battery {
            percent: 80,
            seconds_left: Some(3000),
            ..Default::default()
        };
        let one = ready(&Class {
            battery: Some(Some(low)),
            ..good()
        });
        assert_eq!(one.title, "One thing to do before class");
        assert!(one.advice.contains("Plug the laptop in"));
        let two = ready(&Class {
            restart: Some(true),
            microphone: Some(Microphone::Blocked),
            ..good()
        });
        assert_eq!(two.title, "2 things to do before class");
        assert_eq!(two.action, Action::Open(Place::Microphone));
        assert_eq!(two.level, Level::Danger);
        let offline = ready(&Class {
            internet: Some(internet::answer(&Way {
                connected: Some(false),
                ..Default::default()
            })),
            ..good()
        });
        assert_eq!(offline.action, Action::CheckInternet);
    }
}
