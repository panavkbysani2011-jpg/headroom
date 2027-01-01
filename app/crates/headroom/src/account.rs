//! Signing in with Google: the browser does it, comes back to a door that is only open on this laptop and only meanwhile,
//! and Headroom gets a pass to the person's own row with their settings. Nothing here happens before somebody presses a
//! button. Headroom never sees a password.

use crate::{
    app::Controller,
    kit::News,
    settings,
    ui::{Account, Main},
};
use headroom_core::account::{self as core, CHANCE, Came, DOOR, Pass};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Long enough to look for a password.
const WAIT: Duration = Duration::from_secs(5 * 60);
const PAUSE: Duration = Duration::from_millis(100);
/// A browser often opens a second line and says nothing on it.
const LISTEN: Duration = Duration::from_millis(1500);
const FILE: &str = "account.bin";

const OUT: i32 = 0;
const WAITING: i32 = 1;
const IN: i32 = 2;

#[derive(Debug)]
pub enum Told {
    /// Email address, name, and what to say about it.
    In(String, String, String),
    Out(String),
    /// Settings from online, and their day.
    Got(String, String),
    Said(String),
}

/// Why something did not work.
#[derive(Debug, PartialEq)]
enum Why {
    /// The pass is not worth anything any more.
    Over,
    Stopped,
    Text(String),
}

fn text(what: &str) -> Why {
    Why::Text(what.into())
}

fn file() -> Option<PathBuf> {
    Some(settings::folder()?.join(FILE))
}

fn kept() -> Option<Pass> {
    let bytes = fs::read(file()?).ok()?;
    let bytes = headroom_win::unlock(&bytes).ok()?;
    Pass::from_text(&String::from_utf8(bytes).ok()?)
}

fn keep(pass: &Pass) -> io::Result<()> {
    let path = file().ok_or_else(|| io::Error::other("no settings folder"))?;
    let text = pass.text().ok_or_else(|| io::Error::other("no text"))?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, headroom_win::lock(text.as_bytes())?)
}

fn forget() {
    if let Some(path) = file() {
        // Missing already is what is wanted.
        let _ = fs::remove_file(path);
    }
}

/// Asks the database and turns every kind of failure into a sentence.
fn ask(verb: &str, path: &str, pass: Option<&str>, more: &str, body: &str) -> Result<String, Why> {
    match headroom_win::ask_online(verb, path, pass, more, body) {
        Ok((200..=299, answer)) => Ok(answer),
        Ok((401, _)) => Err(Why::Over),
        Ok((429, _)) => Err(text("Too many tries. Wait a few minutes and try again.")),
        Ok((number, _)) => Err(Why::Text(format!(
            "The online part of Headroom said no ({number}). Nothing was changed."
        ))),
        Err(error) => Err(Why::Text(format!(
            "No answer from the internet. Nothing was changed. Windows said: {error}"
        ))),
    }
}

/// The pass, made new if it is almost over.
fn fresh() -> Result<Pass, Why> {
    let pass = kept().ok_or(Why::Over)?;
    let now = crate::keeper::now();
    if !pass.over(now) {
        return Ok(pass);
    }
    let body = core::object(&[("refresh_token", &pass.again)]);
    let way = "/auth/v1/token?grant_type=refresh_token";
    // Any no to this question means that the pass has ended. No answer at all does not.
    let answer = match headroom_win::ask_online("POST", way, None, "", &body) {
        Ok((200, answer)) => answer,
        Ok((400..=403, _)) => return Err(Why::Over),
        _ => return Err(text("No answer from the internet. Try again later.")),
    };
    let new = core::pass(&answer, now).ok_or_else(|| text("The answer made no sense."))?;
    // The old one is used up now, so a new one that cannot be kept means signing in again.
    keep(&new).map_err(|e| Why::Text(format!("The sign-in could not be kept: {e}")))?;
    Ok(new)
}

fn store(pass: &Pass, content: &str) -> Result<(), Why> {
    // The database reads the word "now" as its own time.
    let body = core::object(&[("content", content), ("changed", "now")]);
    let more = "Prefer: resolution=merge-duplicates,return=minimal";
    let way = "/rest/v1/settings?on_conflict=owner";
    ask("POST", way, Some(&pass.open), more, &body).map(drop)
}

