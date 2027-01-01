//! Finds a text by what somebody types in their own words. No model and no internet: a list of words that mean the same,
//! word endings, and one wrong letter.

/// Words that say nothing about the problem.
const FILLER: &str = "a an the my me i it its is are was am be been to of on in at and or when while with for from this that \
    so very really always sometimes just please help how why what do does did can cant cannot will wont not dont doesnt \
    isnt laptop computer pc machine windows keeps keep gets get getting got has have having after since every time whenever \
    after there all any some again anymore now you your if but as up out work works working properly right wrong something nothing \
    show shows";
/// In each line all words mean the same here.
const SAME: [&str; 16] = [
    "slow lag laggy lagging lags stutter stutters sluggish choppy hanging hangs",
    "frozen freeze freezes freezing stuck",
    "internet wifi wi-fi wlan network online website websites",
    "hot heat heating overheats overheating warm",
    "loud noisy noise fan fans",
    "sound audio volume speaker speakers",
    "microphone mic",
    "camera webcam",
    "screen display monitor",
    "battery charge charging charger",
    "full space storage",
    "start starting starts boot booting boots startup",
    "crash crashes crashing closes closing crashed quits",
    "popup popups pop-up pop-ups ads advert adverts notifications",
    "virus malware hacked infected",
    "print printer printing prints",
];

fn split(text: &str) -> Vec<String> {
    text.to_lowercase()
        // "doesn't" is one word.
        .replace(['\'', '\u{2019}'], "")
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// At most one letter wrong, missing or too many.
fn nearly(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end =
        |v: &[char], skip: usize| v[same.min(v.len())..].iter().skip(skip).collect::<String>();
    match a.len().abs_diff(b.len()) {
        0 => end(&a, 1) == end(&b, 1),
        1 if a.len() > b.len() => end(&a, 1) == end(&b, 0),
        1 => end(&a, 0) == end(&b, 1),
        _ => false,
    }
}

/// How well one typed word fits one word of a text, 0 to 1.
fn fits(typed: &str, word: &str) -> f64 {
    if typed == word {
        return 1.0;
    }
    if typed.len() >= 3 && word.starts_with(typed) {
        return 0.9;
    }
    // "printing" and "print".
    if word.len() >= 4 && typed.starts_with(word) && typed.len() - word.len() <= 3 {
        return 0.8;
    }
    let same = |line: &&str| {
        let has = |w: &str| line.split(' ').any(|x| x == w);
        has(typed) && has(word)
    };
    if SAME.iter().any(same) {
        return 0.8;
    }
    if typed.len() >= 5 && word.len() >= 5 && nearly(typed, word) {
        return 0.6;
    }
    0.0
}

/// The places of the texts that fit best, the best first. Each text is its title and its other words. Words that are in
/// few texts say more than words that are in many. Empty if nothing fits well enough.
pub fn rank(typed: &str, texts: &[(&str, &str)]) -> Vec<usize> {
    let typed: Vec<String> = split(typed)
        .into_iter()
        .filter(|w| !FILLER.split_whitespace().any(|f| f == w))
        .collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let texts: Vec<(Vec<String>, Vec<String>)> =
        texts.iter().map(|(a, b)| (split(a), split(b))).collect();
    let best =
        |typed: &str, words: &[String]| words.iter().map(|w| fits(typed, w)).fold(0.0, f64::max);
    let mut scores = vec![0.0; texts.len()];
    for word in &typed {
        let found: Vec<f64> = texts
            .iter()
            .map(|(title, more)| best(word, title).max(0.8 * best(word, more)))
            .collect();
        let many = found.iter().filter(|f| **f > 0.0).count();
        if many == 0 {
            continue;
        }
        let weight = (1.0 + texts.len() as f64 / many as f64).ln();
        for (score, fit) in scores.iter_mut().zip(found) {
            *score += weight * fit;
        }
    }
    let top = scores.iter().copied().fold(0.0, f64::max);
    if top <= 0.0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..scores.len())
        .filter(|&i| scores[i] >= 0.6 * top)
        .collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order.truncate(5);
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_wrong_letter_is_forgiven() {
        assert!(nearly("printer", "prnter") && nearly("batery", "battery"));
        assert!(nearly("screan", "screen"));
        assert!(!nearly("sound", "round table") && !nearly("mouse", "house2"));
    }

    #[test]
    fn filler_words_alone_find_nothing() {
        let texts = [("No sound", "speaker"), ("Drive is full", "space")];
        assert!(rank("why does my laptop do this", &texts).is_empty());
        assert_eq!(rank("my speakers dont work", &texts), [0]);
    }
}
