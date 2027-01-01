//! Installed apps, their updates, and where space goes.

/// An installed app as Windows lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub name: String,
    pub maker: String,
    pub version: String,
    pub size: Option<u64>,
    /// The line its own uninstaller is started with.
    pub remove: String,
    pub folder: String,
    /// When it was installed, "20261224", if it says so.
    pub day: String,
}

/// A program or shortcut that Windows has seen the person open.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// The place of a program, or the name of a shortcut.
    pub name: String,
    pub times: u32,
    /// Seconds since 1970. Windows does not know it for some.
    pub last: Option<u64>,
}

/// One line of the list in which Windows counts what is opened. The names there are shifted by 13 letters.
pub fn opened(name: &str, data: &[u8]) -> Option<Opened> {
    let shift = |c: char, a: u8| (((c as u8 - a + 13) % 26) + a) as char;
    let name: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' => shift(c, b'a'),
            'A'..='Z' => shift(c, b'A'),
            c => c,
        })
        .collect();
    // Sums over everything, not an app.
    if name.starts_with("UEME_") || data.len() < 68 {
        return None;
    }
    let times = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let ticks = u64::from_le_bytes(data[60..68].try_into().ok()?);
    // Tenths of a millionth of a second since 1601.
    let last = (ticks / 10_000_000).checked_sub(11_644_473_600);
    Some(Opened { name, times, last })
}

/// Small letters without a version or what stands in brackets: "Notes 3.1 (64-bit)" is "notes".
fn short_name(name: &str) -> String {
    let name = name.to_lowercase();
    let words = name
        .split(['(', '['])
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit()) && *w != "version");
    words.collect::<Vec<_>>().join(" ")
}

/// When the person last opened this app. None if Windows has not counted it, which can also mean that it is opened by
/// another program or by itself.
pub fn last_opened(program: &Program, all: &[Opened]) -> Option<u64> {
    let name = short_name(&program.name);
    let folder = program.folder.trim_end_matches('\\').to_lowercase();
    let own = folder.rsplit('\\').next().filter(|f| f.len() >= 3);
    all.iter()
        .filter(|o| {
            let place = o.name.to_lowercase();
            let mut parts = place.rsplit('\\');
            let file = parts.next().unwrap_or_default();
            let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
            let stem = short_name(stem);
            // Removing an app is not using it.
            if stem.contains("uninst") || stem.contains("setup") {
                return false;
            }
            let inside = own.is_some_and(|own| parts.any(|p| p == own));
            let alike = stem.len() >= 3
                && !name.is_empty()
                && (stem == name
                    || name.split(' ').any(|w| w == stem && w.len() >= 4)
                    || (name.len() >= 4 && stem.starts_with(&name)));
            inside || alike
        })
        .filter_map(|o| o.last)
        .max()
}

/// Splits Windows' uninstall line into program and words. None if it is not clear where the program ends.
pub fn split_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, words) = rest.split_once('"')?;
        return (!program.is_empty()).then(|| (program.into(), words.trim().into()));
    }
    let lower = line.to_ascii_lowercase();
    let end = lower
        .match_indices(".exe")
        .map(|(i, _)| i + 4)
        .find(|end| line[*end..].is_empty() || line[*end..].starts_with(' '))?;
    let (program, words) = line.split_at(end);
    let words = words.trim();
    // "MsiExec /I" would offer to change the app. "/X" removes it.
    let msi = lower[..end].ends_with("msiexec.exe");
    let words = if msi && words.to_ascii_lowercase().starts_with("/i") {
        format!("/X{}", &words[2..])
    } else {
        words.into()
    };
    Some((program.into(), words))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub name: String,
    pub id: String,
    pub now: String,
    pub new: String,
}

/// Only these letters ever reach a command.
pub fn safe_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && !id.starts_with(['-', '/', '.'])
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c))
}

