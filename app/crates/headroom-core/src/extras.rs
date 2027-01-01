//! Apps that come with Windows and that many people never open. Only these may be removed here. The Microsoft
//! Store gives each of them to everybody, so it can come back (asked on 31 December 2026; People, Maps, Tips, Cortana, Skype,
//! Teams, Dev Home and Edge Game Assist did not pass). Left out on purpose: whatever another app or Windows needs, such as the Store,
//! picture formats and the sign-in for games, and apps in which people keep their only copy of something, such as notes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extra {
    /// How Windows calls the family of the package.
    pub family: &'static str,
    pub name: &'static str,
    /// What it is, and what is gone without it.
    pub detail: &'static str,
}

pub fn extras() -> impl Iterator<Item = Extra> {
    { include_str!("extras.txt").lines() }
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.splitn(3, '|');
            Some(Extra {
                family: parts.next()?,
                name: parts.next()?,
                detail: parts.next()?,
            })
        })
}

/// Only a family of the list. Any other text is refused.
pub fn extra(family: &str) -> Option<Extra> {
    extras().find(|e| e.family == family)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_list_is_whole_and_names_nothing_that_others_need() {
        let all: Vec<Extra> = extras().collect();
        let lines = include_str!("extras.txt").lines();
        assert_eq!(all.len(), lines.filter(|l| !l.starts_with('#')).count());
        assert!(all.len() >= 15, "{}", all.len());
        let mut seen = HashSet::new();
        for one in &all {
            assert!(seen.insert(one.family) && seen.insert(one.name), "{one:?}");
            assert!(one.detail.ends_with('.'), "{one:?}");
            let (name, maker) = one.family.rsplit_once('_').expect("a family");
            let fine = |c: char| c.is_ascii_alphanumeric() || c == '.';
            assert!(name.chars().all(fine) && maker.len() == 13, "{one:?}");
            let small = name.to_lowercase();
            for never in [
                "store",
                "extension",
                "runtime",
                "framework",
                "identity",
                "gamingservices",
                "stickynotes",
                "photos",
                "notepad",
                "calculator",
                "camera",
                "terminal",
                "security",
                "edge.stable",
            ] {
                assert!(!small.contains(never), "{one:?}");
            }
        }
        assert_eq!(
            extra("Microsoft.Copilot_8wekyb3d8bbwe").map(|e| e.name),
            Some("Copilot")
        );
        assert_eq!(extra("Microsoft.WindowsStore_8wekyb3d8bbwe"), None);
    }
}
