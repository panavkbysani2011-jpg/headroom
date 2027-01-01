//! What became larger or smaller since an earlier look at the same drive.

use std::collections::HashMap;

/// Less than this is everyday noise.
const LEAST: u64 = 100 << 20;
/// More lines than this nobody reads.
const MOST: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The way to the folder, with `\` between the names.
    pub place: String,
    pub before: u64,
    pub now: u64,
}

impl Change {
    pub fn grew(&self) -> bool {
        self.now > self.before
    }

    pub fn by(&self) -> u64 {
        self.now.abs_diff(self.before)
    }
}

/// The folders that changed by themselves, largest change first. If one folder inside explains nearly all of it, only
/// that one is named: "Videos" says more than "your user folder".
pub fn changes(before: &[(String, u64)], now: &[(String, u64)]) -> Vec<Change> {
    let old: HashMap<&str, u64> = before.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let new: HashMap<&str, u64> = now.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    // A folder that is only in one of the two lists was made, removed, or was too small to be written down.
    let all = now.iter().chain(before).map(|(p, _)| p.as_str());
    let mut list: Vec<Change> = Vec::new();
    for place in all {
        let (was, is) = (old.get(place).copied(), new.get(place).copied());
        let change = Change {
            place: place.into(),
            before: was.unwrap_or(0),
            now: is.unwrap_or(0),
        };
        if change.by() >= LEAST && !list.iter().any(|c| c.place == place) {
            list.push(change);
        }
    }
    let explained = |outer: &Change| {
        let inside = format!(r"{}\", outer.place);
        list.iter().any(|c| {
            c.place.starts_with(&inside) && c.grew() == outer.grew() && c.by() * 5 >= outer.by() * 4
        })
    };
    let keep: Vec<bool> = list.iter().map(|c| !explained(c)).collect();
    let mut keep = keep.iter();
    list.retain(|_| keep.next() == Some(&true));
    list.sort_by_key(|c| std::cmp::Reverse(c.by()));
    list.truncate(MOST);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    fn sizes(list: &[(&str, u64)]) -> Vec<(String, u64)> {
        list.iter().map(|(p, s)| (p.to_string(), *s)).collect()
    }

    #[test]
    fn the_folder_that_explains_it_is_named_and_not_the_one_around_it() {
        let before = sizes(&[("Users", 50 * GIB), (r"Users\Videos", 10 * GIB)]);
        let now = sizes(&[("Users", 60 * GIB), (r"Users\Videos", 19 * GIB)]);
        let list = changes(&before, &now);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].place, r"Users\Videos");
        assert!(list[0].grew() && list[0].by() == 9 * GIB);
    }

    #[test]
    fn small_changes_are_noise_and_new_folders_count() {
        let before = sizes(&[("A", GIB), ("Gone", 3 * GIB)]);
        let now = sizes(&[("A", GIB + (20 << 20)), ("New", 2 * GIB)]);
        let list = changes(&before, &now);
        let names: Vec<&str> = list.iter().map(|c| c.place.as_str()).collect();
        assert_eq!(names, ["Gone", "New"], "largest first");
        assert!(!list[0].grew());
        assert!(changes(&now, &now).is_empty());
    }

    #[test]
    fn both_are_named_if_the_one_inside_explains_only_a_part() {
        let before = sizes(&[("Users", 10 * GIB), (r"Users\A", GIB)]);
        let now = sizes(&[("Users", 20 * GIB), (r"Users\A", 3 * GIB)]);
        assert_eq!(changes(&before, &now).len(), 2);
    }
}
