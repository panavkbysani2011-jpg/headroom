//! Which old files Headroom may move out of the way. Everything it is not sure about stays.
//!
//! Nothing is deleted at once. Files go to Headroom's own holding folder first, and can be put back.

/// A file must be untouched for this long.
pub const DAYS_OLD: u64 = 7;
/// Files wait this many days on which Headroom ran before they are deleted.
pub const DAYS_HELD: u32 = 7;
const DAY: u64 = 86_400;

/// The only kinds that are ever moved. People save and open real work in the temporary folder without
/// knowing it, for example a document opened from an email. So a kind that is not here is left alone.
const KINDS: [&str; 13] = [
    "tmp", "temp", "log", "etl", "dmp", "mdmp", "hdmp", "wer", "cab", "msi", "msp", "exe", "dll",
];

/// What Windows says about one file. Times are seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    pub size: u64,
    pub written: u64,
    pub created: u64,
    pub folder: bool,
    /// A shortcut made by the file system, which can lead anywhere.
    pub link: bool,
    /// How many names this file has. More than one means that it also lives somewhere else.
    pub names: u32,
    /// Belongs to Windows, or its content is only in the cloud.
    pub special: bool,
    /// Drive and number: the same file keeps them when it is renamed.
    pub id: (u32, u64),
}

/// Why a file stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    New,
    Kind,
    Busy,
    Link,
    Changed,
    Refused,
}

impl Skip {
    pub const ALL: [Skip; 6] = [
        Skip::New,
        Skip::Kind,
        Skip::Busy,
        Skip::Link,
        Skip::Changed,
        Skip::Refused,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Skip::New => "used in the last 7 days, or beside something that was",
            Skip::Kind => "not a kind that is surely temporary",
            Skip::Busy => "in use right now",
            Skip::Link => "a link to somewhere else",
            Skip::Changed => "changed since you looked",
            Skip::Refused => "not allowed by Windows",
        }
    }
}

/// True if this moment is long enough ago. A time in the future is never old.
pub fn old(time: u64, now: u64) -> bool {
    now.checked_sub(time)
        .is_some_and(|age| age >= DAYS_OLD * DAY)
}

/// Asked while looking, and again with the file held open at the moment it is moved.
pub fn may(name: &str, facts: &Facts, now: u64) -> Result<(), Skip> {
    if facts.link || facts.names != 1 {
        return Err(Skip::Link);
    }
    if facts.folder || facts.special {
        return Err(Skip::Kind);
    }
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_lowercase());
    if !kind.is_some_and(|kind| KINDS.contains(&kind.as_str())) {
        return Err(Skip::Kind);
    }
    if !old(facts.written, now) || !old(facts.created, now) {
        return Err(Skip::New);
    }
    Ok(())
}

