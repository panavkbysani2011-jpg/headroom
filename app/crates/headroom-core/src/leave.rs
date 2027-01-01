//! "Can I close it now?": what would be cut off if the laptop were closed or shut down at this moment.

use crate::{
    checkup::{Battery, Level},
    diagnose::{Action, Answer, Place, Step, Sure, plain},
};

/// A tenth of one processor, and a megabyte a second. Less is no job that somebody waits for.
const WORKS: (f64, f64) = (0.1, 1e6);

/// How much one app did during the look.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub app: String,
    /// Processors in use, and bytes a second read and written.
    pub processors: f64,
    pub bytes: f64,
}

impl Work {
    pub fn counts(&self) -> bool {
        self.processors >= WORKS.0 || self.bytes >= WORKS.1
    }
}

/// Outer `None`: could not be read.
#[derive(Clone, Debug, Default)]
pub struct Leave {
    pub work: Option<Vec<Work>>,
    /// Apps that told Windows they must not be ended now, with their reason.
    pub holding: Option<Vec<(String, String)>>,
    /// Names of files in Downloads that are not complete.
    pub coming: Option<Vec<String>>,
    /// Apps that use the microphone or camera.
    pub calls: Vec<String>,
    /// Documents that were changed today in a folder that gets emptied.
    pub loose: Option<Vec<String>>,
    /// Sticks and memory cards.
    pub sticks: Option<Vec<char>>,
    /// Inner `None`: a computer without a battery.
    pub battery: Option<Option<Battery>>,
}

fn named(apps: &[String]) -> Vec<String> {
    apps.iter().map(|app| plain(app)).collect()
}

/// "a, b and 3 more"
fn some(names: &[String]) -> String {
    let first = names.iter().take(2).cloned().collect::<Vec<_>>();
    match names.len() {
        0..=2 => first.join(" and "),
        n => format!("{} and {} more", first.join(", "), n - 2),
    }
}

