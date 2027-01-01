//! `headroom --status`: what the laptop is doing, as JSON. Other programs can read it, such as a script,
//! a desktop widget or a home automation. It opens no window, changes nothing, and uses no network.

use crate::keeper;
use headroom_core::{busy, story::What};
use headroom_store::Store;
use std::{fmt::Write, time::Duration};

/// A text the way JSON wants it.
fn text(value: &str) -> String {
    let mut out = String::from("\"");
    for letter in value.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out + "\""
}

fn number(value: Option<f64>) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or("null".into(), |v| format!("{v:.3}"))
}

pub fn status() -> String {
    let before = headroom_win::cpu_times();
    std::thread::sleep(Duration::from_millis(500));
    let processor = before
        .zip(headroom_win::cpu_times())
        .and_then(|(a, b)| busy(a, b));
    let memory = headroom_win::memory();
    let drive = headroom_win::system_drive();
    let day = keeper::now().saturating_sub(86_400);
    // An empty record is not made just because somebody asked.
    let events = keeper::journal_file()
        .ok()
        .filter(|file| file.exists())
        .and_then(|file| Store::open(&file).ok())
        .and_then(|(store, _)| store.events(day).ok())
        .unwrap_or_default();
    let many = |what: &[What]| events.iter().filter(|e| what.contains(&e.what)).count();
    let last = events.first().map_or("null".into(), |e| {
        format!(
            "{{\"at\": {}, \"what\": {}, \"cause\": {}, \"apps\": {}, \"text\": {}}}",
            e.at,
            text(e.what.word()),
            e.cause.map_or("null".into(), |c| text(c.word())),
            text(&e.apps),
            text(&e.text)
        )
    });
    let fields = [
        (
            "running",
            headroom_win::is_running(crate::setup::RUNNING).to_string(),
        ),
        ("processor", number(processor)),
        ("memory", number(memory.as_ref().map(|m| m.share()))),
        (
            "memory_free_bytes",
            memory.map_or("null".into(), |m| {
                (m.total - m.used.min(m.total)).to_string()
            }),
        ),
        (
            "drive_free_bytes",
            drive.map_or("null".into(), |(_, free, _)| free.to_string()),
        ),
        (
            "plugged_in",
            headroom_win::plugged_in().map_or("null".into(), |p| p.to_string()),
        ),
        ("stutters_today", many(&[What::Stutter]).to_string()),
        (
            "helped_today",
            many(&[What::Eased, What::Acted]).to_string(),
        ),
        ("last", last),
    ];
    let lines: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("  \"{name}\": {value}"))
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_json_and_has_the_readings() {
        assert_eq!(text("a \"b\" \\ \n"), r#""a \"b\" \\ \u000a""#);
        assert_eq!(number(Some(f64::NAN)), "null");
        let all = status();
        for name in ["processor", "memory", "stutters_today", "last"] {
            assert!(all.contains(&format!("\"{name}\": ")), "{all}");
        }
        assert_eq!(all.matches('{').count(), all.matches('}').count());
    }
}
