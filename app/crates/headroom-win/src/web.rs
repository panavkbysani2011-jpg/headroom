//! The one way from Headroom to its own database, through what Windows brings along. It can only talk to that one
//! address, only locked, and follows nobody who sends it somewhere else.

use crate::system::wide;
use headroom_core::account::{HOST, KEY};
use std::{ffi::c_void, io, ptr::null};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};

/// The answers of the database are far smaller.
const MOST: usize = 512 * 1024;
const PATIENCE: i32 = 15_000;

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> io::Result<Self> {
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from Windows and is closed only here.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn yes(answer: i32) -> io::Result<()> {
    if answer == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Asks the database and waits for the answer: its number and its text. `pass` is the person's own, `more` are further
/// lines such as "Prefer: return=minimal". Not on the thread of the window.
pub fn ask_online(
    verb: &str,
    path: &str,
    pass: Option<&str>,
    more: &str,
    body: &str,
) -> io::Result<(u32, String)> {
    let odd = |text: &str| text.chars().any(|c| c.is_control());
    if !path.starts_with('/') || odd(path) || odd(more) || pass.is_some_and(odd) {
        return Err(io::Error::other("not an address of the database"));
    }
    let mut lines = format!("apikey: {KEY}\r\nContent-Type: application/json");
    if let Some(pass) = pass {
        lines += &format!("\r\nAuthorization: Bearer {pass}");
    }
    if !more.is_empty() {
        lines += &format!("\r\n{more}");
    }
    let size = u32::try_from(body.len()).map_err(io::Error::other)?;
    let (agent, host, verb) = (wide("Headroom"), wide(HOST), wide(verb));
    let (path, lines) = (wide(path), wide(&lines));

    // SAFETY: every text ends with a zero and lives until the end of this function, every handle is checked and closed by
    // `Handle` in the opposite order, and every size stands beside its place.
    unsafe {
        let open = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        yes(WinHttpSetTimeouts(
            open.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE,
        ))?;
        let there = Handle::new(WinHttpConnect(open.0, host.as_ptr(), 443, 0))?;
        let ask = Handle::new(WinHttpOpenRequest(
            there.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let without: u32 = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        yes(WinHttpSetOption(
            ask.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const without).cast(),
            size_of::<u32>() as u32,
        ))?;
        yes(WinHttpSendRequest(
            ask.0,
            lines.as_ptr(),
            u32::MAX,
            body.as_ptr().cast(),
            size,
            size,
            0,
        ))?;
        yes(WinHttpReceiveResponse(ask.0, std::ptr::null_mut()))?;
        let (mut number, mut long) = (0_u32, size_of::<u32>() as u32);
        yes(WinHttpQueryHeaders(
            ask.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut number).cast(),
            &raw mut long,
            std::ptr::null_mut(),
        ))?;
        let (mut all, mut part) = (Vec::new(), [0_u8; 8192]);
        loop {
            let mut read = 0;
            yes(WinHttpReadData(
                ask.0,
                part.as_mut_ptr().cast(),
                part.len() as u32,
                &raw mut read,
            ))?;
            if read == 0 {
                break;
            }
            all.extend_from_slice(&part[..part.len().min(read as usize)]);
            if all.len() > MOST {
                return Err(io::Error::other("the answer is far too long"));
            }
        }
        Ok((number, String::from_utf8_lossy(&all).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::ask_online;

    #[test]
    fn a_line_break_never_gets_out() {
        assert!(ask_online("GET", "/a\r\nHost: x", None, "", "").is_err());
        assert!(ask_online("GET", "https://example.com", None, "", "").is_err());
        assert!(ask_online("GET", "/a", Some("x\r\ny: z"), "", "").is_err());
        assert!(ask_online("GET", "/a", None, "a: b\r\nc: d", "").is_err());
    }

    /// Needs the internet: `cargo test -p headroom-win -- --ignored database_answers`.
    #[test]
    #[ignore = "asks the real database"]
    fn the_database_answers() {
        let (number, text) =
            ask_online("GET", "/auth/v1/settings", None, "", "").expect("an answer");
        assert_eq!(number, 200);
        assert!(text.contains("\"google\":true"), "{text}");
        let (number, _) =
            ask_online("GET", "/rest/v1/settings?select=content", None, "", "").expect("an answer");
        assert!((401..=403).contains(&number), "open to strangers: {number}");
        let wrong = r#"{"auth_code":"nothing-real","code_verifier":"nothing-real-at-all-nothing-real-at-all-nothing"}"#;
        let (number, _) = ask_online("POST", "/auth/v1/token?grant_type=pkce", None, "", wrong)
            .expect("an answer");
        assert!((400..500).contains(&number), "{number}");
    }
}
