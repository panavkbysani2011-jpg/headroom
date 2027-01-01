//! Small questions with one certain answer: the time, the date, and a sum.

use crate::{find, reply::Reply};

const DAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The answer, if this is such a question and nothing else. `wall` is the clock on the wall, such as "2026-12-27 19:30".
pub fn answer(text: &str, wall: &str) -> Option<Reply> {
    let title = clock(text, wall).or_else(|| sum(text))?;
    Some(Reply {
        title,
        ..Reply::default()
    })
}

fn clock(text: &str, wall: &str) -> Option<String> {
    const AROUND: [&str; 20] = [
        "which", "what", "whats", "s", "is", "it", "the", "time", "date", "day", "today", "todays",
        "now", "right", "tell", "me", "current", "of", "please", "year",
    ];
    let words = find::words(text);
    let has = |word: &str| words.iter().any(|w| w == word);
    if words.len() < 2 || !words.iter().all(|w| AROUND.contains(&w.as_str())) {
        return None;
    }
    let (day, time) = wall.split_once(' ')?;
    if has("time") {
        return Some(format!("It is {time}"));
    }
    if !has("date") && !has("day") && !has("year") {
        return None;
    }
    let mut parts = day.split('-');
    let year = parts.next()?;
    let month: usize = parts.next()?.parse().ok()?;
    let date: u8 = parts.next()?.parse().ok()?;
    let days = crate::records::seconds(&format!("{wall}:00"))? / 86_400;
    let name = DAYS.get(usize::try_from(days % 7).ok()?)?;
    let month = MONTHS.get(month.checked_sub(1)?)?;
    Some(format!("Today is {name}, {date} {month} {year}"))
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Number(f64),
    Sign(char),
}

/// "What is 12 times 8" and "15% of 200". Nothing else may stand in the sentence.
fn sum(text: &str) -> Option<String> {
    let mut low = format!(" {} ", text.to_lowercase());
    for (word, sign) in [
        ("what is ", " "),
        ("what's ", " "),
        ("whats ", " "),
        ("how much is ", " "),
        ("calculate ", " "),
        (" multiplied by ", " * "),
        (" times ", " * "),
        (" divided by ", " / "),
        (" plus ", " + "),
        (" minus ", " - "),
        (" percent of ", " % "),
        ("% of ", " % "),
        ("×", " * "),
        ("÷", " / "),
        ("?", " "),
        ("=", " "),
    ] {
        low = low.replace(word, sign);
    }
    let shown = low.trim().to_string();
    // "9-10" and "24/7" are no sums, "9 - 10" is one.
    let tight = |sign: char| {
        shown.contains(sign) && !shown.contains(&format!(" {sign} ")) && !text.contains('=')
    };
    if tight('-') || tight('/') {
        return None;
    }
    let mut parts = Vec::new();
    let mut number = String::new();
    for c in shown.chars().chain([' ']) {
        if c.is_ascii_digit() || c == '.' {
            number.push(c);
            continue;
        }
        if c == ',' && !number.is_empty() {
            continue;
        }
        if !number.is_empty() {
            parts.push(Part::Number(number.parse().ok()?));
            number.clear();
        }
        match c {
            ' ' => {}
            'x' => parts.push(Part::Sign('*')),
            '+' | '-' | '*' | '/' | '%' => parts.push(Part::Sign(c)),
            _ => return None,
        }
    }
    let value = work_out(&parts)?;
    let round = format!("{value:.4}");
    let round = round.trim_end_matches('0').trim_end_matches('.');
    let said = shown.replace('*', "×").replace('/', "÷");
    let said = said.replace(" % ", "% of ");
    Some(format!("{} = {round}", said.replace("  ", " ")))
}

/// Times and divided by come first, then plus and minus.
fn work_out(parts: &[Part]) -> Option<f64> {
    if !(3..40).contains(&parts.len()) || parts.len().is_multiple_of(2) {
        return None;
    }
    let Part::Number(first) = parts[0] else {
        return None;
    };
    let mut sums = vec![first];
    let signs = parts.iter().skip(1).step_by(2);
    let numbers = parts.iter().skip(2).step_by(2);
    for (sign, number) in signs.zip(numbers) {
        let (Part::Sign(sign), Part::Number(number)) = (sign, number) else {
            return None;
        };
        let last = sums.last_mut()?;
        match sign {
            '+' => sums.push(*number),
            '-' => sums.push(-number),
            '*' => *last *= number,
            '/' => *last /= number,
            _ => *last *= number / 100.0,
        }
    }
    let value: f64 = sums.iter().sum();
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<String> {
        answer(text, "2026-12-31 09:41").map(|r| r.title)
    }

    #[test]
    fn it_knows_the_time_the_date_and_sums() {
        for (text, want) in [
            ("What time is it?", "It is 09:41"),
            ("what's the time", "It is 09:41"),
            (
                "what day is it today",
                "Today is Thursday, 31 December 2026",
            ),
            (
                "which day is it today",
                "Today is Thursday, 31 December 2026",
            ),
            ("what is the date", "Today is Thursday, 31 December 2026"),
            ("what is 12 times 8?", "12 × 8 = 96"),
            ("5 + 7", "5 + 7 = 12"),
            ("2 + 3 * 4", "2 + 3 × 4 = 14"),
            ("15% of 200", "15% of 200 = 30"),
            ("10 / 4", "10 ÷ 4 = 2.5"),
            ("1,000 - 1", "1,000 - 1 = 999"),
        ] {
            assert_eq!(said(text).as_deref(), Some(want), "{text}");
        }
    }

    #[test]
    fn everything_else_goes_on_to_the_others() {
        for text in [
            "time",
            "what happened today at 9",
            "24/7",
            "9-10",
            "8 gb",
            "10 / 0",
            "what is ram",
            "why was it slow today",
            "5 +",
            "+ 5 6",
            "",
            "what is 5",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }
}
