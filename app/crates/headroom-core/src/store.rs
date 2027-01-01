//! Whether this Headroom came from the Microsoft Store. There it may not ask for administrator rights, the Store brings
//! newer versions, and nothing is shared before somebody switches it on.

use crate::commands::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static FROM_STORE: AtomicBool = AtomicBool::new(false);

/// Said once, when Headroom starts.
pub fn came_from_store(yes: bool) {
    FROM_STORE.store(yes, Ordering::Relaxed);
}

pub fn from_store() -> bool {
    FROM_STORE.load(Ordering::Relaxed)
}

/// Whether this Headroom may run the command.
pub fn may_run(command: &Command) -> bool {
    allowed(command, from_store())
}

fn allowed(command: &Command, store: bool) -> bool {
    !(store && command.admin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn the_store_version_never_needs_an_administrator() {
        assert!(!from_store(), "the usual case");
        assert!(COMMANDS.iter().all(|c| allowed(c, false)));
        let left = COMMANDS.iter().filter(|c| allowed(c, true));
        assert!(left.clone().all(|c| !c.admin) && left.count() >= 8);
    }
}
