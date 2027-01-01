//! Which apps Headroom may touch. When something is not known, the answer is no.

use crate::play;
use std::{collections::BTreeSet, sync::RwLock};

/// What Windows says about one running part of an app. `None` means Windows did not answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub pid: u32,
    /// When it started, in Windows' own ticks. With the number, this names one process for ever.
    pub started: u64,
    /// The file name in small letters, without ".exe".
    pub app: String,
    pub own: bool,
    pub same_user: Option<bool>,
    pub inside_windows: Option<bool>,
    /// Windows stops if it ends.
    pub critical: Option<bool>,
    /// Windows shields it, as it does for antivirus software.
    pub shielded: Option<bool>,
}

/// What is happening on the laptop right now.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    pub running: Vec<String>,
    pub front: Option<String>,
    /// Process numbers that play or record sound. `None` if Windows did not say.
    pub sound: Option<Vec<u32>>,
    /// Apps the person protected.
    pub protected: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    Gone,
    Own,
    Protected,
    Exam,
    Windows,
    OtherUser,
    Shielded,
    Front,
    Sound,
    Helper,
    Busy,
    Guarded,
    Serves,
    NotKnown,
}

impl Refusal {
    /// Ends the sentence "Headroom left this app alone, because ...".
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::Gone => "it is not running any more",
            Refusal::Own => "it is Headroom itself",
            Refusal::Protected => "you protected it",
            Refusal::Exam => "exam or anti-cheat software is running",
            Refusal::Windows => "it is part of Windows",
            Refusal::OtherUser => "it runs for another user or as administrator",
            Refusal::Shielded => "Windows protects it",
            Refusal::Front => "you are using it",
            Refusal::Sound => "it is playing or recording sound",
            Refusal::Helper => "it helps someone read, see or type",
            Refusal::Busy => "it installs, updates or saves files",
            Refusal::Serves => "another app talks to it all the time",
            Refusal::Guarded => "this game watches what other programs do to it",
            Refusal::NotKnown => "Windows did not say enough about it",
        }
    }
}

/// These watch for changes to other programs. While one runs, Headroom changes nothing at all.
const EXAM: [&str; 7] = [
    "safeexambrowser",
    "safeexambrowser.client",
    "lockdownbrowser",
    "lockdownbrowseroem",
    "easyanticheat",
    "easyanticheat_eos",
    "beservice",
];
/// Screen readers, dictation and typing tools. The ones that come with Windows are inside its folder.
const HELPERS: [&str; 6] = [
    "nvda",
    "jfw",
    "zoomtext",
    "natspeak",
    "wispr flow",
    "autohotkey64",
];
const SAVERS: [&str; 5] = [
    "onedrive",
    "dropbox",
    "googledrivefs",
    "backblaze",
    "msiexec",
];
/// Programs without a window that another app talks to all the time, such as the language server of a code editor. Nobody
/// can open one to wake it, and the app loses its connection when it stands still.
const SERVERS: [&str; 8] = [
    "language_server",
    "language-server",
    "languageserver",
    "rust-analyzer",
    "clangd",
    "gopls",
    "pylsp",
    "tsserver",
];
/// Editors that work on their own for a long time while somebody looks at something else.
pub const WORKERS: [&str; 6] = ["antigravity", "claude", "code", "cursor", "windsurf", "zed"];
/// Seconds after the last look at one of them until Headroom may slow it down by itself.
const WORKS_ON: f64 = 1800.0;
const SETUP_WORDS: [&str; 4] = ["setup", "install", "update", "backup"];

/// Apps that Headroom may never touch, whatever the person does. Filled while it runs, so that no button is shown that
/// can only say no. It decides nothing: `check` looks again each time.
static NEVER: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Remembers whether this part can ever be touched.
pub fn look_at(part: &Part) {
    let silent = part.inside_windows.is_none() && part.same_user.is_none();
    let never = part.own
        || silent
        || part.inside_windows == Some(true)
        || part.critical == Some(true)
        || part.shielded == Some(true)
        || part.same_user == Some(false)
        || play::guarded(&part.app)
        || serves(&part.app);
    if let Some(mut all) = NEVER.write().ok().filter(|_| never) {
        all.insert(part.app.clone());
    }
}

