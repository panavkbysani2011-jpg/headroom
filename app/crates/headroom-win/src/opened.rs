//! When each app was last opened by the person. Windows counts this itself for the Start menu, in the part of the
//! registry that belongs to the person. Read only, and only after a click.

use crate::registry;
use headroom_core::programs::Opened;
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

const COUNTS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";

/// Everything Windows has counted: programs by their place and shortcuts by their name.
pub fn opened() -> Vec<Opened> {
    let mut all = Vec::new();
    for group in registry::key_names(HKEY_CURRENT_USER, COUNTS) {
        let key = format!(r"{COUNTS}\{group}\Count");
        for (name, data) in registry::binaries(HKEY_CURRENT_USER, &key) {
            all.extend(headroom_core::programs::opened(&name, &data));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_has_counted_something() {
        let all = super::opened();
        println!(
            "{} counted, {} with a time",
            all.len(),
            all.iter().filter(|o| o.last.is_some()).count()
        );
        assert!(all.iter().any(|o| o.last.is_some()));
        assert!(
            all.iter()
                .any(|o| o.name.to_lowercase().contains("explorer")),
            "names can be read"
        );
    }
}
