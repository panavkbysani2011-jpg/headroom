//! Which files in Downloads are installers: needed once, and then only taking space.

const DAY: u64 = 86_400;
/// Younger ones may still be needed today.
pub const DAYS_OLD: u64 = 7;

/// True only when the file says so itself. A program that runs without being installed also ends in ".exe", and that
/// one the person may still use, so it is left out.
pub fn is_installer(name: &str, description: Option<&str>) -> bool {
    let name = name.to_lowercase();
    let Some((stem, kind)) = name.rsplit_once('.') else {
        return false;
    };
    match kind {
        "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" => true,
        "exe" => {
            let says = |text: &str| {
                let text = text.to_lowercase();
                ["setup", "install"].iter().any(|w| text.contains(w)) && !text.contains("uninstall")
            };
            says(stem) || description.is_some_and(says)
        }
        _ => false,
    }
}

pub fn old(at: u64, now: u64) -> bool {
    now.saturating_sub(at) >= DAYS_OLD * DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_says_so_itself_is_an_installer() {
        for name in [
            "Setup.exe",
            "chat-Installer-x64.EXE",
            "driver.msi",
            "notes.msix",
        ] {
            assert!(is_installer(name, None), "{name}");
        }
        for name in ["rufus.exe", "essay.pdf", "setup.txt", "setup", "photos.zip"] {
            assert!(!is_installer(name, None), "{name}");
        }
        assert!(is_installer("chrome_x64.exe", Some("Sample Browser Setup")));
        assert!(!is_installer("tool.exe", Some("Uninstall helper")));
    }

    #[test]
    fn a_new_one_is_left_alone() {
        assert!(!old(100 * DAY, 106 * DAY));
        assert!(old(100 * DAY, 107 * DAY));
        assert!(
            !old(200 * DAY, 100 * DAY),
            "a wrong clock never makes it old"
        );
    }
}