fn fetch(pass: &Pass) -> Result<Option<(String, String)>, Why> {
    let way = "/rest/v1/settings?select=content,changed";
    let answer = ask("GET", way, Some(&pass.open), "", "")?;
    core::stored(&answer).ok_or_else(|| text("The answer made no sense."))
}

const PAGE: &str = "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width'>\
<title>Headroom</title><style>body{margin:0;min-height:100vh;display:grid;place-content:center;text-align:center;\
font:17px/1.6 'Segoe UI',sans-serif;background:#f7f5f0;color:#1c1b19}h1{margin:0 0 8px;font-size:30px}p{margin:0;\
color:#5d5a53}@media(prefers-color-scheme:dark){body{background:#171614;color:#f0ede6}p{color:#aaa59a}}</style>";

/// Reads one question and answers it. Only its first line matters.
fn answer(mut line: TcpStream) -> io::Result<Came> {
    line.set_nonblocking(false)?;
    line.set_read_timeout(Some(LISTEN))?;
    line.set_write_timeout(Some(LISTEN))?;
    let (mut all, mut part) = (Vec::new(), [0; 2048]);
    while !all.contains(&b'\n') && all.len() < 8192 {
        match line.read(&mut part)? {
            0 => break,
            read => all.extend_from_slice(&part[..read]),
        }
    }
    let said = String::from_utf8_lossy(&all);
    let came = core::came(said.lines().next().unwrap_or(""));
    let (number, words) = match &came {
        Came::Code(_) => (
            "200 OK",
            "<h1>Back to Headroom</h1><p>You can close this tab.</p>",
        ),
        Came::Refused(_) => (
            "200 OK",
            "<h1>Not signed in</h1><p>You can close this tab.</p>",
        ),
        Came::Other => ("404 Not Found", "<h1>Nothing here</h1>"),
    };
    let page = format!("{PAGE}{words}");
    let size = page.len();
    write!(
        line,
        "HTTP/1.1 {number}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {size}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}"
    )?;
    Ok(came)
}

/// Only this laptop can knock at this door, so Windows asks nobody about its firewall.
fn door(at: u16) -> io::Result<TcpListener> {
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, at))?;
    door.set_nonblocking(true)?;
    Ok(door)
}

fn wait(door: &TcpListener, stop: &AtomicBool, long: Duration) -> Result<String, Why> {
    let end = Instant::now() + long;
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return Err(Why::Stopped);
        }
        let Ok((line, _)) = door.accept() else {
            std::thread::sleep(PAUSE);
            continue;
        };
        // A line that breaks says nothing about the next one.
        match answer(line) {
            Ok(Came::Code(code)) => return Ok(code),
            Ok(Came::Refused(why)) => {
                return Err(Why::Text(format!(
                    "You are not signed in. Google said: {why}"
                )));
            }
            _ => {}
        }
    }
    Err(text(
        "Nobody signed in within five minutes. Try again when you like.",
    ))
}

/// The whole way, on its own thread.
fn sign_in(stop: &AtomicBool, own: &str) -> Result<(Pass, String), Why> {
    let windows = |e: io::Error| Why::Text(format!("That did not work. Windows said: {e}"));
    let word = core::letters(&headroom_win::chance::<CHANCE>().map_err(windows)?);
    let proof = core::letters(&headroom_win::sha256_of(word.as_bytes()).map_err(windows)?);
    // The one from a try before may still be closing.
    let mut open = door(DOOR);
    for _ in 0..10 {
        if open.is_ok() {
            break;
        }
        std::thread::sleep(PAUSE);
        open = door(DOOR);
    }
    let open = open.map_err(|_| {
        text(
            "Another program uses the way back from the browser. Restart the laptop and try again.",
        )
    })?;
    if !headroom_win::open_sign_in(&proof) {
        return Err(text("Windows could not open your browser."));
    }
    let code = wait(&open, stop, WAIT)?;
    drop(open);
    let body = core::object(&[("auth_code", &code), ("code_verifier", &word)]);
    let got = ask("POST", "/auth/v1/token?grant_type=pkce", None, "", &body)?;
    let pass =
        core::pass(&got, crate::keeper::now()).ok_or_else(|| text("The answer made no sense."))?;
    if stop.load(Ordering::Relaxed) {
        return Err(Why::Stopped);
    }
    keep(&pass).map_err(windows)?;
    // Signed in is signed in, even if this last step has to be done later by hand.
    let said = match fetch(&pass) {
        Ok(Some((_, day))) => {
            format!(
                "Settings from {day} are in your account. Press \"Use them here\" to take them over."
            )
        }
        Ok(None) if store(&pass, own).is_ok() => {
            "The settings of this laptop are now in your account.".into()
        }
        _ => {
            "Your settings could not be saved online yet. Press \"Save them online\" to try again."
                .into()
        }
    };
    Ok((pass, said))
}

