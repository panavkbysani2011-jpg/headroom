//! Whether the files of a person exist anywhere else than on this laptop.

use crate::{
    checkup::Level,
    diagnose::{Action, Answer, Place},
    parts::{Found, NO_ANSWER, names},
};
use Level::{Good, Unknown, Warning};

const DAY: u64 = 86_400;
/// Older than this, a copy no longer has the work of these weeks.
const OLD: u64 = 14;

/// One of the folders that Windows gives every person.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub name: &'static str,
    /// The cloud that keeps this folder, if one does.
    pub cloud: Option<String>,
    /// Nothing is in it, so nothing can be lost.
    pub empty: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copies {
    /// `None` if Windows did not say where the folders are.
    pub folders: Option<Vec<Folder>>,
    /// Up to when File History of Windows has copied, in seconds since 1970. `None` if it was never set up.
    pub history: Option<u64>,
}

/// Whether every folder with files in it has a second place. `None` if Windows did not say.
pub fn all_kept(copies: &Copies, now: u64) -> Option<bool> {
    let fresh = { copies.history }.is_some_and(|at| now.saturating_sub(at) / DAY <= OLD);
    let folders = copies.folders.as_ref()?;
    Some({ folders.iter() }.all(|f| f.empty || fresh || f.cloud.is_some()))
}

/// The name of the cloud from the entry it makes in Windows: "OneDrive!S-1-5-21-1!Personal" is "OneDrive".
pub fn cloud_name(entry: &str) -> String {
    let name = entry.split('!').next().unwrap_or(entry).trim();
    if name.is_empty() {
        "a cloud".into()
    } else {
        name.into()
    }
}

/// `folder` lies in `root` or is the same. Small and large letters are the same for Windows.
pub fn inside(folder: &str, root: &str) -> bool {
    let clean = |text: &str| text.trim_end_matches('\\').to_lowercase();
    let (folder, root) = (clean(folder), clean(root));
    !root.is_empty()
        && folder
            .strip_prefix(&root)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

pub fn answer(copies: &Copies, now: u64) -> Answer {
    let mut found = Found::new();
    let Some(folders) = &copies.folders else {
        found.step("Your folders", Unknown, "Not checked", NO_ANSWER);
        return found.answer(
            (
                "Windows did not say where your files are",
                "Try it again later.",
            ),
            "Settings, Accounts, Windows Backup",
            Place::Backup,
        );
    };
    let days = copies.history.map(|at| now.saturating_sub(at) / DAY);
    let kept = days.is_some_and(|d| d <= OLD);
    let mut alone = Vec::new();
    for folder in folders {
        let (level, word, detail) = match &folder.cloud {
            _ if folder.empty => (Good, "Empty", "Nothing is in it".to_string()),
            Some(cloud) => (Good, "In the cloud", format!("Kept by {cloud}")),
            None if kept => (Good, "Copied", "File History of Windows copies it".into()),
            None => {
                alone.push(folder.name.to_string());
                (Warning, "Only here", "No cloud and no File History".into())
            }
        };
        found.step(folder.name, level, word, &detail);
    }
    if !alone.is_empty() {
        // No matter how many: one drive that fails takes all of them.
        found.because(
            &format!("Only on this laptop: {}", names(&alone)),
            "If the drive breaks or the laptop is lost, these files are gone. Copy what you cannot replace to a USB drive today, or let Windows Backup keep the folders in the cloud. Headroom cannot see copies that you made by hand.",
            Action::Open(Place::Backup),
        );
    }
    match days {
        Some(d) if d > OLD => {
            let text = format!("The last copy was made {d} days ago");
            found.step("File History", Warning, "Old", &text);
            found.because(
                "File History has stopped copying",
                "It copies to another drive, and that one is probably not plugged in. Plug it in and leave it there for an hour.",
                Action::Nothing,
            );
        }
        Some(0) => found.step("File History", Good, "On", "The last copy is from today"),
        Some(d) => {
            let days = if d == 1 {
                "1 day".into()
            } else {
                format!("{d} days")
            };
            found.step(
                "File History",
                Good,
                "On",
                &format!("The last copy is {days} old"),
            );
        }
        None => {}
    }
    found.answer(
        (
            "Your files are kept in a second place",
            "Look now and then whether you can really open them there. A cloud also deletes what you delete, so keep the most important files on a USB drive as well.",
        ),
        "Settings, Accounts, Windows Backup",
        Place::Backup,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn folder(name: &'static str, cloud: Option<&str>) -> Folder {
        Folder {
            name,
            cloud: cloud.map(Into::into),
            empty: false,
        }
    }

    fn copies(folders: Vec<Folder>, history: Option<u64>) -> Copies {
        Copies {
            folders: Some(folders),
            history,
        }
    }

    #[test]
    fn folders_without_a_copy_are_named() {
        let all = vec![
            folder("Desktop", Some("Sample cloud")),
            folder("Documents", None),
        ];
        let answer = answer(&copies(all, None), NOW);
        assert_eq!(answer.title, "Only on this laptop: Documents");
        assert_eq!(answer.steps[0].word, "In the cloud");
        assert_eq!(answer.action, Action::Open(Place::Backup));
    }

    #[test]
    fn an_empty_folder_is_no_worry() {
        let mut one = folder("Pictures", None);
        one.empty = true;
        let answer = answer(&copies(vec![one], None), NOW);
        assert_eq!(answer.title, "Your files are kept in a second place");
        assert_eq!(all_kept(&Copies::default(), NOW), None);
        assert_eq!(
            all_kept(&copies(vec![folder("Desktop", None)], None), NOW),
            Some(false)
        );
    }

    #[test]
    fn file_history_counts_only_while_it_still_copies() {
        let all = || vec![folder("Documents", None)];
        let fresh = answer(&copies(all(), Some(NOW - DAY)), NOW);
        assert_eq!(fresh.steps[0].word, "Copied");
        assert!(fresh.steps[1].detail.contains("1 day old"));
        let old = answer(&copies(all(), Some(NOW - 60 * DAY)), NOW);
        assert_eq!(old.title, "Only on this laptop: Documents");
        assert_eq!(old.steps[1].word, "Old");
        let covered = copies(
            vec![folder("Documents", Some("Sample cloud"))],
            Some(NOW - 60 * DAY),
        );
        assert_eq!(
            answer(&covered, NOW).title,
            "File History has stopped copying"
        );
    }

    #[test]
    fn no_answer_is_never_called_safe() {
        let blind = answer(&Copies::default(), NOW);
        assert!(blind.steps.iter().all(|s| s.level == Unknown));
        assert!(!blind.title.contains("second place"));
    }

    #[test]
    fn a_folder_belongs_to_a_cloud_only_if_it_lies_in_it() {
        assert!(inside(
            r"C:\Sample\OneDrive\Desktop",
            r"c:\sample\onedrive\"
        ));
        assert!(inside(r"C:\Sample\Box", r"C:\Sample\Box"));
        assert!(!inside(r"C:\Sample\OneDrive old\a", r"C:\Sample\OneDrive"));
        assert!(!inside(r"C:\Sample", ""));
        assert_eq!(cloud_name("OneDrive!S-1-5-21-1!Personal"), "OneDrive");
        assert_eq!(cloud_name("!x"), "a cloud");
    }
}
