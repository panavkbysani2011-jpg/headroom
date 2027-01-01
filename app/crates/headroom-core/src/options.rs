//! Settings of Windows that people look for. Every one belongs to the person alone, needs no administrator, and has a
//! way back. They are comfort: none of them makes a laptop measurably faster.

/// What must happen before it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Now,
    Taskbar,
    SignIn,
}

impl After {
    pub fn words(self) -> &'static str {
        match self {
            After::Now => "",
            After::Taskbar => "Shows after the taskbar restarts.",
            After::SignIn => "Shows the next time you sign in.",
        }
    }
}

/// A setting that has a call of its own in Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Pressing Shift five times asks about Sticky Keys.
    Sticky,
    /// Holding Shift for eight seconds asks about Filter Keys.
    Filter,
    /// A sound for Caps Lock.
    Toggle,
    Animations,
    /// The pointer moves further when the hand is quick.
    Mouse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Call(Call),
    /// A number in the person's own part of the registry: key and name.
    Own(String, String),
}

impl Spot {
    /// How it is kept in the file.
    pub fn word(&self) -> String {
        match self {
            Spot::Call(call) => format!("call {call:?}"),
            Spot::Own(key, name) => format!("{key}|{name}"),
        }
    }
}

/// One number to write. None means that it is not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    pub spot: Spot,
    pub on: Option<u32>,
    /// What Windows ships with.
    pub off: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub after: After,
    pub writes: Vec<Write>,
}

impl Choice {
    /// Whether it is on, by what stands at each of its places now. A place without a number counts as Windows' own way.
    pub fn is_on(&self, now: impl Fn(&Spot) -> Option<u32>) -> bool {
        self.writes.iter().all(|w| now(&w.spot).or(w.off) == w.on)
    }

    /// True if every word is in it somewhere.
    pub fn fits(&self, words: &str) -> bool {
        let all = format!("{} {} {}", self.group, self.title, self.detail).to_lowercase();
        words
            .to_lowercase()
            .split_whitespace()
            .all(|w| all.contains(w))
    }
}

fn number(text: &str) -> Option<Option<u32>> {
    if text == "-" {
        Some(None)
    } else {
        text.parse().ok().map(Some)
    }
}

fn write(text: &str) -> Option<Write> {
    // The key can have spaces, the name and the two numbers cannot.
    let mut parts = text.rsplitn(4, ' ');
    let off = number(parts.next()?)?;
    let on = number(parts.next()?)?;
    let name = parts.next()?;
    let place = parts.next()?;
    let spot = if place == "call" {
        Spot::Call(match name {
            "sticky" => Call::Sticky,
            "filter" => Call::Filter,
            "toggle" => Call::Toggle,
            "animations" => Call::Animations,
            "mouse" => Call::Mouse,
            _ => return None,
        })
    } else {
        const VERSION: &str = r"Software\Microsoft\Windows\CurrentVersion";
        let (short, rest) = place.split_at_checked(1)?;
        let key = match short {
            "A" => format!(r"{VERSION}\Explorer\Advanced{rest}"),
            "V" => format!("{VERSION}{rest}"),
            "C" => format!(r"{VERSION}\ContentDeliveryManager{rest}"),
            "U" => rest.strip_prefix('\\')?.to_string(),
            _ => return None,
        };
        Spot::Own(key, name.into())
    };
    Some(Write { spot, on, off })
}

/// Every setting, in the order of the page. A line that cannot be read is left out, and a test finds it.
pub fn all() -> Vec<Choice> {
    let mut group = "";
    let mut list = Vec::new();
    for line in include_str!("options.txt").lines() {
        if let Some(name) = line.strip_prefix("== ") {
            group = name;
            continue;
        }
        let parts: Vec<&'static str> = line.split('|').collect();
        let [id, after, title, detail, writes] = parts[..] else {
            continue;
        };
        let after = match after {
            "now" => After::Now,
            "taskbar" => After::Taskbar,
            "sign-in" => After::SignIn,
            _ => continue,
        };
        if let Some(writes) = writes.split(';').map(write).collect() {
            list.push(Choice {
                id,
                group,
                title,
                detail,
                after,
                writes,
            });
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_line_is_read_and_stays_in_the_persons_own_part() {
        let lines = include_str!("options.txt").lines();
        let lines = lines.filter(|l| !l.starts_with(['#', '=']) && !l.is_empty());
        let all = all();
        assert_eq!(all.len(), lines.count());
        assert!(all.len() >= 45, "{}", all.len());
        let mut seen = HashSet::new();
        for choice in &all {
            assert!(seen.insert(choice.id.to_string()), "{}", choice.id);
            assert!(choice.detail.ends_with('.') && !choice.group.is_empty());
            for write in &choice.writes {
                assert_ne!(write.on, write.off, "{}", choice.id);
                assert!(seen.insert(write.spot.word()), "twice: {}", choice.id);
                if let Spot::Own(key, _) = &write.spot {
                    let small = key.to_lowercase();
                    // Rules of an organisation, protection and updates are never touched.
                    for never in ["policies", "defender", "windowsupdate", r"\run"] {
                        assert!(!small.contains(never), "{key}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_place_without_a_number_means_the_way_windows_ships() {
        let all = all();
        let find = |id| all.iter().find(|c| c.id == id).expect("there");
        let endings = find("endings");
        assert!(!endings.is_on(|_| None));
        assert!(endings.is_on(|_| Some(0)) && !endings.is_on(|_| Some(1)));
        let one = find("last-window");
        assert!(one.is_on(|_| Some(1)) && !one.is_on(|_| None));
        let printer = &find("printer").writes[0];
        let Spot::Own(key, name) = &printer.spot else {
            panic!("in the registry");
        };
        assert!(key.ends_with(r"Windows NT\CurrentVersion\Windows"));
        assert_eq!(name, "LegacyDefaultPrinterMode");
        assert!(find("sticky").fits("shift FIVE") && !find("sticky").fits("shift printer"));
    }
}
