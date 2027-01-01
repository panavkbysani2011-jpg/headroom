//! The search box of the settings: which setting is meant, and where it stands.

use crate::ui::FoundSetting;

const PARTS: [&str; 6] = [
    "General",
    "Automatic help",
    "Messages",
    "Look",
    "Your rules",
    "Account, data",
];
/// Longer lists are harder to read than the page itself.
const MOST: usize = 8;

/// The name as it stands on the page, its part, and other words that people use for it.
type Place = (&'static str, i32, &'static str);

#[rustfmt::skip]
const ALL: [Place; 68] = [
    ("How much to show", 0, "simple numbers technical expert code level detail"),
    ("Tools for coding", 0, "ports projects developer programming"),
    ("Start with Windows", 0, "startup autostart boot sign in open by itself"),
    ("Open first", 0, "first page home start"),
    ("New readings", 0, "speed refresh update every second interval battery"),
    ("Set up this laptop", 0, "new laptop list setup"),
    ("The first start", 0, "tour introduction welcome start again"),
    ("Keys that work in every app", 0, "shortcut hotkey keyboard letter windows alt"),
    ("It is slow right now", 0, "shortcut hotkey key letter keyboard"),
    ("Emergency window", 0, "shortcut hotkey key letter keyboard hangs frozen stuck task manager"),
    ("Small window", 0, "shortcut hotkey key letter keyboard quick mini memory"),
    ("Free memory", 0, "shortcut hotkey key letter keyboard ram"),
    ("Open Headroom", 0, "shortcut hotkey key letter keyboard window"),
    ("Help by itself", 1, "automatic autopilot on off switch"),
    ("How much it may do", 1, "gentle balanced strong level strength aggressive"),
    ("Take a break", 1, "pause rest stop hour exam game automatic"),
    ("Each kind of help", 1, "choose yourself details switches"),
    ("When to step in", 1, "early late normal eager limit threshold"),
    ("Act before it is felt", 1, "predict prevent ahead lag"),
    ("When the processor is overloaded", 1, "cpu busy slow"),
    ("When memory gets full", 1, "ram trim free"),
    ("When the drive cannot keep up", 1, "disk ssd storage slow"),
    ("When the laptop gets too hot", 1, "heat fan temperature warm cool"),
    ("Pause what fills the memory", 1, "freeze stop ram"),
    ("Open apps before you need them", 1, "preload predict early launch"),
    ("Save power without the charger", 1, "battery energy efficiency longer"),
    ("Let unused browsers sleep", 1, "chrome edge firefox brave tabs"),
    ("Clear memory of Windows too", 1, "administrator admin cache ram standby"),
    ("Clean up by itself", 1, "temporary old files space weekly"),
    ("Protected apps", 1, "shield never touch exclude ignore whitelist"),
    ("Left alone for good", 1, "never touch exclude"),
    ("What Headroom has learned", 1, "forget learn memory ai"),
    ("Messages from Windows", 2, "notification alert pop quiet sound"),
    ("What counts as almost no space", 2, "storage full drive warning limit"),
    ("Say when it made a difference", 2, "notification helped"),
    ("Icon next to the clock", 2, "tray number percent block taskbar"),
    ("A click on the icon opens", 2, "tray small window quick mini memory"),
    ("Your background", 3, "colour color code theme custom"),
    ("Colour for buttons and lines", 3, "color accent theme custom"),
    ("Spacing", 3, "compact roomy dense size"),
    ("Corners", 3, "round square soft shape"),
    ("Show the sidebar", 3, "hide menu pages"),
    ("Side", 3, "left right sidebar menu"),
    ("Text size", 3, "font large bigger letters read zoom"),
    ("Letters", 3, "font dyslexia comic verdana typeface"),
    ("Stronger lines", 3, "borders contrast see edges"),
    ("Less movement", 3, "animation motion still"),
    ("The rest of the laptop", 3, "home page parts hide show often numbers"),
    ("What fills your memory", 3, "home page parts hide show map"),
    ("Automatic help", 3, "home page parts hide show"),
    ("Look", 3, "theme dark light paper classic pulse ink colour color mode"),
    ("Your own rules", 4, "automation when then do that custom schedule"),
    ("Make a rule", 4, "automation when then add custom schedule"),
    ("Take your settings along", 5, "account google sign in login log on sync cloud"),
    ("Settings in your account", 5, "account google sign out logout sync cloud online"),
    ("Share a few numbers", 5, "log send maker improve privacy data online statistics telemetry"),
    ("See it for yourself", 5, "log letter sent delete privacy online"),
    ("What Headroom keeps", 5, "privacy folder data files internet"),
    ("Report for the maker", 5, "feedback results sums help problem mistake send"),
    ("Long recording", 5, "log readings table"),
    ("Remember app switches", 5, "record log privacy"),
    ("Move them to another laptop", 5, "export import save load file backup settings"),
    ("Delete the finished history", 5, "remove clear changes"),
    ("Reset settings", 5, "default start over"),
    ("Delete all my data", 5, "remove clear forget privacy erase"),
    ("About Headroom", 5, "version licence license check number genuine"),
    ("How does the laptop feel since you use Headroom?", 5, "feedback faster slower"),
    ("What did you miss?", 5, "feedback idea wish"),
];

