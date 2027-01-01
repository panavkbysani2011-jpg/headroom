//! "What is this file?": says what it is from its first bytes, and whether its name tells the truth.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Program,
    Script,
    Picture,
    Sound,
    Film,
    Document,
    Archive,
    Code,
    Data,
    Windows,
}

fn group(word: &str) -> Option<Group> {
    Some(match word {
        "program" => Group::Program,
        "script" => Group::Script,
        "picture" => Group::Picture,
        "sound" => Group::Sound,
        "film" => Group::Film,
        "document" => Group::Document,
        "archive" => Group::Archive,
        "code" => Group::Code,
        "data" => Group::Data,
        "windows" => Group::Windows,
        _ => return None,
    })
}

/// What a name with this ending promises. `ending` is without the dot.
pub fn by_name(ending: &str) -> Option<(&'static str, Group)> {
    let ending = ending.to_lowercase();
    include_str!("kind.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|line| {
            let mut parts = line.split('|');
            let ends = parts.next()?;
            let (text, word) = (parts.next()?, parts.next()?);
            ends.split(',')
                .any(|e| e == ending)
                .then(|| Some((text, group(word)?)))?
        })
}

/// What the first bytes show. Only kinds that begin in a way of their own.
pub fn by_bytes(b: &[u8]) -> Option<(&'static str, Group)> {
    let at = |from: usize, what: &[u8]| b.get(from..from + what.len()) == Some(what);
    let any = |list: &[&[u8]]| list.iter().any(|what| at(0, what));
    // Inside a ZIP the name of the first file tells what it really is.
    let inside = |word: &[u8]| b.windows(word.len()).any(|w| w == word);
    Some(if at(0, b"MZ") {
        ("A program or a part of one", Group::Program)
    } else if at(0, b"%PDF") {
        ("A PDF document", Group::Document)
    } else if any(&[b"\xFF\xD8\xFF", b"\x89PNG", b"GIF8", b"II*\0", b"MM\0*"])
        || at(0, b"RIFF") && at(8, b"WEBP")
        || at(4, b"ftyphei")
        || at(4, b"ftypavif")
        || at(4, b"ftypmif1")
    {
        ("A picture", Group::Picture)
    } else if any(&[b"ID3", b"OggS", b"fLaC", b"MThd", b"\xFF\xFB", b"\xFF\xF3"])
        || at(0, b"RIFF") && at(8, b"WAVE")
        || at(4, b"ftypM4A")
    {
        ("Sound", Group::Sound)
    } else if at(4, b"ftyp") || at(0, b"\x1A\x45\xDF\xA3") || at(0, b"RIFF") && at(8, b"AVI ") {
        ("A film", Group::Film)
    } else if at(0, b"PK\x03\x04") {
        if inside(b"word/") || inside(b"xl/") || inside(b"ppt/") {
            ("An Office document", Group::Document)
        } else if inside(b"mimetypeapplication/") {
            ("A document or a book", Group::Document)
        } else {
            ("Files packed into one", Group::Archive)
        }
    } else if any(&[
        b"Rar!",
        b"7z\xBC\xAF",
        b"\x1F\x8B",
        b"BZh",
        b"\xFD7zXZ",
        b"\x28\xB5\x2F\xFD",
    ]) {
        ("Files packed into one", Group::Archive)
    } else if at(0, b"\xD0\xCF\x11\xE0") {
        ("An older Office document or an installer", Group::Document)
    } else if at(0, b"{\\rtf") {
        ("A text document", Group::Document)
    } else if at(0, b"SQLite format 3") {
        ("A database of a program", Group::Data)
    } else if at(0, b"L\0\0\0\x01\x14\x02\0") {
        ("A shortcut to something else", Group::Windows)
    } else {
        return None;
    })
}

/// Text that a person could read, going by the first bytes.
fn looks_like_text(b: &[u8]) -> bool {
    !b.is_empty()
        && !b.contains(&0)
        && std::str::from_utf8(b).map_or_else(|e| e.valid_up_to() + 4 > b.len(), |_| true)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub text: String,
    /// The name says one thing and the contents another.
    pub lies: Option<String>,
    /// Opening it runs something.
    pub runs: bool,
}

