//! Writes an answer for whoever started Headroom from a terminal or a script.

use std::io::Write;
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};

/// A program with a window has no terminal of its own. Into a pipe or a file it can write at once, for a terminal it
/// first has to join the one it was started from.
pub fn say(text: &str) -> std::io::Result<()> {
    // SAFETY: only asks for a number.
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if out.is_null() {
        // SAFETY: no conditions. It fails if nobody started us from a terminal, and then the write below fails too.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        let mut terminal = std::fs::OpenOptions::new().write(true).open("CONOUT$")?;
        return write!(terminal, "\r\n{text}");
    }
    std::io::stdout().write_all(text.as_bytes())
}