/// What to show after something that needed the pass.
fn told(result: Result<Told, Why>) -> Told {
    match result {
        Ok(told) => told,
        Err(Why::Over) => {
            forget();
            Told::Out("Your sign-in has ended. Sign in again.".into())
        }
        Err(Why::Stopped) => Told::Said(String::new()),
        Err(Why::Text(why)) => Told::Said(why),
    }
}

thread_local! {
    /// Stops the waiting for the browser. Only the thread of the window uses it.
    static STOP: RefCell<Arc<AtomicBool>> = RefCell::default();
}

fn stop_waiting() -> Arc<AtomicBool> {
    let new = Arc::new(AtomicBool::new(false));
    STOP.with(|old| old.replace(new.clone()).store(true, Ordering::Relaxed));
    new
}

impl Controller {
    pub fn connect_account(&self, window: &Main) {
        let page = window.global::<Account>();
        if let Some(pass) = kept() {
            page.set_phase(IN);
            page.set_email(pass.email.into());
            page.set_name(pass.name.into());
        }
        let this = self.clone();
        page.on_sign_in(move || {
            let Some((page, own)) = this.account_starts() else {
                return;
            };
            page(WAITING);
            let stop = stop_waiting();
            this.apart(move |tell| {
                let told = match sign_in(&stop, &own) {
                    Ok((pass, said)) => Told::In(pass.email, pass.name, said),
                    Err(Why::Stopped) => return,
                    Err(Why::Text(why)) => Told::Out(why),
                    Err(Why::Over) => {
                        Told::Out("The code from Google was too old. Try again.".into())
                    }
                };
                tell(News::Account(told));
            });
        });
        let this = self.clone();
        page.on_cancel(move || {
            stop_waiting();
            if let Some(window) = this.window().upgrade() {
                this.show_account(&window, Told::Out(String::new()));
            }
        });
        let this = self.clone();
        page.on_keep(move || {
            let Some((_, own)) = this.account_starts() else {
                return;
            };
            this.apart(move |tell| {
                let done = fresh().and_then(|pass| store(&pass, &own));
                let said = "Your settings are saved in your account.";
                tell(News::Account(told(done.map(|()| Told::Said(said.into())))));
            });
        });
        let this = self.clone();
        page.on_fetch(move || {
            if this.account_starts().is_none() {
                return;
            }
            this.apart(move |tell| {
                let got = fresh().and_then(|pass| fetch(&pass));
                tell(News::Account(told(got.map(|row| match row {
                    Some((content, day)) => Told::Got(content, day),
                    None => Told::Said("There are no settings in your account yet.".into()),
                }))));
            });
        });
        let this = self.clone();
        page.on_sign_out(move || {
            if this.account_starts().is_none() {
                return;
            }
            this.apart(move |tell| {
                // Signed out here even without the internet. The pass online then ends by itself.
                if let Ok(pass) = fresh() {
                    let _ = ask(
                        "POST",
                        "/auth/v1/logout?scope=local",
                        Some(&pass.open),
                        "",
                        "{}",
                    );
                }
                forget();
                let said = "Signed out. Your settings here stay as they are.";
                tell(News::Account(Told::Out(said.into())));
            });
        });
        let this = self.clone();
        page.on_leave(move || {
            if this.account_starts().is_none() {
                return;
            }
            this.apart(move |tell| {
                let way = "/rest/v1/rpc/leave";
                let gone = fresh().and_then(|pass| ask("POST", way, Some(&pass.open), "", "{}"));
                tell(News::Account(told(gone.map(|_| {
                    forget();
                    let said = "Your account and the settings in it are deleted. Nothing changed on this laptop.";
                    Told::Out(said.into())
                }))));
            });
        });
    }