/// These stand on the page only after another choice.
fn first(name: &str, numbers: bool, automatic: bool) -> &'static str {
    match name {
        "Open first" | "New readings" if !numbers => {
            ". Choose Numbers under How much to show, then it appears."
        }
        "Tools for coding" if !numbers => ". Choose I write code, then it appears.",
        "How much it may do"
        | "Take a break"
        | "Each kind of help"
        | "When to step in"
        | "Act before it is felt"
        | "When the processor is overloaded"
        | "When memory gets full"
        | "When the drive cannot keep up"
        | "When the laptop gets too hot"
        | "Pause what fills the memory"
        | "Open apps before you need them"
        | "Save power without the charger"
        | "Let unused browsers sleep"
        | "Clean up by itself"
        | "Say when it made a difference"
            if !automatic =>
        {
            ". Switch on Help by itself first, then it appears."
        }
        _ => "",
    }
}

/// These stand folded under "Each kind of help".
fn folded(name: &str) -> bool {
    [
        "When to step in",
        "Act before it is felt",
        "When the processor is overloaded",
        "When memory gets full",
        "When the drive cannot keep up",
        "When the laptop gets too hot",
        "Pause what fills the memory",
        "Open apps before you need them",
        "Save power without the charger",
        "Let unused browsers sleep",
    ]
    .contains(&name)
}

/// The settings that have all these words, or the beginnings of them. Those with the words in their name come first.
pub fn find(text: &str, numbers: bool, automatic: bool) -> Vec<FoundSetting> {
    let text = text.to_lowercase();
    let wanted: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let has = |place: &str| {
        let place = place.to_lowercase();
        { wanted.iter() }.all(|w| {
            place
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.starts_with(w))
        })
    };
    let (named, other): (Vec<_>, Vec<_>) = ALL
        .iter()
        .filter(|(name, _, words)| has(&format!("{name} {words}")))
        // Not on the page there, see headroom-core/src/store.rs.
        .filter(|(name, ..)| {
            !(headroom_core::store::from_store() && *name == "Clear memory of Windows too")
        })
        .partition(|(name, ..)| has(name));
    named
        .into_iter()
        .chain(other)
        .take(MOST)
        .map(|(name, tab, _)| FoundSetting {
            name: (*name).into(),
            part: format!("{}{}", PARTS[tab as usize], first(name, numbers, automatic)).into(),
            tab,
            folded: folded(name),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../ui/screens/settings.slint");
    const RULES: &str = include_str!("../ui/screens/rules.slint");

    /// A renamed or a new setting must not be forgotten here.
    #[test]
    fn every_setting_can_be_found_and_exists() {
        for (name, ..) in ALL {
            let said = format!("\"{name}\"");
            assert!(PAGE.contains(&said) || RULES.contains(&said), "{name}");
        }
        for part in PARTS {
            assert!(PAGE.contains(&format!("name: \"{part}\"")), "{part}");
        }
        // The page itself, from its first part on.
        let page = PAGE.split_once("tab == 0: ListCard").expect("parts").1;
        for piece in page.split("name: \"").skip(1) {
            let name = piece.split('"').next().expect("a name");
            let known = ALL.iter().any(|(n, ..)| *n == name)
                || [
                    "Use them",
                    "What was unclear or did not work?",
                    // Only there while somebody signs in, or is signed in.
                    "Waiting for your browser",
                    "Delete your account",
                ]
                .contains(&name);
            assert!(known, "{name} is not in the search");
        }
    }

    #[test]
    fn people_find_it_with_their_own_words() {
        let first = |text| {
            let list = find(text, true, true);
            list.first().map(|f| (f.name.to_string(), f.tab))
        };
        for (text, name, tab) in [
            ("dark", "Look", 3),
            ("Text", "Text size", 3),
            ("font", "Text size", 3),
            ("shortcut", "Keys that work in every app", 0),
            ("tray", "Icon next to the clock", 2),
            ("chrome", "Let unused browsers sleep", 1),
            ("exclude", "Protected apps", 1),
            ("gentle", "How much it may do", 1),
            ("export", "Move them to another laptop", 5),
            ("delete all", "Delete all my data", 5),
        ] {
            assert_eq!(first(text), Some((name.into(), tab)), "{text}");
        }
        assert!(find("chrome", true, true)[0].folded);
        assert!(!find("exclude", true, true)[0].folded);
        assert!(find("zebra", true, true).is_empty());
        assert!(find("  ", true, true).is_empty());
        assert!(find("e", true, true).len() <= MOST);
        let hidden = find("new readings", false, true);
        assert!(hidden[0].part.contains("Choose Numbers"));
        assert!(find("fan", true, false)[0].part.contains("Switch on"));
    }
}
