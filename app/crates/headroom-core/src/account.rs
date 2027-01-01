//! Signing in with Google, the part that only thinks: the address for the browser, what comes back from it, and what the
//! answers of the database mean. The way is called PKCE: the browser only carries a code that is worth nothing without
//! the secret word that never leaves this laptop.

use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// The database of Headroom. The key only opens what everybody may see, so it is no secret.
pub const HOST: &str = "bmpopnjzahzvzayknxmv.supabase.co";
pub const KEY: &str = "sb_publishable_hTMm8CbZyURTiAgOeyLg1A_FKjV4QeG";
/// The browser comes back to this door of the laptop. Google and the database only know this one.
pub const DOOR: u16 = 47829;
/// Bytes of chance in the secret word.
pub const CHANCE: usize = 48;
/// A pass that ends within this many seconds counts as over.
const NEARLY: u64 = 90;

/// Bytes as letters that need no translation in an address.
pub fn letters(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let whole = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..=three.len() {
            text.push(char::from(ALL[(whole >> (18 - 6 * i)) as usize & 63]));
        }
    }
    text
}

/// The page that the browser opens. None if the proof is not one that `letters` made.
pub fn way_in(proof: &str) -> Option<String> {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (proof.len() == 43 && proof.chars().all(fine)).then(|| {
        format!(
            "https://{HOST}/auth/v1/authorize?provider=google&redirect_to=http%3A%2F%2Flocalhost%3A{DOOR}%2Fcallback\
             &code_challenge={proof}&code_challenge_method=s256"
        )
    })
}

/// What a browser asked for at the door.
#[derive(Clone, Debug, PartialEq)]
pub enum Came {
    Code(String),
    /// The person said no, or Google did. In the words of the sender.
    Refused(String),
    /// Something else, like the little picture for the tab.
    Other,
}

/// Reads the first line of what the browser sent.
pub fn came(line: &str) -> Came {
    let mut words = line.split(' ');
    let (Some("GET"), Some(asked)) = (words.next(), words.next()) else {
        return Came::Other;
    };
    let Some(("/callback", asked)) = asked.split_once('?') else {
        return Came::Other;
    };
    let find = |name: &str| {
        let mut all = asked.split('&').filter_map(|pair| pair.split_once('='));
        all.find(|(n, _)| *n == name).map(|(_, v)| plain(v))
    };
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    match find("code") {
        Some(code) if (8..=200).contains(&code.len()) && code.chars().all(fine) => Came::Code(code),
        _ => match find("error_description").or_else(|| find("error")) {
            Some(why) => Came::Refused(why.chars().filter(|c| !c.is_control()).take(200).collect()),
            None => Came::Other,
        },
    }
}

/// Undoes the translation for addresses. What makes no sense stays as it is.
fn plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while let Some(byte) = bytes.get(i) {
        let two = text.get(i + 1..i + 3).filter(|_| *byte == b'%');
        if let Some(value) = two.and_then(|two| u8::from_str_radix(two, 16).ok()) {
            out.push(value);
            i += 3;
        } else {
            out.push(if *byte == b'+' { b' ' } else { *byte });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The pass to the person's own row. Kept locked by Windows, never written down as it is.
#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct Pass {
    pub open: String,
    pub again: String,
    /// Seconds since 1970.
    pub until: u64,
    pub email: String,
    pub name: String,
}

/// So that a pass never lands in a record by mistake.
impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pass")
    }
}

impl Pass {
    pub fn over(&self, now: u64) -> bool {
        self.until <= now + NEARLY
    }