pub fn can_close(leave: &Leave) -> Answer {
    use Level::{Danger, Good, Unknown, Warning};
    let mut steps = Vec::new();
    let mut advice: Vec<(Level, String, Action)> = Vec::new();
    let mut add = |name, level, word, detail: String, todo: String, action| {
        steps.push(Step {
            name,
            level,
            word,
            detail,
        });
        if matches!(level, Warning | Danger) {
            advice.push((level, todo, action));
        }
    };
    let unknown = || "Windows gave no answer".to_string();
    let no = String::new;

    if !leave.calls.is_empty() {
        let who = some(&named(&leave.calls));
        add(
            "Call",
            Danger,
            "Going on",
            format!("{who} uses the microphone or the camera"),
            format!("End the call in {who} first."),
            Action::Nothing,
        );
    }
    match &leave.holding {
        None => add(
            "Asked to wait",
            Unknown,
            "Not checked",
            unknown(),
            no(),
            Action::Nothing,
        ),
        Some(list) if list.is_empty() => add(
            "Asked to wait",
            Good,
            "Nobody",
            "No app told Windows that it must not be ended now".into(),
            no(),
            Action::Nothing,
        ),
        Some(list) => {
            let text = list.iter().take(3).map(|(app, why)| match why.trim() {
                "" => plain(app),
                why => format!("{}: {why}", plain(app)),
            });
            let names: Vec<String> = list.iter().map(|(app, _)| plain(app)).collect();
            add(
                "Asked to wait",
                Danger,
                "Yes",
                text.collect::<Vec<_>>().join(". "),
                format!("Look at {} first.", some(&names)),
                Action::Nothing,
            );
        }
    }
    match &leave.coming {
        None => add(
            "Downloads",
            Unknown,
            "Not checked",
            unknown(),
            no(),
            Action::Nothing,
        ),
        Some(files) if files.is_empty() => add(
            "Downloads",
            Good,
            "None running",
            "No unfinished file grew in Downloads".into(),
            no(),
            Action::Nothing,
        ),
        Some(files) => add(
            "Downloads",
            Warning,
            "Not finished",
            some(files),
            "Wait for the download, or start it again later.".into(),
            Action::Nothing,
        ),
    }
    match &leave.work {
        None => add(
            "Apps at work",
            Unknown,
            "Not checked",
            unknown(),
            no(),
            Action::Nothing,
        ),
        Some(work) => {
            let names: Vec<String> = work
                .iter()
                .filter(|w| w.counts())
                .map(|w| plain(&w.app))
                .collect();
            if names.is_empty() {
                add(
                    "Apps at work",
                    Good,
                    "None",
                    "Every app only waits".into(),
                    no(),
                    Action::Nothing,
                );
            } else {
                add(
                    "Apps at work",
                    Warning,
                    "Busy",
                    some(&names),
                    format!("Let {} finish, if you are waiting for it.", some(&names)),
                    Action::SeeApps,
                );
            }
        }
    }
    match &leave.loose {
        None => add("Loose copies", Unknown, "Not checked", unknown(), no(), Action::Nothing),
        Some(files) if files.is_empty() => add(
            "Loose copies",
            Good,
            "None",
            "No document was changed today in a folder that gets emptied".into(),
            no(),
            Action::Nothing,
        ),
        Some(files) => add(
            "Loose copies",
            Danger,
            "Save them again",
            format!(
                "{} was changed in a folder for temporary files. That happens when a file is opened straight from a mail or a ZIP",
                some(files)
            ),
            "Open the document and use Save as, into Documents. The folder it is in now gets emptied.".into(),
            Action::Nothing,
        ),
    }
    if let Some(sticks) = leave.sticks.as_ref().filter(|s| !s.is_empty()) {
        let names: Vec<String> = sticks.iter().map(|s| format!("{s}:")).collect();
        add(
            "USB stick or card",
            Warning,
            "Still in",
            some(&names),
            "Take the stick with you.".into(),
            Action::Nothing,
        );
    }
    match &leave.battery {
        None => add(
            "Battery",
            Unknown,
            "Not checked",
            unknown(),
            no(),
            Action::Nothing,
        ),
        Some(None) => {}
        Some(Some(b)) => {
            let low = b.percent < 20;
            add(
                "Battery",
                if low { Warning } else { Good },
                if low { "Low" } else { "Enough" },
                format!("{}%", b.percent),
                "Plug it in, or it may be empty when you need it.".into(),
                Action::Open(Place::Battery),
            );
        }
    }

    // The worst comes first.
    advice.sort_by_key(|(level, ..)| *level != Danger);
    let missing = steps.iter().any(|s| s.level == Unknown);
    let level = advice
        .first()
        .map_or(if missing { Unknown } else { Good }, |(level, ..)| *level);
    let title = match (level, advice.len()) {
        (Good, _) => "Yes, nothing is going on".to_string(),
        (Unknown, _) => "Probably yes, but not everything could be checked".into(),
        (Danger, _) => "Better not yet".into(),
        (_, 1) => "Yes, but look at one thing first".into(),
        (_, n) => format!("Yes, but look at {n} things first"),
    };
    let mut text: Vec<String> = advice.iter().map(|(_, todo, _)| todo.clone()).collect();
    // Said every time, because a "yes" would otherwise promise too much.
    text.push("Headroom cannot see whether a document is saved, or whether a cloud app has sent everything.".into());
    let action = advice
        .into_iter()
        .map(|(_, _, action)| action)
        .find(|a| *a != Action::Nothing);
    Answer {
        title,
        sure: Sure::Likely,
        level,
        advice: text.join(" "),
        see: "",
        action: action.unwrap_or(Action::Nothing),
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Leave {
        Leave {
            work: Some(vec![Work {
                app: "music".into(),
                processors: 0.02,
                bytes: 5e4,
            }]),
            holding: Some(vec![]),
            coming: Some(vec![]),
            calls: vec![],
            loose: Some(vec![]),
            sticks: Some(vec![]),
            battery: Some(Some(Battery {
                percent: 80,
                ..Default::default()
            })),
        }
    }

    #[test]
    fn a_quiet_laptop_may_be_closed() {
        let answer = can_close(&quiet());
        assert_eq!(answer.level, Level::Good);
        assert_eq!(answer.title, "Yes, nothing is going on");
        assert!(
            answer
                .advice
                .contains("cannot see whether a document is saved")
        );
    }

    #[test]
    fn the_worst_is_said_first() {
        let mut leave = quiet();
        leave.sticks = Some(vec!['E']);
        let answer = can_close(&leave);
        assert_eq!(answer.title, "Yes, but look at one thing first");
        leave.loose = Some(vec!["report.docx".into()]);
        leave.holding = Some(vec![("editor".into(), "Saving the film".into())]);
        let answer = can_close(&leave);
        assert_eq!(answer.level, Level::Danger);
        assert!(answer.advice.starts_with("Look at Editor first."));
        let step = &answer.steps[0];
        assert_eq!(
            (step.name, step.detail.as_str()),
            ("Asked to wait", "Editor: Saving the film")
        );
    }

    #[test]
    fn work_and_downloads_are_named() {
        let mut leave = quiet();
        leave.work = Some(
            ["a", "b", "c"]
                .map(|app| Work {
                    app: app.into(),
                    processors: 1.0,
                    bytes: 0.0,
                })
                .to_vec(),
        );
        leave.coming = Some(vec!["film.mp4".into()]);
        let answer = can_close(&leave);
        assert_eq!(answer.title, "Yes, but look at 2 things first");
        assert!(answer.steps.iter().any(|s| s.detail == "A, B and 1 more"));
        assert_eq!(answer.action, Action::SeeApps);
    }

    #[test]
    fn what_is_not_known_is_no_yes() {
        let answer = can_close(&Leave::default());
        assert_eq!(answer.level, Level::Unknown);
        assert!(answer.title.starts_with("Probably"));
    }
}
