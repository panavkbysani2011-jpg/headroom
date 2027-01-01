//! What runs all the time without a window: services of other makers, told by maker, because nobody reads 30 lines.

use crate::size_text;

/// One service that runs now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    /// The name in the list of Windows.
    pub title: String,
    pub file: String,
    /// Empty if the file does not say it.
    pub maker: String,
    pub process: u32,
    pub memory: u64,
}

/// Everything of one maker.
#[derive(Clone, Debug, PartialEq)]
pub struct Team {
    pub name: String,
    pub detail: String,
    pub memory: u64,
}

/// The program in the line that Windows keeps for a service: `"C:\A b\c.exe" -x` or `C:\A\c.exe -x`.
pub fn program(line: &str) -> String {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        return rest.split('"').next().unwrap_or_default().into();
    }
    match line.to_ascii_lowercase().find(".exe") {
        // Only letters without accents change their case here, so the places stay the same.
        Some(at) => line.get(..at + 4).unwrap_or(line).into(),
        None => line.split(' ').next().unwrap_or_default().into(),
    }
}

/// Belongs to Windows itself or to its antivirus.
fn of_windows(one: &Service) -> bool {
    let file = one.file.to_lowercase();
    let inside = |part: &str| file.contains(part);
    if inside(r"\microsoft\windows defender") || inside("svchost.exe") || file.is_empty() {
        return true;
    }
    (inside(r"\windows\") || file.starts_with("%systemroot%") || file.starts_with(r"\systemroot"))
        && one.maker.to_lowercase().contains("microsoft")
}

/// "Intel Corporation" is "Intel". Empty if it says nothing, as with "... DDK provider", which the tools of Windows
/// write when a maker forgets it.
fn short(maker: &str) -> String {
    const ENDS: [&str; 9] = [
        "inc",
        "corp",
        "corporation",
        "co",
        "ltd",
        "limited",
        "llc",
        "gmbh",
        "a/s",
    ];
    if maker.to_lowercase().contains("ddk provider") {
        return String::new();
    }
    let mut words: Vec<&str> = maker.split_whitespace().collect();
    while words.len() > 1
        && words.last().is_some_and(|w| {
            let word = w.trim_matches(['.', ',']).to_lowercase();
            ENDS.contains(&word.as_str())
        })
    {
        words.pop();
    }
    words.join(" ").trim_end_matches(',').to_string()
}

/// By maker, those that hold the most first.
pub fn teams(list: &[Service]) -> Vec<Team> {
    struct Group<'a> {
        key: String,
        name: String,
        members: Vec<&'a Service>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for one in list.iter().filter(|s| !of_windows(s)) {
        let maker = short(&one.maker);
        let name = if maker.is_empty() {
            one.title.clone()
        } else {
            maker
        };
        // "ASUSTek Computer" and "ASUSTeK COMPUTER" are the same.
        let key = name.to_lowercase();
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => group.members.push(one),
            None => groups.push(Group {
                key,
                name,
                members: vec![one],
            }),
        }
    }
    let mut teams: Vec<Team> = groups
        .into_iter()
        .map(|group| {
            // Two services can live in one process.
            let mut seen = Vec::new();
            let mut memory = 0;
            for one in &group.members {
                if !seen.contains(&one.process) {
                    seen.push(one.process);
                    memory += one.memory;
                }
            }
            let mut titles: Vec<&str> = group.members.iter().map(|m| m.title.as_str()).collect();
            titles.sort_unstable();
            titles.dedup();
            let detail = match titles.as_slice() {
                [one] if *one == group.name => "The file does not say who made it.".into(),
                all => all.join(", "),
            };
            Team {
                name: group.name,
                detail,
                memory,
            }
        })
        .collect();
    teams.sort_by(|a, b| b.memory.cmp(&a.memory).then(a.name.cmp(&b.name)));
    teams
}

/// One sentence above the list.
pub fn note(teams: &[Team]) -> String {
    let memory: u64 = teams.iter().map(|t| t.memory).sum();
    match teams.len() {
        0 => "No service of another maker runs at the moment.".into(),
        1 => format!("From one maker, {} of memory right now.", size_text(memory)),
        many => format!(
            "From {many} makers, together {} of memory right now.",
            size_text(memory)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(title: &str, maker: &str, file: &str, process: u32, memory: u64) -> Service {
        Service {
            title: title.into(),
            maker: maker.into(),
            file: file.into(),
            process,
            memory,
        }
    }

    #[test]
    fn the_program_is_found_in_the_line() {
        assert_eq!(program(r#""C:\A b\c.exe" -x "y""#), r"C:\A b\c.exe");
        assert_eq!(program(r"C:\A b\c.EXE -k one"), r"C:\A b\c.EXE");
        assert_eq!(program(r"C:\A\driver -x"), r"C:\A\driver");
        assert_eq!(program(""), "");
    }

    #[test]
    fn one_line_for_each_maker_and_none_for_windows() {
        let list = [
            service(
                "Touch",
                "SAMPLE Computer Inc.",
                r"C:\Windows\System32\a.exe",
                1,
                5,
            ),
            service(
                "Keys",
                "Sample COMPUTER, Inc.",
                r"C:\Windows\System32\b.exe",
                2,
                6,
            ),
            service(
                "Keys two",
                "Sample Computer",
                r"C:\Windows\System32\b.exe",
                2,
                6,
            ),
            service(
                "Print",
                "Microsoft Corporation",
                r"C:\Windows\System32\p.exe",
                3,
                9,
            ),
            service(
                "Guard",
                "Microsoft Corporation",
                r"C:\ProgramData\Microsoft\Windows Defender\g.exe",
                4,
                9,
            ),
            service(
                "Office",
                "Microsoft Corporation",
                r"C:\Program Files\Office\o.exe",
                5,
                2,
            ),
            service("Helper", "", r"C:\Program Files\h.exe", 6, 20),
            service(
                "Games",
                "Windows (R) Win 7 DDK provider",
                r"C:\Program Files\g.exe",
                7,
                1,
            ),
        ];
        let teams = teams(&list);
        let names: Vec<(&str, u64)> = teams.iter().map(|t| (t.name.as_str(), t.memory)).collect();
        assert_eq!(
            names,
            [
                ("Helper", 20),
                ("SAMPLE Computer", 11),
                ("Microsoft", 2),
                ("Games", 1)
            ]
        );
        assert_eq!(teams[1].detail, "Keys, Keys two, Touch");
        assert!(teams[0].detail.contains("does not say"));
        assert!(note(&teams).starts_with("From 4 makers"));
        assert!(note(&[]).starts_with("No service"));
    }
}