fn inside(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// True if a folder may be cleaned at all: strictly inside the app data of this person, and not above,
/// below or equal to a folder with personal files. The paths come from Windows with every link resolved.
pub fn root_ok(root: &str, app_data: &str, personal: &[String]) -> bool {
    let plain = |path: &str| path.trim_end_matches('\\').to_lowercase();
    let (root, app_data) = (plain(root), plain(app_data));
    // A drive on its own or an empty answer would contain everything.
    if app_data.matches('\\').count() < 2 || root.split('\\').any(|part| part == "..") {
        return false;
    }
    root != app_data
        && inside(&root, &app_data)
        && personal
            .iter()
            .map(|p| plain(p))
            .all(|p| !inside(&root, &p) && !inside(&p, &root))
}

/// "Left alone: 12 used in the last 7 days, 3 in use right now"
pub fn left_text(left: &[Skip]) -> String {
    let parts: Vec<String> = Skip::ALL
        .into_iter()
        .filter_map(|why| {
            let count = left.iter().filter(|l| **l == why).count();
            (count > 0).then(|| format!("{count} {}", why.words()))
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("Left alone: {}.", parts.join("; "))
    }
}

pub fn files_text(count: usize) -> String {
    if count == 1 {
        "1 file".into()
    } else {
        format!("{count} files")
    }
}

/// The days a file has waited. Each calendar day counts once, however far the clock jumps,
/// so a wrong clock cannot delete something early.
pub fn waited(days: u32, last: u64, now: u64) -> (u32, u64) {
    if now / DAY == last / DAY {
        (days, last)
    } else {
        (days + 1, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 100 * DAY;

    fn facts() -> Facts {
        Facts {
            size: 10,
            written: NOW - 8 * DAY,
            created: NOW - 8 * DAY,
            folder: false,
            link: false,
            names: 1,
            special: false,
            id: (1, 2),
        }
    }

    #[test]
    fn only_old_files_of_a_known_kind_may_go() {
        assert_eq!(may("setup.TMP", &facts(), NOW), Ok(()));
        for work in [
            "essay.docx",
            "photo.jpg",
            "notes.txt",
            "code.rs",
            "sums.xlsx",
            "film.mp4",
            "essay.tmp.docx",
            "no ending",
            "tmp",
            "log",
            "",
            ".",
            "archive.zip",
            "page.pdf",
            "essay.asd",
            "essay.wbk",
        ] {
            assert_eq!(may(work, &facts(), NOW), Err(Skip::Kind), "{work}");
        }
    }

    #[test]
    fn anything_doubtful_stays() {
        let check = |change: fn(&mut Facts)| {
            let mut facts = facts();
            change(&mut facts);
            may("a.tmp", &facts, NOW)
        };
        assert_eq!(check(|f| f.link = true), Err(Skip::Link));
        assert_eq!(check(|f| f.names = 2), Err(Skip::Link));
        assert_eq!(check(|f| f.names = 0), Err(Skip::Link));
        assert_eq!(check(|f| f.folder = true), Err(Skip::Kind));
        assert_eq!(check(|f| f.special = true), Err(Skip::Kind));
        assert_eq!(check(|f| f.written = NOW - 6 * DAY), Err(Skip::New));
        // Unpacked today, although the file inside is years old.
        assert_eq!(check(|f| f.created = NOW - 60), Err(Skip::New));
        assert_eq!(check(|f| f.written = NOW + 900 * DAY), Err(Skip::New));
    }

    #[test]
    fn folders_with_personal_files_can_never_be_cleaned() {
        let data = r"C:\Users\me\AppData\Local";
        let personal = [
            r"C:\Users\me\Documents",
            r"C:\Users\me\AppData\Local\Temp\Pictures",
            r"D:\School",
        ]
        .map(String::from);
        assert!(root_ok(
            r"c:\users\ME\appdata\local\CrashDumps\",
            data,
            &personal
        ));
        for bad in [
            "",
            r"\",
            r"C:\",
            "C:",
            r"C:\Users\me",
            data,
            r"C:\Users\me\AppData\Local\",
            r"C:\Users\me\AppData\LocalLow",
            r"C:\Users\me\AppData\Local2\Temp",
            r"C:\Users\me\Documents\Temp",
            r"D:\School",
            r"C:\Windows\Installer",
            r"C:\Users\me\AppData\Local\..\..\Documents",
            // Someone moved their pictures in here.
            r"C:\Users\me\AppData\Local\Temp",
        ] {
            assert!(!root_ok(bad, data, &personal), "{bad}");
        }
        for broken in ["", r"C:\", "C:", r"\"] {
            assert!(!root_ok(r"C:\Users\me\Desktop", broken, &[]), "{broken}");
        }
    }

    #[test]
    fn a_wrong_clock_counts_as_one_day() {
        let (days, last) = waited(0, NOW, NOW + 300 * DAY);
        assert_eq!(days, 1);
        assert_eq!(waited(days, last, last + 5), (1, last));
        assert_eq!(waited(days, last, NOW).0, 2, "back again");
    }

    #[test]
    fn what_stays_is_counted_by_reason() {
        assert_eq!(left_text(&[]), "");
        assert_eq!(
            left_text(&[Skip::Busy, Skip::New, Skip::Busy]),
            "Left alone: 1 used in the last 7 days, or beside something that was; 2 in use right now."
        );
        assert_eq!(files_text(1), "1 file");
    }
}