    pub fn text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    pub fn from_text(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[derive(Deserialize)]
struct Answer {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    user: User,
}

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    email: String,
    #[serde(default)]
    user_metadata: About,
}

#[derive(Default, Deserialize)]
struct About {
    #[serde(default)]
    full_name: String,
}

/// The pass in the answer of the database. A text with a line break inside could change what is sent later, so such a
/// one is refused.
pub fn pass(answer: &str, now: u64) -> Option<Pass> {
    let answer: Answer = serde_json::from_str(answer).ok()?;
    let fine = |t: &String| !t.is_empty() && t.chars().all(|c| c.is_ascii_graphic());
    if !fine(&answer.access_token) || !fine(&answer.refresh_token) {
        return None;
    }
    Some(Pass {
        open: answer.access_token,
        again: answer.refresh_token,
        until: now + answer.expires_in.min(86_400),
        email: answer.user.email,
        name: answer.user.user_metadata.full_name,
    })
}

#[derive(Deserialize)]
struct Row {
    content: String,
    changed: String,
}

/// The settings that are stored online and their day, like 2026-12-30. The outer None is an answer nobody understands,
/// the inner one says that nothing is stored.
pub fn stored(answer: &str) -> Option<Option<(String, String)>> {
    let rows: Vec<Row> = serde_json::from_str(answer).ok()?;
    let row = rows.into_iter().next();
    Some(row.map(|r| (r.content, r.changed.chars().take(10).collect())))
}

/// One object of names and texts.
pub fn object(pairs: &[(&str, &str)]) -> String {
    let mut text = String::from("{");
    for (i, (name, value)) in pairs.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let (name, value) = (
            serde_json::Value::from(*name),
            serde_json::Value::from(*value),
        );
        // Writing to a text cannot fail.
        let _ = write!(text, "{comma}{name}:{value}");
    }
    text + "}"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_the_ones_of_the_standard() {
        assert_eq!(letters(b""), "");
        assert_eq!(letters(b"f"), "Zg");
        assert_eq!(letters(b"fo"), "Zm8");
        assert_eq!(letters(b"foo"), "Zm9v");
        assert_eq!(letters(b"foob"), "Zm9vYg");
        assert_eq!(letters(&[0xfb, 0xff, 0xfe]), "-__-");
        assert_eq!(letters(&[7; CHANCE]).len(), 64);
    }

    #[test]
    fn only_a_real_proof_makes_an_address() {
        let proof = letters(&[9; 32]);
        let way = way_in(&proof).expect("a proof");
        assert!(way.starts_with("https://bmpopnjzahzvzayknxmv.supabase.co/auth/v1/authorize?"));
        assert!(way.contains("localhost%3A47829%2Fcallback") && !way.contains(' '));
        assert_eq!(way_in("short"), None);
        assert_eq!(way_in(&format!("{}&", &proof[..42])), None);
    }

    #[test]
    fn the_browser_brings_a_code_a_no_or_something_else() {
        let code = "GET /callback?code=0b7e1c2a-55aa-4b6f-9d1e-1234567890ab HTTP/1.1";
        assert_eq!(
            came(code),
            Came::Code("0b7e1c2a-55aa-4b6f-9d1e-1234567890ab".into())
        );
        let no = "GET /callback?error=access_denied&error_description=The+user+said%20no HTTP/1.1";
        assert_eq!(came(no), Came::Refused("The user said no".into()));
        for other in [
            "",
            "GET /favicon.ico HTTP/1.1",
            "GET /callback HTTP/1.1",
            "GET /callback?code= HTTP/1.1",
            "GET /callback?code=a%0D%0Ab-long-enough HTTP/1.1",
            "GET /else?code=0b7e1c2a-55aa HTTP/1.1",
            "POST /callback?code=0b7e1c2a-55aa HTTP/1.1",
        ] {
            assert_eq!(came(other), Came::Other, "{other}");
        }
        assert_eq!(
            came("GET /callback?error=%zz%2 HTTP/1.1"),
            Came::Refused("%zz%2".into())
        );
    }

    #[test]
    fn the_answer_becomes_a_pass() {
        let answer = r#"{"access_token":"a.b.c","token_type":"bearer","expires_in":3600,"refresh_token":"r1",
            "user":{"id":"1","email":"somebody@example.com","user_metadata":{"full_name":"Some Body","iss":"x"}}}"#;
        let one = pass(answer, 1000).expect("a pass");
        assert_eq!(
            (one.until, one.email.as_str(), one.name.as_str()),
            (4600, "somebody@example.com", "Some Body")
        );
        assert!(!one.over(1000) && one.over(4550));
        assert_eq!(
            Pass::from_text(&one.text().expect("text")),
            Some(one.clone())
        );
        assert_eq!(format!("{one:?}"), "Pass");
        assert!(pass(&answer.replace("a.b.c", "a\\r\\nHost: x"), 0).is_none());
        assert!(pass(&answer.replace("a.b.c", ""), 0).is_none());
        assert!(pass("<html>", 0).is_none());
    }

    #[test]
    fn what_is_stored_comes_back_as_it_was() {
        let text = "look = \"ink\"\nfont = 'Segoe UI' \\ \u{e4}";
        let one = object(&[("content", text), ("changed", "2026-12-30T08:00:00+00:00")]);
        assert_eq!(
            stored(&format!("[{one}]")),
            Some(Some((text.into(), "2026-12-30".into())))
        );
        assert_eq!(stored("[]"), Some(None));
        assert_eq!(stored("{\"message\":\"no\"}"), None);
    }
}