/// Reads the table that `winget upgrade` prints. The words depend on the language, the columns do not.
pub fn updates(text: &str) -> Vec<Update> {
    // Winget redraws a progress mark in the same line.
    let lines: Vec<Vec<char>> = text
        .lines()
        .map(|l| {
            l.rsplit('\r')
                .find(|p| !p.trim().is_empty())
                .unwrap_or("")
                .chars()
                .collect()
        })
        .collect();
    let mut list: Vec<Update> = Vec::new();
    let mut starts: Option<Vec<usize>> = None;
    for (i, line) in lines.iter().enumerate() {
        if line.len() > 20 && line.iter().all(|c| *c == '-') {
            let head = &lines[i.saturating_sub(1)];
            starts = Some(
                (0..head.len())
                    .filter(|at| head[*at] != ' ' && (*at == 0 || head[at - 1] == ' '))
                    .collect(),
            );
            continue;
        }
        let Some(starts) = starts.as_ref().filter(|s| s.len() >= 4) else {
            continue;
        };
        let cell = |n: usize| -> String {
            let from = starts[n].min(line.len());
            let to = starts
                .get(n + 1)
                .map_or(line.len(), |end| (*end).min(line.len()));
            line[from..to].iter().collect::<String>().trim().into()
        };
        let update = Update {
            name: cell(0),
            id: cell(1),
            now: cell(2),
            new: cell(3),
        };
        if safe_id(&update.id)
            && update.id.contains('.')
            && !update.new.is_empty()
            && !list.contains(&update)
        {
            list.push(update);
        }
    }
    list
}

/// How the laptop kept up over a minute of full work. `pace` is work done in each second.
#[derive(Clone, Debug, PartialEq)]
pub struct Cooling {
    /// Share of the first pace that was left at the end.
    pub kept: f64,
    pub hottest: Option<f64>,
}

pub fn cooling(pace: &[f64], heat: &[f64]) -> Option<Cooling> {
    // The first second still starts up.
    let pace = pace.get(1..)?;
    if pace.len() < 20 {
        return None;
    }
    let middle = |part: &[f64]| {
        let mut part = part.to_vec();
        part.sort_by(f64::total_cmp);
        part[part.len() / 2]
    };
    let (first, last) = (middle(&pace[..5]), middle(&pace[pace.len() - 10..]));
    (first > 0.0).then(|| Cooling {
        kept: last / first,
        hottest: heat.iter().copied().reduce(f64::max),
    })
}

impl Cooling {
    /// Title and explanation.
    pub fn words(&self) -> (&'static str, String) {
        let share = self.kept * 100.0;
        let heat = self.hottest.map_or_else(
            || " This laptop does not tell its heat.".into(),
            |h| format!(" The sensor reached {h:.0} °C."),
        );
        let (title, text) = if self.kept >= 0.9 {
            (
                "It keeps its speed",
                "Cooling is not what slows this laptop down.",
            )
        } else if self.kept >= 0.65 {
            (
                "It slows down a little",
                "That is normal for thin laptops: they work fastest for the first seconds and then save power on purpose.",
            )
        } else {
            (
                "It slows down a lot",
                "Heat or a power limit holds it back. Put it on a hard, flat surface, keep the openings free, plug in the charger and try again. If it stays like this and the fan is loud, have it cleaned of dust.",
            )
        };
        (
            title,
            format!(
                "After a minute of full work it still did {share:.0}% of the work it did at the start.{heat} {text}"
            ),
        )
    }
}