    /// Shows that something is going on. Gives a way to set the phase, and the settings as text.
    fn account_starts(&self) -> Option<(impl Fn(i32), String)> {
        let window = self.window().upgrade()?;
        let own = self.state().borrow().settings.to_share().ok()?;
        let page = window.global::<Account>();
        page.set_note("".into());
        page.set_busy(true);
        Some((
            move |phase| window.global::<Account>().set_phase(phase),
            own,
        ))
    }

    pub fn show_account(&self, window: &Main, told: Told) {
        let page = window.global::<Account>();
        page.set_busy(false);
        match told {
            Told::In(email, name, said) => {
                page.set_phase(IN);
                page.set_email(email.into());
                page.set_name(name.into());
                page.set_note(said.into());
                // The browser is in front now, and the person waits for this window.
                self.show(window);
            }
            Told::Out(said) => {
                page.set_phase(OUT);
                page.set_email("".into());
                page.set_name("".into());
                page.set_note(said.into());
            }
            Told::Got(content, day) => {
                page.set_note(format!("These are the settings from {day}.").into());
                self.use_shared(window, &content);
            }
            Told::Said(said) => page.set_note(said.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knock(at: u16, line: &str) -> String {
        let mut own = TcpStream::connect((Ipv4Addr::LOCALHOST, at)).expect("open");
        own.write_all(line.as_bytes()).expect("asked");
        let mut answer = String::new();
        own.read_to_string(&mut answer).expect("answered");
        answer
    }

    #[test]
    fn the_door_waits_for_the_code_and_nothing_else() {
        let door = door(0).expect("a door");
        let at = door.local_addr().expect("its number").port();
        let stop = AtomicBool::new(false);
        std::thread::scope(|all| {
            let code = all.spawn(|| wait(&door, &stop, Duration::from_secs(20)));
            // Says nothing, like the spare line of a browser.
            let silent = TcpStream::connect((Ipv4Addr::LOCALHOST, at)).expect("open");
            assert!(knock(at, "GET /favicon.ico HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
            let page = knock(
                at,
                "GET /callback?code=abcdef-12345 HTTP/1.1\r\nHost: x\r\n\r\n",
            );
            assert!(page.contains("Back to Headroom") && !page.contains("abcdef"));
            drop(silent);
            assert_eq!(code.join().expect("no crash"), Ok("abcdef-12345".into()));
        });
    }

    #[test]
    fn it_stops_when_asked_and_after_a_while() {
        let door = door(0).expect("a door");
        let long = Duration::from_secs(60);
        assert_eq!(wait(&door, &AtomicBool::new(true), long), Err(Why::Stopped));
        let none = wait(&door, &AtomicBool::new(false), Duration::ZERO);
        assert!(matches!(none, Err(Why::Text(_))));
    }

    #[test]
    fn the_pass_is_kept_locked() {
        let pass = Pass {
            open: "open-word".into(),
            again: "again-word".into(),
            until: 5,
            email: "somebody@example.com".into(),
            name: "Some Body".into(),
        };
        keep(&pass).expect("kept");
        let bytes = fs::read(file().expect("a place")).expect("there");
        let has = |word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
        assert!(!has(b"open-word") && !has(b"again-word") && !has(b"somebody"));
        assert_eq!(kept(), Some(pass));
        forget();
        assert_eq!(kept(), None);
        assert_eq!(fresh().map(drop), Err(Why::Over));
        assert!(
            settings::FILES.contains(&FILE),
            "removing Headroom must find it"
        );
    }
}