/// All of them, by their plain names.
pub fn all_untouchable() -> Vec<String> {
    NEVER
        .read()
        .map(|all| all.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn untouchable(app: &str) -> bool {
    NEVER.read().is_ok_and(|all| all.contains(app))
}

/// It helps somebody read, see or type.
pub fn helps(app: &str) -> bool {
    HELPERS.contains(&app)
}

/// Another app talks to it all the time.
pub fn serves(app: &str) -> bool {
    SERVERS.iter().any(|word| app.contains(word))
}

/// It may still be working for the person, who looked at it `away` seconds ago.
pub fn works_on(app: &str, away: f64) -> bool {
    WORKERS.contains(&app) && away < WORKS_ON
}

pub fn standing_down(running: &[String]) -> bool {
    running.iter().any(|app| EXAM.contains(&app.as_str()))
}

/// May the person let Headroom ask this app to close? Fewer rules than for help, because the person decides and the
/// app itself still asks about unsaved work. Parts of Windows and other users stay out of reach.
pub fn may_close(parts: &[Part]) -> Result<(), Refusal> {
    if parts.is_empty() {
        return Err(Refusal::Gone);
    }
    for part in parts {
        if part.own {
            return Err(Refusal::Own);
        }
        if part.inside_windows == Some(true) || part.critical == Some(true) {
            return Err(Refusal::Windows);
        }
        if part.same_user == Some(false) {
            return Err(Refusal::OtherUser);
        }
        if part.inside_windows.is_none() || part.same_user.is_none() {
            return Err(Refusal::NotKnown);
        }
    }
    Ok(())
}

/// Says no if any part of the app must be left alone. An app is one thing to the person using it.
pub fn check(parts: &[Part], moment: &Moment) -> Result<(), Refusal> {
    let Some(first) = parts.first() else {
        return Err(Refusal::Gone);
    };
    let app = first.app.as_str();
    if standing_down(&moment.running) {
        return Err(Refusal::Exam);
    }
    for part in parts {
        if part.own {
            return Err(Refusal::Own);
        }
        let facts = [
            (part.inside_windows, Refusal::Windows),
            (part.critical, Refusal::Windows),
            (part.same_user.map(|same| !same), Refusal::OtherUser),
            (part.shielded, Refusal::Shielded),
        ];
        if let Some((_, refusal)) = facts.iter().find(|(bad, _)| *bad == Some(true)) {
            return Err(*refusal);
        }
        if part.started == 0 || facts.iter().any(|(bad, _)| bad.is_none()) {
            return Err(Refusal::NotKnown);
        }
    }
    if moment.protected.iter().any(|name| name == app) {
        return Err(Refusal::Protected);
    }
    if HELPERS.contains(&app) {
        return Err(Refusal::Helper);
    }
    if SAVERS.contains(&app) || SETUP_WORDS.iter().any(|word| app.contains(word)) {
        return Err(Refusal::Busy);
    }
    if play::guarded(app) {
        return Err(Refusal::Guarded);
    }
    if serves(app) {
        return Err(Refusal::Serves);
    }
    if moment.front.as_deref() == Some(app) {
        return Err(Refusal::Front);
    }
    match &moment.sound {
        None => Err(Refusal::NotKnown),
        Some(pids) if parts.iter().any(|p| pids.contains(&p.pid)) => Err(Refusal::Sound),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(app: &str) -> Part {
        Part {
            pid: 50,
            started: 9,
            app: app.into(),
            own: false,
            same_user: Some(true),
            inside_windows: Some(false),
            critical: Some(false),
            shielded: Some(false),
        }
    }

    fn quiet() -> Moment {
        Moment {
            sound: Some(vec![]),
            ..Default::default()
        }
    }

    #[test]
    fn what_can_never_be_touched_is_known_beforehand() {
        let one = |app: &str| Part {
            pid: 1,
            started: 1,
            app: app.into(),
            own: false,
            same_user: Some(true),
            inside_windows: Some(false),
            critical: Some(false),
            shielded: Some(false),
        };
        look_at(&one("zz_mine"));
        assert!(!untouchable("zz_mine") && !untouchable("zz_never_seen"));
        let mut parts = [
            one("zz_1"),
            one("zz_2"),
            one("zz_3"),
            one("zz_4"),
            one("zz_5"),
        ];
        parts[0].inside_windows = Some(true);
        parts[1].same_user = Some(false);
        parts[2].shielded = Some(true);
        parts[3].critical = Some(true);
        (parts[4].inside_windows, parts[4].same_user) = (None, None);
        for part in &parts {
            look_at(part);
            assert!(untouchable(&part.app), "{part:?}");
            assert!(check(std::slice::from_ref(part), &Moment::default()).is_err());
        }
    }

    #[test]
    fn an_ordinary_app_may_be_calmed() {
        assert_eq!(check(&[part("notes")], &quiet()), Ok(()));
        assert_eq!(check(&[], &quiet()), Err(Refusal::Gone));
    }

    #[test]
    fn only_the_persons_own_apps_can_be_asked_to_close() {
        assert_eq!(may_close(&[part("notes")]), Ok(()));
        assert_eq!(may_close(&[]), Err(Refusal::Gone));
        let mut windows = part("explorer");
        windows.inside_windows = Some(true);
        assert_eq!(
            may_close(&[part("explorer"), windows]),
            Err(Refusal::Windows)
        );
        let mut other = part("notes");
        other.same_user = None;
        assert_eq!(may_close(&[other]), Err(Refusal::NotKnown));
        let mut own = part("headroom");
        own.own = true;
        assert_eq!(may_close(&[own]), Err(Refusal::Own));
    }

    #[test]
    fn one_part_that_must_be_left_alone_protects_the_whole_app() {
        type Edit = fn(&mut Part);
        let cases: [(Edit, Refusal); 10] = [
            (|p| p.own = true, Refusal::Own),
            (|p| p.inside_windows = Some(true), Refusal::Windows),
            (|p| p.critical = Some(true), Refusal::Windows),
            (|p| p.same_user = Some(false), Refusal::OtherUser),
            (|p| p.shielded = Some(true), Refusal::Shielded),
            (|p| p.inside_windows = None, Refusal::NotKnown),
            (|p| p.critical = None, Refusal::NotKnown),
            (|p| p.same_user = None, Refusal::NotKnown),
            (|p| p.shielded = None, Refusal::NotKnown),
            (|p| p.started = 0, Refusal::NotKnown),
        ];
        for (edit, refusal) in cases {
            let mut second = part("notes");
            edit(&mut second);
            assert_eq!(check(&[part("notes"), second], &quiet()), Err(refusal));
        }
    }

    #[test]
    fn what_someone_is_doing_is_never_disturbed() {
        let mut moment = quiet();
        moment.front = Some("notes".into());
        assert_eq!(check(&[part("notes")], &moment), Err(Refusal::Front));
        moment = quiet();
        moment.sound = Some(vec![50]);
        assert_eq!(check(&[part("notes")], &moment), Err(Refusal::Sound));
        moment.sound = None;
        assert_eq!(check(&[part("notes")], &moment), Err(Refusal::NotKnown));
        for exam in EXAM {
            let mut moment = quiet();
            moment.running = vec!["notes".into(), exam.into()];
            assert_eq!(check(&[part("notes")], &moment), Err(Refusal::Exam));
        }
        moment = quiet();
        moment.protected = vec!["notes".into()];
        assert_eq!(check(&[part("notes")], &moment), Err(Refusal::Protected));
        assert_eq!(check(&[part("nvda")], &quiet()), Err(Refusal::Helper));
        for app in [
            "language_server",
            "language_server_windows_x64",
            "rust-analyzer",
        ] {
            assert_eq!(check(&[part(app)], &quiet()), Err(Refusal::Serves), "{app}");
        }
        assert!(works_on("antigravity", 600.0) && !works_on("antigravity", 3600.0));
        assert!(!works_on("opera", 0.0) && !serves("code"));
        let game = [part("robloxplayerbeta")];
        assert_eq!(check(&game, &quiet()), Err(Refusal::Guarded));
        assert_eq!(may_close(&game), Ok(()), "the person may still close it");
        for app in ["onedrive", "game setup", "someupdater", "installer64"] {
            assert_eq!(check(&[part(app)], &quiet()), Err(Refusal::Busy), "{app}");
        }
    }
}