/// `name` is the full file name, `first` the first few thousand bytes.
pub fn kind(name: &str, first: &[u8]) -> Kind {
    let parts: Vec<&str> = name.split('.').collect();
    let ending = if parts.len() > 1 { parts.last() } else { None };
    let promised = ending.and_then(|e| by_name(e));
    let real = by_bytes(first);
    let runs = |g: Option<Group>| matches!(g, Some(Group::Program | Group::Script));
    let is_program = real.is_some_and(|r| r.1 == Group::Program);
    // "invoice.pdf.exe": Windows usually hides the last ending, so it looks like a document.
    let twice = parts.len() > 2
        && runs(promised.map(|p| p.1))
        && parts
            .get(parts.len() - 2)
            .and_then(|e| by_name(e))
            .is_some_and(|p| !runs(Some(p.1)) && p.1 != Group::Data && p.1 != Group::Code);
    let lies = match (promised, real) {
        _ if twice => Some("Its name pretends to be something else, but opening it runs it. This is a common trick. Do not open it unless you know who made it.".into()),
        (Some((_, group)), _) if is_program && !matches!(group, Group::Program | Group::Windows) => {
            Some("It is really a program, whatever its name says. Do not open it unless you know who made it.".into())
        }
        (Some((_, a)), Some((what, b)))
            if a != b
                && matches!(a, Group::Picture | Group::Sound | Group::Film | Group::Document)
                // Sound can stand in the same box as a film.
                && !matches!((a, b), (Group::Sound, Group::Film) | (Group::Film, Group::Sound)) =>
        {
            Some(format!("Its name does not fit. From the inside it looks like this: {}.", lower(what)))
        }
        _ => None,
    };
    let text = match (promised, real) {
        (Some((text, _)), _) if lies.is_none() => text.to_string(),
        (_, Some((text, _))) => text.to_string(),
        (Some((text, _)), None) => text.to_string(),
        (None, None) if looks_like_text(first) => {
            "Text that can be read, of a kind that is not known here".into()
        }
        (None, None) => "Not known".into(),
    };
    Kind {
        text,
        runs: is_program && promised.is_none_or(|p| p.1 != Group::Windows)
            || runs(promised.map(|p| p.1)),
        lies,
    }
}

fn lower(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map_or(String::new(), |c| c.to_lowercase().chain(letters).collect())
}

/// Where a download came from, out of the note that browsers leave at a file: the name of the website only, because the
/// rest of the address can hold private things.
pub fn came_from(note: &str) -> Option<(u8, Option<String>)> {
    let value = |name: &str| {
        note.lines().find_map(|l| {
            let (key, value) = l.split_once('=')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let zone: u8 = value("ZoneId")?.parse().ok()?;
    let site = |address: &str| {
        let rest = address
            .strip_prefix("https://")
            .or_else(|| address.strip_prefix("http://"))?;
        let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
        let host = host.split(':').next()?;
        (!host.is_empty()).then(|| host.to_lowercase())
    };
    // The page is what a person remembers. The file itself often lies on a machine with an odd name.
    let host = value("ReferrerUrl")
        .and_then(site)
        .or_else(|| value("HostUrl").and_then(site));
    Some((zone, host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_can_be_read() {
        let mut seen = std::collections::BTreeSet::new();
        for line in include_str!("kind.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 3, "{line}");
            assert!(group(parts[2]).is_some(), "{line}");
            for ending in parts[0].split(',') {
                assert!(seen.insert(ending), "{ending} twice");
            }
        }
        assert!(seen.len() > 150, "{}", seen.len());
    }

    #[test]
    fn a_name_that_lies_is_noticed() {
        let good = kind("holiday.jpg", b"\xFF\xD8\xFF\xE0");
        assert_eq!(
            (good.text.as_str(), good.lies, good.runs),
            ("A picture", None, false)
        );
        let bad = kind("holiday.jpg", b"MZ\x90\0");
        assert!(bad.runs && bad.lies.is_some_and(|l| l.contains("really a program")));
        let twice = kind("invoice.pdf.exe", b"MZ\x90\0");
        assert!(twice.lies.is_some_and(|l| l.contains("common trick")));
        assert!(kind("setup.1.2.exe", b"MZ").lies.is_none());
        assert!(kind("archive.tar.gz", b"\x1F\x8B").lies.is_none());
        let odd = kind("song.mp3", b"%PDF-1.7");
        assert_eq!(
            odd.lies.as_deref(),
            Some("Its name does not fit. From the inside it looks like this: a PDF document.")
        );
        assert!(kind("clip.m4a", b"\0\0\0\x20ftypisom").lies.is_none());
        assert!(
            kind("letter.docx", b"PK\x03\x04....word/document.xml")
                .lies
                .is_none()
        );
        assert!(kind("part.dll", b"MZ").lies.is_none() && !kind("part.dll", b"MZ").runs);
    }

    #[test]
    fn what_is_not_known_is_said() {
        assert_eq!(kind("thing", b"\0\x01\x02").text, "Not known");
        assert!(
            kind("notes.zzz", b"hello there")
                .text
                .starts_with("Text that can be read")
        );
        assert!(kind("run.bat", b"echo hi").runs);
    }

    #[test]
    fn only_the_website_is_told() {
        let note = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://user:pw@Example.org:8080/a?token=1\r\nHostUrl=https://cdn.example.net/x\r\n";
        assert_eq!(came_from(note), Some((3, Some("example.org".into()))));
        assert_eq!(
            came_from("ZoneId=3\nHostUrl=about:internet"),
            Some((3, None))
        );
        assert_eq!(came_from("nonsense"), None);
    }
}