/// What came of asking apps to give back memory.
/// `keeps` means that automatic help goes on with it.
pub fn freed_text(before: u64, after: u64, later: Option<u64>, keeps: bool) -> String {
    let more = |now: u64| now.saturating_sub(before);
    let first = more(after);
    if first < 50 << 20 {
        return "Almost nothing came free. Your apps really use what they have. Closing one you do not need helps more.".into();
    }
    match later {
        None if keeps => format!(
            "{} came free. Headroom keeps at it from now on, as often as it pays.",
            crate::size_text(first)
        ),
        Some(later) if keeps && more(later) * 2 < first => format!(
            "{} came free. After a minute {} was left, because apps take back what they use. Headroom clears again as soon as it pays.",
            crate::size_text(first),
            crate::size_text(more(later))
        ),
        None => format!(
            "{} came free. Headroom looks again in a minute, because apps take back what they need.",
            crate::size_text(first)
        ),
        Some(later) if more(later) * 2 < first => format!(
            "{} came free, but after a minute only {} was left. Your apps needed it back, so this does not help for long.",
            crate::size_text(first),
            crate::size_text(more(later))
        ),
        Some(later) => format!(
            "{} came free, and after a minute {} still was.",
            crate::size_text(first),
            crate::size_text(more(later))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_lines_are_split_where_the_program_ends() {
        let split = |line: &str| split_line(line).map(|(a, b)| format!("{a}|{b}"));
        assert_eq!(
            split(r#""C:\A b\un.exe" /x 1"#).as_deref(),
            Some(r"C:\A b\un.exe|/x 1")
        );
        assert_eq!(
            split(r"C:\Program Files\A b\un.exe /S").as_deref(),
            Some(r"C:\Program Files\A b\un.exe|/S")
        );
        assert_eq!(
            split("MsiExec.exe /I{12-AB}").as_deref(),
            Some("MsiExec.exe|/X{12-AB}")
        );
        assert_eq!(
            split("MsiExec.exe /X{12-AB}").as_deref(),
            Some("MsiExec.exe|/X{12-AB}")
        );
        assert_eq!(split("rundll32 something"), None);
        assert_eq!(split(""), None);
    }

    #[test]
    fn the_update_table_is_read_in_any_language() {
        let text = "\r   - \r   \\ \rName            Id              Version  Verfügbar Quelle\n\
            ---------------------------------------------------------\n\
            Übungs App      Maker.App       1.0      1.2       winget\n\
            Long name here… Other.App-x     < 2.1    2.2       winget\n\
            2 upgrades available.\n";
        let list = updates(text);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(
            (
                list[0].name.as_str(),
                list[0].id.as_str(),
                list[0].new.as_str()
            ),
            ("Übungs App", "Maker.App", "1.2")
        );
        assert_eq!(list[1].now, "< 2.1");
        assert!(updates("No installed package found.").is_empty());
    }

    #[test]
    fn it_knows_when_an_app_was_last_opened() {
        let mut data = vec![0u8; 72];
        data[4] = 5;
        data[60..68].copy_from_slice(&(11_644_473_700u64 * 10_000_000).to_le_bytes());
        let one = opened(r"{6Q809377}\Fnzcyr\Abgrf.rkr", &data).expect("readable");
        assert_eq!(
            one,
            Opened {
                name: r"{6D809377}\Sample\Notes.exe".into(),
                times: 5,
                last: Some(100)
            }
        );
        assert_eq!(opened("HRZR_PGYFRFFVBA", &data), None);
        assert_eq!(opened("a", &[0; 8]), None);
        let program = |name: &str, folder: &str| Program {
            name: name.into(),
            folder: folder.into(),
            ..Program::default()
        };
        let all = [
            one,
            Opened {
                name: r"{0139}\Draw Pro.lnk".into(),
                times: 1,
                last: Some(900),
            },
            Opened {
                name: r"C:\Old\uninstall notes.exe".into(),
                times: 1,
                last: Some(999),
            },
        ];
        assert_eq!(
            last_opened(&program("Notes 3.1 (64-bit)", ""), &all),
            Some(100)
        );
        assert_eq!(
            last_opened(&program("Something else", r"C:\Sample\"), &all),
            Some(100)
        );
        assert_eq!(last_opened(&program("Draw Pro 2024", ""), &all), Some(900));
        assert_eq!(last_opened(&program("Driver", ""), &all), None);
    }

    #[test]
    fn an_id_can_never_be_a_command() {
        assert!(safe_id("Mozilla.Firefox") && safe_id("Notepad++.Notepad++"));
        for bad in [
            "", "-a", "/x", "a b", "a&b", "a\"b", "a;b", "a%b", "..", "a|b",
        ] {
            assert!(!safe_id(bad), "{bad}");
        }
    }

    #[test]
    fn cooling_compares_the_start_with_the_end() {
        let steady = cooling(&[10.0; 60], &[60.0, 71.0]).expect("enough");
        assert_eq!((steady.kept, steady.hottest), (1.0, Some(71.0)));
        let mut slow = vec![10.0; 20];
        slow.extend([4.0; 40]);
        assert_eq!(
            cooling(&slow, &[]).expect("enough").words().0,
            "It slows down a lot"
        );
        assert!(
            cooling(&[1.0; 5], &[]).is_none(),
            "stopped early says nothing"
        );
        assert!(cooling(&[0.0; 60], &[]).is_none());
    }

    #[test]
    fn freed_memory_is_told_honestly() {
        const G: u64 = 1 << 30;
        assert!(freed_text(G, G, None, true).starts_with("Almost nothing"));
        assert!(freed_text(2 * G, G, None, false).starts_with("Almost nothing"));
        assert!(freed_text(G, 3 * G, Some(G), false).contains("does not help for long"));
        assert!(freed_text(G, 3 * G, Some(3 * G), true).contains("still was"));
        assert!(freed_text(G, 3 * G, Some(G), true).contains("clears again"));
        assert!(freed_text(G, 3 * G, None, true).contains("keeps at it"));
    }
}
